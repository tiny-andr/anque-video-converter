//! Locating ffmpeg, asking it what it can do, and building its command lines.

use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use crate::formats::{
    audio_encode_args_for, quality_args, AudioCodec, Backend, Container, ProResProfile, Quality, VideoCodec,
};
use crate::p0::{audio_filter_with_rate, subtitle_codec_args, AudioFormat};
use crate::progress::parse_duration;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Where the ffmpeg in use came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FfmpegSource {
    /// Dropped beside the program by the user: an explicit override.
    Beside,
    /// Unpacked from the executable itself.
    Bundled,
    /// The source-tree layout (`vendor/ffmpeg/ffmpeg.exe`).
    Vendor,
    /// Found on PATH.
    Path,
    Missing,
}

pub fn command_with_no_window(program: &str) -> Command {
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

fn program_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|p| p.to_path_buf()))
        .unwrap_or_default()
}

#[cfg(bundled_ffmpeg)]
const BUNDLED_FFMPEG: &[u8] =
    include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/vendor/ffmpeg/ffmpeg.exe"));

#[cfg(bundled_ffmpeg)]
fn unpack_bundled() -> Option<PathBuf> {
    // The bundled copy is unpacked once per user into LOCALAPPDATA rather
    // than a temp folder that disappears when the process exits.
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("TEMP").map(PathBuf::from))?;
    let dir = base.join("anque-video-converter").join("runtime");
    let target = dir.join(format!("ffmpeg-{}.exe", BUNDLED_FFMPEG.len()));
    if let Ok(meta) = std::fs::metadata(&target) {
        if meta.len() == BUNDLED_FFMPEG.len() as u64 {
            return Some(target);
        }
    }
    std::fs::create_dir_all(&dir).ok()?;
    let mut temp = target.as_os_str().to_os_string();
    temp.push(".tmp");
    let temp = PathBuf::from(temp);
    if std::fs::write(&temp, BUNDLED_FFMPEG).is_err() {
        return None;
    }
    if std::fs::rename(&temp, &target).is_err() {
        let _ = std::fs::remove_file(&temp);
        return None;
    }
    Some(target)
}

#[cfg(not(bundled_ffmpeg))]
fn unpack_bundled() -> Option<PathBuf> {
    None
}

/// Resolve `(command, source)`. An explicit copy beside the exe wins, then the
/// bundled one, then the source-tree copy, then PATH.
pub fn resolve_ffmpeg() -> (String, FfmpegSource) {
    let program = program_dir();
    let beside = program.join("ffmpeg").join("ffmpeg.exe");
    if beside.is_file() {
        return (beside.to_string_lossy().into_owned(), FfmpegSource::Beside);
    }
    if let Some(bundled) = unpack_bundled() {
        if bundled.is_file() {
            return (bundled.to_string_lossy().into_owned(), FfmpegSource::Bundled);
        }
    }
    let vendor = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("vendor")
        .join("ffmpeg")
        .join("ffmpeg.exe");
    if vendor.is_file() {
        return (vendor.to_string_lossy().into_owned(), FfmpegSource::Vendor);
    }
    if let Some(found) = find_on_path("ffmpeg.exe").or_else(|| find_on_path("ffmpeg")) {
        return (found.to_string_lossy().into_owned(), FfmpegSource::Path);
    }
    ("ffmpeg".to_string(), FfmpegSource::Missing)
}

fn find_on_path(exe: &str) -> Option<PathBuf> {
    let paths = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&paths) {
        let candidate = dir.join(exe);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

/// Run a short-lived child with a deadline, collecting stdout and stderr.
fn run_collect(mut cmd: Command, timeout: Duration) -> Option<(bool, String, String)> {
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child: Child = cmd.spawn().ok()?;
    let mut stdout_pipe = child.stdout.take()?;
    let mut stderr_pipe = child.stderr.take()?;
    let out_thread = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stdout_pipe.read_to_end(&mut buf);
        buf
    });
    let err_thread = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stderr_pipe.read_to_end(&mut buf);
        buf
    });
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => {
                if started.elapsed() > timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    break None;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(_) => break None,
        }
    };
    let stdout = String::from_utf8_lossy(&out_thread.join().unwrap_or_default()).into_owned();
    let stderr = String::from_utf8_lossy(&err_thread.join().unwrap_or_default()).into_owned();
    status.map(|s| (s.success(), stdout, stderr))
}

/// First line of `ffmpeg -version`, or "" when it cannot be run.
pub fn ffmpeg_version(ffmpeg: &str) -> String {
    let mut cmd = command_with_no_window(ffmpeg);
    cmd.args(["-hide_banner", "-version"]);
    match run_collect(cmd, Duration::from_secs(15)) {
        Some((_, stdout, _)) => stdout.lines().next().unwrap_or("").trim().to_string(),
        None => String::new(),
    }
}

