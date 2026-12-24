//! Real-FFmpeg acceptance checks for P0. Ignored by default because they encode
//! real media; run with:
//! `cargo test --offline --locked --test p0_e2e -- --ignored --nocapture --test-threads=1`

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use anque_video_converter::ffmpeg::{count_audio_samples, count_video_frames};
use anque_video_converter::formats::{template_by_id, FileNameMode, OutputTemplate, Quality, Resolution};
use anque_video_converter::p0::{AudioFormat, FrameRange, OutputContent, TaskExtras};
use anque_video_converter::subtitles;
use anque_video_converter::worker::{self, BatchJob, FailKind, FileOutcome, WorkerEvent};

static N: AtomicU32 = AtomicU32::new(0);

fn scratch(tag: &str) -> PathBuf {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("anque-p0-e2e-{}-{tag}-{n}", std::process::id()));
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
        prores_profile: anque_video_converter::formats::ProResProfile::DEFAULT,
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
        match rx.recv_timeout(Duration::from_secs(180)).expect("worker reports within 180 s") {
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

/// Colour-bar test clip with one forced keyframe every 250 frames and AAC
/// audio. The unusual GOP makes arbitrary-boundary trims meaningful.
fn make_long_clip(ff: &str, dir: &Path) -> PathBuf {
    let source = dir.join("long source.mp4");
    let p = source.to_string_lossy().into_owned();
    run_ff(
        ff,
        &[
            "-hide_banner", "-loglevel", "error", "-y",
            "-f", "lavfi", "-i", "testsrc2=s=160x90:r=25",
            "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000",
            "-t", "12", "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p",
            "-x264-params", "keyint=250:min-keyint=250:scenecut=0:bframes=0",
            "-c:a", "aac", "-b:a", "128k", "-shortest", "-movflags", "+faststart", &p,
        ],
    );
    source
}

fn make_short_clip(ff: &str, dir: &Path, name: &str, with_audio: bool) -> PathBuf {
    let source = dir.join(name);
    let p = source.to_string_lossy().into_owned();
    let mut args: Vec<String> = vec![
        "-hide_banner".into(), "-loglevel".into(), "error".into(), "-y".into(),
        "-f".into(), "lavfi".into(), "-i".into(), "testsrc2=s=160x90:r=24".into(),
    ];
    if with_audio {
        args.extend(["-f".into(), "lavfi".into(), "-i".into(), "sine=frequency=440:sample_rate=48000".into()]);
    }
    args.extend(["-t".into(), "2".into(), "-c:v".into(), "libx264".into(), "-preset".into(), "ultrafast".into(), "-pix_fmt".into(), "yuv420p".into(), "-g".into(), "24".into()]);
    if with_audio {
        args.extend(["-c:a".into(), "aac".into(), "-b:a".into(), "128k".into(), "-shortest".into()]);
    } else {
        args.push("-an".into());
    }
    args.push(p);
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    run_ff(ff, &refs);
    source
}

/// Decode tiny grayscale thumbnails for comparing which source frames an
/// output contains, independent of lossy compression noise.
fn gray_frames(ff: &str, path: &Path) -> Vec<Vec<u8>> {
    let out = Command::new(ff)
        .args(["-hide_banner", "-loglevel", "error", "-i"])
        .arg(path)
        .args(["-map", "0:v:0", "-an", "-vf", "scale=32:18:flags=area,format=gray", "-fps_mode", "passthrough", "-f", "rawvideo", "-"])
        .output()
        .unwrap();
    assert!(out.status.success(), "decode failed: {}", String::from_utf8_lossy(&out.stderr));
    let size = 32 * 18;
    assert_eq!(out.stdout.len() % size, 0, "raw frame size mismatch");
    out.stdout.chunks(size).map(|c| c.to_vec()).collect()
}

/// Hash of the compressed first video stream's packets, not of decoded pixels
/// and not of the container. A stream copy preserves this exactly; any video
/// encode, even a lossless-looking one with equal frame count, changes it.
fn video_stream_hash(ff: &str, path: &Path) -> String {
    let out = Command::new(ff)
        .args(["-hide_banner", "-loglevel", "error", "-i"])
        .arg(path)
        .args(["-map", "0:v:0", "-c", "copy", "-f", "streamhash", "-hash", "sha256", "-"])
        .output()
        .expect("run streamhash");
    assert!(out.status.success(), "streamhash failed for {}: {}", path.display(), String::from_utf8_lossy(&out.stderr));
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("#hash: SHA256"), "unexpected streamhash header: {text}");
    // `#stream#, size, hash` followed by one CSV row per stream. Keep the
    // first video row (packet bytes and size), ignoring comment metadata.
    text.lines()
        .find(|line| line.starts_with("0,"))
        .unwrap_or_else(|| panic!("no stream hash row: {text}"))
        .trim()
        .to_string()
}

fn mse(a: &[u8], b: &[u8]) -> f64 {
    a.iter().zip(b).map(|(x, y)| { let d = *x as f64 - *y as f64; d * d }).sum::<f64>() / a.len() as f64
}

fn integrated_lufs(ff: &str, path: &Path) -> f64 {
    let out = Command::new(ff)
        .args(["-hide_banner", "-nostats", "-i"])
        .arg(path)
        .args(["-af", "ebur128", "-f", "null", "-"])
        .output()
        .unwrap();
    let log = String::from_utf8_lossy(&out.stderr);
    let mut last = None;
    for line in log.lines() {
        let t = line.trim();
        if let Some(v) = t.strip_prefix("I:") {
            if let Some(n) = v.trim().split_whitespace().next().and_then(|n| n.parse::<f64>().ok()) {
                last = Some(n);
            }
        }
    }
    last.unwrap_or_else(|| panic!("no integrated loudness in ebur128 report:\n{log}"))
}

