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

/// Same-codec fidelity pass: move the source's first audio stream packet for
/// packet into the private intermediate the final mux already expects. Used
/// when the template's audio codec equals the source codec and no trim or
/// loudness processing changes the samples, so an AAC→AAC or Opus→Opus export
/// avoids a second lossy generation.
pub fn audio_copy_command(ffmpeg: &str, source: &str, codec: AudioCodec, audio_path: &str) -> Vec<String> {
    let mut cmd = vec![ffmpeg.to_string(), "-hide_banner".into(), "-loglevel".into(), "error".into(), "-nostats".into(), "-progress".into(), "pipe:1".into(), "-y".into()];
    cmd.extend([
        "-i".into(), source.to_string(), "-vn".into(), "-map".into(), "0:a:0".into(),
        "-c:a".into(), "copy".into(), "-f".into(), codec.work_muxer().into(), audio_path.to_string(),
    ]);
    cmd
}

/// Raw material for the colour-fidelity checks: what the source advertises
/// and what the finished deliverable actually carries.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VideoColorInfo {
    /// Decoded frame format shown by `showinfo` (`yuv420p10le`, `yuv420p`, …).
    pub pix_fmt: Option<String>,
    pub range: Option<String>,
    pub space: Option<String>,
    pub primaries: Option<String>,
    pub transfer: Option<String>,
    /// HDR10 static metadata lines, verbatim and whitespace-normalised.
    pub mastering: Option<String>,
    pub content_light: Option<String>,
    /// First frame carried SMPTE ST 2094-40 (HDR10+) dynamic metadata.
    /// Informational: the automatic SDR transform ignores it and maps the
    /// HDR10-compatible base layer; the QC gate also requires it to be absent
    /// from an SDR deliverable.
    pub hdr10_plus: bool,
    /// Dolby Vision configuration record, parsed from FFmpeg's stream side
    /// data (`profile: 8, compatibility id: 1`). Profile 5 is untagged IPT and
    /// must never be fed to a plain PQ converter.
    pub dovi_profile: Option<u32>,
    pub dovi_compat_id: Option<u32>,
}

impl VideoColorInfo {
    pub fn is_empty(&self) -> bool {
        self.pix_fmt.is_none()
            && self.range.is_none()
            && self.space.is_none()
            && self.primaries.is_none()
            && self.transfer.is_none()
            && self.mastering.is_none()
            && self.content_light.is_none()
            && !self.hdr10_plus
            && self.dovi_profile.is_none()
            && self.dovi_compat_id.is_none()
    }

    /// High dynamic range transfer functions this app can recognise.
    pub fn is_hdr(&self) -> bool {
        matches!(self.transfer.as_deref(), Some("smpte2084" | "arib-std-b67" | "smpte428"))
    }
}

fn known_color_value(value: &str) -> Option<String> {
    let v = value.trim().trim_end_matches(',').to_ascii_lowercase();
    if v.is_empty() || matches!(v.as_str(), "unknown" | "unspecified" | "reserved" | "n/a") {
        None
    } else {
        Some(v)
    }
}

fn labelled_u32(line: &str, label: &str) -> Option<u32> {
    let rest = &line[line.find(label)? + label.len()..];
    let rest = rest.trim_start();
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    (!digits.is_empty()).then(|| digits.parse().ok()).flatten()
}

