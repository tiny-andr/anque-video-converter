//! Durable batch manifest for pause / resume.
//!
//! Only metadata lives here. Video segments and the single audio track stay in
//! the task work folder beside the final output, so final assembly and the
//! existing hard-link publish remain on one volume.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const SCHEMA: u32 = 1;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct PartRecord {
    /// Path relative to the task work folder, with forward slashes.
    pub name: String,
    pub start: f64,
    pub end: f64,
    pub bytes: u64,
    pub mtime_ms: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct RunRecord {
    pub index: u32,
    pub global_start: f64,
    pub local_end: f64,
    pub parts: Vec<PartRecord>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default, PartialEq)]
pub struct TaskCheckpoint {
    pub audio_done: bool,
    /// Confirmed video-only source: there is no audio stream to encode and
    /// final assembly deliberately omits the second input. Defaults to false
    /// so manifests written before video-only support keep their meaning.
    #[serde(default)]
    pub audio_absent: bool,
    #[serde(default)]
    pub audio_bytes: u64,
    #[serde(default)]
    pub runs: Vec<RunRecord>,
    /// Global output time already encoded and closed. Zero means no saved
    /// video progress.
    #[serde(default)]
    pub boundary: f64,
}

impl TaskCheckpoint {
    pub fn next_run_index(&self) -> u32 {
        self.runs.last().map(|r| r.index + 1).unwrap_or(0)
    }

