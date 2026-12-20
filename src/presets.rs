//! Encoder backends, quality tiers and output resolution presets.
//!
//! Video arguments are byte-for-byte the same as the Python 1.0.2
//! implementation. `tests/core.rs` locks them down. AAC audio follows the
//! quality tier; 1.0.2 fixed it at 128k, which is still the Medium value.

pub const COMMON_ARGS: &[&str] = &["-g", "240", "-movflags", "+faststart"];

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

/// How finished files are named inside the chosen output folder. Original is
/// the plain `<source base>.mp4`; RandomSuffix appends a hyphen and four
/// lowercase letters. The effective mode can be forced to RandomSuffix while
/// the output folder is also the source folder of an unfinished task.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileNameMode {
    Original,
    RandomSuffix,
}

impl FileNameMode {
    pub const ALL: [FileNameMode; 2] = [FileNameMode::Original, FileNameMode::RandomSuffix];
    pub const DEFAULT: FileNameMode = FileNameMode::Original;

    pub fn key(self) -> &'static str {
        match self {
            FileNameMode::Original => "original",
            FileNameMode::RandomSuffix => "random_suffix",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        match key {
            "original" => Some(FileNameMode::Original),
            "random_suffix" => Some(FileNameMode::RandomSuffix),
            _ => None,
        }
    }

    pub fn label_key(self) -> &'static str {
        match self {
            FileNameMode::Original => "file_name_original",
            FileNameMode::RandomSuffix => "file_name_random_suffix",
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

#[derive(Clone, Copy, Debug)]
pub struct Backend {
    pub key: &'static str,
    pub label: &'static str,
    pub codec: &'static str,
    /// Short family name shown on the availability row ("NVENC", "AMF", ...).
    pub short: &'static str,
    /// True for hardware encoders (GPU), false for CPU encoders.
    pub hardware: bool,
    medium: &'static [&'static str],
    high: &'static [&'static str],
    low: &'static [&'static str],
}

/// Acceleration backends, in preference order: the first available one is
/// picked at startup.
pub static ENCODER_BACKENDS: &[Backend] = &[
    Backend {
        key: "nvidia",
        label: "NVIDIA GPU (NVENC)",
        codec: "av1_nvenc",
        short: "NVENC",
        hardware: true,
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
        medium: &["-preset", "7", "-global_quality", "28"],
        high: &["-preset", "7", "-global_quality", "22"],
        low: &["-preset", "7", "-global_quality", "34"],
    },
    Backend {
        key: "cpu",
        label: "CPU (SVT-AV1)",
        codec: "libsvtav1",
        short: "SVT-AV1",
        hardware: false,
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
        medium: &["-cpu-used", "6", "-crf", "30"],
        high: &["-cpu-used", "6", "-crf", "24"],
        low: &["-cpu-used", "6", "-crf", "36"],
    },
];

pub fn backend_by_key(key: &str) -> Option<&'static Backend> {
    ENCODER_BACKENDS.iter().find(|b| b.key == key)
}

/// AAC audio bitrate in kbps for one quality tier. Audio follows the tier:
/// High gets a clearer track, Low a lighter one; Medium keeps the original 128.
pub fn audio_kbps(quality: Quality) -> &'static str {
    match quality {
        Quality::High => "192",
        Quality::Medium => "128",
        Quality::Low => "96",
    }
}

/// Full ffmpeg tail shared by every backend at one quality tier: the common
/// GOP/container flags followed by AAC audio at the tier's bitrate.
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

/// Encoder arguments for one quality tier; unknown keys fall back to medium.
pub fn quality_args(backend: &Backend, quality: Quality) -> &'static [&'static str] {
    match quality {
        Quality::High => backend.high,
        Quality::Medium => backend.medium,
        Quality::Low => backend.low,
    }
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

/// Full encoder argument list for a backend key, quality tier and resolution.
/// Unknown keys fall back exactly like 1.0.2 did (backend -> nvidia).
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

/// Video-only arguments for a resumable encode run. Same codec, rate-control
/// arguments and resize filter as [`build_ffmpeg_args`], plus the fixed GOP
/// length. Audio is encoded once separately; `faststart` belongs to the final
/// remux, so neither appears in an intermediate video segment.
pub fn build_video_args(backend_key: &str, quality: Quality, resolution: Resolution) -> Vec<String> {
    let backend = backend_by_key(backend_key).unwrap_or(&ENCODER_BACKENDS[0]);
    let mut args: Vec<String> = vec!["-c:v".into(), backend.codec.into()];
    args.extend(quality_args(backend, quality).iter().map(|s| s.to_string()));
    if let Some(vf) = scale_filter(resolution) {
        args.push("-vf".into());
        args.push(vf);
    }
    args.extend(["-g".into(), "240".into()]);
    args
}

/// Arguments for the one uninterrupted AAC pass. The bitrate follows the
/// quality tier through [`audio_kbps`], the same value as the classic tail.
pub fn audio_encode_args(quality: Quality) -> Vec<String> {
    vec![
        "-vn".into(),
        "-c:a".into(),
        "aac".into(),
        "-b:a".into(),
        format!("{}k", audio_kbps(quality)),
    ]
}

/// The rate-control knob for one tier, as a short human label for the UI.
pub fn knob_summary(backend_key: &str, quality: Quality) -> String {
    let args = build_ffmpeg_args(backend_key, quality, Resolution::Source);
    let value_of = |flag: &str| -> String {
        args.iter()
            .position(|a| a == flag)
            .and_then(|i| args.get(i + 1))
            .cloned()
            .unwrap_or_default()
    };
    match backend_key {
        "nvidia" => format!("CQ {} · VBR · P7", value_of("-cq")),
        "amd" => format!("QP {} · CQP", value_of("-qp_i")),
        "intel" => format!("Global Q {} · Preset 7", value_of("-global_quality")),
        "cpu" => format!("CRF {} · Preset 6", value_of("-crf")),
        "cpu_aom" => format!("CRF {} · cpu-used 6", value_of("-crf")),
        _ => String::new(),
    }
}