//! Per-user settings, stored as one small JSON object.

use serde_json::{Map, Value};
use std::fs;
use std::path::{Path, PathBuf};


/// The default output folder: `%USERPROFILE%\Videos` as a full real path.
pub fn default_output_dir() -> String {
    let profile = std::env::var("USERPROFILE")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .or_else(|| std::env::var("HOME").ok().filter(|v| !v.trim().is_empty()))
        .unwrap_or_default();
    if profile.is_empty() {
        "Videos".to_string()
    } else {
        Path::new(&profile).join("Videos").to_string_lossy().into_owned()
    }
}

/// Blank falls back to the default folder.
pub fn resolve_output_dir(text: &str) -> String {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        default_output_dir()
    } else {
        trimmed.to_string()
    }
}

/// Per-user settings file. `ANQUE_CONFIG` overrides the location (used by
/// tests and portable runs).
pub fn settings_path() -> Option<PathBuf> {
    if let Some(custom) = std::env::var_os("ANQUE_CONFIG") {
        if !custom.is_empty() {
            return Some(PathBuf::from(custom));
        }
    }
    if let Some(appdata) = std::env::var_os("APPDATA") {
        if !appdata.is_empty() {
            return Some(Path::new(&appdata).join("anque_video_converter.json"));
        }
    }
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(|home| Path::new(&home).join("anque_video_converter.json"))
}

/// Saved settings as an object; empty for missing, corrupt or non-object files.
pub fn load_settings(path: &Path) -> Map<String, Value> {
    match fs::read_to_string(path) {
        Ok(text) => match serde_json::from_str::<Value>(&text) {
            Ok(Value::Object(map)) => map,
            _ => Map::new(),
        },
        Err(_) => Map::new(),
    }
}

/// One long-lived preference, named by the only key it may write.
///
/// The GUI used to rebuild a whole settings record from live app fields. Those
/// fields double as the sidebar's task working copy while a snapshot is being
/// edited, so any caller that forgot the `editing` guard could leak a task or
/// test draft into the user's saved preferences (and unit tests wrote into the
/// real `%APPDATA%` profile). Every durable preference now travels through
/// this type: [`save_preference`] validates the value, loads the existing map
/// and replaces exactly one key. Draft recipe fields have no variant at all,
/// so they cannot be persisted by mistake.
#[derive(Clone, Debug, PartialEq)]
pub enum Preference {
    OutputDir(String),
    Concurrency(i64),
    Language(String),
    Theme(String),
    WindowSize([f32; 2]),
    NotifyOnSuccess(bool),
    NotifyVolume(u8),
    UiScale(crate::theme::UiScale),
    ContextMenu(bool),
    VerifyOutputIntegrity(bool),
    OnboardingTourSeen(bool),
    OnboardingTourInstallId(String),
}

impl Preference {
    /// Apply this single validated preference to a settings map. Returns false
    /// for a value the product never offers; nothing is written in that case.
    pub fn apply(self, map: &mut Map<String, Value>) -> bool {
        let (key, value) = match self {
            Preference::OutputDir(dir) => ("output_dir", Value::String(dir)),
            Preference::Concurrency(n) if (1..=16).contains(&n) => ("concurrency", Value::from(n)),
            Preference::Concurrency(_) => return false,
            Preference::Language(lang) if ["zh", "ja", "en"].contains(&lang.as_str()) => {
                ("language", Value::String(lang))
            }
            Preference::Language(_) => return false,
            Preference::Theme(theme) if ["dark", "light"].contains(&theme.as_str()) => {
                ("theme", Value::String(theme))
            }
            Preference::Theme(_) => return false,
            Preference::WindowSize([w, h]) => match normalize_window_size(w, h) {
                Some(size) => (WINDOW_SIZE_KEY, window_size_value(size)),
                None => return false,
            },
            Preference::NotifyOnSuccess(enabled) => (NOTIFY_ON_SUCCESS_KEY, Value::Bool(enabled)),
            Preference::NotifyVolume(percent) if crate::notifications::VOLUME_STEPS.contains(&percent) => {
                (NOTIFY_VOLUME_KEY, Value::from(notify_volume_value(percent)))
            }
            Preference::NotifyVolume(_) => return false,
            Preference::UiScale(scale) => (UI_SCALE_KEY, Value::String(scale.key().to_string())),
            Preference::ContextMenu(enabled) => (CONTEXT_MENU_KEY, Value::Bool(enabled)),
            Preference::VerifyOutputIntegrity(enabled) => (VERIFY_OUTPUT_INTEGRITY_KEY, Value::Bool(enabled)),
            Preference::OnboardingTourSeen(seen) => (ONBOARDING_TOUR_SEEN_KEY, Value::Bool(seen)),
            Preference::OnboardingTourInstallId(id) => match crate::onboarding::normalize_install_id(&id) {
                Some(clean) => (ONBOARDING_TOUR_INSTALL_ID_KEY, Value::String(clean)),
                None => return false,
            },
        };
        map.insert(key.to_string(), value);
        true
    }
}