pub const PROBE_INPUT: &[&str] = &["-f", "lavfi", "-i", "testsrc2=s=256x256:r=30", "-frames:v", "2"];

/// True if the encoder really initializes here (device present and codec
/// supported). Availability is probed by actually running the encoder once.
pub fn probe_backend(ffmpeg: &str, backend: &Backend) -> bool {
    let mut cmd = command_with_no_window(ffmpeg);
    cmd.args(["-hide_banner", "-loglevel", "error"]);
    cmd.args(PROBE_INPUT);
    cmd.args(["-c:v", backend.codec]);
    if backend.video == VideoCodec::ProRes {
        // ProRes has no lossy quality tier; probe with the default profile.
        let profile = ProResProfile::DEFAULT;
        cmd.args(["-profile:v", profile.ffmpeg_profile(), "-vendor", "apl0", "-pix_fmt", profile.pixel_format()]);
    } else {
        cmd.args(quality_args(backend, Quality::Medium));
    }
    cmd.args(["-f", "null", "-"]);
    matches!(run_collect(cmd, Duration::from_secs(20)), Some((true, _, _)))
}

/// Probe every backend in preference order.
pub fn detect_backends(ffmpeg: &str) -> Vec<(&'static str, bool)> {
    crate::presets::ENCODER_BACKENDS
        .iter()
        .map(|b| (b.key, probe_backend(ffmpeg, b)))
        .collect()
}

/// Arguments for one encode.
///
/// `-progress pipe:1` gives the GUI something to show; `-nostats` keeps the
/// status noise out. The temp file replaces the final name, so a crashed run
/// never leaves a complete-looking video. `-f mp4` is not optional: the work
/// file ends in `.av1part`, which ffmpeg does not recognise as an extension.
pub fn ffmpeg_command(ffmpeg: &str, source: &str, backend_args: &[String], work_path: &str) -> Vec<String> {
    let mut cmd = vec![
        ffmpeg.to_string(),
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
        "-nostats".into(),
        "-progress".into(),
        "pipe:1".into(),
        "-i".into(),
        source.to_string(),
    ];
    cmd.extend(backend_args.iter().cloned());
    cmd.extend(["-f".into(), "mp4".into(), "-y".into(), work_path.to_string()]);
    cmd
}

/// Target duration of one intermediate video segment for final assembly.
/// Actual cuts land on encoder keyframes (the fixed `-g 240` and scene cuts),
/// so this is a target rather than a hard limit. In-session pause freezes the
/// running encoder and does not depend on any segment having closed.
pub const SEGMENT_TARGET_SECS: &str = "8";

/// One uninterrupted audio pass for the whole source, in the codec the chosen
/// template requires (AAC, Opus or PCM). Audio is deliberately not segmented:
/// repeated priming at joins produces gaps and bad timestamps when copied back
/// together. The output container is private to the work folder; final
/// assembly stream-copies the track into the deliverable.
pub fn audio_command_for(
    ffmpeg: &str,
    source: &str,
    codec: AudioCodec,
    quality: Quality,
    audio_path: &str,
) -> Vec<String> {
    audio_command_processed(ffmpeg, source, codec, quality, None, None, false, None, audio_path)
}

/// Template audio pass with optional sample-accurate trim and/or loudness
/// levelling. `start_sec`/`duration_sec` become an explicit atrim on audio
/// decoded from the start so the track matches the frame-exact video cut.
/// `source_sample_rate` restores the source rate after loudnorm upsampling.
pub fn audio_command_processed(
    ffmpeg: &str,
    source: &str,
    codec: AudioCodec,
    quality: Quality,
    start_sec: Option<f64>,
    duration_sec: Option<f64>,
    loudnorm: bool,
    source_sample_rate: Option<u32>,
    audio_path: &str,
) -> Vec<String> {
    audio_command_processed_inner(ffmpeg, source, codec, quality, start_sec, duration_sec, loudnorm, source_sample_rate, audio_path, false)
}

/// Same template audio pass, reporting progress on stdout. Used by Separate's
/// stream-copy fast path: without a video encode dominating the batch, the
/// audio passes are the work the person is actually waiting for and deserve
/// real progress instead of a motionless early percentage.
#[allow(clippy::too_many_arguments)]
pub fn audio_command_processed_reporting(
    ffmpeg: &str,
    source: &str,
    codec: AudioCodec,
    quality: Quality,
    start_sec: Option<f64>,
    duration_sec: Option<f64>,
    loudnorm: bool,
    source_sample_rate: Option<u32>,
    audio_path: &str,
) -> Vec<String> {
    audio_command_processed_inner(ffmpeg, source, codec, quality, start_sec, duration_sec, loudnorm, source_sample_rate, audio_path, true)
}

