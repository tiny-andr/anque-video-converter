//! Acceptance tests for the conversion core, ported one-for-one from the
//! Python 1.0.2 suite (tests/test_core.py) plus rewrite-specific checks.

use serde_json::{json, Map, Value};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use av1_batch_converter::ffmpeg::{ffmpeg_command, probe_duration};
use av1_batch_converter::i18n::{tr, Lang, STRINGS};
use av1_batch_converter::naming::{
    default_output_name, plan_outputs, unique_output_path, unique_work_path, PART_SUFFIX,
};
use av1_batch_converter::presets::*;
use av1_batch_converter::progress::*;
use av1_batch_converter::settings::*;

static COUNTER: AtomicU32 = AtomicU32::new(0);

struct TempDir(PathBuf);
impl TempDir {
    fn new(prefix: &str) -> Self {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!("{prefix}_{}_{}", std::process::id(), n));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        TempDir(dir)
    }
    fn path(&self) -> &Path {
        &self.0
    }
}
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn touch(path: &Path) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, b"\0").unwrap();
}

fn placeholders(text: &str) -> HashSet<String> {
    let mut out = HashSet::new();
    let mut rest = text;
    while let Some(start) = rest.find('{') {
        rest = &rest[start + 1..];
        if let Some(end) = rest.find('}') {
            out.insert(rest[..end].to_string());
            rest = &rest[end + 1..];
        } else {
            break;
        }
    }
    out
}

// ------------------------------------------------------------------ strings

#[test]
fn strings_have_unique_keys_and_every_language() {
    let mut seen = HashSet::new();
    for (key, en, zh, ja) in STRINGS {
        assert!(seen.insert(*key), "duplicate key {key}");
        for text in [en, zh, ja] {
            assert!(!text.is_empty(), "{key} has an empty translation");
        }
        for lang in [Lang::Zh, Lang::Ja, Lang::En] {
            assert_ne!(tr(lang, key), "?", "{key} missing lookup");
        }
    }
    assert_eq!(Lang::Zh.next(), Lang::Ja);
    assert_eq!(Lang::Ja.next(), Lang::En);
    assert_eq!(Lang::En.next(), Lang::Zh);
}

#[test]
fn format_placeholders_match_across_languages() {
    for (key, en, zh, ja) in STRINGS {
        let expected = placeholders(en);
        assert_eq!(placeholders(zh), expected, "{key}: zh uses different placeholders");
        assert_eq!(placeholders(ja), expected, "{key}: ja uses different placeholders");
    }
}

#[test]
fn output_folder_strings_exist() {
    for key in [
        "output_dir_choose", "output_dir_clear", "mb_output_failed_msg", "list_stats", "list_running",
        "status_eta", "status_waiting",
    ] {
        assert!(STRINGS.iter().any(|(k, ..)| *k == key), "missing {key}");
    }
}

#[test]
fn no_required_wording() {
    for (key, en, zh, ja) in STRINGS {
        let joined = format!("{en} {zh} {ja}");
        assert!(!joined.contains("必填"), "{key}");
        assert!(!joined.contains("必須"), "{key}");
        assert!(!joined.to_lowercase().contains("required"), "{key}");
    }
}

#[test]
fn every_dropdown_label_exists_in_every_language() {
    for lang in [Lang::Zh, Lang::Ja, Lang::En] {
        for q in Quality::ALL {
            assert_ne!(tr(lang, q.label_key()), "?");
        }
        for r in Resolution::ALL {
            assert_ne!(tr(lang, r.label_key()), "?");
        }
        for key in [
            "resolution", "quality", "tip_resolution", "tip_quality", "log_quality_switched",
            "log_resolution_switched", "log_resolution", "log_resolution_source", "log_resolution_target",
        ] {
            assert_ne!(tr(lang, key), "?", "{key}");
        }
    }
}

// ------------------------------------------------------------------ defaults

#[test]
fn default_output_dir_is_userprofile_videos_as_a_full_path() {
    let profile = std::env::var("USERPROFILE").unwrap_or_else(|_| std::env::var("HOME").unwrap());
    let expected = Path::new(&profile).join("Videos");
    let actual = PathBuf::from(default_output_dir());
    assert_eq!(actual, expected);
    assert!(actual.is_absolute());
    assert!(!default_output_dir().contains('%'));
}

