//! In-process headless session backing the opt-in loopback test API.
//!
//! The session reuses the production library modules (settings, formats,
//! naming, p0, subtitles, ffmpeg, worker) without constructing the egui app.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process::Stdio;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{json, Map, Value};

use crate::ffmpeg;
use crate::formats::{
    backend_by_key, backends_for, default_template, first_backend_for, template_by_id, FileNameMode, OutputTemplate, ProResProfile, Quality,
    Resolution, VideoCodec,
};
use crate::i18n::{tf, tr, Lang};
use crate::naming;
use crate::p0::{self, AudioFormat, FrameRange, OutputContent, TaskExtras};
use crate::settings::{self, SavedState, SettingsRecord};
use crate::subtitles;
use crate::task_exec::{prepare_batch, PrepareError};
use crate::task_model::{
    classify_worker_failure, FailureReason, Lifecycle, Task, TaskInput, TaskKind,
    TaskParams, TaskQueue, TaskState,
};
use crate::theme::{ThemeKind, UiScale};
use crate::worker::{BatchControl, FailKind, FileOutcome, WorkerEvent};

use super::API_VERSION;

const EVENT_CAPACITY: usize = 4096;

#[derive(Debug)]
pub enum ActionEffect {
    None,
    Shutdown,
}

pub struct EventsPage {
    pub events: Vec<Value>,
    pub next_after: u64,
    pub last_seq: u64,
}

#[derive(Clone, Debug)]
pub struct ApiError {
    pub status: u16,
    pub code: String,
    pub message: String,
    pub extra: Vec<(String, Value)>,
}

impl ApiError {
    pub fn new(status: u16, code: &str, message: impl Into<String>) -> Self {
        ApiError { status, code: code.to_string(), message: message.into(), extra: Vec::new() }
    }

    pub fn with_extra(mut self, key: &str, value: Value) -> Self {
        self.extra.push((key.to_string(), value));
        self
    }

    pub fn invalid_argument(message: impl Into<String>) -> Self {
        Self::new(400, "invalid_argument", message)
    }

    pub fn conflict(code: &str, message: impl Into<String>) -> Self {
        Self::new(409, code, message)
    }

    pub fn unavailable(code: &str, message: impl Into<String>) -> Self {
        Self::new(503, code, message)
    }
}

/// Replace every occurrence of `token` with `[REDACTED]`.
pub fn redact_token(text: &str, token: &str) -> String {
    if token.is_empty() {
        return text.to_string();
    }
    text.replace(token, "[REDACTED]")
}

/// Recursively redact every string value inside a JSON value.
fn redact_json(value: &mut Value, token: &str) {
    if token.is_empty() {
        return;
    }
    match value {
        Value::String(text) => {
            if text.contains(token) {
                *text = redact_token(text, token);
            }
        }
        Value::Array(items) => {
            for item in items {
                redact_json(item, token);
            }
        }
        Value::Object(map) => {
            for item in map.values_mut() {
                redact_json(item, token);
            }
        }
        _ => {}
    }
}

// ---------------------------------------------------------------- data model

#[derive(Clone, Debug)]
struct QueueItem {
    id: u64,
    path: String,
    planned: Option<String>,
    planned_sidecar: Option<String>,
}

/// Result of asking the sealed-task queue for the next batch. The caller
/// emits the single terminal `run_finished` once dispatch is exhausted.
enum DispatchOutcome {
    Batch(u64),
    /// Nothing runnable was found and no task failed preflight.
    Exhausted,
    /// At least one task failed preflight during this call (or a chain of calls).
    PreflightFailed,
}

#[derive(Clone, Debug)]
struct CompletedItem {
    id: u64,
    task_id: Option<u64>,
    path: String,
    failed: bool,
    final_path: Option<String>,
    sidecar_path: Option<String>,
    detail: Option<String>,
    error: Option<Value>,
}

/// Draft values stashed while a sealed task snapshot is being edited.
struct SessionStash {
    queue: Vec<QueueItem>,
    extras: HashMap<u64, TaskExtras>,
    output_dir: String,
    template: &'static OutputTemplate,
    quality: Quality,
    target_size_mb: Option<u32>,
    merge_sequence: bool,
    prores_profile: ProResProfile,
    resolution: Resolution,
    file_name_mode: FileNameMode,
    custom_name: String,
    output_content: OutputContent,
    audio_format: AudioFormat,
    remux_only: bool,
    loudness: bool,
    copy_video_stream: bool,
    selected_backend: Option<&'static str>,
}

struct SessionEdit {
    task_id: u64,
    original: Task,
    stash: SessionStash,
}

#[derive(Clone, Debug)]
struct BatchItemView {
    id: u64,
    state: &'static str,
    pct: Option<f64>,
    eta: Option<f64>,
    final_path: Option<String>,
    sidecar_path: Option<String>,
    detail: Option<String>,
    error: Option<Value>,
}

fn failure_json(lang: Lang, reason: FailureReason, raw: &str) -> Value {
    json!({
        "reason_key": reason.human_key(),
        "reason": format!("{reason:?}"),
        "human": tr(lang, reason.human_key()),
        "suggestion": tr(lang, reason.suggestion_key()),
        "raw": raw,
    })
}

#[allow(dead_code)]
struct ActiveBatch {
    batch_id: u64,
    /// Sealed task this batch belongs to; None for legacy flat-queue batches.
    task_id: Option<u64>,
    control: Option<BatchControl>,
    rx: Option<Receiver<WorkerEvent>>,
    item_ids: Vec<u64>,
    items: Vec<BatchItemView>,
    state: &'static str,
    stopping: bool,
    total: usize,
    finished: usize,
    succeeded: usize,
    failed: usize,
    template: &'static OutputTemplate,
    backend_key: &'static str,
    output_dir: String,
    output_content: OutputContent,
    audio_format: AudioFormat,
    remux_only: bool,
    loudness: bool,
    copy_video_stream: bool,
    extras_by_id: HashMap<u64, TaskExtras>,
    finals: Vec<String>,
    sidecars: Vec<Option<String>>,
    preexisting_files: HashSet<String>,
    /// Source path per input id, used when files live inside sealed tasks.
    source_paths: HashMap<u64, String>,
}

impl ActiveBatch {
    fn to_json(&self) -> Value {
        let items: Vec<Value> = self
            .items
            .iter()
            .map(|item| {
                json!({
                    "id": item.id,
                    "state": item.state,
                    "pct": item.pct,
                    "eta": item.eta,
                    "final_path": item.final_path,
                    "sidecar_path": item.sidecar_path,
                    "detail": item.detail,
                    "error": item.error,
                })
            })
            .collect();
        json!({
            "batch_id": self.batch_id,
            "task_id": self.task_id,
            "state": self.state,
            "total": self.total,
            "finished": self.finished,
            "succeeded": self.succeeded,
            "failed": self.failed,
            "output_content": self.output_content.key(),
            "audio_format": self.audio_format.key(),
            "remux_only": self.remux_only,
            "loudness": self.loudness,
            "copy_video_stream": self.copy_video_stream,
            "items": items,
        })
    }
}

#[derive(Clone, Debug)]
struct LastBatch {
    batch_id: u64,
    stopped: bool,
    done: usize,
    failed: usize,
    total: usize,
    output_content: OutputContent,
    audio_format: AudioFormat,
    remux_only: bool,
    loudness: bool,
    copy_video_stream: bool,
}

impl LastBatch {
    fn to_json(&self) -> Value {
        json!({
            "batch_id": self.batch_id,
            "stopped": self.stopped,
            "done": self.done,
            "failed": self.failed,
            "total": self.total,
            "output_content": self.output_content.key(),
            "audio_format": self.audio_format.key(),
            "remux_only": self.remux_only,
            "loudness": self.loudness,
            "copy_video_stream": self.copy_video_stream,
        })
    }
}

/// Expected sidecar path for a finished separate-audio output, honouring the
/// worker's collision rename (` (2)`) by scanning the output folder for files
/// created since the batch started.
fn resolve_sidecar_path(final_path: &str, audio_format: AudioFormat, preexisting: &HashSet<String>) -> String {
    let expected = p0::sidecar_audio_path(final_path, audio_format);
    let path = Path::new(final_path);
    let stem = path.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
    let prefix = format!("{stem}_audio");
    let ext = audio_format.extension().to_lowercase();
    if let Some(dir) = path.parent() {
        if let Ok(entries) = fs::read_dir(dir) {
            let mut matches: Vec<String> = entries
                .flatten()
                .filter_map(|entry| {
                    let name = entry.file_name().to_string_lossy().into_owned();
                    let lower = name.to_lowercase();
                    if lower.starts_with(&prefix) && lower.ends_with(&ext) && !preexisting.contains(&lower) && entry.path().is_file() {
                        Some(entry.path().to_string_lossy().into_owned())
                    } else {
                        None
                    }
                })
                .collect();
            matches.sort();
            let expected_key = expected.to_lowercase();
            if let Some(found) = matches.iter().find(|p| p.to_lowercase() == expected_key).cloned() {
                return found;
            }
            if let Some(found) = matches.into_iter().next() {
                return found;
            }
        }
    }
    expected
}

struct EventRing {
    events: VecDeque<Value>,
    next_seq: u64,
    oldest_seq: u64,
}

impl EventRing {
    fn new() -> Self {
        EventRing { events: VecDeque::new(), next_seq: 1, oldest_seq: 1 }
    }

    fn last_seq(&self) -> u64 {
        self.next_seq - 1
    }

    fn push(&mut self, mut value: Value) -> u64 {
        let seq = self.next_seq;
        self.next_seq += 1;
        if let Some(obj) = value.as_object_mut() {
            obj.insert("seq".into(), json!(seq));
        }
        if self.events.len() >= EVENT_CAPACITY {
            if let Some(evicted) = self.events.pop_front() {
                if let Some(seq) = evicted.get("seq").and_then(|v| v.as_u64()) {
                    self.oldest_seq = seq + 1;
                }
            }
        }
        self.events.push_back(value);
        seq
    }

    fn page(&self, after: u64, limit: usize) -> Result<EventsPage, ApiError> {
        let threshold = self.oldest_seq.saturating_sub(1);
        if after < threshold {
            return Err(ApiError::conflict("events_expired", "requested events are no longer available")
                .with_extra("oldest_seq", json!(self.oldest_seq)));
        }
        let events: Vec<Value> = self
            .events
            .iter()
            .filter(|e| e.get("seq").and_then(|v| v.as_u64()).unwrap_or(0) > after)
            .take(limit)
            .cloned()
            .collect();
        let next_after = events.last().and_then(|e| e.get("seq")).and_then(|v| v.as_u64()).unwrap_or(after);
        Ok(EventsPage { events, next_after, last_seq: self.last_seq() })
    }

    fn clear_logs(&mut self) -> usize {
        let before = self.events.len();
        self.events.retain(|e| e.get("type").and_then(|v| v.as_str()) != Some("log"));
        before - self.events.len()
    }
}

fn extras_json(extras: &TaskExtras) -> Value {
    let trim = extras.trim.map(|t| {
        json!({
            "start_frame": t.start_frame,
            "end_frame": t.end_frame,
            "start_sec": t.start_sec,
            "end_sec": t.end_sec,
            "frames": t.frame_count(),
        })
    });
    json!({
        "trim": trim,
        "subtitles": extras.subtitles,
        "removed_subtitles": extras.removed_subtitles,
        "burn_in": extras.burn_in,
        "subtitle_style": extras.subtitle_style.key(),
    })
}

// ---------------------------------------------------------------- helpers

fn now_stamp() -> String {
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) % 86_400;
    format!("{:02}:{:02}:{:02}", secs / 3600, (secs % 3600) / 60, secs % 60)
}

fn clean_path(input: &str) -> String {
    let trimmed = input.trim().trim_matches('"');
    #[cfg(windows)]
    let mut s = trimmed.replace('/', "\\");
    #[cfg(not(windows))]
    let mut s = trimmed.to_string();
    while s.len() > 3 && s.ends_with('\\') {
        s.pop();
    }
    s
}

fn display_path(path: &Path) -> String {
    let s = path.to_string_lossy().into_owned();
    #[cfg(windows)]
    {
        if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
            return format!(r"\\{rest}");
        }
        if let Some(rest) = s.strip_prefix(r"\\?\") {
            return rest.to_string();
        }
    }
    s
}

fn choose_initial_output_dir(saved: &str, root_canon: &Path) -> String {
    let fallback = display_path(root_canon);
    let trimmed = saved.trim();
    if trimmed.is_empty() {
        return fallback;
    }
    let candidate = Path::new(trimmed);
    if !candidate.is_absolute() || candidate.components().any(|c| matches!(c, Component::ParentDir)) {
        return fallback;
    }
    match fs::canonicalize(candidate) {
        Ok(canon) if canon.is_dir() && canon.starts_with(root_canon) => display_path(&canon),
        _ => fallback,
    }
}

fn check_keys(obj: &Map<String, Value>, allowed: &[&str]) -> Result<(), ApiError> {
    for key in obj.keys() {
        if key != "action" && !allowed.contains(&key.as_str()) {
            return Err(ApiError::invalid_argument("unknown field in action request"));
        }
    }
    Ok(())
}

fn req_str<'a>(obj: &'a Map<String, Value>, key: &str) -> Result<&'a str, ApiError> {
    obj.get(key)
        .and_then(|v| v.as_str())
        .ok_or_else(|| ApiError::invalid_argument(format!("missing or invalid string field: {key}")))
}

fn req_bool(obj: &Map<String, Value>, key: &str) -> Result<bool, ApiError> {
    obj.get(key)
        .and_then(|v| v.as_bool())
        .ok_or_else(|| ApiError::invalid_argument(format!("missing or invalid boolean field: {key}")))
}

fn req_u64(obj: &Map<String, Value>, key: &str) -> Result<u64, ApiError> {
    obj.get(key)
        .and_then(|v| v.as_u64())
        .ok_or_else(|| ApiError::invalid_argument(format!("missing or invalid non-negative integer field: {key}")))
}

fn req_array<'a>(obj: &'a Map<String, Value>, key: &str) -> Result<&'a Vec<Value>, ApiError> {
    obj.get(key)
        .and_then(|v| v.as_array())
        .ok_or_else(|| ApiError::invalid_argument(format!("missing or invalid array field: {key}")))
}

fn req_str_array(obj: &Map<String, Value>, key: &str, max: usize) -> Result<Vec<String>, ApiError> {
    let arr = req_array(obj, key)?;
    if arr.len() > max {
        return Err(ApiError::invalid_argument(format!("too many entries in {key}")));
    }
    arr.iter()
        .map(|v| v.as_str().map(str::to_string).ok_or_else(|| ApiError::invalid_argument(format!("{key} must contain only strings"))))
        .collect()
}

fn req_u64_array(obj: &Map<String, Value>, key: &str) -> Result<Vec<u64>, ApiError> {
    let arr = req_array(obj, key)?;
    arr.iter()
        .map(|v| {
            v.as_u64()
                .ok_or_else(|| ApiError::invalid_argument(format!("{key} must contain only non-negative integers")))
        })
        .collect()
}

// ---------------------------------------------------------------- session

pub struct HeadlessSession {
    config: crate::engine::ConfigAccess,
    output_policy: crate::engine::OutputPolicy,
    output_root: PathBuf,
    token: String,
    ffmpeg: Option<String>,
    ffmpeg_ok: Option<bool>,
    output_dir: String,
    template: &'static OutputTemplate,
    quality: Quality,
    target_size_mb: Option<u32>,
    merge_sequence: bool,
    prores_profile: ProResProfile,
    resolution: Resolution,
    file_name_mode: FileNameMode,
    custom_name: String,
    concurrency: i64,
    language: Lang,
    theme: ThemeKind,
    notify_on_success: bool,
    notify_volume: u8,
    /// Long-lived appearance preference; the headless API does not render a
    /// window but must preserve this key when it rewrites the config.
    ui_scale: UiScale,
    /// Explorer menu preference is owned by the native GUI; preserve it here.
    context_menu_enabled: bool,
    /// GUI-owned preference for expensive post-encode full-decode integrity
    /// checks. Headless entry points read it and preserve it when rewriting a
    /// read-write test config; they never expose an action that changes it.
    verify_output_integrity: bool,
    output_content: OutputContent,
    audio_format: AudioFormat,
    remux_only: bool,
    loudness: bool,
    copy_video_stream: bool,
    selected_backend: Option<&'static str>,
    availability: BTreeMap<&'static str, bool>,
    next_item_id: u64,
    next_batch_id: u64,
    queue: Vec<QueueItem>,
    completed: Vec<CompletedItem>,
    extras: HashMap<u64, TaskExtras>,
    events: EventRing,
    active: Option<ActiveBatch>,
    last_batch: Option<LastBatch>,
    tasks: TaskQueue,
    edit: Option<SessionEdit>,
    lifecycle: Lifecycle,
    next_task_input_id: u64,
    run_id: u64,
    run_tasks_finished: u64,
    /// Once any task-queue action is used, `start` only runs checked tasks.
    task_mode: bool,
}