#[allow(clippy::too_many_arguments)]
fn audio_command_processed_inner(
    ffmpeg: &str,
    source: &str,
    codec: AudioCodec,
    quality: Quality,
    start_sec: Option<f64>,
    duration_sec: Option<f64>,
    loudnorm: bool,
    source_sample_rate: Option<u32>,
    audio_path: &str,
    report_progress: bool,
) -> Vec<String> {
    let mut cmd = vec![ffmpeg.to_string(), "-hide_banner".into(), "-loglevel".into(), "error".into(), "-nostats".into()];
    if report_progress {
        cmd.extend(["-progress".into(), "pipe:1".into()]);
    }
    cmd.push("-y".into());
    // Frame-exact sample boundaries: decode the audio from the start and let
    // atrim select [start, start+duration) rather than relying on coarse seek.
    cmd.extend(["-i".into(), source.to_string()]);
    cmd.extend(audio_encode_args_for(codec, quality));
    if let Some(filter) = audio_filter_with_rate(start_sec, duration_sec, loudnorm, source_sample_rate) {
        cmd.extend(["-af".into(), filter]);
    }
    cmd.extend(["-f".into(), codec.work_muxer().into(), audio_path.to_string()]);
    cmd
}

/// Original AAC pass into an `.m4a`, pinned by the 1.0.4 tests.
pub fn audio_command(ffmpeg: &str, source: &str, quality: Quality, audio_path: &str) -> Vec<String> {
    audio_command_for(ffmpeg, source, AudioCodec::Aac, quality, audio_path)
}

/// Arguments for one video-only segmented run. `start` is an optional output
/// boundary (None for a full encode from the first frame); as an input option
/// `-ss` is accurate when transcoding, so FFmpeg decodes and discards up to
/// that point and the run starts at local timestamp zero. Normal batch pause
/// does not use `start`: it unfreezes the original process instead.
///
/// The output goes through the standard segment muxer. `-y` only ever targets
/// files inside our private work folder; the final published name is never in
/// this command until [`finalize_command`], which writes the `.av1part`.
pub fn video_run_command_for(
    ffmpeg: &str,
    source: &str,
    video_args: &[String],
    start: Option<f64>,
    run_dir: &str,
    list_path: &str,
    video: VideoCodec,
) -> Vec<String> {
    let (segment_muxer, segment_ext) = video.segment_format();
    let pattern = Path::new(run_dir).join(format!("seg_%05d{segment_ext}")).to_string_lossy().into_owned();
    let mut cmd = vec![
        ffmpeg.to_string(),
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
        "-nostats".into(),
        "-progress".into(),
        "pipe:1".into(),
        "-y".into(),
    ];
    if let Some(t) = start {
        if t > 0.0 {
            cmd.push("-ss".into());
            cmd.push(format!("{t:.6}"));
        }
    }
    cmd.extend(["-i".into(), source.to_string(), "-an".into()]);
    cmd.extend(video_args.iter().cloned());
    cmd.extend([
        "-f".into(),
        "segment".into(),
        "-segment_time".into(),
        SEGMENT_TARGET_SECS.into(),
        "-reset_timestamps".into(),
        "1".into(),
        "-segment_format".into(),
        segment_muxer.into(),
        "-segment_list".into(),
        list_path.to_string(),
        "-segment_list_type".into(),
        "csv".into(),
        pattern,
    ]);
    cmd
}

/// Single-pass frame-exact cut into one private intermediate. Unlike the
/// segmented full-file run, the `trim` filter keeps exactly the requested
/// inclusive frame range (no keyframe snapping) and the file is re-encoded.
pub fn video_trim_command_for(
    ffmpeg: &str,
    source: &str,
    video_args_with_trim: &[String],
    out_path: &str,
    video: VideoCodec,
) -> Vec<String> {
    let (muxer, _) = video.segment_format();
    let mut cmd = vec![
        ffmpeg.to_string(),
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
        "-nostats".into(),
        "-progress".into(),
        "pipe:1".into(),
        "-y".into(),
        "-i".into(),
        source.to_string(),
        "-an".into(),
    ];
    cmd.extend(video_args_with_trim.iter().cloned());
    cmd.extend(["-f".into(), muxer.into(), out_path.to_string()]);
    cmd
}

/// Original AV1→MP4 intermediate segments, pinned by the 1.0.4 tests.
pub fn video_run_command(
    ffmpeg: &str,
    source: &str,
    video_args: &[String],
    start: Option<f64>,
    run_dir: &str,
    list_path: &str,
) -> Vec<String> {
    video_run_command_for(ffmpeg, source, video_args, start, run_dir, list_path, VideoCodec::Av1)
}

