//! Output formats: codecs, containers, audio, encoder backends and templates.
//!
//! A template is the complete, user-visible output format: one video codec,
//! one container and one audio codec. Hardware backends, quality tiers,
//! resolution, naming and destination stay independent controls.
//!
//! `presets.rs` re-exports this module so older imports keep working. The AV1
//! backend keys/order, AAC/MP4 defaults and tier argument shapes retain the
//! 1.0.4 layout; reviewed tuning such as the corrected QSV preset is recorded
//! in the tables below. New formats are additive.

// ------------------------------------------------------------------ quality tiers

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quality {
    High,
    Medium,
    Low,
}

impl Quality {
    pub const ALL: [Quality; 3] = [Quality::High, Quality::Medium, Quality::Low];
    pub const DEFAULT: Quality = Quality::Medium;

    pub fn key(self) -> &'static str {
        match self {
            Quality::High => "high",
            Quality::Medium => "medium",
            Quality::Low => "low",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        match key {
            "high" => Some(Quality::High),
            "medium" => Some(Quality::Medium),
            "low" => Some(Quality::Low),
            _ => None,
        }
    }

    pub fn label_key(self) -> &'static str {
        match self {
            Quality::High => "quality_high",
            Quality::Medium => "quality_medium",
            Quality::Low => "quality_low",
        }
    }
}

/// How finished files are named inside the chosen output folder. The main
/// name comes from the source; the extension comes from the output template.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileNameMode {
    Original,
    RandomSuffix,
    /// One literal, user-edited main name for this task draft. Empty means
    /// "derive from the first input"; the value is snapshotted with the task
    /// but is never written to remembered settings.
    Custom,
}

impl FileNameMode {
    pub const ALL: [FileNameMode; 3] = [FileNameMode::Original, FileNameMode::RandomSuffix, FileNameMode::Custom];
    pub const DEFAULT: FileNameMode = FileNameMode::Original;

    pub fn key(self) -> &'static str {
        match self {
            FileNameMode::Original => "original",
            FileNameMode::RandomSuffix => "random_suffix",
            FileNameMode::Custom => "custom",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        match key {
            "original" => Some(FileNameMode::Original),
            "random_suffix" => Some(FileNameMode::RandomSuffix),
            "custom" => Some(FileNameMode::Custom),
            _ => None,
        }
    }

    pub fn label_key(self) -> &'static str {
        match self {
            FileNameMode::Original => "file_name_original",
            FileNameMode::RandomSuffix => "file_name_random_suffix",
            FileNameMode::Custom => "file_name_custom",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resolution {
    Source,
    Uhd2160,
    Fhd1080,
    Hd720,
}

impl Resolution {
    pub const ALL: [Resolution; 4] = [
        Resolution::Source,
        Resolution::Uhd2160,
        Resolution::Fhd1080,
        Resolution::Hd720,
    ];
    pub const DEFAULT: Resolution = Resolution::Source;

    pub fn key(self) -> &'static str {
        match self {
            Resolution::Source => "source",
            Resolution::Uhd2160 => "2160p",
            Resolution::Fhd1080 => "1080p",
            Resolution::Hd720 => "720p",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        match key {
            "source" => Some(Resolution::Source),
            "2160p" => Some(Resolution::Uhd2160),
            "1080p" => Some(Resolution::Fhd1080),
            "720p" => Some(Resolution::Hd720),
            _ => None,
        }
    }

    pub fn size(self) -> Option<(u32, u32)> {
        match self {
            Resolution::Source => None,
            Resolution::Uhd2160 => Some((3840, 2160)),
            Resolution::Fhd1080 => Some((1920, 1080)),
            Resolution::Hd720 => Some((1280, 720)),
        }
    }

    pub fn label_key(self) -> &'static str {
        match self {
            Resolution::Source => "resolution_source",
            Resolution::Uhd2160 => "resolution_2160p",
            Resolution::Fhd1080 => "resolution_1080p",
            Resolution::Hd720 => "resolution_720p",
        }
    }
}

// ------------------------------------------------------------------ format families

/// Video codecs offered by the app. H.266/VVC is deliberately absent: the
/// bundled FFmpeg (gyan.dev essentials) is not built with libvvenc.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum VideoCodec {
    Av1,
    H264,
    Hevc,
    Vp9,
    ProRes,
}

impl VideoCodec {
    /// Display / picker order: most compatible codecs first, AV1 after
    /// H.264/H.265, then VP9 and ProRes.
    pub const ALL: [VideoCodec; 5] = [
        VideoCodec::H264,
        VideoCodec::Hevc,
        VideoCodec::Av1,
        VideoCodec::Vp9,
        VideoCodec::ProRes,
    ];

