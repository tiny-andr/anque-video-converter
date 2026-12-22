//! The batch engine: whole-batch, in-session pause by freezing FFmpeg children.
//!
//! Each task encodes its template's audio once, then video through FFmpeg's
//! standard segment muxer, and finally stream-copies the segments plus audio
//! into the template's public container. Pause does not ask FFmpeg to flush or close anything: it suspends the
//! live encoder processes and every worker waits before it may start another
//! child. Resume unfreezes those same processes, so encoder state, buffered
//! frames and progress stay intact. Stop terminates the children and discards
//! unfinished work. Pause state is intentionally memory-only; quitting or a
//! crash loses unfinished work.

use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU8, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::ffmpeg::{
    audio_command_processed, audio_command_processed_reporting, audio_export_command, audio_export_preserving_command,
    command_with_no_window, copy_video_mux_command, finalize_command_with_subtitles, parse_media_banner,
    parse_segment_list, remux_command, video_run_command_for, video_trim_command_for, MediaInfo,
};
use crate::formats::{build_video_args_for, FileNameMode, OutputTemplate, ProResProfile, Quality, Resolution};
use crate::naming;
use crate::p0::{sidecar_audio_path, with_frame_trim, AudioFormat, OutputContent, TaskExtras};
use crate::progress::ProgressTracker;

/// Settings latched when a batch starts; changing pickers mid-batch only
/// affects the next batch.
#[derive(Clone, Debug)]
pub struct BatchJob {
    pub batch_id: u64,
    pub ffmpeg: String,
    pub backend_key: String,
    /// Output template latched for the whole batch: video codec, container and
    /// audio codec. Drives extension, audio pass, segments and final muxer.
    pub template: &'static OutputTemplate,
    pub quality: Quality,
    /// ProRes profile latched alongside the lossy quality tier. Only consulted
    /// when the template's video codec is ProRes.
    pub prores_profile: ProResProfile,
    pub resolution: Resolution,
    /// Latched filename mode; only needed if a finished output loses its
    /// planned name at publish time and must choose a fresh destination.
    pub file_name_mode: FileNameMode,
    pub concurrency: usize,
    pub output_dir: String,
    pub sources: Vec<String>,
    /// Final destination for each source, in the same order as `sources`.
    pub finals: Vec<String>,
    /// P0 batch recipe. `FullVideo` + defaults is the original behaviour.
    pub output_content: OutputContent,
    pub audio_format: AudioFormat,
    pub remux_only: bool,
    pub loudness: bool,
    /// Separate-only fast path: copy the source video stream instead of
    /// encoding it. Audio (muxed template track and standalone sidecar) is
    /// processed exactly as before. Always false for other content kinds.
    pub copy_video_stream: bool,
    /// One entry per source; missing entries are treated as defaults.
    pub extras: Vec<TaskExtras>,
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
}

#[derive(Clone, Debug)]
pub enum WorkerEvent {
    FileStarted { batch_id: u64, idx: usize },
    FileProgress { batch_id: u64, idx: usize, pct: Option<f64>, eta: Option<f64>, position: f64 },
    /// The video is complete and FFmpeg is assembling the final container.
    /// The task is not done until it is published and a `Done` outcome arrives.
    FileFinalizing { batch_id: u64, idx: usize },
    FileFinished { batch_id: u64, idx: usize, outcome: FileOutcome },
    AllFinished { batch_id: u64, stopped: bool },
}

// ------------------------------------------------------- OS process freezing

#[cfg(windows)]
mod process_control {
    use std::ffi::c_void;
    use std::io;

    #[link(name = "kernel32")]
    extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut c_void;
        fn TerminateProcess(handle: *mut c_void, code: u32) -> i32;
        fn GetExitCodeProcess(handle: *mut c_void, code: *mut u32) -> i32;
        fn CloseHandle(handle: *mut c_void) -> i32;
    }

    // NtSuspendProcess/NtResumeProcess are ntdll's process-wide suspend pair.
    // They are not a documented Win32 contract; they are the same mechanism
    // used by open-source FFmpeg front-ends for in-session pause/resume.
    #[link(name = "ntdll")]
    extern "system" {
        fn NtSuspendProcess(process: *mut c_void) -> i32;
        fn NtResumeProcess(process: *mut c_void) -> i32;
    }

    const PROCESS_TERMINATE: u32 = 0x0001;
    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
    const PROCESS_SUSPEND_RESUME: u32 = 0x0800;
    const STILL_ACTIVE: u32 = 259;

    struct Handle(*mut c_void);
    impl Drop for Handle {
        fn drop(&mut self) {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }

    fn open(pid: u32, access: u32) -> io::Result<Handle> {
        let raw = unsafe { OpenProcess(access, 0, pid) };
        if raw.is_null() {
            Err(io::Error::last_os_error())
        } else {
            Ok(Handle(raw))
        }
    }

    fn apply(pid: u32, resume: bool) -> Result<(), String> {
        let handle = open(pid, PROCESS_SUSPEND_RESUME).map_err(|e| format!("OpenProcess({pid}): {e}"))?;
        let status = unsafe { if resume { NtResumeProcess(handle.0) } else { NtSuspendProcess(handle.0) } };
        if status >= 0 {
            Ok(())
        } else {
            Err(format!("{} failed with NTSTATUS 0x{:08X}", if resume { "NtResumeProcess" } else { "NtSuspendProcess" }, status as u32))
        }
    }

    pub fn suspend(pid: u32) -> Result<(), String> {
        apply(pid, false)
    }

    pub fn resume(pid: u32) -> Result<(), String> {
        apply(pid, true)
    }

    pub fn is_alive(pid: u32) -> bool {
        let Ok(handle) = open(pid, PROCESS_QUERY_LIMITED_INFORMATION) else { return false };
        let mut code = 0u32;
        let ok = unsafe { GetExitCodeProcess(handle.0, &mut code) };
        ok != 0 && code == STILL_ACTIVE
    }

    pub fn terminate(pid: u32) {
        if let Ok(handle) = open(pid, PROCESS_TERMINATE) {
            unsafe {
                TerminateProcess(handle.0, 1);
            }
        }
    }
}

#[cfg(not(windows))]
mod process_control {
    // The shipping application is a native Windows build. Keep the engine
    // compiling elsewhere, but never claim a pause that did not happen.
    pub fn suspend(_pid: u32) -> Result<(), String> {
        Err("process suspension is only implemented on Windows".into())
    }
    pub fn resume(_pid: u32) -> Result<(), String> {
        Err("process suspension is only implemented on Windows".into())
    }
    pub fn is_alive(_pid: u32) -> bool {
        false
    }
    pub fn terminate(_pid: u32) {}
}

const MODE_RUNNING: u8 = 0;
const MODE_PAUSED: u8 = 1;
const MODE_STOP: u8 = 2;

struct ActiveChild {
    suspended: bool,
}

#[derive(Default)]
struct ActiveSet {
    children: HashMap<u32, ActiveChild>,
    /// Total time this batch has spent frozen, excluding an ongoing pause.
    frozen_total: Duration,
    frozen_since: Option<Instant>,
}

impl ActiveSet {
    fn frozen_now(&self) -> Duration {
        self.frozen_total + self.frozen_since.map(|t| t.elapsed()).unwrap_or_default()
    }
}

struct Shared {
    job: BatchJob,
    video_args: Vec<String>,
    mode: AtomicU8,
    /// Serializes every mode transition against child creation/registration.
    /// While it is held, a child cannot slip between spawn and suspension.
    active: Mutex<ActiveSet>,
    /// Workers wait here while paused or while deciding whether to claim work.
    gate: Condvar,
    order: Vec<usize>,
    next: AtomicUsize,
    work_root: PathBuf,
    tx: Sender<WorkerEvent>,
}

