//! P0 additions: alternative output contents, frame-exact cuts, external
//! subtitles and one-switch loudness levelling. Pure data and FFmpeg argument
//! builders live here so the worker and the UI share one definition.

use crate::formats::{AudioCodec, Container, OutputTemplate, Quality, VideoCodec};
use crate::subtitle_style::SubtitleStyle;

/// What the batch produces. Batch-level, latched when the batch starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutputContent {
    FullVideo,
    AudioOnly,
    VideoOnly,
    Separate,
}

impl OutputContent {
    pub const ALL: [OutputContent; 4] = [
        OutputContent::FullVideo,
        OutputContent::AudioOnly,
        OutputContent::VideoOnly,
        OutputContent::Separate,
    ];
    pub const DEFAULT: OutputContent = OutputContent::FullVideo;
    pub fn key(self) -> &'static str {
        match self {
            OutputContent::FullVideo => "full_video",
            OutputContent::AudioOnly => "audio_only",
            OutputContent::VideoOnly => "video_only",
            OutputContent::Separate => "separate",
        }
    }
    pub fn from_key(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.key() == s)
    }
}

/// Standalone audio format used by "audio only", the separate soundtrack of
/// "separate audio/video", and as an optional replacement track later.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioFormat {
    M4a,
    Mp3,
    Flac,
    Wav,
    Opus,
}

impl AudioFormat {
    pub const ALL: [AudioFormat; 5] = [
        AudioFormat::M4a,
        AudioFormat::Mp3,
        AudioFormat::Flac,
        AudioFormat::Wav,
        AudioFormat::Opus,
    ];
    pub const DEFAULT: AudioFormat = AudioFormat::Mp3;
    pub fn key(self) -> &'static str {
        match self {
            AudioFormat::M4a => "m4a",
            AudioFormat::Mp3 => "mp3",
            AudioFormat::Flac => "flac",
            AudioFormat::Wav => "wav",
            AudioFormat::Opus => "opus",
        }
    }
    pub fn from_key(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|f| f.key() == s)
    }
    pub fn display(self) -> &'static str {
        match self {
            AudioFormat::M4a => "M4A",
            AudioFormat::Mp3 => "MP3",
            AudioFormat::Flac => "FLAC",
            AudioFormat::Wav => "WAV",
            AudioFormat::Opus => "Opus",
        }
    }
    pub fn extension(self) -> &'static str {
        match self {
            AudioFormat::M4a => ".m4a",
            AudioFormat::Mp3 => ".mp3",
            AudioFormat::Flac => ".flac",
            AudioFormat::Wav => ".wav",
            AudioFormat::Opus => ".opus",
        }
    }
    /// Muxer passed to FFmpeg's `-f`.
    pub fn muxer(self) -> &'static str {
        match self {
            AudioFormat::M4a => "mp4",
            AudioFormat::Mp3 => "mp3",
            AudioFormat::Flac => "flac",
            AudioFormat::Wav => "wav",
            AudioFormat::Opus => "opus",
        }
    }
    /// True when the source's first audio stream is already in exactly the
    /// codec this standalone format uses. Such a stream needs no lossy
    /// generation loss: with no trim and no loudness processing it can be
    /// demuxed with `-c:a copy`. WAV targets 16-bit PCM specifically, so
    /// higher-bit-depth PCM is re-encoded to the advertised format.
    pub fn can_copy_source(self, source_codec: Option<&str>) -> bool {
        let Some(codec) = source_codec else { return false };
        match self {
            AudioFormat::M4a => matches!(codec, "aac" | "alac"),
            AudioFormat::Mp3 => codec == "mp3",
            AudioFormat::Flac => codec == "flac",
            AudioFormat::Wav => codec == "pcm_s16le",
            AudioFormat::Opus => codec == "opus",
        }
    }
    pub fn encoder_args(self, quality: Quality) -> Vec<String> {
        let kbps = crate::formats::audio_kbps(quality);
        match self {
            AudioFormat::M4a => vec!["-c:a".into(), "aac".into(), "-b:a".into(), format!("{kbps}k")],
            AudioFormat::Mp3 => vec!["-c:a".into(), "libmp3lame".into(), "-b:a".into(), format!("{kbps}k")],
            AudioFormat::Flac => vec!["-c:a".into(), "flac".into(), "-compression_level".into(), "5".into()],
            AudioFormat::Wav => vec!["-c:a".into(), "pcm_s16le".into()],
            AudioFormat::Opus => vec!["-c:a".into(), "libopus".into(), "-b:a".into(), format!("{kbps}k")],
        }
    }

    /// Bitrate for standalone audio extraction, which has no user-facing
    /// quality tier. A different lossy target is encoded with headroom over
    /// the source: at least 192 kbps, or the source soundtrack's own bitrate
    /// when that is higher, capped at what the target encoder handles well.
    /// `None` means the target is lossless (FLAC or 16-bit PCM WAV) and has no
    /// bitrate knob. Unknown source bitrate falls back to the protected 192.
    pub fn source_preserving_kbps(self, source_kbps: Option<u32>) -> Option<u32> {
        let source = source_kbps.filter(|k| *k > 0).unwrap_or(192);
        match self {
            AudioFormat::Flac | AudioFormat::Wav => None,
            AudioFormat::Mp3 => Some(source.max(192).min(320)),
            AudioFormat::M4a => Some(source.max(192).min(320)),
            AudioFormat::Opus => Some(source.max(192).min(256)),
        }
    }

    /// Encode arguments for audio-only extraction. This deliberately ignores
    /// `Quality`: that tier belongs to video encoding / the separate sidecar.
    /// Matching codecs are stream-copied before this is consulted; when a
    /// transcode is unavoidable, the encoder is driven from source facts.
    pub fn source_preserving_encoder_args(self, source_kbps: Option<u32>) -> Vec<String> {
        match self {
            AudioFormat::Flac => self.encoder_args(Quality::Medium),
            AudioFormat::Wav => self.encoder_args(Quality::Medium),
            AudioFormat::M4a => {
                let kbps = self.source_preserving_kbps(source_kbps).unwrap_or(192);
                vec!["-c:a".into(), "aac".into(), "-b:a".into(), format!("{kbps}k")]
            }
            AudioFormat::Mp3 => {
                let kbps = self.source_preserving_kbps(source_kbps).unwrap_or(192);
                vec!["-c:a".into(), "libmp3lame".into(), "-b:a".into(), format!("{kbps}k")]
            }
            AudioFormat::Opus => {
                let kbps = self.source_preserving_kbps(source_kbps).unwrap_or(192);
                vec!["-c:a".into(), "libopus".into(), "-b:a".into(), format!("{kbps}k")]
            }
        }
    }
}

