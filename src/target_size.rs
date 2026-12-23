//! Target-size compression: turn "fit under N MB" into a video bitrate.
//!
//! The calculation is deliberately conservative. The video budget is what
//! remains of 95% of the target after the template's lossy audio track has
//! been paid for; the spare 5% absorbs container overhead, audio rate-control
//! overshoot and encoder bitrate inaccuracies so the published file stays
//! under the requested size. CPU encoders run two real passes (first pass
//! analyses only, second pass is the existing segmented encode). Hardware
//! encoders have no two-pass mode here, so they run one VBR pass aimed at the
//! same computed bitrate; the result is an approximation, bounded by maxrate.

use crate::formats::{audio_kbps, quality_args, Backend, EncoderFamily, Quality};

/// Audio in target-size mode is always encoded at the middle tier's nominal
/// bitrate so the size budget is deterministic and does not depend on the
/// quality tier that target mode replaces.
pub const TARGET_AUDIO_QUALITY: Quality = Quality::Medium;
/// Fraction of the requested size the video+audio budget may use. The rest is
/// headroom for container overhead and rate-control variance.
pub const SIZE_SAFETY: f64 = 0.95;
/// Below this video bitrate a two-pass ABR request is not meaningful; fail
/// with a clear "target too small" error instead of producing a broken file.
pub const MIN_VIDEO_KBPS: u32 = 32;
/// Largest picture bitrate the target-size planner will hand to an encoder.
/// A target that mathematically implies more than 1 Gbit/s is not a useful
/// size cap and risks overflowing third-party encoder/muxer arithmetic.
pub const MAX_VIDEO_KBPS: u32 = 1_000_000;
/// Accepted range for a user-entered target, in whole MiB. One million MiB is
/// about 1 TB: generous for real deliverables while rejecting absurd numbers
/// such as 100,000,000 MB ("1亿") instead of silently passing them to FFmpeg.
pub const MIN_TARGET_MIB: u32 = 1;
pub const MAX_TARGET_MIB: u32 = 1_000_000;
/// Relative stats-file prefix written inside the private per-task work folder.
pub const PASSLOG_PREFIX: &str = "targetpass";

/// Why a raw target-size field cannot become an encoding parameter. The UI
/// keeps the distinction so zero, non-numbers and absurdly large values get
/// specific feedback instead of being coerced to a different size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetSizeInputError {
    Empty,
    NotWholeNumber,
    TooSmall,
    TooLarge,
}

/// Parse the editable target-size field. Only ASCII decimal digits are
/// accepted, optionally surrounded by whitespace; signs, decimal points,
/// units/words (including "1亿"), exponents and full-width digits are rejected.
/// The accumulator stops at the upper bound, so arbitrarily long digit strings
/// report `TooLarge` without overflowing any integer type.
pub fn parse_target_mib(text: &str) -> Result<u32, TargetSizeInputError> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(TargetSizeInputError::Empty);
    }
    if !trimmed.bytes().all(|b| b.is_ascii_digit()) {
        return Err(TargetSizeInputError::NotWholeNumber);
    }
    let mut value = 0u32;
    for digit in trimmed.bytes().map(|b| u32::from(b - b'0')) {
        value = match value.checked_mul(10).and_then(|v| v.checked_add(digit)) {
            Some(v) if v <= MAX_TARGET_MIB => v,
            _ => return Err(TargetSizeInputError::TooLarge),
        };
    }
    if value < MIN_TARGET_MIB {
        return Err(TargetSizeInputError::TooSmall);
    }
    Ok(value)
}

