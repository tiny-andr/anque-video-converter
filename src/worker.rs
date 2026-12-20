//! The batch engine: runs ffmpeg for every planned file with bounded
//! concurrency and reports progress to the UI over a channel.

use std::collections::HashSet;
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::ffmpeg::{command_with_no_window, ffmpeg_command, probe_duration};
use crate::naming::unique_work_path;
use crate::presets::{build_ffmpeg_args, Quality, Resolution};
use crate::progress::ProgressTracker;

/// Settings latched when a batch starts; changing pickers mid-batch only
/// affects the next batch.
#[derive(Clone, Debug)]
pub struct BatchJob {
    pub batch_id: u64,
    pub ffmpeg: String,
    pub backend_key: String,
    pub quality: Quality,
    pub resolution: Resolution,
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
}

#[derive(Clone, Debug)]
pub enum WorkerEvent {
    FileStarted { batch_id: u64, idx: usize },
    FileProgress { batch_id: u64, idx: usize, pct: Option<f64>, eta: Option<f64>, position: f64 },
    FileFinished { batch_id: u64, idx: usize, outcome: FileOutcome },
    AllFinished { batch_id: u64, stopped: bool },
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

struct Shared {
    job: BatchJob,
    backend_args: Vec<String>,
    stop: AtomicBool,
    pids: Mutex<HashSet<u32>>,
    next: AtomicUsize,
    tx: Sender<WorkerEvent>,
}

/// Handle the UI keeps so it can stop a running batch.
pub struct BatchControl {
    shared: Arc<Shared>,
    join: Option<JoinHandle<()>>,
}

impl BatchControl {
    /// Ask every worker to stop and terminate all running ffmpeg processes so
    /// hours-long encodes end immediately.
    pub fn stop(&self) {
        self.shared.stop.store(true, Ordering::SeqCst);
        let pids: Vec<u32> = self.shared.pids.lock().map(|set| set.iter().copied().collect()).unwrap_or_default();
        for pid in pids {
            terminate_pid(pid);
        }
    }

    pub fn is_stop_requested(&self) -> bool {
        self.shared.stop.load(Ordering::SeqCst)
    }