#[test]
fn blank_entry_falls_back_to_the_default() {
    assert_eq!(resolve_output_dir(""), default_output_dir());
    assert_eq!(resolve_output_dir("   "), default_output_dir());
    assert_eq!(resolve_output_dir(r"D:\elsewhere"), r"D:\elsewhere");
}

// ------------------------------------------------------------------ parsing

#[test]
fn ffmpeg_banner_duration() {
    let line = "  Duration: 00:01:02.34, start: 0.000000, bitrate: 1234 kb/s";
    assert!((parse_duration(line).unwrap() - 62.34).abs() < 0.01);
}

#[test]
fn duration_not_available_is_none() {
    assert_eq!(parse_duration("  Duration: N/A, bitrate: N/A"), None);
}

#[test]
fn progress_time() {
    let v = parse_progress_time("frame= 10 time=00:00:12.50 bitrate=1").unwrap();
    assert!((v - 12.5).abs() < 0.01);
    assert_eq!(parse_progress_time("frame= 10"), None);
}

#[test]
fn eta_formatting() {
    assert_eq!(format_seconds(42.0), "42s");
    assert_eq!(format_seconds(200.0), "3m20s");
    assert_eq!(format_seconds(3780.0), "1h03m");
    assert_eq!(format_seconds_opt(None), "--");
    assert_eq!(format_seconds_opt(Some(-5.0)), "--");
    assert_eq!(format_seconds_opt(Some(f64::NAN)), "--");
}

#[test]
fn size_formatting() {
    assert_eq!(format_size(0), "0 MB");
    assert_eq!(format_size(600 * 1024), "600 KB");
    assert_eq!(format_size(6 * 1024 * 1024), "6.0 MB");
    assert_eq!(format_size(2 * 1024 * 1024 * 1024), "2.00 GB");
}

// ------------------------------------------------------------------ progress tracker

#[test]
fn total_set_by_the_duration_probe() {
    let mut t = ProgressTracker::with_total(Some(29.16));
    assert_eq!(t.percent(), None);
    let (pct, _) = t.feed("out_time_us=14580000");
    assert!((pct.unwrap() - 50.0).abs() < 0.1);
}

#[test]
fn duration_before_first_position_is_not_zero_percent() {
    let t = ProgressTracker::with_total(Some(29.16));
    assert_eq!(t.percent(), None);
}

#[test]
fn percent_tracks_out_time() {
    let mut t = ProgressTracker::new();
    t.feed("  Duration: 00:00:20.00, start: 0.000000, bitrate: 1000 kb/s");
    assert_eq!(t.percent(), None);
    let (pct, position) = t.feed("out_time_us=5000000");
    assert!((position - 5.0).abs() < 0.001);
    assert!((pct.unwrap() - 25.0).abs() < 0.001);
}

#[test]
fn end_key_marks_finished() {
    let mut t = ProgressTracker::new();
    t.feed("Duration: 00:00:10.00, start: 0, bitrate: 1");
    t.feed("out_time_us=2000000");
    t.feed("progress=continue");
    assert!(!t.finished);
    t.feed("progress=end");
    assert!(t.finished);
    assert!((t.percent().unwrap() - 100.0).abs() < 0.001);
}

#[test]
fn percent_is_clamped() {
    let mut t = ProgressTracker::new();
    t.feed("Duration: 00:00:10.00, start: 0, bitrate: 1");
    let (pct, _) = t.feed("out_time_us=90000000");
    assert_eq!(pct, Some(100.0));
}

#[test]
fn human_time_line_also_parsed() {
    let mut t = ProgressTracker::new();
    t.feed("Duration: 00:01:00.00, start: 0, bitrate: 1");
    let (pct, _) = t.feed("frame=90 fps=30 time=00:00:30.00 bitrate=1000kbits/s");
    assert!((pct.unwrap() - 50.0).abs() < 0.01);
}