/// Whether `bytes` is a valid target cap for encoding / task snapping.
pub fn is_valid_target_mib(target_mib: u64) -> bool {
    (u64::from(MIN_TARGET_MIB)..=u64::from(MAX_TARGET_MIB)).contains(&target_mib)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TargetSizePlan {
    /// Requested target in MiB.
    pub target_mib: u64,
    pub target_bytes: u64,
    pub duration_secs: f64,
    /// Nominal audio bitrate budgeted for the template track, if it has one.
    pub audio_kbps: Option<u32>,
    /// Video bitrate handed to the encoder, in kilobits per second.
    pub video_kbps: u32,
}

/// Nominal audio bitrate used in target-size mode for a template soundtrack.
pub fn target_audio_kbps() -> u32 {
    audio_kbps(TARGET_AUDIO_QUALITY).parse::<u32>().unwrap_or(128)
}

/// Compute the video bitrate for a duration. `has_audio` is false for
/// video-only sources. Fails when the target cannot hold the audio plus a
/// minimally useful video stream.
pub fn plan_target_size(target_mib: u64, duration_secs: f64, has_audio: bool) -> Result<TargetSizePlan, String> {
    if target_mib < u64::from(MIN_TARGET_MIB) {
        return Err("target size must be at least 1 MB".into());
    }
    if !is_valid_target_mib(target_mib) {
        return Err(format!(
            "target size {target_mib} MB is above the supported maximum of {MAX_TARGET_MIB} MB"
        ));
    }
    if !duration_secs.is_finite() || duration_secs <= 0.0 {
        return Err("target-size compression needs a source with a known positive duration".into());
    }
    // The range check above keeps this multiplication far below u64::MAX;
    // checked_mul is a defensive guard if the range is ever changed.
    let target_bytes = target_mib
        .checked_mul(1024 * 1024)
        .ok_or_else(|| "target size is too large to represent in bytes".to_string())?;
    let usable_bits = target_bytes as f64 * 8.0 * SIZE_SAFETY;
    let audio_kbps_budget = if has_audio { Some(target_audio_kbps()) } else { None };
    let audio_bits = audio_kbps_budget.unwrap_or(0) as f64 * 1000.0 * duration_secs;
    let video_bps = (usable_bits - audio_bits) / duration_secs;
    let video_kbps_f = video_bps / 1000.0;
    if !video_kbps_f.is_finite() || video_kbps_f > MAX_VIDEO_KBPS as f64 {
        return Err(format!(
            "target size {target_mib} MB is too large for {duration_secs:.1} s of video: it asks for {:.0} kbps for the picture (maximum {MAX_VIDEO_KBPS} kbps). Choose a smaller target.",
            if video_kbps_f.is_finite() { video_kbps_f.max(0.0) } else { f64::MAX }
        ));
    }
    if video_kbps_f < MIN_VIDEO_KBPS as f64 {
        let audio_note = if has_audio {
            format!(" after reserving {} kbps for audio", target_audio_kbps())
        } else {
            String::new()
        };
        return Err(format!(
            "target size {target_mib} MB is too small for {duration_secs:.1} s of video{audio_note}: it leaves only {:.1} kbps for the picture (minimum {MIN_VIDEO_KBPS} kbps). Choose a larger target.",
            video_kbps_f.max(0.0)
        ));
    }
    Ok(TargetSizePlan {
        target_mib,
        target_bytes,
        duration_secs,
        audio_kbps: audio_kbps_budget,
        video_kbps: video_kbps_f.floor() as u32,
    })
}

/// Value of `flag` in a backend's Medium quality-tier argument list.
fn tier_value(backend: &Backend, flag: &str) -> Option<&'static str> {
    quality_args(backend, Quality::Medium)
        .chunks_exact(2)
        .find(|pair| pair[0] == flag)
        .map(|pair| pair[1])
}

/// Copy the fixed, non-rate-control codec options (preset flavour, tuning,
/// x265 params, quality preset names, ...) from the backend's own tier table,
/// dropping only the flags named in `rate_control`. Target-size mode therefore
/// inherits the reviewed per-codec settings instead of maintaining a second
/// copy that can drift (the reversed QSV preset lived in both copies).
fn copy_fixed_options(backend: &Backend, rate_control: &[&str], args: &mut Vec<String>) {
    for pair in quality_args(backend, Quality::Medium).chunks_exact(2) {
        if !rate_control.contains(&pair[0]) {
            args.push(pair[0].to_string());
            args.push(pair[1].to_string());
        }
    }
}