/// The one approved loudness treatment: network-video friendly, off by default.
pub const LOUDNORM_FILTER: &str = "loudnorm=I=-14:TP=-1.5:LRA=11";

/// Inclusive frame range in source presentation order. `end_frame` is part of
/// the kept output; cutting never rounds to a keyframe.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrameRange {
    pub start_frame: u64,
    pub end_frame: u64,
    /// Presentation time of the first kept frame and the exclusive end time
    /// just after the last kept frame; used for sample-accurate audio trim.
    pub start_sec: f64,
    pub end_sec: f64,
}

impl FrameRange {
    pub fn new(start_frame: u64, end_frame: u64) -> Option<Self> {
        if start_frame > end_frame {
            return None;
        }
        let sf = start_frame as f64;
        let ef = (end_frame + 1) as f64;
        Some(Self { start_frame, end_frame, start_sec: sf / 25.0, end_sec: ef / 25.0 })
    }
    /// Build from explicit presentation times as well as frame indices.
    pub fn from_times(start_frame: u64, end_frame: u64, start_sec: f64, end_sec_exclusive: f64) -> Option<Self> {
        if start_frame > end_frame || end_sec_exclusive <= start_sec {
            return None;
        }
        Some(Self { start_frame, end_frame, start_sec, end_sec: end_sec_exclusive })
    }
    pub fn frame_count(self) -> u64 {
        self.end_frame - self.start_frame + 1
    }
    pub fn duration_sec(self) -> f64 {
        (self.end_sec - self.start_sec).max(0.0)
    }
}

/// Per-file additions. They travel with the queue row and are latched into the
/// job snapshot when Start is pressed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TaskExtras {
    pub trim: Option<FrameRange>,
    /// External text subtitle files to mux into the deliverable.
    pub subtitles: Vec<String>,
    /// Zero-based source subtitle-stream ordinals (`0:s:N`) removed from the
    /// output. Only whole-file remux carries source subtitle tracks; the file
    /// on disk is never touched. Re-encoding already omits embedded streams.
    pub removed_subtitles: Vec<usize>,
    /// How the external subtitle is delivered. `false` (default) soft-embeds
    /// every selected file as its own subtitle track; `true` burns exactly one
    /// selected text subtitle into the picture, which requires video
    /// re-encoding and never also adds a subtitle track. The two are mutually
    /// exclusive modes chosen at the top of the subtitle window.
    pub burn_in: bool,
    /// Typography for burn-in. `Auto` emits the frame-relative Clear style for
    /// SRT/VTT and preserves authored ASS/SSA; `Unified` also replaces authored
    /// ASS/SSA styling with Clear. Ignored by soft embedding.
    pub subtitle_style: SubtitleStyle,
}

impl TaskExtras {
    /// The single external subtitle to render into the picture, if this input
    /// is in burn-in mode with a usable selection.
    pub fn burn_subtitle(&self) -> Option<&str> {
        if self.burn_in && self.subtitles.len() == 1 && burn_in_supported(&self.subtitles[0]) {
            Some(&self.subtitles[0])
        } else {
            None
        }
    }
}

/// Text subtitle types libass can render directly into the picture. Container
/// soft-embedding rules do not apply: burning outputs pixels, so any of these
/// sources works with every video template, including ASS/SSA into MP4/MOV.
pub fn burn_in_supported(path: &str) -> bool {
    let ext = std::path::Path::new(path).extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    matches!(ext.as_str(), "srt" | "ass" | "ssa" | "vtt")
}

/// Timing facts of a source used by the 剪辑 window to turn frame handles into
/// a [`FrameRange`]. For constant-frame-rate files (the normal case) frame k
/// starts at k/fps; the range keeps the exact presentation-time boundaries for
/// video and audio trimming.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClipMeta {
    pub duration_sec: f64,
    pub fps: f64,
    pub width: u32,
    pub height: u32,
    pub total_frames: u64,
}