/// Handle the UI keeps for the lifetime of a running or paused batch.
/// Dropping it while work is unfinished stops all children and joins the
/// coordinator, so closing the app cannot intentionally orphan a frozen
/// encoder. Stop does not wait; completion is reported by `AllFinished`.
pub struct BatchControl {
    shared: Arc<Shared>,
    join: Option<JoinHandle<()>>,
}

fn lock_active(shared: &Arc<Shared>) -> MutexGuard<'_, ActiveSet> {
    shared.active.lock().unwrap_or_else(|e| e.into_inner())
}

impl BatchControl {
    /// Freeze every live FFmpeg child and prevent workers from starting more.
    /// Returns only after the suspend calls for the current batch have returned.
    pub fn pause(&self) -> Result<(), String> {
        let mut active = lock_active(&self.shared);
        if self.shared.mode.load(Ordering::SeqCst) != MODE_RUNNING {
            return Err("the batch is not running".into());
        }
        // Holding `active` makes this transition atomic with respect to
        // spawn_tracked: either that child is already in the map, or it will
        // observe PAUSED and wait before spawning.
        self.shared.mode.store(MODE_PAUSED, Ordering::SeqCst);
        let mut suspended_now: Vec<u32> = Vec::new();
        let mut failure: Option<String> = None;
        for (pid, child) in active.children.iter_mut() {
            if child.suspended {
                continue;
            }
            match process_control::suspend(*pid) {
                Ok(()) => {
                    child.suspended = true;
                    suspended_now.push(*pid);
                }
                // The encoder may have exited naturally just before the click;
                // its already-finished result is handled normally by its worker.
                Err(_) if !process_control::is_alive(*pid) => {}
                Err(err) => {
                    failure = Some(err);
                    break;
                }
            }
        }
        if let Some(err) = failure {
            // All-or-nothing: never leave a half-frozen batch labelled Paused.
            for pid in suspended_now {
                if let Some(child) = active.children.get_mut(&pid) {
                    let _ = process_control::resume(pid);
                    child.suspended = false;
                }
            }
            self.shared.mode.store(MODE_RUNNING, Ordering::SeqCst);
            self.shared.gate.notify_all();
            return Err(err);
        }
        active.frozen_since = Some(Instant::now());
        Ok(())
    }

    /// Unfreeze the exact processes that `pause` suspended. No encoder is
    /// restarted and no progress is recomputed.
    pub fn resume(&self) -> Result<(), String> {
        let mut active = lock_active(&self.shared);
        if self.shared.mode.load(Ordering::SeqCst) != MODE_PAUSED {
            return Err("the batch is not paused".into());
        }
        let mut resumed_now: Vec<u32> = Vec::new();
        for (pid, child) in active.children.iter_mut() {
            if !child.suspended {
                continue;
            }
            match process_control::resume(*pid) {
                Ok(()) => {
                    child.suspended = false;
                    resumed_now.push(*pid);
                }
                Err(_) if !process_control::is_alive(*pid) => {
                    // It exited while frozen (for example it had already
                    // finished flushing before the freeze): let its worker
                    // deliver the normal terminal outcome.
                    child.suspended = false;
                }
                Err(err) => {
                    for pid in resumed_now {
                        if let Some(child) = active.children.get_mut(&pid) {
                            let _ = process_control::suspend(pid);
                            child.suspended = true;
                        }
                    }
                    return Err(err);
                }
            }
        }
        if let Some(since) = active.frozen_since.take() {
            active.frozen_total += since.elapsed();
        }
        self.shared.mode.store(MODE_RUNNING, Ordering::SeqCst);
        self.shared.gate.notify_all();
        Ok(())
    }

    /// Stop immediately: terminate every child (including frozen ones) and
    /// discard unfinished work. Already published outputs are never touched.
    pub fn stop(&self) {
        let mut active = lock_active(&self.shared);
        self.shared.mode.store(MODE_STOP, Ordering::SeqCst);
        self.shared.gate.notify_all();
        let pids: Vec<u32> = active.children.keys().copied().collect();
        for pid in pids {
            process_control::terminate(pid);
        }
        // Workers still unregister normally after wait()/reader EOF.
        let _ = &mut active;
    }

    pub fn is_stop_requested(&self) -> bool {
        self.shared.mode.load(Ordering::SeqCst) == MODE_STOP
    }

    /// PIDs of the FFmpeg children currently owned by this batch. Stable
    /// across pause/resume; empty after natural completion or stop cleanup.
    pub fn active_pids(&self) -> Vec<u32> {
        let mut pids: Vec<u32> = lock_active(&self.shared).children.keys().copied().collect();
        pids.sort_unstable();
        pids
    }

    /// Wait for the coordinator to finish. Does not itself request a stop.
    pub fn join(mut self) {
        if let Some(handle) = self.join.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for BatchControl {
    fn drop(&mut self) {
        if let Some(handle) = self.join.take() {
            self.stop();
            let _ = handle.join();
        }
    }
}

/// Spawn a tracked FFmpeg child. Waiting and spawning happen under the same
/// lock pause uses, so after `pause()` returns no new encoding child can start
/// until `resume()` releases the gate.
fn spawn_tracked(shared: &Arc<Shared>, cmd: &mut Command) -> std::io::Result<Option<Child>> {
    let mut active = lock_active(shared);
    loop {
        match shared.mode.load(Ordering::SeqCst) {
            MODE_STOP => return Ok(None),
            MODE_PAUSED => {
                active = shared.gate.wait(active).unwrap_or_else(|e| e.into_inner());
            }
            _ => break,
        }
    }
    let child = cmd.spawn()?;
    active.children.insert(child.id(), ActiveChild { suspended: false });
    Ok(Some(child))
}

fn unregister_child(shared: &Arc<Shared>, pid: u32) {
    lock_active(shared).children.remove(&pid);
}

/// Active wall time since `started`, with this batch's frozen intervals
/// subtracted. Used for encoder-side ETA so a long pause does not count as
/// extremely slow encoding.
fn active_secs_since(shared: &Arc<Shared>, started: Instant, frozen_at_start: Duration) -> f64 {
    let frozen_now = lock_active(shared).frozen_now();
    started.elapsed().saturating_sub(frozen_now.saturating_sub(frozen_at_start)).as_secs_f64()
}

fn now_uid() -> String {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    format!("{:x}-{:x}", nanos, std::process::id())
}

/// Private scratch tree beside the outputs, on the same volume as the final
/// hard-link publication. `uid` keeps concurrently launched batches apart.
fn work_root(output_dir: &str, uid: &str) -> PathBuf {
    hidden_work_base(output_dir).join("work").join(uid)
}

fn hidden_work_base(output_dir: &str) -> PathBuf {
    Path::new(output_dir).join(".anque-video-converter")
}

struct Task {
    slot: usize,
    source: String,
    final_path: String,
    work_path: String,
    work_dir: PathBuf,
}

fn task_for(shared: &Arc<Shared>, slot: usize) -> Task {
    let final_path = shared.job.finals[slot].clone();
    let work_path = naming::unique_work_path(Path::new(&final_path)).to_string_lossy().into_owned();
    let work_dir = shared.work_root.join(format!("task_{slot:04}"));
    Task { slot, source: shared.job.sources[slot].clone(), final_path, work_path, work_dir }
}

/// Start a fresh in-memory batch. Pause/resume never cross a process restart.
/// The returned receiver yields events until `AllFinished`.
pub fn spawn_batch(job: BatchJob) -> (BatchControl, Receiver<WorkerEvent>) {
    let (tx, rx) = mpsc::channel();
    let video_args = build_video_args_for(&job.backend_key, job.quality, job.prores_profile, job.resolution);
    let uid = now_uid();
    let work_root = work_root(&job.output_dir, &uid);
    let order: Vec<usize> = (0..job.sources.len()).collect();
    let shared = Arc::new(Shared {
        job,
        video_args,
        mode: AtomicU8::new(MODE_RUNNING),
        active: Mutex::new(ActiveSet::default()),
        gate: Condvar::new(),
        order,
        next: AtomicUsize::new(0),
        work_root,
        tx,
    });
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
        // Every worker has joined, so no child needs the workspace any more.
        // Only our private work root and the unfinished work files it names
        // are removed; published outputs and user files are untouched.
        let _ = fs::remove_dir_all(&shared.work_root);
        let base = hidden_work_base(&shared.job.output_dir);
        let _ = fs::remove_dir(base.join("work"));
        let _ = fs::remove_dir(base);
        let stopped = shared.mode.load(Ordering::SeqCst) == MODE_STOP;
        let _ = shared.tx.send(WorkerEvent::AllFinished { batch_id: shared.job.batch_id, stopped });
    });
    (BatchControl { shared: Arc::clone(&shared), join: Some(join) }, rx)
}