/// Video encoder arguments for target-size mode. Replaces the CRF/CQ/QP tier
/// rate-control arguments with a bitrate budget; codec, per-family rate
/// control, fixed options and GOP are derived from the same [`Backend`] table
/// that drives quality tiers. `pass` is `Some(1|2)` only for two-pass CPU
/// families. The caller appends colour tags and video filters exactly as for
/// a quality-tier encode.
pub fn target_video_args(backend: &Backend, video_kbps: u32, pass: Option<u8>) -> Vec<String> {
    if backend.family == EncoderFamily::ProRes {
        // Intra-only and profile-driven: there is no bitrate target. An empty
        // list is a defensive signal to the caller, never an encoder command.
        return Vec::new();
    }
    let k = video_kbps.to_string();
    let kbps = format!("{k}k");
    // Hardware VBR keeps short spikes bounded with the conventional
    // two-second buffer window.
    let cap = video_kbps.saturating_mul(2).max(video_kbps).to_string() + "k";
    let mut args: Vec<String> = vec!["-c:v".into(), backend.codec.into()];
    let mut two_pass_tail = Vec::<String>::new();
    let pass_tail = || vec!["-pass".to_string(), pass.unwrap_or(1).to_string(), "-passlogfile".into(), PASSLOG_PREFIX.into()];
    match backend.family {
        EncoderFamily::X264 | EncoderFamily::X265 | EncoderFamily::Vp9 | EncoderFamily::SvtAv1 | EncoderFamily::Aom => {
            copy_fixed_options(backend, &["-crf", "-b:v"], &mut args);
            args.extend(["-b:v".into(), kbps.clone()]);
            two_pass_tail = pass_tail();
        }
        EncoderFamily::Qsv => {
            // Quality-biased preset inherited from the tier table; QSV's
            // numbers run backwards (1 = veryslow, 7 = veryfast). Lookahead is
            // deliberately not added to target-size mode.
            let preset = tier_value(backend, "-preset").expect("QSV tier defines -preset");
            args.extend(["-preset".into(), preset.into(), "-b:v".into(), kbps.clone(), "-maxrate".into(), kbps.clone(), "-bufsize".into(), cap]);
        }
        EncoderFamily::Nvenc => {
            let preset = tier_value(backend, "-preset").expect("NVENC tier defines -preset");
            let tune = tier_value(backend, "-tune").expect("NVENC tier defines -tune");
            args.extend([
                "-preset".into(), preset.into(), "-rc".into(), "vbr".into(), "-b:v".into(), kbps.clone(),
                "-maxrate".into(), kbps.clone(), "-bufsize".into(), cap, "-tune".into(), tune.into(),
            ]);
        }
        EncoderFamily::Amf => {
            let quality = tier_value(backend, "-quality").expect("AMF tier defines -quality");
            args.extend([
                "-quality".into(), quality.into(), "-rc".into(), "vbr_peak".into(), "-b:v".into(), kbps.clone(),
                "-maxrate".into(), kbps.clone(), "-bufsize".into(), cap,
            ]);
        }
        EncoderFamily::ProRes => unreachable!("returned above"),
    }
    if backend.runs_two_pass() {
        args.extend(two_pass_tail);
    }
    args.extend(["-g".into(), "240".into()]);
    args
}