/// Persist exactly one long-lived preference at `path`, leaving every other
/// key (including keys from newer or older builds) untouched.
pub fn save_preference(path: &Path, preference: Preference) -> bool {
    let mut map = load_settings(path);
    if !preference.apply(&mut map) {
        return false;
    }
    save_settings(&map, path)
}

/// Write settings atomically; returns false instead of raising on failure.
pub fn save_settings(settings: &Map<String, Value>, path: &Path) -> bool {
    let mut temp = path.as_os_str().to_os_string();
    temp.push(".tmp");
    let temp = PathBuf::from(temp);
    let attempt = (|| -> std::io::Result<()> {
        if let Some(folder) = path.parent() {
            if !folder.as_os_str().is_empty() {
                fs::create_dir_all(folder)?;
            }
        }
        let text = serde_json::to_string_pretty(&Value::Object(settings.clone()))
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
        fs::write(&temp, text)?;
        fs::rename(&temp, path)?;
        Ok(())
    })();
    if attempt.is_err() {
        let _ = fs::remove_file(&temp);
        false
    } else {
        true
    }
}

/// An integer setting clamped to a sane range, falling back on junk.
pub fn saved_int(settings: &Map<String, Value>, key: &str, fallback: i64, low: i64, high: i64) -> i64 {
    let value = match settings.get(key) {
        Some(Value::Number(n)) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)),
        Some(Value::String(s)) => s.trim().parse::<i64>().ok(),
        Some(Value::Bool(b)) => Some(*b as i64),
        _ => None,
    };
    value.unwrap_or(fallback).clamp(low, high)
}

/// A saved boolean preference; missing, malformed or wrong-typed values use
/// the product default. Only real JSON booleans count, so a typo such as
/// `"false"` cannot accidentally disable a notification the user expects on.
pub fn saved_bool(settings: &Map<String, Value>, key: &str, fallback: bool) -> bool {
    match settings.get(key) {
        Some(Value::Bool(value)) => *value,
        _ => fallback,
    }
}

/// A saved directory, kept only if it still exists.
pub fn saved_path(settings: &Map<String, Value>, key: &str) -> String {
    match settings.get(key) {
        Some(Value::String(s)) if !s.trim().is_empty() && Path::new(s.trim()).is_dir() => s.trim().to_string(),
        _ => String::new(),
    }
}

/// A saved free-text choice (language / theme), only if it is one of `choices`.
pub fn saved_string(settings: &Map<String, Value>, key: &str, choices: &[&str]) -> Option<String> {
    match settings.get(key) {
        Some(Value::String(s)) if choices.contains(&s.as_str()) => Some(s.clone()),
        _ => None,
    }
}