    pub fn key(self) -> &'static str {
        match self {
            VideoCodec::Av1 => "av1",
            VideoCodec::H264 => "h264",
            VideoCodec::Hevc => "hevc",
            VideoCodec::Vp9 => "vp9",
            VideoCodec::ProRes => "prores",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.key() == key)
    }

    /// Compact proper name for the target card and template rows.
    pub fn display(self) -> &'static str {
        match self {
            VideoCodec::Av1 => "AV1",
            VideoCodec::H264 => "H.264",
            VideoCodec::Hevc => "H.265",
            VideoCodec::Vp9 => "VP9",
            VideoCodec::ProRes => "ProRes",
        }
    }

    /// Heading above this codec's group in the template menu.
    pub fn heading(self) -> &'static str {
        match self {
            VideoCodec::Av1 => "AV1",
            VideoCodec::H264 => "H.264 / AVC",
            VideoCodec::Hevc => "H.265 / HEVC",
            VideoCodec::Vp9 => "VP9",
            VideoCodec::ProRes => "Apple ProRes",
        }
    }

    /// Private in-progress video segments. AV1 keeps the original MP4
    /// segments byte-for-byte; VP9 and ProRes use Matroska as a neutral carrier
    /// so no deliverable container restriction leaks into intermediate files.
    pub fn segment_format(self) -> (&'static str, &'static str) {
        match self {
            VideoCodec::Av1 | VideoCodec::H264 | VideoCodec::Hevc => ("mp4", ".mp4"),
            VideoCodec::Vp9 | VideoCodec::ProRes => ("matroska", ".mkv"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Container {
    Mp4,
    Mkv,
    WebM,
    Mov,
}

impl Container {
    pub fn key(self) -> &'static str {
        match self {
            Container::Mp4 => "mp4",
            Container::Mkv => "mkv",
            Container::WebM => "webm",
            Container::Mov => "mov",
        }
    }

    pub fn display(self) -> &'static str {
        match self {
            Container::Mp4 => "MP4",
            Container::Mkv => "MKV",
            Container::WebM => "WebM",
            Container::Mov => "MOV",
        }
    }

    /// Includes the leading dot, exactly as it appears in finished names.
    pub fn extension(self) -> &'static str {
        match self {
            Container::Mp4 => ".mp4",
            Container::Mkv => ".mkv",
            Container::WebM => ".webm",
            Container::Mov => ".mov",
        }
    }

    /// The FFmpeg muxer name passed to `-f`.
    pub fn muxer(self) -> &'static str {
        match self {
            Container::Mp4 => "mp4",
            Container::Mkv => "matroska",
            Container::WebM => "webm",
            Container::Mov => "mov",
        }
    }

    /// Only ISO Base Media outputs take `-movflags +faststart`.
    pub fn faststart(self) -> bool {
        matches!(self, Container::Mp4 | Container::Mov)
    }

    pub fn allows_video(self, video: VideoCodec) -> bool {
        match self {
            Container::Mp4 => matches!(video, VideoCodec::Av1 | VideoCodec::H264 | VideoCodec::Hevc),
            Container::Mkv => true,
            Container::WebM => matches!(video, VideoCodec::Av1 | VideoCodec::Vp9),
            Container::Mov => matches!(video, VideoCodec::ProRes),
        }
    }

    /// WebM forbids AAC; it carries Opus here. Matroska accepts every audio
    /// codec the registry knows. MP4 and MOV carry only the audio paired by
    /// the built-in templates.
    pub fn allows_audio(self, audio: AudioCodec) -> bool {
        match self {
            Container::Mp4 => audio == AudioCodec::Aac,
            Container::Mkv => matches!(audio, AudioCodec::Aac | AudioCodec::Opus | AudioCodec::PcmS24le),
            Container::WebM => audio == AudioCodec::Opus,
            Container::Mov => audio == AudioCodec::PcmS24le,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AudioCodec {
    Aac,
    Opus,
    /// 24-bit little-endian linear PCM for ProRes master files.
    PcmS24le,
}

impl AudioCodec {
    pub fn key(self) -> &'static str {
        match self {
            AudioCodec::Aac => "aac",
            AudioCodec::Opus => "opus",
            AudioCodec::PcmS24le => "pcm_s24le",
        }
    }

    pub fn encoder(self) -> &'static str {
        match self {
            AudioCodec::Aac => "aac",
            AudioCodec::Opus => "libopus",
            AudioCodec::PcmS24le => "pcm_s24le",
        }
    }

    /// Display name on the target card and in the template menu.
    pub fn display(self) -> &'static str {
        match self {
            AudioCodec::Aac => "AAC",
            AudioCodec::Opus => "Opus",
            AudioCodec::PcmS24le => "PCM 24-bit",
        }
    }

    /// Whether the template's soundtrack codec is already exactly what the
    /// source's first audio stream carries, so the packets can be stream-copied
    /// instead of decoded and encoded a second time.
    pub fn matches_source_codec(self, source_codec: Option<&str>) -> bool {
        match (self, source_codec.map(|s| s.to_ascii_lowercase()).as_deref()) {
            (AudioCodec::Aac, Some("aac")) => true,
            (AudioCodec::Opus, Some("opus")) => true,
            (AudioCodec::PcmS24le, Some("pcm_s24le")) => true,
            _ => false,
        }
    }

    /// Extension of the private audio pass output.
    pub fn work_extension(self) -> &'static str {
        match self {
            AudioCodec::Aac => "m4a",
            AudioCodec::Opus => "ogg",
            AudioCodec::PcmS24le => "wav",
        }
    }

    /// Muxer used only for the private audio pass; final assembly stream-copies
    /// this track into the deliverable container.
    pub fn work_muxer(self) -> &'static str {
        match self {
            AudioCodec::Aac => "mp4",
            AudioCodec::Opus => "ogg",
            AudioCodec::PcmS24le => "wav",
        }
    }

    /// Lossy bitrate for one quality tier. PCM is uncompressed and has none.
    pub fn bitrate_kbps(self, quality: Quality) -> Option<&'static str> {
        match self {
            AudioCodec::Aac | AudioCodec::Opus => Some(audio_kbps(quality)),
            AudioCodec::PcmS24le => None,
        }
    }
}