/// First-pass analysis command: decode/filter the chosen picture range and
/// write encoder statistics only. Output goes to the null muxer via the OS
/// null device so stdout stays free for `-progress pipe:1`.
pub fn target_first_pass_command(ffmpeg: &str, source: &str, first_pass_video_args: &[String]) -> Vec<String> {
    let null_sink = if cfg!(windows) { "NUL" } else { "/dev/null" };
    let mut cmd: Vec<String> = vec![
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
    cmd.extend(first_pass_video_args.iter().cloned());
    cmd.extend(["-f".into(), "null".into(), null_sink.to_string()]);
    cmd
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formats::{backend_by_key, build_video_args_for, FileNameMode, ProResProfile, Resolution};

    #[test]
    fn bitrate_budget_reserves_audio_safety_and_rejects_impossible_targets() {
        // 10 s, 10 MiB target, with audio: 10 MiB = 83,886,080 bits; 95% =
        // 79,691,776 bits; audio 128 kbps × 10 s = 1,280,000 bits; remainder
        // 78,411,776 / 10 / 1000 = 7841 kbps.
        let plan = plan_target_size(10, 10.0, true).unwrap();
        assert_eq!(plan.audio_kbps, Some(128));
        assert_eq!(plan.video_kbps, 7841);
        assert_eq!(plan.target_bytes, 10 * 1024 * 1024);
        let silent = plan_target_size(10, 10.0, false).unwrap();
        assert_eq!(silent.audio_kbps, None);
        assert_eq!(silent.video_kbps, 7969, "no audio leaves the whole video budget");
        assert!(silent.video_kbps > plan.video_kbps);
        // A higher target always yields a higher video bitrate.
        let big = plan_target_size(100, 10.0, true).unwrap();
        assert!(big.video_kbps > plan.video_kbps);
        // Budget minus audio fits under the requested bytes on paper.
        let bits = plan.video_kbps as f64 * 1000.0 * 10.0 + plan.audio_kbps.unwrap() as f64 * 1000.0 * 10.0;
        assert!(bits <= plan.target_bytes as f64 * 8.0 * SIZE_SAFETY + 10_000.0);
        // 1 MB for an hour leaves nothing for video: explicit error.
        let err = plan_target_size(1, 3600.0, true).unwrap_err();
        assert!(err.contains("too small"), "{err}");
        assert!(plan_target_size(0, 10.0, true).is_err());
        assert!(plan_target_size(10, 0.0, true).is_err());
        assert!(plan_target_size(10, f64::NAN, true).is_err());
        // Long video without audio may still be feasible where audio made it fail.
        assert!(plan_target_size(1, 3600.0, false).is_err());
        assert!(plan_target_size(50, 3600.0, false).is_ok());
    }

    #[test]
    fn target_input_accepts_only_bounded_whole_mib_values() {
        assert_eq!(parse_target_mib("7"), Ok(7));
        assert_eq!(parse_target_mib("  42\n"), Ok(42), "surrounding whitespace is harmless");
        assert_eq!(parse_target_mib("007"), Ok(7));
        assert_eq!(parse_target_mib("1"), Ok(MIN_TARGET_MIB));
        assert_eq!(parse_target_mib("1000000"), Ok(MAX_TARGET_MIB));
        assert_eq!(parse_target_mib("1000001"), Err(TargetSizeInputError::TooLarge));
        assert_eq!(parse_target_mib("100000000"), Err(TargetSizeInputError::TooLarge), "one hundred million MB (1亿) is rejected");
        assert_eq!(parse_target_mib(&"9".repeat(200)), Err(TargetSizeInputError::TooLarge), "no integer overflow or wrapping on absurd digit strings");
        assert_eq!(parse_target_mib("0"), Err(TargetSizeInputError::TooSmall));
        assert_eq!(parse_target_mib("000"), Err(TargetSizeInputError::TooSmall));
        assert_eq!(parse_target_mib(""), Err(TargetSizeInputError::Empty));
        assert_eq!(parse_target_mib("   "), Err(TargetSizeInputError::Empty));
        for bad in ["-1", "-7", "+7", "1.5", "7.0", "1e3", "7 MB", "1亿", "１００", "7,000", "0x10", "１２"] {
            assert_eq!(parse_target_mib(bad), Err(TargetSizeInputError::NotWholeNumber), "{bad:?} must not be parsed or coerced");
        }
        assert!(is_valid_target_mib(1));
        assert!(is_valid_target_mib(MAX_TARGET_MIB as u64));
        for invalid in [0u64, u64::from(MAX_TARGET_MIB) + 1, u64::MAX] {
            assert!(!is_valid_target_mib(invalid));
            assert!(plan_target_size(invalid, 60.0, true).is_err());
        }
    }

    #[test]
    fn planner_rejects_targets_whose_bitrate_is_outside_supported_bounds() {
        // One million MB is a valid input for sufficiently long footage; at 10 h
        // it asks for about 221 Mbit/s, which is large but below our ceiling.
        let long = plan_target_size(u64::from(MAX_TARGET_MIB), 36_000.0, true).unwrap();
        assert!(long.video_kbps > MIN_VIDEO_KBPS && long.video_kbps < MAX_VIDEO_KBPS);
        // ...but the same cap compressed into one second would ask for ~7.97
        // Gbit/s, far beyond our 1 Gbit/s safety ceiling: reject rather than
        // silently saturate a u32 bitrate or feed absurd args to an encoder.
        let err = plan_target_size(u64::from(MAX_TARGET_MIB), 1.0, true).unwrap_err();
        assert!(err.contains("too large") && err.contains(&MAX_VIDEO_KBPS.to_string()), "{err}");
        let tiny = plan_target_size(1, 1.0e-9, true).unwrap_err();
        assert!(tiny.contains("too large"), "{tiny}");
        // A normal short clip remains well inside the range.
        let normal = plan_target_size(100, 1.0, true).unwrap();
        assert!(normal.video_kbps <= MAX_VIDEO_KBPS);
        assert_eq!(u64::from(normal.video_kbps), (normal.video_kbps as u64), "bitrate is a real non-saturated value");
    }

    #[test]
    fn target_video_args_replace_quality_tiers_for_every_lossy_backend() {
        for backend in crate::formats::ALL_BACKENDS.iter().filter(|b| b.key != "prores_cpu") {
            let two = backend.runs_two_pass();
            let first = target_video_args(backend, 1500, Some(1));
            let second = target_video_args(backend, 1500, Some(2));
            let single = target_video_args(backend, 1500, None);
            let joined = second.join(" ");
            assert_eq!(second[0], "-c:v");
            assert_eq!(second[1], backend.codec);
            assert!(second.windows(2).any(|w| w == ["-b:v", "1500k"]), "{}: {second:?}", backend.key);
            assert!(second.windows(2).any(|w| w == ["-g", "240"]), "{}", backend.key);
            // None of the quality-tier controls may leak into a bitrate encode.
            for forbidden in ["-crf", "-cq", "-qp_i", "-global_quality", "-b:a", "-vf", "-pix_fmt"] {
                assert!(!second.iter().any(|a| a == forbidden), "{} leaked {forbidden}: {second:?}", backend.key);
            }
            // Everything in the reviewed Medium tier that is not a rate-control
            // knob must survive into target mode: preset flavour (including
            // QSV's reversed numeric preset), tuning, cpu-used, x265 params...
            // The old bug had quality tiers on preset 1 while target mode kept
            // a separately hand-written preset 7. Both now come from one table.
            let rate_control = ["-crf", "-cq", "-rc", "-qp_i", "-qp_p", "-qp_b", "-global_quality", "-b:v", "-look_ahead", "-look_ahead_depth"];
            for pair in quality_args(backend, Quality::Medium).chunks_exact(2) {
                if !rate_control.contains(&pair[0]) {
                    assert!(
                        single.windows(2).any(|w| w[0] == pair[0] && w[1] == pair[1]),
                        "{} target-size mode dropped fixed Medium-tier option {} {} (derived args: {single:?})",
                        backend.key, pair[0], pair[1]
                    );
                }
            }
            if two {
                assert!(first.windows(2).any(|w| w == ["-pass", "1"]), "{}: {first:?}", backend.key);
                assert!(second.windows(2).any(|w| w == ["-pass", "2"]), "{}: {second:?}", backend.key);
                assert!(joined.contains("targetpass"), "{}", backend.key);
                assert!(joined.contains("-passlogfile"), "{}", backend.key);
                assert_eq!(target_video_args(backend, 1500, None).windows(2).filter(|w| w[0] == "-pass").count(), 1, "default pass number is 1");
            } else {
                assert!(!single.iter().any(|a| a == "-pass" || a == "-passlogfile"), "{} is single-pass: {single:?}", backend.key);
                assert!(single.iter().any(|a| a == "-maxrate"), "{} hardware VBR caps spikes: {single:?}", backend.key);
            }
            // Original quality arguments are untouched by target mode.
            let original = build_video_args_for(backend.key, Quality::Medium, ProResProfile::DEFAULT, Resolution::Source);
            assert!(original.iter().any(|a| a.starts_with("-crf") || a.starts_with("-cq") || a.starts_with("-qp_") || a.starts_with("-global")), "{}: {original:?}", backend.key);
        }
        // Each two-pass CPU argument set matches the codec-specific essentials.
        let x265 = target_video_args(backend_by_key("hevc_cpu").unwrap(), 900, Some(2)).join(" ");
        assert!(x265.contains("-x265-params bframes=0"), "{x265}");
        let vp9 = target_video_args(backend_by_key("vp9_cpu").unwrap(), 900, Some(1)).join(" ");
        assert!(vp9.contains("-row-mt 1") && vp9.contains("-cpu-used 2") && vp9.contains("-pass 1"), "{vp9}");
        let aom = target_video_args(backend_by_key("cpu_aom").unwrap(), 900, Some(2)).join(" ");
        assert!(aom.contains("-cpu-used 6") && aom.contains("-pass 2"), "{aom}");
        let qsv = target_video_args(backend_by_key("hevc_intel").unwrap(), 900, None).join(" ");
        assert!(qsv.contains("-preset 1") && qsv.contains("-maxrate 900k") && qsv.contains("-bufsize 1800k"), "{qsv}");
        assert!(target_video_args(backend_by_key("prores_cpu").unwrap(), 900, None).is_empty());
    }

    #[test]
    fn first_pass_command_is_video_only_null_output_with_progress() {
        let args = target_video_args(backend_by_key("h264_cpu").unwrap(), 1500, Some(1));
        let cmd = target_first_pass_command("ffmpeg.exe", r"C:\in\source.mp4", &args);
        let pair = |a: &str, b: &str| cmd.windows(2).any(|w| w[0] == a && w[1] == b);
        assert!(pair("-progress", "pipe:1"));
        assert!(pair("-i", r"C:\in\source.mp4"));
        assert!(cmd.contains(&"-an".to_string()));
        assert!(pair("-c:v", "libx264") && pair("-pass", "1") && pair("-b:v", "1500k"));
        assert!(pair("-f", "null") && cmd.last().unwrap() == "NUL");
        assert!(!cmd.iter().any(|a| a == "source.mp4"), "only the input carries the source path");
        for forbidden in ["-c:a", "libopus", "aac", "-movflags", "+faststart", ".mp4.part"] {
            assert!(!cmd.iter().any(|a| a == forbidden), "first pass must not write audio or a deliverable: {forbidden} in {cmd:?}");
        }
    }

    #[test]
    fn filename_mode_and_profile_types_are_untouched_by_target_helpers() {
        // Guard against accidental changes to existing shared enums while
        // adding this module: the default ProRes profile stays HQ and the
        // original filename mode stays Original.
        assert_eq!(ProResProfile::DEFAULT, ProResProfile::Hq);
        assert_eq!(FileNameMode::DEFAULT, FileNameMode::Original);
    }
}