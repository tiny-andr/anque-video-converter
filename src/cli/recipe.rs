//! One-shot recipe parsing. Pure validation lives here; defaults stay in the
//! existing format/task types so there is no second copy of product semantics.

use std::path::Path;

use serde_json::{json, Map, Value};

use crate::formats::{backend_by_key, backends_for, template_by_id, Backend, EncoderFamily, FileNameMode, OutputTemplate, ProResProfile, Quality, Resolution, VideoCodec};
use crate::p0::AudioFormat;

use super::error::{CliError, EXIT_USAGE};
use super::inspect::probe_clip;

#[derive(Clone, Debug, Default)]
pub struct RecipeArgs {
    pub inputs: Vec<String>,
    pub kind: Option<String>,
    pub template: Option<String>,
    pub quality: Option<String>,
    pub resolution: Option<String>,
    pub prores_profile: Option<String>,
    /// Exact internal backend key for agents/advanced use (`hevc_intel`, …).
    pub backend: Option<String>,
    /// Human-facing vendor/mode choice: auto, nvidia, amd, intel or cpu.
    pub accelerator: Option<String>,
    pub target_size: Option<String>,
    pub audio_format: Option<String>,
    pub loudness: bool,
    pub copy_video: Option<bool>,
    pub out: Option<String>,
    pub name: Option<String>,
    pub custom_name: Option<String>,
    pub concurrency: Option<String>,
    pub trim: Option<String>,
    pub subtitles: Vec<String>,
    pub burn_subtitle: Option<String>,
    pub subtitle_style: Option<String>,
    pub removed_subtitles: Vec<String>,
    pub json: bool,
    pub quiet: bool,
    pub dry_run: bool,
    pub lang: Option<String>,
}

fn need_value(args: &[String], i: &mut usize, opt: &str) -> Result<String, CliError> {
    *i += 1;
    args.get(*i).cloned().ok_or_else(|| CliError::usage("missing_value", format!("{opt} needs a value")))
}

/// Parse recipe flags. `--` ends option parsing; everything after is a path.
pub fn parse_recipe_args(args: &[String]) -> Result<RecipeArgs, CliError> {
    let mut r = RecipeArgs::default();
    let mut i = 0usize;
    let mut options_done = false;
    let mut saw_copy = false;
    let mut saw_reencode = false;
    while i < args.len() {
        let raw = &args[i];
        if options_done || !raw.starts_with('-') || raw == "-" {
            r.inputs.push(raw.clone());
            i += 1;
            continue;
        }
        if raw == "--" {
            options_done = true;
            i += 1;
            continue;
        }
        let (opt, inline) = match raw.split_once('=') {
            Some((a, b)) if raw.starts_with("--") => (a.to_string(), Some(b.to_string())),
            _ => (raw.clone(), None),
        };
        let take = |i: &mut usize| -> Result<String, CliError> {
            match inline.clone() {
                Some(v) => Ok(v),
                None => need_value(args, i, &opt),
            }
        };
        match opt.as_str() {
            "--kind" => r.kind = Some(take(&mut i)?),
            "--template" => r.template = Some(take(&mut i)?),
            "--quality" => r.quality = Some(take(&mut i)?),
            "--resolution" => r.resolution = Some(take(&mut i)?),
            "--prores-profile" => r.prores_profile = Some(take(&mut i)?),
            "--backend" => r.backend = Some(take(&mut i)?),
            "--accelerator" => r.accelerator = Some(take(&mut i)?),
            "--target-size" => r.target_size = Some(take(&mut i)?),
            "--audio-format" => r.audio_format = Some(take(&mut i)?),
            "--out" => r.out = Some(take(&mut i)?),
            "--name" => r.name = Some(take(&mut i)?),
            "--custom-name" => r.custom_name = Some(take(&mut i)?),
            "--concurrency" => r.concurrency = Some(take(&mut i)?),
            "--trim" => r.trim = Some(take(&mut i)?),
            "--subtitle" => r.subtitles.push(take(&mut i)?),
            "--burn-subtitle" => r.burn_subtitle = Some(take(&mut i)?),
            "--subtitle-style" => r.subtitle_style = Some(take(&mut i)?),
            "--remove-embedded-subtitle" => r.removed_subtitles.push(take(&mut i)?),
            "--lang" => r.lang = Some(take(&mut i)?),
            "--loudness" => {
                if inline.is_some() {
                    return Err(CliError::usage("bad_flag", "--loudness takes no value"));
                }
                r.loudness = true;
            }
            "--copy-video-stream" => {
                saw_copy = true;
                r.copy_video = Some(true);
            }
            "--reencode-video" => {
                saw_reencode = true;
                r.copy_video = Some(false);
            }
            "--json" => r.json = true,
            "--quiet" => r.quiet = true,
            "--dry-run" => r.dry_run = true,
            other => {
                return Err(CliError::usage("unknown_option", format!("unknown option: {other}")).with_suggestion("use --help for supported options"));
            }
        }
        i += 1;
    }
    if saw_copy && saw_reencode {
        return Err(CliError::usage("conflicting_options", "--copy-video-stream and --reencode-video are mutually exclusive"));
    }
    Ok(r)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Convert,
    Remux,
    AudioOnly,
    VideoOnly,
    Separate,
    Merge,
}

