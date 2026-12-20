//! The batch engine: resumable, whole-batch audio + segmented video encodes.
//!
//! Each task encodes AAC once, then one or more continuous video runs. A run
//! writes standard MP4 segments through FFmpeg's segment muxer. Pausing writes
//! `q` to the encoders' stdin so FFmpeg flushes and closes the current segment;
//! resuming starts a new run at the last closed boundary. Final assembly uses
//! FFmpeg's concat demuxer with stream copy and the existing atomic publisher.

use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Stdio};
use std::sync::atomic::{AtomicU8, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::ffmpeg::{
    audio_command, command_with_no_window, ffmpeg_version, finalize_command, parse_segment_list,
    probe_media, video_run_command,
};
use crate::naming;
use crate::presets::{build_video_args, FileNameMode, Quality, Resolution};
use crate::progress::ProgressTracker;
use crate::session::{self, PartRecord, PersistedSession, RunRecord, SavedState, SavedTask, TaskCheckpoint};

/// Settings latched when a batch starts; changing pickers mid-batch only
/// affects the next batch.
#[derive(Clone, Debug)]
pub struct BatchJob {
    pub batch_id: u64,
    pub ffmpeg: String,
    pub backend_key: String,
    pub quality: Quality,
    pub resolution: Resolution,
    /// Latched filename mode; only needed if a finished output loses its
    /// planned name at publish time and must choose a fresh destination.
    pub file_name_mode: FileNameMode,
    pub concurrency: usize,
    pub output_dir: String,
    pub sources: Vec<String>,
    /// Final destination for each source, in the same order as `sources`.
    pub finals: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FailKind {
    /// ffmpeg could not be started at all (missing binary).
    SpawnMissing,
    /// Some other spawn error.
    SpawnOther(String),
    /// ffmpeg exited with a non-zero code.
    Exit(i32),
    /// The finished encode could not be moved to its final name.
    Replace(String),
}

#[derive(Clone, Debug)]
pub enum FileOutcome {
    Done { final_path: String },
    Failed { kind: FailKind, detail: String },
    Canceled,
    /// Whole-batch pause reached this file. `pct` is the honest saved share of
    /// its media duration; None/zero means no usable video checkpoint exists.
    Paused { boundary: f64, pct: Option<f64> },
}

#[derive(Clone, Debug)]
pub enum WorkerEvent {
    FileStarted { batch_id: u64, idx: usize },
    FileProgress { batch_id: u64, idx: usize, pct: Option<f64>, eta: Option<f64>, position: f64 },
    /// The video is complete and FFmpeg is assembling the final MP4. The task
    /// is not done until it is published and a `Done` outcome arrives.
    FileFinalizing { batch_id: u64, idx: usize },
    FileFinished { batch_id: u64, idx: usize, outcome: FileOutcome },
    AllFinished { batch_id: u64, stopped: bool, paused: bool },
}

#[cfg(windows)]
fn terminate_pid(pid: u32) {
    use std::ffi::c_void;
    #[link(name = "kernel32")]
    extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut c_void;
        fn TerminateProcess(handle: *mut c_void, code: u32) -> i32;
        fn CloseHandle(handle: *mut c_void) -> i32;
    }
    const PROCESS_TERMINATE: u32 = 0x0001;
    unsafe {
        let handle = OpenProcess(PROCESS_TERMINATE, 0, pid);
        if !handle.is_null() {
            TerminateProcess(handle, 1);
            CloseHandle(handle);
        }
    }
}

#[cfg(not(windows))]
fn terminate_pid(_pid: u32) {}

const MODE_RUNNING: u8 = 0;
const MODE_PAUSE: u8 = 1;
const MODE_STOP: u8 = 2;

const PROTOCOL_PREFIXES: &[&str] = &[
    "frame=", "fps=", "stream_", "bitrate=", "total_size=", "out_time", "speed=", "progress=",
    "dup_frames", "drop_frames", "packet=", "header_tags=", "trailer_tags=",
];

struct ActiveChild {
    stdin: Option<ChildStdin>,
    /// True for audio/video encoding children that honour a graceful `q`.
    /// Final assembly is allowed to finish during a normal pause.
    encode: bool,
}

struct EngineState {
    session: PersistedSession,
}

struct Shared {
    job: BatchJob,
    video_args: Vec<String>,
    mode: AtomicU8,
    active: Mutex<HashMap<u32, ActiveChild>>,
    state: Mutex<EngineState>,
    order: Vec<usize>,
    next: AtomicUsize,
    completed: AtomicUsize,
    nonterminal: usize,
    work_root: PathBuf,
    manifest: Option<PathBuf>,
    tx: Sender<WorkerEvent>,
}

/// Handle the UI keeps so it can pause or stop a running batch. Dropping it
/// does not stop the workers; Stop/Pause are explicit, as before.
pub struct BatchControl {
    shared: Arc<Shared>,
    join: Option<JoinHandle<()>>,
}

fn pause_grace() -> Duration {
    let ms = std::env::var("AV1BC_PAUSE_GRACE_MS").ok().and_then(|v| v.parse::<u64>().ok()).unwrap_or(12_000);
    Duration::from_millis(ms.clamp(50, 120_000))
}

impl BatchControl {
    /// Ask the whole batch to pause at safe boundaries. No new tasks are
    /// claimed. Every active audio/video encoder receives FFmpeg's graceful
    /// `q`; final assembly is allowed to complete. A watchdog force-stops only
    /// if graceful flushing hangs, and the engine then keeps the last closed
    /// segment prefix.
    pub fn pause(&self) {
        if self
            .shared
            .mode
            .compare_exchange(MODE_RUNNING, MODE_PAUSE, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return;
        }
        send_q_to_all(&self.shared);
        let shared = Arc::clone(&self.shared);
        let grace = pause_grace();
        std::thread::spawn(move || {
            std::thread::sleep(grace);
            if shared.mode.load(Ordering::SeqCst) == MODE_PAUSE {
                terminate_active(&shared, |_| true);
            }
        });
    }

    /// Stop immediately: kill every child, discard unfinished work.
    pub fn stop(&self) {
        self.shared.mode.store(MODE_STOP, Ordering::SeqCst);
        terminate_active(&self.shared, |_| true);
    }

    pub fn is_stop_requested(&self) -> bool {
        self.shared.mode.load(Ordering::SeqCst) == MODE_STOP
    }

    /// Wait for the coordinator to finish (used when quitting).
    pub fn join(mut self) {
        if let Some(handle) = self.join.take() {
            let _ = handle.join();
        }
    }
}

fn send_q_to_all(shared: &Arc<Shared>) {
    if let Ok(mut active) = shared.active.lock() {
        for child in active.values_mut() {
            if child.encode {
                if let Some(stdin) = child.stdin.as_mut() {
                    let _ = stdin.write_all(b"q\n");
                    let _ = stdin.flush();
                }
            }
        }
    }
}

fn send_q_one(shared: &Arc<Shared>, pid: u32) {
    if let Ok(mut active) = shared.active.lock() {
        if let Some(child) = active.get_mut(&pid) {
            if child.encode {
                if let Some(stdin) = child.stdin.as_mut() {
                    let _ = stdin.write_all(b"q\n");
                    let _ = stdin.flush();
                }
            }
        }
    }
}

fn terminate_active(shared: &Arc<Shared>, which: impl Fn(&ActiveChild) -> bool) {
    let pids: Vec<u32> = shared
        .active
        .lock()
        .map(|map| map.iter().filter(|(_, c)| which(c)).map(|(pid, _)| *pid).collect())
        .unwrap_or_default();
    for pid in pids {
        terminate_pid(pid);
    }
}

fn register_child(shared: &Arc<Shared>, pid: u32, stdin: Option<ChildStdin>, encode: bool) {
    if let Ok(mut active) = shared.active.lock() {
        active.insert(pid, ActiveChild { stdin, encode });
    }
    if encode && shared.mode.load(Ordering::SeqCst) == MODE_PAUSE {
        send_q_one(shared, pid);
    }
}

fn unregister_child(shared: &Arc<Shared>, pid: u32) {
    if let Ok(mut active) = shared.active.lock() {
        active.remove(&pid);
    }
}

fn now_uid() -> String {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    format!("{:x}-{:x}", nanos, std::process::id())
}

fn manifest_override() -> Option<PathBuf> {
    if let Some(custom) = std::env::var_os("AV1BC_SESSION") {
        if !custom.is_empty() {
            return Some(PathBuf::from(custom));
        }
    }
    session::manifest_path()
}

fn fresh_session(job: &BatchJob, version: String) -> PersistedSession {
    let uid = now_uid();
    let root = session::work_root(&job.output_dir, &uid);
    let mut tasks = Vec::with_capacity(job.sources.len());
    for (slot, source) in job.sources.iter().enumerate() {
        let final_path = job.finals[slot].clone();
        let work_path = naming::unique_work_path(Path::new(&final_path)).to_string_lossy().into_owned();
        let (source_len, source_mtime_ms) = fs::metadata(source).map(|m| (m.len(), session::mtime_ms(&m))).unwrap_or((0, 0));
        tasks.push(SavedTask {
            slot,
            source: source.clone(),
            final_path,
            work_path,
            work_dir: root.join(format!("task_{slot:04}")).to_string_lossy().into_owned(),
            source_len,
            source_mtime_ms,
            duration: None,
            state: SavedState::Pending,
            checkpoint: TaskCheckpoint::default(),
            detail: None,
        });
    }
    PersistedSession {
        schema: session::SCHEMA,
        uid,
        backend_key: job.backend_key.clone(),
        quality: job.quality.key().to_string(),
        resolution: job.resolution.key().to_string(),
        name_mode: job.file_name_mode.key().to_string(),
        concurrency: job.concurrency,
        output_dir: job.output_dir.clone(),
        ffmpeg_version: version,
        active_ms: 0,
        tasks,
    }
}

fn persist(shared: &Arc<Shared>) {
    let Some(path) = &shared.manifest else { return };
    let snapshot = match shared.state.lock() {
        Ok(state) => state.session.clone(),
        Err(_) => return,
    };
    let _ = session::save(path, &snapshot);
}

fn task_slot(shared: &Arc<Shared>, slot: usize) -> SavedTask {
    shared
        .state
        .lock()
        .ok()
        .and_then(|s| s.session.tasks.iter().find(|t| t.slot == slot).cloned())
        .expect("batch slot exists")
}

fn update_task(shared: &Arc<Shared>, slot: usize, f: impl FnOnce(&mut SavedTask)) {
    if let Ok(mut state) = shared.state.lock() {
        if let Some(task) = state.session.tasks.iter_mut().find(|t| t.slot == slot) {
            f(task);
        }
    }
}

/// Start a fresh batch, or resume one loaded from a paused/crashed session.
/// The returned receiver yields events until `AllFinished`.
pub fn spawn_batch(mut job: BatchJob, resume: Option<PersistedSession>) -> (BatchControl, Receiver<WorkerEvent>) {
    let (tx, rx) = mpsc::channel();
    let video_args = build_video_args(&job.backend_key, job.quality, job.resolution);
    let manifest = manifest_override();
    let session = match resume {
        Some(saved) => {
            // The manifest is authoritative for a paused batch: a setting
            // changed in the sidebar while paused applies to the next batch.
            job.file_name_mode = FileNameMode::from_key(&saved.name_mode).unwrap_or(job.file_name_mode);
            saved
        }
        None => {
            let version = ffmpeg_version(&job.ffmpeg);
            fresh_session(&job, version)
        }
    };
    let work_root = session::work_root(&session.output_dir, &session.uid);
    let order: Vec<usize> = session
        .tasks
        .iter()
        .filter(|t| matches!(t.state, SavedState::Pending | SavedState::Active))
        .map(|t| t.slot)
        .collect();
    let nonterminal = order.len();
    let shared = Arc::new(Shared {
        job,
        video_args,
        mode: AtomicU8::new(MODE_RUNNING),
        active: Mutex::new(HashMap::new()),
        state: Mutex::new(EngineState { session }),
        order,
        next: AtomicUsize::new(0),
        completed: AtomicUsize::new(0),
        nonterminal,
        work_root,
        manifest,
        tx,
    });
    persist(&shared);
    let coordinator_shared = Arc::clone(&shared);
    let join = std::thread::spawn(move || {
        let shared = coordinator_shared;
        let total = shared.order.len();
        let workers = shared.job.concurrency.clamp(1, 16).min(total.max(1));
        let mut handles = Vec::new();
        for _ in 0..workers {
            let worker_shared = Arc::clone(&shared);
            handles.push(std::thread::spawn(move || worker_loop(worker_shared)));
        }
        for handle in handles {
            let _ = handle.join();
        }
        let mode = shared.mode.load(Ordering::SeqCst);
        let stopped = mode == MODE_STOP;
        let paused = mode == MODE_PAUSE && shared.completed.load(Ordering::SeqCst) < shared.nonterminal;
        if stopped || !paused {
            let _ = fs::remove_dir_all(&shared.work_root);
            let base = Path::new(&shared.job.output_dir).join(".av1-batch-converter");
            let _ = fs::remove_dir(base.join("work"));
            let _ = fs::remove_dir(base);
            if let Some(path) = &shared.manifest {
                session::remove(path);
            }
        } else {
            persist(&shared);
        }
        let _ = shared.tx.send(WorkerEvent::AllFinished {
            batch_id: shared.job.batch_id,
            stopped,
            paused,
        });
    });
    (BatchControl { shared: Arc::clone(&shared), join: Some(join) }, rx)
}

fn worker_loop(shared: Arc<Shared>) {
    loop {
        if shared.mode.load(Ordering::SeqCst) != MODE_RUNNING {
            break;
        }
        let pos = shared.next.fetch_add(1, Ordering::SeqCst);
        if pos >= shared.order.len() {
            break;
        }
        let slot = shared.order[pos];
        run_one(&shared, slot);
    }
}

fn read_all_lines<R: std::io::Read>(reader: R) -> Vec<String> {
    let mut out = Vec::new();
    let mut buf = BufReader::new(reader);
    let mut line = Vec::new();
    loop {
        line.clear();
        match buf.read_until(b'\n', &mut line) {
            Ok(0) => break,
            Ok(_) => {
                let text = String::from_utf8_lossy(&line);
                out.push(text.trim_end_matches(['\r', '\n']).to_string());
            }
            Err(_) => break,
        }
    }
    out
}

/// Publish a finished encode at its final name without ever replacing an
/// existing file. The work file always lives beside the final one, so a hard
/// link either creates the final name atomically or fails; on file systems
/// without hard links Windows falls back to a non-replacing MoveFileExW.
fn publish_finished(work_path: &Path, final_path: &Path) -> std::io::Result<()> {
    use std::io::ErrorKind;
    match fs::hard_link(work_path, final_path) {
        Ok(()) => {
            let _ = fs::remove_file(work_path);
            Ok(())
        }
        Err(err) if err.kind() == ErrorKind::AlreadyExists => Err(err),
        Err(link_err) => move_without_replacing(work_path, final_path).map_err(|_| link_err),
    }
}

#[cfg(windows)]
fn move_without_replacing(from: &Path, to: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    extern "system" {
        fn MoveFileExW(existing: *const u16, nw: *const u16, flags: u32) -> i32;
    }
    fn wide(path: &Path) -> Vec<u16> {
        let raw: Vec<u16> = path.as_os_str().encode_wide().collect();
        let mut out: Vec<u16> = Vec::with_capacity(raw.len() + 8);
        let bs = b'\\' as u16;
        let already_verbatim = raw.len() >= 4 && raw[0] == bs && raw[1] == bs && (raw[2] == b'?' as u16 || raw[2] == b'.' as u16);
        if raw.len() >= 248 && !already_verbatim {
            if raw[0] == bs && raw[1] == bs {
                out.extend("\\\\?\\UNC\\".encode_utf16());
                out.extend_from_slice(&raw[2..]);
            } else {
                out.extend("\\\\?\\".encode_utf16());
                out.extend_from_slice(&raw);
            }
        } else {
            out.extend_from_slice(&raw);
        }
        out.push(0);
        out
    }
    let from_w = wide(from);
    let to_w = wide(to);
    let ok = unsafe { MoveFileExW(from_w.as_ptr(), to_w.as_ptr(), 0) };
    if ok != 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

#[cfg(not(windows))]
fn move_without_replacing(_from: &Path, _to: &Path) -> std::io::Result<()> {
    Err(std::io::Error::new(std::io::ErrorKind::Unsupported, "cannot publish without hard links"))
}

fn emit_finished(shared: &Arc<Shared>, slot: usize, outcome: FileOutcome) {
    let _ = shared.tx.send(WorkerEvent::FileFinished { batch_id: shared.job.batch_id, idx: slot, outcome });
}

fn mark_terminal(shared: &Arc<Shared>, slot: usize, state: SavedState, detail: Option<String>) {
    update_task(shared, slot, |t| {
        t.state = state;
        t.detail = detail;
    });
    shared.completed.fetch_add(1, Ordering::SeqCst);
    persist(shared);
}

fn cleanup_task_files(task: &SavedTask, output_dir: &str) {
    let _ = fs::remove_file(&task.work_path);
    session::remove_work_dir(Path::new(&task.work_dir), output_dir);
}

fn fail_task(shared: &Arc<Shared>, task: &SavedTask, kind: FailKind, detail: String, row_detail: String) {
    cleanup_task_files(task, &shared.job.output_dir);
    mark_terminal(shared, task.slot, SavedState::Failed, Some(row_detail));
    emit_finished(shared, task.slot, FileOutcome::Failed { kind, detail });
}

fn paused_outcome(checkpoint: &TaskCheckpoint, total: Option<f64>) -> FileOutcome {
    let pct = match total {
        Some(t) if t > 0.0 && checkpoint.boundary > 0.0 => Some((checkpoint.boundary / t * 100.0).clamp(0.0, 100.0)),
        _ => None,
    };
    FileOutcome::Paused { boundary: checkpoint.boundary, pct }
}

fn emit_paused(shared: &Arc<Shared>, slot: usize, checkpoint: &TaskCheckpoint, total: Option<f64>) {
    let saved_state = if checkpoint.boundary > 0.0 || checkpoint.audio_done { SavedState::Active } else { SavedState::Pending };
    update_task(shared, slot, |t| {
        t.checkpoint = checkpoint.clone();
        t.state = saved_state;
        t.duration = total.or(t.duration);
    });
    persist(shared);
    emit_finished(shared, slot, paused_outcome(checkpoint, total));
}

fn video_complete(total: Option<f64>, boundary: f64) -> bool {
    match total {
        Some(t) if t > 0.0 => boundary >= t - 0.05,
        _ => false,
    }
}

/// Verify the saved checkpoint prefix. A missing, changed or truncated part
/// invalidates it and everything after it; the returned checkpoint is what the
/// encoder may safely continue from. Never trust file names in the manifest
/// without checking they stay beneath this task's work folder.
fn validated_checkpoint(task: &SavedTask) -> TaskCheckpoint {
    let work_dir = Path::new(&task.work_dir);
    let mut out = task.checkpoint.clone();
    let audio_path = work_dir.join("audio.m4a");
    if out.audio_absent {
        // A confirmed video-only source never owns an audio.m4a. Do not let an
        // unrelated leftover file turn the absent marker into an audio pass.
        out.audio_done = false;
        out.audio_bytes = 0;
        let _ = fs::remove_file(&audio_path);
    } else {
        let audio_ok = out.audio_done
            && out.audio_bytes > 0
            && fs::metadata(&audio_path).map(|m| m.is_file() && m.len() == out.audio_bytes).unwrap_or(false);
        if !audio_ok {
            out.audio_done = false;
            out.audio_bytes = 0;
            let _ = fs::remove_file(&audio_path);
        }
    }
    let mut kept: Vec<RunRecord> = Vec::new();
    let mut boundary = 0.0f64;
    for run in &out.runs {
        if (run.global_start - boundary).abs() > 0.002 || run.parts.is_empty() || run.local_end <= 0.0 {
            break;
        }
        let mut ok = true;
        let mut prev_end = 0.0f64;
        for part in &run.parts {
            let rel = Path::new(&part.name);
            let safe = !rel.is_absolute()
                && rel.components().all(|c| matches!(c, std::path::Component::Normal(_)))
                && !part.name.contains('\\');
            let full = work_dir.join(rel);
            let valid = safe
                && (part.start - prev_end).abs() < 0.002
                && part.end >= part.start
                && fs::metadata(&full)
                    .map(|m| m.is_file() && m.len() == part.bytes && m.len() > 0 && session::mtime_ms(&m) == part.mtime_ms)
                    .unwrap_or(false);
            if !valid {
                ok = false;
                break;
            }
            prev_end = part.end;
        }
        if !ok || (prev_end - run.local_end).abs() > 0.002 {
            break;
        }
        boundary = run.global_start + run.local_end;
        kept.push(run.clone());
    }
    out.runs = kept;
    out.boundary = boundary;
    out
}

/// Encode one file: verify/resume checkpoint, AAC once if needed, loop video
/// runs until natural EOF or pause, then assemble and publish.
fn run_one(shared: &Arc<Shared>, slot: usize) {
    let batch_id = shared.job.batch_id;
    let task = task_slot(shared, slot);
    let _ = shared.tx.send(WorkerEvent::FileStarted { batch_id, idx: slot });
    if shared.mode.load(Ordering::SeqCst) == MODE_STOP {
        emit_finished(shared, slot, FileOutcome::Canceled);
        return;
    }
    if shared.mode.load(Ordering::SeqCst) == MODE_PAUSE {
        emit_paused(shared, slot, &task.checkpoint, task.duration);
        return;
    }

    // The source and the FFmpeg build must be the same ones the saved parts
    // came from. Fresh tasks have no parts and pass trivially.
    let has_saved_parts = !task.checkpoint.runs.is_empty() || task.checkpoint.audio_done;
    if has_saved_parts {
        let live_version = ffmpeg_version(&shared.job.ffmpeg);
        let meta_ok = fs::metadata(&task.source)
            .map(|m| m.is_file() && m.len() == task.source_len && session::mtime_ms(&m) == task.source_mtime_ms)
            .unwrap_or(false);
        if !meta_ok {
            let msg = "source file is missing or changed since this batch started".to_string();
            fail_task(shared, &task, FailKind::Exit(1), msg.clone(), msg);
            return;
        }
        if live_version != shared.state.lock().map(|s| s.session.ffmpeg_version.clone()).unwrap_or_default() {
            let msg = "FFmpeg changed since this batch started; saved segments cannot be joined safely".to_string();
            fail_task(shared, &task, FailKind::Exit(1), msg.clone(), msg);
            return;
        }
    }

    let work_dir = PathBuf::from(&task.work_dir);
    if let Err(err) = fs::create_dir_all(&work_dir) {
        let msg = format!("cannot create work folder {}: {err}", work_dir.display());
        fail_task(shared, &task, FailKind::SpawnOther(msg.clone()), msg.clone(), msg);
        return;
    }
    let audio_path = work_dir.join("audio.m4a");
    let mut ckpt = validated_checkpoint(&task);

    // One input scan supplies both the duration and whether an audio pass is
    // needed at all. Sources with only a video stream are valid: asking FFmpeg
    // to encode AAC from them fails with "Output file does not contain any
    // stream", which used to reject silent clips before video encoding began.
    let info = probe_media(&shared.job.ffmpeg, &task.source);
    let total = task.duration.or_else(|| info.as_ref().and_then(|m| m.duration));
    if !ckpt.audio_done {
        if let Some(media) = &info {
            ckpt.audio_absent = media.audio_streams == 0;
        }
    } else {
        ckpt.audio_absent = false;
    }
    update_task(shared, slot, |t| {
        t.duration = total;
        t.state = SavedState::Active;
        t.checkpoint = ckpt.clone();
    });
    persist(shared);

    // ---------------------------------------------------------- audio once
    if !ckpt.audio_absent && !ckpt.audio_done {
        if shared.mode.load(Ordering::SeqCst) != MODE_RUNNING {
            if shared.mode.load(Ordering::SeqCst) == MODE_STOP {
                emit_finished(shared, slot, FileOutcome::Canceled);
            } else {
                emit_paused(shared, slot, &ckpt, total);
            }
            return;
        }
        let args = audio_command(&shared.job.ffmpeg, &task.source, shared.job.quality, &audio_path.to_string_lossy());
        let mut cmd = command_with_no_window(&args[0]);
        cmd.args(&args[1..]);
        cmd.current_dir(&work_dir);
        cmd.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped());
        let mut child: Child = match cmd.spawn() {
            Ok(c) => c,
            Err(err) => {
                let kind = if err.kind() == std::io::ErrorKind::NotFound {
                    FailKind::SpawnMissing
                } else {
                    FailKind::SpawnOther(err.to_string())
                };
                fail_task(shared, &task, kind, String::new(), err.to_string());
                return;
            }
        };
        let pid = child.id();
        register_child(shared, pid, child.stdin.take(), true);
        let stderr_pipe = child.stderr.take();
        let err_thread = std::thread::spawn(move || stderr_pipe.map(read_all_lines).unwrap_or_default());
        let status = child.wait();
        unregister_child(shared, pid);
        let errs = err_thread.join().unwrap_or_default();
        let mode = shared.mode.load(Ordering::SeqCst);
        if mode == MODE_STOP {
            let _ = fs::remove_file(&audio_path);
            emit_finished(shared, slot, FileOutcome::Canceled);
            return;
        }
        let code = status.ok().and_then(|s| s.code()).unwrap_or(-1);
        let audio_ok = fs::metadata(&audio_path).map(|m| m.len() > 0).unwrap_or(false);
        if code == 0 && audio_ok {
            let len = fs::metadata(&audio_path).map(|m| m.len()).unwrap_or(0);
            ckpt.audio_done = true;
            ckpt.audio_bytes = len;
            update_task(shared, slot, |t| {
                t.checkpoint = ckpt.clone();
                t.state = SavedState::Active;
            });
            persist(shared);
        } else if mode == MODE_PAUSE || code == 0 {
            let _ = fs::remove_file(&audio_path);
            emit_paused(shared, slot, &ckpt, total);
            return;
        } else {
            let _ = fs::remove_file(&audio_path);
            let detail = errs.join("\n").trim().to_string();
            fail_task(shared, &task, FailKind::Exit(code), detail.clone(), detail);
            return;
        }
    }

    // ------------------------------------------------------- resumable video
    loop {
        if shared.mode.load(Ordering::SeqCst) == MODE_STOP {
            emit_finished(shared, slot, FileOutcome::Canceled);
            return;
        }
        if video_complete(total, ckpt.boundary) && ckpt.boundary > 0.0 {
            break;
        }
        if shared.mode.load(Ordering::SeqCst) == MODE_PAUSE {
            emit_paused(shared, slot, &ckpt, total);
            return;
        }
        let run_index = ckpt.next_run_index();
        let run_name = format!("run_{run_index:03}");
        let run_dir = work_dir.join(&run_name);
        let _ = fs::remove_dir_all(&run_dir);
        if let Err(err) = fs::create_dir_all(&run_dir) {
            let msg = format!("cannot create segment folder: {err}");
            fail_task(shared, &task, FailKind::SpawnOther(msg.clone()), msg.clone(), msg);
            return;
        }
        let list_path = run_dir.join("list.csv");
        let start = if ckpt.boundary > 0.0 { Some(ckpt.boundary) } else { None };
        let args = video_run_command(
            &shared.job.ffmpeg,
            &task.source,
            &shared.video_args,
            start,
            &run_dir.to_string_lossy(),
            &list_path.to_string_lossy(),
        );
        let mut cmd = command_with_no_window(&args[0]);
        cmd.args(&args[1..]);
        cmd.current_dir(&work_dir);
        cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child: Child = match cmd.spawn() {
            Ok(c) => c,
            Err(err) => {
                let kind = if err.kind() == std::io::ErrorKind::NotFound {
                    FailKind::SpawnMissing
                } else {
                    FailKind::SpawnOther(err.to_string())
                };
                fail_task(shared, &task, kind, String::new(), err.to_string());
                return;
            }
        };
        let pid = child.id();
        register_child(shared, pid, child.stdin.take(), true);
        let stderr_pipe = child.stderr.take();
        let stderr_thread = std::thread::spawn(move || stderr_pipe.map(read_all_lines).unwrap_or_default());

        let mut tracker = ProgressTracker::with_total(None);
        let mut errors: Vec<String> = Vec::new();
        let mut last_key: Option<i64> = None;
        let mut smooth_eta: Option<f64> = None;
        let started = Instant::now();
        let boundary_start = ckpt.boundary;
        if let Some(stdout) = child.stdout.take() {
            let mut reader = BufReader::new(stdout);
            let mut raw = Vec::new();
            loop {
                raw.clear();
                match reader.read_until(b'\n', &mut raw) {
                    Ok(0) => break,
                    Ok(_) => {
                        let text = String::from_utf8_lossy(&raw);
                        let line = text.trim_end_matches(['\r', '\n']);
                        let (_, local) = tracker.feed(line);
                        if local > 0.0 || line.starts_with("out_time") {
                            let global_pos = boundary_start + local;
                            let pct = match total {
                                Some(t) if t > 0.0 => Some((global_pos / t * 100.0).clamp(0.0, 100.0)),
                                _ => None,
                            };
                            let key = (global_pos * 10.0).round() as i64;
                            if last_key != Some(key) {
                                last_key = Some(key);
                                let eta = match total {
                                    Some(t) if t > 0.0 && local > 0.0 => {
                                        let elapsed = started.elapsed().as_secs_f64();
                                        if elapsed > 0.05 {
                                            let speed = local / elapsed;
                                            let raw_eta = (t - global_pos).max(0.0) / speed.max(1e-9);
                                            let value = match smooth_eta {
                                                Some(prev) if elapsed > 2.0 => prev * 0.65 + raw_eta * 0.35,
                                                _ => raw_eta,
                                            };
                                            smooth_eta = Some(value);
                                            Some(value)
                                        } else {
                                            None
                                        }
                                    }
                                    _ => None,
                                };
                                let _ = shared.tx.send(WorkerEvent::FileProgress {
                                    batch_id,
                                    idx: slot,
                                    pct,
                                    eta,
                                    position: global_pos,
                                });
                            }
                        } else if !line.is_empty()
                            && !line.contains("Duration:")
                            && !PROTOCOL_PREFIXES.iter().any(|p| line.starts_with(p))
                        {
                            errors.push(line.to_string());
                        }
                    }
                    Err(_) => break,
                }
            }
        }
        let status = child.wait();
        unregister_child(shared, pid);
        let stderr_lines = stderr_thread.join().unwrap_or_default();
        for line in &stderr_lines {
            if !line.trim().is_empty() {
                errors.push(line.clone());
            }
        }
        let mode = shared.mode.load(Ordering::SeqCst);
        let code = status.ok().and_then(|s| s.code()).unwrap_or(-1);

        // Trust only a contiguous prefix of closed, non-empty segment files.
        let mut parts: Vec<PartRecord> = Vec::new();
        if let Ok(text) = fs::read_to_string(&list_path) {
            let mut prev_end = 0.0f64;
            for (name, start_t, end_t) in parse_segment_list(&text) {
                if (start_t - prev_end).abs() > 0.002 || end_t <= start_t {
                    break;
                }
                let full = run_dir.join(&name);
                let Ok(meta) = fs::metadata(&full) else { break };
                if !meta.is_file() || meta.len() == 0 {
                    break;
                }
                parts.push(PartRecord {
                    name: format!("{run_name}/{name}"),
                    start: start_t,
                    end: end_t,
                    bytes: meta.len(),
                    mtime_ms: session::mtime_ms(&meta),
                });
                prev_end = end_t;
            }
        }
        let had_parts = !parts.is_empty();
        if had_parts {
            let local_end = parts.last().map(|p| p.end).unwrap_or(0.0);
            ckpt.runs.push(RunRecord { index: run_index, global_start: boundary_start, local_end, parts });
            ckpt.boundary = boundary_start + local_end;
            update_task(shared, slot, |t| {
                t.checkpoint = ckpt.clone();
                t.state = SavedState::Active;
            });
            persist(shared);
        }
        if mode == MODE_STOP {
            emit_finished(shared, slot, FileOutcome::Canceled);
            return;
        }
        if mode == MODE_PAUSE {
            if code == 0 && video_complete(total, ckpt.boundary) {
                // It flushed all the way to the end: finishing is harmless and
                // final assembly is explicitly allowed during a pause.
                break;
            }
            emit_paused(shared, slot, &ckpt, total);
            return;
        }
        if code != 0 {
            let detail = errors.join("\n").trim().to_string();
            fail_task(shared, &task, FailKind::Exit(code), detail.clone(), detail);
            return;
        }
        if !had_parts {
            let msg = "ffmpeg finished without producing a usable video segment".to_string();
            fail_task(shared, &task, FailKind::Exit(code), msg.clone(), msg);
            return;
        }
        // Exit code 0 without a pause request means natural EOF, regardless of
        // whether the container duration was one rounding tick longer.
        break;
    }

    // --------------------------------------------------- final assembly/publish
    let _ = shared.tx.send(WorkerEvent::FileFinalizing { batch_id, idx: slot });
    let mut concat = String::from("ffconcat version 1.0\n");
    for part in ckpt.parts() {
        concat.push_str(&format!("file '{}'\n", part.1.name));
    }
    let concat_path = work_dir.join("video.ffconcat");
    if let Err(err) = fs::write(&concat_path, concat) {
        let msg = format!("cannot write concat list: {err}");
        fail_task(shared, &task, FailKind::SpawnOther(msg.clone()), msg.clone(), msg);
        return;
    }
    let _ = fs::remove_file(&task.work_path);
    let audio_for_output = if ckpt.audio_absent { None } else { Some(audio_path.to_string_lossy()) };
    let args = finalize_command(
        &shared.job.ffmpeg,
        &concat_path.to_string_lossy(),
        audio_for_output.as_deref(),
        &task.work_path,
    );
    let mut cmd = command_with_no_window(&args[0]);
    cmd.args(&args[1..]);
    cmd.current_dir(&work_dir);
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
    let mut child: Child = match cmd.spawn() {
        Ok(c) => c,
        Err(err) => {
            let kind = if err.kind() == std::io::ErrorKind::NotFound {
                FailKind::SpawnMissing
            } else {
                FailKind::SpawnOther(err.to_string())
            };
            fail_task(shared, &task, kind, String::new(), err.to_string());
            return;
        }
    };
    let pid = child.id();
    register_child(shared, pid, None, false);
    let stderr_pipe = child.stderr.take();
    let err_thread = std::thread::spawn(move || stderr_pipe.map(read_all_lines).unwrap_or_default());
    let status = child.wait();
    unregister_child(shared, pid);
    let errs = err_thread.join().unwrap_or_default();
    if shared.mode.load(Ordering::SeqCst) == MODE_STOP {
        let _ = fs::remove_file(&task.work_path);
        emit_finished(shared, slot, FileOutcome::Canceled);
        return;
    }
    let code = status.ok().and_then(|s| s.code()).unwrap_or(-1);
    let assembled_ok = code == 0 && fs::metadata(&task.work_path).map(|m| m.len() > 0).unwrap_or(false);
    if !assembled_ok {
        let detail = errs.join("\n").trim().to_string();
        fail_task(shared, &task, FailKind::Exit(code), detail.clone(), detail);
        return;
    }

    // Never overwrite. If the planned name was created by someone else while
    // this task was encoding or paused, choose another free destination
    // instead of throwing away finished work: Original mode numbers (2), (3)…;
    // RandomSuffix mode keeps the base name and rolls a fresh letter suffix.
    // Hard-link publication stays atomic, so even losing a race on the next
    // candidate only causes another free-name lookup.
    let mut actual_final = task.final_path.clone();
    let mut published = publish_finished(Path::new(&task.work_path), Path::new(&actual_final));
    let mut retries = 0usize;
    while let Err(err) = &published {
        if err.kind() != std::io::ErrorKind::AlreadyExists || retries >= 64 {
            break;
        }
        retries += 1;
        let Some(name) = Path::new(&actual_final).file_name().map(|n| n.to_string_lossy().into_owned()) else { break };
        let parent = Path::new(&actual_final).parent().map(|p| p.to_path_buf()).unwrap_or_else(|| PathBuf::from(&shared.job.output_dir));
        let planned_name = Path::new(&task.final_path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or(name);
        let (next_final, _) = naming::next_free_output_path(&parent, &planned_name, &task.source, shared.job.file_name_mode);
        actual_final = next_final.to_string_lossy().into_owned();
        published = publish_finished(Path::new(&task.work_path), &next_final);
    }
    match published {
        Ok(()) => {
            update_task(shared, slot, |t| {
                t.final_path = actual_final.clone();
                t.checkpoint = ckpt.clone();
                t.state = SavedState::Done;
                t.detail = None;
            });
            shared.completed.fetch_add(1, Ordering::SeqCst);
            session::remove_work_dir(&work_dir, &shared.job.output_dir);
            persist(shared);
            emit_finished(shared, slot, FileOutcome::Done { final_path: actual_final });
        }
        Err(err) => {
            let msg = err.to_string();
            fail_task(shared, &task, FailKind::Replace(msg.clone()), String::new(), msg);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{publish_finished, validated_checkpoint};
    use crate::session::{self, PartRecord, RunRecord, SavedState, SavedTask, TaskCheckpoint};
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU32, Ordering};

    fn scratch(tag: &str) -> PathBuf {
        static N: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!(
            "av1bc-worker-{}-{}-{}",
            std::process::id(),
            tag,
            N.fetch_add(1, Ordering::SeqCst)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn publish_moves_finished_work_to_final_name() {
        let dir = scratch("ok");
        let work = dir.join("clip.mp4.av1part");
        let fin = dir.join("clip.mp4");
        fs::write(&work, b"finished-av1").unwrap();
        publish_finished(&work, &fin).unwrap();
        assert_eq!(fs::read(&fin).unwrap(), b"finished-av1");
        assert!(!work.exists());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn publish_never_overwrites_an_existing_final() {
        let dir = scratch("exists");
        let work = dir.join("clip.mp4.av1part");
        let fin = dir.join("clip.mp4");
        fs::write(&fin, b"older-output").unwrap();
        fs::write(&work, b"newer-output").unwrap();
        let err = publish_finished(&work, &fin).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read(&fin).unwrap(), b"older-output");
        assert_eq!(fs::read(&work).unwrap(), b"newer-output");
        let _ = fs::remove_file(&work);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn publish_handles_unicode_names() {
        let dir = scratch("unicode");
        let work = dir.join("旅行 影片 (2).mp4.av1part");
        let fin = dir.join("旅行 影片 (2).mp4");
        fs::write(&work, b"video").unwrap();
        publish_finished(&work, &fin).unwrap();
        assert_eq!(fs::read(&fin).unwrap(), b"video");
        let _ = fs::remove_dir_all(dir);
    }

    fn saved_task_with_part(dir: &std::path::Path, tamper: bool) -> SavedTask {
        let run_dir = dir.join("run_000");
        fs::create_dir_all(&run_dir).unwrap();
        let part = run_dir.join("seg_00000.mp4");
        fs::write(&part, b"video-bytes").unwrap();
        let meta = fs::metadata(&part).unwrap();
        let mtime = session::mtime_ms(&meta);
        if tamper {
            fs::write(&part, b"corrupted").unwrap();
        }
        SavedTask {
            slot: 0,
            source: String::new(),
            final_path: String::new(),
            work_path: String::new(),
            work_dir: dir.to_string_lossy().into_owned(),
            source_len: 0,
            source_mtime_ms: 0,
            duration: Some(10.0),
            state: SavedState::Active,
            checkpoint: TaskCheckpoint {
                audio_done: false,
                audio_absent: false,
                audio_bytes: 0,
                boundary: 4.0,
                runs: vec![RunRecord {
                    index: 0,
                    global_start: 0.0,
                    local_end: 4.0,
                    parts: vec![PartRecord { name: "run_000/seg_00000.mp4".into(), start: 0.0, end: 4.0, bytes: meta.len(), mtime_ms: mtime }],
                }],
            },
            detail: None,
        }
    }

    #[test]
    fn valid_checkpoint_survives_restart() {
        let dir = scratch("ckpt-ok");
        let task = saved_task_with_part(&dir, false);
        let ckpt = validated_checkpoint(&task);
        assert_eq!(ckpt.boundary, 4.0);
        assert_eq!(ckpt.runs.len(), 1);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn silent_checkpoint_survives_without_an_audio_file_or_an_absent_marker_is_not_invented() {
        let dir = scratch("ckpt-silent");
        let mut task = saved_task_with_part(&dir, false);
        task.checkpoint.audio_absent = true;
        task.checkpoint.audio_done = true;
        let ckpt = validated_checkpoint(&task);
        assert!(ckpt.audio_absent && !ckpt.audio_done, "absent marker stays authoritative");
        assert_eq!(ckpt.boundary, 4.0, "video parts remain resumable");

        let mut audio_task = saved_task_with_part(&dir, false);
        audio_task.checkpoint.audio_done = true;
        audio_task.checkpoint.audio_bytes = 10;
        let ckpt = validated_checkpoint(&audio_task);
        assert!(!ckpt.audio_absent && !ckpt.audio_done, "legacy manifests still require their audio track");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn changed_or_missing_parts_are_not_trusted() {
        let dir = scratch("ckpt-bad");
        let task = saved_task_with_part(&dir, true);
        let ckpt = validated_checkpoint(&task);
        assert_eq!(ckpt.boundary, 0.0);
        assert!(ckpt.runs.is_empty());
        fs::remove_dir_all(dir.join("run_000")).unwrap();
        let ckpt = validated_checkpoint(&task);
        assert_eq!(ckpt.boundary, 0.0);
        let _ = fs::remove_dir_all(dir);
    }
}