//! Acceptance tests for the conversion core, ported one-for-one from the
//! Python 1.0.2 suite (tests/test_core.py) plus rewrite-specific checks.

use serde_json::{json, Map, Value};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use anque_video_converter::ffmpeg::{
    audio_command, ffmpeg_command, finalize_command, parse_segment_list, probe_duration, video_run_command,
};
use anque_video_converter::i18n::{tr, Lang, STRINGS};
use anque_video_converter::naming::{
    effective_file_name_mode, next_free_output_path, original_name_blocked, original_output_name, plan_outputs, random_suffix,
    suffixed_output_name, unique_output_path, unique_work_path, PART_SUFFIX,
};
use anque_video_converter::presets::*;
use anque_video_converter::progress::*;
use anque_video_converter::settings::*;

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
    assert_eq!(anque_video_converter::ffmpeg::probe_media(r"C:\definitely\no\ffmpeg.exe", "x.mp4"), None);
}

// ------------------------------------------------------------------ naming

fn original() -> FileNameMode {
    FileNameMode::Original
}

fn random_suffix_mode() -> FileNameMode {
    FileNameMode::RandomSuffix
}

fn random_suffix_plan_name(source: &str, output_dir: &str, mode: FileNameMode) -> String {
    let plan = plan_outputs(&[source.to_string()], output_dir, mode);
    Path::new(&plan[0].1).file_name().unwrap().to_string_lossy().into_owned()
}

fn split_four_letter_suffix(name: &str, base: &str) -> Option<String> {
    let rest = name.strip_prefix(&format!("{base}-"))?;
    let suffix = rest.strip_suffix(".mp4")?;
    if suffix.len() == 4 && suffix.bytes().all(|b| b.is_ascii_lowercase()) {
        Some(suffix.to_string())
    } else {
        None
    }
}

#[test]
fn original_mode_keeps_the_source_main_name_as_plain_mp4() {
    for source in [r"D:\a\ep1.mp4", r"D:\a\ep1.MP4", r"D:\a\ep1.mkv", r"D:\a\ep1.MOV", r"D:\a\ep1.webm", r"D:\a\ep1.m2ts"] {
        let name = original_output_name(source);
        assert_eq!(name, "ep1.mp4", "{source}");
        assert!(!name.contains(".av1"), "the old automatic .av1 insert is gone: {source}");
    }
    assert_eq!(original_output_name("noext"), "noext.mp4");
    assert_eq!(original_output_name(r"D:\a\旅行.final.mkv"), "旅行.final.mp4");
}

#[test]
fn random_suffix_uses_exactly_four_lowercase_ascii_letters() {
    let mut seen = HashSet::new();
    for _ in 0..512 {
        let s = random_suffix();
        assert_eq!(s.len(), 4);
        assert!(s.bytes().all(|b| b.is_ascii_lowercase()), "not four lowercase ASCII letters: {s:?}");
        seen.insert(s);
    }
    assert!(seen.len() > 400, "the OS random source should not repeat constantly ({} distinct draws)", seen.len());
    assert_eq!(suffixed_output_name(r"D:\a\旅行.MP4", "abcd"), "旅行-abcd.mp4");
    assert_eq!(suffixed_output_name("clip.webm", "zqjm"), "clip-zqjm.mp4");
}

#[test]
fn original_mode_outside_the_source_folder_no_longer_inserts_av1() {
    let plan = plan_outputs(&[r"D:\a\ep.mp4".to_string()], r"E:\out", original());
    assert_eq!(plan[0].1, r"E:\out\ep.mp4");
}

#[test]
fn same_name_from_two_folders_gets_numbered_without_av1() {
    let sources = vec![r"C:\one\ep.mp4".to_string(), r"D:\two\ep.mp4".to_string()];
    let plan = plan_outputs(&sources, r"E:\out", original());
    let get = |s: &str| plan.iter().find(|(src, _)| src == s).unwrap().1.clone();
    assert_eq!(get(r"C:\one\ep.mp4"), r"E:\out\ep.mp4");
    assert_eq!(get(r"D:\two\ep.mp4"), r"E:\out\ep (2).mp4");
}