#[test]
#[ignore]
fn frame_exact_trim_keeps_exactly_the_inclusive_range_with_audio() {
    let ff = ffmpeg();
    let dir = scratch("trim");
    let source = make_long_clip(&ff, &dir);
    let src_frames = count_video_frames(&ff, &source.to_string_lossy()).unwrap();
    assert_eq!(src_frames, 300, "fixture must decode 300 frames");
    let src_audio = count_audio_samples(&ff, &source.to_string_lossy()).unwrap();
    let template = template_by_id("h264-mp4").unwrap();
    let out_dir = dir.join("out");
    let mut job = job_for(&ff, &source, &out_dir, template, "h264_cpu");
    job.quality = Quality::Medium;
    // 37 and 143 sit far away from the forced keyframes at 0 and 250. Both
    // boundaries are non-round times. End frame 143 is part of the output.
    let trim = FrameRange::from_times(37, 143, 37.0 / 25.0, 144.0 / 25.0).unwrap();
    job.extras = vec![TaskExtras { trim: Some(trim), subtitles: Vec::new(), removed_subtitles: Vec::new(), burn_in: false, subtitle_style: Default::default() }];
    let final_path = PathBuf::from(run_job(job).expect("trim job succeeds"));
    assert_eq!(final_path, out_dir.join("clip.mp4"));
    assert!(!out_dir.join(".anque-video-converter").exists(), "work tree cleaned");
    let final_s = final_path.to_string_lossy().into_owned();
    assert_eq!(count_video_frames(&ff, &final_s).unwrap(), 107, "143 - 37 + 1 inclusive frames");

    // Compare every delivered thumbnail with the source thumbnails. The only
    // low-error alignment must be source frame 37..=143; a keyframe snap or a
    // dropped tail frame shifts the alignment or the length.
    let src = gray_frames(&ff, &source);
    let got = gray_frames(&ff, &final_path);
    assert_eq!(got.len(), 107);
    let mut scored: Vec<(usize, f64)> = (0..=src.len() - got.len())
        .map(|off| {
            let total: f64 = got.iter().enumerate().map(|(k, g)| mse(g, &src[off + k])).sum::<f64>() / got.len() as f64;
            (off, total)
        })
        .collect();
    scored.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap());
    eprintln!("trim alignment best={:?} runner_up={:?}", scored[0], scored[1]);
    assert_eq!(scored[0].0, 37, "first kept frame must be source frame 37");
    assert!(scored[0].1 < 60.0, "output should look like those source frames, mse={}", scored[0].1);
    assert!(scored[1].1 > scored[0].1 * 3.0, "alignment must be unambiguous: {:?} vs {:?}", scored[0], scored[1]);

    let audio = count_audio_samples(&ff, &final_s).unwrap();
    let expected = (4.28_f64 * 48000.0).round() as u64;
    eprintln!("trim audio samples={audio} expected~{expected} source={src_audio}");
    assert!(audio.abs_diff(expected) <= 1024, "audio {audio} should match kept 4.28 s (~{expected})");
    assert!(audio < src_audio / 2);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
#[ignore]
fn audio_only_exports_every_format_without_video() {
    let ff = ffmpeg();
    for format in AudioFormat::ALL {
        let dir = scratch(&format!("audio-{}", format.key()));
        let source = make_short_clip(&ff, &dir, "source.mp4", true);
        let template = template_by_id("h264-mp4").unwrap();
        let out_dir = dir.join("out");
        let mut job = job_for(&ff, &source, &out_dir, template, "h264_cpu");
        job.output_content = OutputContent::AudioOnly;
        job.audio_format = format;
        job.finals = vec![out_dir.join(format!("clip{}", format.extension())).to_string_lossy().into_owned()];
        let result = run_job(job);
        let final_path = match result {
            Ok(p) => PathBuf::from(p),
            Err(e) => panic!("audio-only {} failed: {:?}", format.display(), e),
        };
        assert_eq!(final_path.extension().unwrap().to_string_lossy(), format.extension().trim_start_matches('.'));
        let b = banner(&ff, &final_path);
        assert!(!b.contains("Video:"), "audio-only must not carry video:\n{b}");
        let marker = match format {
            AudioFormat::M4a => "Audio: aac",
            AudioFormat::Mp3 => "Audio: mp3",
            AudioFormat::Flac => "Audio: flac",
            AudioFormat::Wav => "Audio: pcm_s16le",
            AudioFormat::Opus => "Audio: opus",
        };
        assert!(b.contains(marker), "{} expected {marker}:\n{b}", format.display());
        let n = count_audio_samples(&ff, &final_path.to_string_lossy()).unwrap_or_else(|e| panic!("{} undecodable: {e}", format.display()));
        assert!(n > 48_000, "{} produced only {n} samples", format.display());
        eprintln!("audio-only {} ok: {n} decoded samples", format.display());
        let _ = fs::remove_dir_all(&dir);
    }
}