/// Parse the stderr of `ffmpeg -i <file> -vf showinfo -frames:v 1 -f null -`.
/// Only the first decoded frame is inspected; its frame properties are the
/// decoded truth, not container guesses.
pub fn parse_showinfo_color(lines: impl IntoIterator<Item = String>) -> VideoColorInfo {
    let mut info = VideoColorInfo::default();
    for raw in lines {
        let line = raw.trim();
        if line.contains("Parsed_showinfo") && info.pix_fmt.is_none() && line.contains(" fmt:") {
            for token in line.split_whitespace() {
                if let Some(v) = token.strip_prefix("fmt:") {
                    if !v.is_empty() {
                        info.pix_fmt = Some(v.to_string());
                    }
                    break;
                }
            }
        } else if let Some((_, value)) = line.split_once("side data - Mastering display metadata:") {
            if info.mastering.is_none() {
                info.mastering = Some(value.split_whitespace().collect::<Vec<_>>().join(" "));
            }
        } else if let Some((_, value)) = line.split_once("side data - Content light level metadata:") {
            if info.content_light.is_none() {
                info.content_light = Some(value.trim().to_string());
            }
        } else if line.contains("side data - HDR Dynamic Metadata SMPTE2094-40") || line.contains("(HDR10+)") {
            info.hdr10_plus = true;
        } else if line.contains("DOVI configuration record:") {
            if info.dovi_profile.is_none() {
                info.dovi_profile = labelled_u32(line, "profile:");
            }
            if info.dovi_compat_id.is_none() {
                info.dovi_compat_id = labelled_u32(line, "compatibility id:");
            }
        } else if let Some(position) = line.find("color_range:") {
            // e.g. `color_range:tv color_space:bt2020nc color_primaries:bt2020 color_trc:smpte2084`
            let tail = &line[position..];
            for token in tail.split_whitespace() {
                if let Some((key, value)) = token.split_once(':') {
                    let value = known_color_value(value);
                    match key {
                        "color_range" => info.range = value,
                        "color_space" => info.space = value,
                        "color_primaries" => info.primaries = value,
                        "color_trc" if info.transfer.is_none() => info.transfer = value,
                        _ => {}
                    }
                }
            }
        }
    }
    info
}

/// One-frame colour probe. Returns `None` only when FFmpeg could not be
/// launched or produced no recognisable frame information.
pub fn probe_video_color(ffmpeg: &str, path: &str) -> Option<VideoColorInfo> {
    let mut cmd = command_with_no_window(ffmpeg);
    cmd.args(["-hide_banner", "-nostats", "-loglevel", "info", "-i", path, "-map", "0:v:0", "-vf", "showinfo", "-frames:v", "1", "-f", "null", "-"]);
    let out = cmd.output().ok()?;
    let text = String::from_utf8_lossy(&out.stderr);
    let info = parse_showinfo_color(text.lines().map(str::to_string));
    if info.is_empty() { None } else { Some(info) }
}

/// Decoded-frame bit depth of common FFmpeg pixel format names. Returns None
/// for names outside the recognised families rather than guessing.
pub fn pixel_format_bit_depth(pix_fmt: &str) -> Option<u32> {
    let p = pix_fmt.to_ascii_lowercase();
    // Semi-planar hardware-friendly layouts whose digits are not bit depth.
    for (name, depth) in [("nv12", 8), ("nv21", 8), ("nv16", 8), ("nv24", 8), ("nv42", 8), ("p010le", 10), ("p010be", 10), ("p016le", 16), ("p016be", 16), ("p210le", 10), ("p410le", 10)] {
        if p == name {
            return Some(depth);
        }
    }
    // Packed RGB names: rgb24/bgr24 are 8 bits per component; 48/64 are 16.
    for (name, depth) in [("rgb24", 8), ("bgr24", 8), ("rgb0", 8), ("bgr0", 8), ("rgb48le", 16), ("rgb48be", 16), ("rgba64le", 16), ("rgba64be", 16), ("argb", 8), ("rgba", 8), ("abgr", 8), ("bgra", 8), ("x2rgb10le", 10), ("x2rgb10be", 10), ("x2bgr10le", 10), ("x2bgr10be", 10)] {
        if p == name {
            return Some(depth);
        }
    }
    if p.starts_with("nv20") || p.starts_with("nv30") {
        return Some(10);
    }
    // Planar YUV/GBR names: yuv420p = 8-bit; yuv420p10le = 10-bit; gray12le = 12-bit.
    let bytes = p.as_bytes();
    let mut runs: Vec<&str> = Vec::new();
    let mut start = None;
    for (i, b) in bytes.iter().enumerate() {
        if b.is_ascii_digit() {
            start.get_or_insert(i);
        } else if let Some(s) = start.take() {
            runs.push(&p[s..i]);
        }
    }
    if let Some(s) = start {
        runs.push(&p[s..]);
    }
    if p.starts_with("yuv") || p.starts_with("yuva") || p.starts_with("gbr") || p.starts_with("gray") || p.starts_with("ya") {
        return match runs.as_slice() {
            [] => Some(8),
            ["420"] | ["422"] | ["444"] | ["440"] | ["411"] | ["410"] => Some(8),
            _ => runs.last().and_then(|s| s.parse::<u32>().ok()),
        };
    }
    None
}