#[test]
fn na_does_not_erase_the_last_position() {
    let mut t = ProgressTracker::with_total(Some(10.0));
    let (pct, _) = t.feed("out_time_us=2000000");
    assert!((pct.unwrap() - 20.0).abs() < 0.01);
    let (pct, pos) = t.feed("out_time_us=N/A");
    assert!((pct.unwrap() - 20.0).abs() < 0.01);
    assert!((pos - 2.0).abs() < 0.01);
}

#[test]
fn probe_duration_survives_a_missing_binary() {
    assert_eq!(probe_duration(r"C:\definitely\no\ffmpeg.exe", "x.mp4"), None);
}

// ------------------------------------------------------------------ naming

#[test]
fn plain_source_keeps_its_name() {
    assert_eq!(default_output_name(r"D:\a\ep1.mkv", None), "ep1.mp4");
    assert_eq!(default_output_name(r"D:\a\ep1.MOV", None), "ep1.mp4");
}

#[test]
fn mp4_source_never_overwrites_itself() {
    assert_eq!(default_output_name(r"D:\a\ep1.mp4", None), "ep1.av1.mp4");
    assert_eq!(default_output_name(r"D:\a\ep1.MP4", None), "ep1.av1.mp4");
}

#[test]
fn extension_is_replaced_not_appended() {
    assert_eq!(default_output_name("clip.webm", None), "clip.mp4");
    assert_eq!(default_output_name("clip.m2ts", None), "clip.mp4");
}

#[test]
fn name_without_extension() {
    assert_eq!(default_output_name("noext", None), "noext.mp4");
}

#[test]
fn same_name_from_two_folders_gets_numbered() {
    let sources = vec![r"C:\one\ep.mp4".to_string(), r"D:\two\ep.mp4".to_string()];
    let plan = plan_outputs(&sources, r"E:\out");
    let get = |s: &str| plan.iter().find(|(src, _)| src == s).unwrap().1.clone();
    assert_eq!(get(r"C:\one\ep.mp4"), r"E:\out\ep.av1.mp4");
    assert_eq!(get(r"D:\two\ep.mp4"), r"E:\out\ep.av1 (2).mp4");
}