/// Claim the next task only while running. While paused every idle worker
/// sleeps on the same gate the active encoders are frozen behind.
fn claim_next(shared: &Arc<Shared>) -> Option<usize> {
    let mut active = lock_active(shared);
    loop {
        match shared.mode.load(Ordering::SeqCst) {
            MODE_STOP => return None,
            MODE_PAUSED => {
                active = shared.gate.wait(active).unwrap_or_else(|e| e.into_inner());
            }
            _ => {
                let pos = shared.next.fetch_add(1, Ordering::SeqCst);
                if pos >= shared.order.len() {
                    return None;
                }
                return Some(shared.order[pos]);
            }
        }
    }
}

fn worker_loop(shared: Arc<Shared>) {
    while let Some(slot) = claim_next(&shared) {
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

fn cleanup_task_files(task: &Task) {
    let _ = fs::remove_file(&task.work_path);
    let _ = fs::remove_dir_all(&task.work_dir);
}

fn fail_task(shared: &Arc<Shared>, task: &Task, kind: FailKind, detail: String) {
    cleanup_task_files(task);
    emit_finished(shared, task.slot, FileOutcome::Failed { kind, detail });
}

fn canceled(shared: &Arc<Shared>, task: &Task) {
    cleanup_task_files(task);
    emit_finished(shared, task.slot, FileOutcome::Canceled);
}

/// Tracked version of the short input scan so even this FFmpeg child is frozen
/// with the rest. Returns None only when it could not be started or the batch
/// was stopped before it could start.
fn probe_tracked(shared: &Arc<Shared>, source: &str) -> Option<MediaInfo> {
    let mut cmd = command_with_no_window(&shared.job.ffmpeg);
    cmd.args(["-hide_banner", "-i", source]);
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
    let mut child = spawn_tracked(shared, &mut cmd).ok()??;
    let pid = child.id();
    let mut lines = Vec::new();
    if let Some(stderr) = child.stderr.take() {
        lines = BufReader::new(stderr).lines().map_while(Result::ok).collect();
    }
    let _ = child.wait();
    unregister_child(shared, pid);
    Some(parse_media_banner(lines))
}

struct ClosedPart {
    name: String,
}

/// Read only a contiguous, non-empty prefix of the closed segment list.
fn closed_parts(list_path: &Path, run_dir: &Path, run_name: &str) -> Vec<ClosedPart> {
    let Ok(text) = fs::read_to_string(list_path) else { return Vec::new() };
    let mut parts = Vec::new();
    let mut prev_end = 0.0f64;
    for (name, start_t, end_t) in parse_segment_list(&text) {
        if (start_t - prev_end).abs() > 0.002 || end_t <= start_t {
            break;
        }
        let rel = Path::new(&name);
        let safe = !rel.is_absolute()
            && rel.components().all(|c| matches!(c, std::path::Component::Normal(_)))
            && !name.contains('\\');
        let full = run_dir.join(&name);
        let Ok(meta) = fs::metadata(&full) else { break };
        if !safe || !meta.is_file() || meta.len() == 0 {
            break;
        }
        parts.push(ClosedPart { name: format!("{run_name}/{name}") });
        prev_end = end_t;
    }
    parts
}

/// Overall per-file progress range (in percent) owned by one FFmpeg stage.
/// Raw encoder progress is always relative to that stage's own media clock;
/// mapping it into a shared range keeps file progress monotonic when work
/// moves from an audio pass to the video encode.
#[derive(Clone, Copy, Debug)]
struct ProgressSpan {
    start: f64,
    end: f64,
}

impl ProgressSpan {
    const FULL: Self = Self { start: 0.0, end: 100.0 };
    const REMUX_COPY: Self = Self { start: 0.0, end: 97.0 };
    /// The separate soundtrack is a small auxiliary output. Its export must
    /// never masquerade as a finished main video just because audio decoding
    /// is much faster than encoding the picture.
    const SEPARATE_SIDECAR: Self = Self { start: 0.0, end: 3.0 };
    /// Main video of "separate" continues where the sidecar stopped. The last
    /// few percent stay reserved for integrity checks and publishing, which
    /// become the 100% finalizing state only when the work is really there.
    const SEPARATE_VIDEO: Self = Self { start: 3.0, end: 97.0 };
    /// Separate with "copy video stream only (fast)". There is no picture
    /// encode to own almost the whole bar: exporting the MP3 sidecar and
    /// encoding the muxed template audio are now the real work, while the
    /// final copy-mux mainly reads and writes compressed packets.
    const SEPARATE_COPY_SIDECAR: Self = Self { start: 0.0, end: 22.0 };
    const SEPARATE_COPY_AUDIO: Self = Self { start: 22.0, end: 48.0 };
    const SEPARATE_COPY_MUX: Self = Self { start: 48.0, end: 97.0 };

    fn map(self, raw_pct: f64) -> f64 {
        let t = (raw_pct / 100.0).clamp(0.0, 1.0);
        self.start + (self.end - self.start) * t
    }
}

fn remux_progress_span() -> ProgressSpan {
    ProgressSpan::REMUX_COPY
}

fn separate_sidecar_span() -> ProgressSpan {
    ProgressSpan::SEPARATE_SIDECAR
}

fn separate_video_span() -> ProgressSpan {
    ProgressSpan::SEPARATE_VIDEO
}

fn separate_copy_sidecar_span() -> ProgressSpan {
    ProgressSpan::SEPARATE_COPY_SIDECAR
}

fn separate_copy_audio_span() -> ProgressSpan {
    ProgressSpan::SEPARATE_COPY_AUDIO
}

fn separate_copy_mux_span() -> ProgressSpan {
    ProgressSpan::SEPARATE_COPY_MUX
}

/// Run one P0 helper FFmpeg process under the batch's pause/stop control.
/// `Ok(Ok(()))` = success, `Ok(Err(detail))` = process failed, `Err(())` = the
/// batch was stopped and the task was already reported canceled.
fn run_simple_tracked(
    shared: &Arc<Shared>,
    args: &[String],
    cwd: &Path,
    slot: usize,
    total: Option<f64>,
    span: ProgressSpan,
) -> Result<Result<(), String>, ()> {
    let batch_id = shared.job.batch_id;
    let mut cmd = command_with_no_window(&args[0]);
    cmd.args(&args[1..]);
    cmd.current_dir(cwd);
    cmd.stdin(Stdio::null());
    let has_progress = args.iter().any(|a| a == "-progress");
    cmd.stdout(if has_progress { Stdio::piped() } else { Stdio::null() });
    cmd.stderr(Stdio::piped());
    let mut child = match spawn_tracked(shared, &mut cmd) {
        Ok(Some(c)) => c,
        Ok(None) => return Err(()),
        Err(e) => return Ok(Err(e.to_string())),
    };
    let pid = child.id();
    let stderr_pipe = child.stderr.take();
    let err_thread = std::thread::spawn(move || stderr_pipe.map(read_all_lines).unwrap_or_default());
    let mut errors: Vec<String> = Vec::new();
    let mut tracker = ProgressTracker::with_total(total);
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
                    let (_, position) = tracker.feed(line);
                    if position > 0.0 || line.starts_with("out_time") {
                        let pct = total.filter(|t| *t > 0.0).map(|t| span.map(position / t * 100.0));
                        let _ = shared.tx.send(WorkerEvent::FileProgress { batch_id, idx: slot, pct, eta: None, position });
                    } else if !line.is_empty() && !PROTOCOL_PREFIXES.iter().any(|p| line.starts_with(p)) {
                        errors.push(line.to_string());
                    }
                }
                Err(_) => break,
            }
        }
    }
    let status = child.wait();
    unregister_child(shared, pid);
    errors.extend(err_thread.join().unwrap_or_default());
    if shared.mode.load(Ordering::SeqCst) == MODE_STOP {
        return Err(());
    }
    let ok = status.as_ref().map(|s| s.success()).unwrap_or(false);
    if ok {
        // Land exactly on this stage's upper bound even when a very fast
        // stream-copy emits no intermediate progress tick. The following
        // stage continues from there rather than starting at zero again.
        if let Some(t) = total.filter(|t| t.is_finite() && *t > 0.0) {
            let _ = shared.tx.send(WorkerEvent::FileProgress { batch_id, idx: slot, pct: Some(span.end), eta: None, position: t });
        }
        Ok(Ok(()))
    } else {
        let code = status.as_ref().ok().and_then(|s| s.code()).unwrap_or(-1);
        let joined = errors.into_iter().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n");
        Ok(Err(if joined.is_empty() { format!("ffmpeg exited with code {code}") } else { joined }))
    }
}