/// Output options that state the source's known colour properties explicitly
/// instead of relying on FFmpeg's implicit frame-property forwarding.
pub fn color_tag_args(info: &VideoColorInfo) -> Vec<String> {
    let mut args = Vec::new();
    if let Some(range) = &info.range {
        args.extend(["-color_range".into(), range.clone()]);
    }
    if let Some(space) = &info.space {
        args.extend(["-colorspace".into(), space.clone()]);
    }
    if let Some(primaries) = &info.primaries {
        args.extend(["-color_primaries".into(), primaries.clone()]);
    }
    if let Some(transfer) = &info.transfer {
        args.extend(["-color_trc".into(), transfer.clone()]);
    }
    args
}

/// Compare what the source declared with what the deliverable actually
/// carries. An empty vector means every known source property survived. HDR
/// transfers additionally require a real 10-bit-or-deeper output picture: an
/// 8-bit stream labelled PQ/HLG is mislabelled HDR, not preservation.
pub fn color_fidelity_issues(source: &VideoColorInfo, output: &VideoColorInfo) -> Vec<String> {
    let mut issues = Vec::new();
    let fields: [(&str, &Option<String>, &Option<String>); 5] = [
        ("color_range", &source.range, &output.range),
        ("colorspace", &source.space, &output.space),
        ("color_primaries", &source.primaries, &output.primaries),
        ("color_transfer", &source.transfer, &output.transfer),
        ("mastering_display", &source.mastering, &output.mastering),
    ];
    for (label, want, got) in fields {
        if let Some(want) = want {
            if got.as_deref() != Some(want.as_str()) {
                issues.push(format!("{label} {} → {}", want, got.as_deref().unwrap_or("missing")));
            }
        }
    }
    if let Some(want) = &source.content_light {
        if output.content_light.as_deref() != Some(want.as_str()) {
            issues.push(format!("content_light {} → {}", want, output.content_light.as_deref().unwrap_or("missing")));
        }
    }
    if source.is_hdr() {
        let pix = output.pix_fmt.as_deref().unwrap_or("unknown");
        match pixel_format_bit_depth(pix) {
            Some(depth) if depth >= 10 => {}
            Some(depth) => issues.push(format!("HDR picture reduced to {depth}-bit output pixel format {pix}")),
            None => issues.push(format!("cannot confirm HDR output bit depth for pixel format {pix}")),
        }
    }
    issues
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
    finalize_command_with_provenance(ffmpeg, concat_list, audio_path, subtitles, work_path, container, None, false)
}

/// Final assembly that also carries the whole-file global metadata and, when
/// `keep_chapters` is true, the chapter list from the original source. The
/// picture and audio come from the private encoded intermediates; the source
/// input exists only as the metadata/chapter donor and none of its streams are
/// mapped into the deliverable. `keep_chapters` is false for trimmed outputs,
/// whose timeline no longer matches the source chapter timestamps.
pub fn finalize_command_with_provenance(
    ffmpeg: &str,
    concat_list: &str,
    audio_path: Option<&str>,
    subtitles: &[String],
    work_path: &str,
    container: Container,
    metadata_source: Option<&str>,
    keep_chapters: bool,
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
    let metadata_index = metadata_source.map(|source| {
        cmd.extend(["-i".into(), source.to_string()]);
        1 + usize::from(audio_path.is_some()) + subtitles.len()
    });
    cmd.extend(["-map".into(), "0:v:0".into()]);
    if audio_path.is_some() {
        cmd.extend(["-map".into(), "1:a:0".into()]);
    }
    let sub_base = if audio_path.is_some() { 2 } else { 1 };
    for j in 0..subtitles.len() {
        cmd.extend(["-map".into(), format!("{}:s:0", sub_base + j)]);
    }
    cmd.extend(["-c".into(), "copy".into()]);
    if let Some(index) = metadata_index {
        cmd.extend(["-map_metadata".into(), index.to_string()]);
        cmd.extend(["-map_chapters".into(), if keep_chapters { index.to_string() } else { "-1".into() }]);
    }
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
    cmd.extend([
        "-c:v".into(), "copy".into(), "-c:a".into(), "copy".into(),
        // The source is input 0: keep its global tags and chapters instead of
        // letting the private audio/subtitle inputs become the metadata donor.
        "-map_metadata".into(), "0".into(), "-map_chapters".into(), "0".into(),
    ]);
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
    /// Nominal frame rate announced for the first video stream (`25 fps` in
    /// the banner). Used only to choose a common merge frame rate; not a
    /// frame-exact measurement for variable-frame-rate material.
    pub fps: Option<f64>,
    /// Coded dimensions of the first video stream, when the banner shows them.
    /// Merge uses them, after display rotation and SAR, to choose its canvas.
    pub width: Option<u32>,
    pub height: Option<u32>,
    /// Counter-clockwise display-matrix rotation reported by FFmpeg's input
    /// scan (for example `-90.0`). FFmpeg's default autorotate turns the
    /// decoded frames upright before they enter a filtergraph, so merge uses
    /// this to pick the same orientation and to generate subtitle scripts for
    /// the upright raster.
    pub rotation_deg: Option<f64>,
}