/// Lossless final assembly: concatenate the independently closed video parts
/// (stream copy, no second encode), copy the single prepared audio track when
/// the source has one, and mux into the template's container. Only MP4/MOV
/// take `+faststart`; MKV and WebM use their own muxers without those flags.
/// The work file is published under the final extension only after this exits
/// successfully. Video-only sources have no audio input to map.
pub fn finalize_command_for(
    ffmpeg: &str,
    concat_list: &str,
    audio_path: Option<&str>,
    work_path: &str,
    container: Container,
) -> Vec<String> {
    finalize_command_with_subtitles(ffmpeg, concat_list, audio_path, &[], work_path, container)
}

/// Final assembly with optional external text subtitle tracks. The video and
/// private audio inputs are stream-copied; only the subtitle codec may be
/// converted to the target container's text format. P0 always soft-embeds.
pub fn finalize_command_with_subtitles(
    ffmpeg: &str,
    concat_list: &str,
    audio_path: Option<&str>,
    subtitles: &[String],
    work_path: &str,
    container: Container,
) -> Vec<String> {
    let mut cmd = vec![
        ffmpeg.to_string(),
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
        "-nostats".into(),
        "-y".into(),
        "-f".into(),
        "concat".into(),
        "-safe".into(),
        "0".into(),
        "-i".into(),
        concat_list.to_string(),
    ];
    if let Some(audio) = audio_path {
        cmd.extend(["-i".into(), audio.to_string()]);
    }
    for sub in subtitles {
        cmd.extend(["-i".into(), sub.clone()]);
    }
    cmd.extend(["-map".into(), "0:v:0".into()]);
    if audio_path.is_some() {
        cmd.extend(["-map".into(), "1:a:0".into()]);
    }
    let sub_base = if audio_path.is_some() { 2 } else { 1 };
    for j in 0..subtitles.len() {
        cmd.extend(["-map".into(), format!("{}:s:0", sub_base + j)]);
    }
    cmd.extend(["-c".into(), "copy".into()]);
    if !subtitles.is_empty() {
        cmd.extend(subtitle_codec_args(container));
        cmd.extend(["-disposition:s:0".into(), "default".into()]);
    }
    if container.faststart() {
        cmd.extend(["-movflags".into(), "+faststart".into()]);
    }
    cmd.extend(["-f".into(), container.muxer().into(), work_path.to_string()]);
    cmd
}

/// Standalone audio export (audio-only, or the sidecar of Separate).
/// Pure demux fast path: when the source soundtrack is already in the chosen
/// format's codec and no trim or loudness filter is requested, the compressed
/// packets are stream-copied — no decode, no generation loss. Any processing
/// (or a codec mismatch) uses the format's real encoder.
pub fn audio_export_command(
    ffmpeg: &str,
    source: &str,
    format: AudioFormat,
    quality: Quality,
    start_sec: Option<f64>,
    duration_sec: Option<f64>,
    loudnorm: bool,
    source_audio_codec: Option<&str>,
    source_sample_rate: Option<u32>,
    out_path: &str,
) -> Vec<String> {
    audio_export_command_with(ffmpeg, source, format, start_sec, duration_sec, loudnorm, source_audio_codec, source_sample_rate, out_path, || {
        format.encoder_args(quality)
    })
}

/// Audio-only extraction. There is no quality picker for this task: matching
/// codecs are still copied packet-for-packet; any unavoidable transcode uses
/// [`AudioFormat::source_preserving_encoder_args`] driven by the probed source
/// bitrate instead of the video quality tier.
#[allow(clippy::too_many_arguments)]
pub fn audio_export_preserving_command(
    ffmpeg: &str,
    source: &str,
    format: AudioFormat,
    start_sec: Option<f64>,
    duration_sec: Option<f64>,
    loudnorm: bool,
    source_audio_codec: Option<&str>,
    source_sample_rate: Option<u32>,
    source_bit_rate_kbps: Option<u32>,
    out_path: &str,
) -> Vec<String> {
    audio_export_command_with(ffmpeg, source, format, start_sec, duration_sec, loudnorm, source_audio_codec, source_sample_rate, out_path, || {
        format.source_preserving_encoder_args(source_bit_rate_kbps)
    })
}

#[allow(clippy::too_many_arguments)]
fn audio_export_command_with(
    ffmpeg: &str,
    source: &str,
    format: AudioFormat,
    start_sec: Option<f64>,
    duration_sec: Option<f64>,
    loudnorm: bool,
    source_audio_codec: Option<&str>,
    source_sample_rate: Option<u32>,
    out_path: &str,
    lossy_args: impl FnOnce() -> Vec<String>,
) -> Vec<String> {
    let mut cmd = vec![
        ffmpeg.to_string(),
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
        "-nostats".into(),
        "-progress".into(),
        "pipe:1".into(),
        "-y".into(),
    ];
    cmd.extend(["-i".into(), source.to_string(), "-vn".into(), "-map".into(), "0:a:0".into()]);
    let copy_only = start_sec.is_none() && duration_sec.is_none() && !loudnorm && format.can_copy_source(source_audio_codec);
    if copy_only {
        cmd.extend(["-c:a".into(), "copy".into()]);
    } else {
        if let Some(filter) = audio_filter_with_rate(start_sec, duration_sec, loudnorm, source_sample_rate) {
            cmd.extend(["-af".into(), filter]);
        }
        cmd.extend(lossy_args());
    }
    cmd.extend(["-f".into(), format.muxer().into(), out_path.to_string()]);
    cmd
}