/// Audio bitrate shared by the lossy codecs at each quality tier.
pub fn audio_kbps(quality: Quality) -> &'static str {
    match quality {
        Quality::High => "192",
        Quality::Medium => "128",
        Quality::Low => "96",
    }
}

/// The one uninterrupted audio pass, encoded once per file. AAC keeps the
/// original arguments; Opus writes Ogg/Opus for WebM and MKV; PCM writes WAV
/// for MOV.
pub fn audio_encode_args_for(codec: AudioCodec, quality: Quality) -> Vec<String> {
    match codec {
        AudioCodec::Aac => audio_encode_args(quality),
        AudioCodec::Opus => vec![
            "-vn".into(),
            "-c:a".into(),
            "libopus".into(),
            "-b:a".into(),
            format!("{}k", audio_kbps(quality)),
        ],
        AudioCodec::PcmS24le => vec!["-vn".into(), "-c:a".into(), "pcm_s24le".into()],
    }
}

/// Legacy AAC arguments, pinned by the 1.0.4 regression tests.
pub fn audio_encode_args(quality: Quality) -> Vec<String> {
    vec![
        "-vn".into(),
        "-c:a".into(),
        "aac".into(),
        "-b:a".into(),
        format!("{}k", audio_kbps(quality)),
    ]
}

/// Apple ProRes profiles, named as editors know them rather than as lossy
/// quality tiers. 422-family profiles encode 10-bit 4:2:2. The 4444 profiles
/// are 4:4:4: prores_ks accepts yuv444p10le input for them and the bundled
/// FFmpeg 9.1 emits 12-bit 4:4:4 ProRes, confirmed by real decode output.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ProResProfile {
    Proxy,
    Lt,
    Standard,
    Hq,
    Four4444,
    Four4444Xq,
}

impl ProResProfile {
    pub const ALL: [ProResProfile; 6] = [
        ProResProfile::Proxy,
        ProResProfile::Lt,
        ProResProfile::Standard,
        ProResProfile::Hq,
        ProResProfile::Four4444,
        ProResProfile::Four4444Xq,
    ];
    pub const DEFAULT: ProResProfile = ProResProfile::Hq;

    pub fn key(self) -> &'static str {
        match self {
            ProResProfile::Proxy => "proxy",
            ProResProfile::Lt => "lt",
            ProResProfile::Standard => "422",
            ProResProfile::Hq => "422_hq",
            ProResProfile::Four4444 => "4444",
            ProResProfile::Four4444Xq => "4444_xq",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.key() == key)
    }

    pub fn display(self) -> &'static str {
        match self {
            ProResProfile::Proxy => "Proxy",
            ProResProfile::Lt => "LT",
            ProResProfile::Standard => "422",
            ProResProfile::Hq => "422 HQ",
            ProResProfile::Four4444 => "4444",
            ProResProfile::Four4444Xq => "4444 XQ",
        }
    }

    /// Value for FFmpeg's `-profile:v`.
    pub fn ffmpeg_profile(self) -> &'static str {
        match self {
            ProResProfile::Proxy => "proxy",
            ProResProfile::Lt => "lt",
            ProResProfile::Standard => "standard",
            ProResProfile::Hq => "hq",
            ProResProfile::Four4444 => "4444",
            ProResProfile::Four4444Xq => "4444xq",
        }
    }

    pub fn pixel_format(self) -> &'static str {
        match self {
            ProResProfile::Proxy | ProResProfile::Lt | ProResProfile::Standard | ProResProfile::Hq => "yuv422p10le",
            ProResProfile::Four4444 | ProResProfile::Four4444Xq => "yuv444p10le",
        }
    }

    pub fn label_key(self) -> &'static str {
        match self {
            ProResProfile::Proxy => "prores_desc_proxy",
            ProResProfile::Lt => "prores_desc_lt",
            ProResProfile::Standard => "prores_desc_422",
            ProResProfile::Hq => "prores_desc_422_hq",
            ProResProfile::Four4444 => "prores_desc_4444",
            ProResProfile::Four4444Xq => "prores_desc_4444_xq",
        }
    }
}

/// One selectable output template. Built-in entries are the only way the UI
/// obtains a codec/container/audio combination, so WebM+AAC cannot be chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OutputTemplate {
    pub id: &'static str,
    pub video: VideoCodec,
    pub container: Container,
    pub audio: AudioCodec,
    /// Built-in recommendation shown as a thumbs-up after the container.
    /// This is presentation guidance only; it never changes encoding or probing.
    pub recommended: bool,
}