impl MediaInfo {
    /// Upright picture dimensions after FFmpeg's automatic display rotation.
    /// A quarter-turn swaps coded width and height; half-turns and flips keep
    /// them. Returns None when the input scan did not expose usable video
    /// dimensions.
    pub fn display_dimensions(&self) -> Option<(u32, u32)> {
        let (w, h) = self.width.zip(self.height)?;
        if w == 0 || h == 0 {
            return None;
        }
        let quarter_turn = self
            .rotation_deg
            .filter(|deg| deg.is_finite())
            .map(|deg| {
                let normalized = ((deg % 180.0) + 180.0) % 180.0;
                (normalized - 90.0).abs() < 1.0
            })
            .unwrap_or(false);
        Some(if quarter_turn { (h, w) } else { (w, h) })
    }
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
        if info.rotation_deg.is_none() {
            // FFmpeg versions spell this side-data line as either
            // `displaymatrix: rotation of -90.00 degrees` or, as in the
            // bundled 9.x build, `Display Matrix: rotation of 90.00 degrees`.
            let lower = line.to_ascii_lowercase();
            if (lower.contains("displaymatrix") || lower.contains("display matrix")) && lower.contains("rotation of ") {
                if let Some((_, rest)) = lower.split_once("rotation of ") {
                    if let Some(deg) = rest.split_whitespace().next().and_then(|v| v.parse::<f64>().ok()).filter(|v| v.is_finite()) {
                        info.rotation_deg = Some(deg);
                    }
                }
            }
        }
        let trimmed = line.trim_start();
        if trimmed.starts_with("Stream #") && trimmed.contains(": Video:") && info.width.is_none() {
            if let Some((_, right)) = trimmed.split_once(": Video:") {
                let tokens: Vec<&str> = right.split(|c: char| c.is_whitespace() || c == ',').filter(|t| !t.is_empty()).collect();
                for pair in tokens.windows(2) {
                    if pair[1] == "fps" && info.fps.is_none() {
                        if let Ok(rate) = pair[0].parse::<f64>() {
                            if rate.is_finite() && (1.0..=240.0).contains(&rate) {
                                info.fps = Some(rate);
                            }
                        }
                    }
                }
                for token in tokens {
                    if info.width.is_some() {
                        break;
                    }
                    if let Some((w, h)) = token.split_once('x') {
                        if !w.is_empty() && !h.is_empty() && w.chars().all(|c| c.is_ascii_digit()) && h.chars().all(|c| c.is_ascii_digit()) {
                            if let (Ok(w), Ok(h)) = (w.parse::<u32>(), h.parse::<u32>()) {
                                if w > 0 && h > 0 {
                                    info.width = Some(w);
                                    info.height = Some(h);
                                }
                            }
                        }
                    }
                }
            }
        }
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
    use super::{
        audio_command_processed_reporting, audio_copy_command, color_fidelity_issues, color_tag_args,
        copy_video_mux_command, finalize_command_with_provenance, parse_media_banner, parse_showinfo_color,
        pixel_format_bit_depth, MediaInfo, VideoColorInfo,
    };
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
            MediaInfo { duration: Some(5.04), audio_streams: 0, fps: Some(24.0), width: Some(576), height: Some(768), ..Default::default() }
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
                fps: Some(30.0),
                width: Some(320),
                height: Some(180),
                rotation_deg: None,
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