/// Whole-file lossless remux: every default video/audio stream is copied as
/// is into the target container. Never used with trim or loudness processing.
pub fn remux_command(
    ffmpeg: &str,
    source: &str,
    subtitles: &[String],
    removed_subtitles: &[usize],
    work_path: &str,
    container: Container,
) -> Vec<String> {
    let mut cmd = vec![
        ffmpeg.to_string(),
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
        "-nostats".into(),
        "-progress".into(),
        "pipe:1".into(),
        "-y".into(),
        "-i".into(),
        source.to_string(),
    ];
    for sub in subtitles {
        cmd.extend(["-i".into(), sub.clone()]);
    }
    // Keep every video, audio and subtitle stream already in the source;
    // silently dropping extra soundtracks or subtitles is content loss even
    // though the picture was copied. MKV font attachments travel with ASS.
    cmd.extend([
        "-map".into(), "0:v?".into(), "-map".into(), "0:a?".into(), "-map".into(), "0:s?".into(),
    ]);
    if matches!(container, Container::Mkv) {
        cmd.extend(["-map".into(), "0:t?".into()]);
    }
    // Negative maps subtract only the explicitly removed embedded tracks from
    // the source input. Audio, video, attachments, other subtitle tracks and
    // externally added subtitle inputs keep their normal mapping.
    let mut removed: Vec<usize> = removed_subtitles.to_vec();
    removed.sort_unstable();
    removed.dedup();
    for ordinal in removed {
        cmd.extend(["-map".into(), format!("-0:s:{ordinal}")]);
    }
    for j in 0..subtitles.len() {
        cmd.extend(["-map".into(), format!("{}:s:0", 1 + j)]);
    }
    cmd.extend(["-c".into(), "copy".into(), "-map_metadata".into(), "0".into(), "-map_chapters".into(), "0".into()]);
    // Text subtitle streams may need a container-specific codec; video and
    // audio are always stream-copied, and bitmap subtitles fail loudly if the
    // destination cannot carry them rather than disappearing.
    cmd.extend(subtitle_codec_args(container));
    if container.faststart() {
        cmd.extend(["-movflags".into(), "+faststart".into()]);
    }
    cmd.extend(["-f".into(), container.muxer().into(), work_path.to_string()]);
    cmd
}

/// Fast picture path for Separate: copy the source's first video stream packet
/// for packet, mux it with the already prepared/encoded template audio track
/// and any external subtitles. No video encoder is opened. Audio is stream-
/// copied from its private intermediate because it was encoded in its own
/// tracked pass; only text subtitles may be converted to a compatible codec.
/// The target container is the selected template's container; if it cannot
/// carry the source video codec FFmpeg fails loudly and nothing is published.
pub fn copy_video_mux_command(
    ffmpeg: &str,
    source: &str,
    audio_path: &str,
    subtitles: &[String],
    work_path: &str,
    container: Container,
) -> Vec<String> {
    let mut cmd = vec![
        ffmpeg.to_string(),
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
        "-nostats".into(),
        "-progress".into(),
        "pipe:1".into(),
        "-y".into(),
        "-i".into(),
        source.to_string(),
        "-i".into(),
        audio_path.to_string(),
    ];
    for sub in subtitles {
        cmd.extend(["-i".into(), sub.clone()]);
    }
    cmd.extend(["-map".into(), "0:v:0".into(), "-map".into(), "1:a:0".into()]);
    for j in 0..subtitles.len() {
        cmd.extend(["-map".into(), format!("{}:s:0", 2 + j)]);
    }
    cmd.extend(["-c:v".into(), "copy".into(), "-c:a".into(), "copy".into()]);
    if !subtitles.is_empty() {
        cmd.extend(subtitle_codec_args(container));
        cmd.extend(["-disposition:s:0".into(), "default".into()]);
    }
    if container.faststart() {
        cmd.extend(["-movflags".into(), "+faststart".into()]);
    }
    cmd.extend(["-f".into(), container.muxer().into(), work_path.to_string()]);
    cmd
}

/// Original AV1+AAC→MP4 final assembly, pinned by the 1.0.4 tests.
pub fn finalize_command(ffmpeg: &str, concat_list: &str, audio_path: Option<&str>, work_path: &str) -> Vec<String> {
    finalize_command_for(ffmpeg, concat_list, audio_path, work_path, Container::Mp4)
}