/// Parse `ffmpeg -hide_banner -i file` output for the trim timeline. Returns
/// None for files without a video stream, a usable frame rate or duration.
pub fn parse_clip_meta(banner: &str) -> Option<ClipMeta> {
    let info = crate::ffmpeg::parse_media_banner(banner.lines().map(|l| l.to_string()));
    let duration_sec = info.duration.filter(|d| d.is_finite() && *d > 0.0)?;
    let mut fps: Option<f64> = None;
    let mut dims: Option<(u32, u32)> = None;
    let mut in_video = false;
    for line in banner.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("Stream #") {
            in_video = trimmed.contains(": Video:");
            if !in_video {
                continue;
            }
        } else if !in_video {
            continue;
        }
        if in_video {
            if fps.is_none() {
                let tokens: Vec<&str> = trimmed.split(|c: char| c.is_whitespace() || c == ',').filter(|t| !t.is_empty()).collect();
                for pair in tokens.windows(2) {
                    if pair[1] == "fps" {
                        let raw = pair[0];
                        let value = if let Some((a, b)) = raw.split_once('/') {
                            a.parse::<f64>().ok().zip(b.parse::<f64>().ok()).and_then(|(a, b)| (b != 0.0).then(|| a / b))
                        } else {
                            raw.parse::<f64>().ok()
                        };
                        if let Some(v) = value.filter(|v| v.is_finite() && *v > 0.0 && *v < 1000.0) {
                            fps = Some(v);
                            break;
                        }
                    }
                }
            }
            if dims.is_none() {
                for token in trimmed.split(|c: char| c.is_whitespace() || c == ',') {
                    if let Some((w, h)) = token.split_once('x') {
                        if let (Ok(w), Ok(h)) = (w.parse::<u32>(), h.parse::<u32>()) {
                            if w > 0 && h > 0 && w <= 32768 && h <= 32768 {
                                dims = Some((w, h));
                                break;
                            }
                        }
                    }
                }
            }
        }
    }
    let fps = fps?;
    let (width, height) = dims.unwrap_or((16, 9));
    let total_frames = ((duration_sec * fps).round() as u64).max(1);
    Some(ClipMeta { duration_sec, fps, width, height, total_frames })
}

impl ClipMeta {
    /// Presentation time at the start of frame `frame`.
    pub fn frame_start_sec(&self, frame: u64) -> f64 {
        frame as f64 / self.fps
    }
    /// Inclusive end frame → frame-exact range. The audio trim covers
    /// `[start/fps, (end+1)/fps)`, so the last frame and its audio are kept.
    pub fn range_for(&self, start_frame: u64, end_frame: u64) -> Option<FrameRange> {
        let end_frame = end_frame.min(self.total_frames.saturating_sub(1));
        FrameRange::from_times(start_frame, end_frame, self.frame_start_sec(start_frame), self.frame_start_sec(end_frame + 1))
    }
    /// MM:SS or HH:MM:SS.cc display used by chips and the trim timeline.
    pub fn timecode(&self, seconds: f64) -> String {
        format_timecode(seconds)
    }
}

/// Compact clock readout: `MM:SS.cc` below an hour, `HH:MM:SS.cc` above.
pub fn format_timecode(seconds: f64) -> String {
    let cs_total = (seconds.max(0.0) * 100.0).round() as u64;
    let cs = cs_total % 100;
    let total_s = cs_total / 100;
    let s = total_s % 60;
    let m = (total_s / 60) % 60;
    let h = total_s / 3600;
    if h > 0 {
        format!("{h:02}:{m:02}:{s:02}.{cs:02}")
    } else {
        format!("{m:02}:{s:02}.{cs:02}")
    }
}

/// Audio filter chain for a private audio pass.
pub fn audio_filter(trim_start_sec: Option<f64>, trim_duration_sec: Option<f64>, loudnorm: bool) -> Option<String> {
    let mut parts: Vec<String> = Vec::new();
    if let (Some(start), Some(dur)) = (trim_start_sec, trim_duration_sec) {
        // Decode from the start and let atrim enforce the exact kept range;
        // no coarse input `-ss` is involved.
        parts.push(format!("atrim=start={start:.6}:duration={dur:.6},asetpts=PTS-STARTPTS"));
    }
    if loudnorm {
        parts.push(LOUDNORM_FILTER.to_string());
    }
    (!parts.is_empty()).then(|| parts.join(","))
}

/// The processing chain actually handed to FFmpeg. `loudnorm` internally
/// upsamples (to 192 kHz), which would otherwise leak into the deliverable:
/// FLAC sidecars become huge 192 kHz files and some encoders reject or pick a
/// different rate. Restore the probed source rate after the one approved
/// loudness filter so enabling it changes level, not the audio format.
pub fn audio_filter_with_rate(
    trim_start_sec: Option<f64>,
    trim_duration_sec: Option<f64>,
    loudnorm: bool,
    source_sample_rate: Option<u32>,
) -> Option<String> {
    let mut chain = audio_filter(trim_start_sec, trim_duration_sec, loudnorm)?;
    if loudnorm {
        if let Some(rate) = source_sample_rate.filter(|rate| (8_000..=384_000).contains(rate)) {
            chain.push_str(&format!(",aresample={rate}"));
        }
    }
    Some(chain)
}

