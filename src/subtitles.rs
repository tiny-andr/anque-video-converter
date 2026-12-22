//! Embedded subtitle discovery and extraction, plus external subtitle
//! auto-discovery. Text streams are extracted as SRT (ASS/SSA are copied to
//! keep their styling); bitmap streams such as PGS are listed but refused
//! with a clear reason instead of producing an empty or corrupt file.

use std::path::{Path, PathBuf};

use crate::ffmpeg::command_with_no_window;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EmbeddedSubtitle {
    /// Zero-based subtitle-stream ordinal used by `-map 0:s:N`.
    pub ordinal: usize,
    /// Absolute stream index shown by FFmpeg (`Stream #0:2` → 2).
    pub stream_index: usize,
    pub codec: String,
    pub language: Option<String>,
    pub is_text: bool,
}

impl EmbeddedSubtitle {
    /// File extension of the lossless-for-text extraction result.
    pub fn extraction_extension(&self) -> &'static str {
        if matches!(self.codec.as_str(), "ass" | "ssa") {
            "ass"
        } else {
            "srt"
        }
    }

    pub fn display_label(&self) -> String {
        let lang = self.language.as_deref().map(language_label).unwrap_or_else(|| "und".to_string());
        if self.is_text {
            format!("#{} · {} · {}", self.ordinal + 1, lang, self.codec)
        } else {
            format!("#{} · {} · {} (bitmap)", self.ordinal + 1, lang, self.codec)
        }
    }
}

/// Human-facing language name for common ISO-639-2/1 tags; unknown tags are
/// shown as-is.
pub fn language_label(tag: &str) -> String {
    match tag.to_ascii_lowercase().as_str() {
        "zh" | "chi" | "zho" | "cmn" => "中文".into(),
        "chs" | "zh-cn" => "简体中文".into(),
        "cht" | "zh-tw" => "繁體中文".into(),
        "en" | "eng" => "English".into(),
        "ja" | "jpn" => "日本語".into(),
        "ko" | "kor" => "한국어".into(),
        "und" => "未标注".into(),
        other => other.to_string(),
    }
}

/// Whether an embedded codec is text that FFmpeg can convert to SRT.
pub fn codec_is_text(codec: &str) -> bool {
    matches!(
        codec,
        "subrip" | "ass" | "ssa" | "webvtt" | "mov_text" | "text" | "srt" | "subviewer" | "microdvd" | "sami" | "realtext"
    )
}

/// Parse subtitle stream declarations from `ffmpeg -i` output.
pub fn parse_subtitle_streams(banner: &str) -> Vec<EmbeddedSubtitle> {
    let mut out = Vec::new();
    for raw in banner.lines() {
        let line = raw.trim();
        if !line.starts_with("Stream #") {
            continue;
        }
        let Some((left, right)) = line.split_once(": Subtitle:") else { continue };
        let Some((_, after_hash)) = left.split_once('#') else { continue };
        let nums = after_hash.split(['[', '(', ':', ' ']).filter(|s| !s.is_empty()).collect::<Vec<_>>();
        let Some(stream_index) = nums.get(1).and_then(|s| s.parse::<usize>().ok()) else { continue };
        let codec = right.trim().split(|c: char| c.is_whitespace() || c == ',').next().unwrap_or("").to_string();
        if codec.is_empty() {
            continue;
        }
        let language = left
            .rsplit_once('(')
            .and_then(|(_, rest)| rest.split_once(')'))
            .map(|(l, _)| l.trim().to_string())
            .filter(|l| !l.is_empty());
        out.push(EmbeddedSubtitle {
            ordinal: out.len(),
            stream_index,
            is_text: codec_is_text(&codec),
            codec,
            language,
        });
    }
    out
}

/// Ask FFmpeg for the input banner. The command intentionally has no output
/// file, so FFmpeg prints the stream table and exits; that is not an error.
pub fn list_embedded(ffmpeg: &str, source: &str) -> Result<Vec<EmbeddedSubtitle>, String> {
    let mut cmd = command_with_no_window(ffmpeg);
    cmd.args(["-hide_banner", "-i", source]);
    let out = cmd.output().map_err(|e| format!("cannot inspect {source}: {e}"))?;
    let banner = String::from_utf8_lossy(&out.stderr);
    if !banner.contains("Input #0") {
        return Err(format!("cannot read media streams from {source}"));
    }
    Ok(parse_subtitle_streams(&banner))
}

