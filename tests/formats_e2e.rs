//! Real-FFmpeg end-to-end checks for every built-in output template.
//!
//! Each template is run through the real worker pipeline (private audio pass,
//! segmented video encode, stream-copy assembly, atomic publish) using the
//! bundled FFmpeg's CPU encoders. The produced file is inspected and fully
//! decoded. Ignored by default because these are real encodes; run with:
//! `cargo test --offline --locked --test formats_e2e -- --ignored --nocapture --test-threads=1`

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use anque_video_converter::formats::{
    backend_by_key, build_video_args_for, knob_summary_for, template_by_id, FileNameMode, OutputTemplate, ProResProfile,
    Quality, Resolution, OUTPUT_TEMPLATES,
};
use anque_video_converter::worker::{self, BatchJob, FileOutcome, WorkerEvent};

static N: AtomicU32 = AtomicU32::new(0);

fn scratch(tag: &str) -> PathBuf {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("anque-formats-e2e-{}-{tag}-{n}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn ffmpeg() -> String {
    let vendor = Path::new(env!("CARGO_MANIFEST_DIR")).join("vendor").join("ffmpeg").join("ffmpeg.exe");
    if vendor.is_file() {
        return vendor.to_string_lossy().into_owned();
    }
    std::env::var("ANQUE_TEST_FFMPEG").expect("set ANQUE_TEST_FFMPEG to an ffmpeg binary with the software encoders")
}

/// Ten seconds at 24 fps: longer than the 8 s segment target, so final
/// assembly really concatenates independently closed segments for every codec.
fn make_source(ff: &str, dir: &Path, with_audio: bool, seconds: u32) -> PathBuf {
    let source = dir.join(if with_audio { "source with audio.mp4" } else { "silent source.mp4" });
    let mut cmd = Command::new(ff);
    cmd.args([
        "-hide_banner",
        "-loglevel",
        "error",
        "-y",
        "-f",
        "lavfi",
        "-i",
        "testsrc2=s=160x90:r=24",
    ]);
    if with_audio {
        cmd.args(["-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000"]);
    }
    cmd.args(["-t", &seconds.to_string(), "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-g", "24"]);
    if with_audio {
        cmd.args(["-c:a", "aac", "-b:a", "128k", "-shortest"]);
    } else {
        cmd.arg("-an");
    }
    cmd.arg(&source);
    let out = cmd.output().expect("run ffmpeg to generate fixture");
    assert!(out.status.success(), "fixture generation failed: {}", String::from_utf8_lossy(&out.stderr));
    source
}

fn cpu_backend_for(template: &OutputTemplate) -> &'static str {
    match template.video {
        anque_video_converter::formats::VideoCodec::Av1 => "cpu_aom",
        anque_video_converter::formats::VideoCodec::H264 => "h264_cpu",
        anque_video_converter::formats::VideoCodec::Hevc => "hevc_cpu",
        anque_video_converter::formats::VideoCodec::Vp9 => "vp9_cpu",
        anque_video_converter::formats::VideoCodec::ProRes => "prores_cpu",
    }
}

fn run_template(
    ff: &str,
    source: &Path,
    out_dir: &Path,
    template: &'static OutputTemplate,
    backend_key: &str,
    quality: Quality,
    profile: ProResProfile,
) -> PathBuf {
    fs::create_dir_all(out_dir).unwrap();
    let final_path = out_dir.join(format!("clip{}", template.extension()));
    let job = BatchJob {
        batch_id: 1,
        ffmpeg: ff.to_string(),
        backend_key: backend_key.to_string(),
        template,
        quality,
        target_size_mib: None,
        merge: false,
        prores_profile: profile,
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
    };
    let (control, rx) = worker::spawn_batch(job);
    let mut reported = None;
    let stopped;
    loop {
        match rx.recv_timeout(Duration::from_secs(240)).expect("worker reports within 240 s") {
            WorkerEvent::FileFinished { outcome: FileOutcome::Done { final_path }, .. } => reported = Some(final_path),
            WorkerEvent::FileFinished { outcome, .. } => panic!("{} {backend_key} failed: {outcome:?}", template.id),
            WorkerEvent::AllFinished { stopped: s, .. } => {
                stopped = s;
                break;
            }
            _ => {}
        }
    }
    drop(control);
    assert!(!stopped);
    let reported = PathBuf::from(reported.expect("a finished output"));
    assert_eq!(reported, final_path);
    assert!(final_path.is_file(), "published file missing: {}", final_path.display());
    assert!(!out_dir.join(".anque-video-converter").exists(), "work tree must be cleaned up");
    assert!(!out_dir.join(format!("clip{}{}", template.extension(), ".part")).exists());
    final_path
}

