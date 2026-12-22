//! Per-user settings, stored as one small JSON object.

use serde_json::{Map, Value};
use std::fs;
use std::path::{Path, PathBuf};

use crate::formats::{
    default_template, template_by_id, FileNameMode, OutputTemplate, ProResProfile, Quality, Resolution,
};
use crate::p0::{AudioFormat, OutputContent};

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

/// A boolean switch; only a real JSON boolean is accepted, junk falls back.
pub fn saved_bool(settings: &Map<String, Value>, key: &str, fallback: bool) -> bool {
    match settings.get(key) {
        Some(Value::Bool(b)) => *b,
        _ => fallback,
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

/// A saved preset key that still exists, else the default.
pub fn saved_choice<T: Copy>(
    settings: &Map<String, Value>,
    key: &str,
    from_key: impl Fn(&str) -> Option<T>,
    fallback: T,
) -> T {
    match settings.get(key) {
        Some(Value::String(s)) => from_key(s).unwrap_or(fallback),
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

/// Everything the settings file can restore, already validated.
#[derive(Clone, Debug)]
pub struct SavedState {
    pub output_dir: String,
    pub concurrency: i64,
    pub quality: Quality,
    pub resolution: Resolution,
    pub file_name_mode: FileNameMode,
    /// Built-in output template id; older configs without the key restore the
    /// product default, H.264→MP4 (AAC).
    pub output_template: &'static OutputTemplate,
    /// True only when `output_template` was present in the file and named a
    /// real built-in template. The card says "Last used" in that case; a
    /// fresh/old config falling back to the default is not labelled as such.
    pub output_template_remembered: bool,
    /// ProRes profile, remembered independently from the lossy quality tier.
    pub prores_profile: ProResProfile,
    pub language: Option<String>,
    pub theme: Option<String>,
    /// P0 batch-level output choices. Older configs without them restore the
    /// original behaviour: full video, re-encode, loudness off, M4A.
    pub output_content: OutputContent,
    pub audio_format: AudioFormat,
    pub remux_only: bool,
    pub loudness: bool,
}

impl SavedState {
    pub fn from_map(settings: &Map<String, Value>) -> Self {
        let saved_dir = saved_path(settings, "output_dir");
        let (output_template, output_template_remembered) = match settings.get("output_template") {
            Some(Value::String(id)) => match template_by_id(id) {
                Some(template) => (template, true),
                None => (default_template(), false),
            },
            _ => (default_template(), false),
        };
        let output_content = saved_choice(settings, "output_content", OutputContent::from_key, OutputContent::DEFAULT);
        let audio_format = saved_choice(settings, "audio_format", AudioFormat::from_key, AudioFormat::DEFAULT);
        // Remux is only meaningful for whole full-video files. Saved states
        // that contradict that are normalised instead of producing a job the
        // worker must refuse. Loudness and remux are mutually exclusive.
        let mut remux_only = saved_bool(settings, "remux_only", false) && output_content == OutputContent::FullVideo;
        let mut loudness = saved_bool(settings, "loudness", false);
        if remux_only {
            loudness = false;
        }
        if output_content == OutputContent::AudioOnly {
            remux_only = false;
        }
        SavedState {
            output_dir: if saved_dir.is_empty() { default_output_dir() } else { saved_dir },
            concurrency: saved_int(settings, "concurrency", 1, 1, 16),
            quality: saved_choice(settings, "quality", Quality::from_key, Quality::DEFAULT),
            resolution: saved_choice(settings, "resolution", Resolution::from_key, Resolution::DEFAULT),
            file_name_mode: saved_choice(settings, "file_name_mode", FileNameMode::from_key, FileNameMode::DEFAULT),
            output_template,
            output_template_remembered,
            prores_profile: saved_choice(settings, "prores_profile", ProResProfile::from_key, ProResProfile::DEFAULT),
            language: saved_string(settings, "language", &["zh", "ja", "en"]),
            theme: saved_string(settings, "theme", &["dark", "light"]),
            output_content,
            audio_format,
            remux_only,
            loudness,
        }
    }

    pub fn load() -> Self {
        match settings_path() {
            Some(path) => Self::from_map(&load_settings(&path)),
            None => Self::from_map(&Map::new()),
        }
    }
}

/// Fields written back to disk.
pub struct SettingsRecord<'a> {
    pub output_dir: &'a str,
    pub concurrency: i64,
    pub encoder: &'a str,
    pub quality: Quality,
    pub resolution: Resolution,
    pub file_name_mode: FileNameMode,
    pub output_template: &'a str,
    pub prores_profile: ProResProfile,
    pub language: &'a str,
    pub theme: &'a str,
    pub output_content: OutputContent,
    pub audio_format: AudioFormat,
    pub remux_only: bool,
    pub loudness: bool,
}

impl SettingsRecord<'_> {
    pub fn to_map(&self) -> Map<String, Value> {
        let mut map = Map::new();
        map.insert("output_dir".into(), Value::String(self.output_dir.to_string()));
        map.insert("concurrency".into(), Value::from(self.concurrency));
        map.insert("encoder".into(), Value::String(self.encoder.to_string()));
        map.insert("quality".into(), Value::String(self.quality.key().to_string()));
        map.insert("resolution".into(), Value::String(self.resolution.key().to_string()));
        map.insert("file_name_mode".into(), Value::String(self.file_name_mode.key().to_string()));
        map.insert("output_template".into(), Value::String(self.output_template.to_string()));
        map.insert("prores_profile".into(), Value::String(self.prores_profile.key().to_string()));
        map.insert("language".into(), Value::String(self.language.to_string()));
        map.insert("theme".into(), Value::String(self.theme.to_string()));
        map.insert("output_content".into(), Value::String(self.output_content.key().to_string()));
        map.insert("audio_format".into(), Value::String(self.audio_format.key().to_string()));
        map.insert("remux_only".into(), Value::Bool(self.remux_only));
        map.insert("loudness".into(), Value::Bool(self.loudness));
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