    #[test]
    fn showinfo_probe_reads_colour_tags_hdr_static_metadata_and_pixel_depth() {
        let log = [
            "[Parsed_showinfo_0 @ 000001] n:   0 pts: 0 pts_time:0 duration: 512 fmt:yuv420p10le cl:left sar:1/1 s:320x180 i:P iskey:1 type:I checksum:ABC",
            "[Parsed_showinfo_0 @ 000001]   side data - Mastering display metadata: has_primaries:1 has_luminance:1 r(0.6800,0.3200) g(0.2650,0.6900) b(0.1500 0.0600) wp(0.3127, 0.3290) min_luminance=0.000100, max_luminance=1000.000000",
            "[Parsed_showinfo_0 @ 000001]   side data - Content light level metadata: MaxCLL=1000, MaxFALL=400",
            "[Parsed_showinfo_0 @ 000001] color_range:tv color_space:bt2020nc color_primaries:bt2020 color_trc:smpte2084",
        ];
        let info = parse_showinfo_color(log.map(str::to_string));
        assert_eq!(info.pix_fmt.as_deref(), Some("yuv420p10le"));
        assert_eq!(info.range.as_deref(), Some("tv"));
        assert_eq!(info.space.as_deref(), Some("bt2020nc"));
        assert_eq!(info.primaries.as_deref(), Some("bt2020"));
        assert_eq!(info.transfer.as_deref(), Some("smpte2084"));
        assert!(info.is_hdr());
        assert!(info.mastering.as_deref().unwrap().contains("max_luminance=1000.000000"));
        assert_eq!(info.content_light.as_deref(), Some("MaxCLL=1000, MaxFALL=400"));
        assert_eq!(pixel_format_bit_depth("yuv420p10le"), Some(10));
        assert_eq!(pixel_format_bit_depth("yuv420p"), Some(8));
        assert_eq!(pixel_format_bit_depth("yuv422p10le"), Some(10));
        assert_eq!(pixel_format_bit_depth("yuv444p12le"), Some(12));
        assert_eq!(pixel_format_bit_depth("nv12"), Some(8));
        assert_eq!(pixel_format_bit_depth("p010le"), Some(10));
        assert_eq!(pixel_format_bit_depth("rgb24"), Some(8));
        assert_eq!(pixel_format_bit_depth("rgb48le"), Some(16));

        // Untagged SDR sources produce no known colour values and are never HDR.
        let sdr = parse_showinfo_color(["color_range:unknown color_space:unknown color_primaries:unknown color_trc:unknown"].map(str::to_string));
        assert!(!sdr.is_hdr());
        assert_eq!(color_tag_args(&sdr), Vec::<String>::new());
        assert!(color_fidelity_issues(&sdr, &VideoColorInfo::default()).is_empty());
    }

    #[test]
    fn showinfo_probe_distinguishes_hdr10_plus_dynamic_metadata_and_dolby_vision_profiles() {
        let plus = parse_showinfo_color([
            "[Parsed_showinfo_0 @ 1] n:   0 pts: 0 fmt:yuv420p10le s:3840x2160",
            "[Parsed_showinfo_0 @ 1]   side data - HDR Dynamic Metadata SMPTE2094-40 (HDR10+): application version: 1, num_windows: 1",
            "color_range:tv color_space:bt2020nc color_primaries:bt2020 color_trc:smpte2084",
        ].map(str::to_string));
        assert!(plus.hdr10_plus && plus.dovi_profile.is_none());
        let p8 = parse_showinfo_color([
            "[Parsed_showinfo_0 @ 1] n:   0 pts: 0 fmt:yuv420p10le s:3840x2076",
            "  DOVI configuration record: version: 1.0, profile: 8, level: 6, rpu flag: 1, el flag: 0, bl flag: 1, compatibility id: 1, compression: 0",
            "color_range:tv color_space:bt2020nc color_primaries:bt2020 color_trc:smpte2084",
        ].map(str::to_string));
        assert_eq!((p8.dovi_profile, p8.dovi_compat_id), (Some(8), Some(1)));
        assert!(!p8.hdr10_plus);
        let p5 = parse_showinfo_color([
            "[Parsed_showinfo_0 @ 1] n:   0 pts: 0 fmt:yuv420p10le s:3840x1608",
            "  DOVI configuration record: version: 1.0, profile: 5, level: 6, rpu flag: 1, el flag: 0, bl flag: 1, compatibility id: 0, compression: 0",
        ].map(str::to_string));
        assert_eq!((p5.dovi_profile, p5.dovi_compat_id), (Some(5), Some(0)));
    }

