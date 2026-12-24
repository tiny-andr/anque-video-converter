//! Real-FFmpeg acceptance checks for ordered same-template merge. Ignored by
//! default because they encode real media; run with:
//! `cargo test --offline --locked --test merge_e2e -- --ignored --nocapture --test-threads=1`

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use anque_video_converter::ffmpeg::{count_audio_samples, count_video_frames};
use anque_video_converter::formats::{template_by_id, FileNameMode, OutputTemplate, ProResProfile, Quality, Resolution};
use anque_video_converter::p0::{AudioFormat, FrameRange, OutputContent, TaskExtras};
use anque_video_converter::worker::{self, BatchJob, FileOutcome, WorkerEvent};

static N: AtomicU32 = AtomicU32::new(0);

fn scratch(tag: &str) -> PathBuf {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("anque-merge-e2e-{}-{tag}-{n}", std::process::id()));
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

fn banner(ff: &str, path: &Path) -> String {
    let out = Command::new(ff).args(["-hide_banner", "-i"]).arg(path).output().unwrap();
    String::from_utf8_lossy(&out.stderr).into_owned()
}

/// A solid colour clip with optional sine audio. `size`, `fps` and duration
/// can differ between segments to exercise normalisation.
fn make_solid(ff: &str, path: &Path, color: &str, size: &str, fps: u32, secs: f64, freq: Option<u32>) {
    let s = path.to_string_lossy().into_owned();
    let dur = format!("{secs}");
    let video = format!("color=c={color}:s={size}:r={fps}:d={dur}");
    let mut args: Vec<String> = vec!["-hide_banner".into(), "-loglevel".into(), "error".into(), "-y".into(), "-f".into(), "lavfi".into(), "-i".into(), video];
    if let Some(f) = freq {
        args.extend(["-f".into(), "lavfi".into(), "-i".into(), format!("sine=frequency={f}:sample_rate=44100:duration={dur}")]);
        args.extend(["-map".into(), "0:v:0".into(), "-map".into(), "1:a:0".into(), "-c:v".into(), "libx264".into(), "-preset".into(), "ultrafast".into(), "-pix_fmt".into(), "yuv420p".into(), "-c:a".into(), "aac".into(), "-b:a".into(), "96k".into(), "-shortest".into()]);
    } else {
        args.extend(["-c:v".into(), "libx264".into(), "-preset".into(), "ultrafast".into(), "-pix_fmt".into(), "yuv420p".into(), "-an".into()]);
    }
    args.push(s);
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    run_ff(ff, &refs);
}

/// Noisy moving test pattern for real bitrate-target exercises.
fn make_motion(ff: &str, path: &Path, secs: f64, seed: u32) {
    let s = path.to_string_lossy().into_owned();
    let dur = format!("{secs}");
    run_ff(ff, &[
        "-hide_banner", "-loglevel", "error", "-y",
        "-f", "lavfi", "-i", &format!("testsrc2=s=640x360:r=30:d={dur}"),
        "-f", "lavfi", "-i", &format!("sine=frequency={seed}:sample_rate=48000:duration={dur}"),
        "-c:v", "libx264", "-preset", "ultrafast", "-crf", "16", "-pix_fmt", "yuv420p", "-g", "60",
        "-c:a", "aac", "-b:a", "160k", "-shortest", &s,
    ]);
}

/// Mean RGB of one decoded frame at `time`, read from raw rgb24 stdout.
fn mean_rgb(ff: &str, path: &Path, time: &str) -> (u32, u32, u32) {
    let out = Command::new(ff)
        .args(["-hide_banner", "-loglevel", "error", "-ss", time, "-i"])
        .arg(path)
        .args(["-frames:v", "1", "-vf", "scale=32:18", "-pix_fmt", "rgb24", "-f", "rawvideo", "-"])
        .output()
        .expect("decode rgb frame");
    assert!(out.status.success() && out.stdout.len() >= 32 * 18 * 3, "no frame at {time}: {}", String::from_utf8_lossy(&out.stderr));
    let mut sums = [0u64; 3];
    let pixels = out.stdout.len() / 3;
    for i in 0..pixels {
        for c in 0..3 {
            sums[c] += out.stdout[i * 3 + c] as u64;
        }
    }
    ((sums[0] / pixels as u64) as u32, (sums[1] / pixels as u64) as u32, (sums[2] / pixels as u64) as u32)
}