    pub fn parts(&self) -> impl Iterator<Item = (&RunRecord, &PartRecord)> {
        self.runs.iter().flat_map(|r| r.parts.iter().map(move |p| (r, p)))
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SavedState {
    Pending,
    Active,
    Done,
    Failed,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SavedTask {
    pub slot: usize,
    pub source: String,
    pub final_path: String,
    pub work_path: String,
    pub work_dir: String,
    pub source_len: u64,
    pub source_mtime_ms: u64,
    /// Probed media length, cached so restored rows can show saved percent
    /// before any new encoder process starts.
    #[serde(default)]
    pub duration: Option<f64>,
    pub state: SavedState,
    pub checkpoint: TaskCheckpoint,
    #[serde(default)]
    pub detail: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PersistedSession {
    pub schema: u32,
    pub uid: String,
    pub backend_key: String,
    pub quality: String,
    pub resolution: String,
    /// Latched filename mode for this batch (`original` or `random_suffix`).
    /// Manifests written before filename settings existed default to the old
    /// plain output plan they already carry in each task's `final_path`.
    #[serde(default = "default_name_mode")]
    pub name_mode: String,
    pub concurrency: usize,
    pub output_dir: String,
    pub ffmpeg_version: String,
    #[serde(default)]
    pub active_ms: u64,
    pub tasks: Vec<SavedTask>,
}

fn default_name_mode() -> String {
    "original".to_string()
}

impl PersistedSession {
    pub fn saved_fraction(&self, task: &SavedTask) -> Option<f64> {
        if task.checkpoint.boundary > 0.0 {
            // The manifest does not store duration; the UI refines the
            // percentage from the live duration map. A positive boundary means
            // real saved work.
            Some(task.checkpoint.boundary)
        } else {
            None
        }
    }
}

/// Next to the settings file: `<config>.session.json`. `AV1BC_CONFIG` used by
/// tests therefore isolates the session as well.
pub fn manifest_path() -> Option<PathBuf> {
    if let Some(custom) = std::env::var_os("AV1BC_SESSION") {
        if !custom.is_empty() {
            return Some(PathBuf::from(custom));
        }
    }
    let base = crate::settings::settings_path()?;
    let name = base.file_name()?.to_string_lossy();
    Some(base.with_file_name(format!("{name}.session.json")))
}

pub fn load(path: &Path) -> Result<Option<PersistedSession>, String> {
    let text = match fs::read_to_string(path) {
        Ok(t) => t,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(format!("cannot read saved session: {err}")),
    };
    let session: PersistedSession = serde_json::from_str(&text).map_err(|e| format!("saved session is unreadable: {e}"))?;
    if session.schema != SCHEMA {
        return Err(format!("saved session schema {} is not supported", session.schema));
    }
    if session.tasks.iter().any(|t| t.slot >= session.tasks.len().max(1) && t.slot > 100_000) {
        return Err("saved session contains invalid task slots".into());
    }
    Ok(Some(session))
}

pub fn save(path: &Path, session: &PersistedSession) -> Result<(), String> {
    let mut temp = path.as_os_str().to_os_string();
    temp.push(".tmp");
    let temp = PathBuf::from(temp);
    let body = serde_json::to_string_pretty(session).map_err(|e| e.to_string())?;
    let attempt = (|| -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        fs::write(&temp, body)?;
        fs::rename(&temp, path)?;
        Ok(())
    })();
    if let Err(err) = attempt {
        let _ = fs::remove_file(&temp);
        return Err(format!("cannot save session: {err}"));
    }
    Ok(())
}

pub fn remove(path: &Path) {
    let _ = fs::remove_file(path);
}

pub fn work_root(output_dir: &str, uid: &str) -> PathBuf {
    Path::new(output_dir).join(".av1-batch-converter").join("work").join(uid)
}

pub fn hidden_work_base(output_dir: &str) -> PathBuf {
    Path::new(output_dir).join(".av1-batch-converter")
}

pub fn mtime_ms(meta: &fs::Metadata) -> u64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Remove only a directory that sits beneath our own hidden work base.
pub fn remove_work_dir(work_dir: &Path, output_dir: &str) -> bool {
    let base = hidden_work_base(output_dir).join("work");
    let Ok(rel) = work_dir.strip_prefix(&base) else { return false };
    if rel.as_os_str().is_empty() {
        return false;
    }
    fs::remove_dir_all(work_dir).is_ok() || !work_dir.exists()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("av1bc-session-{}-{tag}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn manifest_roundtrip_is_atomic_and_loadable() {
        let dir = scratch("roundtrip");
        let path = dir.join("x.session.json");
        let s = PersistedSession {
            schema: SCHEMA,
            uid: "u".into(),
            backend_key: "cpu".into(),
            quality: "medium".into(),
            resolution: "source".into(),
            name_mode: "original".into(),
            concurrency: 2,
            output_dir: "E:/out".into(),
            ffmpeg_version: "ffmpeg version test".into(),
            active_ms: 42,
            tasks: vec![SavedTask {
                slot: 0,
                source: "E:/in/a.mkv".into(),
                final_path: "E:/out/a.mp4".into(),
                work_path: "E:/out/a.mp4.av1part".into(),
                work_dir: "E:/out/.av1-batch-converter/work/u/task_0000".into(),
                source_len: 10,
                source_mtime_ms: 20,
                duration: Some(24.0),
                state: SavedState::Active,
                checkpoint: TaskCheckpoint { boundary: 3.5, ..Default::default() },
                detail: None,
            }],
        };
        save(&path, &s).unwrap();
        assert_eq!(load(&path).unwrap().unwrap().tasks[0].checkpoint.boundary, 3.5);
        assert!(!dir.join("x.session.json.tmp").exists());
        remove(&path);
        assert!(load(&path).unwrap().is_none());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn older_manifests_default_to_original_filename_mode() {
        let mut value = serde_json::to_value(PersistedSession {
            schema: SCHEMA,
            uid: "u".into(),
            backend_key: "cpu_aom".into(),
            quality: "medium".into(),
            resolution: "source".into(),
            name_mode: "random_suffix".into(),
            concurrency: 1,
            output_dir: "E:/out".into(),
            ffmpeg_version: "ffmpeg version test".into(),
            active_ms: 0,
            tasks: vec![],
        })
        .unwrap();
        assert_eq!(value["name_mode"], "random_suffix");
        value.as_object_mut().unwrap().remove("name_mode");
        let loaded: PersistedSession = serde_json::from_value(value).unwrap();
        assert_eq!(loaded.name_mode, "original");
    }

    #[test]
    fn older_manifests_default_to_an_expected_audio_track() {
        let old = r#"{"audio_done":true,"audio_bytes":123,"runs":[],"boundary":0.0}"#;
        let ckpt: TaskCheckpoint = serde_json::from_str(old).unwrap();
        assert!(ckpt.audio_done);
        assert!(!ckpt.audio_absent);
        let silent = serde_json::to_value(TaskCheckpoint { audio_absent: true, ..Default::default() }).unwrap();
        assert_eq!(silent["audio_absent"], serde_json::json!(true));
    }

    #[test]
    fn work_cleanup_only_touches_our_hidden_tree() {
        let dir = scratch("cleanup");
        let out = dir.to_string_lossy().into_owned();
        let ours = work_root(&out, "abc").join("task_0000");
        fs::create_dir_all(&ours).unwrap();
        fs::write(ours.join("x"), b"x").unwrap();
        assert!(remove_work_dir(&ours, &out));
        assert!(!ours.exists());
        let foreign = dir.join("Downloads").join("keep");
        fs::create_dir_all(&foreign).unwrap();
        assert!(!remove_work_dir(&foreign, &out));
        assert!(foreign.exists());
        let _ = fs::remove_dir_all(dir);
    }
}