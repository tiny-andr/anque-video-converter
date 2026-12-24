//! Read-only inspection commands and the short real-sample estimate.

use std::io::Write;
use std::path::Path;
use std::process::Stdio;

use serde_json::{json, Value};

use crate::estimate::{estimate_sample, EstimateRequest, JobCancel};
use crate::ffmpeg::{self, command_with_no_window};
use crate::formats::{self, backends_for, backend_by_key, template_by_id, AudioCodec, FileNameMode, OutputTemplate, ProResProfile, Quality, Resolution, VideoCodec};
use crate::hdr2sdr::{self, HdrTreatment};
use crate::p0::{self, AudioFormat, ClipMeta, OutputContent};
use crate::subtitles;

use super::driver::default_ffmpeg;
use super::error::CliError;

fn w(out: &mut dyn Write, args: std::fmt::Arguments) -> Result<(), CliError> {
    out.write_fmt(args).map_err(|e| CliError::env("output_failed", e.to_string()))
}

pub fn probe_clip(ffmpeg: &str, source: &str) -> Result<ClipMeta, String> {
    let mut cmd = command_with_no_window(ffmpeg);
    cmd.args(["-hide_banner", "-nostdin", "-i", source]);
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
    let out = cmd.output().map_err(|e| format!("FFmpeg could not be started: {e}"))?;
    let banner = String::from_utf8_lossy(&out.stderr);
    p0::parse_clip_meta(&banner).ok_or_else(|| "could not read clip timing metadata (video stream, frame rate or duration missing)".to_string())
}

fn banner_text(ffmpeg: &str, source: &str) -> Result<String, String> {
    let mut cmd = command_with_no_window(ffmpeg);
    cmd.args(["-hide_banner", "-nostdin", "-i", source]);
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
    let out = cmd.output().map_err(|e| format!("FFmpeg could not be started: {e}"))?;
    Ok(String::from_utf8_lossy(&out.stderr).into_owned())
}

pub fn formats(json: bool, out: &mut dyn Write) -> Result<(), CliError> {
    let templates: Vec<Value> = formats::OUTPUT_TEMPLATES
        .iter()
        .map(|t| {
            json!({
                "id": t.id,
                "label": t.label(),
                "video": t.video.key(),
                "container": t.container.key(),
                "audio": t.audio.key(),
                "extension": t.extension(),
                "recommended": t.recommended,
            })
        })
        .collect();
    let value = json!({
        "templates": templates,
        "quality": Quality::ALL.iter().map(|q| q.key()).collect::<Vec<_>>(),
        "resolution": Resolution::ALL.iter().map(|r| r.key()).collect::<Vec<_>>(),
        "prores_profile": ProResProfile::ALL.iter().map(|p| p.key()).collect::<Vec<_>>(),
        "audio_format": AudioFormat::ALL.iter().map(|f| f.key()).collect::<Vec<_>>(),
        "file_name_mode": FileNameMode::ALL.iter().map(|m| m.key()).collect::<Vec<_>>(),
        "task_kind": ["convert", "remux", "audio-only", "video-only", "separate", "merge"],
        "output_content": OutputContent::ALL.iter().map(|c| c.key()).collect::<Vec<_>>(),
        "accelerator": super::recipe::ACCELERATORS,
    });
    if json {
        w(out, format_args!("{}\n", serde_json::to_string(&value).unwrap_or_default()))
    } else {
        w(out, format_args!("Output templates (use the id with --template):\n"))?;
        for t in formats::OUTPUT_TEMPLATES {
            let star = if t.recommended { " *recommended" } else { "" };
            w(out, format_args!("  {:<12} {:<18} audio {:<10} extension {}{}\n", t.id, t.label(), t.audio.key(), t.extension(), star))?;
        }
        w(out, format_args!("Quality: high, medium, low\n"))?;
        w(out, format_args!("Resolution: source, 2160p, 1080p, 720p\n"))?;
        let profiles: Vec<&str> = ProResProfile::ALL.iter().map(|p| p.key()).collect();
        w(out, format_args!("ProRes profiles: {}\n", profiles.join(", ")))?;
        w(out, format_args!("Audio formats: m4a, mp3, flac, wav, opus\n"))?;
        w(out, format_args!("Name modes: original, random_suffix, custom\n"))?;
        w(out, format_args!("Task kinds: convert, remux, audio-only, video-only, separate, merge\n"))?;
        w(out, format_args!("Accelerators (--accelerator): auto (recommended), nvidia, amd, intel, cpu; omit for auto\n"))
    }
}

