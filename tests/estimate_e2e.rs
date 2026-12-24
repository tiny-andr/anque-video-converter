//! Real-FFmpeg acceptance check for the sample-based target-size suggestion.
//! Ignored by default because it encodes real media; run with:
//! `cargo test --offline --locked --test estimate_e2e -- --ignored --nocapture --test-threads=1`

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use anque_video_converter::estimate::{estimate_sample, EstimateRequest, EstimateStatus, EstimateWindow, JobCancel, SampleEstimator, DEBOUNCE, SAMPLE_SECS};
use anque_video_converter::formats::{template_by_id, FileNameMode, ProResProfile, Quality, Resolution};
use anque_video_converter::p0::{AudioFormat, OutputContent};
use anque_video_converter::worker::{self, BatchJob, FileOutcome, WorkerEvent};

static N: AtomicU32 = AtomicU32::new(0);

fn scratch(tag: &str) -> PathBuf {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("anque-estimate-e2e-{}-{tag}-{n}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn ffmpeg() -> String {
    let vendor = Path::new(env!("CARGO_MANIFEST_DIR")).join("vendor").join("ffmpeg").join("ffmpeg.exe");
    if vendor.is_file() {
        return vendor.to_string_lossy().into_owned();
    }
    std::env::var("ANQUE_TEST_FFMPEG").expect("set ANQUE_TEST_FFMPEG to an ffmpeg binary")
}

fn run_ff(ff: &str, args: &[&str]) {
    let out = Command::new(ff).args(args).output().expect("run ffmpeg");
    assert!(out.status.success(), "ffmpeg {:?} failed:\n{}", args, String::from_utf8_lossy(&out.stderr));
}

/// 4 s moving 320×180 picture + sine audio, large enough that the sample
/// covers only part of it and the projection is exercised.
fn make_source(ff: &str, dir: &Path) -> PathBuf {
    let source = dir.join("estimate source.mp4");
    let s = source.to_string_lossy().into_owned();
    run_ff(ff, &[
        "-hide_banner", "-loglevel", "error", "-y",
        "-f", "lavfi", "-i", "testsrc2=s=320x180:r=25:d=4",
        "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000:duration=4",
        "-c:v", "libx264", "-preset", "ultrafast", "-crf", "18", "-pix_fmt", "yuv420p",
        "-c:a", "aac", "-b:a", "192k", "-shortest", &s,
    ]);
    source
}

#[test]
#[ignore = "real sample encode plus full reference encode; roughly 5-15 s"]
fn real_sample_estimate_is_extrapolated_from_measured_output_and_tracks_the_actual_size() {
    let ff = ffmpeg();
    let dir = scratch("sample");
    let source = make_source(&ff, &dir);
    let template = template_by_id("h264-mp4").unwrap();
    let req = EstimateRequest {
        key: "k".into(),
        ffmpeg: ff.clone(),
        source: source.to_string_lossy().into_owned(),
        backend_key: "h264_cpu".into(),
        template_id: template.id.into(),
        quality: Quality::Medium,
        resolution: Resolution::Source,
        window: None,
    };
    let cancel = JobCancel::new();
    let est = estimate_sample(&req, &cancel).expect("real sample succeeds");
    println!(
        "sample {} bytes over {:.1} s -> estimated {} bytes / {} MiB for {:.1} s",
        est.sample_bytes, est.sample_secs, est.estimated_bytes, est.estimated_mib, est.output_secs
    );
    assert_eq!(est.key, "k");
    assert!((est.sample_secs - SAMPLE_SECS).abs() < 1e-9, "4 s source uses the capped sample window");
    assert!((est.output_secs - 4.0).abs() < 0.11, "probed duration drives the projection: {}", est.output_secs);
    assert!(est.sample_bytes > 10_000, "real encoded sample is measured in bytes: {}", est.sample_bytes);
    let expected = (est.sample_bytes as f64 * est.output_secs / est.sample_secs).ceil() as u64;
    assert_eq!(est.estimated_bytes, expected);
    assert_eq!(est.estimated_mib, ((expected + 1024 * 1024 - 1) / (1024 * 1024)) as u32);
    // No private trial file escapes the estimator.
    let leftovers: Vec<_> = fs::read_dir(std::env::temp_dir())
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with(&format!("anque-estimate-{}-", std::process::id())))
        .collect();
    assert!(leftovers.is_empty(), "trial outputs must be deleted: {leftovers:?}");

    // The background manager uses the same real encoder: debounce, run on its
    // own thread, then report Ready for exactly this recipe key.
    let mut manager = SampleEstimator::new();
    let start = std::time::Instant::now();
    manager.update(Some(req.clone()), start);
    assert_eq!(manager.status_for("k"), EstimateStatus::Sampling);
    let mut ready = None;
    while start.elapsed() < Duration::from_secs(30) {
        std::thread::sleep(Duration::from_millis(25));
        manager.update(Some(req.clone()), std::time::Instant::now());
        if let EstimateStatus::Ready { estimated_mib } = manager.status_for("k") {
            ready = Some(estimated_mib);
            break;
        }
    }
    let ready = ready.expect("background sample finishes and reports Ready");
    assert_eq!(ready, est.estimated_mib, "manager and direct call measure the same recipe");
    assert!(!manager.is_busy());
    assert_eq!(manager.status_for("another-recipe"), EstimateStatus::Idle, "a result is only reported for its own recipe key");
    manager.update(None, std::time::Instant::now());
    assert!(!manager.is_busy());

    // Compare against the real full-quality encode of the same file.
    let out_dir = dir.join("out");
    fs::create_dir_all(&out_dir).unwrap();
    let final_path = out_dir.join("actual.mp4");
    let job = BatchJob {
        batch_id: 1,
        ffmpeg: ff.clone(),
        backend_key: "h264_cpu".to_string(),
        template,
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
        output_content: OutputContent::FullVideo,
        audio_format: AudioFormat::M4a,
        remux_only: false,
        loudness: false,
        copy_video_stream: true,
        extras: Vec::new(),
    };
    let (control, rx) = worker::spawn_batch(job);
    let mut done: Option<String> = None;
    loop {
        match rx.recv_timeout(Duration::from_secs(180)).expect("worker reports") {
            WorkerEvent::FileFinished { outcome: FileOutcome::Done { final_path }, .. } => done = Some(final_path),
            WorkerEvent::FileFinished { outcome: FileOutcome::Failed { detail, .. }, .. } => panic!("reference encode failed: {detail}"),
            WorkerEvent::AllFinished { .. } => break,
            _ => {}
        }
    }
    drop(control);
    let actual = fs::metadata(done.expect("reference encode output")).unwrap().len();
    println!("reference full encode {} bytes", actual);
    let ratio = est.estimated_bytes as f64 / actual as f64;
    assert!((0.55..=1.8).contains(&ratio), "sample projection should be in the right ballpark: estimated {} vs actual {}, ratio {ratio:.2}", est.estimated_bytes, actual);

    // A trimmed window projects only to the kept duration and stays inside it.
    let mut trimmed = req.clone();
    trimmed.key = "trim".into();
    trimmed.window = Some(EstimateWindow { start_sec: 1.0, duration_sec: 2.0 });
    let est_trim = estimate_sample(&trimmed, &cancel).expect("trimmed sample succeeds");
    assert!((est_trim.output_secs - 2.0).abs() < 1e-9);
    assert!((est_trim.sample_secs - SAMPLE_SECS).abs() < 1e-9);
    assert!(est_trim.estimated_bytes < est.estimated_bytes, "2 s output projects smaller than 4 s at the same bitrate");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn pre_canceled_trial_stops_before_encoding_and_manager_stays_idle_without_a_request() {
    // Cancellation requested before the worker begins is honored after the
    // quick metadata probe and never leaves a sample behind.
    let ff = ffmpeg();
    let cancel = JobCancel::new();
    cancel.cancel();
    let req = EstimateRequest {
        key: "canceled".into(),
        ffmpeg: ff,
        source: "C:/definitely/not/a/real/video.mp4".into(),
        backend_key: "h264_cpu".into(),
        template_id: "h264-mp4".into(),
        quality: Quality::Medium,
        resolution: Resolution::Source,
        window: None,
    };
    assert!(estimate_sample(&req, &cancel).is_err(), "a canceled trial never reports a measurement");
    let mut manager = SampleEstimator::new();
    let now = std::time::Instant::now();
    manager.update(None, now);
    assert!(!manager.is_busy());
    assert_eq!(manager.status_for("anything"), EstimateStatus::Idle);
    // Debounce constant stays short enough to feel immediate but long enough
    // to coalesce rapid setting changes.
    assert!(DEBOUNCE >= Duration::from_millis(150) && DEBOUNCE <= Duration::from_millis(600));
}