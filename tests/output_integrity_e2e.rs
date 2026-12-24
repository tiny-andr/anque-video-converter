//! Real-FFmpeg acceptance for the opt-in post-encode integrity pass.
//! A transparent wrapper records each FFmpeg invocation, so the assertions
//! distinguish the expensive full-decode count passes from ordinary encoding,
//! pre-encode probes and the cheap first-frame colour checks.
//!
//! Run explicitly (about 10 s of synthetic encodes):
//! `cargo test --offline --locked --test output_integrity_e2e -- --ignored --test-threads=1`

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use anque_video_converter::ffmpeg::{count_audio_samples, count_video_frames};
use anque_video_converter::formats::{template_by_id, FileNameMode, ProResProfile, Quality, Resolution};
use anque_video_converter::p0::{AudioFormat, OutputContent};
use anque_video_converter::worker::{self, BatchJob, FailKind, FileOutcome, WorkerEvent};

static N: AtomicU32 = AtomicU32::new(0);

fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("anque-integrity-e2e-{}-{tag}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn real_ffmpeg() -> String {
    let vendor = Path::new(env!("CARGO_MANIFEST_DIR")).join("vendor").join("ffmpeg").join("ffmpeg.exe");
    if vendor.is_file() {
        return vendor.to_string_lossy().into_owned();
    }
    std::env::var("ANQUE_TEST_FFMPEG").expect("set ANQUE_TEST_FFMPEG to a real ffmpeg binary")
}

fn make_source(real: &str, dir: &Path) -> PathBuf {
    let source = dir.join("source.mp4");
    let status = Command::new(real)
        .args([
            "-hide_banner", "-loglevel", "error", "-y",
            "-f", "lavfi", "-i", "testsrc2=s=160x90:r=25:d=1",
            "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000:d=1",
            "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p",
            "-c:a", "aac", "-b:a", "96k", "-shortest", "-movflags", "+faststart",
        ])
        .arg(&source)
        .status()
        .expect("create synthetic source");
    assert!(status.success(), "real FFmpeg could not create the synthetic source");
    source
}

/// A .cmd shim because the worker launches `BatchJob.ffmpeg` directly as an
/// executable. It forwards every argument and exit status unchanged, logging
/// the argument vector before each real invocation.
fn make_logging_wrapper(real: &str, dir: &Path) -> (String, PathBuf) {
    let log = dir.join("ffmpeg-invocations.log");
    let wrapper = dir.join("ffmpeg-wrapper.cmd");
    let script = format!(
        "@echo off\r\nchcp 65001 >nul\r\n>>\"{}\" echo(%*\r\n\"{}\" %*\r\nexit /b %ERRORLEVEL%\r\n",
        log.display(),
        real
    );
    // Project rule for batch files: CRLF, UTF-8 without BOM.
    fs::write(&wrapper, script.as_bytes()).unwrap();
    (wrapper.to_string_lossy().into_owned(), log)
}

fn normal_job(ff: &str, sources: &[PathBuf], out_dir: &Path, final_name: &str, verify: bool) -> BatchJob {
    fs::create_dir_all(out_dir).unwrap();
    BatchJob {
        batch_id: 1,
        ffmpeg: ff.to_string(),
        backend_key: "h264_cpu".into(),
        template: template_by_id("h264-mp4").unwrap(),
        quality: Quality::Low,
        target_size_mib: None,
        merge: false,
        prores_profile: ProResProfile::DEFAULT,
        resolution: Resolution::Source,
        file_name_mode: FileNameMode::Original,
        concurrency: 1,
        verify_output_integrity: verify,
        output_dir: out_dir.to_string_lossy().into_owned(),
        sources: sources.iter().map(|p| p.to_string_lossy().into_owned()).collect(),
        finals: vec![out_dir.join(final_name).to_string_lossy().into_owned()],
        output_content: OutputContent::FullVideo,
        audio_format: AudioFormat::M4a,
        remux_only: false,
        loudness: false,
        copy_video_stream: true,
        extras: Vec::new(),
    }
}

fn run_job(job: BatchJob) -> String {
    let (control, rx) = worker::spawn_batch(job);
    let mut reported: Option<Result<String, (FailKind, String)>> = None;
    loop {
        match rx.recv_timeout(Duration::from_secs(120)).expect("worker reports") {
            WorkerEvent::FileFinished { outcome: FileOutcome::Done { final_path }, .. } => reported = Some(Ok(final_path)),
            WorkerEvent::FileFinished { outcome: FileOutcome::Failed { kind, detail }, .. } => reported = Some(Err((kind, detail))),
            WorkerEvent::FileFinished { outcome: FileOutcome::Canceled, .. } => panic!("unexpected cancel"),
            WorkerEvent::AllFinished { stopped, .. } => {
                assert!(!stopped);
                break;
            }
            _ => {}
        }
    }
    drop(control);
    reported.expect("one terminal outcome").unwrap_or_else(|(kind, detail)| panic!("job failed ({kind:?}): {detail}"))
}

/// `%*` may quote individual tokens; removing quotes keeps token checks stable.
fn invocations(log: &Path) -> String {
    fs::read_to_string(log).unwrap_or_default().replace('"', "")
}

fn frame_count_passes(log: &str) -> usize {
    log.lines()
        .filter(|line| line.contains("-progress pipe:1") && line.contains("-map 0:v:0 -an -f null -"))
        .count()
}

fn audio_count_passes(log: &str) -> usize {
    log.lines().filter(|line| line.contains("astats=metadata=0:reset=0")).count()
}