impl Kind {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "convert" => Self::Convert,
            "remux" => Self::Remux,
            "audio-only" | "audio_only" => Self::AudioOnly,
            "video-only" | "video_only" => Self::VideoOnly,
            "separate" => Self::Separate,
            "merge" => Self::Merge,
            _ => return None,
        })
    }
    pub fn key(self) -> &'static str {
        match self {
            Self::Convert => "convert",
            Self::Remux => "remux",
            Self::AudioOnly => "audio_only",
            Self::VideoOnly => "video_only",
            Self::Separate => "separate",
            Self::Merge => "merge",
        }
    }
}

/// Human-facing encoder choices. The CLI maps these to the template's codec
/// family, so nobody has to remember `hevc_nvidia` / `h264_intel` / AV1's
/// legacy bare `nvidia` keys just to say which accelerator they want.
pub const ACCELERATORS: &[&str] = &["auto", "nvidia", "amd", "intel", "cpu"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Accelerator {
    Auto,
    Nvidia,
    Amd,
    Intel,
    Cpu,
}

impl Accelerator {
    pub fn parse(raw: &str) -> Option<Self> {
        Some(match raw.trim().to_ascii_lowercase().as_str() {
            "auto" => Self::Auto,
            "nvidia" => Self::Nvidia,
            "amd" => Self::Amd,
            "intel" => Self::Intel,
            "cpu" => Self::Cpu,
            _ => return None,
        })
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Nvidia => "nvidia",
            Self::Amd => "amd",
            Self::Intel => "intel",
            Self::Cpu => "cpu",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "automatic",
            Self::Nvidia => "NVIDIA NVENC",
            Self::Amd => "AMD AMF",
            Self::Intel => "Intel QSV",
            Self::Cpu => "CPU software",
        }
    }

    /// Reverse lookup used only to phrase recommendations: which friendly
    /// choice would request this concrete backend on its own codec?
    pub fn from_backend(backend: &Backend) -> Option<Self> {
        Some(match backend.family {
            EncoderFamily::Nvenc => Self::Nvidia,
            EncoderFamily::Amf => Self::Amd,
            EncoderFamily::Qsv => Self::Intel,
            EncoderFamily::X264 | EncoderFamily::X265 | EncoderFamily::Vp9 | EncoderFamily::SvtAv1 | EncoderFamily::Aom | EncoderFamily::ProRes => Self::Cpu,
        })
    }
}