struct CapturedRun {
    success: bool,
    stdout: Vec<String>,
    stderr: Vec<String>,
}

/// Run a short helper (integrity counter) with both pipes drained on reader
/// threads. Unlike the old untracked `Command::output()`, Stop can terminate
/// this child at any time; the join then returns as soon as its pipes close.
fn run_capture_tracked(shared: &Arc<Shared>, args: &[String]) -> Result<CapturedRun, String> {
    let mut cmd = command_with_no_window(&args[0]);
    cmd.args(&args[1..]);
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = match spawn_tracked(shared, &mut cmd) {
        Ok(Some(child)) => child,
        Ok(None) => return Err("canceled".into()),
        Err(err) => return Err(format!("cannot start integrity check: {err}")),
    };
    let pid = child.id();
    let out_pipe = child.stdout.take();
    let err_pipe = child.stderr.take();
    let out_thread = std::thread::spawn(move || out_pipe.map(read_all_lines).unwrap_or_default());
    let err_thread = std::thread::spawn(move || err_pipe.map(read_all_lines).unwrap_or_default());
    let status = child.wait();
    unregister_child(shared, pid);
    let stdout = out_thread.join().unwrap_or_default();
    let stderr = err_thread.join().unwrap_or_default();
    if shared.mode.load(Ordering::SeqCst) == MODE_STOP {
        return Err("canceled".into());
    }
    Ok(CapturedRun {
        success: status.as_ref().map(|s| s.success()).unwrap_or(false),
        stdout,
        stderr,
    })
}

/// Decode-to-null frame counter used by encode integrity gates. Same numbers
/// as `ffmpeg::count_video_frames`, but cancellable and visible to Stop.
fn count_video_frames_tracked(shared: &Arc<Shared>, path: &str) -> Result<u64, String> {
    let args: Vec<String> = vec![
        shared.job.ffmpeg.clone(),
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
        "-nostats".into(),
        "-progress".into(),
        "pipe:1".into(),
        "-i".into(),
        path.to_string(),
        "-map".into(),
        "0:v:0".into(),
        "-an".into(),
        "-f".into(),
        "null".into(),
        "-".into(),
    ];
    let run = run_capture_tracked(shared, &args)?;
    if !run.success {
        let err = run.stderr.join("\n");
        return Err(format!("frame check could not decode {path}: {}", err.trim()));
    }
    let mut frames = None;
    for line in &run.stdout {
        if let Some(v) = line.trim().strip_prefix("frame=") {
            if let Ok(n) = v.trim().parse::<u64>() {
                frames = Some(n);
            }
        }
    }
    frames.ok_or_else(|| format!("frame check produced no frame count for {path}"))
}

/// Decoded PCM sample counter for one audio stream; tracked like the frame
/// counter so a paused/stopped batch never waits on an orphaned verifier.
fn count_audio_samples_stream_tracked(shared: &Arc<Shared>, path: &str, stream_index: usize) -> Result<u64, String> {
    let args: Vec<String> = vec![
        shared.job.ffmpeg.clone(),
        "-hide_banner".into(),
        "-nostats".into(),
        "-loglevel".into(),
        "info".into(),
        "-i".into(),
        path.to_string(),
        "-map".into(),
        format!("0:a:{stream_index}"),
        "-vn".into(),
        "-af".into(),
        "astats=metadata=0:reset=0".into(),
        "-f".into(),
        "null".into(),
        "-".into(),
    ];
    let run = run_capture_tracked(shared, &args)?;
    if !run.success {
        return Err(format!(
            "audio check could not decode {path}: {}",
            run.stderr.last().map(|s| s.trim()).unwrap_or("")
        ));
    }
    let mut samples = None;
    for line in &run.stderr {
        let line = line.trim();
        if let Some((_, value)) = line.rsplit_once("Number of samples:") {
            if let Ok(n) = value.trim().parse::<u64>() {
                samples = Some(n);
            }
        }
    }
    samples.ok_or_else(|| format!("audio check produced no sample count for {path}"))
}

/// `None` means the task was already settled as failed or canceled while the
/// counted child was running; callers simply return.
fn checked_video_frames(shared: &Arc<Shared>, task: &Task, path: &str) -> Option<u64> {
    run_capture_tracked_guard(shared, task, || count_video_frames_tracked(shared, path))
}

fn run_capture_tracked_guard(shared: &Arc<Shared>, task: &Task, run: impl FnOnce() -> Result<u64, String>) -> Option<u64> {
    // Inspect the stop mode before classifying a closed pipe as a bad file:
    // cancellation is normal cleanup, never a corrupt/undecodable failure.
    let result = run();
    if shared.mode.load(Ordering::SeqCst) == MODE_STOP {
        canceled(shared, task);
        return None;
    }
    match result {
        Ok(n) => Some(n),
        Err(msg) => {
            fail_task(shared, task, FailKind::SpawnOther(msg.clone()), msg);
            None
        }
    }
}

fn checked_audio_samples(shared: &Arc<Shared>, task: &Task, path: &str, stream_index: usize) -> Option<u64> {
    run_capture_tracked_guard(shared, task, || count_audio_samples_stream_tracked(shared, path, stream_index))
}