impl OutputTemplate {
    /// Plain codec + container name: `AV1 MP4`, `H.264 MKV`, `ProRes MOV`.
    /// No connector arrow: a template is one output choice, not a conversion
    /// from the codec into the container. Audio is an implementation detail.
    pub fn label(&self) -> String {
        format!("{} {}", self.video.display(), self.container.display())
    }

    pub fn extension(&self) -> &'static str {
        self.container.extension()
    }

    /// True when every pair in this template is a supported combination.
    pub fn is_valid(&self) -> bool {
        combination_is_valid(self.video, self.container, self.audio)
    }
}

pub fn combination_is_valid(video: VideoCodec, container: Container, audio: AudioCodec) -> bool {
    container.allows_video(video) && container.allows_audio(audio)
}

/// Built-in templates, grouped in the order the picker shows them:
/// H.264, H.265, AV1, VP9, Apple ProRes. H.264 MP4 (AAC) is the default.
/// The AV1 entries are the original 1.0.4 format and remain exactly as they
/// were; they are simply no longer the initial choice.
///
/// Recommendations are intentionally a short, explicit list: each is the
/// approachable container pairing for that codec. Everything else stays
/// selectable without a badge so the mark keeps its meaning.
pub static OUTPUT_TEMPLATES: &[OutputTemplate] = &[
    OutputTemplate { id: "h264-mp4", video: VideoCodec::H264, container: Container::Mp4, audio: AudioCodec::Aac, recommended: true },
    OutputTemplate { id: "h264-mkv", video: VideoCodec::H264, container: Container::Mkv, audio: AudioCodec::Aac, recommended: false },
    OutputTemplate { id: "hevc-mp4", video: VideoCodec::Hevc, container: Container::Mp4, audio: AudioCodec::Aac, recommended: true },
    OutputTemplate { id: "hevc-mkv", video: VideoCodec::Hevc, container: Container::Mkv, audio: AudioCodec::Aac, recommended: false },
    OutputTemplate { id: "av1-mp4", video: VideoCodec::Av1, container: Container::Mp4, audio: AudioCodec::Aac, recommended: true },
    OutputTemplate { id: "av1-mkv", video: VideoCodec::Av1, container: Container::Mkv, audio: AudioCodec::Aac, recommended: false },
    OutputTemplate { id: "av1-webm", video: VideoCodec::Av1, container: Container::WebM, audio: AudioCodec::Opus, recommended: false },
    OutputTemplate { id: "vp9-webm", video: VideoCodec::Vp9, container: Container::WebM, audio: AudioCodec::Opus, recommended: false },
    OutputTemplate { id: "vp9-mkv", video: VideoCodec::Vp9, container: Container::Mkv, audio: AudioCodec::Opus, recommended: true },
    OutputTemplate { id: "prores-mov", video: VideoCodec::ProRes, container: Container::Mov, audio: AudioCodec::PcmS24le, recommended: false },
];

/// The product default: H.264/AVC video + AAC audio in MP4.
pub fn default_template() -> &'static OutputTemplate {
    template_by_id("h264-mp4").unwrap_or(&OUTPUT_TEMPLATES[0])
}

pub fn template_by_id(id: &str) -> Option<&'static OutputTemplate> {
    OUTPUT_TEMPLATES.iter().find(|t| t.id == id)
}

pub fn templates_for(video: VideoCodec) -> impl Iterator<Item = &'static OutputTemplate> {
    OUTPUT_TEMPLATES.iter().filter(move |t| t.video == video)
}

pub fn template_for(video: VideoCodec, container: Container) -> Option<&'static OutputTemplate> {
    OUTPUT_TEMPLATES.iter().find(|t| t.video == video && t.container == container)
}

// ------------------------------------------------------------------ encoder backends

/// How an encoder's rate control and presets are spelled. This is the single
/// owner of encoder-family semantics: tier tables, target-size arguments, the
/// two-pass decision and the UI knob summary all switch on this enum (an
/// exhaustive match, so a new family cannot compile until each behaviour is
/// defined), never on a hand-maintained list of backend keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EncoderFamily {
    /// NVENC: p1 (fastest) … p7 (slowest/best quality); -cq lower is better.
    Nvenc,
    /// AMF: named -quality preset, QP/CQP lower is better.
    Amf,
    /// Intel QSV: numeric presets run backwards, 7 = veryfast … 1 = veryslow;
    /// -global_quality lower is better.
    Qsv,
    X264,
    X265,
    Vp9,
    SvtAv1,
    Aom,
    ProRes,
}

impl EncoderFamily {
    /// CPU encoders that run a real analysis pass before the delivery pass in
    /// target-size mode. Hardware families and intra-only ProRes do not.
    pub fn runs_two_pass(self) -> bool {
        matches!(self, EncoderFamily::X264 | EncoderFamily::X265 | EncoderFamily::Vp9 | EncoderFamily::SvtAv1 | EncoderFamily::Aom)
    }
}

/// The one quality-biased QSV preset in the bundled FFmpeg's reversed numeric
/// scale. Tables and tests refer to the meaning ("veryslow"), never to a bare
/// number copied from a vendor table's opposite direction.
pub const QSV_PRESET_VERYSLOW: &str = "1";