/// Candidate backend keys for a human accelerator choice, in preference order.
/// Vendor choices have one candidate per lossy codec; AV1 `cpu` has both the
/// libsvtav1 and libaom software backends so the first *usable* one wins.
pub fn accelerator_backend_candidates(template: &'static OutputTemplate, accelerator: Accelerator) -> Result<Vec<&'static str>, CliError> {
    if accelerator == Accelerator::Auto {
        return Ok(Vec::new());
    }
    let candidates: Vec<&'static str> = backends_for(template.video)
        .filter(|b| match accelerator {
            Accelerator::Auto => false,
            Accelerator::Nvidia => b.family == EncoderFamily::Nvenc,
            Accelerator::Amd => b.family == EncoderFamily::Amf,
            Accelerator::Intel => b.family == EncoderFamily::Qsv,
            Accelerator::Cpu => !b.hardware,
        })
        .map(|b| b.key)
        .collect();
    if candidates.is_empty() {
        let message = if accelerator == Accelerator::Cpu {
            format!("{} output has no CPU software encoder available", template.video.display())
        } else {
            format!("{} output has no {} hardware encoder; use --accelerator auto or --accelerator cpu", template.video.display(), accelerator.label())
        };
        return Err(CliError::usage("accelerator_not_available", message).with_suggestion("run `encoders --json` to inspect the available backends; omit --accelerator for automatic hardware-first selection"));
    }
    Ok(candidates)
}

pub fn parse_accelerator(raw: &str) -> Result<Accelerator, CliError> {
    Accelerator::parse(raw).ok_or_else(|| {
        CliError::usage("unknown_accelerator", format!("unknown accelerator: {raw}; use auto, nvidia, amd, intel or cpu"))
            .with_suggestion("usually omit this option: auto selects working hardware first and falls back to CPU")
    })
}

/// Resolve either the human `--accelerator` alias or the advanced exact
/// `--backend` key to the canonical backend to freeze. `Ok(None)` means auto.
/// Both spellings stay allowed, but never together: one human intent, one
/// canonical backend, and all codec-family ownership stays in `formats`.
pub fn resolve_backend_choice(args: &RecipeArgs, template: &'static OutputTemplate) -> Result<Option<&'static str>, CliError> {
    if args.backend.is_some() && args.accelerator.is_some() {
        return Err(CliError::usage(
            "conflicting_options",
            "--backend and --accelerator cannot be combined; use --accelerator nvidia|amd|intel|cpu for the friendly choice, or --backend KEY only for an exact advanced key",
        ));
    }
    if let Some(raw) = &args.backend {
        if raw == "auto" {
            return Ok(None);
        }
        let backend = backend_by_key(raw)
            .ok_or_else(|| CliError::usage("unknown_backend", format!("unknown encoder backend: {raw}")).with_suggestion("encoders --json, or use --accelerator auto|nvidia|amd|intel|cpu"))?;
        if backend.video != template.video {
            return Err(CliError::usage("backend_codec_mismatch", format!("backend {raw} does not produce {}", template.video.display()))
                .with_suggestion("usually use --accelerator nvidia|amd|intel|cpu and let the template choose the exact encoder key"));
        }
        return Ok(Some(backend.key));
    }
    if let Some(raw) = &args.accelerator {
        let choice = parse_accelerator(raw)?;
        if choice == Accelerator::Auto {
            return Ok(None);
        }
        let candidates = accelerator_backend_candidates(template, choice)?;
        if candidates.len() == 1 {
            return Ok(Some(candidates[0]));
        }
        // More than one software backend for this codec (currently AV1's
        // SVT-AV1 then libaom): pick the first one that really runs here.
        let ff = super::driver::default_ffmpeg().ok_or_else(|| CliError::env("ffmpeg_unavailable", "FFmpeg is not available"))?;
        for key in candidates {
            let Some(backend) = backend_by_key(key) else { continue };
            if crate::ffmpeg::probe_backend(&ff, backend) {
                return Ok(Some(backend.key));
            }
        }
        return Err(CliError::env(
            "backend_unavailable",
            format!("no usable CPU software encoder is available for {}", template.video.display()),
        )
        .with_suggestion(format!("run `encoders --codec {} --json` to see which software encoders really work", template.video.key())));
    }
    Ok(None)
}

/// Fully resolved, validated one-shot request ready to hand to the engine.
#[derive(Clone, Debug)]
pub struct ResolvedRun {
    pub kind: Kind,
    pub params: Value,
    pub extras: Vec<Value>,
    pub paths: Vec<String>,
    pub concurrency: Option<u32>,
    pub json: bool,
    pub quiet: bool,
    pub dry_run: bool,
    pub lang: Option<String>,
}

fn parse_frame_range(text: &str) -> Result<(u64, u64), CliError> {
    let (a, b) = text
        .split_once("..")
        .ok_or_else(|| CliError::usage("bad_trim", "--trim expects START..END inclusive frame numbers"))?;
    let start = a
        .parse::<u64>()
        .map_err(|_| CliError::usage("bad_trim", format!("invalid start frame: {a}")))?;
    let end = b
        .parse::<u64>()
        .map_err(|_| CliError::usage("bad_trim", format!("invalid end frame: {b}")))?;
    if start > end {
        return Err(CliError::usage("bad_trim", "trim start frame must not be after end frame"));
    }
    if end == u64::MAX || end - start + 1 > 1_000_000 {
        return Err(CliError::usage("bad_trim", "trim range is too large"));
    }
    Ok((start, end))
}

fn applicable(ok: bool, flag: &str, why: &str) -> Result<(), CliError> {
    if ok {
        Ok(())
    } else {
        Err(CliError::usage("inapplicable_option", format!("{flag} cannot be used here: {why}")))
    }
}

/// Validate explicit options against the selected kind, then build the JSON
/// parameters understood by `HeadlessSession::apply_json`.
pub fn resolve_run(args: &RecipeArgs) -> Result<ResolvedRun, CliError> {
    let kind = match &args.kind {
        Some(k) => Kind::parse(k).ok_or_else(|| {
            CliError::usage("unknown_kind", format!("unknown task kind: {k}")).with_suggestion("convert, remux, audio-only, video-only, separate, merge")
        })?,
        None => Kind::Convert,
    };
    if args.inputs.is_empty() {
        return Err(CliError::usage("missing_input", "run needs at least one input file"));
    }
    if kind == Kind::Merge && args.inputs.len() < 2 {
        return Err(CliError::usage("merge_needs_two", "merge needs at least two input files in playback order"));
    }
    for p in &args.inputs {
        if !Path::new(p).is_file() {
            return Err(CliError::env("source_missing", format!("input is not a readable file: {p}")));
        }
    }
    let per_file_used = args.trim.is_some() || !args.subtitles.is_empty() || args.burn_subtitle.is_some() || args.subtitle_style.is_some() || !args.removed_subtitles.is_empty();
    if per_file_used && args.inputs.len() != 1 {
        return Err(CliError::usage(
            "per_file_options_need_single_input",
            "per-file trim/subtitle options are supported by `run` only for a single input; use `session` for different per-file settings",
        ));
    }

    let template = match &args.template {
        Some(id) => template_by_id(id).ok_or_else(|| CliError::usage("unknown_template", format!("unknown template: {id}")).with_suggestion("formats"))?,
        None => crate::formats::default_template(),
    };
    let quality = match &args.quality {
        Some(k) => Quality::from_key(k).ok_or_else(|| CliError::usage("unknown_quality", format!("unknown quality: {k}")))?,
        None => Quality::DEFAULT,
    };
    let resolution = match &args.resolution {
        Some(k) => Resolution::from_key(k).ok_or_else(|| CliError::usage("unknown_resolution", format!("unknown resolution: {k}")))?,
        None => Resolution::DEFAULT,
    };
    let prores_profile = match &args.prores_profile {
        Some(k) => ProResProfile::from_key(k).ok_or_else(|| CliError::usage("unknown_prores_profile", format!("unknown ProRes profile: {k}")))?,
        None => ProResProfile::DEFAULT,
    };
    let audio_format = match &args.audio_format {
        Some(k) => AudioFormat::from_key(k).ok_or_else(|| CliError::usage("unknown_audio_format", format!("unknown audio format: {k}")))?,
        None => AudioFormat::DEFAULT,
    };
    let copy_video = args.copy_video.unwrap_or(true);

    let is_prores = template.video == VideoCodec::ProRes;
    let encodes_video = match kind {
        Kind::Convert | Kind::VideoOnly | Kind::Merge => true,
        Kind::Separate => !copy_video,
        Kind::Remux | Kind::AudioOnly => false,
    };
    let audio_only = kind == Kind::AudioOnly;

    applicable(args.copy_video.is_none() || kind == Kind::Separate, "--copy-video-stream/--reencode-video", "only applies to --kind separate")?;
    applicable(!args.loudness || matches!(kind, Kind::Convert | Kind::AudioOnly | Kind::Separate), "--loudness", "only applies when audio is encoded for convert, audio-only or separate")?;
    applicable(args.audio_format.is_none() || matches!(kind, Kind::AudioOnly | Kind::Separate), "--audio-format", "only applies to audio-only or separate")?;
    applicable(args.quality.is_none() || (encodes_video && !is_prores), "--quality", if is_prores { "ProRes uses --prores-profile" } else { "only applies when lossy video is encoded" })?;
    applicable(args.prores_profile.is_none() || (is_prores && encodes_video), "--prores-profile", "only applies to a ProRes template that encodes video")?;
    applicable(args.resolution.is_none() || encodes_video, "--resolution", "only applies when video is encoded")?;
    applicable(args.target_size.is_none() || (encodes_video && !is_prores && matches!(kind, Kind::Convert | Kind::VideoOnly | Kind::Merge)), "--target-size", "only applies to full-video, video-only or merge lossy encoding (not remux, audio-only, separate or ProRes)")?;
    applicable(args.backend.is_none() || encodes_video, "--backend", "only applies when video is encoded")?;
    applicable(args.accelerator.is_none() || encodes_video, "--accelerator", "only applies when video is encoded; remux, audio-only and copy-video do not run a video encoder")?;
    applicable(args.subtitle_style.is_none() || args.burn_subtitle.is_some(), "--subtitle-style", "only applies with --burn-subtitle")?;
    if args.burn_subtitle.is_some() && !args.subtitles.is_empty() {
        return Err(CliError::usage("conflicting_options", "--subtitle (soft) and --burn-subtitle (burn-in) are mutually exclusive"));
    }
    if args.burn_subtitle.is_some() {
        applicable(encodes_video && !audio_only, "--burn-subtitle", "burning needs a task whose video is actually re-encoded")?;
    }
    if !args.subtitles.is_empty() {
        applicable(!audio_only, "--subtitle", "audio-only output has no picture to soft-embed subtitles into")?;
    }
    if !args.removed_subtitles.is_empty() {
        applicable(kind == Kind::Remux, "--remove-embedded-subtitle", "only whole-file remux removes embedded subtitle streams")?;
    }

    let target_size = match &args.target_size {
        Some(raw) => {
            let n = raw.parse::<u64>().map_err(|_| CliError::usage("bad_target_size", format!("target size must be whole MiB: {raw}")))?;
            if !crate::target_size::is_valid_target_mib(n) {
                return Err(CliError::usage("bad_target_size", format!("target size must be {}..={} MiB", crate::target_size::MIN_TARGET_MIB, crate::target_size::MAX_TARGET_MIB)));
            }
            Some(n)
        }
        None => None,
    };
    let concurrency = match &args.concurrency {
        Some(raw) => {
            let n = raw.parse::<u32>().map_err(|_| CliError::usage("bad_concurrency", "--concurrency must be an integer 1..=16"))?;
            if !(1..=16).contains(&n) {
                return Err(CliError::usage("bad_concurrency", "--concurrency must be in 1..=16"));
            }
            Some(n)
        }
        None => None,
    };
    let backend = if encodes_video { resolve_backend_choice(args, template)? } else { None };
    let name_mode = match &args.name {
        Some(k) => match k.as_str() {
            "original" => FileNameMode::Original,
            "random_suffix" | "random-suffix" => FileNameMode::RandomSuffix,
            "custom" => FileNameMode::Custom,
            _ => return Err(CliError::usage("unknown_name_mode", format!("unknown name mode: {k}")).with_suggestion("original, random_suffix, custom")),
        },
        None => FileNameMode::DEFAULT,
    };
    if args.custom_name.is_some() && name_mode != FileNameMode::Custom {
        return Err(CliError::usage("inapplicable_option", "--custom-name requires --name custom"));
    }
    if name_mode == FileNameMode::Custom {
        let cleaned = crate::naming::sanitize_custom_base(args.custom_name.as_deref().unwrap_or(""));
        if cleaned.is_empty() {
            return Err(CliError::usage("missing_custom_name", "--name custom needs a non-empty --custom-name"));
        }
    }
    if name_mode == FileNameMode::Custom && matches!(kind, Kind::AudioOnly) {
        return Err(CliError::usage("inapplicable_option", "--name custom does not apply to audio-only output"));
    }

    let subtitle_style = match &args.subtitle_style {
        Some(k) => crate::subtitle_style::SubtitleStyle::from_key(k).ok_or_else(|| CliError::usage("unknown_subtitle_style", format!("unknown subtitle style: {k}"))) .map_err(|e| e)?,
        None => crate::subtitle_style::SubtitleStyle::Auto,
    };
    let mut removed: Vec<u64> = Vec::new();
    for raw in &args.removed_subtitles {
        let n = raw.parse::<u64>().map_err(|_| CliError::usage("bad_subtitle_ordinal", format!("invalid embedded subtitle ordinal: {raw}")))?;
        if n > 255 {
            return Err(CliError::usage("bad_subtitle_ordinal", "embedded subtitle ordinal must be in 0..=255"));
        }
        removed.push(n);
    }

    let mut params = Map::new();
    params.insert("template".into(), json!(template.id));
    if let Some(b) = backend {
        params.insert("backend".into(), json!(b));
    }
    if let Some(n) = target_size {
        params.insert("target_size_mib".into(), json!(n));
    }
    params.insert("quality".into(), json!(quality.key()));
    params.insert("resolution".into(), json!(resolution.key()));
    params.insert("prores_profile".into(), json!(prores_profile.key()));
    params.insert("file_name_mode".into(), json!(name_mode.key()));
    if let Some(n) = &args.custom_name {
        params.insert("custom_name".into(), json!(n));
    }
    if let Some(dir) = &args.out {
        let abs = std::path::absolute(dir).map_err(|e| CliError::env("bad_output_dir", format!("cannot resolve output dir {dir}: {e}")))?;
        params.insert("output_dir".into(), json!(abs.to_string_lossy()));
    }
    match kind {
        Kind::Convert => {
            params.insert("output_content".into(), json!("full_video"));
            params.insert("remux_only".into(), json!(false));
            params.insert("merge_sequence".into(), json!(false));
        }
        Kind::Remux => {
            params.insert("output_content".into(), json!("full_video"));
            params.insert("remux_only".into(), json!(true));
            params.insert("merge_sequence".into(), json!(false));
        }
        Kind::AudioOnly => {
            params.insert("output_content".into(), json!("audio_only"));
            params.insert("remux_only".into(), json!(false));
            params.insert("merge_sequence".into(), json!(false));
            params.insert("audio_format".into(), json!(audio_format.key()));
        }
        Kind::VideoOnly => {
            params.insert("output_content".into(), json!("video_only"));
            params.insert("remux_only".into(), json!(false));
            params.insert("merge_sequence".into(), json!(false));
        }
        Kind::Separate => {
            params.insert("output_content".into(), json!("separate"));
            params.insert("remux_only".into(), json!(false));
            params.insert("merge_sequence".into(), json!(false));
            params.insert("copy_video_stream".into(), json!(copy_video));
            params.insert("audio_format".into(), json!(audio_format.key()));
        }
        Kind::Merge => {
            params.insert("merge_sequence".into(), json!(true));
        }
    }
    if args.loudness {
        params.insert("loudness".into(), json!(true));
    }

    // Per-file extras (single input only for run).
    let mut extra_map = Map::new();
    if let Some(trim) = &args.trim {
        if matches!(kind, Kind::Remux) {
            return Err(CliError::usage("trim_in_remux", "Remux only cannot be combined with trimming"));
        }
        if kind == Kind::Separate && copy_video {
            return Err(CliError::usage("trim_in_video_copy", "copying the video stream cannot make a frame-exact cut; add --reencode-video"));
        }
        let (start, end) = parse_frame_range(trim)?;
        let ff = super::driver::default_ffmpeg().ok_or_else(|| CliError::env("ffmpeg_unavailable", "FFmpeg is not available for clip timing probe"))?;
        let meta = probe_clip(&ff, &args.inputs[0]).map_err(|e| CliError::env("clip_meta_unavailable", e))?;
        if end >= meta.total_frames {
            return Err(CliError::usage(
                "trim_out_of_range",
                format!("trim end frame {end} is outside the source (last frame is {})", meta.total_frames.saturating_sub(1)),
            ));
        }
        extra_map.insert("trim".into(), json!({"start_frame": start, "end_frame": end, "fps": meta.fps}));
    }
    if let Some(burn) = &args.burn_subtitle {
        extra_map.insert("subtitles".into(), json!([burn]));
        extra_map.insert("burn_in".into(), json!(true));
        extra_map.insert("subtitle_style".into(), json!(subtitle_style.key()));
    } else if !args.subtitles.is_empty() {
        extra_map.insert("subtitles".into(), json!(args.subtitles));
        extra_map.insert("burn_in".into(), json!(false));
    }
    if !removed.is_empty() {
        extra_map.insert("removed_subtitles".into(), json!(removed));
    }
    let extras = args.inputs.iter().map(|_| Value::Object(extra_map.clone())).collect::<Vec<_>>();

    Ok(ResolvedRun {
        kind,
        params: Value::Object(params),
        extras,
        paths: args.inputs.clone(),
        concurrency,
        json: args.json,
        quiet: args.quiet,
        dry_run: args.dry_run,
        lang: args.lang.clone(),
    })
}

/// Make sure numeric/option syntax diagnostics are stable for callers.
pub fn exit_usage() -> i32 {
    EXIT_USAGE
}