/// Parse ffmpeg segment muxer CSV rows: `name,start_seconds,end_seconds`.
/// Malformed or non-finite rows are ignored; the worker still checks the file
/// on disk and takes only a contiguous non-empty prefix for final assembly.
pub fn parse_segment_list(text: &str) -> Vec<(String, f64, f64)> {
    let mut rows = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let parts: Vec<&str> = line.split(',').collect();
        if parts.len() < 3 {
            continue;
        }
        let name = parts[0].trim().trim_matches('"');
        if name.is_empty() || name.contains(['/', '\\']) {
            continue;
        }
        let Ok(start) = parts[1].trim().parse::<f64>() else { continue };
        let Ok(end) = parts[parts.len() - 1].trim().parse::<f64>() else { continue };
        if start.is_finite() && end.is_finite() && start >= 0.0 && end >= start {
            rows.push((name.to_string(), start, end));
        }
    }
    rows
}

/// What FFmpeg's input scan tells us about a source before encoding starts.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MediaInfo {
    /// Container length in seconds, when the Duration banner is present.
    pub duration: Option<f64>,
    /// Number of audio streams announced in the input banner. Zero means the
    /// source is confirmed video-only (or not yet identified); an unreadable
    /// banner is represented by `probe_media` returning None.
    pub audio_streams: usize,
    /// FFmpeg decoder name of the first audio stream (`aac`, `mp3`, `flac`,
    /// `opus`, `pcm_s16le`, …). Used only to decide whether a pure audio
    /// demux can stream-copy into the requested standalone format.
    pub audio_codec: Option<String>,
    /// Sample rate announced for the first audio stream (`48000 Hz`). Used
    /// only to undo loudnorm's internal upsampling before encoding.
    pub audio_sample_rate: Option<u32>,
    /// Nominal bitrate announced for the first audio stream, in kbps. Audio
    /// extraction uses it to choose a source-preserving transcode bitrate;
    /// it is never treated as a duration or progress measurement.
    pub audio_bit_rate_kbps: Option<u32>,
}

