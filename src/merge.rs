//! Pure planning for ordered same-template merge.
//!
//! One FFmpeg invocation decodes every segment, normalises each to the locked
//! canvas / frame rate / stereo 48 kHz audio and concatenates in memory with
//! the `concat` filter, then encodes one deliverable with the task's template.
//! There is no intermediate encode, so no quality is lost to a pre-pass and
//! hard cuts are exact segment boundaries. Segment trims and burned subtitles
//! are applied on each input's original timeline before normalisation. Missing
//! soundtracks inside a mixed merge become real silence; a merge whose sources
//! all lack audio stays video-only.

use crate::formats::{Container, OutputTemplate, Resolution};

/// FFmpeg numeric rates and sample counts are rounded at this precision.
pub const MERGE_FPS_FALLBACK: f64 = 30.0;
pub const MERGE_SAMPLE_RATE: u32 = 48_000;

/// One input as actually used for the final encode. Times are in seconds of
/// the source's original timeline; `duration_sec` is the kept region length.
#[derive(Clone, Debug, PartialEq)]
pub struct MergeSegment {
    pub index: usize,
    pub has_audio: bool,
    pub duration_sec: f64,
    pub source_fps: Option<f64>,
    pub pixel_format: &'static str,
    /// `subtitles=burn_0.srt`-style filter relative to the work folder, applied
    /// on the normalised canvas; never a soft track.
    pub burn_filter: Option<String>,
    /// Automatic HDR→SDR chain for this segment, or `None` for ordinary SDR.
    /// Runs right after the frame-exact trim and before canvas normalisation,
    /// so scaling and burn-in both operate on the final SDR colours.
    pub tone_map: Option<String>,
    /// `(start_frame, end_frame_inclusive)` for frame-exact trimming.
    pub frame_trim: Option<(u64, u64)>,
    /// Source timeline bounds for audio: `[start_sec, end_sec)`.
    pub audio_start_sec: f64,
    pub audio_end_sec: f64,
}

/// Round down to an even dimension, never below 2.
pub fn even_dimension(v: f64) -> u32 {
    if !v.is_finite() || v < 2.0 {
        return 2;
    }
    ((v.floor() as u32) / 2 * 2).max(2)
}

/// The one output raster every segment is normalised into.
///
/// * An explicit resolution preset is authoritative in both directions:
///   every source is scaled (up or down) to that exact even raster.
/// * `Source` has no preset. The highest-pixel-count source sets the canvas,
///   retaining its native quality and orientation; ties keep the first clip.
///   Smaller same-aspect sources are then enlarged into it rather than left
///   at native size with black margins.
///
/// `dims` are `(width, height)` of each input's first video. Aspect-ratio
/// differences are handled later by cover-scaling and centred cropping, so
/// this function never invents a padded or square canvas for mixed aspect.
pub fn choose_merge_canvas(resolution: Resolution, dims: &[(u32, u32)]) -> Option<(u32, u32)> {
    let first = *dims.first()?;
    if first.0 == 0 || first.1 == 0 || dims.iter().any(|(w, h)| *w == 0 || *h == 0) {
        return None;
    }
    if let Some((w, h)) = resolution.size() {
        return Some((even_dimension(w as f64), even_dimension(h as f64)));
    }
    let mut best = first;
    let mut best_area = first.0 as u64 * first.1 as u64;
    for &(w, h) in dims.iter().skip(1) {
        let area = w as u64 * h as u64;
        if area > best_area {
            best = (w, h);
            best_area = area;
        }
    }
    Some((even_dimension(best.0 as f64), even_dimension(best.1 as f64)))
}

/// Output frame rate is the first input's nominal rate when known, otherwise
/// a predictable 30 fps. Every input is resampled to this rate.
pub fn choose_merge_fps(first_fps: Option<f64>) -> f64 {
    match first_fps {
        Some(f) if f.is_finite() && (1.0..=240.0).contains(&f) => f,
        _ => MERGE_FPS_FALLBACK,
    }
}

pub fn output_has_audio(segments: &[MergeSegment]) -> bool {
    segments.iter().any(|s| s.has_audio)
}