impl HeadlessSession {
    /// Test-adapter compatible constructor: reads/writes `config_path` and
    /// confines all outputs to `output_root`.
    pub fn open(config_path: &Path, output_root: &Path, ffmpeg: Option<String>) -> Result<Self, String> {
        let mut session = Self::open_with(crate::engine::SessionOptions {
            config: crate::engine::ConfigAccess::ReadWrite(config_path.to_path_buf()),
            output_policy: crate::engine::OutputPolicy::Under(output_root.to_path_buf()),
            ffmpeg,
            token: None,
        })?;
        session.log_event(format!("Test mode ready (API v{})", crate::engine::API_VERSION), "normal");
        Ok(session)
    }

    pub fn open_with(options: crate::engine::SessionOptions) -> Result<Self, String> {
        use crate::engine::{ConfigAccess, OutputPolicy};
        let map = match &options.config {
            ConfigAccess::None => Map::new(),
            ConfigAccess::ReadOnly(path) | ConfigAccess::ReadWrite(path) => settings::load_settings(path),
        };
        let saved = SavedState::from_map(&map);
        let (root_canon, output_dir) = match &options.output_policy {
            OutputPolicy::Under(root) => {
                fs::create_dir_all(root).map_err(|e| format!("cannot create output root: {e}"))?;
                let canon = fs::canonicalize(root).map_err(|e| format!("cannot resolve output root: {e}"))?;
                let dir = choose_initial_output_dir(&saved.output_dir, &canon);
                (canon, dir)
            }
            OutputPolicy::Any => {
                let fallback = settings::default_output_dir();
                let candidate = saved.output_dir.trim();
                let usable = !candidate.is_empty()
                    && Path::new(candidate).is_absolute()
                    && !Path::new(candidate).components().any(|c| matches!(c, Component::ParentDir));
                (PathBuf::from(&fallback), if usable { display_path(Path::new(candidate)) } else { fallback })
            }
        };
        let language = saved.language.as_deref().and_then(Lang::from_key).unwrap_or(Lang::En);
        let theme = saved.theme.as_deref().and_then(ThemeKind::from_key).unwrap_or(ThemeKind::Dark);
        let token = options.token.unwrap_or_default();
        let session = HeadlessSession {
            config: options.config,
            output_policy: options.output_policy,
            output_root: root_canon,
            token,
            ffmpeg: options.ffmpeg,
            ffmpeg_ok: None,
            output_dir,
            template: default_template(),
            // A fresh process starts a fresh default task draft; only
            // long-lived preferences come from the saved settings file.
            quality: Quality::DEFAULT,
            target_size_mb: None,
            merge_sequence: false,
            prores_profile: ProResProfile::DEFAULT,
            resolution: Resolution::DEFAULT,
            file_name_mode: FileNameMode::DEFAULT,
            custom_name: String::new(),
            concurrency: saved.concurrency,
            language,
            theme,
            notify_on_success: saved.notify_on_success,
            notify_volume: saved.notify_volume,
            ui_scale: saved.ui_scale,
            context_menu_enabled: saved.context_menu_enabled,
            verify_output_integrity: saved.verify_output_integrity,
            output_content: OutputContent::DEFAULT,
            audio_format: AudioFormat::DEFAULT,
            remux_only: false,
            loudness: false,
            copy_video_stream: true,
            selected_backend: None,
            availability: BTreeMap::new(),
            next_item_id: 1,
            next_batch_id: 1,
            queue: Vec::new(),
            completed: Vec::new(),
            extras: HashMap::new(),
            events: EventRing::new(),
            active: None,
            last_batch: None,
            tasks: TaskQueue::new(1, 100_000),
            edit: None,
            lifecycle: Lifecycle::Stopped,
            next_task_input_id: 100_000,
            run_id: 0,
            run_tasks_finished: 0,
            task_mode: false,
        };
        Ok(session)
    }

    fn persist(&self) {
        if self.edit.is_some() {
            return;
        }
        let crate::engine::ConfigAccess::ReadWrite(config_path) = &self.config else {
            return;
        };
        let rec = SettingsRecord {
            output_dir: &self.output_dir,
            concurrency: self.concurrency,
            language: self.language.key(),
            theme: self.theme.key(),
            // Headless test sessions have no native window; this also keeps
            // the API settings schema focused on recipe/preferences it owns.
            window_size: None,
            notify_on_success: self.notify_on_success,
            notify_volume: self.notify_volume,
            ui_scale: self.ui_scale,
            context_menu_enabled: self.context_menu_enabled,
            verify_output_integrity: self.verify_output_integrity,
        };
        let map = rec.to_map();
        let _ = settings::save_settings(&map, config_path);
    }

    fn output_dir_allowed(&self, canon: &Path) -> bool {
        match &self.output_policy {
            crate::engine::OutputPolicy::Any => canon.is_dir(),
            crate::engine::OutputPolicy::Under(root) => canon.is_dir() && canon.starts_with(root),
        }
    }

    /// Remember the bearer token so logs, errors and snapshots never retain it.
    pub fn set_token(&mut self, token: &str) {
        self.token = token.to_string();
    }

    fn push_event(&mut self, mut event: Value) {
        redact_json(&mut event, &self.token);
        self.events.push(event);
    }

    fn log_event(&mut self, text: impl Into<String>, tone: &str) {
        let text = redact_token(&text.into(), &self.token);
        let event = json!({
            "type": "log",
            "stamp": now_stamp(),
            "tone": tone,
            "text": text,
        });
        self.push_event(event);
    }

    fn busy(&self) -> bool {
        self.active.is_some()
    }

    fn task_locked(&self) -> bool {
        self.active.is_some() || self.lifecycle != Lifecycle::Stopped
    }

    /// Legacy flat batches keep the old "batch busy" lock for draft edits.
    /// Task-model runs only lock sealed tasks; the draft stays editable so
    /// new tasks can be prepared and appended while a run is active.
    fn draft_locked(&self) -> bool {
        self.active.as_ref().map(|a| a.task_id.is_none()).unwrap_or(false)
    }

    fn begin_run(&mut self) {
        self.run_id += 1;
        self.run_tasks_finished = 0;
    }

    fn filename_blocked(&self) -> bool {
        let sources: Vec<String> = self.queue.iter().map(|q| q.path.clone()).collect();
        naming::original_name_blocked(&self.output_dir, &sources)
    }

    fn enforce_file_name_policy(&mut self) -> bool {
        if self.file_name_mode == FileNameMode::Original && self.filename_blocked() {
            self.file_name_mode = FileNameMode::RandomSuffix;
            let line = tf(self.language, "log_filename_forced_suffix", &[]);
            self.log_event(line, "dim");
            true
        } else {
            false
        }
    }

    fn refresh_planned(&mut self) {
        if self.busy() || self.queue.is_empty() {
            return;
        }
        let sources: Vec<String> = self.queue.iter().map(|q| q.path.clone()).collect();
        let plan = crate::batch_plan::plan_batch(
            &sources,
            &self.output_dir,
            self.file_name_mode,
            self.template,
            self.output_content,
            self.audio_format,
        );
        for (item, (dst, sidecar)) in self
            .queue
            .iter_mut()
            .zip(plan.finals.into_iter().zip(plan.sidecars.into_iter()))
        {
            item.planned = Some(dst);
            item.planned_sidecar = sidecar;
        }
    }

    fn ensure_ffmpeg(&mut self) -> Result<String, ApiError> {
        let Some(cmd) = self.ffmpeg.clone() else {
            return Err(ApiError::unavailable("ffmpeg_unavailable", "ffmpeg is not available"));
        };
        let ok = match self.ffmpeg_ok {
            Some(value) => value,
            None => {
                let value = !ffmpeg::ffmpeg_version(&cmd).is_empty();
                self.ffmpeg_ok = Some(value);
                value
            }
        };
        if !ok {
            return Err(ApiError::unavailable("ffmpeg_unavailable", "ffmpeg could not be started"));
        }
        Ok(cmd)
    }

    fn require_pending_id(&self, id: u64) -> Result<(), ApiError> {
        if self.queue.iter().any(|q| q.id == id) {
            Ok(())
        } else {
            Err(ApiError::invalid_argument("unknown pending item id"))
        }
    }

    fn queue_path(&self, id: u64) -> Option<String> {
        self.queue.iter().find(|q| q.id == id).map(|q| q.path.clone())
    }

    fn current_task_params(&self) -> TaskParams {
        let template = self.template;
        let backend_key = if self.remux_only || self.output_content == OutputContent::AudioOnly {
            first_backend_for(template.video).key.to_string()
        } else {
            // Kept in copy snapshots for editing, but prepare_batch ignores it
            // and no video encoder is validated/probed/launched while copying.
            self.selected_backend
                .and_then(backend_by_key)
                .filter(|b| b.video == template.video)
                .map(|b| b.key.to_string())
                .unwrap_or_else(|| first_backend_for(template.video).key.to_string())
        };
        TaskParams {
            template,
            backend_key,
            quality: self.quality,
            target_size_mib: self.target_size_mb.map(|m| m as u64),
            merge_sequence: self.merge_sequence,
            prores_profile: self.prores_profile,
            resolution: self.resolution,
            file_name_mode: self.file_name_mode,
            custom_name: self.custom_name.clone(),
            output_dir: self.output_dir.clone(),
            output_content: self.output_content,
            audio_format: self.audio_format,
            remux_only: self.remux_only,
            loudness: self.loudness && !self.remux_only,
            copy_video_stream: self.copy_video_stream,
        }
        .normalized()
    }

    fn apply_task_params(&mut self, p: &TaskParams) {
        self.template = p.template;
        self.quality = p.quality;
        self.target_size_mb = p.targets_size().map(|m| m.min(u32::MAX as u64) as u32);
        self.merge_sequence = p.merge_sequence;
        self.prores_profile = p.prores_profile;
        self.resolution = p.resolution;
        self.file_name_mode = p.file_name_mode;
        self.custom_name = p.custom_name.clone();
        self.output_dir = p.output_dir.clone();
        self.output_content = p.output_content;
        self.audio_format = p.audio_format;
        self.remux_only = p.remux_only;
        self.loudness = p.loudness;
        self.copy_video_stream = p.copy_video_stream;
        self.selected_backend = backend_by_key(&p.backend_key)
            .filter(|b| b.video == p.template.video)
            .map(|b| b.key);
    }

    fn params_json(p: &TaskParams) -> Value {
        json!({
            "template": p.template.id,
            "video_codec": p.template.video.key(),
            "backend": p.backend_key,
            "quality": p.quality.key(),
            "prores_profile": p.prores_profile.key(),
            "resolution": p.resolution.key(),
            "file_name_mode": p.file_name_mode.key(),
            "custom_name": p.custom_name,
            "output_dir": p.output_dir,
            "output_content": p.output_content.key(),
            "audio_format": p.audio_format.key(),
            "remux_only": p.remux_only,
            "loudness": p.loudness,
            "copy_video_stream": p.copy_video_stream,
            "target_size_mib": p.targets_size(),
            "merge_sequence": p.merge_sequence,
            "video_stream_copied": p.copies_video_stream(),
            "video_encoding_active": p.uses_video_encoder(),
        })
    }

    fn task_json(&self, task: &Task) -> Value {
        let state = match &task.state {
            TaskState::Queued => "queued",
            TaskState::Running => "running",
            TaskState::Interrupted { .. } => "interrupted",
            TaskState::Completed { .. } => "completed",
        };
        let inputs: Vec<Value> = task
            .inputs
            .iter()
            .map(|i| {
                json!({
                    "id": i.id,
                    "path": i.path,
                    "extras": extras_json(&i.extras),
                })
            })
            .collect();
        json!({
            "id": task.id,
            "kind": task.kind().key(),
            "kind_label_key": task.kind().label_key(),
            "checked": task.checked,
            "state": state,
            "completed_inputs": task.state.completed_inputs(),
            "completion": task.state.completion_counts().map(|(done, failed)| json!({"done": done, "failed": failed})),
            "params": Self::params_json(&task.params),
            "inputs": inputs,
        })
    }

    pub fn catalog(&self) -> Value {
        let templates: Vec<Value> = crate::formats::OUTPUT_TEMPLATES
            .iter()
            .map(|t| {
                json!({
                    "id": t.id,
                    "label": t.label(),
                    "video_codec": t.video.key(),
                    "container": t.container.key(),
                    "recommended": t.recommended,
                })
            })
            .collect();
        let backends: Vec<Value> = crate::formats::ALL_BACKENDS
            .iter()
            .map(|b| {
                json!({
                    "key": b.key,
                    "label": b.label,
                    "video_codec": b.video.key(),
                    "codec": b.codec,
                })
            })
            .collect();
        let task_kinds: Vec<Value> = TaskKind::ALL
            .iter()
            .map(|k| {
                json!({
                    "key": k.key(),
                    "label_key": k.label_key(),
                    "available": k.is_available_now(),
                })
            })
            .collect();
        let mut value = json!({
            "api_version": API_VERSION,
            "templates": templates,
            "backends": backends,
            "task_kinds": task_kinds,
            "quality": Quality::ALL.iter().map(|q| q.key()).collect::<Vec<_>>(),
            "resolution": Resolution::ALL.iter().map(|r| r.key()).collect::<Vec<_>>(),
            "file_name_mode": FileNameMode::ALL.iter().map(|m| m.key()).collect::<Vec<_>>(),
            "output_content": OutputContent::ALL.iter().map(|c| c.key()).collect::<Vec<_>>(),
            "audio_format": AudioFormat::ALL.iter().map(|f| f.key()).collect::<Vec<_>>(),
            "prores_profile": ProResProfile::ALL.iter().map(|p| p.key()).collect::<Vec<_>>(),
        });
        redact_json(&mut value, &self.token);
        value
    }

    fn canonical_output_dir(&self, raw: &str) -> Result<String, ApiError> {
        let raw = raw.trim().to_string();
        if raw.is_empty() {
            return Err(ApiError::invalid_argument("path is required"));
        }
        let candidate = PathBuf::from(&raw);
        if !candidate.is_absolute() {
            return Err(ApiError::invalid_argument("output_dir must be an absolute path"));
        }
        if candidate.components().any(|c| matches!(c, Component::ParentDir)) {
            return Err(ApiError::invalid_argument("output_dir must not contain '..'"));
        }
        let mut ancestor = candidate.clone();
        while !ancestor.exists() {
            match ancestor.parent() {
                Some(parent) if parent != ancestor => ancestor = parent.to_path_buf(),
                _ => break,
            }
        }
        let ancestor_canon = fs::canonicalize(&ancestor)
            .map_err(|_| ApiError::invalid_argument("output_dir cannot be resolved"))?;
        if let crate::engine::OutputPolicy::Under(root) = &self.output_policy {
            if !ancestor_canon.starts_with(root) {
                return Err(ApiError::invalid_argument("output_dir must be inside the test output root"));
            }
        }
        fs::create_dir_all(&candidate).map_err(|_| ApiError::invalid_argument("output_dir cannot be created"))?;
        let canon = fs::canonicalize(&candidate).map_err(|_| ApiError::invalid_argument("output_dir cannot be resolved"))?;
        if !self.output_dir_allowed(&canon) {
            return Err(ApiError::invalid_argument("output_dir must be inside the test output root"));
        }
        Ok(display_path(&canon))
    }

    pub fn snapshot(&self) -> Value {
        let settings = json!({
            "template": self.template.id,
            "video_codec": self.template.video.key(),
            "backend": self.selected_backend,
            "quality": self.quality.key(),
            "target_size_mib": self.target_size_mb,
            "merge_sequence": self.merge_sequence,
            "prores_profile": self.prores_profile.key(),
            "resolution": self.resolution.key(),
            "file_name_mode": self.file_name_mode.key(),
            "custom_name": self.custom_name,
            "concurrency": self.concurrency,
            "output_content": self.output_content.key(),
            "audio_format": self.audio_format.key(),
            "remux_only": self.remux_only,
            "loudness": self.loudness,
            "copy_video_stream": self.copy_video_stream,
            "output_dir": self.output_dir,
            "language": self.language.key(),
            "theme": self.theme.key(),
            "verify_output_integrity": self.verify_output_integrity,
        });
        let availability: Map<String, Value> = self.availability.iter().map(|(k, v)| (k.to_string(), json!(v))).collect();
        let queue: Vec<Value> = self
            .queue
            .iter()
            .map(|item| {
                let extras = self.extras.get(&item.id).cloned().unwrap_or_default();
                json!({
                    "id": item.id,
                    "path": item.path,
                    "planned": item.planned,
                    "planned_sidecar": item.planned_sidecar,
                    "extras": extras_json(&extras),
                })
            })
            .collect();
        let completed: Vec<Value> = self
            .completed
            .iter()
            .map(|c| {
                json!({
                    "id": c.id,
                    "task_id": c.task_id,
                    "path": c.path,
                    "status": if c.failed { "failed" } else { "done" },
                    "final_path": c.final_path,
                    "sidecar_path": c.sidecar_path,
                    "detail": c.detail,
                    "error": c.error,
                })
            })
            .collect();
        let tasks: Vec<Value> = self.tasks.tasks().iter().map(|t| self.task_json(t)).collect();
        let remaining_checked = self
            .tasks
            .tasks()
            .iter()
            .filter(|t| t.checked && !self.tasks.pending_inputs(t.id).is_empty())
            .count() as u64;
        let active_task_id = self.active.as_ref().and_then(|a| a.task_id);
        let task_ordinal = active_task_id.map(|_| self.run_tasks_finished + 1);
        let tasks_total = if self.lifecycle == Lifecycle::Stopped && self.active.is_none() {
            0
        } else {
            self.run_tasks_finished + remaining_checked
        };
        let files: Vec<Value> = self
            .active
            .as_ref()
            .and_then(|a| a.to_json().get("items").and_then(|v| v.as_array().cloned()))
            .unwrap_or_default();
        let errors: Vec<Value> = self
            .completed
            .iter()
            .filter(|c| c.failed)
            .map(|c| {
                json!({
                    "task_id": c.task_id,
                    "file_id": c.id,
                    "path": c.path,
                    "error": c.error,
                })
            })
            .collect();
        let mut value = json!({
            "api_version": API_VERSION,
            "settings": settings,
            "draft": {
                "settings": settings,
                "queue": queue,
            },
            "availability": Value::Object(availability),
            "queue": queue,
            "completed": completed,
            "errors": errors,
            "batch": self.active.as_ref().map(|a| a.to_json()).unwrap_or(Value::Null),
            "last_batch": self.last_batch.as_ref().map(|b| b.to_json()).unwrap_or(Value::Null),
            "tasks": tasks,
            "run": {
                "run_id": if self.run_id == 0 { Value::Null } else { json!(self.run_id) },
                "lifecycle": self.lifecycle.key(),
                "active_task_id": active_task_id,
                "task_ordinal": task_ordinal,
                "tasks_total": tasks_total,
                "tasks_finished": self.run_tasks_finished,
                "files": files,
                "edit_task_id": self.edit.as_ref().map(|e| e.task_id),
            },
            "edit_task_id": self.edit.as_ref().map(|e| e.task_id),
        });
        redact_json(&mut value, &self.token);
        value
    }

