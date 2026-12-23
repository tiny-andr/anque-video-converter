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
/// preset (standard/large/extra large, default standard), and the last
/// observed normal effective workspace size at that zoom (never its position,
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
        }
    }

    pub fn load() -> Self {
        match settings_path() {
            Some(path) => Self::from_map(&load_settings(&path)),
            None => Self::from_map(&Map::new()),
        }
    }
}

/// Fields written back to disk. Recipe choices are deliberately absent so a
/// restart always opens a brand-new default task draft.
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
        if let Some(size) = self.window_size.and_then(|s| normalize_window_size(s[0], s[1])) {
            map.insert(WINDOW_SIZE_KEY.into(), window_size_value(size));
        }
        map
    }
}

/// Save through the resolved per-user path.
pub fn save_current(record: &SettingsRecord<'_>) -> bool {
    match settings_path() {
        Some(path) => save_settings(&record.to_map(), &path),
        None => false,
    }
}

/// Update only the window preference in the per-user settings file. Used when
/// a task snapshot is being edited: the sidebar then holds that task's working
/// copy and must not overwrite the user's saved draft preferences, but a window
/// resize is still a real long-lived preference.
pub fn save_window_size_preference(size: [f32; 2]) -> bool {
    let Some(size) = normalize_window_size(size[0], size[1]) else { return false };
    let Some(path) = settings_path() else { return false };
    let mut map = load_settings(&path);
    map.insert(WINDOW_SIZE_KEY.into(), window_size_value(size));
    save_settings(&map, &path)
}

/// Update only the success-notification preference. Like the window-size
/// helper this is safe while editing a task snapshot, when the rest of the
/// sidebar belongs to the working copy and must not leak into settings.
pub fn save_notify_on_success_preference(enabled: bool) -> bool {
    let Some(path) = settings_path() else { return false };
    let mut map = load_settings(&path);
    map.insert(NOTIFY_ON_SUCCESS_KEY.into(), Value::Bool(enabled));
    save_settings(&map, &path)
}

/// Update only the completion-chime volume (35/50/75/100). Invalid values are
/// ignored rather than written; safe while editing a snapshot for the same
/// reason as the other notification preference.
pub fn save_notify_volume_preference(percent: u8) -> bool {
    if !crate::notifications::VOLUME_STEPS.contains(&percent) {
        return false;
    }
    let Some(path) = settings_path() else { return false };
    let mut map = load_settings(&path);
    map.insert(NOTIFY_VOLUME_KEY.into(), Value::from(percent));
    save_settings(&map, &path)
}

/// Update only the interface-scale preset. Safe while editing a snapshot for
/// the same reason as the notification helpers: appearance is independent of
/// the task recipe held in the sidebar working copy.
pub fn save_ui_scale_preference(scale: crate::theme::UiScale) -> bool {
    let Some(path) = settings_path() else { return false };
    let mut map = load_settings(&path);
    map.insert(UI_SCALE_KEY.into(), Value::String(scale.key().to_string()));
    save_settings(&map, &path)
}

/// Update only the Explorer context-menu preference. Like the other visual
/// preferences this is independent of any task snapshot being edited.
pub fn save_context_menu_preference(enabled: bool) -> bool {
    let Some(path) = settings_path() else { return false };
    let mut map = load_settings(&path);
    map.insert(CONTEXT_MENU_KEY.into(), Value::Bool(enabled));
    save_settings(&map, &path)
}