#[test]
#[ignore]
fn matching_audio_codecs_are_pure_demuxed_and_trim_forces_reencode() {
    let ff = ffmpeg();
    let dir = scratch("demux");
    let template = template_by_id("h264-mp4").unwrap();
    // (format, ffmpeg encoder args, source extension, banner marker)
    let cases: [(AudioFormat, &[&str], &str, &str); 5] = [
        (AudioFormat::M4a, &["-c:a", "aac", "-b:a", "128k"], "m4a", "Audio: aac"),
        (AudioFormat::Mp3, &["-c:a", "libmp3lame", "-b:a", "128k"], "mp3", "Audio: mp3"),
        (AudioFormat::Flac, &["-c:a", "flac"], "flac", "Audio: flac"),
        (AudioFormat::Wav, &["-c:a", "pcm_s16le"], "wav", "Audio: pcm_s16le"),
        (AudioFormat::Opus, &["-c:a", "libopus", "-b:a", "96k"], "opus", "Audio: opus"),
    ];
    for (format, encoder, ext, marker) in cases {
        let case_dir = dir.join(format.key());
        fs::create_dir_all(&case_dir).unwrap();
        let source = case_dir.join(format!("audio source.{ext}"));
        let mut args: Vec<&str> = vec!["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000", "-t", "2"];
        args.extend_from_slice(encoder);
        let sp = source.to_string_lossy().into_owned();
        args.push(&sp);
        run_ff(&ff, &args);
        let source_banner = banner(&ff, &source);
        assert!(source_banner.contains(marker), "fixture {} expected {marker}:\n{source_banner}", format.display());
        let out_dir = case_dir.join("out");
        let mut job = job_for(&ff, &source, &out_dir, template, "h264_cpu");
        job.output_content = OutputContent::AudioOnly;
        job.audio_format = format;
        job.finals = vec![out_dir.join(format!("clip{}", format.extension())).to_string_lossy().into_owned()];
        let final_path = PathBuf::from(run_job(job).unwrap_or_else(|e| panic!("pure demux {} failed: {e:?}", format.display())));
        let b = banner(&ff, &final_path);
        assert!(b.contains(marker), "output {} must stay {}:\n{b}", format.display(), format.display());
        let before = count_audio_samples(&ff, &source.to_string_lossy()).unwrap();
        let after = count_audio_samples(&ff, &final_path.to_string_lossy()).unwrap();
        assert_eq!(before, after, "{} pure demux must keep every decoded sample", format.display());
        assert_eq!(before, 96_000, "fixture length");
        eprintln!("pure demux {} -> {} ok ({after} samples, no encode)", source.display(), final_path.display());
    }

    // Same AAC source/format, but a trim: the compressed packets cannot be
    // cut sample-accurately, so the worker must go through the AAC encoder.
    let source = dir.join("m4a").join("audio source.m4a");
    let out_dir = dir.join("trimmed-aac");
    let mut job = job_for(&ff, &source, &out_dir, template, "h264_cpu");
    job.output_content = OutputContent::AudioOnly;
    job.audio_format = AudioFormat::M4a;
    job.finals = vec![out_dir.join("clip.m4a").to_string_lossy().into_owned()];
    job.extras = vec![TaskExtras { trim: FrameRange::from_times(25, 49, 1.0, 2.0), subtitles: Vec::new(), removed_subtitles: Vec::new(), burn_in: false, subtitle_style: Default::default() }];
    let trimmed = PathBuf::from(run_job(job).expect("trimmed AAC export"));
    let n = count_audio_samples(&ff, &trimmed.to_string_lossy()).unwrap();
    assert!(n.abs_diff(48_000) <= 1024, "1.0 s of 48 kHz audio expected, got {n}");
    assert!(n < 96_000 / 2 + 2048, "the kept range, not the whole soundtrack, must be delivered");
    eprintln!("trimmed matching-codec AAC re-encoded to {n} samples (source 96000)");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
#[ignore]
fn video_only_drops_audio_and_separate_writes_a_real_sidecar() {
    let ff = ffmpeg();
    let dir = scratch("split");
    let source = make_short_clip(&ff, &dir, "source.mp4", true);
    let template = template_by_id("h264-mp4").unwrap();

    let silent_dir = dir.join("video-only");
    let mut job = job_for(&ff, &source, &silent_dir, template, "h264_cpu");
    job.output_content = OutputContent::VideoOnly;
    let silent = PathBuf::from(run_job(job).expect("video-only succeeds"));
    let b = banner(&ff, &silent);
    assert!(b.contains("Video: h264"), "{b}");
    assert!(!b.contains("Audio:"), "video-only must not contain audio:\n{b}");
    assert_eq!(count_video_frames(&ff, &silent.to_string_lossy()).unwrap(), 48);

    let both_dir = dir.join("separate");
    let mut job = job_for(&ff, &source, &both_dir, template, "h264_cpu");
    job.output_content = OutputContent::Separate;
    job.copy_video_stream = false; // classic encode path; the fast copy default has its own real-media test below
    job.audio_format = AudioFormat::Flac;
    let video = PathBuf::from(run_job(job).expect("separate succeeds"));
    let vb = banner(&ff, &video);
    assert!(vb.contains("Video: h264") && vb.contains("Audio: aac"), "video retains a soundtrack:\n{vb}");
    let sidecar = both_dir.join("clip_audio.flac");
    assert!(sidecar.is_file(), "sidecar must sit beside the video at {}", sidecar.display());
    let sb = banner(&ff, &sidecar);
    assert!(sb.contains("Audio: flac") && !sb.contains("Video:"), "{sb}");
    let src_n = count_audio_samples(&ff, &source.to_string_lossy()).unwrap();
    assert_eq!(count_audio_samples(&ff, &sidecar.to_string_lossy()).unwrap(), src_n);
    assert_eq!(count_video_frames(&ff, &video.to_string_lossy()).unwrap(), 48);
    eprintln!("video-only ok, separate wrote {} + {}", video.display(), sidecar.display());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
#[ignore]
fn separate_default_copies_video_packets_and_disabling_it_restores_reencode() {
    let ff = ffmpeg();
    let dir = scratch("separate-fast-copy");
    let source = make_short_clip(&ff, &dir, "带音的源片.mp4", true);
    let source_bytes = fs::read(&source).unwrap();
    let src_hash = video_stream_hash(&ff, &source);
    let src_samples = count_audio_samples(&ff, &source.to_string_lossy()).unwrap();
    let template = template_by_id("h264-mp4").unwrap();

    // ON (the worker default): picture packets are copied bit for bit. Audio
    // is still processed exactly as Separate always did: encoded template
    // soundtrack in the main container plus an independent MP3 by default.
    let out_copy = dir.join("out-copy");
    let mut copy_job = job_for(&ff, &source, &out_copy, template, "h264_cpu");
    copy_job.output_content = OutputContent::Separate;
    copy_job.audio_format = AudioFormat::Mp3;
    copy_job.quality = Quality::Low; // must not reach any picture encoder on the fast path
    assert!(copy_job.copy_video_stream, "Separate defaults to video stream copy");
    // External soft subtitles still ride along with the copied picture.
    let subtitle = dir.join("fast.srt");
    fs::write(&subtitle, "1\n00:00:00,000 --> 00:00:01,000\nStream copy keeps subtitles\n").unwrap();
    copy_job.extras = vec![TaskExtras { trim: None, subtitles: vec![subtitle.to_string_lossy().into_owned()], removed_subtitles: Vec::new(), burn_in: false, subtitle_style: Default::default() }];
    let (control, rx) = worker::spawn_batch(copy_job);
    let mut pcts = Vec::new();
    let mut finalizing = 0usize;
    let mut copied: Option<String> = None;
    loop {
        match rx.recv_timeout(Duration::from_secs(60)).expect("copy batch reports") {
            WorkerEvent::FileProgress { pct: Some(p), .. } => pcts.push(p),
            WorkerEvent::FileFinalizing { .. } => finalizing += 1,
            WorkerEvent::FileFinished { outcome: FileOutcome::Done { final_path }, .. } => copied = Some(final_path),
            WorkerEvent::FileFinished { outcome, .. } => panic!("separate stream copy failed: {outcome:?}"),
            WorkerEvent::AllFinished { stopped, .. } => {
                assert!(!stopped);
                break;
            }
            _ => {}
        }
    }
    drop(control);
    let copy_final = PathBuf::from(copied.expect("copy outcome"));
    assert_eq!(copy_final, out_copy.join("clip.mp4"));
    assert_eq!(video_stream_hash(&ff, &copy_final), src_hash, "video packets must be identical to the source");
    let cb = banner(&ff, &copy_final);
    assert!(cb.contains("Video: h264") && cb.contains("Audio: aac"), "main file keeps copied picture plus usual encoded AAC:\n{cb}");
    assert!(cb.contains("Subtitle: mov_text"), "external subtitle is soft-embedded in the copied-video MP4:\n{cb}");
    assert_eq!(count_video_frames(&ff, &copy_final.to_string_lossy()).unwrap(), 48);
    assert_eq!(count_audio_samples(&ff, &copy_final.to_string_lossy()).unwrap(), src_samples, "muxed audio keeps every sample");
    let sidecar = out_copy.join("clip_audio.mp3");
    assert!(sidecar.is_file(), "independent soundtrack is still exported");
    let sb = banner(&ff, &sidecar);
    assert!(sb.contains("Audio: mp3") && !sb.contains("Video:"), "sidecar is a real audio-only MP3:\n{sb}");
    assert!(count_audio_samples(&ff, &sidecar.to_string_lossy()).unwrap() > 0);
    assert!(copy_final.is_file() && fs::metadata(&copy_final).unwrap().len() > 0);
    assert_eq!(fs::read(&source).unwrap(), source_bytes, "stream copy never modifies the source file");
    assert_eq!(finalizing, 1, "100% finalizing owns the publish step");
    assert!(!pcts.is_empty(), "fast path reports real progress");
    eprintln!("separate stream-copy overall progress ticks: {pcts:?}");
    assert!(pcts.windows(2).all(|w| w[1] + 1e-9 >= w[0]), "copy progress must never rewind: {pcts:?}");
    assert!(pcts.iter().all(|p| *p <= 97.0001), "tail stays reserved for finalizing: {pcts:?}");
    assert!(pcts.iter().any(|p| *p > 48.0), "the copy mux advances past the audio phases: {pcts:?}");
    assert!(!out_copy.join(".anque-video-converter").exists(), "private work tree cleaned after publish");

    // OFF: the original re-encoding path and its selected quality apply again.
    let out_encode = dir.join("out-encode");
    let mut encode_job = job_for(&ff, &source, &out_encode, template, "h264_cpu");
    encode_job.output_content = OutputContent::Separate;
    encode_job.copy_video_stream = false;
    encode_job.audio_format = AudioFormat::Mp3;
    encode_job.quality = Quality::Low;
    let encoded = PathBuf::from(run_job(encode_job).expect("disabled switch re-encodes video"));
    assert_eq!(encoded, out_encode.join("clip.mp4"));
    let eb = banner(&ff, &encoded);
    assert!(eb.contains("Video: h264") && eb.contains("Audio: aac"), "{eb}");
    assert_ne!(video_stream_hash(&ff, &encoded), src_hash, "turning the switch off must actually re-encode the picture through the selected encoder/quality");
    assert_eq!(count_video_frames(&ff, &encoded.to_string_lossy()).unwrap(), 48);
    assert_eq!(count_audio_samples(&ff, &encoded.to_string_lossy()).unwrap(), src_samples);
    let encoded_sidecar = out_encode.join("clip_audio.mp3");
    assert!(encoded_sidecar.is_file());
    assert!(banner(&ff, &encoded_sidecar).contains("Audio: mp3"));
    assert!(!out_encode.join(".anque-video-converter").exists());
    eprintln!("separate fast copy kept {} bytes of compressed video packets; OFF re-encoded through h264_cpu/Low", source_bytes.len());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
#[ignore]
fn separate_with_trim_and_loudness_processes_both_the_muxed_track_and_sidecar() {
    let ff = ffmpeg();
    let dir = scratch("separate-processed");
    let source = dir.join("quiet source.mp4");
    let p = source.to_string_lossy().into_owned();
    run_ff(
        &ff,
        &[
            "-hide_banner", "-loglevel", "error", "-y",
            "-f", "lavfi", "-i", "testsrc2=s=160x90:r=25",
            "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000,volume=0.03",
            "-t", "12", "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-g", "250",
            "-c:a", "aac", "-b:a", "128k", "-shortest", &p,
        ],
    );
    let template = template_by_id("h264-mp4").unwrap();
    let out_dir = dir.join("out");
    let mut job = job_for(&ff, &source, &out_dir, template, "h264_cpu");
    job.output_content = OutputContent::Separate;
    job.copy_video_stream = false; // trimming a compressed picture needs encoding; fast copy rejects it
    job.audio_format = AudioFormat::Flac;
    job.loudness = true;
    // 4.04 s: long enough for EBU R128 gated measurement to settle. Both the
    // muxed soundtrack and the sidecar must be trimmed and normalized.
    job.extras = vec![TaskExtras { trim: FrameRange::from_times(37, 137, 37.0 / 25.0, 138.0 / 25.0), subtitles: Vec::new(), removed_subtitles: Vec::new(), burn_in: false, subtitle_style: Default::default() }];
    let video = PathBuf::from(run_job(job).expect("separate + trim + loudness succeeds"));
    let sidecar = out_dir.join("clip_audio.flac");
    assert!(video.is_file() && sidecar.is_file(), "both deliverables must exist");
    let vf = video.to_string_lossy().into_owned();
    let sf = sidecar.to_string_lossy().into_owned();
    let vb = banner(&ff, &video);
    assert!(vb.contains("Video: h264") && vb.contains("Audio: aac"), "main video keeps picture and soundtrack:\n{vb}");
    let sb = banner(&ff, &sidecar);
    assert!(sb.contains("Audio: flac") && !sb.contains("Video:"), "{sb}");
    assert_eq!(count_video_frames(&ff, &vf).unwrap(), 101, "inclusive trimmed picture");
    let expected = 4.04_f64 * 48000.0;
    for (label, path) in [("muxed soundtrack", &vf), ("FLAC sidecar", &sf)] {
        let b = banner(&ff, Path::new(path));
        assert!(b.contains("48000 Hz"), "{label} must keep the source 48 kHz rate after loudnorm:\n{b}");
        let n = count_audio_samples(&ff, path).unwrap();
        assert!(n.abs_diff(expected.round() as u64) <= 1024, "{label} should contain the kept 4.04 s, got {n} samples");
        assert!(n < 300_000, "{label} must not contain the whole 12 s source (~576000 samples)");
        let lufs = integrated_lufs(&ff, Path::new(path));
        eprintln!("separate processed {label}: {n} samples, {lufs} LUFS");
        assert!((-15.5..=-12.5).contains(&lufs), "{label} should be normalized near -14 LUFS, got {lufs}");
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
#[ignore]
fn remux_copies_picture_bit_for_bit_keeps_all_tracks_and_subtitling() {
    let ff = ffmpeg();
    let dir = scratch("remux");
    let sub_path = dir.join("embedded.srt");
    fs::write(&sub_path, "1\n00:00:00,000 --> 00:00:01,500\nEmbedded line\n").unwrap();
    let source = dir.join("multi track source.mkv");
    let p = source.to_string_lossy().into_owned();
    let s = sub_path.to_string_lossy().into_owned();
    run_ff(
        &ff,
        &[
            "-hide_banner", "-loglevel", "error", "-y",
            "-f", "lavfi", "-i", "testsrc2=s=160x90:r=24",
            "-f", "lavfi", "-i", "sine=frequency=330:sample_rate=48000",
            "-f", "lavfi", "-i", "sine=frequency=550:sample_rate=48000",
            "-i", &s,
            "-t", "2", "-map", "0:v:0", "-map", "1:a:0", "-map", "2:a:0", "-map", "3:s:0",
            "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p",
            "-c:a:0", "aac", "-b:a:0", "96k", "-c:a:1", "flac", "-c:s", "srt",
            "-metadata:s:a:0", "language=eng", "-metadata:s:a:1", "language=jpn", "-metadata:s:s:0", "language=chi",
            &p,
        ],
    );
    let external = dir.join("external.srt");
    fs::write(&external, "1\n00:00:00,000 --> 00:00:01,500\nExternal soft subtitle\n").unwrap();
    let template = template_by_id("h264-mkv").unwrap();
    let out_dir = dir.join("out");
    let mut job = job_for(&ff, &source, &out_dir, template, "h264_cpu");
    job.remux_only = true;
    job.extras = vec![TaskExtras { trim: None, subtitles: vec![external.to_string_lossy().into_owned()], removed_subtitles: Vec::new(), burn_in: false, subtitle_style: Default::default() }];
    let final_path = PathBuf::from(run_job(job).expect("remux succeeds"));
    assert_eq!(final_path, out_dir.join("clip.mkv"));
    let b = banner(&ff, &final_path);
    assert_eq!(b.matches("Audio:").count(), 2, "both soundtracks must survive:\n{b}");
    assert_eq!(b.matches("Subtitle:").count(), 2, "embedded + external subtitles expected:\n{b}");
    assert_eq!(b.matches("Video:").count(), 1, "{b}");
    // Stream-copied H.264 decodes to byte-identical frames.
    let md5 = |path: &Path| run_ff(&ff, &["-hide_banner", "-loglevel", "error", "-i", &path.to_string_lossy(), "-map", "0:v:0", "-f", "framemd5", "-"]);
    let before = md5(&source);
    let after = md5(&final_path);
    let hashes = |text: &str| text.lines().filter(|l| !l.starts_with('#') && l.trim().len() > 20).map(|l| l.rsplit(',').next().unwrap_or("").trim().to_string()).collect::<Vec<_>>();
    assert_eq!(hashes(&before), hashes(&after), "decoded video frames must be identical after remux");
    let expected_a = count_audio_samples(&ff, &source.to_string_lossy()).unwrap();
    assert_eq!(count_audio_samples(&ff, &final_path.to_string_lossy()).unwrap(), expected_a);

    // Remux must never be combined with trim. It fails loudly and publishes nothing.
    let out_dir = dir.join("rejected");
    let mut job = job_for(&ff, &source, &out_dir, template, "h264_cpu");
    job.remux_only = true;
    job.extras = vec![TaskExtras { trim: FrameRange::from_times(0, 10, 0.0, 11.0 / 24.0), subtitles: Vec::new(), removed_subtitles: Vec::new(), burn_in: false, subtitle_style: Default::default() }];
    let err = run_job(job).expect_err("remux + trim must be rejected");
    assert!(err.1.to_lowercase().contains("remux only"), "{err:?}");
    assert!(!out_dir.join("clip.mkv").exists());
    eprintln!("remux ok, video frames identical, two audio + two subtitle tracks");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
#[ignore]
fn remux_can_remove_selected_or_all_embedded_subtitle_tracks_without_touching_source() {
    let ff = ffmpeg();
    let dir = scratch("remove-subs");
    let mut args: Vec<String> = vec![
        "-hide_banner".into(), "-loglevel".into(), "error".into(), "-y".into(),
        "-f".into(), "lavfi".into(), "-i".into(), "testsrc2=s=160x90:r=24".into(),
        "-f".into(), "lavfi".into(), "-i".into(), "sine=frequency=440:sample_rate=48000".into(),
    ];
    let langs = ["chi", "eng", "jpn", "kor"];
    for (i, lang) in langs.iter().enumerate() {
        let path = dir.join(format!("track{i}.srt"));
        fs::write(&path, format!("1\n00:00:00,000 --> 00:00:01,500\n{lang} dialogue\n")).unwrap();
        args.extend(["-i".into(), path.to_string_lossy().into_owned()]);
    }
    let source = dir.join("four embedded subtitles.mkv");
    args.extend([
        "-t".into(), "2".into(),
        "-map".into(), "0:v:0".into(), "-map".into(), "1:a:0".into(),
        "-map".into(), "2:s:0".into(), "-map".into(), "3:s:0".into(), "-map".into(), "4:s:0".into(), "-map".into(), "5:s:0".into(),
        "-c:v".into(), "libx264".into(), "-preset".into(), "ultrafast".into(), "-pix_fmt".into(), "yuv420p".into(),
        "-c:a".into(), "aac".into(), "-b:a".into(), "96k".into(), "-c:s".into(), "srt".into(),
    ]);
    for (i, lang) in langs.iter().enumerate() {
        args.extend([format!("-metadata:s:s:{i}"), format!("language={lang}")]);
    }
    args.push(source.to_string_lossy().into_owned());
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    run_ff(&ff, &refs);
    let src_path = source.to_string_lossy().into_owned();
    let source_len = fs::metadata(&source).unwrap().len();
    let listed = subtitles::list_embedded(&ff, &src_path).unwrap();
    assert_eq!(listed.len(), 4, "fixture has four embedded subtitle tracks");
    let template = template_by_id("h264-mkv").unwrap();

    // Remove source ordinals 0 (chi) and 2 (jpn); keep eng + kor.
    let out_dir = dir.join("selective");
    let mut job = job_for(&ff, &source, &out_dir, template, "h264_cpu");
    job.remux_only = true;
    job.extras = vec![TaskExtras { trim: None, subtitles: Vec::new(), removed_subtitles: vec![0, 2], burn_in: false, subtitle_style: Default::default() }];
    let kept = PathBuf::from(run_job(job).expect("selective subtitle removal remux succeeds"));
    let kb = banner(&ff, &kept);
    assert!(kb.contains("Video: h264") && kb.contains("Audio: aac"), "picture and sound survive:\n{kb}");
    let kept_streams = subtitles::list_embedded(&ff, &kept.to_string_lossy()).unwrap();
    let kept_languages: Vec<Option<&str>> = kept_streams.iter().map(|s| s.language.as_deref()).collect();
    assert_eq!(kept_languages, vec![Some("eng"), Some("kor")], "only eng + kor survive, in their original order:\n{kb}");
    let md5 = |path: &Path| run_ff(&ff, &["-hide_banner", "-loglevel", "error", "-i", &path.to_string_lossy(), "-map", "0:v:0", "-f", "framemd5", "-"]);
    let hashes = |text: &str| text.lines().filter(|l| !l.starts_with('#') && l.trim().len() > 20).map(|l| l.rsplit(',').next().unwrap_or("").trim().to_string()).collect::<Vec<_>>();
    assert_eq!(hashes(&md5(&source)), hashes(&md5(&kept)), "subtitle removal stays a picture-copy remux");
    assert_eq!(count_audio_samples(&ff, &src_path).unwrap(), count_audio_samples(&ff, &kept.to_string_lossy()).unwrap());
    assert_eq!(fs::metadata(&source).unwrap().len(), source_len, "source file is never modified");

    // Removing every embedded track leaves zero subtitle streams in the new file.
    let none_dir = dir.join("all-removed");
    let mut job = job_for(&ff, &source, &none_dir, template, "h264_cpu");
    job.remux_only = true;
    job.extras = vec![TaskExtras { trim: None, subtitles: Vec::new(), removed_subtitles: vec![0, 1, 2, 3], burn_in: false, subtitle_style: Default::default() }];
    let stripped = PathBuf::from(run_job(job).expect("removing all embedded subtitles succeeds"));
    let sb = banner(&ff, &stripped);
    assert!(!sb.contains("Subtitle:"), "all embedded subtitle tracks removed:\n{sb}");
    assert!(sb.contains("Video: h264") && sb.contains("Audio: aac"));
    assert_eq!(fs::metadata(&source).unwrap().len(), source_len, "source still untouched");
    eprintln!("removal remux ok: 4 tracks -> kept 2 -> removed all; picture/sound copied, source untouched");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
#[ignore]
fn soft_subtitles_embed_per_container_and_extraction_returns_text() {
    let ff = ffmpeg();
    let dir = scratch("subs");
    let source = make_short_clip(&ff, &dir, "source.mp4", true);
    let srt = dir.join("dialogue.zh.srt");
    fs::write(&srt, "1\n00:00:00,000 --> 00:00:01,800\n你好，软字幕！\n").unwrap();
    let ass = dir.join("styled.ass");
    fs::write(
        &ass,
        "[Script Info]\nScriptType: v4.00+\nPlayResX: 384\nPlayResY: 288\n\n[V4+ Styles]\nFormat: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\nStyle: Default,Arial,20,&H00FFFFFF,&H000000FF,&H00000000,&H00000000,0,0,0,0,100,100,0,0,1,1,0,2,10,10,10,1\n\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\nDialogue: 0,0:00:00.00,0:00:01.80,Default,,0,0,0,,{\\b1}Styled line{\\b0}\n",
    ).unwrap();

    // MP4: SRT becomes mov_text; files remain external and untouched.
    let mp4_dir = dir.join("mp4");
    let mut job = job_for(&ff, &source, &mp4_dir, template_by_id("h264-mp4").unwrap(), "h264_cpu");
    job.extras = vec![TaskExtras { trim: None, subtitles: vec![srt.to_string_lossy().into_owned()], removed_subtitles: Vec::new(), burn_in: false, subtitle_style: Default::default() }];
    let mp4 = PathBuf::from(run_job(job).expect("mp4 soft subtitles"));
    let streams = subtitles::list_embedded(&ff, &mp4.to_string_lossy()).unwrap();
    assert_eq!(streams.len(), 1);
    assert_eq!(streams[0].codec, "mov_text");
    let (extracted, size) = subtitles::extract_blocking(&ff, &mp4.to_string_lossy(), &streams[0], &dir.join("extracted-mp4")).unwrap();
    assert!(size > 0);
    let text = fs::read_to_string(&extracted).unwrap();
    assert!(text.contains("你好，软字幕！"), "extracted SRT:\n{text}");
    assert_eq!(banner(&ff, &mp4).matches("Video: h264").count(), 1);

    // MKV: ASS is copied so its style table and override tags survive.
    let mkv_dir = dir.join("mkv");
    let mut job = job_for(&ff, &source, &mkv_dir, template_by_id("h264-mkv").unwrap(), "h264_cpu");
    job.extras = vec![TaskExtras { trim: None, subtitles: vec![ass.to_string_lossy().into_owned()], removed_subtitles: Vec::new(), burn_in: false, subtitle_style: Default::default() }];
    let mkv = PathBuf::from(run_job(job).expect("mkv ass copy"));
    let streams = subtitles::list_embedded(&ff, &mkv.to_string_lossy()).unwrap();
    assert_eq!(streams[0].codec, "ass");
    let (extracted, _) = subtitles::extract_blocking(&ff, &mkv.to_string_lossy(), &streams[0], &dir.join("extracted-mkv")).unwrap();
    assert_eq!(extracted.extension().unwrap(), "ass");
    let text = fs::read_to_string(&extracted).unwrap();
    assert!(text.contains("Style: Default") && text.contains("Styled line"), "ASS styling must survive:\n{text}");

    // WebM: SRT becomes WebVTT.
    let webm_dir = dir.join("webm");
    let mut job = job_for(&ff, &source, &webm_dir, template_by_id("vp9-webm").unwrap(), "vp9_cpu");
    job.quality = Quality::Low;
    job.extras = vec![TaskExtras { trim: None, subtitles: vec![srt.to_string_lossy().into_owned()], removed_subtitles: Vec::new(), burn_in: false, subtitle_style: Default::default() }];
    let webm = PathBuf::from(run_job(job).expect("webm soft subtitles"));
    let streams = subtitles::list_embedded(&ff, &webm.to_string_lossy()).unwrap();
    assert_eq!(streams[0].codec, "webvtt");
    let (extracted, _) = subtitles::extract_blocking(&ff, &webm.to_string_lossy(), &streams[0], &dir.join("extracted-webm")).unwrap();
    assert!(fs::read_to_string(&extracted).unwrap().contains("你好，软字幕！"));

    // Unknown/bitmap formats are refused before any encode starts.
    let bad = dir.join("pgs.sup");
    fs::write(&bad, b"not a real subtitle").unwrap();
    let bad_dir = dir.join("bad");
    let mut job = job_for(&ff, &source, &bad_dir, template_by_id("h264-mp4").unwrap(), "h264_cpu");
    job.extras = vec![TaskExtras { trim: None, subtitles: vec![bad.to_string_lossy().into_owned()], removed_subtitles: Vec::new(), burn_in: false, subtitle_style: Default::default() }];
    let err = run_job(job).expect_err("bitmap subtitle unsupported");
    assert!(err.1.contains("not supported"), "{err:?}");
    assert!(!bad_dir.join("clip.mp4").exists());
    eprintln!("soft subtitles: mp4 mov_text, mkv ass copy, webm webvtt, extraction round-trip ok");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
#[ignore]
fn loudness_switch_levels_quiet_audio_to_minus_fourteen_and_is_off_by_default() {
    let ff = ffmpeg();
    let dir = scratch("loudness");
    let source = dir.join("quiet.wav");
    run_ff(
        &ff,
        &["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000:duration=5,volume=0.03", "-c:a", "pcm_s16le", &source.to_string_lossy()],
    );
    let template = template_by_id("h264-mp4").unwrap();

    let plain_dir = dir.join("plain");
    let mut job = job_for(&ff, &source, &plain_dir, template, "h264_cpu");
    job.output_content = OutputContent::AudioOnly;
    job.audio_format = AudioFormat::Wav;
    job.finals = vec![plain_dir.join("clip.wav").to_string_lossy().into_owned()];
    let plain = PathBuf::from(run_job(job).expect("plain export"));
    let plain_lufs = integrated_lufs(&ff, &plain);

    let norm_dir = dir.join("normalized");
    let mut job = job_for(&ff, &source, &norm_dir, template, "h264_cpu");
    job.output_content = OutputContent::AudioOnly;
    job.audio_format = AudioFormat::Wav;
    job.finals = vec![norm_dir.join("clip.wav").to_string_lossy().into_owned()];
    job.loudness = true;
    let norm = PathBuf::from(run_job(job).expect("normalized export"));
    let norm_lufs = integrated_lufs(&ff, &norm);
    eprintln!("loudness: off {plain_lufs} LUFS -> on {norm_lufs} LUFS");
    assert!(plain_lufs < -30.0, "default-off export must stay quiet, got {plain_lufs}");
    assert!((-15.2..=-12.8).contains(&norm_lufs), "loudnorm should land near -14 LUFS, got {norm_lufs}");
    assert!(norm_lufs - plain_lufs > 15.0);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
#[ignore]
fn audio_only_uses_source_preserving_quality_not_the_video_tier() {
    let ff = ffmpeg();
    let dir = scratch("audio-source-quality");
    // AAC ~128 kb/s inside MP4. The stale Low video tier used to force a
    // 96 kb/s MP3; extraction must ignore it and give the transcode headroom.
    let source = make_short_clip(&ff, &dir, "aac source.mp4", true);
    let template = template_by_id("h264-mp4").unwrap();
    let out_dir = dir.join("out-mp3");
    let mut job = job_for(&ff, &source, &out_dir, template, "h264_cpu");
    job.output_content = OutputContent::AudioOnly;
    job.audio_format = AudioFormat::Mp3;
    job.quality = Quality::Low;
    job.finals = vec![out_dir.join("clip.mp3").to_string_lossy().into_owned()];
    let mp3 = PathBuf::from(run_job(job).expect("AAC -> MP3 extraction"));
    let mb = banner(&ff, &mp3);
    assert!(mb.contains("Audio: mp3"), "{mb}");
    assert!(mb.contains("192 kb/s"), "MP3 must follow protected source quality, not Low/96k:\n{mb}");
    assert!(!mb.contains("Video:"), "{mb}");

    // A higher-bitrate source raises the target bitrate with it.
    let rich = dir.join("rich source.m4a");
    run_ff(
        &ff,
        &["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000", "-t", "2", "-c:a", "aac", "-b:a", "256k", &rich.to_string_lossy()],
    );
    let out_dir = dir.join("out-256");
    let mut job = job_for(&ff, &rich, &out_dir, template, "h264_cpu");
    job.output_content = OutputContent::AudioOnly;
    job.audio_format = AudioFormat::Mp3;
    job.quality = Quality::Low;
    job.finals = vec![out_dir.join("clip.mp3").to_string_lossy().into_owned()];
    let rich_mp3 = PathBuf::from(run_job(job).expect("256k source -> MP3 extraction"));
    let rb = banner(&ff, &rich_mp3);
    assert!(rb.contains("256 kb/s"), "target bitrate should track a rich source:\n{rb}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
#[ignore]
fn separate_progress_weights_audio_small_and_never_rewinds_when_video_starts() {
    let ff = ffmpeg();
    let dir = scratch("separate-progress");
    // Twelve seconds gives the picture encoder enough time to report several ticks.
    let source = make_long_clip(&ff, &dir);
    let template = template_by_id("h264-mp4").unwrap();
    let out_dir = dir.join("out");
    let mut job = job_for(&ff, &source, &out_dir, template, "h264_cpu");
    job.output_content = OutputContent::Separate;
    job.copy_video_stream = false; // this regression pins the original video-encode progress ranges
    job.audio_format = AudioFormat::Mp3;
    job.finals = vec![out_dir.join("clip.mp4").to_string_lossy().into_owned()];
    let (control, rx) = worker::spawn_batch(job);
    let mut pcts: Vec<f64> = Vec::new();
    let mut finalizing = 0usize;
    let mut done = None;
    loop {
        match rx.recv_timeout(Duration::from_secs(180)).expect("separate worker reports") {
            WorkerEvent::FileProgress { pct: Some(p), .. } => pcts.push(p),
            WorkerEvent::FileFinalizing { .. } => finalizing += 1,
            WorkerEvent::FileFinished { outcome: FileOutcome::Done { final_path }, .. } => done = Some(final_path),
            WorkerEvent::FileFinished { outcome, .. } => panic!("separate job failed: {outcome:?}"),
            WorkerEvent::AllFinished { stopped, .. } => {
                assert!(!stopped);
                break;
            }
            _ => {}
        }
    }
    drop(control);
    assert_eq!(PathBuf::from(done.expect("done outcome")), out_dir.join("clip.mp4"));
    assert!(out_dir.join("clip_audio.mp3").is_file(), "sidecar was delivered");
    assert!(!pcts.is_empty(), "worker emitted progress");
    eprintln!("separate overall progress ticks: {pcts:?}");
    assert_eq!(finalizing, 1, "integrity/publish owns the last step");
    assert!(pcts[0] <= 3.0001, "the first (audio sidecar) contribution is capped at 3%, got {}", pcts[0]);
    assert!(pcts.windows(2).all(|w| w[1] + 1e-9 >= w[0]), "progress rewound: {pcts:?}");
    assert!(pcts.iter().all(|p| *p <= 97.0001), "picture copy/finalize is reserved the tail: {pcts:?}");
    assert!(pcts.iter().any(|p| *p > 3.0001), "video runs above the audio allowance: {pcts:?}");
    let peak = pcts.iter().copied().fold(0.0f64, f64::max);
    assert!(peak > 80.0, "picture encoder should visibly advance overall progress, peaked at {peak}");
    assert!(pcts.iter().all(|p| *p < 100.0), "100% is reserved for FileFinalizing/Done: {pcts:?}");
    let _ = fs::remove_dir_all(&dir);
}