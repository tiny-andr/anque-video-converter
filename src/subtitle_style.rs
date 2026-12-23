//! Clear, frame-relative typography for hard subtitles.
//!
//! Plain text (SRT/VTT) is converted into an ASS script whose PlayRes equals
//! the real output frame. Font size, dark outline, shadow and safe margins are
//! all derived from that frame, never from fixed 1080p pixel values. Authored
//! ASS/SSA keeps its original styling by default; opting into Unified emits a
//! clean ASS script from its dialogue while preserving timing and line breaks.

use std::fmt::Write as _;
use std::path::Path;

use crate::formats::Resolution;

/// Preferred Windows sans-serif with real CJK coverage. The bundled FFmpeg's
/// DirectWrite font provider resolves this family without shipping a huge
/// font blob inside the executable.
pub const CLEAR_FONT_FAMILY: &str = "Microsoft YaHei";
pub const CLEAR_STYLE_NAME: &str = "AnqueClear";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SubtitleStyle {
    /// Plain text gets the Clear style; authored ASS/SSA keeps its own style.
    #[default]
    Auto,
    /// Also replace authored ASS/SSA styling with the Clear style.
    Unified,
}

impl SubtitleStyle {
    pub fn key(self) -> &'static str {
        match self {
            SubtitleStyle::Auto => "auto",
            SubtitleStyle::Unified => "unified",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        match key {
            "auto" => Some(SubtitleStyle::Auto),
            "unified" => Some(SubtitleStyle::Unified),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct BurnStyle {
    pub width: u32,
    pub height: u32,
    /// ASS font size relative to the picture, never an absolute 1080p
    /// constant: 5.5% of the short side. At 1080p that is ≈59.4 px in
    /// landscape; on 1080×1920 it is also ≈59.4 px, matching the portrait
    /// reference range. 4K doubles it to ≈118.8 px. ASS metrics make the
    /// visible CJK ink slightly smaller than the nominal em-sized value,
    /// which real-frame checks calibrated at 1080p/4K.
    pub font_px: f32,
    pub outline_px: f32,
    pub shadow_px: f32,
    pub margin_h: u32,
    pub margin_v: u32,
    /// Maximum display units per line; CJK glyphs count as one, ASCII as
    /// roughly half. Used to wrap plain text into short, comfortable lines.
    pub max_units: usize,
    pub portrait: bool,
}

fn round_to(v: f32, step: f32) -> f32 {
    (v / step).round() * step
}

/// Derive the Clear style from the picture that will actually be delivered.
/// ASS automatically applies the same proportions to any other raster size.
pub fn style_for_frame(width: u32, height: u32) -> BurnStyle {
    let (width, height) = if width < 2 || height < 2 { (1920, 1080) } else { (width, height) };
    let w = width as f32;
    let h = height as f32;
    let portrait = h > w * 1.05;
    let short = w.min(h);
    let font_px = round_to(short * 0.055, 0.1).max(1.0);
    // A dark edge is what separates white glyphs from bright pictures. At
    // 1080-class short sides this is ~2 px; 4K doubles it with the frame.
    let outline_px = round_to((short * 0.0019).max(0.5), 0.1);
    // One very soft down-right shadow only; the outline carries the contrast.
    let shadow_px = round_to((short * 0.0009).max(0.1), 0.1);
    let (margin_h, margin_v) = if portrait {
        // Lower third, horizontally centred. ASS MarginV is measured from the
        // bottom to the bottom of the caption block: 28% of height puts the
        // optical centre of one- or two-line captions around 68–70% from the
        // top, clear of the bottom 20% platform UI zone.
        (round_to(w * 0.125, 1.0) as u32, round_to(h * 0.28, 1.0) as u32)
    } else {
        // Bottom-centred caption block; about 8.5% of height above the edge
        // (≈92 px at 1080p) and 10% side safe margins.
        (round_to(w * 0.10, 1.0) as u32, round_to(h * 0.085, 1.0) as u32)
    };
    let usable_w = w - 2.0 * margin_h as f32;
    let capacity = (usable_w.max(font_px) / font_px).floor().max(1.0) as usize;
    // Target at most about 16 CJK characters per line; portrait's narrower
    // safe area naturally allows about 14 at its larger relative size.
    let max_units = capacity.min(16).max(1);
    BurnStyle { width, height, font_px, outline_px, shadow_px, margin_h, margin_v, max_units, portrait }
}

/// Dimensions of the picture handed to the encoder for a single-file burn.
/// Mirrors the existing shrink-only resolution policy: Source is untouched;
/// a preset caps the picture inside its box without enlarging or distorting.
pub fn effective_burn_frame(resolution: Resolution, source: (u32, u32)) -> (u32, u32) {
    let (w, h) = source;
    if w < 2 || h < 2 {
        return (1920, 1080);
    }
    let Some((bw, bh)) = resolution.size() else { return (w, h) };
    if w <= bw && h <= bh {
        return (w, h);
    }
    let scale = (bw as f64 / w as f64).min(bh as f64 / h as f64);
    let fit = |v: u32| (((v as f64 * scale) / 2.0).round() as u32 * 2).max(2);
    (fit(w), fit(h))
}

#[derive(Clone, Debug, PartialEq)]
pub struct BurnAsset {
    pub work_name: String,
    /// Filter referencing a plain ASCII relative name in the work folder.
    pub filter: String,
}

#[derive(Clone, Debug)]
struct Cue {
    start_ms: u64,
    end_ms: u64,
    text: String,
}

fn decode_text(bytes: &[u8]) -> String {
    if bytes.starts_with(&[0xFF, 0xFE]) {
        let units: Vec<u16> = bytes[2..].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        return String::from_utf16_lossy(&units).trim_start_matches('\u{feff}').to_string();
    }
    if bytes.starts_with(&[0xFE, 0xFF]) {
        let units: Vec<u16> = bytes[2..].chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect();
        return String::from_utf16_lossy(&units).trim_start_matches('\u{feff}').to_string();
    }
    let body = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    String::from_utf8_lossy(body).into_owned()
}

fn parse_time_ms(raw: &str) -> Option<u64> {
    let raw = raw.trim();
    let parts: Vec<&str> = raw.split(':').collect();
    if parts.len() != 2 && parts.len() != 3 {
        return None;
    }
    let (h, m, sec) = if parts.len() == 3 {
        (parts[0].parse::<u64>().ok()?, parts[1].parse::<u64>().ok()?, parts[2])
    } else {
        (0, parts[0].parse::<u64>().ok()?, parts[1])
    };
    if m >= 60 {
        return None;
    }
    let (whole, frac) = match sec.split_once(['.', ',']) {
        Some((a, b)) => (a, b),
        None => (sec, ""),
    };
    let s = whole.parse::<u64>().ok()?;
    if s >= 60 {
        return None;
    }
    let ms = match frac.chars().take(3).collect::<String>().as_str() {
        "" => 0,
        one if one.len() == 1 => one.parse::<u64>().ok()? * 100,
        two if two.len() == 2 => two.parse::<u64>().ok()? * 10,
        three => three.parse::<u64>().ok()?,
    };
    Some(((h * 60 + m) * 60 + s) * 1000 + ms)
}

fn ass_time(ms: u64) -> String {
    let cs = (ms + 5) / 10;
    let h = cs / 360_000;
    let m = (cs / 6000) % 60;
    let s = (cs / 100) % 60;
    let c = cs % 100;
    format!("{h}:{m:02}:{s:02}.{c:02}")
}

fn decode_entities(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(pos) = rest.find('&') {
        out.push_str(&rest[..pos]);
        let tail = &rest[pos..];
        let Some(end) = tail.find(';').filter(|end| *end <= 10) else {
            out.push('&');
            rest = &tail[1..];
            continue;
        };
        let entity = &tail[1..end];
        let decoded = match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" | "#39" => Some('\''),
            "nbsp" => Some(' '),
            _ if entity.starts_with("#x") || entity.starts_with("#X") => u32::from_str_radix(&entity[2..], 16).ok().and_then(char::from_u32),
            _ if entity.starts_with('#') => entity[1..].parse::<u32>().ok().and_then(char::from_u32),
            _ => None,
        };
        if let Some(ch) = decoded {
            out.push(ch);
        } else {
            out.push_str(&tail[..=end]);
        }
        rest = &tail[end + 1..];
    }
    out.push_str(rest);
    out
}

fn strip_override_blocks(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(pos) = rest.find(['{', '}']) {
        let bytes = rest.as_bytes();
        let brace = bytes[pos] as char;
        let escaped = pos > 0 && bytes[pos - 1] == b'\\';
        if brace == '}' || escaped {
            out.push_str(&rest[..pos + 1]);
            rest = &rest[pos + 1..];
            continue;
        }
        out.push_str(&rest[..pos]);
        if let Some(end) = rest[pos + 1..].find('}') {
            rest = &rest[pos + 1 + end + 1..];
        } else {
            rest = "";
        }
    }
    out.push_str(rest);
    out
}

fn strip_html_tags(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_tag = false;
    for ch in s.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out
}

fn is_closing_punct(ch: char) -> bool {
    "，。！？；：、）》」』】…,.!?;:%)]}”’".contains(ch)
}

fn is_opening_punct(ch: char) -> bool {
    "（《「『【([{“‘".contains(ch)
}

fn units(ch: char) -> f32 {
    if ch == '\u{3000}' {
        1.0
    } else if ch.is_ascii() {
        if ch == ' ' { 0.35 } else { 0.56 }
    } else {
        1.0
    }
}

fn line_units(s: &str) -> f32 {
    s.chars().map(units).sum()
}

/// Wrap one paragraph to a comfortable character budget. ASCII word breaks
/// are preferred at spaces; closing CJK punctuation never starts a line and
/// opening punctuation never ends one (within a one-glyph tolerance).
fn wrap_paragraph(text: &str, max_units: usize) -> Vec<String> {
    let limit = max_units as f32;
    let chars: Vec<char> = text.chars().collect();
    let mut lines: Vec<String> = Vec::new();
    let mut start = 0usize;
    while start < chars.len() {
        while start < chars.len() && chars[start].is_whitespace() {
            start += 1;
        }
        if start >= chars.len() {
            break;
        }
        let mut used = 0.0f32;
        let mut end = start;
        let mut last_space: Option<usize> = None;
        while end < chars.len() {
            let ch = chars[end];
            let w = units(ch);
            if end > start && used + w > limit + 0.001 && !is_closing_punct(ch) {
                break;
            }
            used += w;
            end += 1;
            if ch == ' ' {
                last_space = Some(end - 1);
            }
            if used >= limit + 0.75 {
                break;
            }
        }
        if end < chars.len() {
            if let Some(space) = last_space.filter(|space| *space > start && end - *space <= 14) {
                end = space;
            }
            // Do not leave an opening bracket dangling at a line end.
            while end > start + 1 && is_opening_punct(chars[end - 1]) {
                end -= 1;
            }
        }
        while end > start && chars[end - 1].is_whitespace() {
            end -= 1;
        }
        if end <= start {
            end = (start + 1).min(chars.len());
        }
        let line: String = chars[start..end].iter().collect();
        let line = line.trim().to_string();
        if !line.is_empty() {
            lines.push(line);
        }
        start = end.max(start + 1);
    }
    lines
}

fn join_wrapped_lines(lines: &[String]) -> String {
    let mut merged = String::new();
    for line in lines {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if let (Some(prev), Some(next)) = (merged.chars().last(), line.chars().next()) {
            if (prev.is_ascii_alphanumeric() || ",.!?;:".contains(prev)) && next.is_ascii_alphanumeric() {
                merged.push(' ');
            }
        }
        merged.push_str(line);
    }
    merged
}

fn layout_lines(raw_lines: &[String], max_units: usize) -> Vec<String> {
    let lines: Vec<String> = raw_lines
        .iter()
        .flat_map(|line| line.split(['\n', '\r']))
        .map(|line| line.trim().to_string())
        .filter(|line| !line.is_empty())
        .collect();
    if lines.is_empty() {
        return lines;
    }
    if lines.len() <= 2 && lines.iter().all(|line| line_units(line) <= max_units as f32 + 0.75) {
        return lines;
    }
    wrap_paragraph(&join_wrapped_lines(&lines), max_units)
}

/// Keep captions within two lines. Normal cues use the base style; only an
/// unusually long cue is balanced into two lines and given a slightly smaller
/// event font (`\fs`), never truncated or pushed below the portrait safe area.
fn fit_caption_lines(raw_lines: &[String], style: &BurnStyle) -> (Vec<String>, Option<f32>) {
    let lines = layout_lines(raw_lines, style.max_units);
    if lines.len() <= 2 {
        return (lines, None);
    }
    let merged = join_wrapped_lines(raw_lines);
    let total = line_units(&merged);
    if total <= 0.0 {
        return (lines, None);
    }
    let target = ((total / 2.0).ceil() as usize).max(1);
    let scaled = round_to((style.font_px * style.max_units as f32 / target as f32).min(style.font_px).max(1.0), 0.1);
    let balanced = wrap_paragraph(&merged, target);
    if balanced.len() <= 2 {
        let override_size = if scaled + 0.05 < style.font_px { Some(scaled) } else { None };
        return (balanced, override_size);
    }
    (lines, None)
}

fn escape_ass_text(lines: &[String]) -> String {
    lines
        .iter()
        .map(|line| line.replace('\\', "\\\\").replace('{', "\\{").replace('}', "\\}"))
        .collect::<Vec<_>>()
        .join("\\N")
}

fn parse_plain_cues(text: &str) -> Vec<Cue> {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut cues = Vec::new();
    let mut block: Vec<&str> = Vec::new();
    let flush = |block: &mut Vec<&str>, cues: &mut Vec<Cue>| {
        if block.is_empty() {
            return;
        }
        let first = block[0].trim_start();
        let is_meta = first.starts_with("WEBVTT") || first.starts_with("NOTE") || first.starts_with("STYLE") || first.starts_with("REGION");
        if is_meta && !block.iter().any(|l| l.contains("-->")) {
            block.clear();
            return;
        }
        if let Some(timing_idx) = block.iter().position(|line| line.contains("-->")) {
            let line = block[timing_idx];
            if let Some((left, right)) = line.split_once("-->") {
                let start_token = left.split_whitespace().last().unwrap_or("");
                let end_token = right.split_whitespace().next().unwrap_or("");
                if let (Some(start_ms), Some(end_ms)) = (parse_time_ms(start_token), parse_time_ms(end_token)) {
                    if end_ms > start_ms && timing_idx + 1 < block.len() {
                        let text_lines: Vec<String> = block[timing_idx + 1..]
                            .iter()
                            .map(|line| {
                                let without_overrides = strip_override_blocks(line.trim());
                                decode_entities(&strip_html_tags(&without_overrides))
                            })
                            .collect();
                        if text_lines.iter().any(|line| !line.trim().is_empty()) {
                            cues.push(Cue { start_ms, end_ms, text: text_lines.join("\n") });
                        }
                    }
                }
            }
        }
        block.clear();
    };
    for line in normalized.lines() {
        if line.trim().is_empty() {
            flush(&mut block, &mut cues);
        } else {
            block.push(line);
        }
    }
    flush(&mut block, &mut cues);
    cues
}

fn parse_ass_cues(text: &str) -> Vec<Cue> {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut in_events = false;
    let mut format: Vec<String> = vec!["Layer", "Start", "End", "Style", "Name", "MarginL", "MarginR", "MarginV", "Effect", "Text"]
        .into_iter()
        .map(str::to_string)
        .collect();
    let mut cues = Vec::new();
    for raw in normalized.lines() {
        let line = raw.trim();
        if line.starts_with('[') {
            in_events = line.eq_ignore_ascii_case("[Events]");
            continue;
        }
        if !in_events {
            continue;
        }
        if let Some(rest) = line.strip_prefix("Format:") {
            let cols: Vec<String> = rest.split(',').map(|s| s.trim().to_string()).collect();
            if cols.len() >= 3 {
                format = cols;
            }
            continue;
        }
        let Some(rest) = line.strip_prefix("Dialogue:") else { continue };
        let fields: Vec<&str> = rest.trim_start().splitn(format.len(), ',').collect();
        if fields.len() != format.len() {
            continue;
        }
        let col = |name: &str| format.iter().position(|c| c.eq_ignore_ascii_case(name)).and_then(|i| fields.get(i).copied());
        let (Some(start), Some(end), Some(raw_text)) = (col("Start"), col("End"), col("Text")) else { continue };
        let (Some(start_ms), Some(end_ms)) = (parse_time_ms(start), parse_time_ms(end)) else { continue };
        if end_ms <= start_ms {
            continue;
        }
        let mut plain = strip_override_blocks(raw_text);
        plain = plain.replace("\\N", "\n").replace("\\n", "\n").replace("\\h", " ");
        if plain.trim().is_empty() {
            continue;
        }
        cues.push(Cue { start_ms, end_ms, text: plain });
    }
    cues
}

fn render_clear_ass(cues: &[Cue], style: &BurnStyle) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "[Script Info]");
    let _ = writeln!(out, "Title: Anque Clear subtitles");
    let _ = writeln!(out, "ScriptType: v4.00+");
    let _ = writeln!(out, "WrapStyle: 0");
    let _ = writeln!(out, "ScaledBorderAndShadow: yes");
    let _ = writeln!(out, "PlayResX: {}", style.width);
    let _ = writeln!(out, "PlayResY: {}", style.height);
    let _ = writeln!(out, "YCbCr Matrix: None");
    let _ = writeln!(out);
    let _ = writeln!(out, "[V4+ Styles]");
    let _ = writeln!(out, "Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding");
    // White glyphs, opaque charcoal outline, translucent black shadow.
    let _ = writeln!(
        out,
        "Style: {CLEAR_STYLE_NAME},{CLEAR_FONT_FAMILY},{:.1},&H00FFFFFF,&H000000FF,&H00141414,&H99000000,0,0,0,0,100,100,0,0,1,{:.1},{:.1},2,{},{},{},1",
        style.font_px, style.outline_px, style.shadow_px, style.margin_h, style.margin_h, style.margin_v
    );
    let _ = writeln!(out);
    let _ = writeln!(out, "[Events]");
    let _ = writeln!(out, "Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text");
    for cue in cues {
        let raw_lines: Vec<String> = cue.text.split('\n').map(str::to_string).collect();
        let (lines, fitted_font) = fit_caption_lines(&raw_lines, style);
        if lines.is_empty() {
            continue;
        }
        let font_override = fitted_font.map(|px| format!("{{\\fs{px:.1}}}")).unwrap_or_default();
        let _ = writeln!(
            out,
            "Dialogue: 0,{},{},{CLEAR_STYLE_NAME},,0,0,0,,{}{}",
            ass_time(cue.start_ms),
            ass_time(cue.end_ms),
            font_override,
            escape_ass_text(&lines)
        );
    }
    out
}