pub fn encoders(codec: Option<&str>, json: bool, out: &mut dyn Write) -> Result<(), CliError> {
    let chosen = match codec {
        Some(k) => Some(VideoCodec::from_key(k).ok_or_else(|| CliError::usage("unknown_codec", format!("unknown video codec: {k}")))?),
        None => None,
    };
    let ff = default_ffmpeg().ok_or_else(|| CliError::env("ffmpeg_unavailable", "FFmpeg is not available"))?;
    if ffmpeg::ffmpeg_version(&ff).is_empty() {
        return Err(CliError::env("ffmpeg_unavailable", format!("FFmpeg could not be started: {ff}")));
    }
    let mut rows: Vec<Value> = Vec::new();
    if let Some(c) = chosen {
        for b in backends_for(c) {
            rows.push(json!({"codec": c.key(), "key": b.key, "label": b.label, "hardware": b.hardware, "available": ffmpeg::probe_backend(&ff, b)}));
        }
    } else {
        for c in [VideoCodec::H264, VideoCodec::Hevc, VideoCodec::Av1, VideoCodec::Vp9, VideoCodec::ProRes] {
            for b in backends_for(c) {
                rows.push(json!({"codec": c.key(), "key": b.key, "label": b.label, "hardware": b.hardware, "available": ffmpeg::probe_backend(&ff, b)}));
            }
        }
    }
    if json {
        return w(out, format_args!("{}\n", json!({"ffmpeg": ff, "backends": rows})));
    }
    w(out, format_args!("FFmpeg: {ff}\n"))?;
    w(out, format_args!("Normally you do not need to choose: omit --accelerator (auto) and a working hardware encoder is preferred, then CPU.\n"))?;
    let mut shown_codec = "";
    for r in &rows {
        let codec = r["codec"].as_str().unwrap_or("");
        if codec != shown_codec {
            shown_codec = codec;
            let first = rows.iter().find(|x| x["codec"] == codec && x["available"].as_bool().unwrap_or(false));
            match first {
                Some(best) => {
                    let label = best["label"].as_str().unwrap_or("?");
                    let friendly = best["key"].as_str().and_then(backend_by_key).and_then(super::recipe::Accelerator::from_backend);
                    match friendly {
                        Some(choice) => w(out, format_args!(
                            "\nRecommended for {codec} on this PC: {label}. To request it: --accelerator {} (automatic selection already prefers it).\n",
                            choice.key()
                        ))?,
                        None => w(out, format_args!("\nRecommended for {codec} on this PC: {label}.\n"))?,
                    }
                }
                None => w(out, format_args!("\nRecommended for {codec} on this PC: none available (no encoder passed the real trial).\n"))?,
            }
        }
        let available = r["available"].as_bool().unwrap_or(false);
        let avail = if available { "available" } else { "unavailable" };
        let star = if available && shown_codec == codec && rows.iter().find(|x| x["codec"] == codec && x["available"].as_bool().unwrap_or(false)) == Some(r) { '*' } else { ' ' };
        w(out, format_args!(" {star} [{avail:<11}] {:<12} {:<24} hardware={}\n", r["key"].as_str().unwrap_or(""), r["label"].as_str().unwrap_or(""), r["hardware"].as_bool().unwrap_or(false)))?;
    }
    w(out, format_args!("\nHuman choice: --accelerator auto|nvidia|amd|intel|cpu. The key column is the advanced --backend interface for scripts/agents.\n"))
}