/// Parse the banner printed by `ffmpeg -hide_banner -i <source>`. Stream lines
/// look like `Stream #0:1[0x2](und): Audio: aac ...`; attached cover art is a
/// Video stream and does not count as audio.
pub fn parse_media_banner(lines: impl IntoIterator<Item = String>) -> MediaInfo {
    let mut info = MediaInfo::default();
    for line in lines {
        if info.duration.is_none() && line.contains("Duration:") {
            info.duration = parse_duration(&line);
        }
        let trimmed = line.trim_start();
        if trimmed.starts_with("Stream #") && trimmed.contains(": Audio:") {
            info.audio_streams += 1;
            if info.audio_codec.is_none() {
                if let Some((_, right)) = trimmed.split_once(": Audio:") {
                    let codec = right.trim().split(|c: char| c.is_whitespace() || c == ',').next().unwrap_or("");
                    if !codec.is_empty() {
                        info.audio_codec = Some(codec.to_string());
                    }
                    let tokens: Vec<&str> = right.split(|c: char| c.is_whitespace() || c == ',').filter(|t| !t.is_empty()).collect();
                    for pair in tokens.windows(2) {
                        if pair[1] == "Hz" && info.audio_sample_rate.is_none() {
                            if let Ok(rate) = pair[0].parse::<u32>() {
                                if (8_000..=384_000).contains(&rate) {
                                    info.audio_sample_rate = Some(rate);
                                }
                            }
                        } else if pair[1] == "kb/s" && info.audio_bit_rate_kbps.is_none() {
                            // A VBR/unknown banner has no numeric token here;
                            // leave it None for the protected fallback.
                            if let Ok(kbps) = pair[0].replace(',', "").parse::<u32>() {
                                if kbps > 0 {
                                    info.audio_bit_rate_kbps = Some(kbps);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    info
}

/// Read duration and audio-stream presence in one short no-output input scan.
/// The encode runs at `-loglevel error`, which suppresses the banner, so this
/// separate call is needed. Returns None only when FFmpeg could not be started.
pub fn probe_media(ffmpeg: &str, source: &str) -> Option<MediaInfo> {
    let mut cmd = command_with_no_window(ffmpeg);
    cmd.args(["-hide_banner", "-i", source]);
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
    let mut child = cmd.spawn().ok()?;
    let mut lines = Vec::new();
    if let Some(stderr) = child.stderr.take() {
        lines = BufReader::new(stderr).lines().map_while(Result::ok).collect();
    }
    let _ = child.wait();
    Some(parse_media_banner(lines))
}

/// Length of the media in seconds, from ffmpeg's own input info. Returns None
/// when it cannot be read.
pub fn probe_duration(ffmpeg: &str, source: &str) -> Option<f64> {
    probe_media(ffmpeg, source).and_then(|info| info.duration)
}

/// Decode the first video stream to the null muxer and return the number of
/// frames FFmpeg actually decoded. Container durations and muxer timestamps can
/// be rounded or simply wrong at segment boundaries; this is the frame-level
/// truth used before an output may be published.
pub fn count_video_frames(ffmpeg: &str, path: &str) -> Result<u64, String> {
    let mut cmd = command_with_no_window(ffmpeg);
    cmd.args([
        "-hide_banner",
        "-loglevel",
        "error",
        "-nostats",
        "-progress",
        "pipe:1",
        "-i",
        path,
        "-map",
        "0:v:0",
        "-an",
        "-f",
        "null",
        "-",
    ]);
    let out = cmd.output().map_err(|e| format!("cannot start frame check for {path}: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(format!("frame check could not decode {path}: {}", err.trim()));
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    let mut frames = None;
    for line in stdout.lines() {
        if let Some(v) = line.trim().strip_prefix("frame=") {
            if let Ok(n) = v.trim().parse::<u64>() {
                frames = Some(n);
            }
        }
    }
    frames.ok_or_else(|| format!("frame check produced no frame count for {path}"))
}

/// Decode the first audio stream through the `astats` filter and return the
/// number of PCM samples per channel it actually produced. Used together with
/// [`count_video_frames`] so a finished file must carry the complete picture
/// and the complete soundtrack before it can be published.
pub fn count_audio_samples(ffmpeg: &str, path: &str) -> Result<u64, String> {
    count_audio_samples_stream(ffmpeg, path, 0)
}

/// Same decoded-sample count for a specific audio stream, used when a lossless
/// remux carries multiple soundtracks and each one must survive intact.
pub fn count_audio_samples_stream(ffmpeg: &str, path: &str, stream_index: usize) -> Result<u64, String> {
    let mut cmd = command_with_no_window(ffmpeg);
    cmd.args([
        "-hide_banner",
        "-nostats",
        "-loglevel",
        "info",
        "-i",
        path,
        "-map",
        &format!("0:a:{stream_index}"),
        "-vn",
        "-af",
        "astats=metadata=0:reset=0",
        "-f",
        "null",
        "-",
    ]);
    let out = cmd.output().map_err(|e| format!("cannot start audio check for {path}: {e}"))?;
    let log = String::from_utf8_lossy(&out.stderr);
    if !out.status.success() {
        return Err(format!("audio check could not decode {path}: {}", log.lines().last().unwrap_or("").trim()));
    }
    let mut samples = None;
    for line in log.lines() {
        let line = line.trim();
        if line.contains("Number of samples:") {
            if let Some((_, value)) = line.rsplit_once("Number of samples:") {
                if let Ok(n) = value.trim().parse::<u64>() {
                    samples = Some(n);
                }
            }
        }
    }
    samples.ok_or_else(|| format!("audio check produced no sample count for {path}"))
}

#[cfg(test)]
mod tests {
    use super::{audio_command_processed_reporting, copy_video_mux_command, parse_media_banner, MediaInfo};
    use crate::formats::{AudioCodec, Container, Quality};

    const VIDEO_ONLY: &str = "\
Input #0, mov,mp4,m4a,3gp,3g2,mj2, from 'remix.mp4':
  Duration: 00:00:05.04, start: 0.000000, bitrate: 616 kb/s
  Stream #0:0[0x1](und): Video: h264 (High) (avc1 / 0x31637661), yuv420p(progressive), 576x768, 612 kb/s, 24 fps, 24 tbr, 12288 tbn (default)
      handler_name    : VideoHandler
At least one output file must be specified
";
    const VIDEO_AND_AUDIO: &str = "\
Input #0, mov,mp4,m4a,3gp,3g2,mj2, from 'clip.mp4':
  Metadata:
    major_brand     : isom
  Duration: 00:00:24.00, start: 0.000000, bitrate: 320 kb/s
  Stream #0:0[0x1](und): Video: h264 (High), yuv420p(progressive), 320x180, 30 fps
  Stream #0:1[0x2](und): Audio: aac (LC) (mp4a / 0x6134706D), 48000 Hz, mono, fltp, 128 kb/s (default)
";

    #[test]
    fn video_only_banner_has_duration_but_no_audio_stream() {
        assert_eq!(
            parse_media_banner(VIDEO_ONLY.lines().map(str::to_string)),
            MediaInfo { duration: Some(5.04), audio_streams: 0, ..Default::default() }
        );
    }

    #[test]
    fn audio_streams_are_counted_and_duration_is_preserved() {
        let info = parse_media_banner(VIDEO_AND_AUDIO.lines().map(str::to_string));
        assert_eq!(
            info,
            MediaInfo {
                duration: Some(24.0),
                audio_streams: 1,
                audio_codec: Some("aac".into()),
                audio_sample_rate: Some(48000),
                audio_bit_rate_kbps: Some(128),
            }
        );
        let two_tracks = "  Stream #0:1: Audio: aac, 48000 Hz, stereo, fltp, 192 kb/s\n  Stream #0:2: Audio: opus, 48000 Hz, stereo, flt, 96 kb/s\n  Stream #0:3: Subtitle: mov_text";
        let both = parse_media_banner(two_tracks.lines().map(str::to_string));
        assert_eq!(both.audio_streams, 2);
        assert_eq!(both.audio_bit_rate_kbps, Some(192), "the first audio stream is the extraction source");
    }

    #[test]
    fn missing_or_non_numeric_audio_bitrate_stays_unknown() {
        for line in [
            "  Stream #0:1: Audio: opus, 48000 Hz, stereo, flt, N/A",
            "  Stream #0:1: Audio: aac, 48000 Hz, stereo, fltp",
        ] {
            let info = parse_media_banner([line.to_string()]);
            assert_eq!(info.audio_codec.as_deref(), Some(if line.contains("opus") { "opus" } else { "aac" }));
            assert_eq!(info.audio_bit_rate_kbps, None, "{line}");
        }
    }

    #[test]
    fn copy_video_mux_copies_picture_and_prepared_audio_without_a_video_encoder() {
        let cmd = copy_video_mux_command(
            "ffmpeg.exe",
            r"C:\in\source.mkv",
            r"E:\work\audio.m4a",
            &[r"C:\in\a.srt".into(), r"C:\in\b.ass".into()],
            r"E:\work\deliver.mp4.part",
            Container::Mp4,
        );
        let pair = |a: &str, b: &str| cmd.windows(2).any(|w| w[0] == a && w[1] == b);
        assert_eq!(&cmd[..2], ["ffmpeg.exe", "-hide_banner"]);
        assert!(pair("-progress", "pipe:1"));
        assert!(pair("-i", r"C:\in\source.mkv"));
        assert!(pair("-i", r"E:\work\audio.m4a"));
        assert!(pair("-map", "0:v:0") && pair("-map", "1:a:0"));
        assert!(pair("-map", "2:s:0") && pair("-map", "3:s:0"));
        assert!(pair("-c:v", "copy"), "picture is copied packet-for-packet");
        assert!(pair("-c:a", "copy"), "prepared audio is muxed losslessly");
        assert!(pair("-c:s", "mov_text"));
        assert!(pair("-movflags", "+faststart"));
        assert!(pair("-f", "mp4"));
        assert_eq!(cmd.last().unwrap(), r"E:\work\deliver.mp4.part");
        for forbidden in ["libx264", "libx265", "h264_nvenc", "hevc_nvenc", "libsvtav1", "libopus", "libmp3lame", "-crf", "-b:v", "-vf"] {
            assert!(!cmd.iter().any(|a| a == forbidden), "copy mux must not configure an encoder: {forbidden} in {cmd:?}");
        }

        // MKV keeps its own muxer and copies plain-text subtitles unchanged.
        let mkv = copy_video_mux_command("ffmpeg.exe", "src", "audio", &["sub.srt".into()], "out.mkv.part", Container::Mkv);
        assert!(mkv.windows(2).any(|w| w[0] == "-f" && w[1] == "matroska"));
        assert!(mkv.windows(2).any(|w| w[0] == "-c:s" && w[1] == "copy"));
        assert!(!mkv.iter().any(|a| a == "+faststart" || a == "-movflags"));
    }

    #[test]
    fn reporting_audio_pass_adds_progress_without_changing_the_pinned_legacy_command() {
        let report = audio_command_processed_reporting(
            "ffmpeg.exe",
            r"C:\in\ep.mkv",
            AudioCodec::Aac,
            Quality::Medium,
            None,
            None,
            false,
            None,
            r"E:\work\audio.m4a",
        );
        assert_eq!(report.windows(2).filter(|w| w[0] == "-progress" && w[1] == "pipe:1").count(), 1);
        assert!(report.windows(2).any(|w| w[0] == "-b:a" && w[1] == "128k"));
        assert_eq!(report.iter().filter(|a| *a == "-progress").count(), 1);
        assert_eq!(report.last().unwrap(), r"E:\work\audio.m4a");
        let legacy = super::audio_command_processed(
            "ffmpeg.exe",
            r"C:\in\ep.mkv",
            AudioCodec::Aac,
            Quality::Medium,
            None,
            None,
            false,
            None,
            r"E:\work\audio.m4a",
        );
        assert!(!legacy.iter().any(|a| a == "-progress"), "the legacy pinned helper stays unchanged");
    }
}