/// Logical-point bounds for the remembered main-window inner size. The lower
/// bound is the smallest workspace the layout supports; the upper bound only
/// rejects corrupt settings (the OS still clamps the request to the monitor).
pub const MIN_WINDOW_SIZE: [f32; 2] = [1040.0, 660.0];
pub const MAX_WINDOW_SIDE: f32 = 32_768.0;
/// Room kept free around a magnified window inside the usable work area
/// (which already excludes the taskbar), in native zoom-independent logical
/// points: window borders and title bar plus a small breathing margin. A
/// larger preset may grow only up to the work area minus these margins.
pub const WINDOW_GROWTH_SAFE_MARGINS: [f32; 2] = [32.0, 64.0];
pub const WINDOW_SIZE_KEY: &str = "window_size";
/// Long-lived preference: show a desktop notification and play the bundled
/// completion chime when a task succeeds. Absent in older settings files and
/// enabled by default.
pub const NOTIFY_ON_SUCCESS_KEY: &str = "notify_on_success";
/// Completion-chime volume in whole percent. Only the four offered steps are
/// valid; missing or malformed settings use the product default (75%).
pub const NOTIFY_VOLUME_KEY: &str = "notify_volume";
pub const DEFAULT_NOTIFY_VOLUME: u8 = crate::notifications::DEFAULT_VOLUME;
/// Interface magnification preset: `standard`, `large` or `extra_large`.
/// Missing in older files, so existing installations start at Standard.
pub const UI_SCALE_KEY: &str = "ui_scale";
/// Whether video files offer "使用 Anque Video Converter 打开" in Explorer's
/// right-click menu. Missing in older files, so existing users opt in to the
/// feature on the first launch of a build that has it. An explicit `false`
/// removes our per-user verbs and is remembered across launches.
pub const CONTEXT_MENU_KEY: &str = "context_menu_enabled";
/// Whether to re-decode the finished file after encoding to count every video
/// frame and every audio sample. This is the expensive integrity pass only;
/// input probes, failure detection, target-size caps, colour checks and safe
/// publishing always run. Missing, malformed or false uses the off default.
pub const VERIFY_OUTPUT_INTEGRITY_KEY: &str = "verify_output_integrity";
/// Whether the first-run guided tour was finished or skipped. Missing, malformed
/// or false keeps the tour pending, so a fresh install (and an older profile
/// that has never seen the tour) gets guided once.
pub const ONBOARDING_TOUR_SEEN_KEY: &str = "onboarding_tour_seen";
/// Installer-generated installation token the first-run tour was acknowledged
/// for. Missing or different from the current `install.id` opens the tour once
/// again after an overwrite install or reinstall.
pub const ONBOARDING_TOUR_INSTALL_ID_KEY: &str = "onboarding_tour_install_id";

pub fn saved_ui_scale(settings: &Map<String, Value>) -> crate::theme::UiScale {
    settings
        .get(UI_SCALE_KEY)
        .and_then(Value::as_str)
        .and_then(crate::theme::UiScale::from_key)
        .unwrap_or_default()
}

fn notify_volume_value(percent: u8) -> u8 {
    if crate::notifications::VOLUME_STEPS.contains(&percent) {
        percent
    } else {
        DEFAULT_NOTIFY_VOLUME
    }
}

pub fn saved_notify_volume(settings: &Map<String, Value>) -> u8 {
    settings
        .get(NOTIFY_VOLUME_KEY)
        .and_then(Value::as_u64)
        .filter(|v| u8::try_from(*v).map(|p| crate::notifications::VOLUME_STEPS.contains(&p)).unwrap_or(false))
        .map(|v| v as u8)
        .unwrap_or(DEFAULT_NOTIFY_VOLUME)
}

/// Validate and round a window inner size in logical points. Position is
/// deliberately not part of the preference: startup always centers the window.
pub fn normalize_window_size(width: f32, height: f32) -> Option<[f32; 2]> {
    if !width.is_finite() || !height.is_finite() {
        return None;
    }
    let width = width.round();
    let height = height.round();
    if width < MIN_WINDOW_SIZE[0] || height < MIN_WINDOW_SIZE[1] || width > MAX_WINDOW_SIDE || height > MAX_WINDOW_SIDE {
        return None;
    }
    Some([width, height])
}

fn window_size_value(size: [f32; 2]) -> Value {
    Value::Array(vec![Value::from(size[0].round() as u64), Value::from(size[1].round() as u64)])
}