/// Build the filter graph. `include_audio` is false only for the video-only
/// analysis pass of target-size mode, which must not waste time or statistics
/// on a soundtrack it will not deliver.
pub fn merge_filtergraph(segments: &[MergeSegment], canvas: (u32, u32), fps: f64, include_audio: bool) -> Result<String, String> {
    merge_filtergraph_with_sdr_output(segments, canvas, fps, include_audio, false)
}

/// Same graph with an optional final SDR stamp. `sdr_output` is true when at
/// least one segment was automatic HDR→SDR: the concatenated picture is then
/// explicitly tagged limited-range BT.709 primaries/matrix/transfer, so a
/// sparse SDR first segment (or an untouched untagged SDR input) cannot leave
/// the merged frames with unknown colour tags. Ordinary SDR merges keep the
/// original graph byte-for-byte.
pub fn merge_filtergraph_with_sdr_output(
    segments: &[MergeSegment],
    canvas: (u32, u32),
    fps: f64,
    include_audio: bool,
    sdr_output: bool,
) -> Result<String, String> {
    let (width, height) = canvas;
    if segments.len() < 2 {
        return Err("a merge needs at least two segments".into());
    }
    if width < 2 || height < 2 || width % 2 != 0 || height % 2 != 0 {
        return Err(format!("invalid merge canvas {width}x{height}"));
    }
    if !fps.is_finite() || !(1.0..=240.0).contains(&fps) {
        return Err(format!("invalid merge frame rate {fps}"));
    }
    let audio_out = include_audio && output_has_audio(segments);
    let mut chains: Vec<String> = Vec::new();
    for seg in segments {
        let i = seg.index;
        if !seg.duration_sec.is_finite() || seg.duration_sec <= 0.0 {
            return Err(format!("segment {i} has no positive duration"));
        }
        let mut v = String::new();
        if let Some((start, end)) = seg.frame_trim {
            // Frame-exact trim first, resetting timestamps so the normalised
            // clip starts at zero and contributes exactly the kept frames.
            v.push_str(&format!("trim=start_frame={start}:end_frame={},setpts=PTS-STARTPTS,", end + 1));
        } else {
            v.push_str("setpts=PTS-STARTPTS,");
        }
        // Mixed merges may contain both SDR and HDR segments. Each HDR input
        // is mapped on its own timeline before normalisation; SDR inputs are
        // left untouched and only share the final SDR encoder settings.
        if let Some(map) = &seg.tone_map {
            v.push_str(map);
            v.push(',');
        }
        // Every clip is scaled proportionally in BOTH directions to cover the
        // common canvas: smaller sources are enlarged, larger sources reduced.
        // force_original_aspect_ratio=increase preserves shape; the centered
        // crop removes only the unavoidable aspect-ratio overflow. No pad and
        // no black bars are ever inserted.
        v.push_str(&format!(
            "fps={fps:.6},scale=w={width}:h={height}:force_original_aspect_ratio=increase:force_divisible_by=2:reset_sar=1:flags=lanczos,crop={width}:{height},setsar=1,"
        ));
        // Burn after normalisation so glyphs rasterise at exactly the final
        // canvas and cannot be cropped or distorted with the source picture.
        // A trim reset PTS to zero, so temporarily shift it back onto the
        // source timeline that the subtitle timestamps refer to; then reset
        // again for concat.
        if let Some(burn) = &seg.burn_filter {
            let offset = if seg.frame_trim.is_some() { seg.audio_start_sec.max(0.0) } else { 0.0 };
            if offset > 0.0 {
                v.push_str(&format!("setpts=PTS+{offset:.6}/TB,{burn},setpts=PTS-STARTPTS,"));
            } else {
                v.push_str(&format!("{burn},setpts=PTS-STARTPTS,"));
            }
        }
        v.push_str(&format!("format={}", seg.pixel_format));
        chains.push(format!("[{i}:v:0]{v}[v{i}]"));
        if audio_out {
            if seg.has_audio {
                let start = seg.audio_start_sec.max(0.0);
                let end = seg.audio_end_sec.max(start);
                chains.push(format!(
                    "[{i}:a:0]atrim=start={start:.6}:end={end:.6},asetpts=PTS-STARTPTS,aresample={MERGE_SAMPLE_RATE}:async=1:first_pts=0,aformat=sample_fmts=fltp:sample_rates={MERGE_SAMPLE_RATE}:channel_layouts=stereo,apad=whole_dur={:.6},atrim=start=0:end={:.6},asetpts=PTS-STARTPTS[a{i}]",
                    seg.duration_sec, seg.duration_sec
                ));
            } else {
                // A silent segment inside a merge with sound still needs an
                // audio leg of exactly its picture duration.
                chains.push(format!(
                    "anullsrc=r={MERGE_SAMPLE_RATE}:cl=stereo,atrim=start=0:end={:.6},aformat=sample_fmts=fltp:sample_rates={MERGE_SAMPLE_RATE}:channel_layouts=stereo,asetpts=PTS-STARTPTS[a{i}]",
                    seg.duration_sec
                ));
            }
        }
    }
    let mut inputs = String::new();
    for seg in segments {
        inputs.push_str(&format!("[v{}]", seg.index));
        if audio_out {
            inputs.push_str(&format!("[a{}]", seg.index));
        }
    }
    let n = segments.len();
    let (video_label, audio_tail) = if sdr_output { ("vcat", if audio_out { "[aout]" } else { "" }) } else { ("vout", if audio_out { "[aout]" } else { "" }) };
    if audio_out {
        chains.push(format!("{inputs}concat=n={n}:v=1:a=1[{video_label}]{audio_tail}"));
    } else {
        chains.push(format!("{inputs}concat=n={n}:v=1:a=0[{video_label}]"));
    }
    if sdr_output {
        chains.push("[vcat]setparams=range=limited:color_primaries=bt709:color_trc=bt709:colorspace=bt709[vout]".into());
    }
    Ok(chains.join(";"))
}