fn merge_job(ff: &str, sources: &[PathBuf], out_dir: &Path, template: &'static OutputTemplate, backend: &str) -> BatchJob {
    fs::create_dir_all(out_dir).unwrap();
    let final_path = out_dir.join(format!("merged{}", template.extension()));
    BatchJob {
        batch_id: 1,
        ffmpeg: ff.to_string(),
        backend_key: backend.to_string(),
        template,
        quality: Quality::Medium,
        target_size_mib: None,
        merge: true,
        prores_profile: ProResProfile::DEFAULT,
        resolution: Resolution::Source,
        file_name_mode: FileNameMode::Original,
        concurrency: 4, // merge still uses one ordered encoder, never parallel writers
        verify_output_integrity: true,
        output_dir: out_dir.to_string_lossy().into_owned(),
        sources: sources.iter().map(|p| p.to_string_lossy().into_owned()).collect(),
        finals: vec![final_path.to_string_lossy().into_owned()],
        output_content: OutputContent::FullVideo,
        audio_format: AudioFormat::M4a,
        remux_only: false,
        loudness: false,
        copy_video_stream: false,
        extras: Vec::new(),
    }
}

fn run_job(job: BatchJob) -> Result<String, String> {
    let (control, rx) = worker::spawn_batch(job);
    let mut reported: Option<Result<String, String>> = None;
    let mut outcomes = 0usize;
    loop {
        match rx.recv_timeout(Duration::from_secs(240)).expect("merge worker reports within 240 s") {
            WorkerEvent::FileFinished { outcome: FileOutcome::Done { final_path }, .. } => {
                outcomes += 1;
                reported = Some(Ok(final_path));
            }
            WorkerEvent::FileFinished { outcome: FileOutcome::Failed { detail, .. }, .. } => {
                outcomes += 1;
                reported = Some(Err(detail));
            }
            WorkerEvent::FileFinished { outcome: FileOutcome::Canceled, .. } => panic!("unexpected cancel"),
            WorkerEvent::AllFinished { stopped, .. } => {
                assert!(!stopped);
                break;
            }
            _ => {}
        }
    }
    drop(control);
    assert_eq!(outcomes, 1, "a merge emits exactly one output outcome");
    reported.expect("one merge outcome")
}