    fn action_select_backend(&mut self, obj: &Map<String, Value>) -> Result<Value, ApiError> {
        check_keys(obj, &["backend"])?;
        let key = req_str(obj, "backend")?;
        let backend = backends_for(self.template.video)
            .find(|b| b.key == key)
            .ok_or_else(|| ApiError::invalid_argument("unknown backend for the current codec"))?;
        let ff = self.ensure_ffmpeg()?;
        let ok = ffmpeg::probe_backend(&ff, backend);
        self.availability.insert(backend.key, ok);
        if !ok {
            self.log_event(format!("Encoder unavailable: {}", backend.key), "bad");
            return Err(ApiError::conflict("backend_unavailable", "encoder could not be started"));
        }
        self.selected_backend = Some(backend.key);
        self.log_event(format!("Encoder: {}", backend.label), "accent");
        Ok(json!({"backend": backend.key, "available": true}))
    }

    fn action_redetect(&mut self, obj: &Map<String, Value>) -> Result<Value, ApiError> {
        check_keys(obj, &[])?;
        let ff = self.ensure_ffmpeg()?;
        let video = self.template.video;
        let backends: Vec<&'static crate::formats::Backend> = backends_for(video).collect();
        for backend in &backends {
            self.availability.remove(backend.key);
        }
        let mut first_available: Option<&'static str> = None;
        for backend in backends.iter().copied() {
            let ok = ffmpeg::probe_backend(&ff, backend);
            self.availability.insert(backend.key, ok);
            if ok && first_available.is_none() {
                first_available = Some(backend.key);
            }
        }
        let keep = self
            .selected_backend
            .filter(|key| backends.iter().any(|b| b.key == *key) && self.availability.get(key) == Some(&true));
        self.selected_backend = keep.or(first_available);
        self.log_event(format!("Re-detected encoders: {:?}", self.selected_backend), "accent");
        Ok(json!({"backend": self.selected_backend}))
    }