#[derive(Clone, Copy, Debug)]
pub struct Backend {
    pub key: &'static str,
    pub label: &'static str,
    /// FFmpeg encoder name passed to `-c:v`.
    pub codec: &'static str,
    /// Short family name shown on the availability row ("NVENC", "AMF", ...).
    pub short: &'static str,
    /// True for hardware encoders (GPU), false for CPU encoders.
    pub hardware: bool,
    /// Video codec this backend produces. A codec's list is filtered by it.
    pub video: VideoCodec,
    /// Rate-control/preset semantics shared by every codec of this encoder.
    pub family: EncoderFamily,
    pub(super) medium: &'static [&'static str],
    pub(super) high: &'static [&'static str],
    pub(super) low: &'static [&'static str],
}

impl Backend {
    /// Optional pace-hint localization key shown inline after this encoder's
    /// name. Software x264 is notably slower than the hardware rows above it;
    /// this is a quiet guideline only and never changes probing, ordering or
    /// encoder arguments.
    pub fn speed_note(&self) -> Option<&'static str> {
        match self.key {
            "h264_cpu" => Some("encoder_note_low_speed"),
            _ => None,
        }
    }

    pub fn runs_two_pass(&self) -> bool {
        self.family.runs_two_pass()
    }
}

/// AV1 backends in fixed preference order. Kept under its original name and
/// argument-list shape so the legacy AV1 tests continue to pin the tiers;
/// `family` records the encoder semantics shared with the other codecs.
pub static ENCODER_BACKENDS: &[Backend] = &[
    Backend {
        key: "nvidia",
        label: "NVIDIA GPU (NVENC)",
        codec: "av1_nvenc",
        short: "NVENC",
        hardware: true,
        video: VideoCodec::Av1,
        family: EncoderFamily::Nvenc,
        medium: &["-preset", "p7", "-rc", "vbr", "-cq", "28", "-b:v", "0", "-tune", "hq"],
        high: &["-preset", "p7", "-rc", "vbr", "-cq", "22", "-b:v", "0", "-tune", "hq"],
        low: &["-preset", "p7", "-rc", "vbr", "-cq", "34", "-b:v", "0", "-tune", "hq"],
    },
    Backend {
        key: "amd",
        label: "AMD GPU (AMF)",
        codec: "av1_amf",
        short: "AMF",
        hardware: true,
        video: VideoCodec::Av1,
        family: EncoderFamily::Amf,
        medium: &["-quality", "quality", "-rc", "cqp", "-qp_i", "28", "-qp_p", "28"],
        high: &["-quality", "quality", "-rc", "cqp", "-qp_i", "22", "-qp_p", "22"],
        low: &["-quality", "quality", "-rc", "cqp", "-qp_i", "34", "-qp_p", "34"],
    },
    Backend {
        key: "intel",
        label: "Intel iGPU (QSV)",
        codec: "av1_qsv",
        short: "QSV",
        hardware: true,
        video: VideoCodec::Av1,
        family: EncoderFamily::Qsv,
        // QSV numbers its presets in the opposite direction: 7 is VERYFAST
        // and 1 is VERYSLOW. Keep the legacy rate-control tiers, but do not
        // ask an explicitly chosen hardware encoder for its fastest mode.
        medium: &["-preset", QSV_PRESET_VERYSLOW, "-global_quality", "28"],
        high: &["-preset", QSV_PRESET_VERYSLOW, "-global_quality", "22"],
        low: &["-preset", QSV_PRESET_VERYSLOW, "-global_quality", "34"],
    },
    Backend {
        key: "cpu",
        label: "CPU (SVT-AV1)",
        codec: "libsvtav1",
        short: "SVT-AV1",
        hardware: false,
        video: VideoCodec::Av1,
        family: EncoderFamily::SvtAv1,
        medium: &["-preset", "6", "-crf", "30"],
        high: &["-preset", "6", "-crf", "24"],
        low: &["-preset", "6", "-crf", "36"],
    },
    Backend {
        // The bundled gyan.dev "essentials" build carries every hardware AV1
        // encoder and libaom-av1, but not libsvtav1. Listing both means the
        // bundled build has a working CPU path while a full ffmpeg keeps
        // getting SVT-AV1 because it is probed first.
        key: "cpu_aom",
        label: "CPU (libaom AV1)",
        codec: "libaom-av1",
        short: "libaom",
        hardware: false,
        video: VideoCodec::Av1,
        family: EncoderFamily::Aom,
        medium: &["-cpu-used", "6", "-crf", "30"],
        high: &["-cpu-used", "6", "-crf", "24"],
        low: &["-cpu-used", "6", "-crf", "36"],
    },
];