/// FFmpeg arguments for extracting one embedded subtitle stream. ASS/SSA are
/// stream-copied to `.ass` (styles and positioning intact). All other text
/// streams become SubRip `.srt`. PGS/DVD/DVB bitmap streams are rejected.
pub fn extract_command(ffmpeg: &str, source: &str, stream: &EmbeddedSubtitle, out_path: &str) -> Result<Vec<String>, String> {
    if !stream.is_text {
        return Err(format!(
            "“{}”是图形字幕（{}），无法提取为文本字幕；可在播放器里查看，或改用文字版字幕文件",
            stream.display_label(),
            stream.codec
        ));
    }
    let mut cmd = vec![
        ffmpeg.to_string(),
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
        "-nostats".into(),
        "-y".into(),
        "-i".into(),
        source.to_string(),
        "-map".into(),
        format!("0:s:{}", stream.ordinal),
    ];
    if stream.extraction_extension() == "ass" {
        cmd.extend(["-c:s".into(), "copy".into(), "-f".into(), "ass".into()]);
    } else {
        cmd.extend(["-c:s".into(), "srt".into(), "-f".into(), "srt".into()]);
    }
    cmd.push(out_path.to_string());
    Ok(cmd)
}

/// First free path beside `output_dir` for an extracted subtitle. Never
/// overwrites a file the user already has.
pub fn next_extraction_path(output_dir: &Path, source: &str, stream: &EmbeddedSubtitle) -> PathBuf {
    let stem = Path::new(source).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "subtitle".into());
    let ext = stream.extraction_extension();
    let lang = stream.language.clone().unwrap_or_default();
    let base = if lang.is_empty() {
        format!("{stem}.sub{}", stream.ordinal + 1)
    } else {
        format!("{stem}.{lang}.sub{}", stream.ordinal + 1)
    };
    let mut candidate = output_dir.join(format!("{base}.{ext}"));
    let mut n = 2;
    while candidate.exists() {
        candidate = output_dir.join(format!("{base} ({n}).{ext}"));
        n += 1;
    }
    candidate
}

/// Extract one text subtitle now and return the written path plus its byte
/// length. The GUI calls this on a helper thread so large embedded ASS tracks
/// never block painting.
pub fn extract_blocking(ffmpeg: &str, source: &str, stream: &EmbeddedSubtitle, output_dir: &Path) -> Result<(PathBuf, u64), String> {
    std::fs::create_dir_all(output_dir).map_err(|e| format!("cannot create subtitle output folder {}: {e}", output_dir.display()))?;
    let out = next_extraction_path(output_dir, source, stream);
    let args = extract_command(ffmpeg, source, stream, &out.to_string_lossy())?;
    let mut cmd = command_with_no_window(&args[0]);
    cmd.args(&args[1..]).stdin(std::process::Stdio::null());
    let result = cmd.output().map_err(|e| format!("cannot start subtitle extraction: {e}"))?;
    if !result.status.success() {
        let _ = std::fs::remove_file(&out);
        let detail = String::from_utf8_lossy(&result.stderr);
        return Err(format!("subtitle extraction failed: {}", detail.trim()));
    }
    let size = std::fs::metadata(&out).map(|m| m.len()).unwrap_or(0);
    if size == 0 {
        let _ = std::fs::remove_file(&out);
        return Err("subtitle extraction produced an empty file".into());
    }
    Ok((out, size))
}

/// External subtitle files sharing the source's stem, in a stable order
/// (SRT, ASS, SSA, VTT). Used for per-file auto-discovery.
pub fn discover_external(source: &str) -> Vec<String> {
    let p = Path::new(source);
    let Some(dir) = p.parent() else { return Vec::new() };
    let Some(stem) = p.file_stem().map(|s| s.to_string_lossy().to_lowercase()) else { return Vec::new() };
    let mut found: Vec<(u8, String)> = Vec::new();
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let Some(ext) = path.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()) else { continue };
            let rank = match ext.as_str() {
                "srt" => 0,
                "ass" => 1,
                "ssa" => 2,
                "vtt" => 3,
                _ => continue,
            };
            let Some(candidate_stem) = path.file_stem().map(|s| s.to_string_lossy().to_lowercase()) else { continue };
            // Exact same name (`movie.srt`) or a language/qualifier suffix separated
                // by a dot (`movie.zh.srt`, `movie.en.forced.ass`).
                if candidate_stem == stem || candidate_stem.starts_with(&format!("{stem}.")) {
                    found.push((rank, path.to_string_lossy().into_owned()));
                }
        }
    }
    found.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.to_lowercase().cmp(&b.1.to_lowercase())));
    found.into_iter().map(|(_, p)| p).collect()
}