    fn action_start(&mut self, obj: &Map<String, Value>) -> Result<Value, ApiError> {
        check_keys(obj, &[])?;
        if self.busy() {
            return Err(ApiError::conflict("batch_busy", "a batch is currently active"));
        }
        // Drop files that disappeared since they were queued.
        let missing: Vec<(u64, String)> = self
            .queue
            .iter()
            .filter(|q| !Path::new(&q.path).is_file())
            .map(|q| (q.id, q.path.clone()))
            .collect();
        if !missing.is_empty() {
            for (_, path) in &missing {
                let line = tf(self.language, "log_missing_source", &[("path", path)]);
                self.log_event(line, "dim");
            }
            let ids: Vec<u64> = missing.iter().map(|(id, _)| *id).collect();
            self.queue.retain(|q| !ids.contains(&q.id));
            for id in ids {
                self.extras.remove(&id);
            }
        }
        if self.queue.is_empty() {
            return Err(ApiError::conflict("no_files", "no files are queued"));
        }
        // P0 conflicts are rejected synchronously before any process is spawned.
        if self.remux_only && self.queue.iter().any(|q| self.extras.get(&q.id).and_then(|e| e.trim).is_some()) {
            return Err(ApiError::conflict("remux_blocked", "Remux only cannot be combined with a trimmed file"));
        }
        let copy_video_stream = self.output_content == OutputContent::Separate && self.copy_video_stream && !self.remux_only;
        if copy_video_stream && self.queue.iter().any(|q| self.extras.get(&q.id).and_then(|e| e.trim).is_some()) {
            return Err(ApiError::conflict("copy_video_blocked", "Copy video stream only cannot be combined with a trimmed file; turn it off to re-encode"));
        }
        for item in &self.queue {
            if let Some(extras) = self.extras.get(&item.id) {
                if extras.subtitles.iter().any(|sub| !p0::subtitle_supported(sub, self.template.container)) {
                    return Err(ApiError::conflict("subtitle_incompatible", "a subtitle is not supported by the target container"));
                }
            }
        }
        let ff = self.ensure_ffmpeg()?;
        let template = self.template;
        let output_content = self.output_content;
        let audio_format = self.audio_format;
        let remux_only = self.remux_only;
        let loudness = self.loudness && !remux_only;
        let quality = self.quality;
        let prores_profile = self.prores_profile;
        let resolution = self.resolution;
        let concurrency = self.concurrency.clamp(1, 16) as usize;
        let needs_video_encoder = !remux_only && output_content != OutputContent::AudioOnly && !copy_video_stream;
        let backend_key: &'static str = if needs_video_encoder {
            let video = template.video;
            let incumbent = self.selected_backend.and_then(backend_by_key).filter(|b| b.video == video).map(|b| b.key);
            let chosen = if let Some(key) = incumbent {
                Some(key)
            } else {
                let mut pick: Option<&'static str> = None;
                for backend in backends_for(video) {
                    let cached = self.availability.get(backend.key).copied();
                    let ok = match cached {
                        Some(value) => value,
                        None => {
                            let probed = ffmpeg::probe_backend(&ff, backend);
                            self.availability.insert(backend.key, probed);
                            probed
                        }
                    };
                    if ok {
                        pick = Some(backend.key);
                        break;
                    }
                }
                if let Some(key) = pick {
                    self.selected_backend = Some(key);
                }
                pick
            };
            match chosen {
                Some(key) => {
                    self.log_event(format!("Encoder: {key}"), "accent");
                    key
                }
                None => {
                    let line = tf(self.language, "log_no_encoder_codec", &[("codec", video.display())]);
                    self.log_event(line, "bad");
                    return Err(ApiError::conflict("no_encoder", "no usable encoder is available for this video codec"));
                }
            }
        } else {
            // A valid placeholder only; no encoder is probed or launched.
            first_backend_for(template.video).key
        };
        // Output folder must exist and stay inside the test root.
        let out_dir = PathBuf::from(&self.output_dir);
        if !out_dir.is_dir() {
            fs::create_dir_all(&out_dir).map_err(|_| ApiError::invalid_argument("output_dir cannot be created"))?;
        }
        let canon_out = fs::canonicalize(&out_dir).map_err(|_| ApiError::invalid_argument("output_dir is not available"))?;
        if !self.output_dir_allowed(&canon_out) {
            return Err(ApiError::invalid_argument("output_dir must be inside the test output root"));
        }
        self.output_dir = display_path(&canon_out);
        if self.enforce_file_name_policy() {
            self.persist();
        }
        let sources: Vec<String> = self.queue.iter().map(|q| q.path.clone()).collect();
        let item_ids: Vec<u64> = self.queue.iter().map(|q| q.id).collect();
        let plan = crate::batch_plan::plan_batch(
            &sources,
            &self.output_dir,
            self.file_name_mode,
            template,
            output_content,
            audio_format,
        );
        for (index, item) in self.queue.iter_mut().enumerate() {
            item.planned = Some(plan.finals[index].clone());
            item.planned_sidecar = plan.sidecars[index].clone();
        }
        let extras_vec: Vec<TaskExtras> = self
            .queue
            .iter()
            .map(|q| self.extras.get(&q.id).cloned().unwrap_or_default())
            .collect();
        let batch_id = self.next_batch_id;
        self.next_batch_id += 1;
        let total = sources.len();
        let preexisting_files: HashSet<String> = fs::read_dir(&self.output_dir)
            .map(|entries| {
                entries
                    .flatten()
                    .filter(|entry| entry.path().is_file())
                    .map(|entry| entry.file_name().to_string_lossy().to_lowercase())
                    .collect()
            })
            .unwrap_or_default();
        let job = crate::worker::BatchJob {
            batch_id,
            ffmpeg: ff.clone(),
            backend_key: backend_key.to_string(),
            template,
            quality,
            target_size_mib: self.target_size_mb.map(|m| m as u64).filter(|_| matches!(output_content, OutputContent::FullVideo | OutputContent::VideoOnly) && !remux_only && backend_by_key(backend_key).map(|b| b.video != crate::formats::VideoCodec::ProRes).unwrap_or(false)),
            merge: false,
            prores_profile,
            resolution,
            file_name_mode: plan.file_name_mode,
            concurrency,
            verify_output_integrity: self.verify_output_integrity,
            output_dir: self.output_dir.clone(),
            sources: sources.clone(),
            finals: plan.finals.clone(),
            output_content,
            audio_format,
            remux_only,
            loudness,
            copy_video_stream,
            extras: extras_vec,
        };
        let (control, rx) = crate::worker::spawn_batch(job);
        let items: Vec<BatchItemView> = item_ids
            .iter()
            .map(|id| BatchItemView {
                id: *id,
                state: "pending",
                pct: None,
                eta: None,
                final_path: None,
                sidecar_path: None,
                detail: None,
                error: None,
            })
            .collect();
        self.active = Some(ActiveBatch {
            batch_id,
            task_id: None,
            control: Some(control),
            rx: Some(rx),
            item_ids: item_ids.clone(),
            items,
            state: "running",
            stopping: false,
            total,
            finished: 0,
            succeeded: 0,
            failed: 0,
            template,
            backend_key,
            output_dir: self.output_dir.clone(),
            output_content,
            audio_format,
            remux_only,
            loudness,
            copy_video_stream,
            extras_by_id: HashMap::new(),
            finals: plan.finals.clone(),
            sidecars: plan.sidecars.clone(),
            preexisting_files,
            source_paths: HashMap::new(),
        });
        self.begin_run();
        self.lifecycle = Lifecycle::Running;
        self.push_event(json!({"type": "run_started", "run_id": self.run_id}));
        // Log the run and announce the batch.
        let audio_only_now = output_content == OutputContent::AudioOnly;
        if copy_video_stream {
            // Mirror the GUI's truthful fast-path readout: no video encoder
            // was selected, probed or launched for this batch.
            let line = tf(
                self.language,
                "log_start_copy_video",
                &[
                    ("total", &total.to_string()),
                    ("n", &concurrency.to_string()),
                    ("container", template.container.display()),
                    ("audio", audio_format.display()),
                ],
            );
            self.log_event(line, "accent");
            let line = tf(self.language, "log_output_dir", &[("path", &self.output_dir)]);
            self.log_event(line, "normal");
            for (src, dst) in sources.iter().zip(plan.finals.iter()) {
                let line = tf(self.language, "log_output_planned", &[("src", src), ("dst", dst)]);
                self.log_event(line, "normal");
            }
            self.push_event(json!({
                "type": "batch_started",
                "batch_id": batch_id,
                "template": template.id,
                "backend": backend_key,
                "finals": plan.finals.clone(),
                "sidecars": plan.sidecars.clone(),
                "output_content": output_content.key(),
                "audio_format": audio_format.key(),
                "remux_only": remux_only,
                "loudness": loudness,
                "copy_video_stream": true,
            }));
            return Ok(json!({
                "batch_id": batch_id,
                "run_id": self.run_id,
                "lifecycle": self.lifecycle.key(),
                "backend": backend_key,
                "template": template.id,
                "output_content": output_content.key(),
                "audio_format": audio_format.key(),
                "remux_only": remux_only,
                "loudness": loudness,
                "copy_video_stream": true,
                "finals": plan.finals,
                "sidecars": plan.sidecars,
            }));
        }
        let grade = if remux_only {
            tr(self.language, "remux_log_detail").to_string()
        } else if audio_only_now {
            tr(self.language, "audio_quality_source").to_string()
        } else if template.video == VideoCodec::ProRes {
            prores_profile.display().to_string()
        } else {
            tr(self.language, quality.label_key()).to_string()
        };
        let rlabel = if remux_only || audio_only_now {
            "—".to_string()
        } else {
            tr(self.language, resolution.label_key()).to_string()
        };
        let label_now = if remux_only {
            tr(self.language, "remux_log_label").to_string()
        } else if audio_only_now {
            tr(self.language, "audio_log_label").to_string()
        } else {
            backend_by_key(backend_key).map(|b| b.label.to_string()).unwrap_or_else(|| "?".into())
        };
        let audio_target = format!("{} {}", audio_format.display(), tr(self.language, "content_audio_only"));
        let target = if audio_only_now { audio_target } else { template.label() };
        let start_line = tf(
            self.language,
            "log_start",
            &[
                ("total", &total.to_string()),
                ("n", &concurrency.to_string()),
                ("label", &label_now),
                ("target", &target),
                ("quality", &grade),
                ("resolution", &rlabel),
            ],
        );
        self.log_event(start_line, "accent");
        let line = tf(self.language, "log_output_dir", &[("path", &self.output_dir)]);
        self.log_event(line, "normal");
        for (src, dst) in sources.iter().zip(plan.finals.iter()) {
            let line = tf(self.language, "log_output_planned", &[("src", src), ("dst", dst)]);
            self.log_event(line, "normal");
        }
        self.push_event(json!({
            "type": "batch_started",
            "batch_id": batch_id,
            "template": template.id,
            "backend": backend_key,
            "finals": plan.finals.clone(),
            "sidecars": plan.sidecars.clone(),
            "output_content": output_content.key(),
            "audio_format": audio_format.key(),
            "remux_only": remux_only,
            "loudness": loudness,
            "copy_video_stream": false,
        }));
        Ok(json!({
            "batch_id": batch_id,
            "run_id": self.run_id,
            "lifecycle": self.lifecycle.key(),
            "backend": backend_key,
            "template": template.id,
            "output_content": output_content.key(),
            "audio_format": audio_format.key(),
            "remux_only": remux_only,
            "loudness": loudness,
            "copy_video_stream": false,
            "finals": plan.finals,
            "sidecars": plan.sidecars,
        }))
    }

    fn action_pause(&mut self, obj: &Map<String, Value>) -> Result<Value, ApiError> {
        check_keys(obj, &[])?;
        let outcome = {
            let Some(active) = self.active.as_mut() else {
                return Err(ApiError::conflict("not_running", "no batch is running"));
            };
            if active.state != "running" {
                return Err(ApiError::conflict("not_running", "the active batch is not running"));
            }
            match &active.control {
                Some(control) => control
                    .pause()
                    .map(|_| active.control.as_ref().map(|c| c.active_pids().len()).unwrap_or(0)),
                None => Err("no live encoder control".to_string()),
            }
        };
        match outcome {
            Ok(frozen) => {
                if let Some(active) = self.active.as_mut() {
                    active.state = "paused";
                }
                self.lifecycle = Lifecycle::Paused;
                let line = tf(self.language, "log_pause_complete", &[("n", &frozen.to_string())]);
                self.log_event(line, "normal");
                Ok(json!({"state": "paused"}))
            }
            Err(err) => {
                let line = tf(self.language, "log_pause_failed", &[("err", &err)]);
                self.log_event(line, "bad");
                Err(ApiError::conflict("pause_failed", "could not freeze the active batch"))
            }
        }
    }

    fn action_resume(&mut self, obj: &Map<String, Value>) -> Result<Value, ApiError> {
        check_keys(obj, &[])?;
        let outcome = {
            let Some(active) = self.active.as_mut() else {
                return Err(ApiError::conflict("not_paused", "no batch is paused"));
            };
            if active.state != "paused" {
                return Err(ApiError::conflict("not_paused", "the active batch is not paused"));
            }
            match &active.control {
                Some(control) => control.resume(),
                None => Err("no live encoder control".to_string()),
            }
        };
        match outcome {
            Ok(()) => {
                if let Some(active) = self.active.as_mut() {
                    active.state = "running";
                }
                self.lifecycle = Lifecycle::Running;
                let line = tf(self.language, "log_resume_requested", &[]);
                self.log_event(line, "accent");
                Ok(json!({"state": "running"}))
            }
            Err(err) => {
                let line = tf(self.language, "log_resume_failed", &[("err", &err)]);
                self.log_event(line, "bad");
                Err(ApiError::conflict("resume_failed", "could not resume the paused batch"))
            }
        }
    }

    fn action_stop(&mut self, obj: &Map<String, Value>) -> Result<Value, ApiError> {
        check_keys(obj, &[])?;
        let Some(active) = self.active.as_mut() else {
            return Err(ApiError::conflict("no_active_batch", "no active batch to stop"));
        };
        if let Some(control) = &active.control {
            control.stop();
        }
        active.stopping = true;
        active.state = "stopping";
        self.lifecycle = Lifecycle::Running;
        let line = tr(self.language, "log_stop_requested").to_string();
        self.log_event(line, "dim");
        Ok(json!({"stopping": true}))
    }

    // ------------------------------------------------------------ task queue API

    fn make_stash(&self) -> SessionStash {
        SessionStash {
            queue: self.queue.clone(),
            extras: self.extras.clone(),
            output_dir: self.output_dir.clone(),
            template: self.template,
            quality: self.quality,
            target_size_mb: self.target_size_mb,
            merge_sequence: self.merge_sequence,
            prores_profile: self.prores_profile,
            resolution: self.resolution,
            file_name_mode: self.file_name_mode,
            custom_name: self.custom_name.clone(),
            output_content: self.output_content,
            audio_format: self.audio_format,
            remux_only: self.remux_only,
            loudness: self.loudness,
            copy_video_stream: self.copy_video_stream,
            selected_backend: self.selected_backend,
        }
    }

    fn restore_stash(&mut self, stash: SessionStash) {
        self.queue = stash.queue;
        self.extras = stash.extras;
        self.output_dir = stash.output_dir;
        self.template = stash.template;
        self.quality = stash.quality;
        self.target_size_mb = stash.target_size_mb;
        self.merge_sequence = stash.merge_sequence;
        self.prores_profile = stash.prores_profile;
        self.resolution = stash.resolution;
        self.file_name_mode = stash.file_name_mode;
        self.custom_name = stash.custom_name;
        self.output_content = stash.output_content;
        self.audio_format = stash.audio_format;
        self.remux_only = stash.remux_only;
        self.loudness = stash.loudness;
        self.copy_video_stream = stash.copy_video_stream;
        self.selected_backend = stash.selected_backend;
    }

    fn parse_task_params(&self, base: TaskParams, value: &Value) -> Result<TaskParams, ApiError> {
        let obj = value
            .as_object()
            .ok_or_else(|| ApiError::invalid_argument("params must be an object"))?;
        check_keys(
            obj,
            &[
                "template",
                "backend",
                "quality",
                "target_size_mib",
                "merge_sequence",
                "prores_profile",
                "resolution",
                "file_name_mode",
                "custom_name",
                "output_dir",
                "output_content",
                "audio_format",
                "remux_only",
                "loudness",
                "copy_video_stream",
            ],
        )?;
        let mut p = base;
        let template_changed = obj.contains_key("template");
        if let Some(v) = obj.get("template") {
            let id = v.as_str().ok_or_else(|| ApiError::invalid_argument("template must be a string"))?;
            p.template = template_by_id(id).ok_or_else(|| ApiError::invalid_argument("unknown template"))?;
        }
        if let Some(v) = obj.get("backend") {
            let key = v.as_str().ok_or_else(|| ApiError::invalid_argument("backend must be a string"))?;
            let backend = backend_by_key(key).ok_or_else(|| ApiError::invalid_argument("unknown backend"))?;
            if backend.video != p.template.video {
                return Err(ApiError::invalid_argument("backend does not belong to the template codec"));
            }
            p.backend_key = key.to_string();
        } else if template_changed {
            p.backend_key = first_backend_for(p.template.video).key.to_string();
        }
        if let Some(v) = obj.get("quality") {
            let key = v.as_str().ok_or_else(|| ApiError::invalid_argument("quality must be a string"))?;
            p.quality = Quality::from_key(key).ok_or_else(|| ApiError::invalid_argument("unknown quality"))?;
        }
        if let Some(v) = obj.get("target_size_mib") {
            if v.is_null() {
                p.target_size_mib = None;
            } else {
                let mib = v
                    .as_u64()
                    .filter(|m| crate::target_size::is_valid_target_mib(*m))
                    .ok_or_else(|| {
                        ApiError::invalid_argument(format!(
                            "target_size_mib must be an integer from {} to {} or null",
                            crate::target_size::MIN_TARGET_MIB,
                            crate::target_size::MAX_TARGET_MIB
                        ))
                    })?;
                p.target_size_mib = Some(mib);
            }
        }
        if let Some(v) = obj.get("merge_sequence") {
            p.merge_sequence = v.as_bool().ok_or_else(|| ApiError::invalid_argument("merge_sequence must be a boolean"))?;
        }
        if let Some(v) = obj.get("prores_profile") {
            let key = v.as_str().ok_or_else(|| ApiError::invalid_argument("prores_profile must be a string"))?;
            p.prores_profile = ProResProfile::from_key(key).ok_or_else(|| ApiError::invalid_argument("unknown prores_profile"))?;
        }
        if let Some(v) = obj.get("resolution") {
            let key = v.as_str().ok_or_else(|| ApiError::invalid_argument("resolution must be a string"))?;
            p.resolution = Resolution::from_key(key).ok_or_else(|| ApiError::invalid_argument("unknown resolution"))?;
        }
        if let Some(v) = obj.get("file_name_mode") {
            let key = v.as_str().ok_or_else(|| ApiError::invalid_argument("file_name_mode must be a string"))?;
            p.file_name_mode = FileNameMode::from_key(key).ok_or_else(|| ApiError::invalid_argument("unknown file_name_mode"))?;
        }
        if let Some(v) = obj.get("custom_name") {
            p.custom_name = v.as_str().ok_or_else(|| ApiError::invalid_argument("custom_name must be a string"))?.to_string();
        }
        if let Some(v) = obj.get("output_dir") {
            let raw = v.as_str().ok_or_else(|| ApiError::invalid_argument("output_dir must be a string"))?;
            p.output_dir = self.canonical_output_dir(raw)?;
        }
        if let Some(v) = obj.get("output_content") {
            let key = v.as_str().ok_or_else(|| ApiError::invalid_argument("output_content must be a string"))?;
            p.output_content = OutputContent::from_key(key).ok_or_else(|| ApiError::invalid_argument("unknown output_content"))?;
        }
        if let Some(v) = obj.get("audio_format") {
            let key = v.as_str().ok_or_else(|| ApiError::invalid_argument("audio_format must be a string"))?;
            p.audio_format = AudioFormat::from_key(key).ok_or_else(|| ApiError::invalid_argument("unknown audio_format"))?;
        }
        if let Some(v) = obj.get("remux_only") {
            p.remux_only = v.as_bool().ok_or_else(|| ApiError::invalid_argument("remux_only must be a boolean"))?;
        }
        if let Some(v) = obj.get("loudness") {
            p.loudness = v.as_bool().ok_or_else(|| ApiError::invalid_argument("loudness must be a boolean"))?;
        }
        if let Some(v) = obj.get("copy_video_stream") {
            p.copy_video_stream = v.as_bool().ok_or_else(|| ApiError::invalid_argument("copy_video_stream must be a boolean"))?;
        }
        let requested_target = p.target_size_mib;
        let normalized = p.normalized();
        if requested_target.is_some() && normalized.target_size_mib.is_none() {
            return Err(ApiError::invalid_argument(
                "target_size_mib is only supported for full-video or video-only lossy video re-encoding (not remux, audio-only, Separate or ProRes)",
            ));
        }
        Ok(normalized)
    }

    fn apply_extras_json(&self, path: &str, extras: &mut TaskExtras, value: &Value) -> Result<(), ApiError> {
        let obj = value
            .as_object()
            .ok_or_else(|| ApiError::invalid_argument("extras entry must be an object"))?;
        check_keys(obj, &["trim", "subtitles", "removed_subtitles", "burn_in", "subtitle_style"])?;
        if let Some(v) = obj.get("trim") {
            if v.is_null() {
                extras.trim = None;
            } else {
                let trim = v
                    .as_object()
                    .ok_or_else(|| ApiError::invalid_argument("trim must be an object or null"))?;
                check_keys(trim, &["start_frame", "end_frame", "fps"])?;
                let start_frame = trim
                    .get("start_frame")
                    .and_then(|x| x.as_u64())
                    .ok_or_else(|| ApiError::invalid_argument("trim.start_frame is required"))?;
                let end_frame = trim
                    .get("end_frame")
                    .and_then(|x| x.as_u64())
                    .ok_or_else(|| ApiError::invalid_argument("trim.end_frame is required"))?;
                let fps = match trim.get("fps") {
                    None => 25.0,
                    Some(x) => x.as_f64().ok_or_else(|| ApiError::invalid_argument("trim.fps must be a number"))?,
                };
                if !fps.is_finite() || !(1.0..=240.0).contains(&fps) {
                    return Err(ApiError::invalid_argument("trim.fps must be in 1.0..=240.0"));
                }
                if start_frame > end_frame {
                    return Err(ApiError::invalid_argument("start_frame must not be after end_frame"));
                }
                let frames = end_frame - start_frame + 1;
                if frames > 1_000_000 || end_frame == u64::MAX {
                    return Err(ApiError::invalid_argument("trim range is too large"));
                }
                let range = FrameRange::from_times(
                    start_frame,
                    end_frame,
                    start_frame as f64 / fps,
                    (end_frame + 1) as f64 / fps,
                )
                .ok_or_else(|| ApiError::invalid_argument("invalid trim range"))?;
                extras.trim = Some(range);
            }
        }
        if let Some(v) = obj.get("subtitles") {
            let raw = v
                .as_array()
                .ok_or_else(|| ApiError::invalid_argument("subtitles must be an array"))?;
            if raw.len() > 32 {
                return Err(ApiError::invalid_argument("too many subtitle paths"));
            }
            let paths: Vec<String> = raw
                .iter()
                .map(|x| {
                    x.as_str()
                        .map(|s| s.to_string())
                        .ok_or_else(|| ApiError::invalid_argument("subtitle paths must be strings"))
                })
                .collect::<Result<Vec<_>, _>>()?;
            let mut clean: Vec<String> = Vec::new();
            for raw in paths {
                let sp = clean_path(&raw);
                let p = Path::new(&sp);
                if !p.is_file() {
                    return Err(ApiError::invalid_argument("subtitle path must be an existing file"));
                }
                let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
                if !matches!(ext.as_str(), "srt" | "vtt" | "ass" | "ssa") {
                    return Err(ApiError::invalid_argument("subtitle extension must be srt, vtt, ass or ssa"));
                }
                if !clean.iter().any(|c| c.eq_ignore_ascii_case(&sp)) {
                    clean.push(sp);
                }
            }
            extras.subtitles = clean;
        }
        if let Some(v) = obj.get("removed_subtitles") {
            let raw = v
                .as_array()
                .ok_or_else(|| ApiError::invalid_argument("removed_subtitles must be an array"))?;
            if raw.len() > 64 {
                return Err(ApiError::invalid_argument("too many subtitle ordinals"));
            }
            let mut ordinals: Vec<usize> = Vec::new();
            for item in raw {
                let n = item
                    .as_u64()
                    .ok_or_else(|| ApiError::invalid_argument("ordinals must be non-negative integers"))?;
                if n > 255 {
                    return Err(ApiError::invalid_argument("subtitle ordinal must be in 0..=255"));
                }
                ordinals.push(n as usize);
            }
            ordinals.sort_unstable();
            ordinals.dedup();
            extras.removed_subtitles = ordinals;
        }
        if let Some(v) = obj.get("burn_in") {
            extras.burn_in = v
                .as_bool()
                .ok_or_else(|| ApiError::invalid_argument("burn_in must be a boolean"))?;
        }
        if let Some(v) = obj.get("subtitle_style") {
            let key = v
                .as_str()
                .ok_or_else(|| ApiError::invalid_argument("subtitle_style must be \"auto\" or \"unified\""))?;
            extras.subtitle_style = crate::subtitle_style::SubtitleStyle::from_key(key)
                .ok_or_else(|| ApiError::invalid_argument("subtitle_style must be \"auto\" or \"unified\""))?;
        }
        let _ = path;
        Ok(())
    }

    fn action_tasks_enqueue(&mut self, obj: &Map<String, Value>) -> Result<Value, ApiError> {
        check_keys(obj, &["paths", "params", "extras"])?;
        if self.edit.is_some() {
            return Err(ApiError::conflict("task_editing", "finish or cancel the snapshot edit before enqueuing"));
        }
        let mut params = self.current_task_params();
        if let Some(v) = obj.get("params") {
            params = self.parse_task_params(params, v)?;
        }
        // Freeze an encoder that was actually proven usable. The draft's
        // placeholder backend must never reach the worker as an implicit
        // hardware choice.
        if params.uses_video_encoder() {
            let video = params.template.video;
            let explicit = obj
                .get("params")
                .and_then(Value::as_object)
                .map(|m| m.contains_key("backend"))
                .unwrap_or(false);
            if explicit {
                let backend = backend_by_key(&params.backend_key)
                    .filter(|b| b.video == video)
                    .ok_or_else(|| ApiError::invalid_argument("backend does not belong to the template codec"))?;
                let ff = self.ensure_ffmpeg()?;
                let ok = match self.availability.get(backend.key).copied() {
                    Some(value) => value,
                    None => {
                        let probed = ffmpeg::probe_backend(&ff, backend);
                        self.availability.insert(backend.key, probed);
                        probed
                    }
                };
                if !ok {
                    self.log_event(format!("Encoder unavailable: {}", backend.key), "bad");
                    return Err(ApiError::conflict("backend_unavailable", "encoder could not be started"));
                }
                self.selected_backend = Some(backend.key);
                params.backend_key = backend.key.to_string();
            } else if let Some(key) = self
                .selected_backend
                .and_then(backend_by_key)
                .filter(|b| b.video == video)
                .map(|b| b.key)
            {
                params.backend_key = key.to_string();
            } else {
                let ff = self.ensure_ffmpeg()?;
                let mut pick: Option<&'static str> = None;
                for backend in backends_for(video) {
                    let ok = match self.availability.get(backend.key).copied() {
                        Some(value) => value,
                        None => {
                            let probed = ffmpeg::probe_backend(&ff, backend);
                            self.availability.insert(backend.key, probed);
                            probed
                        }
                    };
                    if ok {
                        pick = Some(backend.key);
                        break;
                    }
                }
                match pick {
                    Some(key) => {
                        self.selected_backend = Some(key);
                        params.backend_key = key.to_string();
                        self.log_event(format!("Encoder: {key}"), "accent");
                    }
                    None => {
                        let line = tf(self.language, "log_no_encoder_codec", &[("codec", video.display())]);
                        self.log_event(line, "bad");
                        return Err(ApiError::conflict("no_encoder", "no usable encoder is available for this video codec"));
                    }
                }
            }
        }
        let mut inputs: Vec<TaskInput> = Vec::new();
        let has_paths = obj.contains_key("paths");
        if has_paths {
            let paths = req_str_array(obj, "paths", 512)?;
            for raw in paths {
                let path = clean_path(&raw);
                if !Path::new(&path).is_file() {
                    return Err(ApiError::invalid_argument("path must be an existing file"));
                }
                if !naming::is_video_path(Path::new(&path)) {
                    return Err(ApiError::invalid_argument("unsupported video extension"));
                }
                if inputs.iter().any(|i| i.path.eq_ignore_ascii_case(&path)) {
                    continue;
                }
                let id = self.tasks.alloc_input_id();
                let mut extras = TaskExtras::default();
                let found = subtitles::discover_external(&path);
                if !found.is_empty() {
                    extras.subtitles = found;
                }
                if let Some(v) = obj.get("extras") {
                    let per = match v {
                        Value::Array(arr) => arr.get(inputs.len()).cloned(),
                        Value::Object(map) => map
                            .get(&path)
                            .or_else(|| map.get(&inputs.len().to_string()))
                            .cloned(),
                        _ => return Err(ApiError::invalid_argument("extras must be an array or object")),
                    };
                    if let Some(per) = per {
                        self.apply_extras_json(&path, &mut extras, &per)?;
                    }
                }
                inputs.push(TaskInput { id, path, extras });
            }
        } else {
            if obj.contains_key("extras") {
                return Err(ApiError::invalid_argument("extras requires explicit paths"));
            }
            for item in &self.queue {
                let extras = self.extras.get(&item.id).cloned().unwrap_or_default();
                inputs.push(TaskInput { id: item.id, path: item.path.clone(), extras });
            }
        }
        if inputs.is_empty() {
            return Err(ApiError::invalid_argument("no files to enqueue"));
        }
        if params.copies_video_stream() && inputs.iter().any(|i| i.extras.trim.is_some()) {
            return Err(ApiError::invalid_argument("copy_video_stream cannot be combined with a trimmed file; turn it off to re-encode"));
        }
        let Some(task_id) = self.tasks.enqueue(params, inputs) else {
            return Err(ApiError::invalid_argument("no files to enqueue"));
        };
        if !has_paths {
            self.queue.clear();
            self.extras.clear();
        }
        let task = self.tasks.get(task_id).cloned().expect("just enqueued");
        let json_task = self.task_json(&task);
        self.push_event(json!({
            "type": "task_enqueued",
            "task_id": task_id,
            "kind": task.kind().key(),
            "files": task.inputs.len(),
        }));
        self.log_event(tf(self.language, "log_task_enqueued", &[("name", &task.inputs[0].path), ("n", &task.inputs.len().to_string())]), "accent");
        Ok(json!({"task": json_task}))
    }

    fn action_tasks_set_checked(&mut self, obj: &Map<String, Value>) -> Result<Value, ApiError> {
        check_keys(obj, &["ids", "checked"])?;
        if self.task_locked() {
            return Err(ApiError::conflict("task_locked", "tasks are locked while a run is active"));
        }
        let ids = req_u64_array(obj, "ids")?;
        let checked = req_bool(obj, "checked")?;
        for id in &ids {
            if self.tasks.get(*id).is_none() {
                return Err(ApiError::invalid_argument("unknown task id"));
            }
        }
        for id in &ids {
            self.tasks.set_checked(*id, checked);
        }
        self.push_event(json!({"type": "tasks_selection_changed", "ids": ids, "checked": checked}));
        Ok(json!({"checked": ids, "checked_count": self.tasks.checked_count()}))
    }

    fn action_tasks_select_all(&mut self, obj: &Map<String, Value>) -> Result<Value, ApiError> {
        check_keys(obj, &["checked"])?;
        if self.task_locked() {
            return Err(ApiError::conflict("task_locked", "tasks are locked while a run is active"));
        }
        let checked = req_bool(obj, "checked")?;
        let ids: Vec<u64> = self.tasks.tasks().iter().map(|t| t.id).collect();
        for id in &ids {
            self.tasks.set_checked(*id, checked);
        }
        self.push_event(json!({"type": "tasks_selection_changed", "ids": ids, "checked": checked}));
        Ok(json!({"checked": checked, "checked_count": self.tasks.checked_count()}))
    }

    fn action_tasks_move(&mut self, obj: &Map<String, Value>) -> Result<Value, ApiError> {
        check_keys(obj, &["id", "to"])?;
        if self.task_locked() {
            return Err(ApiError::conflict("task_locked", "tasks are locked while a run is active"));
        }
        let id = req_u64(obj, "id")?;
        let to = req_u64(obj, "to")? as usize;
        if !self.tasks.move_task(id, to) {
            return Err(ApiError::invalid_argument("unknown task or no-op position"));
        }
        self.push_event(json!({"type": "task_reordered", "id": id, "to": to}));
        Ok(json!({"order": self.tasks.tasks().iter().map(|t| t.id).collect::<Vec<_>>()}))
    }

    fn action_tasks_reorder(&mut self, obj: &Map<String, Value>) -> Result<Value, ApiError> {
        check_keys(obj, &["ids"])?;
        if self.task_locked() {
            return Err(ApiError::conflict("task_locked", "tasks are locked while a run is active"));
        }
        let ids = req_u64_array(obj, "ids")?;
        let mut current: Vec<u64> = self.tasks.tasks().iter().map(|t| t.id).collect();
        let mut sorted = ids.clone();
        sorted.sort_unstable();
        current.sort_unstable();
        if sorted != current {
            return Err(ApiError::invalid_argument("ids must be a permutation of all task ids"));
        }
        for (target, id) in ids.iter().enumerate() {
            if let Some(from) = self.tasks.index_of(*id) {
                if from != target {
                    self.tasks.move_task(*id, target);
                }
            }
        }
        self.push_event(json!({"type": "task_reordered", "order": ids}));
        Ok(json!({"order": self.tasks.tasks().iter().map(|t| t.id).collect::<Vec<_>>()}))
    }

    fn action_tasks_remove(&mut self, obj: &Map<String, Value>) -> Result<Value, ApiError> {
        check_keys(obj, &["ids"])?;
        if self.task_locked() {
            return Err(ApiError::conflict("task_locked", "tasks are locked while a run is active"));
        }
        let ids = req_u64_array(obj, "ids")?;
        let mut removed = Vec::new();
        for id in ids {
            if self.edit.as_ref().map(|e| e.task_id) == Some(id) {
                return Err(ApiError::conflict("task_locked", "finish or cancel the snapshot edit first"));
            }
            if self.tasks.remove(id).is_some() {
                removed.push(id);
            }
        }
        self.push_event(json!({"type": "tasks_removed", "ids": removed}));
        Ok(json!({"removed": removed, "remaining": self.tasks.len()}))
    }

    fn action_tasks_clear(&mut self, obj: &Map<String, Value>) -> Result<Value, ApiError> {
        check_keys(obj, &[])?;
        if self.task_locked() || self.edit.is_some() {
            return Err(ApiError::conflict("task_locked", "tasks are locked while a run is active"));
        }
        let removed = self.tasks.clear();
        let ids: Vec<u64> = removed.iter().map(|t| t.id).collect();
        self.push_event(json!({"type": "tasks_removed", "ids": ids}));
        Ok(json!({"removed": ids}))
    }

    fn action_tasks_begin_edit(&mut self, obj: &Map<String, Value>) -> Result<Value, ApiError> {
        check_keys(obj, &["id"])?;
        if self.task_locked() {
            return Err(ApiError::conflict("task_locked", "tasks are locked while a run is active"));
        }
        if self.edit.is_some() {
            return Err(ApiError::conflict("edit_active", "finish or cancel the current snapshot edit first"));
        }
        let id = req_u64(obj, "id")?;
        let task = self
            .tasks
            .get(id)
            .cloned()
            .ok_or_else(|| ApiError::invalid_argument("unknown task id"))?;
        let stash = self.make_stash();
        self.queue = task
            .inputs
            .iter()
            .map(|i| QueueItem { id: i.id, path: i.path.clone(), planned: None, planned_sidecar: None })
            .collect();
        self.extras = task.inputs.iter().map(|i| (i.id, i.extras.clone())).collect();
        self.apply_task_params(&task.params);
        self.edit = Some(SessionEdit { task_id: id, original: task.clone(), stash });
        self.refresh_planned();
        self.push_event(json!({"type": "task_edit_started", "task_id": id}));
        Ok(json!({"task": self.task_json(&task), "editing": true}))
    }

    fn action_tasks_update_snapshot(&mut self, obj: &Map<String, Value>) -> Result<Value, ApiError> {
        check_keys(obj, &["id"])?;
        let requested = match obj.get("id") {
            Some(v) => Some(v.as_u64().ok_or_else(|| ApiError::invalid_argument("id must be a non-negative integer"))?),
            None => None,
        };
        let Some(edit) = &self.edit else {
            return Err(ApiError::conflict("not_editing", "no task snapshot is being edited"));
        };
        let id = edit.task_id;
        if let Some(req) = requested {
            if req != id {
                return Err(ApiError::conflict("not_editing", "a different task snapshot is being edited"));
            }
        }
        if self.queue.is_empty() {
            return Err(ApiError::invalid_argument("task must keep at least one input file"));
        }
        let params = self.current_task_params();
        let inputs: Vec<TaskInput> = self
            .queue
            .iter()
            .map(|item| TaskInput {
                id: item.id,
                path: item.path.clone(),
                extras: self.extras.get(&item.id).cloned().unwrap_or_default(),
            })
            .collect();
        if params.copies_video_stream() && inputs.iter().any(|i| i.extras.trim.is_some()) {
            return Err(ApiError::invalid_argument("copy_video_stream cannot be combined with a trimmed file; turn it off to re-encode"));
        }
        let was_partial = self.tasks.get(id).map(|t| t.state.is_interrupted()).unwrap_or(false);
        if !self.tasks.update_snapshot(id, params, inputs) {
            return Err(ApiError::invalid_argument("unknown task id"));
        }
        let stash = self.edit.take().expect("editing checked").stash;
        let _ = &self.edit;
        self.restore_stash(stash);
        self.refresh_planned();
        let task = self.tasks.get(id).cloned();
        self.push_event(json!({"type": "task_snapshot_updated", "task_id": id, "restarted": was_partial}));
        Ok(json!({"task": task.as_ref().map(|t| self.task_json(t)), "restarted": was_partial}))
    }

    fn action_tasks_cancel_edit(&mut self, obj: &Map<String, Value>) -> Result<Value, ApiError> {
        check_keys(obj, &[])?;
        let Some(edit) = self.edit.take() else {
            return Err(ApiError::conflict("not_editing", "no task snapshot is being edited"));
        };
        self.restore_stash(edit.stash);
        self.refresh_planned();
        self.push_event(json!({"type": "task_edit_cancelled", "task_id": edit.task_id}));
        Ok(json!({"cancelled": edit.task_id}))
    }

    fn action_tasks_get(&self, obj: &Map<String, Value>) -> Result<Value, ApiError> {
        check_keys(obj, &["id"])?;
        let id = req_u64(obj, "id")?;
        let task = self.tasks.get(id).ok_or_else(|| ApiError::invalid_argument("unknown task id"))?;
        Ok(json!({"task": self.task_json(task)}))
    }

    fn prepare_error_report(&self, err: &PrepareError) -> (FailureReason, String) {
        match err {
            PrepareError::Empty => (FailureReason::InvalidCombination, "task has no input files".to_string()),
            PrepareError::MissingSources(paths) => (
                FailureReason::SourceMissing,
                format!("source file is missing or was moved:\n{}", paths.join("\n")),
            ),
            PrepareError::OutputDir(dir) => (
                FailureReason::OutputUnwritable,
                format!("cannot create or open output directory: {dir}"),
            ),
            PrepareError::EncoderUnavailable { codec, key } => (
                FailureReason::EncoderUnavailable,
                format!("no usable encoder for {codec} (selected backend: {key})"),
            ),
            PrepareError::TrimInRemux(file) => (
                FailureReason::InvalidCombination,
                format!("remux only works on whole files; cannot trim: {file}"),
            ),
            PrepareError::TrimInVideoCopy(file) => (
                FailureReason::InvalidCombination,
                format!("copy video stream only cannot trim compressed video: {file}. Turn it off to re-encode."),
            ),
            PrepareError::SubtitleUnsupported { file, subtitle, target } => (
                FailureReason::SubtitleUnsupported,
                format!("subtitle is not supported by the target container: {file} / {subtitle} -> {target}"),
            ),
            PrepareError::BurnNeedsVideoReencode(file) => (
                FailureReason::InvalidCombination,
                format!("burning subtitles into the picture requires video re-encoding; audio-only, remux-only and the copy-video-stream fast path cannot burn subtitles: {file}"),
            ),
            PrepareError::BurnNeedsSingleSubtitle(file) => (
                FailureReason::InvalidCombination,
                format!("burning subtitles requires exactly one selected external subtitle file: {file}"),
            ),
            PrepareError::BurnSubtitleUnsupported { file, subtitle } => (
                FailureReason::SubtitleUnsupported,
                format!("subtitle format cannot be burned into the picture: {file} / {subtitle}"),
            ),
            PrepareError::MergeNeedsTwoSegments => (
                FailureReason::InvalidCombination,
                "a merge needs at least two clips in playback order".to_string(),
            ),
            PrepareError::MergeSoftSubtitlesUnsupported { file } => (
                FailureReason::SubtitleUnsupported,
                format!("soft subtitle tracks cannot be included in a merge: {file}. Burn them into the picture or remove them before merging."),
            ),
        }
    }

    /// Final outcome counts across every input of a sealed task, including
    /// files already published or failed before an interruption. Completed
    /// records are newest-first, so the first record per input wins.
    fn task_outcome_counts(&self, task: &Task) -> (usize, usize) {
        let mut seen = HashSet::new();
        let (mut done, mut failed) = (0usize, 0usize);
        for item in &self.completed {
            if item.task_id != Some(task.id)
                || !task.inputs.iter().any(|input| input.id == item.id)
                || !seen.insert(item.id)
            {
                continue;
            }
            if item.failed {
                failed += 1;
            } else {
                done += 1;
            }
        }
        // Merge joins all segments into one deliverable; only one result is
        // reported even if an implementation emitted a terminal item per input.
        if task.params.merge_sequence {
            return if failed > 0 { (0, 1) } else if done > 0 { (1, 0) } else { (0, 0) };
        }
        (done, failed)
    }

    /// Prepare and spawn the next checked runnable task.
    fn dispatch_next_task(&mut self) -> DispatchOutcome {
        if self.lifecycle != Lifecycle::Running || self.active.is_some() {
            return DispatchOutcome::Exhausted;
        }
        loop {
            let Some(task_id) = self.tasks.next_runnable().map(|t| t.id) else {
                return DispatchOutcome::Exhausted;
            };
            let Some(task) = self.tasks.get(task_id).cloned() else { return DispatchOutcome::Exhausted };
            let pending: Vec<TaskInput> = self.tasks.pending_inputs(task_id).into_iter().cloned().collect();
            if pending.is_empty() {
                if task.state.is_interrupted() {
                    // A Stop landed after every input had already settled.
                    // Keep the slot and record the final outcome, never drop it.
                    let (done, failed) = self.task_outcome_counts(&task);
                    self.tasks.mark_completed(task_id, done, failed);
                    self.push_event(json!({
                        "type": "task_finished",
                        "task_id": task_id,
                        "done": done,
                        "failed": failed,
                    }));
                } else {
                    self.tasks.remove(task_id);
                }
                continue;
            }
            let run_task = Task {
                id: task.id,
                params: task.params.clone(),
                inputs: pending.clone(),
                checked: task.checked,
                state: TaskState::Queued,
            };
            let batch_id = self.next_batch_id;
            self.next_batch_id += 1;
            let ff = self.ffmpeg.clone().unwrap_or_default();
            match prepare_batch(
                batch_id,
                &ff,
                &run_task,
                self.concurrency.clamp(1, 16) as usize,
                self.verify_output_integrity,
            ) {
                Ok(prepared) => {
                    let total = prepared.total();
                    let item_ids = prepared.item_ids.clone();
                    let job = prepared.job;
                    let template = job.template;
                    let backend_key = backend_by_key(job.backend_key.as_str())
                        .map(|b| b.key)
                        .unwrap_or_else(|| first_backend_for(template.video).key);
                    let output_dir = job.output_dir.clone();
                    let output_content = job.output_content;
                    let audio_format = job.audio_format;
                    let remux_only = job.remux_only;
                    let loudness = job.loudness;
                    let copy_video_stream = job.copy_video_stream;
                    let finals = job.finals.clone();
                    let sources = job.sources.clone();
                    let (control, rx) = crate::worker::spawn_batch(job);
                    let items: Vec<BatchItemView> = item_ids
                        .iter()
                        .map(|id| BatchItemView {
                            id: *id,
                            state: "pending",
                            pct: None,
                            eta: None,
                            final_path: None,
                            sidecar_path: None,
                            detail: None,
                            error: None,
                        })
                        .collect();
                    let preexisting_files: HashSet<String> = fs::read_dir(&output_dir)
                        .map(|entries| {
                            entries
                                .flatten()
                                .filter(|entry| entry.path().is_file())
                                .map(|entry| entry.file_name().to_string_lossy().to_lowercase())
                                .collect()
                        })
                        .unwrap_or_default();
                    let source_paths: HashMap<u64, String> = pending.iter().map(|i| (i.id, i.path.clone())).collect();
                    let tasks_total = self.run_tasks_finished
                        + self.tasks.tasks().iter().filter(|t| t.checked && !self.tasks.pending_inputs(t.id).is_empty()).count() as u64;
                    self.tasks.set_state(task_id, TaskState::Running);
                    self.active = Some(ActiveBatch {
                        batch_id,
                        task_id: Some(task_id),
                        control: Some(control),
                        rx: Some(rx),
                        item_ids: item_ids.clone(),
                        items,
                        state: "running",
                        stopping: false,
                        total,
                        finished: 0,
                        succeeded: 0,
                        failed: 0,
                        template,
                        backend_key,
                        output_dir,
                        output_content,
                        audio_format,
                        remux_only,
                        loudness,
                        copy_video_stream,
                        extras_by_id: HashMap::new(),
                        finals: finals.clone(),
                        sidecars: vec![None; total],
                        preexisting_files,
                        source_paths,
                    });
                    self.push_event(json!({
                        "type": "task_started",
                        "run_id": self.run_id,
                        "task_id": task_id,
                        "task_ordinal": self.run_tasks_finished + 1,
                        "tasks_total": tasks_total,
                        "batch_id": batch_id,
                        "kind": task.kind().key(),
                        "total": total,
                        "finals": finals,
                        "copy_video_stream": copy_video_stream,
                    }));
                    let line = if copy_video_stream {
                        tf(self.language, "log_start_copy_video", &[
                            ("total", &total.to_string()),
                            ("n", &self.concurrency.clamp(1, 16).to_string()),
                            ("container", template.container.display()),
                            ("audio", audio_format.display()),
                        ])
                    } else {
                        let target_label = template.label();
                        tf(self.language, "log_start", &[
                            ("total", &total.to_string()),
                            ("n", &self.concurrency.clamp(1, 16).to_string()),
                            ("label", &backend_by_key(backend_key).map(|b| b.label).unwrap_or("?")),
                            ("target", &target_label),
                            ("quality", tr(self.language, task.params.quality.label_key())),
                            ("resolution", tr(self.language, task.params.resolution.label_key())),
                        ])
                    };
                    self.log_event(line, "accent");
                    for (src, dst) in sources.iter().zip(finals.iter()) {
                        let line = tf(self.language, "log_output_planned", &[("src", src), ("dst", dst)]);
                        self.log_event(line, "normal");
                    }
                    return DispatchOutcome::Batch(batch_id);
                }
                Err(err) => {
                    let (reason, raw) = self.prepare_error_report(&err);
                    let error = failure_json(self.language, reason, &raw);
                    self.run_tasks_finished += 1;
                    for input in &task.inputs {
                        self.completed.insert(
                            0,
                            CompletedItem {
                                id: input.id,
                                task_id: Some(task_id),
                                path: input.path.clone(),
                                failed: true,
                                final_path: None,
                                sidecar_path: None,
                                detail: Some(raw.clone()),
                                error: Some(error.clone()),
                            },
                        );
                    }
                    let failed_inputs = task.inputs.len();
                    self.tasks.mark_completed(task_id, 0, failed_inputs);
                    self.push_event(json!({
                        "type": "task_failed",
                        "task_id": task_id,
                        "error": error,
                    }));
                    self.log_event(tf(self.language, "log_task_preflight_failed", &[("name", &task.inputs[0].path), ("err", &raw)]), "bad");
                    return if self.lifecycle == Lifecycle::Running {
                        match self.dispatch_next_task() {
                            DispatchOutcome::Batch(id) => DispatchOutcome::Batch(id),
                            // This call attempted a task and it failed, even if
                            // there is nothing left after it.
                            DispatchOutcome::Exhausted | DispatchOutcome::PreflightFailed => DispatchOutcome::PreflightFailed,
                        }
                    } else {
                        DispatchOutcome::PreflightFailed
                    };
                }
            }
        }
    }

    fn action_start_tasks(&mut self, obj: &Map<String, Value>) -> Result<Value, ApiError> {
        check_keys(obj, &["task_ids"])?;
        if self.busy() {
            return Err(ApiError::conflict("batch_busy", "a batch is currently active"));
        }
        if self.edit.is_some() {
            return Err(ApiError::conflict("task_editing", "finish or cancel the snapshot edit before starting"));
        }
        if obj.get("task_ids").is_some() {
            let ids = req_u64_array(obj, "task_ids")?;
            let all: Vec<u64> = self.tasks.tasks().iter().map(|t| t.id).collect();
            for id in &ids {
                if !all.contains(id) {
                    return Err(ApiError::invalid_argument("unknown task id"));
                }
            }
            for id in all {
                self.tasks.set_checked(id, ids.contains(&id));
            }
        }
        if !self.tasks.has_checked_runnable() {
            return Err(ApiError::conflict("no_tasks_checked", "no checked tasks to run"));
        }
        self.ensure_ffmpeg()?;
        self.begin_run();
        self.lifecycle = Lifecycle::Running;
        self.push_event(json!({"type": "run_started", "run_id": self.run_id}));
        let (batch_id, attempted) = match self.dispatch_next_task() {
            DispatchOutcome::Batch(id) => (Some(id), true),
            DispatchOutcome::Exhausted => (None, false),
            DispatchOutcome::PreflightFailed => (None, true),
        };
        if batch_id.is_none() {
            self.lifecycle = Lifecycle::Stopped;
            // Exactly one terminal event per run. A preflight failure still
            // counts as attempted so consumers report exit 1, not "nothing".
            self.push_event(json!({"type": "run_finished", "run_id": self.run_id, "started": attempted, "stopped": false}));
        }
        Ok(json!({
            "run_id": self.run_id,
            "lifecycle": self.lifecycle.key(),
            "batch_id": batch_id,
            "active_task_id": self.active.as_ref().and_then(|a| a.task_id),
            "tasks": self.tasks.tasks().iter().map(|t| self.task_json(t)).collect::<Vec<_>>(),
        }))
    }

    pub fn apply_json(&mut self, value: Value) -> Result<(Value, ActionEffect), ApiError> {
        match self.apply_json_inner(value) {
            Ok(ok) => Ok(ok),
            Err(mut err) => {
                err.message = redact_token(&err.message, &self.token);
                for (_, extra) in err.extra.iter_mut() {
                    redact_json(extra, &self.token);
                }
                Err(err)
            }
        }
    }

    fn apply_json_inner(&mut self, value: Value) -> Result<(Value, ActionEffect), ApiError> {
        let obj = value
            .as_object()
            .ok_or_else(|| ApiError::new(400, "invalid_json", "request body must be a JSON object"))?;
        let action = obj
            .get("action")
            .and_then(|v| v.as_str())
            .ok_or_else(|| ApiError::invalid_argument("action must be a string"))?;
        let effect = ActionEffect::None;
        let result = match action {
            "select_template" => {
                check_keys(obj, &["template"])?;
                let id = req_str(obj, "template")?;
                let template = template_by_id(id).ok_or_else(|| ApiError::invalid_argument("unknown template"))?;
                let family_changed = template.video != self.template.video;
                self.template = template;
                if family_changed {
                    self.selected_backend = None;
                }
                // Target-size mode exists only for lossy video re-encoding;
                // switching to ProRes drops it exactly like the GUI does.
                let mut probe = self.current_task_params();
                probe.target_size_mib = self.target_size_mb.map(|m| m as u64);
                if probe.normalized().targets_size().is_none() {
                    self.target_size_mb = None;
                }
                self.refresh_planned();
                self.persist();
                self.log_event(format!("Template: {}", template.id), "accent");
                json!({"template": template.id, "backend": self.selected_backend})
            }
            "select_backend" => self.action_select_backend(obj)?,
            "select_backend_auto" => {
                check_keys(obj, &[])?;
                self.selected_backend = None;
                json!({"backend": "auto"})
            }
            "set_custom_name" => {
                check_keys(obj, &["name"])?;
                self.custom_name = req_str(obj, "name")?.to_string();
                self.log_event(format!("Custom name: {}", self.custom_name), "normal");
                json!({"custom_name": self.custom_name})
            }
            "set_merge_sequence" => {
                check_keys(obj, &["enabled"])?;
                let enabled = req_bool(obj, "enabled")?;
                self.merge_sequence = enabled;
                self.refresh_planned();
                json!({"merge_sequence": enabled})
            }
            "set_subtitle_style" => {
                check_keys(obj, &["id", "style"])?;
                let id = req_u64(obj, "id")?;
                self.require_pending_id(id)?;
                let style = crate::subtitle_style::SubtitleStyle::from_key(req_str(obj, "style")?)
                    .ok_or_else(|| ApiError::invalid_argument("style must be auto or unified"))?;
                self.extras.entry(id).or_default().subtitle_style = style;
                json!({"id": id, "subtitle_style": style.key()})
            }
            "redetect_encoders" => self.action_redetect(obj)?,
            "start" => {
                if self.task_mode || !self.tasks.is_empty() {
                    self.action_start_tasks(obj)?
                } else {
                    self.action_start(obj)?
                }
            }
            "tasks.enqueue" => {
                self.task_mode = true;
                self.action_tasks_enqueue(obj)?
            }
            "tasks.set_checked" | "tasks.select" => {
                self.task_mode = true;
                self.action_tasks_set_checked(obj)?
            }
            "tasks.select_all" => {
                self.task_mode = true;
                self.action_tasks_select_all(obj)?
            }
            "tasks.move" => {
                self.task_mode = true;
                self.action_tasks_move(obj)?
            }
            "tasks.reorder" => {
                self.task_mode = true;
                self.action_tasks_reorder(obj)?
            }
            "tasks.remove" => {
                self.task_mode = true;
                self.action_tasks_remove(obj)?
            }
            "tasks.clear" => {
                self.task_mode = true;
                self.action_tasks_clear(obj)?
            }
            "tasks.begin_edit" => {
                self.task_mode = true;
                self.action_tasks_begin_edit(obj)?
            }
            "tasks.update_snapshot" => {
                self.task_mode = true;
                self.action_tasks_update_snapshot(obj)?
            }
            "tasks.cancel_edit" => {
                self.task_mode = true;
                self.action_tasks_cancel_edit(obj)?
            }
            "tasks.get" => self.action_tasks_get(obj)?,
            "pause" => self.action_pause(obj)?,
            "resume" => self.action_resume(obj)?,
            "stop" => self.action_stop(obj)?,
            "set_quality" => {
                check_keys(obj, &["quality"])?;
                let quality = Quality::from_key(req_str(obj, "quality")?).ok_or_else(|| ApiError::invalid_argument("unknown quality"))?;
                self.quality = quality;
                self.target_size_mb = None;
                self.persist();
                self.log_event(format!("Quality: {}", quality.key()), "normal");
                json!({"quality": quality.key()})
            }
            "set_prores_profile" => {
                check_keys(obj, &["profile"])?;
                let profile = ProResProfile::from_key(req_str(obj, "profile")?)
                    .ok_or_else(|| ApiError::invalid_argument("unknown ProRes profile"))?;
                self.prores_profile = profile;
                self.persist();
                self.log_event(format!("ProRes profile: {}", profile.key()), "normal");
                json!({"prores_profile": profile.key()})
            }
            "set_resolution" => {
                check_keys(obj, &["resolution"])?;
                let resolution = Resolution::from_key(req_str(obj, "resolution")?)
                    .ok_or_else(|| ApiError::invalid_argument("unknown resolution"))?;
                self.resolution = resolution;
                self.persist();
                self.log_event(format!("Resolution: {}", resolution.key()), "normal");
                json!({"resolution": resolution.key()})
            }
            "set_file_name_mode" => {
                check_keys(obj, &["mode"])?;
                let mode = FileNameMode::from_key(req_str(obj, "mode")?).ok_or_else(|| ApiError::invalid_argument("unknown file name mode"))?;
                self.file_name_mode = mode;
                let forced = self.enforce_file_name_policy();
                self.refresh_planned();
                self.persist();
                self.log_event(format!("File name mode: {}", self.file_name_mode.key()), "normal");
                json!({"file_name_mode": self.file_name_mode.key(), "forced": forced})
            }
            "set_concurrency" => {
                check_keys(obj, &["value"])?;
                let value = obj
                    .get("value")
                    .and_then(|v| v.as_i64())
                    .ok_or_else(|| ApiError::invalid_argument("value must be an integer"))?;
                if !(1..=16).contains(&value) {
                    return Err(ApiError::invalid_argument("concurrency must be in 1..=16"));
                }
                self.concurrency = value;
                self.persist();
                self.log_event(format!("Concurrency: {value}"), "normal");
                json!({"concurrency": value})
            }
            "set_output_dir" => {
                check_keys(obj, &["path"])?;
                let raw = req_str(obj, "path")?.trim().to_string();
                if raw.is_empty() {
                    return Err(ApiError::invalid_argument("path is required"));
                }
                let candidate = PathBuf::from(&raw);
                if !candidate.is_absolute() {
                    return Err(ApiError::invalid_argument("output_dir must be an absolute path"));
                }
                if candidate.components().any(|c| matches!(c, Component::ParentDir)) {
                    return Err(ApiError::invalid_argument("output_dir must not contain '..'"));
                }
                // Verify the nearest existing ancestor is already inside the root
                // before creating any directories.
                let mut ancestor = candidate.clone();
                while !ancestor.exists() {
                    match ancestor.parent() {
                        Some(parent) if parent != ancestor => ancestor = parent.to_path_buf(),
                        _ => break,
                    }
                }
                let ancestor_canon = fs::canonicalize(&ancestor)
                    .map_err(|_| ApiError::invalid_argument("output_dir cannot be resolved"))?;
                if let crate::engine::OutputPolicy::Under(root) = &self.output_policy {
                    if !ancestor_canon.starts_with(root) {
                        return Err(ApiError::invalid_argument("output_dir must be inside the test output root"));
                    }
                }
                fs::create_dir_all(&candidate).map_err(|_| ApiError::invalid_argument("output_dir cannot be created"))?;
                let canon = fs::canonicalize(&candidate).map_err(|_| ApiError::invalid_argument("output_dir cannot be resolved"))?;
                if !self.output_dir_allowed(&canon) {
                    return Err(ApiError::invalid_argument("output_dir must be inside the test output root"));
                }
                self.output_dir = display_path(&canon);
                self.enforce_file_name_policy();
                self.refresh_planned();
                self.persist();
                self.log_event(format!("Output folder: {}", self.output_dir), "normal");
                json!({"output_dir": self.output_dir})
            }
            "set_language" => {
                check_keys(obj, &["language"])?;
                let lang = Lang::from_key(req_str(obj, "language")?).ok_or_else(|| ApiError::invalid_argument("unknown language"))?;
                self.language = lang;
                self.persist();
                self.log_event(format!("Language: {}", lang.key()), "normal");
                json!({"language": lang.key()})
            }
            "set_theme" => {
                check_keys(obj, &["theme"])?;
                let theme = ThemeKind::from_key(req_str(obj, "theme")?).ok_or_else(|| ApiError::invalid_argument("unknown theme"))?;
                self.theme = theme;
                self.persist();
                self.log_event(format!("Theme: {}", theme.key()), "normal");
                json!({"theme": theme.key()})
            }
            "clear_log" => {
                check_keys(obj, &[])?;
                let cleared = self.events.clear_logs();
                json!({"cleared": cleared})
            }
            "set_output_content" => {
                check_keys(obj, &["content"])?;
                let content = OutputContent::from_key(req_str(obj, "content")?)
                    .ok_or_else(|| ApiError::invalid_argument("unknown output content"))?;
                self.output_content = content;
                if !matches!(content, OutputContent::FullVideo | OutputContent::VideoOnly) {
                    self.target_size_mb = None;
                }
                if content != OutputContent::FullVideo {
                    self.remux_only = false;
                }
                self.refresh_planned();
                self.persist();
                self.log_event(format!("Output content: {}", content.key()), "accent");
                json!({"output_content": content.key(), "remux_only": self.remux_only})
            }
            "set_audio_format" => {
                check_keys(obj, &["format"])?;
                let format = AudioFormat::from_key(req_str(obj, "format")?).ok_or_else(|| ApiError::invalid_argument("unknown audio format"))?;
                self.audio_format = format;
                self.refresh_planned();
                self.persist();
                self.log_event(format!("Audio format: {}", format.display()), "normal");
                json!({"audio_format": format.key()})
            }
            "set_remux_only" => {
                check_keys(obj, &["enabled"])?;
                let enabled = req_bool(obj, "enabled")?;
                if enabled {
                    if self.queue.iter().any(|q| self.extras.get(&q.id).and_then(|e| e.trim).is_some()) {
                        return Err(ApiError::conflict("remux_blocked", "Remux only cannot be combined with a trimmed file"));
                    }
                    self.output_content = OutputContent::FullVideo;
                    self.loudness = false;
                    self.remux_only = true;
                    self.target_size_mb = None;
                    let line = tf(self.language, "log_remux_on", &[]);
                    self.log_event(line, "accent");
                } else {
                    self.remux_only = false;
                    let line = tf(self.language, "log_remux_off", &[]);
                    self.log_event(line, "normal");
                }
                self.refresh_planned();
                self.persist();
                json!({
                    "remux_only": self.remux_only,
                    "output_content": self.output_content.key(),
                    "loudness": self.loudness,
                })
            }
            "set_copy_video_stream" => {
                check_keys(obj, &["enabled"])?;
                let enabled = req_bool(obj, "enabled")?;
                if enabled
                    && self.output_content == OutputContent::Separate
                    && self.queue.iter().any(|q| self.extras.get(&q.id).and_then(|e| e.trim).is_some())
                {
                    return Err(ApiError::conflict("copy_video_blocked", "Copy video stream only cannot be combined with a trimmed file; turn it off to re-encode"));
                }
                if self.copy_video_stream != enabled {
                    self.copy_video_stream = enabled;
                    let key = if enabled { "log_copy_video_on" } else { "log_copy_video_off" };
                    let line = tr(self.language, key).to_string();
                    self.log_event(line, if enabled { "accent" } else { "normal" });
                }
                // Recipe-only switch: latched into the next task snapshot or
                // flat start, never persisted and never retroactive to a run.
                self.refresh_planned();
                self.persist();
                json!({
                    "copy_video_stream": self.copy_video_stream,
                    "video_stream_copied": self.output_content == OutputContent::Separate && self.copy_video_stream,
                    "video_encoding_active": !(self.output_content == OutputContent::Separate && self.copy_video_stream) && !self.remux_only && self.output_content != OutputContent::AudioOnly,
                })
            }
            "set_target_size" => {
                check_keys(obj, &["size_mib"])?;
                let value = obj
                    .get("size_mib")
                    .ok_or_else(|| ApiError::invalid_argument("size_mib is required (positive integer or null)"))?;
                if value.is_null() {
                    self.target_size_mb = None;
                    self.persist();
                    json!({"target_size_mib": null, "target_mode": false})
                } else {
                    let mib = value
                        .as_u64()
                        .filter(|m| crate::target_size::is_valid_target_mib(*m))
                        .ok_or_else(|| {
                            ApiError::invalid_argument(format!(
                                "size_mib must be an integer from {} to {} or null",
                                crate::target_size::MIN_TARGET_MIB,
                                crate::target_size::MAX_TARGET_MIB
                            ))
                        })?;
                    let mut probe = self.current_task_params();
                    probe.target_size_mib = Some(mib);
                    if !probe.normalized().targets_size().is_some() {
                        return Err(ApiError::conflict(
                            "target_size_unsupported",
                            "target-size mode only applies to full-video or video-only lossy video re-encoding (not remux, audio-only, Separate or ProRes)",
                        ));
                    }
                    let entered = self.target_size_mb.is_none();
                    self.target_size_mb = Some(mib as u32);
                    self.persist();
                    if entered {
                        let line = tf(self.language, "target_size_on_log", &[("size", &mib.to_string())]);
                        self.log_event(line, "accent");
                    }
                    json!({"target_size_mib": mib, "target_mode": true})
                }
            }
            "set_loudness" => {
                check_keys(obj, &["enabled"])?;
                let enabled = req_bool(obj, "enabled")?;
                if enabled && self.remux_only {
                    return Err(ApiError::conflict("loudness_blocked", "Loudness levelling cannot be combined with remux only"));
                }
                if self.loudness != enabled {
                    self.loudness = enabled;
                    let key = if enabled { "log_loudness_on" } else { "log_loudness_off" };
                    let line = tf(self.language, key, &[("filter", p0::LOUDNORM_FILTER)]);
                    self.log_event(line, if enabled { "accent" } else { "normal" });
                }
                self.persist();
                json!({"loudness": self.loudness})
            }
            "add_files" => {
                if self.draft_locked() {
                    return Err(ApiError::conflict("batch_busy", "a batch is currently active"));
                }
                check_keys(obj, &["paths"])?;
                let paths = req_str_array(obj, "paths", 512)?;
                let mut added: Vec<Value> = Vec::new();
                let mut skipped: Vec<Value> = Vec::new();
                for raw in paths {
                    let path = clean_path(&raw);
                    let p = Path::new(&path);
                    let shown = if path.is_empty() { raw.clone() } else { path.clone() };
                    if path.is_empty() || !p.is_file() {
                        skipped.push(json!({"path": shown, "reason": "not_a_file"}));
                        continue;
                    }
                    if !naming::is_video_path(p) {
                        skipped.push(json!({"path": shown, "reason": "unsupported_extension"}));
                        continue;
                    }
                    let key = path.to_lowercase();
                    if self.queue.iter().any(|q| q.path.to_lowercase() == key) {
                        skipped.push(json!({"path": shown, "reason": "duplicate_pending"}));
                        continue;
                    }
                    let id = self.next_item_id;
                    self.next_item_id += 1;
                    let found = subtitles::discover_external(&path);
                    if !found.is_empty() {
                        self.extras.entry(id).or_default().subtitles = found.clone();
                    }
                    self.queue.push(QueueItem { id, path: path.clone(), planned: None, planned_sidecar: None });
                    added.push(json!({"id": id, "path": path, "subtitles": found}));
                }
                self.refresh_planned();
                if !added.is_empty() {
                    let line = tf(self.language, "log_added_files", &[("n", &added.len().to_string())]);
                    self.log_event(line, "normal");
                }
                json!({"added": added, "skipped": skipped})
            }
            "remove_pending" => {
                if self.draft_locked() {
                    return Err(ApiError::conflict("batch_busy", "a batch is currently active"));
                }
                check_keys(obj, &["ids"])?;
                let ids = req_u64_array(obj, "ids")?;
                let mut removed = 0usize;
                for id in ids {
                    if let Some(pos) = self.queue.iter().position(|q| q.id == id) {
                        self.queue.remove(pos);
                        self.extras.remove(&id);
                        removed += 1;
                    }
                }
                self.refresh_planned();
                if removed > 0 {
                    let line = tf(self.language, "log_removed", &[("n", &removed.to_string())]);
                    self.log_event(line, "normal");
                }
                json!({"removed": removed})
            }
            "clear_queue" => {
                if self.draft_locked() {
                    return Err(ApiError::conflict("batch_busy", "a batch is currently active"));
                }
                check_keys(obj, &[])?;
                let cleared = self.queue.len();
                let ids: Vec<u64> = self.queue.drain(..).map(|q| q.id).collect();
                for id in ids {
                    self.extras.remove(&id);
                }
                self.refresh_planned();
                let line = tf(self.language, "status_queue_cleared", &[]);
                self.log_event(line, "normal");
                json!({"cleared": cleared})
            }
            "clear_completed" => {
                check_keys(obj, &[])?;
                let cleared = self.completed.len();
                let ids: Vec<u64> = self.completed.drain(..).map(|c| c.id).collect();
                for id in ids {
                    self.extras.remove(&id);
                }
                let line = tf(self.language, "status_completed_cleared", &[]);
                self.log_event(line, "normal");
                json!({"cleared": cleared})
            }
            "requeue_failed" => {
                if self.draft_locked() {
                    return Err(ApiError::conflict("batch_busy", "a batch is currently active"));
                }
                check_keys(obj, &["id"])?;
                let id = req_u64(obj, "id")?;
                let Some(pos) = self.completed.iter().position(|c| c.id == id) else {
                    return Err(ApiError::invalid_argument("unknown completed item id"));
                };
                if !self.completed[pos].failed {
                    return Err(ApiError::conflict("not_failed", "only failed items can be requeued"));
                }
                let path = self.completed[pos].path.clone();
                if self.queue.iter().any(|q| q.path.to_lowercase() == path.to_lowercase()) {
                    return Err(ApiError::conflict("already_pending", "that file is already pending"));
                }
                let item = self.completed.remove(pos);
                let item_id = item.id;
                self.queue.push(QueueItem { id: item_id, path: item.path, planned: None, planned_sidecar: None });
                self.refresh_planned();
                self.log_event(format!("Requeued failed item {item_id}"), "normal");
                json!({"id": item_id, "from_id": item_id})
            }
            "set_trim" => {
                if self.draft_locked() {
                    return Err(ApiError::conflict("batch_busy", "a batch is currently active"));
                }
                check_keys(obj, &["id", "start_frame", "end_frame", "fps"])?;
                let id = req_u64(obj, "id")?;
                let start_frame = req_u64(obj, "start_frame")?;
                let end_frame = req_u64(obj, "end_frame")?;
                let fps = match obj.get("fps") {
                    None => 25.0,
                    Some(value) => {
                        let fps = value
                            .as_f64()
                            .ok_or_else(|| ApiError::invalid_argument("fps must be a finite number"))?;
                        if !fps.is_finite() || !(1.0..=240.0).contains(&fps) {
                            return Err(ApiError::invalid_argument("fps must be in 1.0..=240.0"));
                        }
                        fps
                    }
                };
                self.require_pending_id(id)?;
                if start_frame > end_frame {
                    return Err(ApiError::invalid_argument("start_frame must not be after end_frame"));
                }
                let frames = end_frame - start_frame + 1;
                if frames > 1_000_000 || end_frame == u64::MAX {
                    return Err(ApiError::invalid_argument("trim range is too large"));
                }
                if self.remux_only {
                    return Err(ApiError::conflict("remux_blocked", "Remux only cannot be combined with trimming"));
                }
                let start_sec = start_frame as f64 / fps;
                let end_sec = (end_frame + 1) as f64 / fps;
                let range = FrameRange::from_times(start_frame, end_frame, start_sec, end_sec)
                    .ok_or_else(|| ApiError::invalid_argument("invalid trim range"))?;
                self.extras.entry(id).or_default().trim = Some(range);
                self.log_event(format!("Trim set for item {id}: frames {start_frame}..={end_frame}"), "normal");
                json!({
                    "id": id,
                    "start_frame": range.start_frame,
                    "end_frame": range.end_frame,
                    "frames": range.frame_count(),
                    "start_sec": range.start_sec,
                    "end_sec": range.end_sec,
                })
            }
            "clear_trim" => {
                if self.draft_locked() {
                    return Err(ApiError::conflict("batch_busy", "a batch is currently active"));
                }
                check_keys(obj, &["id"])?;
                let id = req_u64(obj, "id")?;
                self.require_pending_id(id)?;
                if let Some(extras) = self.extras.get_mut(&id) {
                    extras.trim = None;
                }
                json!({"id": id, "trim": false})
            }
            "set_subtitles" => {
                if self.draft_locked() {
                    return Err(ApiError::conflict("batch_busy", "a batch is currently active"));
                }
                check_keys(obj, &["id", "paths"])?;
                let id = req_u64(obj, "id")?;
                let paths = req_str_array(obj, "paths", 32)?;
                self.require_pending_id(id)?;
                let mut seen: HashSet<String> = HashSet::new();
                let mut clean: Vec<String> = Vec::new();
                for raw in paths {
                    let path = clean_path(&raw);
                    let p = Path::new(&path);
                    if !p.is_file() {
                        return Err(ApiError::invalid_argument("subtitle path must be an existing file"));
                    }
                    let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
                    if !matches!(ext.as_str(), "srt" | "vtt" | "ass" | "ssa") {
                        return Err(ApiError::invalid_argument("subtitle extension must be srt, vtt, ass or ssa"));
                    }
                    let key = path.to_lowercase();
                    if seen.insert(key) {
                        clean.push(path);
                    }
                }
                self.extras.entry(id).or_default().subtitles = clean.clone();
                json!({"id": id, "subtitles": clean})
            }
            "set_removed_subtitles" => {
                if self.draft_locked() {
                    return Err(ApiError::conflict("batch_busy", "a batch is currently active"));
                }
                check_keys(obj, &["id", "ordinals"])?;
                let id = req_u64(obj, "id")?;
                let raw = req_array(obj, "ordinals")?;
                if raw.len() > 64 {
                    return Err(ApiError::invalid_argument("too many subtitle ordinals"));
                }
                let mut ordinals: Vec<usize> = Vec::new();
                for value in raw {
                    let n = value
                        .as_u64()
                        .ok_or_else(|| ApiError::invalid_argument("ordinals must be non-negative integers"))?;
                    if n > 255 {
                        return Err(ApiError::invalid_argument("subtitle ordinal must be in 0..=255"));
                    }
                    ordinals.push(n as usize);
                }
                self.require_pending_id(id)?;
                ordinals.sort_unstable();
                ordinals.dedup();
                self.extras.entry(id).or_default().removed_subtitles = ordinals.clone();
                json!({"id": id, "removed_subtitles": ordinals})
            }
            "set_subtitle_burn" => {
                if self.draft_locked() {
                    return Err(ApiError::conflict("batch_busy", "a batch is currently active"));
                }
                check_keys(obj, &["id", "enabled"])?;
                let id = req_u64(obj, "id")?;
                let enabled = obj
                    .get("enabled")
                    .and_then(|v| v.as_bool())
                    .ok_or_else(|| ApiError::invalid_argument("enabled must be a boolean"))?;
                self.require_pending_id(id)?;
                if enabled {
                    let draft_encodes_video = !self.remux_only
                        && self.output_content != OutputContent::AudioOnly
                        && !(self.output_content == OutputContent::Separate && self.copy_video_stream);
                    if !draft_encodes_video {
                        return Err(ApiError::conflict(
                            "burn_needs_video_reencode",
                            "burning subtitles requires video re-encoding; audio-only, remux-only and the copy-video-stream fast path cannot burn subtitles",
                        ));
                    }
                    let one = self
                        .extras
                        .get(&id)
                        .map(|e| e.subtitles.len() == 1 && crate::p0::burn_in_supported(&e.subtitles[0]))
                        .unwrap_or(false);
                    if !one {
                        return Err(ApiError::invalid_argument(
                            "burning subtitles requires exactly one selected external subtitle file (srt, ass, ssa or vtt)",
                        ));
                    }
                }
                self.extras.entry(id).or_default().burn_in = enabled;
                json!({"id": id, "burn_in": enabled})
            }
            "probe_clip" => {
                if self.draft_locked() {
                    return Err(ApiError::conflict("batch_busy", "a batch is currently active"));
                }
                check_keys(obj, &["id"])?;
                let id = req_u64(obj, "id")?;
                self.require_pending_id(id)?;
                let source = self.queue_path(id).unwrap_or_default();
                let ff = self.ensure_ffmpeg()?;
                let mut cmd = ffmpeg::command_with_no_window(&ff);
                cmd.args(["-hide_banner", "-i", &source]);
                cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
                let out = cmd
                    .output()
                    .map_err(|_| ApiError::unavailable("ffmpeg_unavailable", "ffmpeg could not be started"))?;
                let banner = String::from_utf8_lossy(&out.stderr);
                let meta = p0::parse_clip_meta(&banner)
                    .ok_or_else(|| ApiError::conflict("clip_meta_unavailable", "could not read clip timing metadata"))?;
                json!({
                    "id": id,
                    "duration_sec": meta.duration_sec,
                    "fps": meta.fps,
                    "width": meta.width,
                    "height": meta.height,
                    "total_frames": meta.total_frames,
                })
            }
            "list_embedded_subtitles" => {
                if self.draft_locked() {
                    return Err(ApiError::conflict("batch_busy", "a batch is currently active"));
                }
                check_keys(obj, &["id"])?;
                let id = req_u64(obj, "id")?;
                self.require_pending_id(id)?;
                let source = self.queue_path(id).unwrap_or_default();
                let ff = self.ensure_ffmpeg()?;
                let streams = subtitles::list_embedded(&ff, &source).map_err(|_| {
                    ApiError::conflict("subtitle_probe_failed", "could not read embedded subtitle streams")
                })?;
                let list: Vec<Value> = streams
                    .iter()
                    .map(|s| {
                        json!({
                            "ordinal": s.ordinal,
                            "stream_index": s.stream_index,
                            "codec": s.codec,
                            "language": s.language,
                            "is_text": s.is_text,
                        })
                    })
                    .collect();
                json!({"id": id, "streams": list})
            }
            "extract_subtitle" => {
                if self.draft_locked() {
                    return Err(ApiError::conflict("batch_busy", "a batch is currently active"));
                }
                check_keys(obj, &["id", "ordinal", "out_dir"])?;
                let id = req_u64(obj, "id")?;
                let ordinal = req_u64(obj, "ordinal")?;
                // An explicit destination is a one-off extraction choice and
                // must never rewrite the draft/task output directory.
                let out_dir = match obj.get("out_dir") {
                    Some(Value::String(raw)) => PathBuf::from(self.canonical_output_dir(raw)?),
                    Some(_) => return Err(ApiError::invalid_argument("out_dir must be an absolute path string")),
                    None => PathBuf::from(&self.output_dir),
                };
                self.require_pending_id(id)?;
                let source = self.queue_path(id).unwrap_or_default();
                // Output folder must still resolve inside the test root.
                let canon = fs::canonicalize(&out_dir)
                    .map_err(|_| ApiError::invalid_argument("output_dir is not available"))?;
                if !self.output_dir_allowed(&canon) {
                    return Err(ApiError::invalid_argument("output_dir must be inside the test output root"));
                }
                let ff = self.ensure_ffmpeg()?;
                let streams = subtitles::list_embedded(&ff, &source).map_err(|_| {
                    ApiError::conflict("subtitle_probe_failed", "could not read embedded subtitle streams")
                })?;
                let stream = streams
                    .into_iter()
                    .find(|s| s.ordinal == ordinal as usize)
                    .ok_or_else(|| ApiError::invalid_argument("unknown embedded subtitle ordinal"))?;
                if !stream.is_text {
                    return Err(ApiError::conflict("subtitle_bitmap", "bitmap subtitles cannot be extracted as text"));
                }
                match subtitles::extract_blocking(&ff, &source, &stream, &out_dir) {
                    Ok((path, bytes)) => {
                        let shown = display_path(&path);
                        self.log_event(format!("Subtitle extracted: {shown} ({bytes} bytes)"), "good");
                        json!({"id": id, "ordinal": ordinal, "path": shown, "bytes": bytes})
                    }
                    Err(detail) => {
                        self.log_event(format!("Subtitle extraction failed: {detail}"), "bad");
                        return Err(ApiError::conflict("subtitle_extract_failed", "subtitle extraction failed"));
                    }
                }
            }
            "shutdown" => {
                check_keys(obj, &[])?;
                return Ok((json!({"shutting_down": true}), ActionEffect::Shutdown));
            }
            _ => return Err(ApiError::new(400, "unknown_action", "unknown action")),
        };
        Ok((result, effect))
    }

    pub fn events_page(&self, after: u64, limit: usize) -> Result<EventsPage, ApiError> {
        self.events.page(after, limit)
    }

    pub fn take_pump_receiver(&mut self) -> Option<Receiver<WorkerEvent>> {
        self.active.as_mut().and_then(|active| active.rx.take())
    }

    pub fn request_stop_for_shutdown(&mut self) {
        if let Some(active) = self.active.as_mut() {
            if let Some(control) = &active.control {
                control.stop();
            }
            active.stopping = true;
            active.state = "stopping";
        }
    }

    pub fn take_leftover_control_after_pump(&mut self) -> Option<BatchControl> {
        let mut active = self.active.take()?;
        let control = active.control.take();
        if let Some(tid) = active.task_id {
            let finished_ids: Vec<u64> = active
                .items
                .iter()
                .filter(|i| matches!(i.state, "done" | "failed"))
                .map(|i| i.id)
                .collect();
            self.tasks.mark_interrupted(tid, finished_ids);
            self.lifecycle = Lifecycle::Stopped;
        }
        let last = LastBatch {
            batch_id: active.batch_id,
            stopped: true,
            done: active.succeeded,
            failed: active.failed,
            total: active.total,
            output_content: active.output_content,
            audio_format: active.audio_format,
            remux_only: active.remux_only,
            loudness: active.loudness,
            copy_video_stream: active.copy_video_stream,
        };
        let event = json!({
            "type": "batch_finished",
            "batch_id": last.batch_id,
            "stopped": true,
            "done": last.done,
            "failed": last.failed,
            "total": last.total,
            "output_content": last.output_content.key(),
            "audio_format": last.audio_format.key(),
            "remux_only": last.remux_only,
            "loudness": last.loudness,
            "copy_video_stream": last.copy_video_stream,
        });
        self.last_batch = Some(last);
        self.push_event(event);
        self.log_event("Batch stopped during shutdown".to_string(), "dim");
        self.refresh_planned();
        drop(active);
        control
    }

    fn pump_disconnected(&mut self) {
        let Some(mut active) = self.active.take() else { return };
        let control = active.control.take();
        if let Some(tid) = active.task_id {
            let finished_ids: Vec<u64> = active
                .items
                .iter()
                .filter(|i| matches!(i.state, "done" | "failed"))
                .map(|i| i.id)
                .collect();
            self.tasks.mark_interrupted(tid, finished_ids);
            self.lifecycle = Lifecycle::Stopped;
        }
        let last = LastBatch {
            batch_id: active.batch_id,
            stopped: true,
            done: active.succeeded,
            failed: active.failed,
            total: active.total,
            output_content: active.output_content,
            audio_format: active.audio_format,
            remux_only: active.remux_only,
            loudness: active.loudness,
            copy_video_stream: active.copy_video_stream,
        };
        let event = json!({
            "type": "batch_finished",
            "batch_id": last.batch_id,
            "stopped": true,
            "done": last.done,
            "failed": last.failed,
            "total": last.total,
            "output_content": last.output_content.key(),
            "audio_format": last.audio_format.key(),
            "remux_only": last.remux_only,
            "loudness": last.loudness,
            "copy_video_stream": last.copy_video_stream,
        });
        self.last_batch = Some(last);
        self.push_event(event);
        self.log_event("Batch worker stopped unexpectedly".to_string(), "bad");
        self.refresh_planned();
        drop(active);
        drop(control);
    }

    /// Apply one worker event to the active batch and event ring.
    /// Returns `true` once `AllFinished` has been fully processed.
    fn handle_worker_event(&mut self, event: WorkerEvent) -> bool {
        match event {
            WorkerEvent::FileStarted { batch_id, idx } => {
                let id = {
                    let Some(active) = self.active.as_mut().filter(|a| a.batch_id == batch_id) else { return false };
                    let Some(&id) = active.item_ids.get(idx) else { return false };
                    if let Some(item) = active.items.iter_mut().find(|i| i.id == id) {
                        item.state = "running";
                        item.pct = Some(0.0);
                        item.eta = None;
                    }
                    id
                };
                let task_id = self.active.as_ref().and_then(|a| a.task_id);
                let path = self
                    .active
                    .as_ref()
                    .and_then(|a| a.source_paths.get(&id).cloned())
                    .or_else(|| self.queue.iter().find(|q| q.id == id).map(|q| q.path.clone()))
                    .unwrap_or_default();
                let line = tf(self.language, "log_queued", &[("path", &path)]);
                self.log_event(line, "normal");
                self.push_event(json!({
                    "type": "file_started",
                    "batch_id": batch_id,
                    "task_id": task_id,
                    "file_id": id,
                    "slot": idx,
                }));
                false
            }
            WorkerEvent::FileProgress { batch_id, idx, pct, eta, position } => {
                let Some(active) = self.active.as_mut().filter(|a| a.batch_id == batch_id) else { return false };
                // Progress lines already in the pipe while paused are ignored.
                if active.state == "paused" {
                    return false;
                }
                let Some(&id) = active.item_ids.get(idx) else { return false };
                let fraction = pct.map(|p| (p / 100.0).clamp(0.0, 1.0));
                if let Some(item) = active.items.iter_mut().find(|i| i.id == id) {
                    if item.state != "running" {
                        item.state = "running";
                    }
                    if let Some(value) = fraction {
                        item.pct = Some(value);
                    }
                    item.eta = eta;
                }
                let task_id = self.active.as_ref().and_then(|a| a.task_id);
                self.push_event(json!({
                    "type": "file_progress",
                    "batch_id": batch_id,
                    "task_id": task_id,
                    "file_id": id,
                    "pct": fraction,
                    "eta": eta,
                    "position": position,
                }));
                false
            }
            WorkerEvent::ColorAdapted { batch_id, idx, source } => {
                let Some(active) = self.active.as_ref().filter(|a| a.batch_id == batch_id) else { return false };
                let Some(&id) = active.item_ids.get(idx) else { return false };
                let task_id = active.task_id;
                let path = active
                    .source_paths
                    .get(&id)
                    .cloned()
                    .or_else(|| self.queue.iter().find(|q| q.id == id).map(|q| q.path.clone()))
                    .unwrap_or_default();
                let line = tf(self.language, "log_color_adapted", &[("kind", source.label()), ("path", &path)]);
                self.log_event(line, "normal");
                self.push_event(json!({
                    "type": "color_adapted",
                    "batch_id": batch_id,
                    "task_id": task_id,
                    "file_id": id,
                    "source": source.label(),
                }));
                false
            }
            WorkerEvent::FileFinalizing { batch_id, idx } => {
                let Some(active) = self.active.as_mut().filter(|a| a.batch_id == batch_id) else { return false };
                if active.state == "paused" {
                    return false;
                }
                let Some(&id) = active.item_ids.get(idx) else { return false };
                if let Some(item) = active.items.iter_mut().find(|i| i.id == id) {
                    item.state = "running";
                    item.pct = Some(1.0);
                    item.eta = None;
                }
                let task_id = self.active.as_ref().and_then(|a| a.task_id);
                self.push_event(json!({
                    "type": "file_finalizing",
                    "batch_id": batch_id,
                    "task_id": task_id,
                    "file_id": id,
                }));
                false
            }
            WorkerEvent::FileFinished { batch_id, idx, outcome } => {
                enum Finished {
                    Done { id: u64, final_path: String, sidecar: Option<String> },
                    Failed { id: u64, kind_key: &'static str, detail: String, reason: FailureReason },
                    Canceled { id: u64 },
                }
                let task_id = self.active.as_ref().and_then(|a| a.task_id);
                let info = {
                    let Some(active) = self.active.as_mut().filter(|a| a.batch_id == batch_id) else { return false };
                    let Some(&id) = active.item_ids.get(idx) else { return false };
                    let content = active.output_content;
                    let audio = active.audio_format;
                    match outcome {
                        FileOutcome::Done { final_path } => {
                            active.finished += 1;
                            active.succeeded += 1;
                            let sidecar = if content == OutputContent::Separate {
                                Some(resolve_sidecar_path(&final_path, audio, &active.preexisting_files))
                            } else {
                                None
                            };
                            if let Some(item) = active.items.iter_mut().find(|i| i.id == id) {
                                item.state = "done";
                                item.pct = Some(1.0);
                                item.eta = None;
                                item.final_path = Some(final_path.clone());
                                item.sidecar_path = sidecar.clone();
                                item.detail = None;
                            }
                            Finished::Done { id, final_path, sidecar }
                        }
                        FileOutcome::Failed { kind, detail } => {
                            active.finished += 1;
                            active.failed += 1;
                            let kind_key = match &kind {
                                FailKind::SpawnMissing => "spawn_missing",
                                FailKind::SpawnOther(_) => "spawn_other",
                                FailKind::Exit(_) => "exit",
                                FailKind::Replace(_) => "replace",
                            };
                            let reason = classify_worker_failure(&kind, &detail);
                            if let Some(item) = active.items.iter_mut().find(|i| i.id == id) {
                                item.state = "failed";
                                item.pct = None;
                                item.eta = None;
                                item.final_path = None;
                                item.sidecar_path = None;
                                item.detail = Some(detail.clone());
                                item.error = Some(json!({
                                    "reason_key": reason.human_key(),
                                    "reason": format!("{reason:?}"),
                                    "human": tr(self.language, reason.human_key()),
                                    "suggestion": tr(self.language, reason.suggestion_key()),
                                    "raw": detail,
                                }));
                            }
                            Finished::Failed { id, kind_key, detail, reason }
                        }
                        FileOutcome::Canceled => {
                            if let Some(item) = active.items.iter_mut().find(|i| i.id == id) {
                                item.state = "canceled";
                                item.pct = None;
                                item.eta = None;
                            }
                            Finished::Canceled { id }
                        }
                    }
                };
                match info {
                    Finished::Done { id, final_path, sidecar } => {
                        let path = self
                            .active
                            .as_mut()
                            .and_then(|a| a.source_paths.remove(&id))
                            .or_else(|| self.queue.iter().position(|q| q.id == id).map(|pos| self.queue.remove(pos).path))
                            .unwrap_or_default();
                        self.completed.insert(
                            0,
                            CompletedItem {
                                id,
                                task_id,
                                path,
                                failed: false,
                                final_path: Some(final_path.clone()),
                                sidecar_path: sidecar.clone(),
                                detail: None,
                                error: None,
                            },
                        );
                        let line = tf(self.language, "log_done", &[("path", &final_path)]);
                        self.log_event(line, "good");
                        self.push_event(json!({
                            "type": "file_finished",
                            "batch_id": batch_id,
                            "task_id": task_id,
                            "file_id": id,
                            "outcome": "done",
                            "final_path": final_path,
                            "sidecar_path": sidecar,
                        }));
                    }
                    Finished::Failed { id, kind_key, detail, reason } => {
                        let path = self
                            .active
                            .as_mut()
                            .and_then(|a| a.source_paths.remove(&id))
                            .or_else(|| self.queue.iter().position(|q| q.id == id).map(|pos| self.queue.remove(pos).path))
                            .unwrap_or_default();
                        let error = json!({
                            "reason_key": reason.human_key(),
                            "reason": format!("{reason:?}"),
                            "human": tr(self.language, reason.human_key()),
                            "suggestion": tr(self.language, reason.suggestion_key()),
                            "raw": detail,
                        });
                        self.completed.insert(
                            0,
                            CompletedItem {
                                id,
                                task_id,
                                path: path.clone(),
                                failed: true,
                                final_path: None,
                                sidecar_path: None,
                                detail: Some(detail.clone()),
                                error: Some(error.clone()),
                            },
                        );
                        let mut line = tf(self.language, "log_failed", &[("path", &path)]);
                        if !detail.is_empty() {
                            line.push('\n');
                            line.push_str(&detail);
                        }
                        self.log_event(line, "bad");
                        self.push_event(json!({
                            "type": "file_finished",
                            "batch_id": batch_id,
                            "task_id": task_id,
                            "file_id": id,
                            "outcome": "failed",
                            "kind": kind_key,
                            "detail": detail,
                            "error": error,
                        }));
                    }
                    Finished::Canceled { id } => {
                        let path = self
                            .active
                            .as_ref()
                            .and_then(|a| a.source_paths.get(&id).cloned())
                            .or_else(|| self.queue.iter().find(|q| q.id == id).map(|q| q.path.clone()))
                            .unwrap_or_default();
                        let line = tf(self.language, "log_canceled", &[("path", &path)]);
                        self.log_event(line, "dim");
                        self.push_event(json!({
                            "type": "file_finished",
                            "batch_id": batch_id,
                            "task_id": task_id,
                            "file_id": id,
                            "outcome": "canceled",
                        }));
                    }
                }
                false
            }
            WorkerEvent::AllFinished { batch_id, stopped } => {
                let Some(mut active) = self.active.take().filter(|a| a.batch_id == batch_id) else {
                    return true;
                };
                let control = active.control.take();
                let task_id = active.task_id;
                let finished_ids: Vec<u64> = active
                    .items
                    .iter()
                    .filter(|i| matches!(i.state, "done" | "failed"))
                    .map(|i| i.id)
                    .collect();
                let last = LastBatch {
                    batch_id,
                    stopped: stopped || active.stopping,
                    done: active.succeeded,
                    failed: active.failed,
                    total: active.total,
                    output_content: active.output_content,
                    audio_format: active.audio_format,
                    remux_only: active.remux_only,
                    loudness: active.loudness,
                    copy_video_stream: active.copy_video_stream,
                };
                let event = json!({
                    "type": "batch_finished",
                    "batch_id": last.batch_id,
                    "task_id": task_id,
                    "stopped": last.stopped,
                    "done": last.done,
                    "failed": last.failed,
                    "total": last.total,
                    "output_content": last.output_content.key(),
                    "audio_format": last.audio_format.key(),
                    "remux_only": last.remux_only,
                    "loudness": last.loudness,
                    "copy_video_stream": last.copy_video_stream,
                });
                let stopped_flag = last.stopped;
                let done_count = last.done;
                let failed_count = last.failed;
                let log_key = if stopped_flag { "stopped_by_user" } else { "done" };
                let line = tr(self.language, log_key).to_string();
                self.last_batch = Some(last);
                self.push_event(event);
                self.log_event(line, if stopped_flag { "dim" } else { "good" });
                if let Some(tid) = task_id {
                    self.run_tasks_finished += 1;
                    // Count every input outcome for this task, including the
                    // portion that completed before an earlier Stop.
                    let (total_done, total_failed) = self
                        .tasks
                        .get(tid)
                        .cloned()
                        .map(|task| self.task_outcome_counts(&task))
                        .unwrap_or((done_count, failed_count));
                    if stopped_flag {
                        self.tasks.mark_interrupted(tid, finished_ids.clone());
                        self.lifecycle = Lifecycle::Stopped;
                        let remaining = self.tasks.pending_inputs(tid).len();
                        if remaining == 0 {
                            // The Stop arrived only after every input settled;
                            // report the completed task rather than a partial one.
                            self.tasks.mark_completed(tid, total_done, total_failed);
                            self.push_event(json!({
                                "type": "task_finished",
                                "task_id": tid,
                                "done": total_done,
                                "failed": total_failed,
                            }));
                        } else {
                            self.push_event(json!({
                                "type": "task_interrupted",
                                "task_id": tid,
                                "completed_inputs": finished_ids,
                                "remaining": remaining,
                            }));
                        }
                        self.push_event(json!({
                            "type": "run_finished",
                            "run_id": self.run_id,
                            "started": true,
                            "stopped": true,
                        }));
                    } else {
                        self.tasks.mark_completed(tid, total_done, total_failed);
                        self.push_event(json!({
                            "type": "task_finished",
                            "task_id": tid,
                            "done": total_done,
                            "failed": total_failed,
                        }));
                        if self.lifecycle == Lifecycle::Running {
                            if !matches!(self.dispatch_next_task(), DispatchOutcome::Batch(_)) {
                                self.lifecycle = Lifecycle::Stopped;
                                self.push_event(json!({"type": "run_finished", "run_id": self.run_id, "started": true, "stopped": false}));
                            }
                        }
                    }
                } else {
                    self.lifecycle = Lifecycle::Stopped;
                    self.refresh_planned();
                    self.push_event(json!({
                        "type": "run_finished",
                        "run_id": self.run_id,
                        "started": true,
                        "stopped": stopped_flag,
                    }));
                }
                drop(active);
                drop(control);
                true
            }
        }
    }
}

/// Pump thread: consumes worker events, updates the session and wakes long-poll waiters.
pub fn spawn_pump(shared: Arc<super::ServerShared>, rx: Receiver<WorkerEvent>) -> std::thread::JoinHandle<()> {
    spawn_pump_named(shared, rx)
}

fn spawn_pump_named(shared: Arc<super::ServerShared>, rx: Receiver<WorkerEvent>) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let mut rx = rx;
        loop {
        match rx.recv_timeout(Duration::from_millis(50)) {
            Ok(event) => {
                let (finished, next_rx) = {
                    let mut session = shared.lock_session();
                    let finished = session.handle_worker_event(event);
                    let next_rx = if finished { session.take_pump_receiver() } else { None };
                    (finished, next_rx)
                };
                shared.notify_events();
                if let Some(next) = next_rx {
                    rx = next;
                    continue;
                }
                if finished {
                    break;
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                {
                    let mut session = shared.lock_session();
                    session.pump_disconnected();
                }
                shared.notify_events();
                break;
            }
        }
        }
    })
}