#[test]
fn three_sources_with_gap_sizes() {
    let sources = vec![r"C:\a\ep.mkv".to_string(), r"D:\b\ep.webm".to_string()];
    let plan = plan_outputs(&sources, r"E:\out", original());
    let mut names: Vec<String> = plan
        .iter()
        .map(|(_, p)| Path::new(p).file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    names.sort();
    assert_eq!(names, vec!["ep (2).mp4".to_string(), "ep.mp4".to_string()]);
}

#[test]
fn missing_output_dir_is_beside_the_source_and_therefore_forced_to_a_suffix() {
    let sources = vec![r"C:\a\ep.mkv".to_string()];
    let plan = plan_outputs(&sources, "", original());
    let name = Path::new(&plan[0].1).file_name().unwrap().to_string_lossy().into_owned();
    assert!(split_four_letter_suffix(&name, "ep").is_some(), "{name}");
    assert_eq!(Path::new(&plan[0].1).parent(), Some(Path::new(r"C:\a")));
}

#[test]
fn case_insensitive_collision() {
    let sources = vec![r"C:\a\Ep.mkv".to_string(), r"C:\b\eP.mkv".to_string()];
    let plan = plan_outputs(&sources, r"E:\out", original());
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
    let plan = plan_outputs(&sources, &out, original());
    assert_eq!(Path::new(&plan[0].1).file_name().unwrap().to_string_lossy(), "ep (2).mp4");
}

#[test]
fn original_mode_is_blocked_by_any_unfinished_source_in_the_output_folder() {
    let sources = vec![r"D:\other\show.mkv".to_string(), r"c:/VIDEOS/Episode.MP4".to_string()];
    for output in [r"C:\Videos", r"c:/videos/", r"C:\Videos\\"] {
        assert!(original_name_blocked(output, &sources), "{output} should match the second source's folder");
        assert_eq!(effective_file_name_mode(original(), output, &sources), random_suffix_mode());
        assert_eq!(effective_file_name_mode(random_suffix_mode(), output, &sources), random_suffix_mode());
    }
    assert!(!original_name_blocked(r"C:\Videos\Sub", &sources), "only the same folder blocks, not a child folder");
    assert!(!original_name_blocked(r"C:\Videos", &[]), "no unfinished task means no conflict");
    assert!(original_name_blocked("", &sources), "an empty output folder means beside every source");
    // The forced switch is stored as RandomSuffix. Clearing the conflict only
    // re-enables Original; it must not flip an already-stored suffix back.
    let no_sources: Vec<String> = vec![];
    assert_eq!(effective_file_name_mode(random_suffix_mode(), r"C:\Videos", &no_sources), random_suffix_mode());
}

#[test]
fn same_folder_conflict_forces_the_whole_batch_to_random_suffixes() {
    let tmp = TempDir::new("av1same");
    let out = tmp.path().to_string_lossy().into_owned();
    let inside = tmp.path().join("Episode.MP4").to_string_lossy().into_owned();
    let outside = r"D:\other\show.mkv".to_string();
    // Even a source that lives elsewhere gets the suffix, because one config applies to the batch.
    let sources = vec![outside.clone(), inside.clone()];
    let plan = plan_outputs(&sources, &out, original());
    let inside_name = Path::new(&plan[1].1).file_name().unwrap().to_string_lossy().into_owned();
    let outside_name = Path::new(&plan[0].1).file_name().unwrap().to_string_lossy().into_owned();
    assert!(split_four_letter_suffix(&inside_name, "Episode").is_some(), "{inside_name}");
    assert!(split_four_letter_suffix(&outside_name, "show").is_some(), "{outside_name}");
    assert_ne!(inside_name.to_lowercase(), "episode.mp4", "must never target the original MP4 itself");
    assert_eq!(Path::new(&plan[0].1).parent(), Some(tmp.path()));
}

#[test]
fn random_suffix_plan_rerolls_instead_of_numbering_collisions() {
    let tmp = TempDir::new("av1suffixfree");
    let out = tmp.path().to_string_lossy().into_owned();
    let sources = vec![r"C:\in\ep.mp4".to_string(), r"D:\other\ep.mkv".to_string()];
    let plan = plan_outputs(&sources, &out, random_suffix_mode());
    let first = Path::new(&plan[0].1).file_name().unwrap().to_string_lossy().into_owned();
    let second = Path::new(&plan[1].1).file_name().unwrap().to_string_lossy().into_owned();
    assert!(split_four_letter_suffix(&first, "ep").is_some(), "{first}");
    assert!(split_four_letter_suffix(&second, "ep").is_some(), "{second}");
    assert_ne!(first.to_lowercase(), second.to_lowercase());
    assert!(!first.contains("(2)") && !second.contains("(2)"));
    // Existing random-looking output in a later batch is respected; a fresh
    // four-letter name is chosen, never overwritten or turned into " (2)".
    touch(&tmp.path().join(&first));
    let again = random_suffix_plan_name(r"C:\in\ep.mp4", &out, random_suffix_mode());
    assert!(split_four_letter_suffix(&again, "ep").is_some(), "{again}");
    assert_ne!(again.to_lowercase(), first.to_lowercase());
}

#[test]
fn late_publish_collision_numbers_original_names_but_rerolls_suffixes() {
    let tmp = TempDir::new("av1late");
    touch(&tmp.path().join("ep.mp4"));
    let (next, work) = next_free_output_path(tmp.path(), "ep.mp4", r"C:\in\ep.mp4", original());
    assert_eq!(next.file_name().unwrap().to_string_lossy(), "ep (2).mp4");
    assert!(work.to_string_lossy().ends_with(PART_SUFFIX));
    assert_ne!(next, work);
    for _ in 0..40 {
        let (candidate, work) = next_free_output_path(tmp.path(), "ep-abcd.mp4", r"C:\in\ep.mp4", random_suffix_mode());
        let name = candidate.file_name().unwrap().to_string_lossy().into_owned();
        assert!(split_four_letter_suffix(&name, "ep").is_some(), "suffix fallback must not become ep (2).mp4 or .av1: {name}");
        assert!(!name.contains("(2)") && !name.contains(".av1"));
        assert!(!candidate.exists());
        assert_ne!(candidate, work);
    }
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
    assert!(second.to_string_lossy().ends_with(PART_SUFFIX));
    assert_eq!(PART_SUFFIX, ".part");
    assert_ne!(second, first);
    assert!(second.to_string_lossy().contains(&format!("ep (2).mp4{PART_SUFFIX}")));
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
fn legacy_recipe_settings_are_ignored_and_only_preferences_restore() {
    let tmp = TempDir::new("av1cfg_prefs");
    let dir = tmp.path().to_string_lossy().into_owned();
    let legacy: Map<String, Value> = json!({
        "output_dir": dir,
        "concurrency": 3,
        "encoder": "cpu_aom",
        "quality": "high",
        "resolution": "1080p",
        "file_name_mode": "random_suffix",
        "output_template": "av1-webm",
        "prores_profile": "4444_xq",
        "output_content": "audio_only",
        "audio_format": "flac",
        "remux_only": true,
        "loudness": true,
        "language": "ja",
        "theme": "light"
    })
    .as_object()
    .unwrap()
    .clone();
    let restored = SavedState::from_map(&legacy);
    assert_eq!(restored.output_dir, dir);
    assert_eq!(restored.concurrency, 3);
    assert_eq!(restored.language.as_deref(), Some("ja"));
    assert_eq!(restored.theme.as_deref(), Some("light"));
}

#[test]
fn settings_record_persists_only_long_lived_preferences() {
    let rec = SettingsRecord {
        output_dir: r"E:\out",
        concurrency: 2,
        language: "zh",
        theme: "dark",
        window_size: Some([1380.0, 810.0]),
        notify_on_success: false,
        notify_volume: 50,
        ui_scale: anque_video_converter::theme::UiScale::Large,
        context_menu_enabled: false,
        verify_output_integrity: true,
    };
    let map = rec.to_map();
    let keys: HashSet<&str> = map.keys().map(|k| k.as_str()).collect();
    assert_eq!(keys, HashSet::from(["output_dir", "concurrency", "language", "theme", "window_size", "notify_on_success", "notify_volume", "ui_scale", "context_menu_enabled", "verify_output_integrity"]));
    for recipe in [
        "output_template", "encoder", "quality", "resolution", "file_name_mode", "prores_profile",
        "output_content", "audio_format", "remux_only", "loudness",
    ] {
        assert_eq!(map.get(recipe), None, "{recipe} is a task recipe, not a launch preference");
    }
    assert_eq!(map.get("output_dir"), Some(&json!(r"E:\out")));
    assert_eq!(map.get("concurrency"), Some(&json!(2)));
    let restored = SavedState::from_map(&map);
    assert_eq!(restored.concurrency, 2);
    assert_eq!(restored.language.as_deref(), Some("zh"));
    assert_eq!(restored.theme.as_deref(), Some("dark"));
    assert_eq!(restored.window_size, Some([1380.0, 810.0]), "the adjusted size is the only window geometry remembered");
    assert_eq!(map.get("window_position"), None, "startup centers instead of restoring an old position");
    assert_eq!(map.get("notify_on_success"), Some(&json!(false)), "the notification switch is saved when explicitly turned off");
    assert!(!restored.notify_on_success, "the opt-out survives relaunch");
    assert_eq!(map.get("notify_volume"), Some(&json!(50)), "chosen chime volume is persisted in whole percent");
    assert_eq!(restored.notify_volume, 50, "the chosen volume survives relaunch");
    assert_eq!(map.get("ui_scale"), Some(&json!("large")), "the interface magnification preset is a long-lived preference");
    assert_eq!(restored.ui_scale, anque_video_converter::theme::UiScale::Large, "the chosen interface scale survives relaunch");
    assert_eq!(map.get("context_menu_enabled"), Some(&json!(false)), "the right-click menu opt-out is saved");
    assert!(!restored.context_menu_enabled, "turning the Explorer verb off survives relaunch");
    assert_eq!(map.get("verify_output_integrity"), Some(&json!(true)), "the strict post-encode integrity opt-in is saved");
    assert!(restored.verify_output_integrity, "the chosen integrity check survives relaunch");
}

#[test]
fn output_integrity_check_defaults_off_and_only_an_explicit_true_enables_it() {
    let fresh = SavedState::from_map(&serde_json::Map::new());
    assert!(!fresh.verify_output_integrity, "fresh installs must not pay for extra full decodes by default");
    let legacy: Map<String, Value> = json!({"language": "zh", "theme": "light", "notify_on_success": true}).as_object().unwrap().clone();
    assert!(!SavedState::from_map(&legacy).verify_output_integrity, "existing configs migrate to the off default");
    let on: Map<String, Value> = json!({"verify_output_integrity": true}).as_object().unwrap().clone();
    assert!(SavedState::from_map(&on).verify_output_integrity);
    let off: Map<String, Value> = json!({"verify_output_integrity": false}).as_object().unwrap().clone();
    assert!(!SavedState::from_map(&off).verify_output_integrity);
    for junk in [json!(null), json!(0), json!(1), json!("true"), json!("on"), json!([]), json!({})] {
        let saved: Map<String, Value> = json!({"verify_output_integrity": junk}).as_object().unwrap().clone();
        assert!(!SavedState::from_map(&saved).verify_output_integrity, "malformed {junk} keeps the off default");
    }
}

#[test]
fn video_right_click_menu_is_on_by_default_and_only_an_explicit_false_disables_it() {
    let fresh = SavedState::from_map(&serde_json::Map::new());
    assert!(fresh.context_menu_enabled, "fresh installs offer the requested video-file menu");
    let legacy: Map<String, Value> = json!({"language": "zh", "theme": "light", "ui_scale": "large"}).as_object().unwrap().clone();
    assert!(SavedState::from_map(&legacy).context_menu_enabled, "existing configs gain the verb on first launch of the new build");
    let off: Map<String, Value> = json!({"context_menu_enabled": false}).as_object().unwrap().clone();
    assert!(!SavedState::from_map(&off).context_menu_enabled);
    let on: Map<String, Value> = json!({"context_menu_enabled": true}).as_object().unwrap().clone();
    assert!(SavedState::from_map(&on).context_menu_enabled);
    for junk in [json!(null), json!(0), json!(1), json!("false"), json!("off"), json!({}), json!([])] {
        let saved: Map<String, Value> = json!({"context_menu_enabled": junk}).as_object().unwrap().clone();
        assert!(SavedState::from_map(&saved).context_menu_enabled, "malformed {junk} keeps the default");
    }
}

#[test]
fn interface_scale_defaults_to_standard_and_only_offered_presets_restore() {
    use anque_video_converter::theme::UiScale;
    let fresh = SavedState::from_map(&serde_json::Map::new());
    assert_eq!(fresh.ui_scale, UiScale::Standard, "fresh and legacy installs keep the original pixel-for-pixel layout");
    let legacy: Map<String, Value> = json!({"language": "zh", "theme": "light", "window_size": [1380, 810]}).as_object().unwrap().clone();
    assert_eq!(SavedState::from_map(&legacy).ui_scale, UiScale::Standard);
    for (scale, key, factor) in [(UiScale::Standard, "standard", 1.0), (UiScale::Large, "large", 1.25), (UiScale::ExtraLarge, "extra_large", 1.5)] {
        let rec = SettingsRecord {
            output_dir: "E:/out",
            concurrency: 1,
            language: "en",
            theme: "dark",
            window_size: None,
            notify_on_success: true,
            notify_volume: 75,
            ui_scale: scale,
            context_menu_enabled: true,
            verify_output_integrity: false,
        };
        let map = rec.to_map();
        assert_eq!(map.get("ui_scale"), Some(&json!(key)));
        let restored = SavedState::from_map(&map);
        assert_eq!(restored.ui_scale, scale);
        assert_eq!(restored.ui_scale.factor(), factor);
    }
    for junk in [json!(null), json!(125), json!(1.25), json!(true), json!([]), json!({}), json!("Large"), json!("xl"), json!("extra-large"), json!("")] {
        let saved: Map<String, Value> = json!({"ui_scale": junk}).as_object().unwrap().clone();
        assert_eq!(SavedState::from_map(&saved).ui_scale, UiScale::Standard, "unsupported preset {junk} falls back to Standard");
    }
}

#[test]
fn chime_volume_defaults_to_75_and_accepts_only_the_four_offered_steps() {
    let fresh = SavedState::from_map(&serde_json::Map::new());
    assert_eq!(fresh.notify_volume, 75, "requested product default");
    for valid in [35u64, 50, 75, 100] {
        let saved: Map<String, Value> = json!({"notify_volume": valid}).as_object().unwrap().clone();
        assert_eq!(SavedState::from_map(&saved).notify_volume, valid as u8);
    }
    for junk in [json!(null), json!(0), json!(1), json!(34), json!(36), json!(51), json!(76), json!(99), json!(101), json!(150), json!(-35), json!(50.5), json!("50"), json!(true), json!([])] {
        let saved: Map<String, Value> = json!({"notify_volume": junk}).as_object().unwrap().clone();
        assert_eq!(SavedState::from_map(&saved).notify_volume, 75, "unsupported volume {junk} falls back to the 75% default");
    }
    // SettingsRecord also refuses to write an unoffered level.
    let rec = SettingsRecord { output_dir: "E:/out", concurrency: 1, language: "en", theme: "dark", window_size: None, notify_on_success: true, notify_volume: 60, ui_scale: anque_video_converter::theme::UiScale::Standard, context_menu_enabled: true, verify_output_integrity: false };
    assert_eq!(rec.to_map().get("notify_volume"), Some(&json!(75)));
}

#[test]
fn success_notification_preference_defaults_on_and_only_a_real_false_disables_it() {
    let fresh = SavedState::from_map(&serde_json::Map::new());
    assert!(fresh.notify_on_success, "success notifications are on by default for fresh installs");
    let legacy: Map<String, Value> = json!({"language": "zh", "theme": "light"}).as_object().unwrap().clone();
    assert!(SavedState::from_map(&legacy).notify_on_success, "existing configs without the key migrate to on");
    let off: Map<String, Value> = json!({"notify_on_success": false}).as_object().unwrap().clone();
    assert!(!SavedState::from_map(&off).notify_on_success);
    let on: Map<String, Value> = json!({"notify_on_success": true}).as_object().unwrap().clone();
    assert!(SavedState::from_map(&on).notify_on_success);
    for junk in [json!(null), json!(0), json!(1), json!("false"), json!("off"), json!([]), json!({})] {
        let saved: Map<String, Value> = json!({"notify_on_success": junk}).as_object().unwrap().clone();
        assert!(SavedState::from_map(&saved).notify_on_success, "malformed {junk} must not silently disable notifications");
    }
}

#[test]
fn saved_window_size_is_validated_and_corrupt_values_fall_back_to_default() {
    for good in [json!([1380, 810]), json!([1380.0, 810.0]), json!([1040, 660]), json!([1600, 900])] {
        let saved: Map<String, Value> = json!({"window_size": good}).as_object().unwrap().clone();
        assert!(SavedState::from_map(&saved).window_size.is_some(), "valid fixture {good}");
    }
    for junk in [
        json!(null), json!([1380]), json!([1380, 810, 1]), json!("1380x810"), json!({"w": 1380, "h": 810}),
        json!([1039, 800]), json!([1380, 659]), json!([70000, 810]), json!([1380, -1]), json!([1380, "810"]),
    ] {
        let saved: Map<String, Value> = json!({"window_size": junk}).as_object().unwrap().clone();
        assert_eq!(SavedState::from_map(&saved).window_size, None, "junk fixture {junk}");
    }
    assert_eq!(normalize_window_size(f32::NAN, 810.0), None);
    assert_eq!(normalize_window_size(1380.0, f32::INFINITY), None);
    assert_eq!(normalize_window_size(1380.4, 809.6), Some([1380.0, 810.0]));
}

#[test]
fn junk_ui_preferences_fall_back_to_defaults() {
    for junk in [json!(3), json!(null), json!(["dark"]), json!({"key": "light"})] {
        let saved: Map<String, Value> = json!({"language": junk, "theme": junk, "output_dir": junk}).as_object().unwrap().clone();
        let restored = SavedState::from_map(&saved);
        assert_eq!(restored.language, None);
        assert_eq!(restored.theme, None);
        assert_eq!(restored.output_dir, default_output_dir());
        assert_eq!(restored.concurrency, 1);
    }
    let wrong_choice: Map<String, Value> = json!({"language": "fr", "theme": "neon", "concurrency": 99}).as_object().unwrap().clone();
    let restored = SavedState::from_map(&wrong_choice);
    assert_eq!(restored.language, None);
    assert_eq!(restored.theme, None);
    assert_eq!(restored.concurrency, 16);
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
fn legacy_av1_medium_rate_control_stays_unchanged_except_qsv_preset_is_not_veryfast() {
    let original: &[(&str, &[&str])] = &[
        ("nvidia", &["-preset", "p7", "-rc", "vbr", "-cq", "28", "-b:v", "0", "-tune", "hq"]),
        ("amd", &["-quality", "quality", "-rc", "cqp", "-qp_i", "28", "-qp_p", "28"]),
        // QSV numeric presets run backwards: 7 is veryfast, 1 is veryslow.
        ("intel", &["-preset", "1", "-global_quality", "28"]),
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
        ("intel", &["-preset", "1", "-global_quality", "22"], &["-preset", "1", "-global_quality", "34"]),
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
    // The sidebar names only the value that differs between High/Medium/Low.
    assert_eq!(knob_summary("nvidia", Quality::Medium), "CQ 28");
    assert_eq!(knob_summary("cpu", Quality::Low), "CRF 36");
    assert_eq!(knob_summary("amd", Quality::High), "QP 22");
    assert_eq!(knob_summary("intel", Quality::Medium), "Global 28");
    assert_eq!(knob_summary("cpu_aom", Quality::High), "CRF 24");
}

// ------------------------------------------------------------------ resumable staged commands

fn pos_of(cmd: &[String], flag: &str) -> usize {
    cmd.iter().position(|a| a == flag).unwrap_or_else(|| panic!("missing {flag} in {cmd:?}"))
}

#[test]
fn staged_video_args_keep_every_backend_value_but_move_audio_and_faststart_out() {
    for backend in ENCODER_BACKENDS {
        for quality in Quality::ALL {
            for resolution in Resolution::ALL {
                let full = build_ffmpeg_args(backend.key, quality, resolution);
                let video = build_video_args(backend.key, quality, resolution);
                // `full` ends in -g 240, -movflags +faststart, AAC codec/bitrate.
                // The staged video run keeps everything before that tail and
                // appends only the fixed GOP length.
                let before_tail = &full[..full.len() - tail(quality).len()];
                let mut expected = before_tail.to_vec();
                expected.extend(strings(&["-g", "240"]));
                assert_eq!(video, expected, "{} {quality:?} {resolution:?}", backend.key);
                for forbidden in ["-c:a", "-b:a", "-movflags", "faststart", "+faststart"] {
                    assert!(!video.contains(&forbidden.to_string()), "video run must not carry {forbidden}");
                }
            }
        }
    }
}

#[test]
fn audio_pass_uses_the_tier_bitrate_once() {
    for (quality, rate) in [(Quality::High, "192k"), (Quality::Medium, "128k"), (Quality::Low, "96k")] {
        assert_eq!(audio_encode_args(quality), strings(&["-vn", "-c:a", "aac", "-b:a", rate]));
        let cmd = audio_command("ffmpeg.exe", r"C:\in\ep.mkv", quality, r"E:\work\audio.m4a");
        assert!(pos_of(&cmd, "-vn") > pos_of(&cmd, "-i"));
        assert_eq!(cmd.iter().filter(|a| *a == "-b:a").count(), 1);
        assert_eq!(cmd[pos_of(&cmd, "-b:a") + 1], rate);
        assert_eq!(cmd[pos_of(&cmd, "-i") + 1], r"C:\in\ep.mkv");
        assert_eq!(cmd.last().unwrap(), r"E:\work\audio.m4a");
        assert!(!cmd.contains(&"-progress".to_string()));
    }
}

#[test]
fn first_video_run_has_no_seek_and_resumed_run_seeks_before_input() {
    let video = build_video_args("intel", Quality::Medium, Resolution::Fhd1080);
    let first = video_run_command("ffmpeg.exe", r"C:\in\ep.mkv", &video, None, r"E:\work\run_000", r"E:\work\run_000\list.csv");
    assert!(!first.contains(&"-ss".to_string()));
    assert_eq!(first[pos_of(&first, "-progress") + 1], "pipe:1");
    assert_eq!(pos_of(&first, "-y") + 1, pos_of(&first, "-i"));
    assert_eq!(first[pos_of(&first, "-i") + 1], r"C:\in\ep.mkv");
    assert!(first.contains(&"-an".to_string()));
    let tail_args = &first[pos_of(&first, "-f")..];
    assert_eq!(&tail_args[..4], strings(&["-f", "segment", "-segment_time", "8"]).as_slice());
    assert!(tail_args.windows(2).any(|w| w[0] == "-reset_timestamps" && w[1] == "1"));
    assert!(tail_args.windows(2).any(|w| w[0] == "-segment_format" && w[1] == "mp4"));
    assert!(tail_args.windows(2).any(|w| w[0] == "-segment_list" && w[1] == r"E:\work\run_000\list.csv"));
    assert!(tail_args.windows(2).any(|w| w[0] == "-segment_list_type" && w[1] == "csv"));
    assert_eq!(tail_args.last().unwrap(), &r"E:\work\run_000\seg_%05d.mp4".to_string());
    assert!(!first.contains(&"+faststart".to_string()));
    assert!(!first.contains(&"-c:a".to_string()));

    let resumed = video_run_command("ffmpeg.exe", r"C:\in\ep.mkv", &video, Some(11.2), r"E:\work\run_001", r"E:\work\run_001\list.csv");
    let ss = pos_of(&resumed, "-ss");
    assert_eq!(resumed[ss + 1], "11.200000");
    assert!(ss < pos_of(&resumed, "-i"), "-ss must be an input option for accurate transcoding seek");
    assert_eq!(resumed[pos_of(&resumed, "-i") + 1], r"C:\in\ep.mkv");
}

#[test]
fn finalize_command_stream_copies_video_and_audio_into_faststart_work_file() {
    let cmd = finalize_command("ffmpeg.exe", r"E:\work\video.ffconcat", Some(r"E:\work\audio.m4a"), r"E:\out\ep.mp4.av1part");
    let fi = pos_of(&cmd, "-f");
    assert_eq!(cmd[fi + 1], "concat");
    assert!(cmd.windows(2).any(|w| w[0] == "-safe" && w[1] == "0"));
    assert_eq!(cmd[pos_of(&cmd, "-i") + 1], r"E:\work\video.ffconcat");
    let second_input = cmd.iter().enumerate().filter(|(_, a)| *a == "-i").nth(1).unwrap().0;
    assert_eq!(cmd[second_input + 1], r"E:\work\audio.m4a");
    assert!(cmd.windows(2).any(|w| w[0] == "-map" && w[1] == "0:v:0"));
    assert!(cmd.windows(2).any(|w| w[0] == "-map" && w[1] == "1:a:0"));
    assert!(cmd.windows(2).any(|w| w[0] == "-c" && w[1] == "copy"));
    assert!(cmd.windows(2).any(|w| w[0] == "-movflags" && w[1] == "+faststart"));
    assert!(cmd.windows(2).any(|w| w[0] == "-f" && w[1] == "mp4"));
    assert_eq!(cmd.last().unwrap(), r"E:\out\ep.mp4.av1part");
    assert!(!cmd.contains(&"-progress".to_string()));
    assert!(!cmd.iter().any(|a| a.contains("libaom") || a.contains("av1_nvenc")));
}

#[test]
fn finalize_for_a_silent_source_copies_only_the_video_input() {
    let cmd = finalize_command("ffmpeg.exe", r"E:\work\video.ffconcat", None, r"E:\out\silent.mp4.av1part");
    assert_eq!(cmd.iter().filter(|a| *a == "-i").count(), 1, "no audio input for a video-only source: {cmd:?}");
    assert_eq!(cmd[pos_of(&cmd, "-i") + 1], r"E:\work\video.ffconcat");
    assert!(cmd.windows(2).any(|w| w[0] == "-map" && w[1] == "0:v:0"));
    assert!(!cmd.windows(2).any(|w| w[0] == "-map" && w[1] == "1:a:0"), "mapping a missing audio input would fail: {cmd:?}");
    assert!(!cmd.iter().any(|a| a.contains("audio.m4a")));
    assert!(cmd.windows(2).any(|w| w[0] == "-c" && w[1] == "copy"));
    assert!(cmd.windows(2).any(|w| w[0] == "-movflags" && w[1] == "+faststart"));
    assert!(cmd.windows(2).any(|w| w[0] == "-f" && w[1] == "mp4"));
    assert_eq!(cmd.last().unwrap(), r"E:\out\silent.mp4.av1part");
    assert!(!cmd.iter().any(|a| a.contains("libaom") || a.contains("av1_nvenc")));
    assert!(!cmd.iter().any(|a| a == "-an"), "copying the concat input's only stream needs no audio flag");
}

#[test]
fn segment_list_parser_keeps_only_well_formed_rows() {
    let text = "seg_00000.mp4,0.000000,8.000000\n\nseg_00001.mp4,8.000000,11.200000\ngarbage\n../evil.mp4,0,1\nseg_bad.mp4,NaN,2\nseg_neg.mp4,3,2\n";
    assert_eq!(
        parse_segment_list(text),
        vec![
            ("seg_00000.mp4".to_string(), 0.0, 8.0),
            ("seg_00001.mp4".to_string(), 8.0, 11.2),
        ]
    );
}

#[test]
fn onboarding_tour_is_pending_on_fresh_install_and_only_a_real_true_marks_it_seen() {
    let fresh = SavedState::from_map(&Map::new());
    assert!(!fresh.onboarding_tour_seen, "fresh installs get the first-run tour");
    assert_eq!(fresh.onboarding_tour_install_id, None);
    let legacy: Map<String, Value> = json!({"language": "zh", "theme": "light", "ui_scale": "large"}).as_object().unwrap().clone();
    assert!(!SavedState::from_map(&legacy).onboarding_tour_seen, "profiles that never saw the tour get it once");
    let seen: Map<String, Value> = json!({"onboarding_tour_seen": true}).as_object().unwrap().clone();
    assert!(SavedState::from_map(&seen).onboarding_tour_seen);
    let skipped: Map<String, Value> = json!({"onboarding_tour_seen": false}).as_object().unwrap().clone();
    assert!(!SavedState::from_map(&skipped).onboarding_tour_seen);
    for junk in [json!(null), json!(0), json!(1), json!("true"), json!("yes"), json!([]), json!({})] {
        let saved: Map<String, Value> = json!({"onboarding_tour_seen": junk}).as_object().unwrap().clone();
        assert!(!SavedState::from_map(&saved).onboarding_tour_seen, "malformed {junk} keeps the tour pending");
    }
    let token: Map<String, Value> = json!({"onboarding_tour_install_id": " 20261229-153045-123456 \r\n"}).as_object().unwrap().clone();
    assert_eq!(
        SavedState::from_map(&token).onboarding_tour_install_id.as_deref(),
        Some("20261229-153045-123456"),
        "the installer token is trimmed and kept"
    );
    for junk in [json!(null), json!(0), json!(true), json!(""), json!("bad token"), json!("x".repeat(129)), json!([]), json!({})] {
        let saved: Map<String, Value> = json!({"onboarding_tour_install_id": junk}).as_object().unwrap().clone();
        assert_eq!(SavedState::from_map(&saved).onboarding_tour_install_id, None, "malformed token {junk} falls back to the seen flag");
    }
}