#[test]
fn three_sources_with_gap_sizes() {
    let sources = vec![r"C:\a\ep.mkv".to_string(), r"D:\b\ep.webm".to_string()];
    let plan = plan_outputs(&sources, r"E:\out");
    let mut names: Vec<String> = plan
        .iter()
        .map(|(_, p)| Path::new(p).file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    names.sort();
    assert_eq!(names, vec!["ep (2).mp4".to_string(), "ep.mp4".to_string()]);
}

#[test]
fn missing_output_dir_falls_back_to_the_source_folder() {
    let sources = vec![r"C:\a\ep.mkv".to_string()];
    let plan = plan_outputs(&sources, "");
    assert_eq!(plan[0].1, r"C:\a\ep.mp4");
}

#[test]
fn case_insensitive_collision() {
    let sources = vec![r"C:\a\Ep.mkv".to_string(), r"C:\b\eP.mkv".to_string()];
    let plan = plan_outputs(&sources, r"E:\out");
    let names: HashSet<String> = plan
        .iter()
        .map(|(_, p)| Path::new(p).file_name().unwrap().to_string_lossy().to_lowercase())
        .collect();
    assert_eq!(names.len(), 2);
}

#[test]
fn existing_file_in_the_output_folder_is_not_replaced() {
    let tmp = TempDir::new("av1plan");
    touch(&tmp.path().join("ep.mp4"));
    let out = tmp.path().to_string_lossy().into_owned();
    let sources = vec![r"C:\a\ep.mkv".to_string()];
    let plan = plan_outputs(&sources, &out);
    assert_eq!(Path::new(&plan[0].1).file_name().unwrap().to_string_lossy(), "ep (2).mp4");
}

#[test]
fn free_name_when_empty_folder() {
    let tmp = TempDir::new("av1out");
    let (final_path, work) = unique_output_path(tmp.path(), "ep.mp4");
    assert_eq!(final_path, tmp.path().join("ep.mp4"));
    assert!(work.to_string_lossy().ends_with(PART_SUFFIX));
    assert_ne!(final_path, work);
}

#[test]
fn existing_file_is_never_reused() {
    let tmp = TempDir::new("av1uniq");
    touch(&tmp.path().join("ep.mp4"));
    touch(&tmp.path().join("ep (2).mp4"));
    let (final_path, work) = unique_output_path(tmp.path(), "ep.mp4");
    assert_eq!(final_path, tmp.path().join("ep (3).mp4"));
    assert_ne!(final_path.to_string_lossy().to_lowercase(), work.to_string_lossy().to_lowercase());
}

#[test]
fn work_name_never_collides_with_final() {
    let tmp = TempDir::new("av1work");
    for name in ["ep.mp4", "ep (2).mp4"] {
        let (final_path, work) = unique_output_path(tmp.path(), name);
        assert_ne!(final_path, work);
    }
    let final_path = tmp.path().join("ep.mp4");
    let first = unique_work_path(&final_path);
    touch(&first);
    let second = unique_work_path(&final_path);
    assert!(second.to_string_lossy().ends_with(".av1part"));
    assert_ne!(second, first);
    assert!(second.to_string_lossy().contains("ep (2).mp4.av1part"));
}

// ------------------------------------------------------------------ settings

#[test]
fn settings_round_trip() {
    let tmp = TempDir::new("av1cfg");
    let path = tmp.path().join("cfg.json");
    let map: Map<String, Value> = json!({"output_dir": r"E:\out", "concurrency": 3})
        .as_object()
        .unwrap()
        .clone();
    assert!(save_settings(&map, &path));
    assert_eq!(load_settings(&path), map);
}

#[test]
fn missing_file_is_empty_settings() {
    let tmp = TempDir::new("av1cfg");
    assert!(load_settings(&tmp.path().join("nope.json")).is_empty());
}

#[test]
fn corrupt_file_is_empty_settings() {
    let tmp = TempDir::new("av1cfg");
    let path = tmp.path().join("cfg.json");
    fs::write(&path, "{not json").unwrap();
    assert!(load_settings(&path).is_empty());
}

#[test]
fn non_object_json_is_ignored() {
    let tmp = TempDir::new("av1cfg");
    let path = tmp.path().join("cfg.json");
    fs::write(&path, "[1, 2, 3]").unwrap();
    assert!(load_settings(&path).is_empty());
}

#[test]
fn saved_path_must_still_exist() {
    let tmp = TempDir::new("av1cfg");
    let dir = tmp.path().to_string_lossy().into_owned();
    let existing: Map<String, Value> = json!({"output_dir": dir}).as_object().unwrap().clone();
    assert_eq!(saved_path(&existing, "output_dir"), dir);
    let gone: Map<String, Value> = json!({"output_dir": tmp.path().join("gone").to_string_lossy()}).as_object().unwrap().clone();
    assert_eq!(saved_path(&gone, "output_dir"), "");
    let blank: Map<String, Value> = json!({"output_dir": "   "}).as_object().unwrap().clone();
    assert_eq!(saved_path(&blank, "output_dir"), "");
}

#[test]
fn int_setting_is_clamped() {
    let m = |v: Value| -> Map<String, Value> { json!({ "concurrency": v }).as_object().unwrap().clone() };
    assert_eq!(saved_int(&m(json!(99)), "concurrency", 1, 1, 16), 16);
    assert_eq!(saved_int(&m(json!(0)), "concurrency", 1, 1, 16), 1);
    assert_eq!(saved_int(&m(json!("x")), "concurrency", 1, 1, 16), 1);
}

#[test]
fn missing_old_settings_get_defaults() {
    let old: Map<String, Value> = json!({"output_dir": r"C:\Videos", "concurrency": 1, "encoder": "cpu"})
        .as_object()
        .unwrap()
        .clone();
    assert_eq!(saved_choice(&old, "quality", Quality::from_key, Quality::DEFAULT), Quality::Medium);
    assert_eq!(saved_choice(&old, "resolution", Resolution::from_key, Resolution::DEFAULT), Resolution::Source);
}

#[test]
fn saved_choices_survive() {
    let saved: Map<String, Value> = json!({"quality": "low", "resolution": "720p"}).as_object().unwrap().clone();
    assert_eq!(saved_choice(&saved, "quality", Quality::from_key, Quality::DEFAULT), Quality::Low);
    assert_eq!(saved_choice(&saved, "resolution", Resolution::from_key, Resolution::DEFAULT), Resolution::Hd720);
}

#[test]
fn junk_values_fall_back() {
    for junk in [json!("ultra"), json!(""), json!(null), json!(3), json!(["low"]), json!({"key": "low"})] {
        let saved: Map<String, Value> = json!({"quality": junk, "resolution": junk}).as_object().unwrap().clone();
        assert_eq!(saved_choice(&saved, "quality", Quality::from_key, Quality::DEFAULT), Quality::Medium);
        assert_eq!(saved_choice(&saved, "resolution", Resolution::from_key, Resolution::DEFAULT), Resolution::Source);
    }
}

// ------------------------------------------------------------------ ffmpeg command

#[test]
fn ffmpeg_arguments_have_progress_and_temp_target() {
    let args = vec!["-c:v".to_string(), "av1_nvenc".to_string()];
    let cmd = ffmpeg_command("ffmpeg.exe", r"C:\a\ep.mkv", &args, r"E:\out\ep.mp4.av1part");
    let pos = |flag: &str| cmd.iter().position(|a| a == flag).unwrap();
    assert_eq!(cmd[pos("-progress") + 1], "pipe:1");
    assert!(cmd.contains(&"-nostats".to_string()));
    assert_eq!(cmd.last().unwrap(), r"E:\out\ep.mp4.av1part");
    assert_eq!(cmd[pos("-i") + 1], r"C:\a\ep.mkv");
}

#[test]
fn container_is_forced_for_the_temp_extension() {
    let cmd = ffmpeg_command("ffmpeg.exe", "in.mkv", &[], "out.mp4.av1part");
    let pos = |flag: &str| cmd.iter().position(|a| a == flag).unwrap();
    assert_eq!(cmd[pos("-f") + 1], "mp4");
    assert!(pos("-f") < cmd.len() - 1);
}

#[test]
fn never_writes_the_source_path() {
    let source = r"C:\a\ep.mp4";
    let cmd = ffmpeg_command("ffmpeg.exe", source, &[], r"E:\out\ep.av1.mp4.av1part");
    assert_eq!(cmd.iter().filter(|a| *a == source).count(), 1);
    let pos = cmd.iter().position(|a| a == "-i").unwrap();
    assert_eq!(cmd[pos + 1], source);
    assert_ne!(cmd.last().unwrap(), source);
}

// ------------------------------------------------------------------ presets

fn strings(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

/// The full tail after the video/scale arguments: common flags, then AAC at
/// the tier's bitrate. Written out literally so the tests pin the real values.
fn tail(quality: Quality) -> Vec<String> {
    let bitrate = match quality {
        Quality::High => "192k",
        Quality::Medium => "128k",
        Quality::Low => "96k",
    };
    strings(&["-g", "240", "-movflags", "+faststart", "-c:a", "aac", "-b:a", bitrate])
}

#[test]
fn aac_bitrate_follows_the_quality_tier() {
    assert_eq!(audio_kbps(Quality::High), "192");
    assert_eq!(audio_kbps(Quality::Medium), "128");
    assert_eq!(audio_kbps(Quality::Low), "96");
    for backend in ENCODER_BACKENDS {
        for quality in Quality::ALL {
            let full = build_ffmpeg_args(backend.key, quality, Resolution::Source);
            assert!(full.ends_with(&tail(quality)), "{} {quality:?}: {full:?}", backend.key);
            // Audio is encoded once with ffmpeg's built-in AAC encoder at one
            // bitrate; nothing overrides it earlier in the argument list.
            assert_eq!(full.iter().filter(|a| *a == "-c:a").count(), 1);
            assert_eq!(full.iter().filter(|a| *a == "-b:a").count(), 1);
        }
    }
    // Only Medium keeps the 1.0.2 audio bitrate.
    assert_eq!(tail(Quality::Medium), strings(COMMON_ARGS).into_iter().chain(strings(&["-c:a", "aac", "-b:a", "128k"])).collect::<Vec<_>>());
    assert_eq!(common_tail(Quality::High), tail(Quality::High));
    assert_eq!(common_tail(Quality::Medium), tail(Quality::Medium));
    assert_eq!(common_tail(Quality::Low), tail(Quality::Low));
}

#[test]
fn medium_is_the_old_setting_unchanged() {
    let original: &[(&str, &[&str])] = &[
        ("nvidia", &["-preset", "p7", "-rc", "vbr", "-cq", "28", "-b:v", "0", "-tune", "hq"]),
        ("amd", &["-quality", "quality", "-rc", "cqp", "-qp_i", "28", "-qp_p", "28"]),
        ("intel", &["-preset", "7", "-global_quality", "28"]),
        ("cpu", &["-preset", "6", "-crf", "30"]),
        ("cpu_aom", &["-cpu-used", "6", "-crf", "30"]),
    ];
    for (key, args) in original {
        let backend = backend_by_key(key).unwrap();
        assert_eq!(quality_args(backend, Quality::Medium), *args);
        let mut expected = vec!["-c:v".to_string(), backend.codec.to_string()];
        expected.extend(strings(args));
        expected.extend(tail(Quality::Medium));
        let full = build_ffmpeg_args(key, Quality::Medium, Resolution::Source);
        assert_eq!(full, expected);
        assert!(!full.contains(&"-vf".to_string()));
    }
}

#[test]
fn high_and_low_arguments_per_backend() {
    let tiers: &[(&str, &[&str], &[&str])] = &[
        ("nvidia",
         &["-preset", "p7", "-rc", "vbr", "-cq", "22", "-b:v", "0", "-tune", "hq"],
         &["-preset", "p7", "-rc", "vbr", "-cq", "34", "-b:v", "0", "-tune", "hq"]),
        ("amd",
         &["-quality", "quality", "-rc", "cqp", "-qp_i", "22", "-qp_p", "22"],
         &["-quality", "quality", "-rc", "cqp", "-qp_i", "34", "-qp_p", "34"]),
        ("intel", &["-preset", "7", "-global_quality", "22"], &["-preset", "7", "-global_quality", "34"]),
        ("cpu", &["-preset", "6", "-crf", "24"], &["-preset", "6", "-crf", "36"]),
        ("cpu_aom", &["-cpu-used", "6", "-crf", "24"], &["-cpu-used", "6", "-crf", "36"]),
    ];
    for (key, high, low) in tiers {
        let backend = backend_by_key(key).unwrap();
        for (quality, args) in [(Quality::High, *high), (Quality::Low, *low)] {
            assert_eq!(quality_args(backend, quality), args, "{key} {quality:?}");
            let mut expected = vec!["-c:v".to_string(), backend.codec.to_string()];
            expected.extend(strings(args));
            expected.extend(tail(quality));
            assert_eq!(build_ffmpeg_args(key, quality, Resolution::Source), expected);
        }
    }
}

#[test]
fn only_the_video_quality_knob_moves_between_tiers() {
    let knobs = ["-cq", "-qp_i", "-qp_p", "-global_quality", "-crf"];
    for backend in ENCODER_BACKENDS {
        let medium = quality_args(backend, Quality::Medium);
        for quality in [Quality::High, Quality::Low] {
            let args = quality_args(backend, quality);
            assert_eq!(args.len(), medium.len());
            let mut diffs = 0;
            for i in 0..args.len() {
                if args[i] != medium[i] {
                    diffs += 1;
                    assert!(i > 0 && knobs.contains(&medium[i - 1]), "{} {:?} changed {}", backend.key, quality, medium[i]);
                    let m: i32 = medium[i].parse().unwrap();
                    let v: i32 = args[i].parse().unwrap();
                    assert_eq!(v < m, quality == Quality::High);
                    assert_eq!((v - m).abs(), 6);
                }
            }
            assert!(diffs > 0, "{} changed nothing", backend.key);
        }
    }
}

#[test]
fn default_tier_is_medium_and_order_is_high_medium_low() {
    assert_eq!(Quality::DEFAULT, Quality::Medium);
    let keys: Vec<&str> = Quality::ALL.iter().map(|q| q.key()).collect();
    assert_eq!(keys, vec!["high", "medium", "low"]);
}

#[test]
fn unknown_quality_falls_back_to_medium() {
    assert_eq!(Quality::from_key("ultra"), None);
    for backend in ENCODER_BACKENDS {
        assert_eq!(build_ffmpeg_args(backend.key, Quality::Medium, Resolution::Source), {
            let mut expected = vec!["-c:v".to_string(), backend.codec.to_string()];
            expected.extend(strings(quality_args(backend, Quality::Medium)));
            expected.extend(tail(Quality::Medium));
            expected
        });
    }
    // Unknown backend keys fall back to nvidia exactly like 1.0.2.
    assert_eq!(
        build_ffmpeg_args("does-not-exist", Quality::Medium, Resolution::Source),
        build_ffmpeg_args("nvidia", Quality::Medium, Resolution::Source)
    );
}

#[test]
fn default_and_order_of_resolutions() {
    assert_eq!(Resolution::DEFAULT, Resolution::Source);
    let presets: Vec<(&str, Option<(u32, u32)>)> = Resolution::ALL.iter().map(|r| (r.key(), r.size())).collect();
    assert_eq!(
        presets,
        vec![("source", None), ("2160p", Some((3840, 2160))), ("1080p", Some((1920, 1080))), ("720p", Some((1280, 720)))]
    );
    for junk in ["8k", "", "SOURCE", "4k"] {
        assert_eq!(Resolution::from_key(junk), None);
    }
}

#[test]
fn source_keeps_the_exact_arguments_without_a_filter() {
    assert_eq!(scale_filter(Resolution::Source), None);
    let mut expected = strings(&["-c:v", "libaom-av1", "-cpu-used", "6", "-crf", "24"]);
    expected.extend(tail(Quality::High));
    assert_eq!(build_ffmpeg_args("cpu_aom", Quality::High, Resolution::Source), expected);
}

#[test]
fn filter_caps_at_target_never_upscales_and_keeps_aspect() {
    for (key, (w, h)) in [("2160p", (3840, 2160)), ("1080p", (1920, 1080)), ("720p", (1280, 720))] {
        let expected = format!(
            "scale=w='min({w},iw)':h='min({h},ih)':force_original_aspect_ratio=decrease:force_divisible_by=2:flags=lanczos"
        );
        assert_eq!(scale_filter(Resolution::from_key(key).unwrap()), Some(expected));
    }
}

#[test]
fn quality_and_resolution_combine() {
    let full = build_ffmpeg_args("nvidia", Quality::Low, Resolution::Fhd1080);
    let mut expected = strings(&["-c:v", "av1_nvenc", "-preset", "p7", "-rc", "vbr", "-cq", "34", "-b:v", "0", "-tune", "hq", "-vf"]);
    expected.push(scale_filter(Resolution::Fhd1080).unwrap());
    expected.extend(tail(Quality::Low));
    assert_eq!(full, expected);
    assert_eq!(full.iter().filter(|a| *a == "-vf").count(), 1);
    assert!(full.ends_with(&tail(Quality::Low)));
}

#[test]
fn backends_are_in_preference_order() {
    let keys: Vec<&str> = ENCODER_BACKENDS.iter().map(|b| b.key).collect();
    assert_eq!(keys, vec!["nvidia", "amd", "intel", "cpu", "cpu_aom"]);
    let codecs: Vec<&str> = ENCODER_BACKENDS.iter().map(|b| b.codec).collect();
    assert_eq!(codecs, vec!["av1_nvenc", "av1_amf", "av1_qsv", "libsvtav1", "libaom-av1"]);
    assert_eq!(knob_summary("nvidia", Quality::Medium), "CQ 28 · VBR · P7");
    assert_eq!(knob_summary("cpu", Quality::Low), "CRF 36 · Preset 6");
    assert_eq!(knob_summary("amd", Quality::High), "QP 22 · CQP");
    assert_eq!(knob_summary("intel", Quality::Medium), "Global Q 28 · Preset 7");
    assert_eq!(knob_summary("cpu_aom", Quality::High), "CRF 24 · cpu-used 6");
}