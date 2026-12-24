//! Real-FFmpeg acceptance checks for the P1 fidelity tail. Ignored by default
//! because they encode real media; run with:
//! `cargo test --offline --locked --test p1_e2e -- --ignored --nocapture --test-threads=1`

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use anque_video_converter::ffmpeg::{self, count_audio_samples, count_video_frames};
use anque_video_converter::formats::{backend_by_key, template_by_id, FileNameMode, OutputTemplate, ProResProfile, Quality, Resolution};
use anque_video_converter::hdr2sdr::{self, sdr_output_issues, HdrSource, HdrTreatment};
use anque_video_converter::p0::{AudioFormat, OutputContent, TaskExtras};
use anque_video_converter::worker::{self, BatchJob, FailKind, FileOutcome, WorkerEvent};

static N: AtomicU32 = AtomicU32::new(0);

fn scratch(tag: &str) -> PathBuf {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("anque-p1-e2e-{}-{tag}-{n}", std::process::id()));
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

fn run_ff(ff: &str, args: &[&str]) -> String {
    let out = Command::new(ff).args(args).output().expect("run ffmpeg");
    assert!(out.status.success(), "ffmpeg {:?} failed:\n{}", args, String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn banner(ff: &str, path: &Path) -> String {
    let out = Command::new(ff).args(["-hide_banner", "-i"]).arg(path).output().unwrap();
    String::from_utf8_lossy(&out.stderr).into_owned()
}

fn job_for(ff: &str, source: &Path, out_dir: &Path, template: &'static OutputTemplate, backend: &str) -> BatchJob {
    fs::create_dir_all(out_dir).unwrap();
    let final_path = out_dir.join(format!("clip{}", template.extension()));
    BatchJob {
        batch_id: 1,
        ffmpeg: ff.to_string(),
        backend_key: backend.to_string(),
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
    }
}

fn run_job(job: BatchJob) -> Result<String, (FailKind, String)> {
    let (control, rx) = worker::spawn_batch(job);
    let mut reported: Option<Result<String, (FailKind, String)>> = None;
    loop {
        match rx.recv_timeout(Duration::from_secs(240)).expect("worker reports within 240 s") {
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
    reported.expect("one file outcome")
}

/// 2 s HDR10 HEVC source with explicit BT.2020/PQ tags, static mastering
/// metadata, AAC audio, global tags and two chapters.
fn make_tagged_hdr_source(ff: &str, dir: &Path) -> PathBuf {
    let raw = dir.join("hdr_raw.mp4");
    let raw_s = raw.to_string_lossy().into_owned();
    run_ff(ff, &[
        "-hide_banner", "-loglevel", "error", "-y",
        "-f", "lavfi", "-i", "testsrc2=s=160x90:r=25:d=2",
        "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000:d=2",
        "-c:v", "libx265", "-preset", "ultrafast", "-pix_fmt", "yuv420p10le",
        "-x265-params", "log-level=error:hdr10=1:colorprim=bt2020:transfer=smpte2084:colormatrix=bt2020nc:master-display=G(13250,34500)B(7500,3000)R(34000,16000)WP(15635,16450)L(10000000,1):max-cll=1000,400",
        "-c:a", "aac", "-b:a", "96k", "-shortest", "-movflags", "+faststart", &raw_s,
    ]);
    let meta = dir.join("meta.txt");
    fs::write(
        &meta,
        ";FFMETADATA1\ntitle=Probe Title\nartist=Probe Artist\ncomment=fidelity check\n\n[CHAPTER]\nTIMEBASE=1/1000\nSTART=0\nEND=1000\ntitle=Opening\n\n[CHAPTER]\nTIMEBASE=1/1000\nSTART=1000\nEND=2000\ntitle=Second Half\n",
    )
    .unwrap();
    let source = dir.join("tagged source.mp4");
    let source_s = source.to_string_lossy().into_owned();
    let meta_s = meta.to_string_lossy().into_owned();
    run_ff(ff, &[
        "-hide_banner", "-loglevel", "error", "-y", "-i", &raw_s, "-i", &meta_s,
        "-map", "0:v:0", "-map", "0:a:0", "-map_metadata", "1", "-map_chapters", "1", "-c", "copy", "-movflags", "+faststart", &source_s,
    ]);
    source
}

fn audio_packet_hash(ff: &str, path: &Path) -> String {
    let out = run_ff(ff, &["-hide_banner", "-loglevel", "error", "-i", &path.to_string_lossy(), "-map", "0:a:0", "-c", "copy", "-f", "streamhash", "-hash", "sha256", "-"]);
    out.lines().rfind(|l| l.starts_with("0,") || l.starts_with("0 ")).map(str::trim).unwrap_or("").to_string()
}

fn audio_packet_count(ff: &str, path: &Path) -> usize {
    let out = run_ff(ff, &["-hide_banner", "-loglevel", "error", "-i", &path.to_string_lossy(), "-map", "0:a:0", "-c", "copy", "-f", "framehash", "-hash", "sha256", "-"]);
    out.lines().filter(|l| l.starts_with("0,") || l.starts_with("0 ")).count()
}

#[test]
#[ignore = "real libx265 HDR encode with metadata, chapters and AAC passthrough; roughly 5-20 s"]
fn hdr_encode_automatically_maps_to_sdr_while_keeping_chapters_tags_and_same_codec_audio_packets() {
    let ff = ffmpeg();
    let dir = scratch("fidelity-hdr");
    let source = make_tagged_hdr_source(&ff, &dir);
    let src_banner = banner(&ff, &source);
    assert!(src_banner.contains("Chapters:") && src_banner.contains("Opening") && src_banner.contains("Second Half"), "{src_banner}");
    let src_color = ffmpeg::probe_video_color(&ff, &source.to_string_lossy()).expect("source colour info");
    assert!(src_color.is_hdr(), "{src_color:?}");
    assert!(src_color.mastering.is_some() && src_color.content_light.is_some(), "{src_color:?}");
    assert_eq!(hdr2sdr::treatment(&src_color), HdrTreatment::ToneMap(HdrSource::Pq), "PQ source must be recognised without any user option");

    let template = template_by_id("hevc-mp4").unwrap();
    let out_dir = dir.join("out");
    let output = run_job(job_for(&ff, &source, &out_dir, template, "hevc_cpu")).expect("automatic HDR to SDR encode succeeds");
    let output = PathBuf::from(output);
    let out_banner = banner(&ff, &output);
    // Global metadata.
    assert!(out_banner.contains("title           : Probe Title"), "{out_banner}");
    assert!(out_banner.contains("artist          : Probe Artist"), "{out_banner}");
    assert!(out_banner.contains("comment         : fidelity check"), "{out_banner}");
    // Chapters aligned to the whole original timeline.
    assert!(out_banner.contains("Chapters:"), "{out_banner}");
    assert!(out_banner.contains("Chapter #0:0: start 0.000000, end 1.000000") && out_banner.contains("Opening"), "{out_banner}");
    assert!(out_banner.contains("Chapter #0:1: start 1.000000, end 2.000000") && out_banner.contains("Second Half"), "{out_banner}");
    // The HDR source was mapped automatically: ordinary 8-bit BT.709 SDR,
    // with every PQ/BT.2020 tag and all HDR static metadata gone.
    let out_color = ffmpeg::probe_video_color(&ff, &output.to_string_lossy()).expect("output colour info");
    let issues = sdr_output_issues(&out_color);
    assert!(issues.is_empty(), "{issues:?}\nsource={src_color:?}\noutput={out_color:?}");
    assert!(!out_color.is_hdr(), "output must no longer claim HDR: {out_color:?}");
    assert_eq!(ffmpeg::pixel_format_bit_depth(out_color.pix_fmt.as_deref().unwrap()), Some(8), "{out_color:?}");
    assert_eq!(out_color.space.as_deref(), Some("bt709"));
    assert_eq!(out_color.primaries.as_deref(), Some("bt709"));
    assert_eq!(out_color.transfer.as_deref(), Some("bt709"));
    assert!(out_color.mastering.is_none() && out_color.content_light.is_none(), "{out_color:?}");
    // Same-codec audio (AAC → AAC/MP4, no trim, no loudness) was passed through:
    // every compressed packet and its hash matches the source.
    assert_eq!(audio_packet_hash(&ff, &output), audio_packet_hash(&ff, &source), "AAC packets must be copied, not encoded a second time");
    assert!(audio_packet_count(&ff, &output) > 10);
    assert_eq!(count_video_frames(&ff, &output.to_string_lossy()).unwrap(), count_video_frames(&ff, &source.to_string_lossy()).unwrap());
    assert_eq!(count_audio_samples(&ff, &output.to_string_lossy()).unwrap(), count_audio_samples(&ff, &source.to_string_lossy()).unwrap());
    assert!(!out_dir.join(".anque-video-converter").exists());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "real libx265 encode of a trimmed HDR clip; roughly 5-15 s"]
fn trimmed_hdr_encode_auto_maps_to_sdr_keeps_metadata_but_drops_misaligned_chapters() {
    let ff = ffmpeg();
    let dir = scratch("fidelity-trim");
    let source = make_tagged_hdr_source(&ff, &dir);
    let template = template_by_id("hevc-mp4").unwrap();
    let out_dir = dir.join("out");
    let mut job = job_for(&ff, &source, &out_dir, template, "hevc_cpu");
    let frames = count_video_frames(&ff, &source.to_string_lossy()).unwrap();
    let trim = anque_video_converter::p0::FrameRange::new(5, frames - 26).unwrap();
    job.extras = vec![TaskExtras { trim: Some(trim), subtitles: Vec::new(), removed_subtitles: Vec::new(), ..Default::default() }];
    let output = PathBuf::from(run_job(job).expect("trimmed HDR encode succeeds"));
    let out_banner = banner(&ff, &output);
    assert!(out_banner.contains("title           : Probe Title"), "{out_banner}");
    assert!(!out_banner.contains("Chapters:"), "trimmed timeline must not inherit unadjusted chapter times:\n{out_banner}");
    let src_color = ffmpeg::probe_video_color(&ff, &source.to_string_lossy()).unwrap();
    let out_color = ffmpeg::probe_video_color(&ff, &output.to_string_lossy()).unwrap();
    assert_eq!(hdr2sdr::treatment(&src_color), HdrTreatment::ToneMap(HdrSource::Pq));
    assert!(sdr_output_issues(&out_color).is_empty(), "trimmed HDR output must still be mapped SDR: {out_color:?}");
    assert!(!out_color.is_hdr());
    assert_eq!(count_video_frames(&ff, &output.to_string_lossy()).unwrap(), trim.frame_count());
    // Trimmed audio must be re-encoded for sample-accurate boundaries, so its
    // compressed packet hash is not expected to equal the whole source.
    assert_ne!(audio_packet_hash(&ff, &output), audio_packet_hash(&ff, &source));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "real hardware QSV encode when available; roughly 2-10 s, skipped without QSV"]
fn h264_qsv_hdr_source_used_to_fail_on_8bit_but_now_automatically_maps_to_sdr() {
    let ff = ffmpeg();
    let Some(backend) = backend_by_key("h264_intel") else { panic!("h264_qsv backend entry") };
    if !ffmpeg::probe_backend(&ff, backend) {
        eprintln!("skip: h264_qsv unavailable on this machine");
        return;
    }
    let dir = scratch("fidelity-qsv");
    let source = make_tagged_hdr_source(&ff, &dir);
    let template = template_by_id("h264-mp4").unwrap();
    let out_dir = dir.join("out");
    let job = job_for(&ff, &source, &out_dir, template, "h264_intel");
    let final_path = PathBuf::from(job.finals[0].clone());
    let output = PathBuf::from(run_job(job).expect("automatic mapping turns the HDR source into a valid 8-bit SDR deliverable"));
    assert_eq!(output, final_path);
    let out_color = ffmpeg::probe_video_color(&ff, &output.to_string_lossy()).unwrap();
    assert!(sdr_output_issues(&out_color).is_empty(), "{out_color:?}");
    assert!(!out_color.is_hdr());
    assert_eq!(ffmpeg::pixel_format_bit_depth(out_color.pix_fmt.as_deref().unwrap()), Some(8), "{out_color:?}");
    assert!(!out_dir.join(".anque-video-converter").exists(), "work tree cleaned");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "real hardware QSV encode when available; roughly 2-10 s, skipped without QSV"]
fn hevc_qsv_hdr_source_is_automatically_mapped_to_sdr_and_passes_the_sdr_gate() {
    let ff = ffmpeg();
    let Some(backend) = backend_by_key("hevc_intel") else { panic!("hevc_qsv backend entry") };
    if !ffmpeg::probe_backend(&ff, backend) {
        eprintln!("skip: hevc_qsv unavailable on this machine");
        return;
    }
    let dir = scratch("fidelity-qsv-ok");
    let source = make_tagged_hdr_source(&ff, &dir);
    let template = template_by_id("hevc-mp4").unwrap();
    let out_dir = dir.join("out");
    let output = PathBuf::from(run_job(job_for(&ff, &source, &out_dir, template, "hevc_intel")).expect("HEVC QSV encodes the automatically mapped SDR picture"));
    let src_color = ffmpeg::probe_video_color(&ff, &source.to_string_lossy()).unwrap();
    assert_eq!(hdr2sdr::treatment(&src_color), HdrTreatment::ToneMap(HdrSource::Pq));
    let out_color = ffmpeg::probe_video_color(&ff, &output.to_string_lossy()).unwrap();
    assert!(sdr_output_issues(&out_color).is_empty(), "source={src_color:?} output={out_color:?}");
    assert!(!out_color.is_hdr(), "{out_color:?}");
    assert!(out_color.mastering.is_none() && out_color.content_light.is_none(), "{out_color:?}");
    let _ = fs::remove_dir_all(&dir);
}
// ------------------------------------------------------------------ hard subtitles

fn make_black_clip(ff: &str, dir: &Path, seconds: &str, with_audio: bool) -> PathBuf {
    let source = dir.join(format!("black {seconds}s.mp4"));
    let p = source.to_string_lossy().into_owned();
    let mut args: Vec<String> = vec![
        "-hide_banner".into(), "-loglevel".into(), "error".into(), "-y".into(),
        "-f".into(), "lavfi".into(), "-i".into(), format!("color=c=black:s=160x90:r=25:d={seconds}"),
    ];
    if with_audio {
        args.extend(["-f".into(), "lavfi".into(), "-i".into(), format!("sine=frequency=440:sample_rate=48000:d={seconds}")]);
    }
    args.extend(["-c:v".into(), "libx264".into(), "-preset".into(), "ultrafast".into(), "-pix_fmt".into(), "yuv420p".into(), "-g".into(), "25".into()]);
    if with_audio {
        args.extend(["-c:a".into(), "aac".into(), "-b:a".into(), "96k".into(), "-shortest".into()]);
    } else {
        args.push("-an".into());
    }
    args.push(p);
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    run_ff(ff, &refs);
    source
}

/// Decode one frame at `sec` as packed RGB24 (160×90 → 43,200 bytes).
fn rgb_frame(ff: &str, path: &Path, sec: &str) -> Vec<u8> {
    let out = Command::new(ff)
        .args(["-hide_banner", "-loglevel", "error", "-ss", sec, "-i"])
        .arg(path)
        .args(["-frames:v", "1", "-pix_fmt", "rgb24", "-f", "rawvideo", "-"])
        .output()
        .expect("decode rgb frame");
    assert!(out.status.success(), "rgb frame decode failed: {}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(out.stdout.len(), 160 * 90 * 3, "expected one 160x90 rgb24 frame at {sec}s");
    out.stdout
}

fn count_pixels(rgb: &[u8], test: impl Fn(u8, u8, u8) -> bool) -> usize {
    rgb.chunks_exact(3).filter(|p| test(p[0], p[1], p[2])).count()
}

#[test]
#[ignore = "real libx264 burn-in and soft-embed comparison encode; roughly 5-15 s"]
fn hard_burned_srt_is_pixels_with_no_subtitle_track_while_soft_mode_stays_default() {
    let ff = ffmpeg();
    let dir = scratch("burn-srt");
    let source = make_black_clip(&ff, &dir, "2", true);
    let srt = dir.join("black 2s.srt");
    fs::write(&srt, "1\n00:00:00,200 --> 00:00:01,800\nBURN TEST\n").unwrap();
    let template = template_by_id("h264-mp4").unwrap();

    // Soft embed remains the default: a subtitle track exists and the picture stays black.
    let soft_dir = dir.join("soft");
    let mut soft_job = job_for(&ff, &source, &soft_dir, template, "h264_cpu");
    soft_job.extras = vec![TaskExtras { trim: None, subtitles: vec![srt.to_string_lossy().into_owned()], removed_subtitles: Vec::new(), burn_in: false, subtitle_style: Default::default() }];
    let soft = PathBuf::from(run_job(soft_job).expect("soft embed still works"));
    let soft_banner = banner(&ff, &soft);
    assert!(soft_banner.contains("Subtitle: mov_text"), "{soft_banner}");
    let soft_rgb = rgb_frame(&ff, &soft, "1.0");
    assert_eq!(count_pixels(&soft_rgb, |r, g, b| r > 180 && g > 180 && b > 180), 0, "soft subtitles must not be painted into pixels");

    // Burn mode: pixels change, no subtitle stream is muxed, frames/audio intact.
    let burn_dir = dir.join("burn");
    let mut burn_job = job_for(&ff, &source, &burn_dir, template, "h264_cpu");
    burn_job.extras = vec![TaskExtras { trim: None, subtitles: vec![srt.to_string_lossy().into_owned()], removed_subtitles: Vec::new(), burn_in: true, subtitle_style: Default::default() }];
    let burned = PathBuf::from(run_job(burn_job).expect("burn-in succeeds"));
    let burn_banner = banner(&ff, &burned);
    assert!(burn_banner.contains("Video: h264"), "{burn_banner}");
    assert!(!burn_banner.contains("Subtitle:"), "burn-in must not add a soft subtitle track:\n{burn_banner}");
    let burn_rgb = rgb_frame(&ff, &burned, "1.0");
    // libass antialiasing at this tiny 160×90 fixture peaks around 175/255; any
    // clearly non-black glyph pixels prove the subtitle was painted in.
    let bright = count_pixels(&burn_rgb, |r, g, b| r > 80 && g > 80 && b > 80);
    assert!(bright > 20, "burned subtitle should paint legible pixels into the black frame, got {bright}");
    let before = rgb_frame(&ff, &burned, "0.05");
    let lit_before = count_pixels(&before, |r, g, b| r > 80 && g > 80 && b > 80);
    assert!(lit_before < bright / 4, "subtitle should not be visible before its start time: {lit_before} vs {bright}");
    assert_eq!(count_video_frames(&ff, &burned.to_string_lossy()).unwrap(), count_video_frames(&ff, &source.to_string_lossy()).unwrap());
    assert_eq!(count_audio_samples(&ff, &burned.to_string_lossy()).unwrap(), count_audio_samples(&ff, &source.to_string_lossy()).unwrap());
    assert!(!burn_dir.join(".anque-video-converter").exists());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "real trimmed ASS burn-in encode; roughly 5-15 s"]
fn trimmed_ass_burn_is_rendered_on_the_original_timeline_and_allowed_into_mp4() {
    let ff = ffmpeg();
    let dir = scratch("burn-ass-trim");
    let source = make_black_clip(&ff, &dir, "4", true);
    let ass = dir.join("colors.ass");
    fs::write(&ass, "[Script Info]\nScriptType: v4.00+\nPlayResX: 160\nPlayResY: 90\nScaledBorderAndShadow: yes\n\n[V4+ Styles]\nFormat: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\nStyle: Default,Arial,26,&H00FFFFFF,&H000000FF,&H00000000,&H00000000,1,0,0,0,100,100,0,0,1,0,0,5,10,10,10,1\n\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\nDialogue: 0,0:00:00.20,0:00:00.70,Default,,0,0,0,,{\\c&H000000FF&}EARLY RED\nDialogue: 0,0:00:02.20,0:00:02.70,Default,,0,0,0,,{\\c&H0000FF00&}LATE GREEN\n").unwrap();
    let template = template_by_id("h264-mp4").unwrap();
    let out_dir = dir.join("out");
    let mut job = job_for(&ff, &source, &out_dir, template, "h264_cpu");
    // Keep source frames 50..=99: source time [2.0s, 4.0s) → 50 output frames.
    job.extras = vec![TaskExtras { trim: Some(anque_video_converter::p0::FrameRange::from_times(50, 99, 2.0, 4.0).unwrap()), subtitles: vec![ass.to_string_lossy().into_owned()], removed_subtitles: Vec::new(), burn_in: true, subtitle_style: Default::default() }];
    let output = PathBuf::from(run_job(job).expect("ASS burn-in into MP4 with trim succeeds"));
    let out_banner = banner(&ff, &output);
    assert!(out_banner.contains("Video: h264") && !out_banner.contains("Subtitle:"), "burned ASS is pixels, not a subtitle stream (ASS→MP4 soft would be refused):\n{out_banner}");
    assert_eq!(count_video_frames(&ff, &output.to_string_lossy()).unwrap(), 50);
    // Output 0.45 s = source 2.45 s: only the LATE GREEN event is active.
    let green_frame = rgb_frame(&ff, &output, "0.45");
    let green = count_pixels(&green_frame, |r, g, b| g > 120 && r < 100 && b < 100);
    let red = count_pixels(&green_frame, |r, g, b| r > 150 && g < 100 && b < 100);
    assert!(green > 30, "expected green LATE subtitle at output 0.45 s (source 2.45 s), got {green} green pixels");
    assert_eq!(red, 0, "early RED subtitle must not shift onto the trimmed timeline: {red} red pixels");
    // Output 1.2 s = source 3.2 s: no subtitle event and therefore no coloured text.
    let gap = rgb_frame(&ff, &output, "1.2");
    assert_eq!(count_pixels(&gap, |r, g, b| (r > 150 || g > 150) && !(r > 150 && g > 150 && b > 150 && r < 50)), 0, "no subtitle should be visible in the gap");
    let _ = fs::remove_dir_all(&dir);
}

/// 3 s of moving, detailed 640×360 test picture with a 48 kHz sine track.
/// Deliberately much larger than the tiny black/testsrc fixtures used above so
/// hitting a size cap is a real rate-control exercise.
fn make_target_fixture(ff: &str, dir: &Path) -> PathBuf {
    let source = dir.join("target source.mp4");
    let s = source.to_string_lossy().into_owned();
    run_ff(ff, &[
        "-hide_banner", "-loglevel", "error", "-y",
        "-f", "lavfi", "-i", "testsrc2=s=640x360:r=30:d=3",
        "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000:duration=3",
        "-c:v", "libx264", "-preset", "ultrafast", "-crf", "16", "-pix_fmt", "yuv420p", "-g", "60",
        "-c:a", "aac", "-b:a", "192k", "-shortest", &s,
    ]);
    source
}

#[test]
#[ignore = "real two-pass target-size encode; roughly 10-25 s"]
fn target_size_cpu_two_pass_lands_under_the_mib_cap_with_all_frames_and_samples() {
    let ff = ffmpeg();
    let dir = scratch("target-h264");
    let source = make_target_fixture(&ff, &dir);
    let template = template_by_id("h264-mp4").unwrap();
    let out_dir = dir.join("out");
    let mut job = job_for(&ff, &source, &out_dir, template, "h264_cpu");
    job.quality = Quality::High; // target mode must ignore the tier, including audio bitrate
    job.target_size_mib = Some(1);
    let output = PathBuf::from(run_job(job).expect("two-pass target-size encode succeeds"));
    let size = fs::metadata(&output).unwrap().len();
    println!("h264 target 1 MiB -> {size} bytes ({:.2} MiB)", size as f64 / 1048576.0);
    assert!(size > 32 * 1024, "output should contain a real picture, got {size} bytes");
    assert!(size <= 1024 * 1024, "assembled deliverable {size} bytes exceeds the 1 MiB cap");
    assert_eq!(size, fs::metadata(out_dir.join("clip.mp4")).unwrap().len());
    let info = banner(&ff, &output);
    assert!(info.contains("Video: h264") && info.contains("Audio: aac"), "{info}");
    assert_eq!(count_video_frames(&ff, &output.to_string_lossy()).unwrap(), count_video_frames(&ff, &source.to_string_lossy()).unwrap());
    assert_eq!(count_audio_samples(&ff, &output.to_string_lossy()).unwrap(), count_audio_samples(&ff, &source.to_string_lossy()).unwrap());
    // Private work folders, segment lists and two-pass stats never ship.
    assert!(!out_dir.join(".anque-video-converter").exists());
    let leftovers: Vec<_> = fs::read_dir(&out_dir).unwrap().flatten().map(|e| e.file_name()).filter(|n| !n.to_string_lossy().starts_with("clip")).collect();
    assert!(leftovers.is_empty(), "unexpected files beside deliverable: {leftovers:?}");
    let _ = fs::remove_dir_all(&dir);
}

fn run_target_case(backend: &str, template_id: &str, target_mib: u64, tag: &str) -> u64 {
    let ff = ffmpeg();
    let dir = scratch(tag);
    let source = make_target_fixture(&ff, &dir);
    let template = template_by_id(template_id).unwrap();
    let out_dir = dir.join("out");
    let mut job = job_for(&ff, &source, &out_dir, template, backend);
    job.target_size_mib = Some(target_mib);
    let result = run_job(job);
    let output = PathBuf::from(result.unwrap_or_else(|e| panic!("{backend} target-size encode failed: {e:?}")));
    let size = fs::metadata(&output).unwrap().len();
    println!("{backend} target {target_mib} MiB -> {size} bytes ({:.2} MiB)", size as f64 / 1048576.0);
    assert!(size > 32 * 1024, "{backend}: output should contain a real picture, got {size} bytes");
    assert!(size <= target_mib * 1024 * 1024, "{backend}: deliverable {size} bytes exceeds the {target_mib} MiB cap");
    assert_eq!(count_video_frames(&ff, &output.to_string_lossy()).unwrap(), count_video_frames(&ff, &source.to_string_lossy()).unwrap(), "{backend}: every source frame must survive");
    assert_eq!(count_audio_samples(&ff, &output.to_string_lossy()).unwrap(), count_audio_samples(&ff, &source.to_string_lossy()).unwrap(), "{backend}: soundtrack length must survive");
    // The deliverable is assembled from the encoded segments with the target
    // template's real codec, not merely a renamed source.
    let info = banner(&ff, &output);
    let expected_stream = match template.video {
        anque_video_converter::formats::VideoCodec::H264 => "video: h264",
        anque_video_converter::formats::VideoCodec::Hevc => "video: hevc",
        anque_video_converter::formats::VideoCodec::Vp9 => "video: vp9",
        anque_video_converter::formats::VideoCodec::Av1 => "video: av1",
        other => panic!("unexpected target fixture codec {other:?}"),
    };
    assert!(info.to_ascii_lowercase().contains(expected_stream), "{backend}: expected {expected_stream} output:\n{info}");
    let leftover_stats = out_dir.join(".anque-video-converter").exists();
    assert!(!leftover_stats, "{backend}: private work directory with pass logs was left behind");
    let leftovers: Vec<_> = fs::read_dir(&out_dir).unwrap().flatten().map(|e| e.file_name()).filter(|n| !n.to_string_lossy().starts_with("clip")).collect();
    assert!(leftovers.is_empty(), "{backend}: unexpected files beside deliverable: {leftovers:?}");
    let _ = fs::remove_dir_all(&dir);
    size
}

#[test]
#[ignore = "real x265 two-pass target-size encode; roughly 15-40 s"]
fn target_size_hevc_cpu_two_pass_keeps_every_frame_under_the_cap() {
    run_target_case("hevc_cpu", "hevc-mp4", 1, "target-hevc");
}

#[test]
#[ignore = "real VP9 two-pass target-size encode in WebM; roughly 10-30 s"]
fn target_size_vp9_cpu_two_pass_in_webm_reserves_opus_audio_under_the_cap() {
    run_target_case("vp9_cpu", "vp9-webm", 1, "target-vp9");
}

#[test]
#[ignore = "real Intel QSV single-pass VBR target-size encode; depends on this machine's iGPU"]
fn target_size_intel_qsv_single_pass_approximates_the_cap_and_keeps_every_frame() {
    run_target_case("h264_intel", "h264-mp4", 1, "target-qsv");
}

#[test]
#[ignore = "real libaom AV1 two-pass target-size encode; roughly 15-40 s"]
fn target_size_libaom_av1_two_pass_keeps_every_frame_under_the_cap() {
    run_target_case("cpu_aom", "av1-mp4", 1, "target-aom");
}

#[test]
#[ignore = "real trimmed two-pass target-size encode; roughly 5-15 s"]
fn target_size_honours_a_frame_exact_trim_on_both_passes_and_uses_the_trimmed_duration() {
    let ff = ffmpeg();
    let dir = scratch("target-trim");
    let source = make_target_fixture(&ff, &dir);
    let template = template_by_id("h264-mp4").unwrap();
    let out_dir = dir.join("out");
    let mut job = job_for(&ff, &source, &out_dir, template, "h264_cpu");
    job.quality = Quality::Low;
    job.target_size_mib = Some(1);
    // Keep source frames 30..=89: exactly 60 frames = 2.0 s of the 3.0 s clip.
    job.extras = vec![TaskExtras {
        trim: Some(anque_video_converter::p0::FrameRange::from_times(30, 89, 1.0, 3.0).unwrap()),
        subtitles: Vec::new(),
        removed_subtitles: Vec::new(),
        burn_in: false, subtitle_style: Default::default(),
    }];
    let output = PathBuf::from(run_job(job).expect("trimmed two-pass target-size encode succeeds"));
    let size = fs::metadata(&output).unwrap().len();
    println!("h264 trimmed target 1 MiB -> {size} bytes");
    assert!(size > 32 * 1024 && size <= 1024 * 1024, "trimmed output {size} bytes outside a useful size under the cap");
    assert_eq!(count_video_frames(&ff, &output.to_string_lossy()).unwrap(), 60, "trim must stay frame-exact in both passes");
    let samples_out = count_audio_samples(&ff, &output.to_string_lossy()).unwrap();
    let samples_src = count_audio_samples(&ff, &source.to_string_lossy()).unwrap();
    assert!(samples_out > 0 && samples_out < samples_src, "trimmed audio should be shorter than the 3 s source but still present: out {samples_out}, source {samples_src}");
    let _ = fs::remove_dir_all(&dir);
}