/// Combine a frame-exact trim with the existing optional scale filter. The
/// trim filter drops exactly the frames outside `[start_frame, end_frame]`
/// and resets PTS so the first kept frame starts at zero for the encoder.
pub fn with_frame_trim(args: &[String], trim: FrameRange) -> Vec<String> {
    with_frame_filters(args, Some(trim), None)
}

/// The libass render filter for one external subtitle copied beside the work
/// files. A simple relative filename keeps FFmpeg filter escaping out of the
/// picture entirely (the encode already runs with the work folder as cwd).
pub fn burn_filter_for_work_name(work_name: &str) -> String {
    format!("subtitles={work_name}")
}

/// Apply the optional frame-exact trim and/or a hard-subtitle render filter
/// to an argument list that may already carry the template's `-vf scale=…`.
///
/// Order is deliberate:
/// * burn only: existing scale first, then subtitles → subtitles are rasterised
///   at the output resolution and use the source timeline unchanged;
/// * trim + burn: subtitles first on the original untouched timeline, then
///   `trim`/`setpts` keep frames `[start, end]` (the inclusive end becomes the
///   exclusive `end_frame + 1` used by FFmpeg), then the existing scale;
/// * trim only: trim, then existing scale — exactly the original behaviour.
///
/// Every branch is a single `-vf` chain with one video frame in and one out,
/// so frame-level integrity checks still compare equal frame counts.
pub fn with_frame_filters(args: &[String], trim: Option<FrameRange>, burn_filter: Option<&str>) -> Vec<String> {
    if trim.is_none() && burn_filter.is_none() {
        return args.to_vec();
    }
    let mut out: Vec<String> = Vec::new();
    let mut existing_vf: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        if args[i] == "-vf" && i + 1 < args.len() {
            existing_vf = Some(args[i + 1].clone());
            i += 2;
            continue;
        }
        out.push(args[i].clone());
        i += 1;
    }
    let mut parts: Vec<String> = Vec::new();
    if trim.is_none() {
        // No timeline reset: keep the template's own filters first (scale at
        // the target size), then render the subtitle over the resized frame.
        if let Some(vf) = &existing_vf {
            parts.push(vf.clone());
        }
        if let Some(burn) = burn_filter {
            parts.push(burn.to_string());
        }
    } else {
        // Subtitle timestamps refer to the source timeline, so render before
        // trim/setpts resets PTS to zero. Then trim, then the template filters.
        if let Some(burn) = burn_filter {
            parts.push(burn.to_string());
        }
        if let Some(t) = trim {
            parts.push(format!("trim=start_frame={}:end_frame={},setpts=PTS-STARTPTS", t.start_frame, t.end_frame.saturating_add(1)));
        }
        if let Some(vf) = &existing_vf {
            parts.push(vf.clone());
        }
    }
    out.push("-vf".into());
    out.push(parts.join(","));
    out
}

/// Apply the optional automatic HDR→SDR chain together with trim / hard
/// subtitle / template resize filters, all in one `-vf` graph.
///
/// `tone_map: None` is exactly [`with_frame_filters`], so SDR behaviour and
/// the old filter order stay byte-identical. With a chain present the order is
/// chosen for correctness first:
/// * no trim: tone-map first (HDR linear light) → template resize → burn
///   subtitles on the already-SDR frames. Burning before the map would treat
///   ordinary SDR subtitle white as an HDR highlight and render it wrong.
/// * trim only: trim first so discarded leading frames are not expensive to
///   tone-map, then the map, then resize.
/// * trim + burn: the subtitle file's timestamps refer to the original
///   timeline, so burn before `trim` resets PTS; the map still runs before
///   burn, then trim, then resize. Correctness beats the extra work here.
///
/// The map is a one-in/one-out per-frame chain, so decoded frame counts still
/// match the source exactly.
pub fn with_frame_filters_and_tone_map(
    args: &[String],
    trim: Option<FrameRange>,
    burn_filter: Option<&str>,
    tone_map: Option<&str>,
) -> Vec<String> {
    let Some(tone_map) = tone_map else {
        return with_frame_filters(args, trim, burn_filter);
    };
    let mut out: Vec<String> = Vec::new();
    let mut existing_vf: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        if args[i] == "-vf" && i + 1 < args.len() {
            existing_vf = Some(args[i + 1].clone());
            i += 2;
            continue;
        }
        out.push(args[i].clone());
        i += 1;
    }
    let trim_filter = trim.map(|t| format!("trim=start_frame={}:end_frame={},setpts=PTS-STARTPTS", t.start_frame, t.end_frame.saturating_add(1)));
    let mut parts: Vec<String> = Vec::new();
    if let Some(t) = &trim_filter {
        if let Some(burn) = burn_filter {
            // Subtitles on the original timeline need the map first and burn
            // before trim resets PTS: tone-map → burn → trim → resize.
            parts.push(tone_map.to_string());
            parts.push(burn.to_string());
            parts.push(t.clone());
            if let Some(vf) = &existing_vf {
                parts.push(vf.clone());
            }
        } else {
            // Trim first so discarded leading frames are never tone-mapped:
            // trim → map → resize.
            parts.push(t.clone());
            parts.push(tone_map.to_string());
            if let Some(vf) = &existing_vf {
                parts.push(vf.clone());
            }
        }
    } else {
        // Map → template resize → burn on already-SDR frames.
        parts.push(tone_map.to_string());
        if let Some(vf) = &existing_vf {
            parts.push(vf.clone());
        }
        if let Some(burn) = burn_filter {
            parts.push(burn.to_string());
        }
    }
    out.push("-vf".into());
    out.push(parts.join(","));
    out
}