/// Full delivery command arguments (including argv[0]). `video_args` already
/// includes the codec, rate control and colour tags, but no `-vf`: all picture
/// normalisation is in the filter graph. `audio_args` are the encoder options
/// without `-vn`.
#[allow(clippy::too_many_arguments)]
pub fn merge_encode_command(
    ffmpeg: &str,
    sources: &[String],
    filtergraph: &str,
    audio_out: bool,
    video_args: &[String],
    audio_args: &[String],
    output_path: &str,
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
    ];
    for src in sources {
        cmd.push("-i".into());
        cmd.push(src.clone());
    }
    cmd.extend(["-filter_complex".into(), filtergraph.to_string(), "-map".into(), "[vout]".into()]);
    if audio_out {
        cmd.extend(["-map".into(), "[aout]".into(), "-sn".into(), "-dn".into()]);
    } else {
        cmd.push("-an".into());
    }
    cmd.extend(video_args.iter().cloned());
    if audio_out {
        cmd.extend(audio_args.iter().cloned());
    }
    if container.faststart() {
        cmd.extend(["-movflags".into(), "+faststart".into()]);
    }
    cmd.extend(["-f".into(), container.muxer().into(), output_path.to_string()]);
    cmd
}

/// Video-only analysis pass for two-pass target-size merge encodes. Output
/// goes to the OS null device; statistics are written by the encoder itself.
pub fn merge_analysis_command(ffmpeg: &str, sources: &[String], filtergraph_video_only: &str, first_pass_video_args: &[String]) -> Vec<String> {
    let null_sink = if cfg!(windows) { "NUL" } else { "/dev/null" };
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
    for src in sources {
        cmd.push("-i".into());
        cmd.push(src.clone());
    }
    cmd.extend(["-filter_complex".into(), filtergraph_video_only.to_string(), "-map".into(), "[vout]".into(), "-an".into()]);
    cmd.extend(first_pass_video_args.iter().cloned());
    cmd.extend(["-f".into(), "null".into(), null_sink.to_string()]);
    cmd
}

/// Remove any simple `-vf <filter>` pair from quality encoder arguments.
/// For merge all picture filters live in the shared filter graph, so a second
/// `-vf` (for example the resolution preset's scale) must not reach FFmpeg.
pub fn strip_video_filter_args(args: &[String]) -> Vec<String> {
    let mut out = Vec::with_capacity(args.len());
    let mut i = 0;
    while i < args.len() {
        if args[i] == "-vf" {
            i += 2;
            continue;
        }
        out.push(args[i].clone());
        i += 1;
    }
    out
}