/// Publish a finished private work file using the existing never-overwrite
/// naming rules. Returns the actual final path, or an error string.
fn publish_or_rename(shared: &Arc<Shared>, task: &Task, work_path: &Path, planned_final: &str, extension: &str) -> Result<String, String> {
    let mut actual_final = planned_final.to_string();
    let mut published = publish_finished(work_path, Path::new(&actual_final));
    let mut retries = 0usize;
    while let Err(err) = &published {
        if err.kind() != std::io::ErrorKind::AlreadyExists || retries >= 64 {
            break;
        }
        retries += 1;
        let Some(name) = Path::new(&actual_final).file_name().map(|n| n.to_string_lossy().into_owned()) else { break };
        let parent = Path::new(&actual_final).parent().map(|p| p.to_path_buf()).unwrap_or_else(|| PathBuf::from(&shared.job.output_dir));
        let planned_name = Path::new(planned_final).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or(name);
        let (next_final, _) = naming::next_free_output_path_for(&parent, &planned_name, &task.source, shared.job.file_name_mode, extension);
        actual_final = next_final.to_string_lossy().into_owned();
        published = publish_finished(work_path, Path::new(&actual_final));
    }
    match published {
        Ok(()) => Ok(actual_final),
        Err(e) => Err(e.to_string()),
    }
}