/// Every backend the app knows, grouped by video codec in preference order.
/// AV1 comes first and reuses the legacy table above verbatim.
pub static ALL_BACKENDS: &[Backend] = &[
    ENCODER_BACKENDS[0],
    ENCODER_BACKENDS[1],
    ENCODER_BACKENDS[2],
    ENCODER_BACKENDS[3],
    ENCODER_BACKENDS[4],
    // ---------------------------------------------------------------- H.264 / AVC
    Backend {
        key: "h264_nvidia",
        label: "NVIDIA GPU (NVENC)",
        codec: "h264_nvenc",
        short: "NVENC",
        hardware: true,
        video: VideoCodec::H264,
        family: EncoderFamily::Nvenc,
        medium: &["-preset", "p7", "-rc", "vbr", "-cq", "28", "-b:v", "0", "-tune", "hq"],
        high: &["-preset", "p7", "-rc", "vbr", "-cq", "22", "-b:v", "0", "-tune", "hq"],
        low: &["-preset", "p7", "-rc", "vbr", "-cq", "34", "-b:v", "0", "-tune", "hq"],
    },
    Backend {
        key: "h264_amd",
        label: "AMD GPU (AMF)",
        codec: "h264_amf",
        short: "AMF",
        hardware: true,
        video: VideoCodec::H264,
        family: EncoderFamily::Amf,
        medium: &["-quality", "quality", "-rc", "cqp", "-qp_i", "28", "-qp_p", "28", "-qp_b", "28"],
        high: &["-quality", "quality", "-rc", "cqp", "-qp_i", "22", "-qp_p", "22", "-qp_b", "22"],
        low: &["-quality", "quality", "-rc", "cqp", "-qp_i", "34", "-qp_p", "34", "-qp_b", "34"],
    },
    Backend {
        key: "h264_intel",
        label: "Intel iGPU (QSV)",
        codec: "h264_qsv",
        short: "QSV",
        hardware: true,
        video: VideoCodec::H264,
        family: EncoderFamily::Qsv,
        // Bundled FFmpeg numbers h264_qsv presets 7=veryfast … 1=veryslow.
        // The old "7" was therefore the lowest-quality preset, not the best.
        // Real 1080p HDR review: the old medium produced obvious smearing and
        // VMAF 90.7; veryslow + lookahead and these measured tiers restore
        // detail. Lookahead is only 10 frames (~31 MB NV12 surfaces at 1080p)
        // and buys nearly the same quality as depth 40. Medium is deliberately
        // stronger than the old high tier so the untouched default is safe.
        medium: &["-preset", QSV_PRESET_VERYSLOW, "-global_quality", "22", "-look_ahead", "1", "-look_ahead_depth", "10"],
        high: &["-preset", QSV_PRESET_VERYSLOW, "-global_quality", "18", "-look_ahead", "1", "-look_ahead_depth", "10"],
        low: &["-preset", QSV_PRESET_VERYSLOW, "-global_quality", "28", "-look_ahead", "1", "-look_ahead_depth", "10"],
    },
    Backend {
        key: "h264_cpu",
        label: "CPU (libx264)",
        codec: "libx264",
        short: "x264",
        hardware: false,
        video: VideoCodec::H264,
        family: EncoderFamily::X264,
        medium: &["-preset", "medium", "-crf", "23"],
        high: &["-preset", "medium", "-crf", "18"],
        low: &["-preset", "medium", "-crf", "28"],
    },
    // ---------------------------------------------------------------- H.265 / HEVC
    Backend {
        key: "hevc_nvidia",
        label: "NVIDIA GPU (NVENC)",
        codec: "hevc_nvenc",
        short: "NVENC",
        hardware: true,
        video: VideoCodec::Hevc,
        family: EncoderFamily::Nvenc,
        medium: &["-preset", "p7", "-rc", "vbr", "-cq", "28", "-b:v", "0", "-tune", "hq"],
        high: &["-preset", "p7", "-rc", "vbr", "-cq", "22", "-b:v", "0", "-tune", "hq"],
        low: &["-preset", "p7", "-rc", "vbr", "-cq", "34", "-b:v", "0", "-tune", "hq"],
    },
    Backend {
        key: "hevc_amd",
        label: "AMD GPU (AMF)",
        codec: "hevc_amf",
        short: "AMF",
        hardware: true,
        video: VideoCodec::Hevc,
        family: EncoderFamily::Amf,
        medium: &["-quality", "quality", "-rc", "cqp", "-qp_i", "28", "-qp_p", "28"],
        high: &["-quality", "quality", "-rc", "cqp", "-qp_i", "22", "-qp_p", "22"],
        low: &["-quality", "quality", "-rc", "cqp", "-qp_i", "34", "-qp_p", "34"],
    },
    Backend {
        key: "hevc_intel",
        label: "Intel iGPU (QSV)",
        codec: "hevc_qsv",
        short: "QSV",
        hardware: true,
        video: VideoCodec::Hevc,
        family: EncoderFamily::Qsv,
        // Same reversed QSV preset numbering as H.264. HEVC needs fewer bits
        // for the same reviewed quality; these tiers were measured on HDR→SDR
        // 1080p output with VMAF/PSNR/SSIM rather than copied from H.264.
        medium: &["-preset", QSV_PRESET_VERYSLOW, "-global_quality", "24", "-look_ahead", "1", "-look_ahead_depth", "10"],
        high: &["-preset", QSV_PRESET_VERYSLOW, "-global_quality", "20", "-look_ahead", "1", "-look_ahead_depth", "10"],
        low: &["-preset", QSV_PRESET_VERYSLOW, "-global_quality", "28", "-look_ahead", "1", "-look_ahead_depth", "10"],
    },
    Backend {
        key: "hevc_cpu",
        label: "CPU (libx265)",
        codec: "libx265",
        short: "x265",
        hardware: false,
        video: VideoCodec::Hevc,
        family: EncoderFamily::X265,
        // libx265's default B-frame reordering loses frames at `-f segment`
        // boundaries (about three per cut, with a gap in the segment list).
        // Disabling B-frames keeps the same GOP length and frame-exact
        // segmentation; verified against single-pass libx265 output.
        medium: &["-preset", "medium", "-crf", "26", "-x265-params", "bframes=0"],
        high: &["-preset", "medium", "-crf", "22", "-x265-params", "bframes=0"],
        low: &["-preset", "medium", "-crf", "32", "-x265-params", "bframes=0"],
    },
    // ---------------------------------------------------------------- VP9 (CPU)
    Backend {
        key: "vp9_cpu",
        label: "CPU (libvpx-vp9)",
        codec: "libvpx-vp9",
        short: "libvpx",
        hardware: false,
        video: VideoCodec::Vp9,
        family: EncoderFamily::Vp9,
        medium: &["-row-mt", "1", "-deadline", "good", "-cpu-used", "2", "-crf", "31", "-b:v", "0"],
        high: &["-row-mt", "1", "-deadline", "good", "-cpu-used", "2", "-crf", "24", "-b:v", "0"],
        low: &["-row-mt", "1", "-deadline", "good", "-cpu-used", "2", "-crf", "38", "-b:v", "0"],
    },
    // ---------------------------------------------------------------- Apple ProRes (CPU)
    Backend {
        key: "prores_cpu",
        label: "CPU (prores_ks)",
        codec: "prores_ks",
        short: "ProRes",
        hardware: false,
        video: VideoCodec::ProRes,
        family: EncoderFamily::ProRes,
        medium: &[],
        high: &[],
        low: &[],
    },
];