/// Codec/args for the first external subtitle input in the final mux.
pub fn subtitle_codec_args(container: Container) -> Vec<String> {
    match container {
        Container::Mp4 | Container::Mov => vec!["-c:s".into(), "mov_text".into()],
        Container::Mkv => vec!["-c:s".into(), "copy".into()],
        Container::WebM => vec!["-c:s".into(), "webvtt".into()],
    }
}

/// Whether a text subtitle file can be soft-embedded into the target.
pub fn subtitle_supported(path: &str, container: Container) -> bool {
    let ext = std::path::Path::new(path).extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "srt" | "vtt" => true,
        "ass" | "ssa" => !matches!(container, Container::Mov),
        _ => false,
    }
}

/// Extension for an output produced under the chosen content mode.
pub fn output_extension(template: &OutputTemplate, content: OutputContent, audio: AudioFormat) -> &'static str {
    match content {
        OutputContent::AudioOnly => audio.extension(),
        OutputContent::FullVideo | OutputContent::VideoOnly | OutputContent::Separate => template.extension(),
    }
}

/// Sidecar soundtrack path for "separate audio/video".
pub fn sidecar_audio_path(video_final: &str, audio: AudioFormat) -> String {
    let p = std::path::Path::new(video_final);
    let stem = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "audio".into());
    let name = format!("{stem}_audio{}", audio.extension());
    match p.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => dir.join(name).to_string_lossy().into_owned(),
        _ => name,
    }
}

/// Template used only to pick a compatible audio codec for extraction when
/// the user did not choose a standalone format (kept for future mux feature).
pub fn template_audio_codec(template: &OutputTemplate) -> AudioCodec {
    template.audio
}

pub fn template_label_for_content(template: &OutputTemplate, content: OutputContent, audio: AudioFormat) -> String {
    match content {
        OutputContent::AudioOnly => format!("{} {}", audio.display(), "Audio"),
        OutputContent::FullVideo | OutputContent::VideoOnly | OutputContent::Separate => template.label(),
    }
}

