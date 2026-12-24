//! Real-FFmpeg end-to-end checks for immediate, in-session whole-batch pause.
//! They verify that the same encoder processes are frozen and unfrozen, not
//! restarted from a disk checkpoint. Marked ignored because they encode real
//! synthetic clips. Run explicitly:
//! `cargo test --test pause_resume -- --ignored --nocapture --test-threads=1`

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use anque_video_converter::formats::{template_by_id, FileNameMode, ProResProfile, Quality, Resolution};
use anque_video_converter::worker::{self, BatchJob, FileOutcome, WorkerEvent};

static N: AtomicU32 = AtomicU32::new(0);
/// Real encodes are CPU-heavy; running them one at a time keeps timing checks
/// meaningful and avoids several libaom processes competing for the machine.
static E2E_LOCK: Mutex<()> = Mutex::new(());

fn scratch(tag: &str) -> PathBuf {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("anque-freeze-e2e-{}-{tag}-{n}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn ffmpeg() -> String {
    let vendor = Path::new(env!("CARGO_MANIFEST_DIR")).join("vendor").join("ffmpeg").join("ffmpeg.exe");
    if vendor.is_file() {
        return vendor.to_string_lossy().into_owned();
    }
    std::env::var("ANQUE_TEST_FFMPEG").expect("set ANQUE_TEST_FFMPEG to an ffmpeg 9.x binary with libaom-av1")
}

fn job(batch_id: u64, ff: &str, source: &Path, out_dir: &Path, final_path: &Path) -> BatchJob {
    BatchJob {
        batch_id,
        ffmpeg: ff.to_string(),
        backend_key: "cpu_aom".into(),
        template: template_by_id("av1-mp4").expect("AV1→MP4 template"),
        quality: Quality::Medium,
        target_size_mib: None,
        merge: false,
        prores_profile: ProResProfile::DEFAULT,
        resolution: Resolution::Source,
        file_name_mode: FileNameMode::Original,
        concurrency: 1,
        verify_output_integrity: true,
        output_dir: out_dir.to_string_lossy().into_owned(),
        sources: vec![source.to_string_lossy().into_owned()],
        finals: vec![final_path.to_string_lossy().into_owned()],
        output_content: anque_video_converter::p0::OutputContent::FullVideo,
        audio_format: anque_video_converter::p0::AudioFormat::M4a,
        remux_only: false,
        loudness: false,
        copy_video_stream: true,
        extras: Vec::new(),
    }
}

/// Total size of all temporary encoder files beneath the output folder.
fn work_bytes(dir: &Path) -> u64 {
    let mut total = 0;
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if let Ok(meta) = entry.metadata() {
                if meta.is_dir() {
                    total += work_bytes(&p);
                } else if meta.is_file() {
                    total += meta.len();
                }
            }
        }
    }
    total
}

#[cfg(windows)]
fn cpu_seconds(pid: u32) -> Option<f64> {
    use std::ffi::c_void;
    #[repr(C)]
    struct FileTime {
        low: u32,
        high: u32,
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut c_void;
        fn GetProcessTimes(process: *mut c_void, creation: *mut FileTime, exit: *mut FileTime, kernel: *mut FileTime, user: *mut FileTime) -> i32;
        fn CloseHandle(handle: *mut c_void) -> i32;
    }
    fn ticks(t: &FileTime) -> u64 {
        ((t.high as u64) << 32) | t.low as u64
    }
    unsafe {
        let handle = OpenProcess(0x1000, 0, pid); // PROCESS_QUERY_LIMITED_INFORMATION
        if handle.is_null() {
            return None;
        }
        let (mut creation, mut exit, mut kernel, mut user) = (FileTime { low: 0, high: 0 }, FileTime { low: 0, high: 0 }, FileTime { low: 0, high: 0 }, FileTime { low: 0, high: 0 });
        let ok = GetProcessTimes(handle, &mut creation, &mut exit, &mut kernel, &mut user);
        CloseHandle(handle);
        (ok != 0).then(|| (ticks(&kernel) + ticks(&user)) as f64 / 10_000_000.0)
    }
}

#[cfg(not(windows))]
fn cpu_seconds(_pid: u32) -> Option<f64> {
    None
}

#[cfg(windows)]
fn process_is_gone(pid: u32) -> bool {
    use std::ffi::c_void;
    #[link(name = "kernel32")]
    extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut c_void;
        fn GetExitCodeProcess(handle: *mut c_void, code: *mut u32) -> i32;
        fn CloseHandle(handle: *mut c_void) -> i32;
    }
    unsafe {
        let handle = OpenProcess(0x1000, 0, pid);
        if handle.is_null() {
            return true;
        }
        let mut code = 0u32;
        let ok = GetExitCodeProcess(handle, &mut code);
        CloseHandle(handle);
        // A PID still findable as STILL_ACTIVE could in theory have been
        // reused, so also require that the worker already removed it from its
        // own live-process registry in the caller.
        ok == 0 || code != 259
    }
}