fn validate(path: &Path, ff: &str, template: &OutputTemplate, with_audio: bool) -> String {
    let probe = Command::new(ff).args(["-hide_banner", "-i"]).arg(path).output().unwrap();
    let banner = String::from_utf8_lossy(&probe.stderr).into_owned();
    let video_markers: &[&str] = match template.video {
        anque_video_converter::formats::VideoCodec::Av1 => &["Video: av1"],
        anque_video_converter::formats::VideoCodec::H264 => &["Video: h264"],
        anque_video_converter::formats::VideoCodec::Hevc => &["Video: hevc"],
        anque_video_converter::formats::VideoCodec::Vp9 => &["Video: vp9"],
        anque_video_converter::formats::VideoCodec::ProRes => &["Video: prores"],
    };
    assert!(
        video_markers.iter().any(|m| banner.contains(m)),
        "{} expected one of {video_markers:?}:\n{banner}",
        template.id
    );
    let container_marker = match template.container {
        anque_video_converter::formats::Container::Mp4 | anque_video_converter::formats::Container::Mov => "Input #0, mov,mp4,m4a,3gp,3g2,mj2",
        anque_video_converter::formats::Container::Mkv | anque_video_converter::formats::Container::WebM => "Input #0, matroska,webm",
    };
    assert!(banner.contains(container_marker), "{} container mismatch:\n{banner}", template.id);
    let audio_marker: &[&str] = match template.audio {
        anque_video_converter::formats::AudioCodec::Aac => &["Audio: aac"],
        anque_video_converter::formats::AudioCodec::Opus => &["Audio: opus"],
        anque_video_converter::formats::AudioCodec::PcmS24le => &["Audio: pcm_s24le"],
    };
    assert_eq!(banner.contains("Audio:"), with_audio, "{} audio presence:\n{banner}", template.id);
    if with_audio {
        assert!(audio_marker.iter().any(|m| banner.contains(m)), "{} expected {audio_marker:?}:\n{banner}", template.id);
    }
    // WebM and Matroska share an input demuxer name; the EBML DocType tells
    // them apart, so check the actual bytes rather than trusting the extension.
    let head = fs::read(path).unwrap();
    let magic = String::from_utf8_lossy(&head[..head.len().min(64)]);
    match template.container {
        anque_video_converter::formats::Container::WebM => assert!(magic.contains("webm"), "{} is not WebM DocType", template.id),
        anque_video_converter::formats::Container::Mkv => assert!(magic.contains("matroska"), "{} is not Matroska DocType", template.id),
        _ => {}
    }
    // Every frame must decode without a single error-level diagnostic.
    let decode = Command::new(ff)
        .args(["-hide_banner", "-nostats", "-v", "error", "-i"])
        .arg(path)
        .args(["-f", "null", "-"])
        .output()
        .unwrap();
    let errs = String::from_utf8_lossy(&decode.stderr);
    assert!(decode.status.success(), "{} decode failed: {errs}", template.id);
    assert!(errs.trim().is_empty(), "{} decode reported errors: {errs}", template.id);
    banner
}