/// Encode one file: probe, template audio once if present, video, lossless
/// assembly and publish. A frozen child simply stops producing output; its blocking reader
/// and wait calls resume where they were, so there is no special paused path.
fn run_one(shared: &Arc<Shared>, slot: usize) {
    let batch_id = shared.job.batch_id;
    let task = task_for(shared, slot);
    let _ = shared.tx.send(WorkerEvent::FileStarted { batch_id, idx: slot });
    if shared.mode.load(Ordering::SeqCst) == MODE_STOP {
        canceled(shared, &task);
        return;
    }
    if let Err(err) = fs::create_dir_all(&task.work_dir) {
        let msg = format!("cannot create work folder {}: {err}", task.work_dir.display());
        fail_task(shared, &task, FailKind::SpawnOther(msg.clone()), msg);
        return;
    }
    let audio = shared.job.template.audio;
    let audio_path = task.work_dir.join(format!("audio.{}", audio.work_extension()));

    // One input scan supplies both duration and whether an audio pass is
    // needed. Video-only sources are valid and skip audio completely.
    let info = probe_tracked(shared, &task.source);
    if shared.mode.load(Ordering::SeqCst) == MODE_STOP {
        canceled(shared, &task);
        return;
    }
    let total = info.as_ref().and_then(|m| m.duration);
    let audio_absent = info.as_ref().map(|m| m.audio_streams == 0).unwrap_or(false);
    let source_audio_codec = info.as_ref().and_then(|m| m.audio_codec.clone());
    let source_sample_rate = info.as_ref().and_then(|m| m.audio_sample_rate);
    let source_bit_rate_kbps = info.as_ref().and_then(|m| m.audio_bit_rate_kbps);
    let extras = shared.job.extras.get(slot).cloned().unwrap_or_default();
    let content = shared.job.output_content;
    let remux_only = shared.job.remux_only;
    let loudness = shared.job.loudness;
    let audio_format = shared.job.audio_format;
    let copy_video = content == OutputContent::Separate && shared.job.copy_video_stream;

    // P0 guards: combinations that would silently drop content or make an
    // exact promise impossible are rejected loudly, never approximated.
    if let Some(t) = extras.trim {
        if t.start_frame > t.end_frame {
            let msg = format!("trim range is invalid: start frame {} is after end frame {}", t.start_frame, t.end_frame);
            fail_task(shared, &task, FailKind::SpawnOther(msg.clone()), msg);
            return;
        }
    }
    for sub in &extras.subtitles {
        if !crate::p0::subtitle_supported(sub, shared.job.template.container) {
            let msg = format!("subtitle is not supported by the target container: {sub}");
            fail_task(shared, &task, FailKind::SpawnOther(msg.clone()), msg);
            return;
        }
    }
    if copy_video {
        if extras.trim.is_some() {
            let msg = "copy video stream only handles whole files; it cannot trim compressed video without re-encoding. Turn off “copy video stream only (fast)” to trim this file.".to_string();
            fail_task(shared, &task, FailKind::SpawnOther(msg.clone()), msg);
            return;
        }
    }
    if remux_only && (extras.trim.is_some() || loudness || content != OutputContent::FullVideo) {
        let msg = "Remux only works on whole full-video files and cannot be combined with trim or loudness processing; nothing was published".to_string();
        fail_task(shared, &task, FailKind::SpawnOther(msg.clone()), msg);
        return;
    }

    // ------------------------------------------------ P0: whole-file remux
    if remux_only {
        let args = remux_command(
            &shared.job.ffmpeg,
            &task.source,
            &extras.subtitles,
            &extras.removed_subtitles,
            &task.work_path,
            shared.job.template.container,
        );
        // This FFmpeg process only demuxes and remuxes: `-c copy` on video and
        // audio, no decoder is opened for them. Do not "verify" it afterwards
        // by fully decoding both files at original resolution. That old check
        // burned CPU like an encode, could take about a minute on long 4K
        // sources, and its untracked child processes ignored Stop. Success of
        // the tracked stream-copy muxer plus a non-empty output is the gate;
        // real-media tests independently compare decoded samples/frames.
        match run_simple_tracked(shared, &args, &task.work_dir, slot, total, remux_progress_span()) {
            Err(()) => { canceled(shared, &task); return; }
            Ok(Err(detail)) => { fail_task(shared, &task, FailKind::SpawnOther(detail.clone()), detail); return; }
            Ok(Ok(())) => {}
        }
        if fs::metadata(&task.work_path).map(|m| m.len() == 0).unwrap_or(true) {
            let msg = "remux finished without producing an output file".to_string();
            fail_task(shared, &task, FailKind::SpawnOther(msg.clone()), msg);
            return;
        }
        let _ = shared.tx.send(WorkerEvent::FileFinalizing { batch_id, idx: slot });
        match publish_or_rename(shared, &task, Path::new(&task.work_path), &task.final_path, shared.job.template.extension()) {
            Ok(actual_final) => {
                let _ = fs::remove_dir_all(&task.work_dir);
                emit_finished(shared, slot, FileOutcome::Done { final_path: actual_final });
            }
            Err(msg) => fail_task(shared, &task, FailKind::Replace(msg.clone()), msg),
        }
        return;
    }

    // ------------------------------------------- P0: audio-only extraction
    if content == OutputContent::AudioOnly {
        if audio_absent {
            let msg = "source has no audio stream to extract".to_string();
            fail_task(shared, &task, FailKind::SpawnOther(msg.clone()), msg);
            return;
        }
        let (ss, dur) = match extras.trim { Some(t) => (Some(t.start_sec), Some(t.duration_sec())), None => (None, None) };
        // Audio-only has no quality tier. Video/sidecar quality never reaches
        // this encoder: matching codecs copy, other targets follow the source.
        let args = audio_export_preserving_command(
            &shared.job.ffmpeg,
            &task.source,
            audio_format,
            ss,
            dur,
            loudness,
            source_audio_codec.as_deref(),
            source_sample_rate,
            source_bit_rate_kbps,
            &task.work_path,
        );
        let progress_total = dur.or(total);
        match run_simple_tracked(shared, &args, &task.work_dir, slot, progress_total, ProgressSpan::FULL) {
            Err(()) => { canceled(shared, &task); return; }
            Ok(Err(detail)) => { fail_task(shared, &task, FailKind::SpawnOther(detail.clone()), detail); return; }
            Ok(Ok(())) => {}
        }
        if fs::metadata(&task.work_path).map(|m| m.len() == 0).unwrap_or(true) {
            let msg = "audio export finished without producing an output file".to_string();
            fail_task(shared, &task, FailKind::SpawnOther(msg.clone()), msg);
            return;
        }
        if extras.trim.is_none() && !loudness {
            let Some(ea) = checked_audio_samples(shared, &task, &task.source, 0) else { return };
            let Some(oa) = checked_audio_samples(shared, &task, &task.work_path, 0) else { return };
            if ea != oa {
                let msg = format!("audio export sample check failed: {ea} source samples vs {oa} exported samples; output was not published");
                fail_task(shared, &task, FailKind::SpawnOther(msg.clone()), msg);
                return;
            }
        }
        match publish_or_rename(shared, &task, Path::new(&task.work_path), &task.final_path, audio_format.extension()) {
            Ok(actual_final) => {
                let _ = fs::remove_dir_all(&task.work_dir);
                emit_finished(shared, slot, FileOutcome::Done { final_path: actual_final });
            }
            Err(msg) => fail_task(shared, &task, FailKind::Replace(msg.clone()), msg),
        }
        return;
    }

    // Separate audio/video: encode the soundtrack sidecar first into the
    // private work folder; it is published only after the video succeeds.
    let mut sidecar_work: Option<String> = None;
    if content == OutputContent::Separate {
        if audio_absent {
            let msg = "source has no audio stream to separate".to_string();
            fail_task(shared, &task, FailKind::SpawnOther(msg.clone()), msg);
            return;
        }
        let work = task.work_dir.join(format!("sidecar{}", audio_format.extension())).to_string_lossy().into_owned();
        let (ss, dur) = match extras.trim { Some(t) => (Some(t.start_sec), Some(t.duration_sec())), None => (None, None) };
        let args = audio_export_command(&shared.job.ffmpeg, &task.source, audio_format, shared.job.quality, ss, dur, loudness, source_audio_codec.as_deref(), source_sample_rate, &work);
        let sidecar_span = if copy_video { separate_copy_sidecar_span() } else { separate_sidecar_span() };
        match run_simple_tracked(shared, &args, &task.work_dir, slot, dur.or(total), sidecar_span) {
            Err(()) => { canceled(shared, &task); return; }
            Ok(Err(detail)) => { fail_task(shared, &task, FailKind::SpawnOther(detail.clone()), detail); return; }
            Ok(Ok(())) => {}
        }
        if fs::metadata(&work).map(|m| m.len() == 0).unwrap_or(true) {
            let msg = "audio sidecar export produced no output".to_string();
            fail_task(shared, &task, FailKind::SpawnOther(msg.clone()), msg);
            return;
        }
        if extras.trim.is_none() && !loudness {
            let Some(ea) = checked_audio_samples(shared, &task, &task.source, 0) else { return };
            let Some(oa) = checked_audio_samples(shared, &task, &work, 0) else { return };
            if ea != oa {
                let msg = format!("audio sidecar sample check failed: {ea} source samples vs {oa} exported samples");
                fail_task(shared, &task, FailKind::SpawnOther(msg.clone()), msg);
                return;
            }
        }
        sidecar_work = Some(work);
    }

    // ---------------------------------------------------------- audio once
    let encode_audio_here = matches!(content, OutputContent::FullVideo | OutputContent::Separate) && !audio_absent;
    if encode_audio_here {
        let (ss, dur) = match extras.trim { Some(t) => (Some(t.start_sec), Some(t.duration_sec())), None => (None, None) };
        let audio_out = audio_path.to_string_lossy().into_owned();
        let args = if copy_video {
            audio_command_processed_reporting(&shared.job.ffmpeg, &task.source, audio, shared.job.quality, ss, dur, loudness, source_sample_rate, &audio_out)
        } else {
            audio_command_processed(&shared.job.ffmpeg, &task.source, audio, shared.job.quality, ss, dur, loudness, source_sample_rate, &audio_out)
        };
        if copy_video {
            // The picture is not being encoded, so report the muxed template
            // audio's own progress inside its weighted share of the bar.
            match run_simple_tracked(shared, &args, &task.work_dir, slot, dur.or(total), separate_copy_audio_span()) {
                Err(()) => { canceled(shared, &task); return; }
                Ok(Err(detail)) => { fail_task(shared, &task, FailKind::SpawnOther(detail.clone()), detail); return; }
                Ok(Ok(())) => {}
            }
            if fs::metadata(&audio_path).map(|m| m.len() == 0).unwrap_or(true) {
                let msg = "audio pass finished without producing an output file".to_string();
                fail_task(shared, &task, FailKind::SpawnOther(msg.clone()), msg);
                return;
            }
        } else {
        let mut cmd = command_with_no_window(&args[0]);
        cmd.args(&args[1..]);
        cmd.current_dir(&task.work_dir);
        cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
        let mut child = match spawn_tracked(shared, &mut cmd) {
            Ok(Some(c)) => c,
            Ok(None) => {
                canceled(shared, &task);
                return;
            }
            Err(err) => {
                let kind = if err.kind() == std::io::ErrorKind::NotFound { FailKind::SpawnMissing } else { FailKind::SpawnOther(err.to_string()) };
                fail_task(shared, &task, kind, err.to_string());
                return;
            }
        };
        let pid = child.id();
        let stderr_pipe = child.stderr.take();
        let err_thread = std::thread::spawn(move || stderr_pipe.map(read_all_lines).unwrap_or_default());
        let status = child.wait();
        unregister_child(shared, pid);
        let errs = err_thread.join().unwrap_or_default();
        if shared.mode.load(Ordering::SeqCst) == MODE_STOP {
            canceled(shared, &task);
            return;
        }
        let code = status.ok().and_then(|s| s.code()).unwrap_or(-1);
        let audio_ok = fs::metadata(&audio_path).map(|m| m.len() > 0).unwrap_or(false);
        if code != 0 || !audio_ok {
            let detail = errs.join("\n").trim().to_string();
            let detail = if detail.is_empty() { format!("audio pass exited with code {code}") } else { detail };
            fail_task(shared, &task, FailKind::Exit(code), detail);
            return;
        }
        }
    }

    // --------------------------------------------------------------- picture
    if copy_video {
        // Fast path: the source's compressed video packets are copied as-is.
        // No encoder starts and no quality/profile/resolution option reaches
        // this mux. Audio arrives from its tracked template pass above; the
        // independent sidecar, if any, was exported first. Mux success plus a
        // non-empty container is the delivery gate, like whole-file Remux:
        // do not decode the whole picture here or the "fast" path would burn
        // the same CPU it exists to avoid and delay Stop.
        let args = copy_video_mux_command(
            &shared.job.ffmpeg,
            &task.source,
            &audio_path.to_string_lossy(),
            &extras.subtitles,
            &task.work_path,
            shared.job.template.container,
        );
        match run_simple_tracked(shared, &args, &task.work_dir, slot, total, separate_copy_mux_span()) {
            Err(()) => { canceled(shared, &task); return; }
            Ok(Err(detail)) => { fail_task(shared, &task, FailKind::SpawnOther(detail.clone()), detail); return; }
            Ok(Ok(())) => {}
        }
        if fs::metadata(&task.work_path).map(|m| m.len() == 0).unwrap_or(true) {
            let msg = "video stream copy finished without producing an output file".to_string();
            fail_task(shared, &task, FailKind::SpawnOther(msg.clone()), msg);
            return;
        }
        // The copied picture and prepared audio are now inside the private
        // work container. Only publishing (and the sidecar beside it) remains.
        let _ = shared.tx.send(WorkerEvent::FileFinalizing { batch_id, idx: slot });
    } else {
    // ------------------------------------------------------ video encode
    let run_name = "run_000";
    let run_dir = task.work_dir.join(run_name);
    if let Err(err) = fs::create_dir_all(&run_dir) {
        let msg = format!("cannot create segment folder {}: {err}", run_dir.display());
        fail_task(shared, &task, FailKind::SpawnOther(msg.clone()), msg);
        return;
    }
    let list_path = run_dir.join("list.csv");
    let video_total: Option<f64> = match extras.trim {
        Some(t) => Some(t.duration_sec()),
        None => total,
    };
    let trim_name: Option<String> = extras.trim.map(|_| {
        let (_, ext) = shared.job.template.video.segment_format();
        format!("trim{ext}")
    });
    let args = if let Some(t) = extras.trim {
        let trim_path = task.work_dir.join(trim_name.as_ref().unwrap());
        let trimmed_args = with_frame_trim(&shared.video_args, t);
        video_trim_command_for(&shared.job.ffmpeg, &task.source, &trimmed_args, &trim_path.to_string_lossy(), shared.job.template.video)
    } else {
        video_run_command_for(
            &shared.job.ffmpeg,
            &task.source,
            &shared.video_args,
            None,
            &run_dir.to_string_lossy(),
            &list_path.to_string_lossy(),
            shared.job.template.video,
        )
    };
    let mut cmd = command_with_no_window(&args[0]);
    cmd.args(&args[1..]);
    cmd.current_dir(&task.work_dir);
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = match spawn_tracked(shared, &mut cmd) {
        Ok(Some(c)) => c,
        Ok(None) => {
            canceled(shared, &task);
            return;
        }
        Err(err) => {
            let kind = if err.kind() == std::io::ErrorKind::NotFound { FailKind::SpawnMissing } else { FailKind::SpawnOther(err.to_string()) };
            fail_task(shared, &task, kind, err.to_string());
            return;
        }
    };
    let pid = child.id();
    let stderr_pipe = child.stderr.take();
    let stderr_thread = std::thread::spawn(move || stderr_pipe.map(read_all_lines).unwrap_or_default());

    let mut tracker = ProgressTracker::with_total(None);
    let mut errors: Vec<String> = Vec::new();
    let mut last_key: Option<i64> = None;
    let mut smooth_eta: Option<f64> = None;
    let started = Instant::now();
    let frozen_at_start = lock_active(shared).frozen_now();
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
                    let (_, position) = tracker.feed(line);
                    if position > 0.0 || line.starts_with("out_time") {
                        // Separate's picture is the main work after two audio passes: it
                        // resumes at the sidecar's 3% and runs to 97%, never back
                        // through zero. Other modes keep their 0–100 picture scale.
                        let pct = match video_total {
                            Some(t) if t > 0.0 => {
                                let raw = (position / t * 100.0).clamp(0.0, 100.0);
                                Some(if content == OutputContent::Separate { separate_video_span().map(raw) } else { ProgressSpan::FULL.map(raw) })
                            }
                            _ => None,
                        };
                        let key = (position * 10.0).round() as i64;
                        if last_key != Some(key) {
                            last_key = Some(key);
                            let eta = match video_total {
                                Some(t) if t > 0.0 && position > 0.0 => {
                                    // Elapsed excludes frozen time so resuming does
                                    // not make the remaining estimate explode.
                                    let elapsed = active_secs_since(shared, started, frozen_at_start);
                                    if elapsed > 0.05 {
                                        let speed = position / elapsed;
                                        let raw_eta = (t - position).max(0.0) / speed.max(1e-9);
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
                                position,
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
    if shared.mode.load(Ordering::SeqCst) == MODE_STOP {
        canceled(shared, &task);
        return;
    }
    let code = status.ok().and_then(|s| s.code()).unwrap_or(-1);
    if code != 0 {
        let detail = errors.join("\n").trim().to_string();
        fail_task(shared, &task, FailKind::Exit(code), detail);
        return;
    }
    let parts = match &trim_name {
        Some(name) => vec![ClosedPart { name: name.clone() }],
        None => closed_parts(&list_path, &run_dir, run_name),
    };
    if parts.is_empty() {
        let msg = "ffmpeg finished without producing a usable video segment".to_string();
        fail_task(shared, &task, FailKind::Exit(code), msg);
        return;
    }
    // Frame-level completeness gate. The old check compared the last segment
    // list timestamp with the container Duration minus 50 ms; that trusted
    // rounded metadata, ignored audio entirely and missed libx265 dropping
    // frames at segment boundaries. Count decoded frames instead: every frame
    // the source yields must exist in the closed segments we are about to
    // assemble. Any mismatch fails the task before a deliverable exists.
    let expected_frames = match extras.trim {
        Some(t) => t.frame_count(),
        None => match checked_video_frames(shared, &task, &task.source) {
            Some(n) => n,
            None => return,
        },
    };
    let mut encoded_frames = 0u64;
    for part in &parts {
        let path = task.work_dir.join(&part.name);
        match checked_video_frames(shared, &task, &path.to_string_lossy()) {
            Some(n) => encoded_frames += n,
            None => return,
        }
    }
    if expected_frames == 0 || encoded_frames != expected_frames {
        let msg = format!(
            "frame check failed: source decoded {expected_frames} video frames, encoded segments decoded {encoded_frames}; output was not published"
        );
        fail_task(shared, &task, FailKind::SpawnOther(msg.clone()), msg);
        return;
    }
    // --------------------------------------------------- final assembly/publish
    let _ = shared.tx.send(WorkerEvent::FileFinalizing { batch_id, idx: slot });
    let mut concat = String::from("ffconcat version 1.0\n");
    for part in &parts {
        concat.push_str(&format!("file '{}'\n", part.name));
    }
    let concat_path = task.work_dir.join("video.ffconcat");
    if let Err(err) = fs::write(&concat_path, concat) {
        let msg = format!("cannot write concat list: {err}");
        fail_task(shared, &task, FailKind::SpawnOther(msg.clone()), msg);
        return;
    }
    let _ = fs::remove_file(&task.work_path);
    let audio_for_output = if encode_audio_here { Some(audio_path.to_string_lossy().into_owned()) } else { None };
    let args = finalize_command_with_subtitles(
        &shared.job.ffmpeg,
        &concat_path.to_string_lossy(),
        audio_for_output.as_deref(),
        &extras.subtitles,
        &task.work_path,
        shared.job.template.container,
    );
    let mut cmd = command_with_no_window(&args[0]);
    cmd.args(&args[1..]);
    cmd.current_dir(&task.work_dir);
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
    let mut child = match spawn_tracked(shared, &mut cmd) {
        Ok(Some(c)) => c,
        Ok(None) => {
            canceled(shared, &task);
            return;
        }
        Err(err) => {
            let kind = if err.kind() == std::io::ErrorKind::NotFound { FailKind::SpawnMissing } else { FailKind::SpawnOther(err.to_string()) };
            fail_task(shared, &task, kind, err.to_string());
            return;
        }
    };
    let pid = child.id();
    let stderr_pipe = child.stderr.take();
    let err_thread = std::thread::spawn(move || stderr_pipe.map(read_all_lines).unwrap_or_default());
    let status = child.wait();
    unregister_child(shared, pid);
    let errs = err_thread.join().unwrap_or_default();
    if shared.mode.load(Ordering::SeqCst) == MODE_STOP {
        canceled(shared, &task);
        return;
    }
    let code = status.ok().and_then(|s| s.code()).unwrap_or(-1);
    let assembled_ok = code == 0 && fs::metadata(&task.work_path).map(|m| m.len() > 0).unwrap_or(false);
    if !assembled_ok {
        let detail = errs.join("\n").trim().to_string();
        fail_task(shared, &task, FailKind::Exit(code), detail);
        return;
    }
    // Re-open the assembled deliverable before it can be published. Stream
    // copy assembly is normally frame-exact, but only decoding the final
    // container proves it; a mismatch is a failed task, never a green row.
    match checked_video_frames(shared, &task, &task.work_path) {
        Some(n) if n == expected_frames => {}
        Some(n) => {
            let msg = format!(
                "frame check failed: source decoded {expected_frames} video frames, assembled output decoded {n}; output was not published"
            );
            fail_task(shared, &task, FailKind::SpawnOther(msg.clone()), msg);
            return;
        }
        None => return,
    }
    // Audio completeness: compare decoded PCM sample counts between the
    // source's first audio stream and the assembled output. AAC/Opus gapless
    // metadata must return every original sample; a short or missing audio
    // track blocks publication just like missing video frames do.
    if encode_audio_here {
        // For a trimmed output the prepared intermediate is the reference:
        // it already carries exactly the processed kept range. Full files are
        // compared directly against the source's decoded soundtrack.
        let audio_reference = if extras.trim.is_some() {
            audio_path.to_string_lossy().into_owned()
        } else {
            task.source.clone()
        };
        let expected_audio = match checked_audio_samples(shared, &task, &audio_reference, 0) {
            Some(n) => n,
            None => return,
        };
        match checked_audio_samples(shared, &task, &task.work_path, 0) {
            Some(n) if n == expected_audio => {}
            Some(n) => {
                let msg = format!(
                    "audio check failed: source decoded {expected_audio} samples per channel, assembled output decoded {n}; output was not published"
                );
                fail_task(shared, &task, FailKind::SpawnOther(msg.clone()), msg);
                return;
            }
            None => return,
        }
    }

    } // copy_video vs encode

    // Never overwrite. If the planned name was created by someone else,
    // choose another free destination: Original numbers (2), (3)…;
    // RandomSuffix rerolls four letters. Hard-link publication stays atomic.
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
        let (next_final, _) = naming::next_free_output_path_for(
            &parent,
            &planned_name,
            &task.source,
            shared.job.file_name_mode,
            shared.job.template.extension(),
        );
        actual_final = next_final.to_string_lossy().into_owned();
        published = publish_finished(Path::new(&task.work_path), &next_final);
    }
    match published {
        Ok(()) => {
            // "Separate audio/video" delivers the soundtrack beside the
            // finished video. Follow the video's actual (never collision-
            // overwritten) name, and publish only after the video succeeded.
            if let Some(work) = &sidecar_work {
                let desired = sidecar_audio_path(&actual_final, audio_format);
                if let Err(msg) = publish_or_rename(shared, &task, Path::new(work), &desired, audio_format.extension()) {
                    let msg = format!("video was published to {actual_final}, but the soundtrack sidecar could not be saved: {msg}");
                    fail_task(shared, &task, FailKind::Replace(msg.clone()), msg);
                    return;
                }
            }
            let _ = fs::remove_dir_all(&task.work_dir);
            emit_finished(shared, slot, FileOutcome::Done { final_path: actual_final });
        }
        Err(err) => {
            let msg = err.to_string();
            fail_task(shared, &task, FailKind::Replace(msg.clone()), msg);
        }
    }
}

const PROTOCOL_PREFIXES: &[&str] = &[
    "frame=", "fps=", "stream_", "bitrate=", "total_size=", "out_time", "speed=", "progress=",
    "dup_frames", "drop_frames", "packet=", "header_tags=", "trailer_tags=",
];

#[cfg(test)]
mod tests {
    use super::{
    publish_finished, remux_progress_span, separate_copy_audio_span, separate_copy_mux_span,
    separate_copy_sidecar_span, separate_sidecar_span, separate_video_span, ProgressSpan,
};
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU32, Ordering};

    fn scratch(tag: &str) -> PathBuf {
        static N: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!(
            "anque-worker-{}-{}-{}",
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

    #[test]
    fn separate_progress_is_weighted_and_never_rewinds_when_video_starts() {
        let sidecar = separate_sidecar_span();
        let video = separate_video_span();
        assert!(sidecar.end < 5.0, "audio sidecar owns less than 5% of the task bar");
        let audio_ticks: Vec<f64> = [0.0, 10.0, 50.0, 99.0, 100.0].into_iter().map(|raw| sidecar.map(raw)).collect();
        assert_eq!(audio_ticks[0], 0.0);
        assert_eq!(*audio_ticks.last().unwrap(), 3.0);
        assert!(audio_ticks.windows(2).all(|w| w[1] >= w[0]), "{audio_ticks:?}");
        let video_ticks: Vec<f64> = [0.0, 0.2, 25.0, 50.0, 75.0, 100.0].into_iter().map(|raw| video.map(raw)).collect();
        assert!(video_ticks.windows(2).all(|w| w[1] > w[0]), "{video_ticks:?}");
        assert!(video_ticks[0] >= audio_ticks[audio_ticks.len() - 1], "picture picks up where the audio contribution ended");
        assert_eq!(*video_ticks.last().unwrap(), 97.0);
        let sequence: Vec<f64> = audio_ticks.into_iter().chain(video_ticks).collect();
        assert!(sequence.windows(2).all(|w| w[1] >= w[0]), "combined file progress must be monotonic: {sequence:?}");
    }

    #[test]
    fn separate_stream_copy_progress_weights_audio_as_real_work_and_stays_monotonic() {
        let sidecar = separate_copy_sidecar_span();
        let audio = separate_copy_audio_span();
        let mux = separate_copy_mux_span();
        assert_eq!(sidecar.start, 0.0);
        assert!(sidecar.end > 3.0, "without a picture encode the audio passes own more than the old video-dominated 3%");
        assert!(sidecar.end < audio.start + 1e-9 && audio.end < mux.start + 1e-9);
        assert!(audio.end - audio.start >= 20.0, "muxed template audio has a visible share");
        assert!(mux.end > mux.start && mux.end <= 97.0);
        let ticks = |span: ProgressSpan| [0.0, 0.2, 25.0, 50.0, 75.0, 100.0].into_iter().map(|raw| span.map(raw)).collect::<Vec<_>>();
        let sequence: Vec<f64> = ticks(sidecar).into_iter().chain(ticks(audio)).chain(ticks(mux)).collect();
        assert!(sequence.windows(2).all(|w| w[1] >= w[0]), "stages must never make the bar rewind: {sequence:?}");
        assert_eq!(mux.map(100.0), 97.0, "the tail remains reserved for finalizing and publishing");
        // The original video-encoding weights are untouched for the OFF path.
        assert_eq!(separate_sidecar_span().map(100.0), 3.0);
        assert_eq!(separate_video_span().map(100.0), 97.0);
    }

    #[test]
    fn remux_and_plain_encode_progress_ranges_keep_their_contracts() {
        assert_eq!(ProgressSpan::FULL.map(0.0), 0.0);
        assert_eq!(ProgressSpan::FULL.map(100.0), 100.0);
        let remux = remux_progress_span();
        assert_eq!(remux.map(0.0), 0.0);
        assert_eq!(remux.map(50.0), 48.5);
        assert_eq!(remux.map(100.0), 97.0);
        assert!(remux.end < 100.0, "finalizing retains the last step until publishing actually finishes");
        // Out-of-range protocol values are clamped, never inverted.
        assert_eq!(remux.map(-5.0), 0.0);
        assert_eq!(remux.map(150.0), 97.0);
    }
}