fn probe_one(ff: &str, path: &str) -> Result<Value, CliError> {
    if !Path::new(path).is_file() {
        return Err(CliError::env("source_missing", format!("input is not a readable file: {path}")));
    }
    let banner = banner_text(ff, path).map_err(|e| CliError::env("probe_failed", e))?;
    let info = ffmpeg::parse_media_banner(banner.lines().map(|l| l.to_string()));
    let clip = p0::parse_clip_meta(&banner);
    if clip.is_none() && info.duration.is_none() && info.audio_streams == 0 {
        return Err(CliError::env("not_media", format!("not a readable media file: {path}")));
    }
    let color = if clip.is_some() { ffmpeg::probe_video_color(ff, path) } else { None };
    let mut color_json = Value::Null;
    let mut treatment = "none";
    if let Some(info) = &color {
        if !info.is_empty() {
            color_json = json!({
                "pix_fmt": info.pix_fmt,
                "range": info.range,
                "space": info.space,
                "primaries": info.primaries,
                "transfer": info.transfer,
                "dolby_vision_profile": info.dovi_profile,
            });
            treatment = match hdr2sdr::treatment(info) {
                HdrTreatment::PassThrough => "pass_through",
                HdrTreatment::ToneMap(_) => "tone_map_to_sdr",
                HdrTreatment::Unsupported(_) => "unsupported",
            };
        }
    }
    Ok(json!({
        "path": path,
        "duration_sec": clip.map(|c| c.duration_sec).or(info.duration),
        "fps": clip.map(|c| c.fps).or(info.fps),
        "width": clip.map(|c| c.width).or(info.width),
        "height": clip.map(|c| c.height).or(info.height),
        "total_frames": clip.map(|c| c.total_frames),
        "rotation_deg": info.rotation_deg,
        "audio_streams": info.audio_streams,
        "audio_codec": info.audio_codec,
        "audio_sample_rate": info.audio_sample_rate,
        "color": color_json,
        "reencode_color_policy": treatment,
    }))
}

fn hdr_note(treatment: &str) -> Option<&'static str> {
    match treatment {
        "tone_map_to_sdr" => Some("HDR source: re-encoding will automatically tone-map to ordinary SDR (BT.709). Remux/stream-copy keeps the original HDR signal."),
        "unsupported" => Some("This HDR/Dolby Vision variant cannot be converted safely by the CPU engine; a video re-encode will refuse instead of publishing wrong colours."),
        _ => None,
    }
}

pub fn probe(paths: &[String], json: bool, out: &mut dyn Write, err: &mut dyn Write) -> Result<i32, CliError> {
    if paths.is_empty() {
        return Err(CliError::usage("missing_input", "probe needs at least one file"));
    }
    let ff = default_ffmpeg().ok_or_else(|| CliError::env("ffmpeg_unavailable", "FFmpeg is not available"))?;
    let mut rows = Vec::new();
    let mut code = 0;
    for p in paths {
        match probe_one(&ff, p) {
            Ok(v) => rows.push(v),
            Err(e) => {
                code = e.exit;
                let _ = writeln!(err, "error: {e}");
            }
        }
    }
    if json {
        w(out, format_args!("{}\n", json!(rows)))?;
    } else {
        for r in &rows {
            w(out, format_args!("{}:\n", r["path"].as_str().unwrap_or("")))?;
            if let Some(d) = r["duration_sec"].as_f64() {
                w(out, format_args!("  duration: {:.3} s\n", d))?;
            }
            if let Some(f) = r["fps"].as_f64() {
                let frames = r["total_frames"].as_u64().map(|n| format!(", {n} frames")).unwrap_or_default();
                w(out, format_args!("  video: {}x{} at {} fps{}\n", r["width"], r["height"], f, frames))?;
            }
            w(out, format_args!("  audio: {} stream(s){}\n", r["audio_streams"], r["audio_codec"].as_str().map(|c| format!(", first codec {c}")).unwrap_or_default()))?;
            if let Some(note) = hdr_note(r["reencode_color_policy"].as_str().unwrap_or("")) {
                w(out, format_args!("  note: {note}\n"))?;
            }
        }
    }
    Ok(code)
}

pub fn list_subtitles(path: &str, json: bool, out: &mut dyn Write) -> Result<(), CliError> {
    if !Path::new(path).is_file() {
        return Err(CliError::env("source_missing", format!("input is not a readable file: {path}")));
    }
    let ff = default_ffmpeg().ok_or_else(|| CliError::env("ffmpeg_unavailable", "FFmpeg is not available"))?;
    let streams = subtitles::list_embedded(&ff, path).map_err(|e| CliError::env("subtitle_probe_failed", e))?;
    let rows: Vec<Value> = streams
        .iter()
        .map(|s| json!({"ordinal": s.ordinal, "stream_index": s.stream_index, "codec": s.codec, "language": s.language, "is_text": s.is_text}))
        .collect();
    if json {
        return w(out, format_args!("{}\n", json!({"path": path, "streams": rows})));
    }
    if rows.is_empty() {
        return w(out, format_args!("No embedded subtitle streams.\n"));
    }
    for s in &streams {
        w(out, format_args!("  ordinal {} (stream #{}) codec {} language {} {}\n", s.ordinal, s.stream_index, s.codec, s.language.as_deref().unwrap_or("unknown"), if s.is_text { "text" } else { "bitmap" }))?;
    }
    Ok(())
}