#[test]
#[ignore = "real FFmpeg encodes of 10 s clips for all 10 templates; roughly 30-90 s"]
fn every_builtin_template_produces_a_decodable_file_with_its_declared_codecs() {
    let ff = ffmpeg();
    let dir = scratch("all");
    let source = make_source(&ff, &dir, true, 10);
    // Display order is part of the product decision.
    let order: Vec<&str> = OUTPUT_TEMPLATES.iter().map(|t| t.id).collect();
    assert_eq!(
        order,
        vec!["h264-mp4", "h264-mkv", "hevc-mp4", "hevc-mkv", "av1-mp4", "av1-mkv", "av1-webm", "vp9-webm", "vp9-mkv", "prores-mov"]
    );
    assert_eq!(template_by_id("h264-mp4"), Some(template_by_id("h264-mp4").unwrap()));
    for template in OUTPUT_TEMPLATES {
        let backend = cpu_backend_for(template);
        assert!(backend_by_key(backend).is_some());
        let out_dir = dir.join(format!("out-{}", template.id));
        let started = std::time::Instant::now();
        let output = run_template(&ff, &source, &out_dir, template, backend, Quality::Medium, ProResProfile::DEFAULT);
        let banner = validate(&output, &ff, template, true);
        let audio_line = banner.lines().find(|l| l.contains("Audio:")).unwrap_or("").trim();
        let video_line = banner.lines().find(|l| l.contains("Video:")).unwrap_or("").trim();
        eprintln!(
            "{:<11} {:<10} {:>6.1}s {:>8} bytes | {} | {}",
            template.id,
            backend,
            started.elapsed().as_secs_f64(),
            fs::metadata(&output).unwrap().len(),
            video_line.split(',').next().unwrap_or(""),
            audio_line.split(',').next().unwrap_or("")
        );
        assert!(fs::metadata(&output).unwrap().len() > 1024);
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "real silent ProRes encode plus one short lossy check; roughly 5-15 s"]
fn video_only_sources_skip_audio_for_new_templates_too() {
    let ff = ffmpeg();
    let dir = scratch("silent");
    let source = make_source(&ff, &dir, false, 2);
    for id in ["h264-mp4", "vp9-webm", "prores-mov"] {
        let template = template_by_id(id).unwrap();
        let out_dir = dir.join(format!("out-{id}"));
        let output = run_template(&ff, &source, &out_dir, template, cpu_backend_for(template), Quality::Low, ProResProfile::Proxy);
        let banner = validate(&output, &ff, template, false);
        assert!(!banner.contains("Audio:"), "{id} invented an audio stream:\n{banner}");
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "real ProRes encodes for all six profiles; roughly 5-15 s"]
fn every_prores_profile_encodes_with_its_declared_chroma_format() {
    let ff = ffmpeg();
    let dir = scratch("prores");
    let source = make_source(&ff, &dir, true, 2);
    let template = template_by_id("prores-mov").unwrap();
    for profile in ProResProfile::ALL {
        let out_dir = dir.join(format!("out-{}", profile.key()));
        let output = run_template(&ff, &source, &out_dir, template, "prores_cpu", Quality::Medium, profile);
        let banner = validate(&output, &ff, template, true);
        let video_line = banner.lines().find(|l| l.contains("Video:")).unwrap();
        match profile {
            ProResProfile::Proxy | ProResProfile::Lt | ProResProfile::Standard | ProResProfile::Hq => {
                assert!(video_line.contains("yuv422p10le"), "{} expected 4:2:2 10-bit: {video_line}", profile.display());
            }
            ProResProfile::Four4444 | ProResProfile::Four4444Xq => {
                // prores_ks accepts yuv444p10le input for 4444 but FFmpeg 9.1
                // emits 12-bit 4:4:4; the decoded frame format is the truth.
                assert!(video_line.contains("yuv444p12le"), "{} expected 4:4:4 12-bit: {video_line}", profile.display());
            }
        }
        eprintln!("ProRes {:<8} -> {} bytes | {}", profile.display(), fs::metadata(&output).unwrap().len(), video_line.trim());
    }
    let _ = fs::remove_dir_all(&dir);
}

/// Pure argument checks that do not need an encode. Runs in the normal suite.
#[test]
fn new_backend_argument_tables_are_complete_and_prores_uses_profiles() {
    let h264_high = build_video_args_for("h264_cpu", Quality::High, ProResProfile::DEFAULT, Resolution::Source);
    assert_eq!(h264_high, ["-c:v", "libx264", "-preset", "medium", "-crf", "18", "-g", "240"].map(String::from));
    let hevc_low = build_video_args_for("hevc_nvidia", Quality::Low, ProResProfile::DEFAULT, Resolution::Fhd1080);
    assert_eq!(&hevc_low[..2], ["-c:v", "hevc_nvenc"].map(String::from).as_slice());
    assert!(hevc_low.windows(2).any(|w| w[0] == "-cq" && w[1] == "34"));
    assert!(hevc_low.windows(2).any(|w| w[0] == "-vf"));
    assert_eq!(hevc_low.last().unwrap(), "240");

    let vp9 = build_video_args_for("vp9_cpu", Quality::Medium, ProResProfile::DEFAULT, Resolution::Source);
    assert_eq!(&vp9[..2], ["-c:v", "libvpx-vp9"].map(String::from).as_slice());
    assert!(vp9.windows(2).any(|w| w[0] == "-b:v" && w[1] == "0"));
    assert!(vp9.windows(2).any(|w| w[0] == "-crf" && w[1] == "31"));
    assert!(vp9.windows(2).any(|w| w[0] == "-row-mt" && w[1] == "1"));

    let prores = build_video_args_for("prores_cpu", Quality::Low, ProResProfile::Four4444Xq, Resolution::Hd720);
    assert_eq!(&prores[..2], ["-c:v", "prores_ks"].map(String::from).as_slice());
    assert!(prores.windows(2).any(|w| w[0] == "-profile:v" && w[1] == "4444xq"));
    assert!(prores.windows(2).any(|w| w[0] == "-pix_fmt" && w[1] == "yuv444p10le"));
    assert!(prores.windows(2).any(|w| w[0] == "-vendor" && w[1] == "apl0"));
    // Quality tiers must not leak into ProRes: every profile yields the same
    // profile-driven argument list regardless of the remembered lossy tier.
    assert_eq!(prores, build_video_args_for("prores_cpu", Quality::High, ProResProfile::Four4444Xq, Resolution::Hd720));
    assert_eq!(knob_summary_for("prores_cpu", Quality::Medium, ProResProfile::Hq), "10-bit 4:2:2");
    assert_eq!(knob_summary_for("prores_cpu", Quality::Medium, ProResProfile::Four4444), "12-bit 4:4:4");
}

/// Hardware paths that actually initialize on this machine are exercised
/// through the complete pipeline too. Backends that fail the real trial run
/// are skipped, exactly as the UI greys them out. On machines with an Intel
/// QSV-capable CPU this covers the default H.264→MP4 hardware selection.
#[test]
#[ignore = "real hardware encodes for whichever H.264/H.265/AV1 accelerators pass probing; 0-15 s"]
fn available_hardware_backends_run_the_complete_pipeline() {
    let ff = ffmpeg();
    let dir = scratch("hardware");
    let source = make_source(&ff, &dir, true, 10);
    let mut exercised = 0;
    for (codec, template_id) in [
        (anque_video_converter::formats::VideoCodec::H264, "h264-mp4"),
        (anque_video_converter::formats::VideoCodec::Hevc, "hevc-mp4"),
        (anque_video_converter::formats::VideoCodec::Av1, "av1-mp4"),
    ] {
        let template = template_by_id(template_id).unwrap();
        for backend in anque_video_converter::formats::backends_for(codec).filter(|b| b.hardware) {
            if !anque_video_converter::ffmpeg::probe_backend(&ff, backend) {
                eprintln!("skip {:<14} ({}) - trial run unavailable here", backend.key, backend.codec);
                continue;
            }
            let out_dir = dir.join(format!("out-{}", backend.key));
            let started = std::time::Instant::now();
            let output = run_template(&ff, &source, &out_dir, template, backend.key, Quality::Medium, ProResProfile::DEFAULT);
            let banner = validate(&output, &ff, template, true);
            let line = banner.lines().find(|l| l.contains("Video:")).unwrap_or("").trim();
            eprintln!("ok   {:<14} ({}) {:.1}s | {}", backend.key, backend.codec, started.elapsed().as_secs_f64(), line.split(',').next().unwrap_or(""));
            exercised += 1;
        }
    }
    if exercised == 0 {
        eprintln!("no hardware encoder initialized on this machine; software paths are covered by the other tests");
    }
    let _ = fs::remove_dir_all(&dir);
}

/// Real regression for the libx265 CPU frame-loss bug (2026-12-22): a
/// 25 fps / 17.3 s source spans multiple GOPs. With libx265's default B-frames
/// the segment muxer emitted 237 + 192 = 429 of 432 frames and left a 0.12 s
/// gap. The worker's frame-level assembly gate now rejects any such loss;
/// with B-frames disabled for this backend every source frame survives.
#[test]
#[ignore = "real libx265 CPU multi-segment encode; roughly 5-15 s"]
fn hevc_cpu_multisegment_encode_keeps_every_source_frame() {
    let ff = ffmpeg();
    let dir = scratch("libx265-frames");
    let source = dir.join("source 25fps 17.3s.mp4");
    let status = Command::new(&ff)
        .args([
            "-hide_banner", "-loglevel", "error", "-y",
            "-f", "lavfi", "-i", "testsrc2=s=160x90:r=25",
            "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000",
            "-t", "17.3", "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-g", "48",
            "-c:a", "aac", "-b:a", "128k", "-shortest",
        ])
        .arg(&source)
        .status()
        .expect("generate multi-GOP fixture");
    assert!(status.success());
    let expected = anque_video_converter::ffmpeg::count_video_frames(&ff, &source.to_string_lossy()).expect("count source frames");
    assert!(expected >= 430, "fixture should span several GOPs, got {expected} frames");
    let out_dir = dir.join("out");
    let template = template_by_id("hevc-mp4").unwrap();
    let output = run_template(&ff, &source, &out_dir, template, "hevc_cpu", Quality::Medium, ProResProfile::DEFAULT);
    validate(&output, &ff, template, true);
    let actual = anque_video_converter::ffmpeg::count_video_frames(&ff, &output.to_string_lossy()).expect("count output frames");
    assert_eq!(actual, expected, "libx265 CPU output must keep every decoded source frame");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "one real short H.264 publish plus a late-collision retry; roughly 1-3 s"]
fn custom_filename_publishes_literally_then_numbers_a_late_collision_without_overwriting() {
    let ff = ffmpeg();
    let dir = scratch("custom-name");
    let source = make_source(&ff, &dir, true, 2);
    let out_dir = dir.join("成片输出");
    fs::create_dir_all(&out_dir).unwrap();
    let template = template_by_id("h264-mp4").unwrap();
    let planned = out_dir.join("旅行成片_精选_.mp4");
    let job = |batch_id: u64| BatchJob {
        batch_id,
        ffmpeg: ff.clone(),
        backend_key: "h264_cpu".into(),
        template,
        quality: Quality::Low,
        target_size_mib: None,
        merge: false,
        prores_profile: ProResProfile::DEFAULT,
        resolution: Resolution::Source,
        file_name_mode: FileNameMode::Custom,
        concurrency: 1,
        verify_output_integrity: true,
        output_dir: out_dir.to_string_lossy().into_owned(),
        sources: vec![source.to_string_lossy().into_owned()],
        finals: vec![planned.to_string_lossy().into_owned()],
        output_content: anque_video_converter::p0::OutputContent::FullVideo,
        audio_format: anque_video_converter::p0::AudioFormat::M4a,
        remux_only: false,
        loudness: false,
        copy_video_stream: true,
        extras: Vec::new(),
    };
    let run = |job: BatchJob| -> String {
        let (control, rx) = worker::spawn_batch(job);
        let mut result = None;
        loop {
            match rx.recv_timeout(Duration::from_secs(120)).expect("worker reports") {
                WorkerEvent::FileFinished { outcome: FileOutcome::Done { final_path }, .. } => result = Some(final_path),
                WorkerEvent::FileFinished { outcome, .. } => panic!("custom-name job failed: {outcome:?}"),
                WorkerEvent::AllFinished { stopped, .. } => {
                    assert!(!stopped);
                    break;
                }
                _ => {}
            }
        }
        drop(control);
        result.expect("a finished custom-name output")
    };
    let first = PathBuf::from(run(job(1)));
    assert_eq!(first, planned);
    assert!(first.is_file());
    validate(&first, &ff, template, true);
    let original_bytes = fs::read(&first).unwrap();

    // The originally planned file now belongs to the first result. The second
    // task must still publish a playable result, numbered rather than replaced.
    let second = PathBuf::from(run(job(2)));
    assert_eq!(second, out_dir.join("旅行成片_精选_ (2).mp4"));
    assert!(second.is_file());
    assert_eq!(fs::read(&planned).unwrap(), original_bytes, "the first result occupying the planned custom name is untouched");
    validate(&second, &ff, template, true);
    let _ = fs::remove_dir_all(&dir);
}