pub fn backend_by_key(key: &str) -> Option<&'static Backend> {
    ALL_BACKENDS.iter().find(|b| b.key == key)
}

/// Backends that can produce one video codec, in preference order. Hardware
/// entries come first and are only selectable after a real trial run passes.
pub fn backends_for(video: VideoCodec) -> impl Iterator<Item = &'static Backend> {
    ALL_BACKENDS.iter().filter(move |b| b.video == video)
}

pub fn first_backend_for(video: VideoCodec) -> &'static Backend {
    backends_for(video).next().unwrap_or(&ALL_BACKENDS[0])
}

// ------------------------------------------------------------------ video arguments

/// AAC/MP4 legacy common tail. 1.0.4's AV1 arguments include this, so the
/// original full-command builder below keeps producing them literally.
pub const COMMON_ARGS: &[&str] = &["-g", "240", "-movflags", "+faststart"];

/// Full legacy tail: GOP/faststart plus AAC at the tier's bitrate.
pub fn common_tail(quality: Quality) -> Vec<String> {
    let mut tail: Vec<String> = COMMON_ARGS.iter().map(|s| s.to_string()).collect();
    tail.extend([
        "-c:a".to_string(),
        "aac".to_string(),
        "-b:a".to_string(),
        format!("{}k", audio_kbps(quality)),
    ]);
    tail
}

/// Rate-control arguments for one lossy quality tier. ProRes is intra-only
/// and profile-driven; its arguments come from `prores_args` instead.
pub fn quality_args(backend: &Backend, quality: Quality) -> &'static [&'static str] {
    if backend.video == VideoCodec::ProRes {
        return &[];
    }
    match quality {
        Quality::High => backend.high,
        Quality::Medium => backend.medium,
        Quality::Low => backend.low,
    }
}

fn prores_args(profile: ProResProfile) -> Vec<String> {
    vec![
        "-profile:v".into(),
        profile.ffmpeg_profile().into(),
        "-vendor".into(),
        "apl0".into(),
        "-pix_fmt".into(),
        profile.pixel_format().into(),
    ]
}

/// The `-vf scale` filter for a resolution preset, or `None` to keep the source.
pub fn scale_filter(resolution: Resolution) -> Option<String> {
    let (width, height) = resolution.size()?;
    // min(iw, W) / min(ih, H) caps the box at both the target and the source so
    // the filter can only shrink. decrease fits inside that box without
    // distorting, force_divisible_by=2 keeps both sides even for yuv420p.
    Some(format!(
        "scale=w='min({width},iw)':h='min({height},ih)':force_original_aspect_ratio=decrease:force_divisible_by=2:flags=lanczos"
    ))
}

/// Legacy single-pass full argument list (AV1 + AAC + MP4 flags). The engine
/// uses the staged builders below; these stay literally as 1.0.4 produced them.
pub fn build_ffmpeg_args(backend_key: &str, quality: Quality, resolution: Resolution) -> Vec<String> {
    let backend = backend_by_key(backend_key).unwrap_or(&ENCODER_BACKENDS[0]);
    let mut args: Vec<String> = vec!["-c:v".into(), backend.codec.into()];
    args.extend(quality_args(backend, quality).iter().map(|s| s.to_string()));
    if let Some(vf) = scale_filter(resolution) {
        args.push("-vf".into());
        args.push(vf);
    }
    args.extend(common_tail(quality));
    args
}