/// Subtitle language inferred from a file name such as `movie.zh.srt`.
pub fn external_label(path: &str) -> String {
    let name = Path::new(path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.to_string());
    name
}

#[cfg(test)]
mod tests {
    use super::*;

    const BANNER: &str = "Input #0, matroska,webm, from 'episode.mkv':\n  Duration: 00:24:00.00, start: 0.000000, bitrate: 5000 kb/s\n  Stream #0:0: Video: h264, yuv420p, 1920x1080\n  Stream #0:1(jpn): Audio: aac (LC), 48000 Hz, stereo\n  Stream #0:2[0x3](chi): Subtitle: subrip (srt), 0 kb/s (default)\n  Stream #0:3[0x4](eng): Subtitle: ass (ssa)\n  Stream #0:4[0x5](eng): Subtitle: hdmv_pgs_subtitle (pgssub), 0 kb/s\n";
    #[test]
    fn banner_lists_subtitle_ordinals_codecs_languages_and_bitmap_flag() {
        let streams = parse_subtitle_streams(BANNER);
        assert_eq!(streams.len(), 3);
        assert_eq!(streams[0], EmbeddedSubtitle { ordinal: 0, stream_index: 2, codec: "subrip".into(), language: Some("chi".into()), is_text: true });
        assert_eq!(streams[1].codec, "ass");
        assert_eq!(streams[1].extraction_extension(), "ass");
        assert!(streams[2].codec.starts_with("hdmv_pgs"));
        assert!(!streams[2].is_text);
        assert!(streams[2].display_label().contains("bitmap"));
    }
    #[test]
    fn bitmap_extraction_is_refused_and_text_maps_by_subtitle_ordinal() {
        let streams = parse_subtitle_streams(BANNER);
        assert!(extract_command("ffmpeg.exe", "episode.mkv", &streams[2], "out.srt").is_err());
        let srt = extract_command("ffmpeg.exe", "episode.mkv", &streams[0], "out.srt").unwrap();
        let map = srt.iter().position(|a| a == "-map").unwrap();
        assert_eq!(srt[map + 1], "0:s:0");
        assert!(srt.join(" ").contains("-c:s srt -f srt"));
        let ass = extract_command("ffmpeg.exe", "episode.mkv", &streams[1], "out.ass").unwrap();
        assert!(ass.join(" ").contains("-c:s copy -f ass"));
    }
    #[test]
    fn extraction_names_are_language_tagged_and_never_collide() {
        let dir = std::env::temp_dir().join(format!("anque-sub-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let streams = parse_subtitle_streams(BANNER);
        let first = next_extraction_path(&dir, r"D:\anime\第01集.mkv", &streams[1]);
        assert_eq!(first.file_name().unwrap().to_string_lossy(), "第01集.eng.sub2.ass");
        std::fs::write(&first, b"x").unwrap();
        let second = next_extraction_path(&dir, r"D:\anime\第01集.mkv", &streams[1]);
        assert_eq!(second.file_name().unwrap().to_string_lossy(), "第01集.eng.sub2 (2).ass");
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn external_discovery_matches_stem_case_insensitively_only() {
        let dir = std::env::temp_dir().join(format!("anque-sub-discover-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("Episode 01.mkv");
        std::fs::write(&src, b"x").unwrap();
        std::fs::write(dir.join("episode 01.zh.srt"), b"x").unwrap();
        std::fs::write(dir.join("episode 01.ASS"), b"x").unwrap();
        std::fs::write(dir.join("other.srt"), b"x").unwrap();
        let found = discover_external(&src.to_string_lossy());
        assert_eq!(found.len(), 2);
        assert!(found[0].ends_with("episode 01.zh.srt"));
        assert!(found[1].to_ascii_lowercase().ends_with("episode 01.ass"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}