    /// Wait for the coordinator to finish (used when quitting).
    pub fn join(mut self) {
        if let Some(handle) = self.join.take() {
            let _ = handle.join();
        }
    }
}

/// Start a batch on background threads. The returned receiver yields events
/// until `AllFinished`.
pub fn spawn_batch(job: BatchJob) -> (BatchControl, Receiver<WorkerEvent>) {
    let (tx, rx) = mpsc::channel();
    let backend_args = build_ffmpeg_args(&job.backend_key, job.quality, job.resolution);
    let shared = Arc::new(Shared {
        job,
        backend_args,
        stop: AtomicBool::new(false),
        pids: Mutex::new(HashSet::new()),
        next: AtomicUsize::new(0),
        tx,
    });
    let coordinator_shared = Arc::clone(&shared);
    let join = std::thread::spawn(move || {
        let shared = coordinator_shared;
        let total = shared.job.sources.len();
        let workers = shared.job.concurrency.clamp(1, 16).min(total.max(1));
        let mut handles = Vec::new();
        for _ in 0..workers {
            let worker_shared = Arc::clone(&shared);
            handles.push(std::thread::spawn(move || worker_loop(worker_shared)));
        }
        for handle in handles {
            let _ = handle.join();
        }
        let _ = shared.tx.send(WorkerEvent::AllFinished {
            batch_id: shared.job.batch_id,
            stopped: shared.stop.load(Ordering::SeqCst),
        });
    });
    (BatchControl { shared: Arc::clone(&shared), join: Some(join) }, rx)
}

fn worker_loop(shared: Arc<Shared>) {
    loop {
        if shared.stop.load(Ordering::SeqCst) {
            break;
        }
        let idx = shared.next.fetch_add(1, Ordering::SeqCst);
        if idx >= shared.job.sources.len() {
            break;
        }
        run_one(&shared, idx);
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

const PROTOCOL_PREFIXES: &[&str] = &[
    "frame=", "fps=", "stream_", "bitrate=", "total_size=", "out_time", "speed=", "progress=",
    "dup_frames", "drop_frames", "packet=", "header_tags=", "trailer_tags=",
];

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
        fn MoveFileExW(existing: *const u16, new: *const u16, flags: u32) -> i32;
    }
    // Both inputs come from absolute, cleaned paths inside the output folder.
    // Prefix long paths so the rename also works beyond MAX_PATH.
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
    // flags = 0: never replace an existing destination.
    let ok = unsafe { MoveFileExW(from_w.as_ptr(), to_w.as_ptr(), 0) };
    if ok != 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

#[cfg(not(windows))]
fn move_without_replacing(_from: &Path, _to: &Path) -> std::io::Result<()> {
    // hard_link above is already atomic on the supported Unix targets; never
    // fall back to rename(2), which silently replaces the destination.
    Err(std::io::Error::new(std::io::ErrorKind::Unsupported, "cannot publish without hard links"))
}

/// Encode one file. Returns the outcome; never panics on ffmpeg errors.
fn run_one(shared: &Arc<Shared>, idx: usize) {
    let job = &shared.job;
    let batch_id = job.batch_id;
    let source = &job.sources[idx];
    let final_path = job.finals[idx].clone();
    let _ = shared.tx.send(WorkerEvent::FileStarted { batch_id, idx });
    if shared.stop.load(Ordering::SeqCst) {
        // Cancelled before it ever started: leave it queued, like 1.0.2 did.
        let _ = shared.tx.send(WorkerEvent::FileFinished { batch_id, idx, outcome: FileOutcome::Canceled });
        return;
    }

    let work_path = unique_work_path(Path::new(&final_path));
    let work_string = work_path.to_string_lossy().into_owned();
    let cmd_args = ffmpeg_command(&job.ffmpeg, source, &shared.backend_args, &work_string);

    let total = probe_duration(&job.ffmpeg, source);
    let mut tracker = ProgressTracker::with_total(total);

    let mut cmd = command_with_no_window(&cmd_args[0]);
    cmd.args(&cmd_args[1..]);
    // Run in the output folder: the relative-name safety of the original is
    // preserved by using absolute paths, and the folder must exist first.
    if let Some(dir) = Path::new(&final_path).parent() {
        let _ = fs::create_dir_all(dir);
        cmd.current_dir(dir);
    }
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());

    let mut child: Child = match cmd.spawn() {
        Ok(child) => child,
        Err(err) => {
            let kind = if err.kind() == std::io::ErrorKind::NotFound {
                FailKind::SpawnMissing
            } else {
                FailKind::SpawnOther(err.to_string())
            };
            let _ = shared.tx.send(WorkerEvent::FileFinished {
                batch_id,
                idx,
                outcome: FileOutcome::Failed { kind, detail: String::new() },
            });
            return;
        }
    };
    let pid = child.id();
    if let Ok(mut pids) = shared.pids.lock() {
        pids.insert(pid);
    }
    if shared.stop.load(Ordering::SeqCst) {
        terminate_pid(pid);
    }

    let stderr_pipe = child.stderr.take();
    let stderr_thread = std::thread::spawn(move || match stderr_pipe {
        Some(pipe) => read_all_lines(pipe),
        None => Vec::new(),
    });

    let mut errors: Vec<String> = Vec::new();
    let mut last_reported: Option<Option<f64>> = None;
    let mut smooth_eta: Option<f64> = None;
    let started = Instant::now();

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
                    let (pct, position) = tracker.feed(line);
                    if pct.is_some() || position > 0.0 {
                        if last_reported != Some(pct) {
                            last_reported = Some(pct);
                            let eta = match pct {
                                Some(p) if p >= 100.0 => Some(0.0),
                                Some(p) if p > 0.5 => {
                                    let elapsed = started.elapsed().as_secs_f64();
                                    let raw_eta = (elapsed / (p / 100.0) - elapsed).max(0.0);
                                    let value = match smooth_eta {
                                        Some(prev) if elapsed > 2.0 => prev * 0.65 + raw_eta * 0.35,
                                        _ => raw_eta,
                                    };
                                    smooth_eta = Some(value);
                                    Some(value)
                                }
                                _ => None,
                            };
                            let _ = shared.tx.send(WorkerEvent::FileProgress {
                                batch_id,
                                idx,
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
    let stderr_lines = stderr_thread.join().unwrap_or_default();
    for line in stderr_lines {
        if !line.trim().is_empty() {
            errors.push(line);
        }
    }
    if let Ok(mut pids) = shared.pids.lock() {
        pids.remove(&pid);
    }

    let remove_work = || {
        for _ in 0..10 {
            if !work_path.exists() {
                return;
            }
            if fs::remove_file(&work_path).is_ok() {
                return;
            }
            // ffmpeg may still be shutting down and holding the file open.
            std::thread::sleep(Duration::from_millis(100));
        }
    };

    if shared.stop.load(Ordering::SeqCst) {
        remove_work();
        let _ = shared.tx.send(WorkerEvent::FileFinished { batch_id, idx, outcome: FileOutcome::Canceled });
        return;
    }

    let code = match status {
        Ok(s) => s.code().unwrap_or(-1),
        Err(_) => -1,
    };
    if code != 0 {
        remove_work();
        let start = errors.len().saturating_sub(40);
        let detail = errors[start..].join("\n").trim().to_string();
        let _ = shared.tx.send(WorkerEvent::FileFinished {
            batch_id,
            idx,
            outcome: FileOutcome::Failed { kind: FailKind::Exit(code), detail },
        });
        return;
    }

    // Only a finished encode reaches this point, so the final name never
    // points at a half-written file and an existing file is never overwritten.
    let moved = (|| -> std::io::Result<()> {
        if let Some(dir) = Path::new(&final_path).parent() {
            fs::create_dir_all(dir)?;
        }
        publish_finished(&work_path, Path::new(&final_path))
    })();
    match moved {
        Ok(()) => {
            let _ = shared.tx.send(WorkerEvent::FileFinished {
                batch_id,
                idx,
                outcome: FileOutcome::Done { final_path },
            });
        }
        Err(err) => {
            remove_work();
            let _ = shared.tx.send(WorkerEvent::FileFinished {
                batch_id,
                idx,
                outcome: FileOutcome::Failed { kind: FailKind::Replace(err.to_string()), detail: String::new() },
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::publish_finished;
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
        // The worker removes its unpublished work file after reporting failure.
        fs::remove_file(&work).unwrap();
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
        assert!(!work.exists());
        let _ = fs::remove_dir_all(dir);
    }
}