/// Prepare one libass-renderable asset in the private work folder. The
/// returned filter is relative/ASCII so no filename escaping can break it.
pub fn prepare_burn_subtitle(
    source: &Path,
    work_dir: &Path,
    base: &str,
    frame: (u32, u32),
    style: SubtitleStyle,
) -> Result<BurnAsset, String> {
    let ext = source.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).unwrap_or_default();
    if !matches!(ext.as_str(), "srt" | "ass" | "ssa" | "vtt") {
        return Err(format!("subtitle format cannot be burned into the picture: {}", source.display()));
    }
    let is_authored = matches!(ext.as_str(), "ass" | "ssa");
    if is_authored && style == SubtitleStyle::Auto {
        let work_name = format!("{base}.{ext}");
        std::fs::create_dir_all(work_dir).map_err(|e| format!("cannot create subtitle work folder {}: {e}", work_dir.display()))?;
        std::fs::copy(source, work_dir.join(&work_name)).map_err(|e| format!("cannot prepare subtitle for burning ({}): {e}", source.display()))?;
        return Ok(BurnAsset { filter: format!("subtitles={work_name}"), work_name });
    }
    let bytes = std::fs::read(source).map_err(|e| format!("cannot read subtitle {}: {e}", source.display()))?;
    let text = decode_text(&bytes);
    let cues = if is_authored { parse_ass_cues(&text) } else { parse_plain_cues(&text) };
    if cues.is_empty() {
        return Err(format!("subtitle {} contains no readable timed text cues", source.display()));
    }
    let burn_style = style_for_frame(frame.0, frame.1);
    let script = render_clear_ass(&cues, &burn_style);
    let work_name = format!("{base}.ass");
    std::fs::create_dir_all(work_dir).map_err(|e| format!("cannot create subtitle work folder {}: {e}", work_dir.display()))?;
    std::fs::write(work_dir.join(&work_name), script.as_bytes()).map_err(|e| format!("cannot prepare styled subtitle in {}: {e}", work_dir.display()))?;
    Ok(BurnAsset { filter: format!("subtitles={work_name}"), work_name })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_relative_styles_match_landscape_portrait_and_4k_ranges() {
        let l = style_for_frame(1920, 1080);
        assert!(!l.portrait && (42.0..=60.0).contains(&l.font_px), "{l:?}");
        assert!((1.0..=3.0).contains(&l.outline_px) && l.margin_v >= 80 && l.margin_v <= 120, "{l:?}");
        assert_eq!(l.margin_h, 192);
        let p = style_for_frame(1080, 1920);
        assert!(p.portrait && (52.0..=64.0).contains(&p.font_px), "{p:?}");
        assert!(p.margin_v >= 1920 * 20 / 100, "portrait caption sits above the bottom 20% platform UI: {p:?}");
        assert!(p.margin_h >= 1080 * 125 / 1000, "portrait side safe area {p:?}");
        let l4 = style_for_frame(3840, 2160);
        assert!((l4.font_px / l.font_px - 2.0).abs() < 0.02, "4K scales with height: {l4:?} vs {l:?}");
        assert!((l4.outline_px / l.outline_px - 2.0).abs() < 0.08, "outline scales too: {l4:?} vs {l:?}");
        let p4 = style_for_frame(2160, 3840);
        assert!((p4.font_px / p.font_px - 2.0).abs() < 0.02);
        // Changing the frame dimensions changes the computed style, not a fixed pixel table.
        assert_ne!(style_for_frame(1280, 720).font_px, l.font_px);
    }

    #[test]
    fn effective_frame_follows_shrink_only_presets_and_leaves_source_alone() {
        assert_eq!(effective_burn_frame(Resolution::Source, (1080, 1920)), (1080, 1920));
        assert_eq!(effective_burn_frame(Resolution::Fhd1080, (3840, 2160)), (1920, 1080));
        assert_eq!(effective_burn_frame(Resolution::Hd720, (1280, 720)), (1280, 720));
        assert_eq!(effective_burn_frame(Resolution::Uhd2160, (1280, 720)), (1280, 720));
        let (w, h) = effective_burn_frame(Resolution::Fhd1080, (1080, 1920));
        assert!(h == 1080 && w < h, "vertical source fitted into a landscape preset stays vertical: {w}x{h}");
    }

    #[test]
    fn parses_srt_vtt_and_emits_positioned_centred_style() {
        let srt = "\u{feff}1\r\n00:00:00,200 --> 00:00:01,800\r\n<i>Hello</i> &amp; 世界\r\n\r\n2\r\n00:01:02,500 --> 00:01:04,000\r\nSecond &lt;line&gt;\r\n";
        let cues = parse_plain_cues(srt);
        assert_eq!(cues.len(), 2);
        assert_eq!(cues[0].start_ms, 200);
        assert_eq!(cues[0].text, "Hello & 世界");
        assert_eq!(cues[1].text, "Second <line>");
        let vtt = "WEBVTT\n\nNOTE ignore --> this\n\ncue-id\n00:01.000 --> 00:02.500 align:start position:10%\n<v Roger><c.color>Hello</c> <00:00:01.500>there</v>\n\n";
        let cues = parse_plain_cues(vtt);
        assert_eq!(cues.len(), 1);
        assert_eq!((cues[0].start_ms, cues[0].end_ms), (1000, 2500));
        assert_eq!(cues[0].text, "Hello there");
        let style = style_for_frame(1920, 1080);
        let ass = render_clear_ass(&cues, &style);
        assert!(ass.contains("PlayResX: 1920") && ass.contains("PlayResY: 1080"));
        assert!(ass.contains("Style: AnqueClear,Microsoft YaHei,59.4,"));
        assert!(ass.contains("&H00FFFFFF,&H000000FF,&H00141414,&H99000000"), "{ass}");
        assert!(ass.contains(",1,2.1,1.0,2,192,192,92,1"), "{ass}");
        assert!(ass.contains("Dialogue: 0,0:00:01.00,0:00:02.50,AnqueClear,,0,0,0,,Hello there"), "{ass}");
    }

    #[test]
    fn plain_text_wraps_to_short_lines_without_losing_text_or_splitting_words() {
        let long = "这是第一行比较长的中文字幕需要自动换行保持居中并且每行不要超过十六个字";
        let lines = layout_lines(&[long.to_string()], 16);
        assert!(lines.len() >= 2 && lines.len() <= 3, "{lines:?}");
        assert!(lines.iter().all(|l| line_units(l) <= 17.0), "{lines:?}");
        assert_eq!(lines.concat(), long);
        // Rendered captions never exceed two lines: an unusually long cue is
        // balanced into two and gets a per-event fitted font, without losing text.
        for frame in [(1920, 1080), (1080, 1920)] {
            let st = style_for_frame(frame.0, frame.1);
            let (fitted, font) = fit_caption_lines(&[long.to_string()], &st);
            assert_eq!(fitted.len(), 2, "{frame:?}: {fitted:?}");
            assert!(font.is_some_and(|px| px >= 36.0 && px <= st.font_px), "{frame:?}: {font:?}");
            assert_eq!(fitted.concat(), long);
        }
        let en = layout_lines(&["Hello every字幕爱好者 this is a clear subtitle".to_string()], 16);
        assert!(en.len() >= 2, "{en:?}");
        assert!(en.iter().all(|l| !l.starts_with(char::is_whitespace)), "{en:?}");
        assert!(en.iter().any(|l| l.contains("Hello")), "words stay together: {en:?}");
        let manual = layout_lines(&["第一行".to_string(), "第二行".to_string()], 16);
        assert_eq!(manual, vec!["第一行", "第二行"]);
    }

    #[test]
    fn authored_ass_is_preserved_by_default_and_can_be_normalised_on_request() {
        let dir = std::env::temp_dir().join(format!("anque-burn-style-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let ass = dir.join("author.ass");
        let authored = "[Script Info]\nScriptType: v4.00+\nPlayResX: 160\nPlayResY: 90\n\n[V4+ Styles]\nFormat: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\nStyle: Default,Arial,26,&H00FFFFFF,&H000000FF,&H00000000,&H00000000,1,0,0,0,100,100,0,0,1,0,0,5,10,10,10,1\n\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\nDialogue: 0,0:00:00.20,0:00:00.70,Default,,0,0,0,,{\\an7\\c&H000000FF&}EARLY RED\n";
        std::fs::write(&ass, authored).unwrap();
        let work = dir.join("work");
        let kept = prepare_burn_subtitle(&ass, &work, "burn", (1920, 1080), SubtitleStyle::Auto).unwrap();
        assert_eq!(kept.filter, "subtitles=burn.ass");
        assert_eq!(std::fs::read_to_string(work.join("burn.ass")).unwrap(), authored, "default authored ASS is copied untouched");
        let unified = prepare_burn_subtitle(&ass, &work, "clear", (1080, 1920), SubtitleStyle::Unified).unwrap();
        assert_eq!(unified.filter, "subtitles=clear.ass");
        let clear = std::fs::read_to_string(work.join("clear.ass")).unwrap();
        assert!(clear.contains("PlayResX: 1080") && clear.contains("PlayResY: 1920") && clear.contains("Microsoft YaHei"));
        assert!(clear.contains("EARLY RED") && !clear.contains("\\c&H") && !clear.contains("Arial"), "{clear}");
        assert!(clear.contains("0:00:00.20,0:00:00.70,AnqueClear"), "original timing retained: {clear}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn utf16_srt_is_decoded_and_empty_or_invalid_input_is_reported() {
        let src = "1\r\n00:00:00,000 --> 00:00:01,000\r\n中文字幕测试\r\n";
        let mut bytes = vec![0xFF, 0xFE];
        bytes.extend(src.encode_utf16().flat_map(|u| u.to_le_bytes()));
        let text = decode_text(&bytes);
        let cues = parse_plain_cues(&text);
        assert_eq!(cues.len(), 1);
        assert_eq!(cues[0].text, "中文字幕测试");
        assert!(parse_plain_cues("not a subtitle").is_empty());
        let dir = std::env::temp_dir().join(format!("anque-burn-bad-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let bad = dir.join("bad.srt");
        std::fs::write(&bad, b"no timing here").unwrap();
        assert!(prepare_burn_subtitle(&bad, &dir.join("work"), "burn", (1920, 1080), SubtitleStyle::Auto).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}