pub fn extract_subtitle(path: &str, ordinal: &str, out_dir: Option<&str>, json: bool, out: &mut dyn Write) -> Result<(), CliError> {
    if !Path::new(path).is_file() {
        return Err(CliError::env("source_missing", format!("input is not a readable file: {path}")));
    }
    let ordinal = ordinal.parse::<usize>().map_err(|_| CliError::usage("bad_subtitle_ordinal", "subtitle stream ordinal must be a non-negative integer"))?;
    let ff = default_ffmpeg().ok_or_else(|| CliError::env("ffmpeg_unavailable", "FFmpeg is not available"))?;
    let streams = subtitles::list_embedded(&ff, path).map_err(|e| CliError::env("subtitle_probe_failed", e))?;
    let stream = streams.into_iter().find(|s| s.ordinal == ordinal).ok_or_else(|| CliError::usage("unknown_subtitle_stream", format!("no embedded subtitle stream with ordinal {ordinal}")))?;
    if !stream.is_text {
        return Err(CliError::usage("subtitle_bitmap", "bitmap subtitle streams cannot be extracted as text"));
    }
    let dir = match out_dir {
        Some(d) => {
            let abs = std::path::absolute(d).map_err(|e| CliError::env("bad_output_dir", e.to_string()))?;
            std::fs::create_dir_all(&abs).map_err(|e| CliError::env("bad_output_dir", e.to_string()))?;
            abs
        }
        None => std::path::absolute(".").map_err(|e| CliError::env("bad_output_dir", e.to_string()))?,
    };
    let (file, bytes) = subtitles::extract_blocking(&ff, path, &stream, &dir).map_err(|e| CliError::env("subtitle_extract_failed", e))?;
    let shown = file.to_string_lossy().to_string();
    if json {
        w(out, format_args!("{}\n", json!({"path": shown, "bytes": bytes, "ordinal": ordinal})))
    } else {
        w(out, format_args!("Extracted: {shown} ({bytes} bytes)\n"))
    }
}

/// `estimate` only projects an ordinary full-video lossy encode. Reject any
/// explicit recipe option that would change the output but is not modelled by
/// the sample encoder instead of returning a confident wrong number.
pub fn validate_estimate_args(r: &super::recipe::RecipeArgs) -> Result<(), CliError> {
    let reject = |flag: &str, why: &str| -> Result<(), CliError> {
        Err(CliError::usage("inapplicable_option", format!("estimate does not support {flag}: {why}"))
            .with_suggestion("estimate <input> [--template ID] [--quality high|medium|low] [--resolution KEY] [--accelerator auto|nvidia|amd|intel|cpu] [--json]"))
    };
    if r.backend.is_some() && r.accelerator.is_some() {
        return Err(CliError::usage("conflicting_options", "--backend and --accelerator cannot be combined; usually omit both for automatic selection, or use only --accelerator nvidia|amd|intel|cpu"));
    }
    if let Some(raw) = &r.accelerator {
        super::recipe::parse_accelerator(raw)?;
    }
    if let Some(kind) = &r.kind {
        if super::recipe::Kind::parse(kind) != Some(super::recipe::Kind::Convert) {
            return reject("--kind", "it estimates only ordinary full-video conversion; use run for remux, audio-only, video-only, separate or merge");
        }
    }
    if r.prores_profile.is_some() {
        return reject("--prores-profile", "ProRes uses profile-driven bitrate, not a lossy quality tier");
    }
    if r.target_size.is_some() {
        return reject("--target-size", "the sample encoder does not simulate two-pass target-size rate control");
    }
    if r.audio_format.is_some() {
        return reject("--audio-format", "only the default full-video recipe is estimated");
    }
    if r.loudness {
        return reject("--loudness", "the sample estimate does not measure loudness normalization");
    }
    if r.copy_video.is_some() {
        return reject("--copy-video-stream/--reencode-video", "only video re-encoding is estimated");
    }
    if r.trim.is_some() {
        return reject("--trim", "estimate projects the whole source; trim changes duration and bitrate mix");
    }
    if !r.subtitles.is_empty() || r.burn_subtitle.is_some() || r.subtitle_style.is_some() || !r.removed_subtitles.is_empty() {
        return reject("--subtitle/--burn-subtitle/--subtitle-style/--remove-embedded-subtitle", "subtitle embedding, burning and removal are not part of the size sample");
    }
    for (present, flag) in [
        (r.out.is_some(), "--out"),
        (r.name.is_some(), "--name"),
        (r.custom_name.is_some(), "--custom-name"),
        (r.concurrency.is_some(), "--concurrency"),
        (r.dry_run, "--dry-run"),
        (r.lang.is_some(), "--lang"),
    ] {
        if present {
            return reject(flag, "it only reports an estimated size and does not run or name a deliverable");
        }
    }
    Ok(())
}