fn drain_quiet(rx: &std::sync::mpsc::Receiver<WorkerEvent>, last_position: &mut f64) {
    loop {
        match rx.recv_timeout(Duration::from_millis(140)) {
            Ok(WorkerEvent::FileProgress { position, .. }) => *last_position = last_position.max(position),
            Ok(other) => panic!("a frozen encoder must emit no terminal/other events, got {other:?}"),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => break,
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => panic!("worker channel closed while paused"),
        }
    }
}

fn validate_video(path: &Path, ff: &str, duration: &str, frames: &str, audio: bool) {
    let probe = Command::new(ff).args(["-hide_banner", "-i"]).arg(path).output().unwrap();
    let banner = String::from_utf8_lossy(&probe.stderr);
    assert!(banner.contains(&format!("Duration: {duration}")), "unexpected duration:\n{banner}");
    assert!(banner.contains("av1 (libaom-av1)"), "not AV1 from libaom:\n{banner}");
    assert_eq!(banner.contains("Audio:"), audio, "unexpected audio-stream presence:\n{banner}");
    if audio {
        assert!(banner.contains("aac (LC)"), "audio track is AAC:\n{banner}");
    }
    let decode = Command::new(ff).args(["-hide_banner", "-v", "error", "-i"]).arg(path).args(["-f", "null", "-"]).output().unwrap();
    assert!(decode.status.success(), "decode failed: {:?}", decode.status);
    assert!(String::from_utf8_lossy(&decode.stderr).trim().is_empty(), "decode errors: {}", String::from_utf8_lossy(&decode.stderr));
    let count = Command::new(ff).args(["-hide_banner", "-nostats", "-i"]).arg(path).args(["-map", "0:v:0", "-f", "null", "-"]).output().unwrap();
    let stats = String::from_utf8_lossy(&count.stderr);
    assert!(stats.contains(frames), "expected {frames} decoded frames:\n{stats}");
}