    #[test]
    fn colour_fidelity_rejects_lost_tags_and_8bit_hdr_but_accepts_preserved_10bit() {
        let source = VideoColorInfo {
            pix_fmt: Some("yuv420p10le".into()),
            range: Some("tv".into()),
            space: Some("bt2020nc".into()),
            primaries: Some("bt2020".into()),
            transfer: Some("smpte2084".into()),
            mastering: Some("has_primaries:1 has_luminance:1 r(0.6800,0.3200) g(0.2650,0.6900) b(0.1500 0.0600) wp(0.3127, 0.3290) min_luminance=0.000100, max_luminance=1000.000000".into()),
            content_light: Some("MaxCLL=1000, MaxFALL=400".into()),
            hdr10_plus: false,
            dovi_profile: None,
            dovi_compat_id: None,
        };
        assert!(color_fidelity_issues(&source, &source).is_empty(), "an identical 10-bit copy is faithful");
        let args = color_tag_args(&source);
        for pair in [["-color_range", "tv"], ["-colorspace", "bt2020nc"], ["-color_primaries", "bt2020"], ["-color_trc", "smpte2084"]] {
            assert!(args.windows(2).any(|w| w[0] == pair[0] && w[1] == pair[1]), "{args:?}");
        }

        let eight_bit = VideoColorInfo { pix_fmt: Some("yuv420p".into()), ..source.clone() };
        let issues = color_fidelity_issues(&source, &eight_bit);
        assert_eq!(issues.len(), 1, "{issues:?}");
        assert!(issues[0].contains("8-bit"), "{issues:?}");
        assert!(issues[0].contains("yuv420p"), "{issues:?}");

        let lost = VideoColorInfo { range: Some("tv".into()), pix_fmt: Some("yuv420p10le".into()), ..Default::default() };
        let issues = color_fidelity_issues(&source, &lost);
        assert!(issues.iter().any(|i| i.contains("colorspace bt2020nc → missing")), "{issues:?}");
        assert!(issues.iter().any(|i| i.contains("color_primaries bt2020 → missing")), "{issues:?}");
        assert!(issues.iter().any(|i| i.contains("color_transfer smpte2084 → missing")), "{issues:?}");
        assert!(issues.iter().any(|i| i.contains("mastering_display")), "{issues:?}");
        assert!(issues.iter().any(|i| i.contains("content_light")), "{issues:?}");
        assert!(!issues.iter().any(|i| i.contains("8-bit")), "tags must be checked independently of bit depth");

        // SDR tags are checked too, but an 8-bit SDR deliverable is legitimate.
        let sdr_source = VideoColorInfo { pix_fmt: Some("yuv420p".into()), range: Some("tv".into()), space: Some("bt709".into()), primaries: Some("bt709".into()), transfer: Some("bt709".into()), ..Default::default() };
        let sdr_lost = VideoColorInfo { pix_fmt: Some("yuv420p".into()), range: Some("tv".into()), ..Default::default() };
        assert!(color_fidelity_issues(&sdr_source, &sdr_lost).iter().any(|i| i.contains("colorspace bt709")));
    }

    #[test]
    fn audio_copy_command_moves_packets_without_an_encoder() {
        let args = audio_copy_command("ffmpeg.exe", r"C:\in\ep.mp4", AudioCodec::Aac, r"E:\work\audio.m4a");
        let pair = |a: &str, b: &str| args.windows(2).any(|w| w[0] == a && w[1] == b);
        assert!(pair("-i", r"C:\in\ep.mp4"));
        assert!(pair("-map", "0:a:0"));
        assert!(pair("-c:a", "copy"));
        assert!(pair("-f", "mp4"));
        for forbidden in ["aac", "libopus", "pcm_s24le", "-b:a", "-af", "-pix_fmt"] {
            assert!(!args.iter().any(|a| a == forbidden), "copy must not configure an encoder: {args:?}");
        }
        assert_eq!(args.last().unwrap(), r"E:\work\audio.m4a");
        for (codec, muxer) in [(AudioCodec::Opus, "ogg"), (AudioCodec::PcmS24le, "wav")] {
            let a = audio_copy_command("ffmpeg.exe", "src.mkv", codec, "audio.out");
            assert!(a.windows(2).any(|w| w[0] == "-c:a" && w[1] == "copy"));
            assert!(a.windows(2).any(|w| w[0] == "-f" && w[1] == muxer), "{a:?}");
        }
    }