/// Video-only arguments for the staged encode run: codec, codec-specific rate
/// control or ProRes profile, optional resize filter, and the fixed GOP
/// length. Audio is encoded once separately; faststart belongs to final
/// assembly, so neither appears here.
pub fn build_video_args_for(
    backend_key: &str,
    quality: Quality,
    prores_profile: ProResProfile,
    resolution: Resolution,
) -> Vec<String> {
    let backend = backend_by_key(backend_key).unwrap_or(&ENCODER_BACKENDS[0]);
    let mut args: Vec<String> = vec!["-c:v".into(), backend.codec.into()];
    if backend.video == VideoCodec::ProRes {
        args.extend(prores_args(prores_profile));
    } else {
        args.extend(quality_args(backend, quality).iter().map(|s| s.to_string()));
    }
    if let Some(vf) = scale_filter(resolution) {
        args.push("-vf".into());
        args.push(vf);
    }
    args.extend(["-g".into(), "240".into()]);
    args
}

/// Shared non-rate-control tail for one staged run of a template: GOP length,
/// faststart only for ISO-BMFF containers, and the audio codec arguments (the
/// `-vn` marker belongs to the audio pass and is omitted here). For AV1→MP4
/// with AAC this is literally the 1.0.4 `common_tail`.
pub fn staged_common_args(template: &OutputTemplate, quality: Quality) -> Vec<String> {
    let mut args: Vec<String> = vec!["-g".into(), "240".into()];
    if template.container.faststart() {
        args.extend(["-movflags".into(), "+faststart".into()]);
    }
    args.extend(audio_encode_args_for(template.audio, quality).into_iter().skip(1));
    args
}

/// 1.0.4-compatible entry point: lossy tiers for any codec, default ProRes
/// profile when a ProRes backend key is supplied.
pub fn build_video_args(backend_key: &str, quality: Quality, resolution: Resolution) -> Vec<String> {
    build_video_args_for(backend_key, quality, ProResProfile::DEFAULT, resolution)
}

/// The rate-control knob for one tier, as a short human label for the UI.
pub fn knob_summary(backend_key: &str, quality: Quality) -> String {
    knob_summary_for(backend_key, quality, ProResProfile::DEFAULT)
}

/// Bundled FFmpeg's numeric QSV preset names. Keeping the number-to-meaning
/// mapping here means the UI can never advertise "veryslow" for a "7".
fn qsv_preset_label(value: &str) -> String {
    match value {
        "1" => "veryslow".into(),
        "2" => "slower".into(),
        "3" => "slow".into(),
        "4" => "medium".into(),
        "5" => "fast".into(),
        "6" => "faster".into(),
        "7" => "veryfast".into(),
        other => format!("preset {other}"),
    }
}

/// Human label for the active rate-control knob, read from the exact
/// arguments `build_video_args_for` produces. Nothing here is keyed by backend
/// name or hard-codes a value: changing a tier table changes its summary with
/// it, so the card can never keep advertising a preset that is no longer sent.
pub fn knob_summary_for(backend_key: &str, quality: Quality, prores_profile: ProResProfile) -> String {
    let backend = backend_by_key(backend_key).unwrap_or(&ENCODER_BACKENDS[0]);
    if backend.family == EncoderFamily::ProRes {
        return match prores_profile {
            ProResProfile::Proxy | ProResProfile::Lt | ProResProfile::Standard | ProResProfile::Hq => "10-bit 4:2:2".to_string(),
            ProResProfile::Four4444 | ProResProfile::Four4444Xq => "12-bit 4:4:4".to_string(),
        };
    }
    let args = build_video_args_for(backend.key, quality, prores_profile, Resolution::Source);
    let value = |flag: &str| -> &str {
        args.windows(2).find(|pair| pair[0] == flag).map(|pair| pair[1].as_str()).unwrap_or("")
    };
    match backend.family {
        EncoderFamily::Nvenc => format!("CQ {} · {} · {}", value("-cq"), value("-rc").to_uppercase(), value("-preset").to_uppercase()),
        EncoderFamily::Amf => format!("QP {} · {}", value("-qp_i"), value("-rc").to_uppercase()),
        EncoderFamily::Qsv => {
            let mut text = format!("Global Q {} · {}", value("-global_quality"), qsv_preset_label(value("-preset")));
            if value("-look_ahead") == "1" {
                text.push_str(" + lookahead");
            }
            text
        }
        EncoderFamily::X264 | EncoderFamily::X265 => format!("CRF {} · preset {}", value("-crf"), value("-preset")),
        EncoderFamily::Vp9 => format!("CRF {} · cpu-used {}", value("-crf"), value("-cpu-used")),
        EncoderFamily::SvtAv1 => format!("CRF {} · Preset {}", value("-crf"), value("-preset")),
        EncoderFamily::Aom => format!("CRF {} · cpu-used {}", value("-crf"), value("-cpu-used")),
        EncoderFamily::ProRes => unreachable!("handled above"),
    }
}