fn color_first_frame_probes(log: &str) -> usize {
    log.lines().filter(|line| line.contains("-vf showinfo") && line.contains("-frames:v 1")).count()
}

fn assert_no_count_passes(log: &str, label: &str) {
    assert_eq!(frame_count_passes(log), 0, "{label} must not fully decode to count video frames:\n{log}");
    assert_eq!(audio_count_passes(log), 0, "{label} must not fully decode to count audio samples:\n{log}");
    // The cheap metadata + first-frame colour probes are not part of the toggle.
    assert!(log.contains("-hide_banner -i "), "{label} still needs its metadata probe:\n{log}");
    assert!(color_first_frame_probes(log) >= 2, "{label} keeps the source and output first-frame colour checks:\n{log}");
}

fn clear_log(log: &Path) {
    let _ = fs::remove_file(log);
}

#[test]
#[ignore = "real FFmpeg encodes through a logging shim; verifies default-off vs strict count passes"]
fn output_integrity_is_off_by_default_and_controls_only_full_decode_validation() {
    let real = real_ffmpeg();
    let dir = scratch("toggle");
    let source = make_source(&real, &dir);
    let (ff, log) = make_logging_wrapper(&real, &dir);

    // ---- Default-shaped FullVideo encode: no count passes, output still valid.
    let out = dir.join("default-off");
    let final_path = run_job(normal_job(&ff, std::slice::from_ref(&source), &out, "off.mp4", false));
    let off_log = invocations(&log);
    assert_no_count_passes(&off_log, "strict-off full encode");
    assert!(off_log.lines().any(|l| l.contains("-i ") && l.contains(" -f segment ")), "the real encoder did run:\n{off_log}");
    assert_eq!(count_video_frames(&real, &final_path).unwrap(), 25);
    assert!(count_audio_samples(&real, &final_path).unwrap() > 0);

    // ---- Explicit opt-in restores the full strict frame + audio count passes.
    clear_log(&log);
    let out = dir.join("strict-on");
    let final_path = run_job(normal_job(&ff, std::slice::from_ref(&source), &out, "on.mp4", true));
    let on_log = invocations(&log);
    assert!(frame_count_passes(&on_log) >= 3, "strict mode counts the source, closed segments and assembled output:\n{on_log}");
    assert!(audio_count_passes(&on_log) >= 2, "strict mode counts the source and assembled audio:\n{on_log}");
    assert!(color_first_frame_probes(&on_log) >= 2, "strict mode still keeps the colour checks:\n{on_log}");
    assert_eq!(count_video_frames(&real, &final_path).unwrap(), 25);
    assert!(count_audio_samples(&real, &final_path).unwrap() > 0);

    // ---- Audio-only extraction has its own source-vs-export sample gate.
    clear_log(&log);
    let out = dir.join("audio-only");
    let mut audio = normal_job(&ff, std::slice::from_ref(&source), &out, "sound.flac", false);
    audio.output_content = OutputContent::AudioOnly;
    audio.audio_format = AudioFormat::Flac;
    // Audio-only has no video encode and therefore no first-frame output colour
    // check; assert the absence of both full-decode counters plus metadata probe.
    let audio_final = run_job(audio);
    let audio_log = invocations(&log);
    assert_eq!(frame_count_passes(&audio_log), 0, "audio-only never counts video:\n{audio_log}");
    assert_eq!(audio_count_passes(&audio_log), 0, "strict-off audio-only skips source/export sample counts:\n{audio_log}");
    assert!(audio_log.contains("-hide_banner -i "), "metadata probe stays on:\n{audio_log}");
    assert!(audio_log.lines().any(|l| l.contains("-c:a flac") && l.contains("sound.flac.part")), "the real FLAC export ran:\n{audio_log}");
    assert!(count_audio_samples(&real, &audio_final).unwrap() > 0);

    // ---- Separate audio+video has an extra sidecar sample gate.
    clear_log(&log);
    let out = dir.join("separate");
    let mut separate = normal_job(&ff, std::slice::from_ref(&source), &out, "split.mp4", false);
    separate.output_content = OutputContent::Separate;
    separate.copy_video_stream = false;
    let video_final = run_job(separate);
    let separate_log = invocations(&log);
    assert_no_count_passes(&separate_log, "strict-off separate encode");
    assert!(std::path::Path::new(&video_final).is_file());
    assert!(out.join("split_audio.m4a").is_file(), "sidecar still published: {separate_log}");
    assert_eq!(count_video_frames(&real, &video_final).unwrap(), 25);

    // ---- Merge uses a dedicated output gate, also skipped when off.
    clear_log(&log);
    let out = dir.join("merge");
    let mut merge = normal_job(&ff, &[source.clone(), source.clone()], &out, "joined.mp4", false);
    merge.merge = true;
    merge.copy_video_stream = false;
    let merged = run_job(merge);
    let merge_log = invocations(&log);
    assert_eq!(frame_count_passes(&merge_log), 0, "strict-off merge skips merged-output frame counts:\n{merge_log}");
    assert_eq!(audio_count_passes(&merge_log), 0, "strict-off merge skips merged-output audio counts:\n{merge_log}");
    assert!(color_first_frame_probes(&merge_log) >= 3, "merge keeps per-segment and final first-frame colour probes:\n{merge_log}");
    assert_eq!(count_video_frames(&real, &merged).unwrap(), 50);
    assert!(count_audio_samples(&real, &merged).unwrap() > 0);

    let _ = fs::remove_dir_all(&dir);
}