/// Missing, corrupt or out-of-range sizes are ignored so startup falls back
/// to the product default rather than trying to restore a broken geometry.
pub fn saved_window_size(settings: &Map<String, Value>) -> Option<[f32; 2]> {
    let pair = settings.get(WINDOW_SIZE_KEY)?.as_array()?;
    if pair.len() != 2 {
        return None;
    }
    let width = pair[0].as_f64()? as f32;
    let height = pair[1].as_f64()? as f32;
    normalize_window_size(width, height)
}

/// Everything the settings file can restore, already validated.
///
/// Only long-lived app preferences are remembered: where finished files go,
/// how many files may encode at once, the UI language/theme, whether a
/// successful task shows a notification and plays the completion chime, the
/// chime volume (35/50/75/100%, default 75%), the interface magnification
/// preset (standard/large/extra large, default standard), whether to re-decode
/// finished outputs to verify frame and audio-sample counts (off by default),
/// and the last observed normal effective workspace size at that zoom (never its position,
/// and never a maximized, minimized or
/// fullscreen geometry). Everything that describes what a conversion produces —
/// task kind, output content, audio format, remux switch, loudness, output
/// template, encoder, quality, resolution, ProRes profile and filename mode —
/// belongs to a task snapshot and starts fresh on every launch.
#[derive(Clone, Debug)]
pub struct SavedState {
    pub output_dir: String,
    pub concurrency: i64,
    pub language: Option<String>,
    pub theme: Option<String>,
    /// Last normal main-window inner size in logical points. Startup requests
    /// this size again and centers the window instead of restoring its old x/y.
    pub window_size: Option<[f32; 2]>,
    /// Success notifications (system notice + completion chime). Defaults on;
    /// only an explicit saved `false` turns them off.
    pub notify_on_success: bool,
    /// Completion-chime loudness: one of 35, 50, 75 or 100. Defaults to 75%.
    pub notify_volume: u8,
    /// Interface magnification preset. Independent of the OS DPI and of the
    /// task recipe; Standard is the original 100% layout.
    pub ui_scale: crate::theme::UiScale,
    /// Video-file Explorer context menu, enabled by default for fresh and
    /// existing installations. Only an explicit saved `false` opts out.
    pub context_menu_enabled: bool,
    /// Expensive post-encode integrity count passes. Only an explicit saved
    /// `true` enables them; the default is off to avoid extra full decodes.
    pub verify_output_integrity: bool,
    /// First-run guided tour completion. Missing in older profiles, so they
    /// are guided once like a fresh install; finishing or skipping saves true
    /// and it never auto-opens again.
    pub onboarding_tour_seen: bool,
    /// Installation token the tour was acknowledged for; None when the app was
    /// run without an installer token (portable/dev build) or never finished.
    pub onboarding_tour_install_id: Option<String>,
}

impl SavedState {
    pub fn from_map(settings: &Map<String, Value>) -> Self {
        let saved_dir = saved_path(settings, "output_dir");
        SavedState {
            output_dir: if saved_dir.is_empty() { default_output_dir() } else { saved_dir },
            concurrency: saved_int(settings, "concurrency", 1, 1, 16),
            language: saved_string(settings, "language", &["zh", "ja", "en"]),
            theme: saved_string(settings, "theme", &["dark", "light"]),
            window_size: saved_window_size(settings),
            notify_on_success: saved_bool(settings, NOTIFY_ON_SUCCESS_KEY, true),
            notify_volume: saved_notify_volume(settings),
            ui_scale: saved_ui_scale(settings),
            context_menu_enabled: saved_bool(settings, CONTEXT_MENU_KEY, true),
            verify_output_integrity: saved_bool(settings, VERIFY_OUTPUT_INTEGRITY_KEY, false),
            onboarding_tour_seen: saved_bool(settings, ONBOARDING_TOUR_SEEN_KEY, false),
            onboarding_tour_install_id: settings
                .get(ONBOARDING_TOUR_INSTALL_ID_KEY)
                .and_then(Value::as_str)
                .and_then(crate::onboarding::normalize_install_id),
        }
    }