pub fn video_codec_is_frame_exact(video: VideoCodec) -> bool {
    matches!(video, VideoCodec::H264 | VideoCodec::Hevc | VideoCodec::Av1 | VideoCodec::Vp9 | VideoCodec::ProRes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formats::template_by_id;

    #[test]
    fn trim_is_inclusive_and_frame_exact_filter() {
        let r = FrameRange::new(157, 1284).unwrap();
        assert_eq!(r.frame_count(), 1128);
        assert!(FrameRange::new(5, 4).is_none());
        let args = vec!["-c:v".into(), "libx264".into(), "-vf".into(), "scale=w=min(1920,iw)".into(), "-g".into(), "240".into()];
        let out = with_frame_trim(&args, r);
        let vf = out.iter().position(|a| a == "-vf").unwrap();
        assert_eq!(out[vf + 1], "trim=start_frame=157:end_frame=1285,setpts=PTS-STARTPTS,scale=w=min(1920,iw)");
        assert_eq!(out.iter().filter(|a| *a == "-vf").count(), 1);
        let bare = with_frame_trim(&["-c:v".into(), "libx264".into()], r);
        assert!(bare.contains(&"trim=start_frame=157:end_frame=1285,setpts=PTS-STARTPTS".to_string()));
    }

    #[test]
    fn hard_subtitle_burn_filter_orders_scale_trim_and_subtitles_deliberately() {
        let args: Vec<String> = ["-c:v", "libx264", "-crf", "23", "-vf", "scale=w=1280:h=720", "-g", "240"].iter().map(|s| s.to_string()).collect();
        let r = FrameRange::from_times(50, 99, 2.0, 4.0).unwrap();
        // Burn only: the template's scale runs first, then libass paints at output size.
        let burn = with_frame_filters(&args, None, Some("subtitles=burn.ass"));
        assert_eq!(burn.iter().filter(|a| *a == "-vf").count(), 1);
        assert_eq!(burn.iter().position(|a| a == "-vf").map(|i| burn[i + 1].as_str()), Some("scale=w=1280:h=720,subtitles=burn.ass"));
        assert!(burn.windows(2).any(|w| w == ["-c:v", "libx264"]), "other arguments stay untouched: {burn:?}");
        // Trim + burn: the subtitle is rendered on the original source timeline
        // BEFORE trim resets PTS; the scale filter stays last as before.
        let both = with_frame_filters(&args, Some(r), Some("subtitles=burn.ass"));
        assert_eq!(both.iter().filter(|a| *a == "-vf").count(), 1);
        assert_eq!(
            both.iter().position(|a| a == "-vf").map(|i| both[i + 1].as_str()),
            Some("subtitles=burn.ass,trim=start_frame=50:end_frame=100,setpts=PTS-STARTPTS,scale=w=1280:h=720")
        );
        // No burn and no trim leaves the original argument list byte-for-byte.
        assert_eq!(with_frame_filters(&args, None, None), args);
        // Trim only keeps the original order.
        let trim_only = with_frame_filters(&args, Some(r), None);
        assert_eq!(trim_only.iter().position(|a| a == "-vf").map(|i| trim_only[i + 1].as_str()), Some("trim=start_frame=50:end_frame=100,setpts=PTS-STARTPTS,scale=w=1280:h=720"));
        assert_eq!(burn_filter_for_work_name("burn.srt"), "subtitles=burn.srt");
    }

    #[test]
    fn task_extras_burn_mode_is_exclusive_single_text_subtitle() {
        let mut e = TaskExtras::default();
        assert!(!e.burn_in && e.burn_subtitle().is_none(), "soft embed is the default");
        e.subtitles = vec!["a.srt".into()];
        assert_eq!(e.burn_subtitle(), None, "selected files stay soft until burn mode is chosen");
        e.burn_in = true;
        assert_eq!(e.burn_subtitle(), Some("a.srt"));
        e.subtitles.push("b.srt".into());
        assert_eq!(e.burn_subtitle(), None, "more than one file is never silently burned");
        e.subtitles = vec!["a.ASS".into()];
        assert_eq!(e.burn_subtitle(), Some("a.ASS"), "ASS styling is burnable even into MP4");
        e.subtitles = vec!["a.vtt".into()];
        assert_eq!(e.burn_subtitle(), Some("a.vtt"));
        e.subtitles = vec!["a.sup".into()];
        assert_eq!(e.burn_subtitle(), None);
        assert!(burn_in_supported("movie.zh.SRT") && !burn_in_supported("movie.sup") && !burn_in_supported("movie.txt"));
        for (codec, source, expected) in [
            (crate::formats::AudioCodec::Aac, Some("aac"), true),
            (crate::formats::AudioCodec::Aac, Some(" mp4a"), false),
            (crate::formats::AudioCodec::Opus, Some("opus"), true),
            (crate::formats::AudioCodec::PcmS24le, Some("pcm_s24le"), true),
            (crate::formats::AudioCodec::PcmS24le, Some("pcm_s16le"), false),
            (crate::formats::AudioCodec::Aac, None, false),
        ] {
            assert_eq!(codec.matches_source_codec(source), expected, "{codec:?} vs {source:?}");
        }
    }

    #[test]
    fn loudness_is_one_fixed_network_target_and_optional() {
        assert_eq!(LOUDNORM_FILTER, "loudnorm=I=-14:TP=-1.5:LRA=11");
        assert_eq!(audio_filter(None, None, false), None);
        assert_eq!(audio_filter(None, None, true).unwrap(), LOUDNORM_FILTER);
        assert!(audio_filter(Some(1.5), Some(2.0), true).unwrap().ends_with(LOUDNORM_FILTER));
        // Encoding plumbing restores the source rate after loudnorm's internal
        // upsampling; the approved loudnorm settings themselves never change.
        assert_eq!(audio_filter_with_rate(None, None, true, Some(44_100)).unwrap(), format!("{LOUDNORM_FILTER},aresample=44100"));
        assert_eq!(audio_filter_with_rate(Some(1.0), Some(2.0), false, Some(44_100)).unwrap(), "atrim=start=1.000000:duration=2.000000,asetpts=PTS-STARTPTS");
        assert_eq!(audio_filter_with_rate(None, None, true, None).unwrap(), LOUDNORM_FILTER);
        assert_eq!(audio_filter_with_rate(None, None, false, Some(48_000)), None);
    }

    #[test]
    fn audio_formats_have_distinct_extensions_muxers_and_encoders() {
        assert_eq!(AudioFormat::ALL.len(), 5);
        for f in AudioFormat::ALL {
            let args = f.encoder_args(Quality::Medium).join(" ");
            assert!(args.contains("-c:a"), "{args}");
            assert_eq!(AudioFormat::from_key(f.key()), Some(f));
            assert!(f.extension().starts_with('.'));
            assert!(!f.muxer().is_empty());
        }
        assert!(AudioFormat::Mp3.encoder_args(Quality::High).join(" ").contains("192k"));
        assert!(AudioFormat::Flac.encoder_args(Quality::Medium).join(" ").contains("flac"));
        assert_eq!(AudioFormat::DEFAULT, AudioFormat::Mp3, "a fresh extraction template defaults to MP3");
    }

    #[test]
    fn audio_only_encoder_follows_source_quality_instead_of_the_video_tier() {
        // No quality argument changes these results: the video tier never drives audio extraction.
        let source_cases = [
            (AudioFormat::Mp3, Some(128), "192k"),
            (AudioFormat::Mp3, Some(256), "256k"),
            (AudioFormat::Mp3, Some(1000), "320k"),
            (AudioFormat::M4a, None, "192k"),
            (AudioFormat::M4a, Some(320), "320k"),
            (AudioFormat::M4a, Some(64), "192k"),
            (AudioFormat::Opus, Some(96), "192k"),
            (AudioFormat::Opus, Some(240), "240k"),
            (AudioFormat::Opus, Some(512), "256k"),
        ];
        for (format, source, expected) in source_cases {
            let args = format.source_preserving_encoder_args(source);
            let bitrate = args.iter().position(|a| a == "-b:a").map(|i| args[i + 1].as_str());
            assert_eq!(bitrate, Some(expected), "{format:?} from source {source:?}: {args:?}");
        }
        for format in [AudioFormat::Flac, AudioFormat::Wav] {
            let args = format.source_preserving_encoder_args(Some(320));
            assert!(!args.iter().any(|a| a == "-b:a"), "{format:?} is lossless and has no tier bitrate: {args:?}");
            assert!(args.iter().any(|a| a == "-c:a"));
        }
        assert_eq!(AudioFormat::Flac.source_preserving_kbps(Some(1536)), None);
        assert_eq!(AudioFormat::Wav.source_preserving_kbps(Some(1411)), None);
    }

    #[test]
    fn extraction_command_copies_matching_codec_and_transcodes_other_targets_without_a_tier() {
        let copied = crate::ffmpeg::audio_export_preserving_command(
            "ffmpeg", "in.mp4", AudioFormat::Mp3, None, None, false, Some("mp3"), Some(48_000), Some(256), "out.mp3",
        );
        assert!(copied.windows(2).any(|w| w == ["-c:a", "copy"]), "same codec must stay bit-exact: {copied:?}");
        assert!(!copied.iter().any(|a| a == "-b:a"));

        let mp3 = crate::ffmpeg::audio_export_preserving_command(
            "ffmpeg", "in.mp4", AudioFormat::Mp3, None, None, false, Some("aac"), Some(48_000), Some(256), "out.mp3",
        );
        assert!(mp3.windows(2).any(|w| w == ["-c:a", "libmp3lame"]), "{mp3:?}");
        assert!(mp3.windows(2).any(|w| w == ["-b:a", "256k"]), "{mp3:?}");
        assert!(!mp3.iter().any(|a| a == "128k"), "no hidden Medium tier");

        let trimmed = crate::ffmpeg::audio_export_preserving_command(
            "ffmpeg", "in.mp4", AudioFormat::Mp3, Some(1.0), Some(2.0), false, Some("mp3"), Some(48_000), Some(128), "out.mp3",
        );
        assert!(!trimmed.iter().any(|a| a == "copy"), "a cut cannot be stream-copied: {trimmed:?}");
        assert!(trimmed.windows(2).any(|w| w == ["-b:a", "192k"]));
        assert!(trimmed.windows(2).any(|w| w[0] == "-af"), "{trimmed:?}");
    }

    #[test]
    fn pure_demux_copies_matching_codec_but_processing_always_reencodes() {
        assert!(AudioFormat::M4a.can_copy_source(Some("aac")));
        assert!(!AudioFormat::M4a.can_copy_source(Some("opus")));
        assert!(AudioFormat::Wav.can_copy_source(Some("pcm_s16le")));
        assert!(!AudioFormat::Wav.can_copy_source(Some("pcm_s24le")));
        let copy = crate::ffmpeg::audio_export_command("ffmpeg", "in.mp4", AudioFormat::M4a, Quality::Medium, None, None, false, Some("aac"), Some(48_000), "out.m4a");
        assert!(copy.windows(2).any(|w| w == ["-c:a", "copy"]), "{copy:?}");
        assert!(!copy.iter().any(|a| a == "-af"));
        let with_trim = crate::ffmpeg::audio_export_command("ffmpeg", "in.mp4", AudioFormat::M4a, Quality::Medium, Some(1.0), Some(2.0), false, Some("aac"), Some(48_000), "out.m4a");
        assert!(!with_trim.iter().any(|a| a == "copy"), "a cut must never stream-copy compressed audio: {with_trim:?}");
        assert!(with_trim.windows(2).any(|w| w == ["-c:a", "aac"]));
        let with_loudness = crate::ffmpeg::audio_export_command("ffmpeg", "in.mp4", AudioFormat::M4a, Quality::Medium, None, None, true, Some("aac"), Some(48_000), "out.m4a");
        assert!(with_loudness.windows(2).any(|w| w == ["-c:a", "aac"]));
        let af = with_loudness.iter().position(|a| a == "-af").expect("loudnorm filter chain");
        assert_eq!(with_loudness[af + 1], format!("{LOUDNORM_FILTER},aresample=48000"));
        let different = crate::ffmpeg::audio_export_command("ffmpeg", "in.mp4", AudioFormat::Opus, Quality::Medium, None, None, false, Some("aac"), Some(48_000), "out.opus");
        assert!(different.windows(2).any(|w| w == ["-c:a", "libopus"]));
    }

    #[test]
    fn subtitle_policy_matches_container() {
        assert!(subtitle_supported("a.srt", Container::Mp4));
        assert!(subtitle_supported("a.ASS", Container::Mkv));
        assert!(!subtitle_supported("a.ass", Container::Mov));
        assert!(!subtitle_supported("a.sup", Container::Mp4));
        assert_eq!(subtitle_codec_args(Container::Mp4), vec!["-c:s", "mov_text"]);
        assert_eq!(subtitle_codec_args(Container::WebM), vec!["-c:s", "webvtt"]);
    }

    #[test]
    fn clip_meta_parses_duration_fps_dimensions_and_frame_range_is_inclusive() {
        let banner = "Input #0, mov,mp4,m4a,3gp,3g2,mj2, from 'clip.mp4':\n  Duration: 00:00:12.00, start: 0.000000, bitrate: 500 kb/s\n  Stream #0:0[0x1](und): Video: h264 (High), yuv420p(progressive), 160x90, 25 fps, 25 tbr, 12800 tbn (default)\n  Stream #0:1[0x2](und): Audio: aac, 48000 Hz, mono\n";
        let meta = parse_clip_meta(banner).unwrap();
        assert_eq!(meta.duration_sec, 12.0);
        assert_eq!(meta.fps, 25.0);
        assert_eq!((meta.width, meta.height, meta.total_frames), (160, 90, 300));
        let r = meta.range_for(37, 143).unwrap();
        assert_eq!((r.start_frame, r.end_frame, r.frame_count()), (37, 143, 107));
        assert!((r.start_sec - 1.48).abs() < 1e-9);
        assert!((r.end_sec - 5.76).abs() < 1e-9);
        // The final frame n-1 ends at duration: full selection covers the whole file.
        let all = meta.range_for(0, 999).unwrap();
        assert_eq!(all.end_frame, 299);
        assert!((all.end_sec - 12.0).abs() < 1e-9);
        assert!(parse_clip_meta("Input #0, wav\n  Duration: 00:00:03.00\n  Stream #0:0: Audio: pcm_s16le\n").is_none());
        assert_eq!(format_timecode(65.0), "01:05.00");
        assert_eq!(format_timecode(3723.456), "01:02:03.46");
    }

    #[test]
    fn remux_removal_maps_subtract_only_named_embedded_subtitle_ordinals() {
        let external = vec!["added.srt".to_string()];
        let args = crate::ffmpeg::remux_command("ffmpeg", "source.mkv", &external, &[7, 0, 2, 0], "work.mkv", Container::Mkv);
        let maps: Vec<&str> = args.windows(2).filter(|pair| pair[0] == "-map").map(|pair| pair[1].as_str()).collect();
        assert_eq!(maps, vec!["0:v?", "0:a?", "0:s?", "0:t?", "-0:s:0", "-0:s:2", "-0:s:7", "1:s:0"], "{args:?}");
        let copy = args.windows(2).find(|pair| pair[0] == "-c").map(|pair| pair[1].as_str());
        assert_eq!(copy, Some("copy"), "removal must stay a lossless stream copy");
    }

    #[test]
    fn sidecar_name_sits_next_to_video_final() {
        assert_eq!(sidecar_audio_path(r"E:\out\第01集.mp4", AudioFormat::Flac), r"E:\out\第01集_audio.flac");
        assert_eq!(output_extension(template_by_id("h264-mp4").unwrap(), OutputContent::AudioOnly, AudioFormat::Mp3), ".mp3");
        assert_eq!(output_extension(template_by_id("h264-mp4").unwrap(), OutputContent::VideoOnly, AudioFormat::Mp3), ".mp4");
    }

    #[test]
    fn automatic_tone_map_composes_with_trim_scale_and_burn_in_sdr_first() {
        let args: Vec<String> = vec!["-c:v", "libx264", "-vf", "scale=1280:720", "-g", "240"].into_iter().map(String::from).collect();
        let trim = FrameRange::new(5, 10).unwrap();
        let vf = |a: &[String]| a.windows(2).find(|w| w[0] == "-vf").map(|w| w[1].clone()).unwrap();
        // Without a map the old byte-identical SDR filter order is retained.
        assert_eq!(vf(&with_frame_filters_and_tone_map(&args, Some(trim), Some("subtitles=burn.srt"), None)), "subtitles=burn.srt,trim=start_frame=5:end_frame=11,setpts=PTS-STARTPTS,scale=1280:720");
        // No trim: map → resize → burn on already-SDR frames.
        assert_eq!(vf(&with_frame_filters_and_tone_map(&args, None, Some("subtitles=burn.srt"), Some("TMAP"))), "TMAP,scale=1280:720,subtitles=burn.srt");
        // Trim only: trim first so leading discarded frames are not mapped.
        assert_eq!(vf(&with_frame_filters_and_tone_map(&args, Some(trim), None, Some("TMAP"))), "trim=start_frame=5:end_frame=11,setpts=PTS-STARTPTS,TMAP,scale=1280:720");
        // Trim + burn: subtitles keep source timestamps, but the map still precedes burn.
        assert_eq!(vf(&with_frame_filters_and_tone_map(&args, Some(trim), Some("subtitles=burn.srt"), Some("TMAP"))), "TMAP,subtitles=burn.srt,trim=start_frame=5:end_frame=11,setpts=PTS-STARTPTS,scale=1280:720");
        let out = with_frame_filters_and_tone_map(&args, None, None, Some("TMAP"));
        assert_eq!(out.iter().filter(|a| *a == "-vf").count(), 1, "only one composed graph: {out:?}");
        assert!(out.windows(2).any(|w| w == ["-c:v", "libx264"]) && out.windows(2).any(|w| w == ["-g", "240"]));
    }
}