/// Expected frame count after normalisation. When every source already runs
/// at the chosen rate the result is exact: sum of kept source frames. With
/// mixed frame rates each segment is independently converted, so allow a
/// small rounding window per converted segment.
pub fn expected_merge_frames(segments: &[MergeSegment], fps: f64) -> (f64, f64) {
    let mut expected = 0.0;
    let mut tolerance = 0.0;
    for seg in segments {
        let rounded = (seg.duration_sec * fps).round().max(1.0);
        expected += rounded;
        let same_rate = seg.source_fps.map(|f| (f - fps).abs() <= 0.02).unwrap_or(false);
        if !same_rate {
            tolerance += 2.0;
        }
    }
    (expected, tolerance)
}

/// Template's lossy audio arguments without the private-pass `-vn` marker.
pub fn merge_audio_args(template: &OutputTemplate, quality: crate::formats::Quality) -> Vec<String> {
    let mut all = crate::formats::audio_encode_args_for(template.audio, quality);
    if all.first().map(|s| s == "-vn").unwrap_or(false) {
        all.remove(0);
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formats::{template_by_id, Quality};

    fn seg(i: usize, dur: f64, audio: bool, trim: Option<(u64, u64)>) -> MergeSegment {
        MergeSegment {
            index: i,
            has_audio: audio,
            duration_sec: dur,
            source_fps: Some(25.0),
            pixel_format: "yuv420p",
            burn_filter: if i == 1 { Some("subtitles=burn_1.srt".into()) } else { None },
            tone_map: None,
            frame_trim: trim,
            audio_start_sec: 1.0,
            audio_end_sec: 2.0,
        }
    }

    #[test]
    fn canvas_is_even_and_uses_presets_exactly_while_source_picks_the_largest_clip() {
        assert_eq!(choose_merge_canvas(Resolution::Source, &[(1921, 1081), (640, 360)]), Some((1920, 1080)));
        // Mixed orientation no longer invents a square padded canvas: equal
        // pixel counts keep the first clip's aspect as the project canvas.
        assert_eq!(choose_merge_canvas(Resolution::Source, &[(640, 360), (360, 640)]), Some((640, 360)));
        // The 1080p source wins regardless of order; the smaller clip is
        // cover-scaled up into it by the filter graph.
        assert_eq!(choose_merge_canvas(Resolution::Source, &[(640, 360), (1920, 1080)]), Some((1920, 1080)));
        assert_eq!(choose_merge_canvas(Resolution::Source, &[(1280, 720), (1920, 1080)]), Some((1920, 1080)));
        assert_eq!(choose_merge_canvas(Resolution::Source, &[(1280, 720), (3840, 2160), (1920, 1080)]), Some((3840, 2160)));
        // A selected preset is the output raster both ways: it reduces 4K and
        // enlarges a 360p or 720p clip to the chosen 1080p/720p canvas.
        assert_eq!(choose_merge_canvas(Resolution::Fhd1080, &[(1920, 1080), (1280, 720)]), Some((1920, 1080)));
        assert_eq!(choose_merge_canvas(Resolution::Fhd1080, &[(640, 360), (1280, 720)]), Some((1920, 1080)));
        assert_eq!(choose_merge_canvas(Resolution::Hd720, &[(1920, 1080), (640, 480)]), Some((1280, 720)));
        assert_eq!(choose_merge_canvas(Resolution::Uhd2160, &[(640, 360)]), Some((3840, 2160)));
        assert_eq!(choose_merge_canvas(Resolution::Source, &[]), None);
        assert_eq!(choose_merge_canvas(Resolution::Source, &[(0, 100)]), None);
        assert_eq!(choose_merge_fps(Some(29.97)), 29.97);
        assert_eq!(choose_merge_fps(None), 30.0);
        assert_eq!(choose_merge_fps(Some(0.0)), 30.0);
    }

    #[test]
    fn graph_cover_scales_both_ways_then_burns_and_concatenates_in_list_order() {
        let mut segs = vec![seg(0, 2.0, true, None), seg(1, 1.24, true, Some((10, 40)))];
        segs[0].source_fps = Some(30.0);
        let graph = merge_filtergraph(&segs, (1280, 720), 25.0, true).unwrap();
        let links: Vec<&str> = graph.split(';').collect();
        // v0, a0, v1, a1, concat
        assert_eq!(links.len(), 5, "{graph}");
        assert!(links[0].starts_with("[0:v:0]setpts=PTS-STARTPTS,fps=25.000000,scale=w=1280:h=720:force_original_aspect_ratio=increase:force_divisible_by=2:reset_sar=1:flags=lanczos,crop=1280:720,setsar=1,format=yuv420p[v0]"), "{}", links[0]);
        assert!(!links[0].contains("pad=") && !links[0].contains("decrease") && !links[0].contains("min(iw"), "merge never shrinks-only or pads: {}", links[0]);
        // Trim is inclusive, then normalisation, then the burned subtitle is
        // rendered at final canvas size on its original source timestamp.
        assert!(links[2].starts_with("[1:v:0]trim=start_frame=10:end_frame=41,setpts=PTS-STARTPTS,fps=25.000000,scale=w=1280:h=720:force_original_aspect_ratio=increase:force_divisible_by=2:reset_sar=1:flags=lanczos,crop=1280:720,setsar=1,setpts=PTS+1.000000/TB,subtitles=burn_1.srt,setpts=PTS-STARTPTS,format=yuv420p[v1]"), "{}", links[2]);
        assert!(links[1].contains("atrim=start=1.000000:end=2.000000") && links[1].contains("apad=whole_dur=2.000000") && links[1].contains("atrim=start=0:end=2.000000"), "{}", links[1]);
        assert!(links[3].contains("atrim=start=1.000000:end=2.000000") && links[3].contains("apad=whole_dur=1.240000"), "{}", links[3]);
        assert_eq!(links[4], "[v0][a0][v1][a1]concat=n=2:v=1:a=1[vout][aout]");
    }

    #[test]
    fn hdr_segments_are_tone_mapped_after_trim_and_before_scaling_and_burn_in() {
        let mut segs = vec![seg(0, 2.0, true, None), seg(1, 1.24, true, Some((10, 40)))];
        segs[0].tone_map = Some("TMAP0".into());
        segs[1].tone_map = Some("TMAP1".into());
        let graph = merge_filtergraph(&segs, (640, 360), 25.0, true).unwrap();
        let links: Vec<&str> = graph.split(';').collect();
        assert!(links[0].starts_with("[0:v:0]setpts=PTS-STARTPTS,TMAP0,fps=25.000000,scale="), "{}", links[0]);
        assert!(links[2].starts_with("[1:v:0]trim=start_frame=10:end_frame=41,setpts=PTS-STARTPTS,TMAP1,fps=25.000000,scale="), "{}", links[2]);
        let burn_at = links[2].find("subtitles=burn_1.srt").unwrap();
        let map_at = links[2].find("TMAP1").unwrap();
        let trim_at = links[2].find("trim=start_frame=10").unwrap();
        assert!(trim_at < map_at && map_at < burn_at, "trim → colour map → normalise → SDR subtitle burn: {}", links[2]);
        let mut mixed = segs.clone();
        mixed[1].tone_map = None;
        let mixed_graph = merge_filtergraph(&mixed, (640, 360), 25.0, true).unwrap();
        let mixed_links: Vec<&str> = mixed_graph.split(';').collect();
        assert!(mixed_links[0].contains("TMAP0") && !mixed_links[2].contains("TMAP"), "{mixed_graph}");
    }

    #[test]
    fn missing_audio_becomes_silence_of_segment_length_and_video_only_stays_silent() {
        let mixed = vec![seg(0, 2.0, true, None), seg(1, 1.5, false, None)];
        let graph = merge_filtergraph(&mixed, (640, 360), 25.0, true).unwrap();
        assert!(graph.contains("anullsrc=r=48000:cl=stereo") && graph.contains("asetpts=PTS-STARTPTS[a1]"), "{graph}");
        assert!(graph.contains("anullsrc=r=48000:cl=stereo,atrim=start=0:end=1.500000"), "{graph}");
        assert!(graph.contains("concat=n=2:v=1:a=1[vout][aout]"));
        // Analysis pass never builds audio legs.
        let video_only = merge_filtergraph(&mixed, (640, 360), 25.0, false).unwrap();
        assert!(!video_only.contains("[a") && video_only.ends_with("concat=n=2:v=1:a=0[vout]"), "{video_only}");
        // All-silent sources produce no audio at all.
        let silent = vec![seg(0, 2.0, false, None), seg(1, 1.0, false, None)];
        assert!(!output_has_audio(&silent));
        let graph = merge_filtergraph(&silent, (640, 360), 25.0, true).unwrap();
        assert!(!graph.contains("anullsrc") && graph.ends_with("concat=n=2:v=1:a=0[vout]"), "{graph}");
        assert!(merge_filtergraph(&silent[..1], (640, 360), 25.0, true).is_err());
        assert!(merge_filtergraph(&silent, (0, 360), 25.0, true).is_err());
    }

    #[test]
    fn delivery_command_maps_one_picture_and_optional_audio_into_locked_container() {
        let template = template_by_id("h264-mp4").unwrap();
        let segs = vec![seg(0, 2.0, true, None), seg(1, 1.0, true, None)];
        let graph = merge_filtergraph(&segs, (640, 360), 25.0, true).unwrap();
        let video = vec!["-c:v".to_string(), "libx264".to_string(), "-preset".to_string(), "medium".to_string(), "-crf".to_string(), "23".to_string()];
        let audio = merge_audio_args(template, Quality::Medium);
        assert_eq!(audio.join(" "), "-c:a aac -b:a 128k");
        let sources = vec!["C:/in/a one.mp4".to_string(), "C:/in/b two.mp4".to_string()];
        let args = merge_encode_command("ffmpeg.exe", &sources, &graph, true, &video, &audio, "C:/out/final.mp4.part", template.container);
        let pair = |a: &str, b: &str| args.windows(2).any(|w| w[0] == a && w[1] == b);
        assert_eq!(args.iter().filter(|a| *a == "-i").count(), 2);
        assert!(pair("-filter_complex", &graph));
        assert!(args.windows(2).any(|w| w[0] == "-map" && w[1] == "[vout]"));
        assert!(args.windows(2).any(|w| w[0] == "-map" && w[1] == "[aout]"));
        assert!(pair("-c:a", "aac") && pair("-b:a", "128k"));
        assert!(pair("-movflags", "+faststart"));
        assert!(pair("-f", "mp4"), "explicit muxer is required because work path ends in .part");
        assert_eq!(args.last().unwrap(), "C:/out/final.mp4.part");
        assert!(!args.iter().any(|a| a == "-vf"), "graph owns all picture filters: {args:?}");
        // Video-only: no audio map, audio args or anullsrc; -an blocks surprise tracks.
        let args = merge_encode_command("ffmpeg.exe", &sources, &graph, false, &video, &audio, "C:/out/final.mp4.part", template.container);
        assert!(args.contains(&"-an".to_string()));
        assert!(!args.windows(2).any(|w| w[0] == "-map" && w[1] == "[aout]"));
        assert!(!args.contains(&"-c:a".to_string()));
        // Analysis command writes null only and carries video encoder args.
        let analysis = merge_analysis_command("ffmpeg.exe", &sources, &graph, &video);
        assert!(analysis.windows(2).any(|w| w == ["-f", "null"]));
        assert_eq!(analysis.last().map(|s| s == "NUL" || s == "/dev/null").unwrap_or(false), true);
        assert!(!analysis.contains(&"-c:a".to_string()) && analysis.windows(2).any(|w| w == ["-an", "-an"]) == false);
    }

    #[test]
    fn expected_frames_are_exact_at_native_rate_and_allow_conversion_rounding() {
        let same = vec![seg(0, 2.0, true, None), seg(1, 1.24, true, Some((1, 31)))];
        let (expected, tol) = expected_merge_frames(&same, 25.0);
        assert_eq!((expected, tol), (50.0 + 31.0, 0.0));
        // The worker strips a resolution preset's -vf; codec arguments stay.
        let stripped = strip_video_filter_args(&["-c:v".into(), "libx264".into(), "-crf".into(), "23".into(), "-vf".into(), "scale=1280:720".into(), "-g".into(), "240".into()]);
        assert_eq!(stripped.join(" "), "-c:v libx264 -crf 23 -g 240");
        let mut mixed = same.clone();
        mixed[0].source_fps = Some(30.0);
        let (expected, tol) = expected_merge_frames(&mixed, 25.0);
        assert!((expected - 81.0).abs() < 1e-9);
        assert_eq!(tol, 2.0);
    }
}