    pub fn load() -> Self {
        match settings_path() {
            Some(path) => Self::from_map(&load_settings(&path)),
            None => Self::from_map(&Map::new()),
        }
    }
}

/// Whole-file snapshot of the long-lived preference fields. Used by the
/// isolated headless test session and by round-trip fixtures. The GUI must
/// NOT write through this type: live sidebar fields are also the snapshot
/// working copy. GUI writes go through [`Preference`] one key at a time.
/// Recipe choices are deliberately absent so a restart always opens a fresh
/// default task draft.
pub struct SettingsRecord<'a> {
    pub output_dir: &'a str,
    pub concurrency: i64,
    pub language: &'a str,
    pub theme: &'a str,
    pub window_size: Option<[f32; 2]>,
    pub notify_on_success: bool,
    pub notify_volume: u8,
    pub ui_scale: crate::theme::UiScale,
    pub context_menu_enabled: bool,
    pub verify_output_integrity: bool,
}

impl SettingsRecord<'_> {
    pub fn to_map(&self) -> Map<String, Value> {
        let mut map = Map::new();
        map.insert("output_dir".into(), Value::String(self.output_dir.to_string()));
        map.insert("concurrency".into(), Value::from(self.concurrency));
        map.insert("language".into(), Value::String(self.language.to_string()));
        map.insert("theme".into(), Value::String(self.theme.to_string()));
        map.insert(NOTIFY_ON_SUCCESS_KEY.into(), Value::Bool(self.notify_on_success));
        map.insert(NOTIFY_VOLUME_KEY.into(), Value::from(notify_volume_value(self.notify_volume)));
        map.insert(UI_SCALE_KEY.into(), Value::String(self.ui_scale.key().to_string()));
        map.insert(CONTEXT_MENU_KEY.into(), Value::Bool(self.context_menu_enabled));
        map.insert(VERIFY_OUTPUT_INTEGRITY_KEY.into(), Value::Bool(self.verify_output_integrity));
        if let Some(size) = self.window_size.and_then(|s| normalize_window_size(s[0], s[1])) {
            map.insert(WINDOW_SIZE_KEY.into(), window_size_value(size));
        }
        map
    }
}

#[cfg(test)]
mod preference_tests {
    use super::*;
    use crate::theme::UiScale;

