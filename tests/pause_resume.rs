//! Real-FFmpeg end-to-end check for whole-batch pause and resume.
//!
//! Marked ignored because it actually encodes a synthetic clip and takes tens
//! of seconds. Run explicitly:
//! `cargo test --test pause_resume -- --ignored --nocapture`

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use av1_batch_converter::presets::{FileNameMode, Quality, Resolution};
use av1_batch_converter::session::{self, SavedState};
use av1_batch_converter::worker::{self, BatchJob, FileOutcome, WorkerEvent};

static N: AtomicU32 = AtomicU32::new(0);
/// Both real encodes set the process-wide `AV1BC_SESSION` override, so they
/// must never run concurrently inside one test binary.
static E2E_LOCK: Mutex<()> = Mutex::new(());

fn scratch(tag: &str) -> PathBuf {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("av1bc-e2e-{}-{tag}-{n}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn ffmpeg() -> String {
    let vendor = Path::new(env!("CARGO_MANIFEST_DIR")).join("vendor").join("ffmpeg").join("ffmpeg.exe");
    if vendor.is_file() {
        return vendor.to_string_lossy().into_owned();
    }
    std::env::var("AV1BC_TEST_FFMPEG").expect("set AV1BC_TEST_FFMPEG to an ffmpeg 9.x binary with libaom-av1")
}

#[test]
#[ignore = "real segmented libaom encode; ~30 s"]
fn whole_batch_pause_saves_real_progress_and_resume_publishes_a_complete_file() {
    let _guard = E2E_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let ff = ffmpeg();
    let dir = scratch("pause");
    let source = dir.join("source 30fps.mp4");
    let out_dir = dir.join("成片 output");
    fs::create_dir_all(&out_dir).unwrap();
    let manifest = dir.join("state.session.json");
    std::env::set_var("AV1BC_SESSION", &manifest);

    // 24 s, 30 fps synthetic source (H.264 + AAC).
    let status = Command::new(&ff)
        .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc2=s=320x180:r=30", "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000", "-t", "24", "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-g", "30", "-c:a", "aac", "-b:a", "128k", "-shortest"])
        .arg(&source)
        .status()
        .expect("run ffmpeg to create fixture");
    assert!(status.success(), "fixture generation failed");

    let final_path = out_dir.join("clip.mp4");
    let job = BatchJob {
        batch_id: 7,
        ffmpeg: ff.clone(),
        backend_key: "cpu_aom".into(),
        quality: Quality::Medium,
        resolution: Resolution::Source,
        file_name_mode: FileNameMode::Original,
        concurrency: 2,
        output_dir: out_dir.to_string_lossy().into_owned(),
        sources: vec![source.to_string_lossy().into_owned()],
        finals: vec![final_path.to_string_lossy().into_owned()],
    };
    let (control, rx) = worker::spawn_batch(job.clone(), None);
    let mut pause_sent = false;
    let mut paused_boundary = 0.0;
    let started = std::time::Instant::now();
    loop {
        match rx.recv_timeout(Duration::from_secs(120)).expect("first run sends an event before timeout") {
            WorkerEvent::FileProgress { position, pct, .. } => {
                if !pause_sent && position >= 2.0 {
                    eprintln!("pause requested at reported {position:.3}s ({pct:?}%)");
                    control.pause();
                    pause_sent = true;
                }
            }
            WorkerEvent::FileFinished { outcome: FileOutcome::Paused { boundary, pct }, .. } => {
                eprintln!("paused at boundary {boundary:.6}s pct={pct:?}");
                paused_boundary = boundary;
            }
            WorkerEvent::AllFinished { stopped, paused, .. } => {
                assert!(!stopped, "pause must not be reported as stop");
                assert!(paused, "batch should settle in Paused");
                break;
            }
            WorkerEvent::FileFinished { outcome: other, .. } => panic!("unexpected outcome before pause: {other:?}"),
            _ => {}
        }
    }
    eprintln!("first run took {:.2}s wall", started.elapsed().as_secs_f64());
    assert!(pause_sent, "encoder finished before progress reached the pause point");
    assert!(paused_boundary > 0.0, "graceful pause should have saved closed segments");
    assert!(!final_path.exists(), "paused work must not publish a partial final file");
    let saved = session::load(&manifest).expect("manifest readable").expect("paused transcript exists");
    assert_eq!(saved.tasks.len(), 1);
    let task = &saved.tasks[0];
    assert!(matches!(task.state, SavedState::Active), "task must be resumable, got {:?}", task.state);
    assert!(task.checkpoint.audio_done, "audio pass should be checkpointed");
    assert!(!task.checkpoint.runs.is_empty(), "at least one closed segment run");
    assert!((task.checkpoint.boundary - paused_boundary).abs() < 1e-6);
    let work = PathBuf::from(&task.work_dir);
    assert!(work.join("audio.m4a").is_file());
    for (_, part) in task.checkpoint.parts() {
        let p = work.join(&part.name);
        assert!(p.is_file(), "saved segment exists: {}", p.display());
        assert_eq!(fs::metadata(&p).unwrap().len(), part.bytes);
    }

    // Resume from disk exactly as a relaunched app would.
    let (control2, rx2) = worker::spawn_batch(job, Some(saved));
    let resume_started = std::time::Instant::now();
    let mut done_path = None;
    loop {
        match rx2.recv_timeout(Duration::from_secs(180)).expect("resume sends events") {
            WorkerEvent::FileProgress { position, .. } => {
                assert!(position + 1e-6 >= paused_boundary, "resumed progress restarts at saved boundary, got {position} < {paused_boundary}");
            }
            WorkerEvent::FileFinalizing { .. } => eprintln!("resumed run reached final assembly"),
            WorkerEvent::FileFinished { outcome: FileOutcome::Done { final_path }, .. } => done_path = Some(final_path),
            WorkerEvent::AllFinished { stopped, paused, .. } => {
                assert!(!stopped && !paused, "second run should finish normally");
                break;
            }
            _ => {}
        }
    }
    drop(control2);
    eprintln!("resume took {:.2}s wall", resume_started.elapsed().as_secs_f64());
    let actual = done_path.expect("publish reported final path");
    assert_eq!(PathBuf::from(&actual), final_path);
    assert!(final_path.is_file() && fs::metadata(&final_path).unwrap().len() > 0);
    assert!(!manifest.exists(), "finished batch clears its resume manifest");
    assert!(!out_dir.join(".av1-batch-converter").exists(), "finished batch removes its hidden work tree");
    assert!(!out_dir.join("clip.mp4.av1part").exists(), "no temp publication file remains");
    assert!(out_dir.join("clip.mp4").is_file());

    // Decode every stream and check duration/audio bitrate from FFmpeg itself.
    let probe = Command::new(&ff).args(["-hide_banner", "-i"]).arg(&final_path).output().unwrap();
    let banner = String::from_utf8_lossy(&probe.stderr);
    assert!(banner.contains("Duration: 00:00:24.00"), "final duration should be exactly 24 s:\n{banner}");
    assert!(banner.contains("av1 (libaom-av1)"), "video decodes as AV1 from libaom:\n{banner}");
    assert!(banner.contains("aac (LC)"), "audio track is AAC:\n{banner}");
    // A 128k AAC target reports ~127 kb/s average on this mono sine fixture;
      // the exact requested bitrate is pinned by the argument builder tests.
      assert!(banner.contains("127 kb/s") || banner.contains("128 kb/s"), "medium tier AAC stream present:\n{banner}");
    let decode = Command::new(&ff).args(["-hide_banner", "-v", "error", "-i"]).arg(&final_path).args(["-f", "null", "-"]).output().unwrap();
    assert!(decode.status.success(), "ffmpeg decode exit: {:?}", decode.status);
    assert!(String::from_utf8_lossy(&decode.stderr).trim().is_empty(), "decode errors: {}", String::from_utf8_lossy(&decode.stderr));
    let count = Command::new(&ff).args(["-hide_banner", "-nostats", "-i"]).arg(&final_path).args(["-map", "0:v:0", "-f", "null", "-"]).output().unwrap();
    let stats = String::from_utf8_lossy(&count.stderr);
    assert!(stats.contains("frame=  720"), "expected 24 s * 30 fps = 720 decoded frames:\n{stats}");

    std::env::remove_var("AV1BC_SESSION");
    let _ = fs::remove_dir_all(&dir);
}

/// Regression for the real failure on a video-only MP4: the audio pre-pass
/// used to run unconditionally and FFmpeg rejected the empty output with
/// "Output file does not contain any stream". A silent source must skip that
/// pass, keep its video checkpoint resumable, and publish a playable video-only
/// AV1 MP4.
#[test]
#[ignore = "real segmented libaom encode of a silent clip; ~20 s"]
fn silent_source_skips_audio_and_pauses_resumes_into_video_only_av1() {
    let _guard = E2E_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let ff = ffmpeg();
    let dir = scratch("silent");
    let source = dir.join("silent source 30fps.mp4");
    let out_dir = dir.join("silent output");
    fs::create_dir_all(&out_dir).unwrap();
    let manifest = dir.join("silent.session.json");
    std::env::set_var("AV1BC_SESSION", &manifest);

    // 24 s, 30 fps H.264 fixture with deliberately no audio input at all.
    let status = Command::new(&ff)
        .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc2=s=192x108:r=30", "-t", "24", "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-g", "30", "-an"])
        .arg(&source)
        .status()
        .expect("run ffmpeg to create silent fixture");
    assert!(status.success(), "silent fixture generation failed");

    let final_path = out_dir.join("silent.mp4");
    let job = BatchJob {
        batch_id: 8,
        ffmpeg: ff.clone(),
        backend_key: "cpu_aom".into(),
        quality: Quality::Medium,
        resolution: Resolution::Source,
        file_name_mode: FileNameMode::Original,
        concurrency: 1,
        output_dir: out_dir.to_string_lossy().into_owned(),
        sources: vec![source.to_string_lossy().into_owned()],
        finals: vec![final_path.to_string_lossy().into_owned()],
    };

    let (control, rx) = worker::spawn_batch(job.clone(), None);
    let mut pause_sent = false;
    let mut paused_boundary = 0.0;
    let started = std::time::Instant::now();
    loop {
        match rx.recv_timeout(Duration::from_secs(120)).expect("silent first run sends events") {
            WorkerEvent::FileProgress { position, .. } => {
                if !pause_sent && position > 0.0 {
                    eprintln!("silent: pause requested at reported {position:.3}s");
                    control.pause();
                    pause_sent = true;
                }
            }
            WorkerEvent::FileFinished { outcome: FileOutcome::Paused { boundary, pct }, .. } => {
                eprintln!("silent: paused at boundary {boundary:.6}s pct={pct:?}");
                paused_boundary = boundary;
            }
            WorkerEvent::AllFinished { stopped, paused, .. } => {
                assert!(!stopped, "a pause is not a stop");
                assert!(paused, "silent batch should settle in Paused");
                break;
            }
            WorkerEvent::FileFinished { outcome: other, .. } => panic!("silent source failed or finished before pause: {other:?}"),
            _ => {}
        }
    }
    eprintln!("silent: first run took {:.2}s wall", started.elapsed().as_secs_f64());
    assert!(pause_sent, "silent encode never reported progress");
    assert!(paused_boundary > 0.0, "graceful pause should save a closed video segment");
    assert!(!final_path.exists(), "paused silent work must not publish a partial file");

    let saved = session::load(&manifest).expect("manifest readable").expect("paused silent manifest exists");
    let task = &saved.tasks[0];
    assert!(matches!(task.state, SavedState::Active));
    assert!(task.checkpoint.audio_absent, "video-only source must be remembered as having no audio");
    assert!(!task.checkpoint.audio_done && task.checkpoint.audio_bytes == 0);
    assert!(!task.checkpoint.runs.is_empty(), "silent video segments are checkpointed");
    assert!((task.checkpoint.boundary - paused_boundary).abs() < 1e-6);
    let work = PathBuf::from(&task.work_dir);
    assert!(!work.join("audio.m4a").exists(), "no empty or invented audio file should exist for a silent source");
    for (_, part) in task.checkpoint.parts() {
        assert!(work.join(&part.name).is_file(), "saved silent segment exists");
    }

    // Resume from the saved silent manifest, exactly as after an app restart.
    let (control2, rx2) = worker::spawn_batch(job, Some(saved));
    let resume_started = std::time::Instant::now();
    let mut done_path = None;
    loop {
        match rx2.recv_timeout(Duration::from_secs(180)).expect("silent resume sends events") {
            WorkerEvent::FileProgress { position, .. } => {
                assert!(position + 1e-6 >= paused_boundary, "resumed progress restarts at the saved boundary");
            }
            WorkerEvent::FileFinished { outcome: FileOutcome::Done { final_path }, .. } => done_path = Some(final_path),
            WorkerEvent::AllFinished { stopped, paused, .. } => {
                assert!(!stopped && !paused, "silent resume should finish normally");
                break;
            }
            _ => {}
        }
    }
    drop(control2);
    eprintln!("silent: resume took {:.2}s wall", resume_started.elapsed().as_secs_f64());
    assert_eq!(PathBuf::from(done_path.expect("publish reported final path")), final_path);
    assert!(final_path.is_file() && fs::metadata(&final_path).unwrap().len() > 0);
    assert!(!manifest.exists(), "finished silent batch clears its manifest");
    assert!(!out_dir.join(".av1-batch-converter").exists(), "finished silent batch removes its work tree");
    assert!(!out_dir.join("silent.mp4.av1part").exists());

    let probe = Command::new(&ff).args(["-hide_banner", "-i"]).arg(&final_path).output().unwrap();
    let banner = String::from_utf8_lossy(&probe.stderr);
    assert!(banner.contains("Duration: 00:00:24.00"), "video-only final duration should be exactly 24 s:\n{banner}");
    assert!(banner.contains("av1 (libaom-av1)"), "final is AV1 from libaom:\n{banner}");
    assert!(!banner.contains("Audio:"), "video-only input must produce a video-only MP4:\n{banner}");
    assert!(!banner.contains("aac"), "no invented AAC stream:\n{banner}");
    let decode = Command::new(&ff).args(["-hide_banner", "-v", "error", "-i"]).arg(&final_path).args(["-f", "null", "-"]).output().unwrap();
    assert!(decode.status.success(), "ffmpeg decode exit: {:?}", decode.status);
    assert!(String::from_utf8_lossy(&decode.stderr).trim().is_empty(), "decode errors: {}", String::from_utf8_lossy(&decode.stderr));
    let count = Command::new(&ff).args(["-hide_banner", "-nostats", "-i"]).arg(&final_path).args(["-map", "0:v:0", "-f", "null", "-"]).output().unwrap();
    let stats = String::from_utf8_lossy(&count.stderr);
    assert!(stats.contains("frame=  720"), "expected 24 s * 30 fps = 720 decoded frames:\n{stats}");

    std::env::remove_var("AV1BC_SESSION");
    let _ = fs::remove_dir_all(&dir);
}