pub fn estimate(raw_args: &[String], json: bool, out: &mut dyn Write) -> Result<(), CliError> {
    let r = super::recipe::parse_recipe_args(raw_args)?;
    validate_estimate_args(&r)?;
    if r.inputs.len() != 1 {
        return Err(CliError::usage("estimate_one_input", "estimate needs exactly one input file"));
    }
    let json = json || r.json;
    let template = match &r.template {
        Some(id) => template_by_id(id).ok_or_else(|| CliError::usage("unknown_template", format!("unknown template: {id}")))?,
        None => formats::default_template(),
    };
    if template.video == VideoCodec::ProRes {
        return Err(CliError::usage("inapplicable_option", "estimate projects size for lossy video quality tiers; ProRes is profile-driven"));
    }
    let quality = match &r.quality {
        Some(k) => Quality::from_key(k).ok_or_else(|| CliError::usage("unknown_quality", format!("unknown quality: {k}")))?,
        None => Quality::DEFAULT,
    };
    let resolution = match &r.resolution {
        Some(k) => Resolution::from_key(k).ok_or_else(|| CliError::usage("unknown_resolution", format!("unknown resolution: {k}")))?,
        None => Resolution::DEFAULT,
    };
    let ff = default_ffmpeg().ok_or_else(|| CliError::env("ffmpeg_unavailable", "FFmpeg is not available"))?;
    if ffmpeg::ffmpeg_version(&ff).is_empty() {
        return Err(CliError::env("ffmpeg_unavailable", format!("FFmpeg could not be started: {ff}")));
    }
    let friendly_choice = r
        .accelerator
        .as_deref()
        .and_then(super::recipe::Accelerator::parse)
        .map(|a| a != super::recipe::Accelerator::Auto)
        .unwrap_or(false);
    let backend_key: &'static str = match super::recipe::resolve_backend_choice(&r, template)? {
        Some(key) => {
            let b = backend_by_key(key).ok_or_else(|| CliError::env("engine_protocol", format!("resolved backend key is unknown: {key}")))?;
            if !ffmpeg::probe_backend(&ff, b) {
                return Err(CliError::backend_unavailable(b.key, friendly_choice));
            }
            b.key
        }
        None => {
            let mut pick = None;
            for b in backends_for(template.video) {
                if ffmpeg::probe_backend(&ff, b) {
                    pick = Some(b.key);
                    break;
                }
            }
            pick.ok_or_else(|| CliError::env("no_encoder", "no usable encoder is available for this video codec"))?
        }
    };
    let req = EstimateRequest {
        key: "cli-estimate".into(),
        ffmpeg: ff,
        source: r.inputs[0].clone(),
        backend_key: backend_key.to_string(),
        template_id: template.id.to_string(),
        quality,
        resolution,
        window: None,
    };
    let cancel = JobCancel::new();
    let est = estimate_sample(&req, &cancel).map_err(|e| CliError::env("estimate_unavailable", format!("size estimate is not available: {e}")))?;
    if json {
        w(out, format_args!("{}\n", json!({
            "estimated_bytes": est.estimated_bytes,
            "estimated_mib": est.estimated_mib,
            "sample_bytes": est.sample_bytes,
            "sample_secs": est.sample_secs,
            "output_secs": est.output_secs,
            "template": template.id,
            "backend": backend_key,
            "estimate_not_guarantee": true,
        })))
    } else {
        w(out, format_args!("Estimated size: {} MiB ({} bytes), projected from a {:.2}s real sample.\nThis is an estimate, not a guaranteed output size.\n", est.estimated_mib, est.estimated_bytes, est.sample_secs))
    }
}

#[allow(dead_code)]
fn _keep_types_linked(_: AudioCodec, _: OutputTemplate) {}