/// Pause during a long video encode. The same live FFmpeg PID stops burning
/// CPU and writing bytes, emits no events, then continues monotonically after
/// Resume. The produced AV1+AAC file must still be complete and decodable.
#[test]
#[ignore = "real libaom encode + ~2 s deliberate pause; ~15 s"]
fn freeze_stops_live_encoder_and_resume_continues_same_process_to_complete_file() {
    let _guard = E2E_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let ff = ffmpeg();
    let dir = scratch("long");
    let source = dir.join("source 30fps.mp4");
    let out_dir = dir.join("output");
    fs::create_dir_all(&out_dir).unwrap();
    let status = Command::new(&ff)
        .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc2=s=320x180:r=30", "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000", "-t", "24", "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-g", "30", "-c:a", "aac", "-b:a", "128k", "-shortest"])
        .arg(&source)
        .status()
        .expect("generate fixture");
    assert!(status.success());
    let final_path = out_dir.join("clip.mp4");
    let (control, rx) = worker::spawn_batch(job(21, &ff, &source, &out_dir, &final_path));

    let mut pause_at = None;
    while pause_at.is_none() {
        match rx.recv_timeout(Duration::from_secs(120)).expect("encoder reports progress") {
            WorkerEvent::FileProgress { position, .. } if position >= 2.0 => pause_at = Some(position),
            WorkerEvent::FileFinished { outcome, .. } => panic!("encoder ended before pause: {outcome:?}"),
            _ => {}
        }
    }
    let pause_at = pause_at.unwrap();
    let t0 = Instant::now();
    control.pause().expect("live FFmpeg can be frozen");
    let pause_latency = t0.elapsed();
    let held_pids = control.active_pids();
    assert_eq!(held_pids.len(), 1, "one live video encoder expected, got {held_pids:?}");
    eprintln!("pause call returned in {:.1} ms at reported {pause_at:.3}s", pause_latency.as_secs_f64() * 1000.0);
    assert!(pause_latency < Duration::from_secs(1), "freeze should be immediate, took {pause_latency:?}");

    let mut frozen_position = pause_at;
    drain_quiet(&rx, &mut frozen_position);
    let bytes_before = work_bytes(&out_dir);
    let cpu_before = cpu_seconds(held_pids[0]);
    let quiet = rx.recv_timeout(Duration::from_millis(1100));
    assert!(matches!(quiet, Err(std::sync::mpsc::RecvTimeoutError::Timeout)), "frozen encoder emitted {quiet:?}");
    assert_eq!(control.active_pids(), held_pids, "pause must keep the same live child");
    assert_eq!(work_bytes(&out_dir), bytes_before, "suspended encoder must not keep writing output");
    if let (Some(a), Some(b)) = (cpu_before, cpu_seconds(held_pids[0])) {
        let burned = b - a;
        eprintln!("CPU time consumed during 1.1 s pause: {burned:.6} s");
        assert!(burned < 0.03, "frozen process kept consuming CPU: {burned:.3}s");
    }
    assert!(!final_path.exists(), "partial paused work must not be published");
    assert!(!out_dir.join("clip.mp4.part").exists(), "no partial final container may exist yet");

    let t1 = Instant::now();
    control.resume().expect("the same live FFmpeg can be unfrozen");
    let resume_latency = t1.elapsed();
    eprintln!("resume call returned in {:.1} ms", resume_latency.as_secs_f64() * 1000.0);
    assert!(resume_latency < Duration::from_secs(1), "unfreeze should be immediate, took {resume_latency:?}");
    assert_eq!(control.active_pids(), held_pids, "resume must not respawn the encoder");

    let mut resumed_first = None;
    let mut done_path = None;
    let wall = Instant::now();
    loop {
        match rx.recv_timeout(Duration::from_secs(180)).expect("resumed encoder sends events") {
            WorkerEvent::FileProgress { position, .. } => {
                if resumed_first.is_none() {
                    resumed_first = Some(position);
                }
            }
            WorkerEvent::FileFinished { outcome: FileOutcome::Done { final_path }, .. } => done_path = Some(final_path),
            WorkerEvent::FileFinished { outcome, .. } => panic!("unexpected failure after resume: {outcome:?}"),
            WorkerEvent::AllFinished { stopped, .. } => {
                assert!(!stopped);
                break;
            }
            _ => {}
        }
    }
    eprintln!("remaining encode took {:.2}s wall after resume", wall.elapsed().as_secs_f64());
    let resumed_first = resumed_first.expect("progress continues after resume");
    assert!(resumed_first + 1e-6 >= frozen_position, "live encoder restarted instead of continuing: {resumed_first} < {frozen_position}");
    assert_eq!(PathBuf::from(done_path.expect("final path reported")), final_path);
    drop(control);
    assert!(final_path.is_file());
    assert!(!out_dir.join(".anque-video-converter").exists(), "finished work tree cleaned");
    assert!(!out_dir.join("clip.mp4.part").exists());
    validate_video(&final_path, &ff, "00:00:24.00", "frame=  720", true);

    let _ = fs::remove_dir_all(&dir);
}

/// A seven-second video-only source is shorter than the eight-second segment
/// target and produces no closed intermediate segment before EOF. The old disk
/// checkpoint pause therefore saved nothing for such a clip. Freezing must
/// still retain the in-flight work and resume that same encoder to completion.
#[test]
#[ignore = "real libaom encode of a short silent clip + deliberate pause; ~8 s"]
fn short_seven_second_video_without_checkpoint_pauses_and_resumes_in_place() {
    let _guard = E2E_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let ff = ffmpeg();
    let dir = scratch("short");
    let source = dir.join("short silent 7s.mp4");
    let out_dir = dir.join("silent output");
    fs::create_dir_all(&out_dir).unwrap();
    let status = Command::new(&ff)
        .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc2=s=320x180:r=30", "-t", "7", "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-g", "30", "-an"])
        .arg(&source)
        .status()
        .expect("generate short silent fixture");
    assert!(status.success());
    let final_path = out_dir.join("short.mp4");
    let (control, rx) = worker::spawn_batch(job(22, &ff, &source, &out_dir, &final_path));

    let mut pause_position = None;
    let mut start_pid = None;
    while pause_position.is_none() {
        match rx.recv_timeout(Duration::from_secs(120)).expect("short encoder reports progress") {
            WorkerEvent::FileProgress { position, .. } if position > 0.0 => {
                let t = Instant::now();
                control.pause().expect("short clip encoder can be frozen");
                eprintln!("short clip: pause returned in {:.1} ms at reported {position:.3}s", t.elapsed().as_secs_f64() * 1000.0);
                assert!(t.elapsed() < Duration::from_secs(1));
                pause_position = Some(position);
                start_pid = Some(control.active_pids());
            }
            WorkerEvent::FileFinished { outcome, .. } => panic!("short clip ended before pause: {outcome:?}"),
            _ => {}
        }
    }
    let mut frozen_position = pause_position.unwrap();
    let held_pids = start_pid.unwrap();
    assert_eq!(held_pids.len(), 1);
    drain_quiet(&rx, &mut frozen_position);
    let bytes_before = work_bytes(&out_dir);
    let quiet = rx.recv_timeout(Duration::from_millis(700));
    assert!(matches!(quiet, Err(std::sync::mpsc::RecvTimeoutError::Timeout)), "frozen short clip emitted {quiet:?}");
    assert_eq!(control.active_pids(), held_pids);
    assert_eq!(work_bytes(&out_dir), bytes_before);
    assert!(!final_path.exists());
    // Seven seconds is below the eight-second segment target, so the encoder
    // has not closed the source into complete output yet. The pause mechanism
    // does not depend on a checkpoint: it preserved the running process.

    control.resume().expect("short clip encoder unfreezes");
    assert_eq!(control.active_pids(), held_pids);
    let mut resumed_first = None;
    let mut done_path = None;
    loop {
        match rx.recv_timeout(Duration::from_secs(120)).expect("short resume sends events") {
            WorkerEvent::FileProgress { position, .. } => {
                if resumed_first.is_none() {
                    resumed_first = Some(position);
                }
            }
            WorkerEvent::FileFinished { outcome: FileOutcome::Done { final_path }, .. } => done_path = Some(final_path),
            WorkerEvent::FileFinished { outcome, .. } => panic!("short clip failed after resume: {outcome:?}"),
            WorkerEvent::AllFinished { stopped, .. } => {
                assert!(!stopped);
                break;
            }
            _ => {}
        }
    }
    assert!(resumed_first.expect("progress after resume") + 1e-6 >= frozen_position);
    assert_eq!(PathBuf::from(done_path.expect("short output reported")), final_path);
    drop(control);
    assert!(final_path.is_file());
    assert!(!out_dir.join(".anque-video-converter").exists());
    assert!(!out_dir.join("short.mp4.part").exists());
    validate_video(&final_path, &ff, "00:00:07.00", "frame=  210", false);

    let _ = fs::remove_dir_all(&dir);
}