    fn temp_config(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("anque-settings-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir.join("settings.json")
    }

    #[test]
    fn each_preference_replaces_only_its_own_key_and_preserves_foreign_keys() {
        let path = temp_config("single-key");
        let mut original = Map::new();
        original.insert("output_dir".into(), Value::String("D:/draft-out".into()));
        original.insert("concurrency".into(), Value::from(2));
        original.insert("language".into(), Value::String("zh".into()));
        original.insert("theme".into(), Value::String("dark".into()));
        original.insert("unknown_future_key".into(), Value::from("keep me"));
        assert!(save_settings(&original, &path));

        let updates = [
            (Preference::OutputDir("E:/other".into()), "output_dir", Value::String("E:/other".into())),
            (Preference::Concurrency(5), "concurrency", Value::from(5)),
            (Preference::Language("ja".into()), "language", Value::String("ja".into())),
            (Preference::Theme("light".into()), "theme", Value::String("light".into())),
            (Preference::WindowSize([1280.4, 800.6]), WINDOW_SIZE_KEY, window_size_value([1280.0, 801.0])),
            (Preference::NotifyOnSuccess(false), NOTIFY_ON_SUCCESS_KEY, Value::Bool(false)),
            (Preference::NotifyVolume(50), NOTIFY_VOLUME_KEY, Value::from(50)),
            (Preference::UiScale(UiScale::Large), UI_SCALE_KEY, Value::String(UiScale::Large.key().into())),
            (Preference::ContextMenu(false), CONTEXT_MENU_KEY, Value::Bool(false)),
            (Preference::VerifyOutputIntegrity(true), VERIFY_OUTPUT_INTEGRITY_KEY, Value::Bool(true)),
            (Preference::OnboardingTourSeen(true), ONBOARDING_TOUR_SEEN_KEY, Value::Bool(true)),
            (Preference::OnboardingTourInstallId("install-2026-a".into()), ONBOARDING_TOUR_INSTALL_ID_KEY, Value::String("install-2026-a".into())),
        ];
        for (preference, key, expected) in updates {
            let before = load_settings(&path);
            assert!(save_preference(&path, preference), "{key} should be accepted");
            let after = load_settings(&path);
            assert_eq!(after.get(key), Some(&expected), "{key} was not updated");
            for (other, value) in &before {
                if other != key {
                    assert_eq!(after.get(other), Some(value), "writing {key} must not touch {other}");
                }
            }
            if before.contains_key(key) {
                assert_eq!(after.len(), before.len(), "replacing {key} must not add or remove keys");
            } else {
                assert_eq!(after.len(), before.len() + 1, "writing a new {key} may only add that one key");
            }
        }
        assert_eq!(load_settings(&path).get("unknown_future_key"), Some(&Value::from("keep me")));
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn unsupported_preference_values_are_rejected_without_touching_disk() {
        let path = temp_config("reject");
        let mut original = Map::new();
        original.insert("theme".into(), Value::String("dark".into()));
        assert!(save_settings(&original, &path));
        let before = fs::read(&path).unwrap();
        let invalid = [
            Preference::Concurrency(0),
            Preference::Concurrency(17),
            Preference::Language("fr".into()),
            Preference::Theme("blue".into()),
            Preference::WindowSize([100.0, 100.0]),
            Preference::WindowSize([f32::NAN, 800.0]),
            Preference::WindowSize([99999.0, 800.0]),
            Preference::NotifyVolume(60),
            Preference::NotifyVolume(0),
            Preference::OnboardingTourInstallId(String::new()),
            Preference::OnboardingTourInstallId("bad token".into()),
            Preference::OnboardingTourInstallId("x".repeat(129)),
        ];
        for preference in invalid {
            assert!(!save_preference(&path, preference.clone()), "{preference:?} must be rejected");
            assert_eq!(fs::read(&path).unwrap(), before, "{preference:?} must not rewrite the file");
        }
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn every_written_value_round_trips_through_saved_state() {
        let path = temp_config("roundtrip");
        let renders = path.parent().unwrap().join("renders");
        fs::create_dir_all(&renders).unwrap();
        let renders_text = renders.to_string_lossy().into_owned();
        for preference in [
            Preference::OutputDir(renders_text.clone()),
            Preference::Concurrency(6),
            Preference::Language("en".into()),
            Preference::Theme("light".into()),
            Preference::WindowSize([1400.2, 900.2]),
            Preference::NotifyOnSuccess(false),
            Preference::NotifyVolume(35),
            Preference::UiScale(UiScale::ExtraLarge),
            Preference::ContextMenu(false),
            Preference::VerifyOutputIntegrity(true),
            Preference::OnboardingTourSeen(true),
            Preference::OnboardingTourInstallId("install-2026-a".into()),
        ] {
            assert!(save_preference(&path, preference));
        }
        let restored = SavedState::from_map(&load_settings(&path));
        assert_eq!(restored.output_dir, renders_text, "an existing saved folder round-trips unchanged");
        assert_eq!(restored.concurrency, 6);
        assert_eq!(restored.language.as_deref(), Some("en"));
        assert_eq!(restored.theme.as_deref(), Some("light"));
        assert_eq!(restored.window_size, Some([1400.0, 900.0]));
        assert!(!restored.notify_on_success);
        assert_eq!(restored.notify_volume, 35);
        assert_eq!(restored.ui_scale, UiScale::ExtraLarge);
        assert!(!restored.context_menu_enabled);
        assert!(restored.verify_output_integrity);
        assert!(restored.onboarding_tour_seen);
        assert_eq!(restored.onboarding_tour_install_id.as_deref(), Some("install-2026-a"));
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }
}