#[test]
#[ignore = "real multi-input merge encode; roughly 5-15 s"]
fn merge_two_different_clips_into_one_ordered_normalized_output() {
    let ff = ffmpeg();
    let dir = scratch("two");
    let src = dir.join("src");
    fs::create_dir_all(&src).unwrap();
    let red = src.join("first red.mp4");
    let green = src.join("second green.mp4");
    make_solid(&ff, &red, "red", "320x180", 25, 1.2, Some(440));
    make_solid(&ff, &green, "green", "160x90", 30, 0.8, Some(880));
    let template = template_by_id("h264-mp4").unwrap();
    let out_dir = dir.join("out");
    let output = PathBuf::from(run_job(merge_job(&ff, &[red.clone(), green.clone()], &out_dir, template, "h264_cpu")).expect("merge succeeds"));
    let info = banner(&ff, &output);
    assert!(info.contains("Video: h264") && info.contains("Audio: aac"), "{info}");
    assert!(info.contains("320x180"), "the largest Source canvas is kept and the 160x90 clip is enlarged into it:\n{info}");
    // One deliverable only, under the planned first-segment name.
    assert_eq!(output.file_name().unwrap().to_string_lossy(), "merged.mp4");
    let files: Vec<_> = fs::read_dir(&out_dir).unwrap().flatten().map(|e| e.file_name()).collect();
    assert_eq!(files.len(), 1, "no per-segment outputs or stats beside the merged file: {files:?}");
    assert!(!out_dir.join(".anque-video-converter").exists());
    let frames = count_video_frames(&ff, &output.to_string_lossy()).unwrap();
    println!("merged frames {frames}, lines: {}", info.lines().filter(|l| l.contains("Video:") || l.contains("Audio:")).collect::<Vec<_>>().join(" | "));
    // 1.2 s @25 = 30 frames; 0.8 s @30 normalized to 25 = 20 frames.
    assert!((49..=51).contains(&frames), "merged duration should be about 2.0 s at 25 fps, got {frames} frames");
    let samples = count_audio_samples(&ff, &output.to_string_lossy()).unwrap();
    println!("merged audio samples {samples}");
    assert!(samples.abs_diff(96_000) <= 4096, "about 2.0 s * 48 kHz samples across both segments, got {samples}");
    // Order and hard cuts: red first, then green. Blue never appears.
    let a = mean_rgb(&ff, &output, "0.30");
    let b = mean_rgb(&ff, &output, "1.00");
    let c = mean_rgb(&ff, &output, "1.45");
    let d = mean_rgb(&ff, &output, "1.90");
    println!("rgb red-segment {a:?} {b:?}, green-segment {c:?} {d:?}");
    for (rgb, label) in [(a, "start"), (b, "end of first clip")] {
        assert!(rgb.0 > 120 && rgb.1 < 80 && rgb.2 < 80, "{label} must be red: {rgb:?}");
    }
    for (rgb, label) in [(c, "just after cut"), (d, "end of second clip")] {
        // A 160x90 clip is proportionally enlarged to fill the 320x180 canvas.
        // Letterboxing would average to roughly one quarter of this green.
        assert!(rgb.1 > 90 && rgb.0 < 25 && rgb.2 < 25, "{label} must be filled with bright green, got {rgb:?}");
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "real merge encodes proving proportional upscaling and cover crop; roughly 5-15 s"]
fn merge_enlarges_smaller_clips_to_the_canvas_and_never_pads_black_bars() {
    let ff = ffmpeg();
    let dir = scratch("upscale-cover");
    let src = dir.join("src");
    fs::create_dir_all(&src).unwrap();
    let small = src.join("tiny warm.mp4");
    let large = src.join("large cool.mp4");
    make_solid(&ff, &small, "red", "160x90", 25, 0.8, Some(440));
    make_solid(&ff, &large, "green", "320x180", 25, 0.8, Some(660));
    let template = template_by_id("h264-mp4").unwrap();

    // Source canvas comes from the highest-pixel source even when the tiny
    // clip is first. The first clip must fill every edge, not sit on black.
    let out = dir.join("source-out");
    let merged = PathBuf::from(run_job(merge_job(&ff, &[small.clone(), large.clone()], &out, template, "h264_cpu")).expect("Source merge succeeds"));
    let info = banner(&ff, &merged);
    assert!(info.contains("320x180"), "both clips fill a 320x180 canvas:\n{info}");
    let early = mean_rgb(&ff, &merged, "0.25");
    assert!(early.0 > 180 && early.1 < 40 && early.2 < 40, "tiny first clip is enlarged to cover the whole frame, edges included: {early:?}");
    let late = mean_rgb(&ff, &merged, "1.0");
    assert!(late.1 > 90 && late.0 < 30 && late.2 < 30, "large clip stays sharp and fills its segment: {late:?}");

    // An explicit 720p preset is authoritative and enlarges both small clips
    // all the way to 1280x720, even though neither source reaches that size.
    let out = dir.join("preset-out");
    let mut job = merge_job(&ff, &[small.clone(), large.clone()], &out, template, "h264_cpu");
    job.resolution = Resolution::Hd720;
    let merged = PathBuf::from(run_job(job).expect("720p upscaling merge succeeds"));
    let info = banner(&ff, &merged);
    assert!(info.contains("1280x720"), "720p preset must upscale small inputs:\n{info}");
    let early = mean_rgb(&ff, &merged, "0.25");
    let late = mean_rgb(&ff, &merged, "1.0");
    assert!(early.0 > 180 && early.1 < 40, "160x90 red fills 1280x720 without bars: {early:?}");
    assert!(late.1 > 90 && late.0 < 30, "320x180 green fills 1280x720 without bars: {late:?}");
    let _ = fs::remove_dir_all(&dir);
}

/// Portrait 180x320 clip: only the top quarter is red, the rest is blue.
fn make_portrait_quarter_red(ff: &str, path: &Path) {
    let s = path.to_string_lossy().into_owned();
    run_ff(ff, &[
        "-hide_banner", "-loglevel", "error", "-y",
        "-f", "lavfi", "-i", "color=c=blue:s=180x320:r=25:d=0.8",
        "-vf", "drawbox=x=0:y=0:w=iw:h=ih/4:color=red:t=fill",
        "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-an", &s,
    ]);
}

#[test]
#[ignore = "real mixed-aspect merge proving aspect-preserving cover crop; roughly 5-15 s"]
fn merge_mixed_aspect_covers_with_centered_crop_not_stretch_or_bars() {
    let ff = ffmpeg();
    let dir = scratch("mixed-aspect");
    let src = dir.join("src");
    fs::create_dir_all(&src).unwrap();
    let landscape = src.join("landscape green.mp4");
    let portrait = src.join("portrait quarter red.mp4");
    make_solid(&ff, &landscape, "green", "320x180", 25, 1.0, Some(440));
    make_portrait_quarter_red(&ff, &portrait);
    let template = template_by_id("h264-mp4").unwrap();
    let out = dir.join("out");
    let merged = PathBuf::from(run_job(merge_job(&ff, &[landscape, portrait], &out, template, "h264_cpu")).expect("mixed-aspect merge succeeds"));
    let info = banner(&ff, &merged);
    assert!(info.contains("320x180"), "first equal-area Source clip sets the 16:9 canvas:\n{info}");
    let first = mean_rgb(&ff, &merged, "0.4");
    assert!(first.1 > 90 && first.0 < 30, "landscape segment fills: {first:?}");
    // Cover scales 180x320 to about 320x570 and centre-crops 320x180 from the
    // middle. That visible band lies entirely below the source's red top
    // quarter, so the result is blue edge to edge. A non-uniform stretch would
    // expose the red top quarter, while contain/pad would leave black bars.
    let second = mean_rgb(&ff, &merged, "1.25");
    println!("mixed-aspect portrait segment rgb {second:?}");
    assert!(second.2 > 120 && second.0 < 30 && second.1 < 45, "portrait is enlarged to cover and centre-cropped, with no red distortion or black bars: {second:?}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "real rotated-video merge; roughly 5-15 s"]
fn merge_uses_upright_display_dimensions_for_rotated_sources() {
    let ff = ffmpeg();
    let dir = scratch("rotation");
    let src = dir.join("src");
    fs::create_dir_all(&src).unwrap();
    let raw = src.join("phone coded landscape.mp4");
    let rotated = src.join("phone upright portrait.mp4");
    let small = src.join("small green.mp4");
    make_solid(&ff, &raw, "red", "320x180", 25, 0.8, None);
    let raw_s = raw.to_string_lossy().into_owned();
    let rotated_s = rotated.to_string_lossy().into_owned();
    run_ff(&ff, &["-hide_banner", "-loglevel", "error", "-y", "-display_rotation", "90", "-i", &raw_s, "-c", "copy", &rotated_s]);
    let probe = banner(&ff, &rotated);
    assert!(probe.to_ascii_lowercase().contains("rotation of 90"), "fixture carries display rotation:\n{probe}");
    make_solid(&ff, &small, "green", "160x90", 25, 0.8, None);
    let template = template_by_id("h264-mp4").unwrap();
    let out = dir.join("out");
    let merged = PathBuf::from(run_job(merge_job(&ff, &[rotated, small], &out, template, "h264_cpu")).expect("rotated merge succeeds"));
    let info = banner(&ff, &merged);
    assert!(info.contains("180x320"), "rotation metadata makes the first clip an upright 180x320 portrait, which sets the Source canvas:\n{info}");
    assert!(info.contains("Video: h264") && !info.contains("Audio:"), "both sources are silent, output stays video-only:\n{info}");
    let first = mean_rgb(&ff, &merged, "0.25");
    assert!(first.0 > 180 && first.1 < 45 && first.2 < 45, "upright rotated first clip fills the portrait raster: {first:?}");
    let second = mean_rgb(&ff, &merged, "1.0");
    assert!(second.1 > 90 && second.0 < 30 && second.2 < 30, "16:9 second clip is cover-scaled and centred into portrait: {second:?}");
    assert_eq!(count_video_frames(&ff, &merged.to_string_lossy()).unwrap(), 40);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "real trimmed/mixed-audio merge encode; roughly 5-15 s"]
fn merge_honours_per_segment_trims_and_fills_missing_audio_with_silence() {
    let ff = ffmpeg();
    let dir = scratch("trim-silent");
    let src = dir.join("src");
    fs::create_dir_all(&src).unwrap();
    let red = src.join("red with sound.mp4");
    let blue = src.join("silent blue.mp4");
    make_solid(&ff, &red, "red", "320x180", 25, 1.2, Some(440));
    make_solid(&ff, &blue, "blue", "320x180", 25, 0.8, None);
    let template = template_by_id("h264-mp4").unwrap();
    let out_dir = dir.join("out");
    let mut job = merge_job(&ff, &[red.clone(), blue.clone()], &out_dir, template, "h264_cpu");
    job.extras = vec![
        TaskExtras {
            trim: Some(FrameRange::from_times(5, 19, 5.0 / 25.0, 20.0 / 25.0).unwrap()),
            subtitles: Vec::new(),
            removed_subtitles: Vec::new(),
            burn_in: false, subtitle_style: Default::default(),
        },
        TaskExtras {
            trim: Some(FrameRange::from_times(0, 14, 0.0, 15.0 / 25.0).unwrap()),
            subtitles: Vec::new(),
            removed_subtitles: Vec::new(),
            burn_in: false, subtitle_style: Default::default(),
        },
    ];
    let output = PathBuf::from(run_job(job).expect("trimmed mixed-audio merge succeeds"));
    let info = banner(&ff, &output);
    assert!(info.contains("Audio: aac"), "a mixed merge with some audible clips gets a real soundtrack:\n{info}");
    let frames = count_video_frames(&ff, &output.to_string_lossy()).unwrap();
    assert_eq!(frames, 15 + 15, "each inclusive trim keeps its exact frame count at native 25 fps");
    let samples = count_audio_samples(&ff, &output.to_string_lossy()).unwrap();
    println!("trimmed mixed merge frames {frames}, audio samples {samples}");
    assert!(samples.abs_diff(30 * 1920) <= 4096, "second (silent) segment is filled with 0.6 s of silence; total about 1.2 s = 57600 samples, got {samples}");
    // Red only within the kept source frames 5..19, blue only for kept source frames 0..14.
    let r = mean_rgb(&ff, &output, "0.25");
    let mid = mean_rgb(&ff, &output, "0.54");
    let b = mean_rgb(&ff, &output, "0.70");
    let b2 = mean_rgb(&ff, &output, "1.15");
    println!("rgb {r:?} {mid:?} {b:?} {b2:?}");
    assert!(r.0 > 120 && r.2 < 80, "trimmed first segment is red {r:?}");
    assert!(mid.0 > 120 && mid.2 < 80, "first segment still red at 0.54 s, three frames before the hard cut at 0.60 s {mid:?}");
    assert!(b.2 > 120 && b.0 < 80, "second segment is blue {b:?}");
    assert!(b2.2 > 120 && b2.0 < 80, "second segment still blue at 1.15 s {b2:?}");
    // Audio is not trivially stamped from whole sources: total is trimmed length.
    assert!(samples < 70_000, "source audio is 1.2 s but trimmed audible+silence is also 1.2 s total; first clip only contributes 0.6 s sound, got {samples}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "real two-pass target-size merge encode; roughly 10-30 s"]
fn target_size_merge_two_pass_caps_the_single_merged_file() {
    let ff = ffmpeg();
    let dir = scratch("target");
    let src = dir.join("src");
    fs::create_dir_all(&src).unwrap();
    let a = src.join("motion a.mp4");
    let b = src.join("motion b.mp4");
    make_motion(&ff, &a, 2.0, 440);
    make_motion(&ff, &b, 2.0, 660);
    let template = template_by_id("h264-mp4").unwrap();
    let out_dir = dir.join("out");
    let mut job = merge_job(&ff, &[a.clone(), b.clone()], &out_dir, template, "h264_cpu");
    job.target_size_mib = Some(1);
    let output = PathBuf::from(run_job(job).expect("two-pass target-size merge succeeds"));
    let size = fs::metadata(&output).unwrap().len();
    println!("target merge 1 MiB -> {size} bytes ({:.2} MiB)", size as f64 / 1048576.0);
    assert!(size > 64 * 1024 && size <= 1024 * 1024, "merged deliverable {size} bytes must be a real encode under the 1 MiB cap");
    assert_eq!(count_video_frames(&ff, &output.to_string_lossy()).unwrap(), 120, "two 2 s @30 fps segments make 4 s = 120 frames");
    let samples = count_audio_samples(&ff, &output.to_string_lossy()).unwrap();
    assert!(samples.abs_diff(4 * 48_000) <= 4096, "merged target-mode audio spans both segments, got {samples}");
    let info = banner(&ff, &output);
    assert!(info.contains("Video: h264") && info.contains("Audio: aac"), "{info}");
    assert!(!out_dir.join(".anque-video-converter").exists(), "two-pass stats are private and removed");
    let files: Vec<_> = fs::read_dir(&out_dir).unwrap().flatten().map(|e| e.file_name()).collect();
    assert_eq!(files.len(), 1, "{files:?}");
    let _ = fs::remove_dir_all(&dir);
}
/// Count clearly bright pixels in a native decoded RGB frame, used to prove
/// libass rendered white subtitle glyphs into the picture.
fn bright_pixels(ff: &str, path: &Path, time: &str) -> usize {
    let out = Command::new(ff)
        .args(["-hide_banner", "-loglevel", "error", "-ss", time, "-i"])
        .arg(path)
        .args(["-frames:v", "1", "-pix_fmt", "rgb24", "-f", "rawvideo", "-"])
        .output()
        .expect("decode rgb frame");
    assert!(out.status.success() && out.stdout.len() >= 320 * 180 * 3);
    out.stdout.chunks_exact(3).filter(|p| p[0] > 80 && p[1] > 80 && p[2] > 80).count()
}

#[test]
#[ignore = "real merge with a burned subtitle on one segment; roughly 5-15 s"]
fn merge_burns_a_subtitle_into_its_segment_pixels_without_a_soft_track() {
    let ff = ffmpeg();
    let dir = scratch("burn");
    let src = dir.join("src");
    fs::create_dir_all(&src).unwrap();
    let first = src.join("black title card.mp4");
    let second = src.join("green tail.mp4");
    make_solid(&ff, &first, "black", "320x180", 25, 1.2, Some(440));
    make_solid(&ff, &second, "green", "320x180", 25, 0.8, Some(660));
    let srt = dir.join("title.srt");
    fs::write(&srt, "1\n00:00:00,000 --> 00:00:00,900\nMERGE BURN TEST\n").unwrap();
    let template = template_by_id("h264-mp4").unwrap();
    let out_dir = dir.join("out");
    let mut job = merge_job(&ff, &[first.clone(), second.clone()], &out_dir, template, "h264_cpu");
    job.extras = vec![
        TaskExtras { subtitles: vec![srt.to_string_lossy().into_owned()], burn_in: true, ..Default::default() },
        TaskExtras::default(),
    ];
    let output = PathBuf::from(run_job(job).expect("burned merge succeeds"));
    let info = banner(&ff, &output);
    assert!(info.contains("Video: h264") && !info.contains("Subtitle:"), "burned title is pixels, no soft subtitle stream:\n{info}");
    let early = bright_pixels(&ff, &output, "0.35");
    let late = bright_pixels(&ff, &output, "1.50");
    println!("burned merge bright pixels early={early} late={late}");
    assert!(early > 20, "white subtitle glyphs should be visible on the black first segment, got {early} bright pixels");
    assert_eq!(late, 0, "subtitle ends before the second green segment; nothing white should appear there");
    assert_eq!(count_video_frames(&ff, &output.to_string_lossy()).unwrap(), 50);
    assert_eq!(count_audio_samples(&ff, &output.to_string_lossy()).unwrap(), 96_000);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "real trimmed merge with burned subtitles on the original timeline; roughly 5-15 s"]
fn merge_burn_after_trim_keeps_subtitle_timing_at_final_canvas_size() {
    let ff = ffmpeg();
    let dir = scratch("burn-trim");
    let src = dir.join("src");
    fs::create_dir_all(&src).unwrap();
    let first = src.join("black trimmed.mp4");
    let second = src.join("green tail.mp4");
    make_solid(&ff, &first, "black", "320x180", 25, 1.2, Some(440));
    make_solid(&ff, &second, "green", "320x180", 25, 0.8, Some(660));
    let srt = dir.join("source timeline.srt");
    fs::write(&srt, "1\n00:00:00,200 --> 00:00:00,800\nTRIMMED BURN\n").unwrap();
    let template = template_by_id("h264-mp4").unwrap();
    let out_dir = dir.join("out");
    let mut job = merge_job(&ff, &[first.clone(), second.clone()], &out_dir, template, "h264_cpu");
    // Keep source frames 10..=29 = [0.4 s, 1.2 s). Subtitle 0.2..0.8 s on the
    // source clock is visible only during output [0.0 s, 0.4 s).
    job.extras = vec![
        TaskExtras {
            trim: Some(FrameRange::from_times(10, 29, 0.4, 1.2).unwrap()),
            subtitles: vec![srt.to_string_lossy().into_owned()],
            burn_in: true,
            ..Default::default()
        },
        TaskExtras::default(),
    ];
    let output = PathBuf::from(run_job(job).expect("trimmed burned merge succeeds"));
    let info = banner(&ff, &output);
    assert!(info.contains("Video: h264") && !info.contains("Subtitle:"), "burned title is pixels only:\n{info}");
    assert!(info.contains("320x180"), "canvas stays the normalised output size:\n{info}");
    let early = bright_pixels(&ff, &output, "0.15");
    let after_end = bright_pixels(&ff, &output, "0.55");
    let before_cut = mean_rgb(&ff, &output, "0.70");
    let tail = mean_rgb(&ff, &output, "0.95");
    println!("trimmed burn bright early={early} after_end={after_end} before_cut={before_cut:?} tail={tail:?}");
    assert!(early > 30, "subtitle is visible at output 0.15 s (= source 0.55 s), got {early} bright pixels");
    assert_eq!(after_end, 0, "subtitle ended at source 0.8 s = output 0.4 s; output 0.55 s is clean black");
    assert!(before_cut.0 < 15 && before_cut.1 < 15 && before_cut.2 < 15, "still the kept black tail before the hard cut: {before_cut:?}");
    assert!(tail.1 > 90 && tail.0 < 25 && tail.2 < 25, "second clip starts at output 0.8 s and fills the canvas: {tail:?}");
    assert_eq!(count_video_frames(&ff, &output.to_string_lossy()).unwrap(), 40, "20 kept frames from clip one + 20 from clip two at 25 fps");
    let samples = count_audio_samples(&ff, &output.to_string_lossy()).unwrap();
    assert!(samples.abs_diff(76_800) <= 4096, "trimmed picture and audio both total about 1.6 s: {samples} samples");
    let _ = fs::remove_dir_all(&dir);
}