/// Stop/close cleanup must work while the child is suspended: dropping the
/// control terminates the frozen encoder, reports Canceled/AllFinished, never
/// publishes a partial file and removes the hidden work tree.
#[test]
#[ignore = "real libaom encode stopped while frozen; ~4 s"]
fn dropping_control_while_paused_terminates_the_frozen_encoder_and_cleans_up() {
    let _guard = E2E_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let ff = ffmpeg();
    let dir = scratch("stop");
    let source = dir.join("source.mp4");
    let out_dir = dir.join("output");
    fs::create_dir_all(&out_dir).unwrap();
    let status = Command::new(&ff)
        .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc2=s=320x180:r=30", "-t", "14", "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-g", "30", "-an"])
        .arg(&source)
        .status()
        .expect("generate stop fixture");
    assert!(status.success());
    let final_path = out_dir.join("never published.mp4");
    let (control, rx) = worker::spawn_batch(job(23, &ff, &source, &out_dir, &final_path));

    loop {
        match rx.recv_timeout(Duration::from_secs(120)).expect("encoder reports progress before stop") {
            WorkerEvent::FileProgress { position, .. } if position > 0.0 => break,
            WorkerEvent::FileFinished { outcome, .. } => panic!("ended before stop: {outcome:?}"),
            _ => {}
        }
    }
    control.pause().expect("pause before stop");
    let pids = control.active_pids();
    assert_eq!(pids.len(), 1);
    let start = Instant::now();
    drop(control); // same RAII path used when the app's batch state is dropped
    eprintln!("drop/stop cleanup returned in {:.1} ms", start.elapsed().as_secs_f64() * 1000.0);
    assert!(start.elapsed() < Duration::from_secs(5));

    let mut canceled = false;
    loop {
        match rx.recv_timeout(Duration::from_secs(20)).expect("stopped worker reports completion") {
            WorkerEvent::FileFinished { outcome: FileOutcome::Canceled, .. } => canceled = true,
            WorkerEvent::FileFinished { outcome, .. } => panic!("stopped work must not finish as {outcome:?}"),
            WorkerEvent::AllFinished { stopped, .. } => {
                assert!(stopped);
                break;
            }
            _ => {}
        }
    }
    assert!(canceled, "frozen encoder should be reported as canceled");
    assert!(!final_path.exists(), "stopped work must never publish output");
    assert!(!out_dir.join("never published.mp4.part").exists());
    assert!(!out_dir.join(".anque-video-converter").exists(), "stopped work tree cleaned");
    #[cfg(windows)]
    for pid in pids {
        // The child was terminated and reaped while it had been suspended.
        assert!(process_is_gone(pid), "frozen FFmpeg pid {pid} is still running after stop");
    }

    let _ = fs::remove_dir_all(&dir);
}