    #[test]
    fn provenance_final_assembly_maps_source_tags_and_chapters_from_the_extra_donor_input() {
        let args = finalize_command_with_provenance(
            "ffmpeg.exe",
            r"E:\work\v.ffconcat",
            Some(r"E:\work\audio.m4a"),
            &[r"C:\in\a.srt".into(), r"C:\in\b.ass".into()],
            r"E:\work\deliver.mp4.part",
            Container::Mp4,
            Some(r"C:\in\source.mkv"),
            true,
        );
        // Inputs: 0 concat, 1 audio, 2/3 subtitles, 4 source donor.
        let inputs: Vec<&str> = args.windows(2).filter(|w| w[0] == "-i").map(|w| w[1].as_str()).collect();
        assert_eq!(inputs, [r"E:\work\v.ffconcat", r"E:\work\audio.m4a", r"C:\in\a.srt", r"C:\in\b.ass", r"C:\in\source.mkv"]);
        assert!(args.windows(2).any(|w| w[0] == "-map_metadata" && w[1] == "4"));
        assert!(args.windows(2).any(|w| w[0] == "-map_chapters" && w[1] == "4"));
        let maps: Vec<&str> = args.windows(2).filter(|w| w[0] == "-map").map(|w| w[1].as_str()).collect();
        assert_eq!(maps, ["0:v:0", "1:a:0", "2:s:0", "3:s:0"], "the donor's streams must never be mapped");
        assert!(args.windows(2).any(|w| w[0] == "-c" && w[1] == "copy"));

        // Trimmed timeline: tags stay, misaligned chapters are explicitly not copied.
        let trimmed = finalize_command_with_provenance("ffmpeg.exe", "list", None, &[], "out.mkv.part", Container::Mkv, Some("source.mkv"), false);
        assert!(trimmed.windows(2).any(|w| w[0] == "-map_metadata" && w[1] == "1"));
        assert!(trimmed.windows(2).any(|w| w[0] == "-map_chapters" && w[1] == "-1"));
        // No metadata donor: the legacy command builders stay byte-for-byte unchanged.
        assert_eq!(super::finalize_command_with_subtitles("ffmpeg.exe", "list", None, &[], "out.part", Container::Mp4), finalize_command_with_provenance("ffmpeg.exe", "list", None, &[], "out.part", Container::Mp4, None, false));
        assert!(!super::finalize_command_with_subtitles("ffmpeg.exe", "list", None, &[], "out.part", Container::Mp4).iter().any(|a| a == "-map_metadata"));
    }

    #[test]
    fn display_rotation_reports_upright_dimensions_for_merge_and_subtitle_layout() {
        let banner = "\
Input #0, mov,mp4,m4a,3gp,3g2,mj2, from 'phone.mp4':
  Duration: 00:00:03.00, start: 0.000000, bitrate: 1200 kb/s
  Stream #0:0[0x1](und): Video: h264 (High), yuv420p(progressive), 1920x1080, 30 fps
    Side data:
      Display Matrix: rotation of -90.00 degrees
";
        let info = parse_media_banner(banner.lines().map(str::to_string));
        assert_eq!(info.rotation_deg, Some(-90.0));
        assert_eq!(info.width, Some(1920));
        assert_eq!(info.display_dimensions(), Some((1080, 1920)), "quarter turn uprights a phone portrait before merge cover-fit");
        for (deg, expected) in [(Some(90.0), (1080, 1920)), (Some(270.0), (1080, 1920)), (Some(-270.0), (1080, 1920)), (Some(180.0), (1920, 1080)), (Some(-180.0), (1920, 1080)), (Some(0.0), (1920, 1080)), (Some(-89.96), (1080, 1920)), (None, (1920, 1080))] {
            let mut probe = info.clone();
            probe.rotation_deg = deg;
            assert_eq!(probe.display_dimensions(), Some(expected), "rotation {deg:?}");
        }
    }
}