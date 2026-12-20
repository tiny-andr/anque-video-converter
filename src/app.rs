//! The application: state, worker plumbing and the whole drawn interface.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use eframe::egui::{
    self, pos2, vec2, Align2, Color32, CornerRadius, CursorIcon, FontId, Id, Key, Pos2, Rect,
    Response, RichText, ScrollArea, Sense, Stroke, StrokeKind, TextEdit, Ui, UiBuilder, Vec2,
    ViewportCommand,
};

use crate::ffmpeg::FfmpegSource;
use crate::i18n::{tf, tr, Lang};
use crate::presets::{audio_kbps, backend_by_key, build_ffmpeg_args, common_tail, knob_summary, scale_filter, Backend, FileNameMode, Quality, Resolution, ENCODER_BACKENDS};
use crate::theme::{self, Palette, ThemeKind};
use crate::update::{self, ReleaseManifest, UpdateReport, UpdateStage, UpdaterEvent};
use crate::session::{self, SavedState};
use crate::worker::{BatchControl, BatchJob, FailKind, FileOutcome, WorkerEvent};
use crate::{explorer, ffmpeg, icons, naming, progress, settings, worker};

const HEADER_H: f32 = 62.0;
const FOOTER_H: f32 = 88.0;
const SIDEBAR_W: f32 = 344.0;
const PAD_X: f32 = 24.0;
/// Compact row height shared by both lists, so two stacked troughs still show
/// a dozen tasks in the default window.
const ROW_H: f32 = 46.0;

// ------------------------------------------------------------------ state types

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ProbeState {
    Pending,
    Available,
    Unavailable,
}

/// Stable identity of a task row. A worker event names its slot in the batch
/// (`idx`); the slot maps to this id, so rows may leave the pending queue for
/// the completed list mid-batch without ever shifting another file's events.
type ItemId = u64;

#[derive(Clone, Debug)]
enum RowStatus {
    /// In the pending queue; conversion has not started for this file yet.
    Pending,
    /// Claimed by a worker in the running batch. `finalizing` means encoding
    /// reached the end and FFmpeg is assembling/publishing the final MP4; it is
    /// still live work, never green until published.
    Running { pct: Option<f64>, eta: Option<f64>, finalizing: bool },
    /// Whole-batch pause stopped this file at a real closed-segment boundary.
    /// It is unfinished work and stays in the pending trough, neutral and still.
    Paused { pct: Option<f64> },
    /// Finished successfully and kept in the completed list.
    Done { final_path: String },
    /// Finished unsuccessfully and kept in the completed list.
    Failed { detail: String },
}

#[derive(Clone, Debug)]
struct FileItem {
    id: ItemId,
    path: String,
    name: String,
    folder: String,
    ext: String,
    size: Option<u64>,
    /// The output path planned for this item in the pending queue. Latched
    /// onto the item when a batch starts, so history can show the planned
    /// destination of a failed attempt and moving other rows never
    /// desynchronises names.
    planned: Option<String>,
    status: RowStatus,
    expanded: bool,
}

impl FileItem {
    fn from_path(id: ItemId, path: String) -> Self {
        let p = Path::new(&path);
        let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.clone());
        let folder = p.parent().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
        let ext = p
            .extension()
            .map(|e| e.to_string_lossy().to_uppercase())
            .filter(|e| !e.is_empty())
            .unwrap_or_else(|| "FILE".to_string());
        let size = std::fs::metadata(p).ok().filter(|m| m.is_file()).map(|m| m.len());
        FileItem { id, path, name, folder, ext, size, planned: None, status: RowStatus::Pending, expanded: false }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NoticeKind {
    Info,
    Warn,
    Error,
}

#[derive(Clone, Debug)]
struct Notice {
    kind: NoticeKind,
    title: String,
    body: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LogTone {
    Normal,
    Dim,
    Good,
    Bad,
    Accent,
}

#[derive(Clone, Debug)]
struct LogLine {
    /// Local wall-clock time when the entry was written, `HH:MM:SS`.
    stamp: String,
    text: String,
    tone: LogTone,
}

impl LogLine {
    fn plain(&self) -> String {
        format!("[{}] {}", self.stamp, self.text)
    }
}

/// Native viewport id for the floating conversion log. It is a real top-level
/// OS window owned by the same event loop, not an egui panel in the main UI.
fn log_viewport_id() -> egui::ViewportId {
    egui::ViewportId::from_hash_of("av1-batch-converter.log-window")
}

const LOG_WINDOW_SIZE: [f32; 2] = [920.0, 560.0];
const LOG_WINDOW_MIN_SIZE: [f32; 2] = [560.0, 340.0];

fn clock_stamp(hour: u16, minute: u16, second: u16) -> String {
    format!("{hour:02}:{minute:02}:{second:02}")
}

#[cfg(windows)]
fn local_clock() -> String {
    #[repr(C)]
    struct WinSystemTime {
        year: u16,
        month: u16,
        day_of_week: u16,
        day: u16,
        hour: u16,
        minute: u16,
        second: u16,
        milliseconds: u16,
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetLocalTime(time: *mut WinSystemTime);
    }
    let mut time = WinSystemTime { year: 0, month: 0, day_of_week: 0, day: 0, hour: 0, minute: 0, second: 0, milliseconds: 0 };
    unsafe { GetLocalTime(&mut time) };
    clock_stamp(time.hour, time.minute, time.second)
}

#[cfg(not(windows))]
fn local_clock() -> String {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
        % 86_400;
    clock_stamp((seconds / 3_600) as u16, ((seconds % 3_600) / 60) as u16, (seconds % 60) as u16)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BatchPhase {
    Running,
    Pausing,
    Paused,
}

struct BatchRun {
    id: u64,
    control: Option<BatchControl>,
    /// Wall time accumulated only while the batch was actually running.
    active_elapsed: f64,
    active_since: Option<Instant>,
    phase: BatchPhase,
    backend_key: &'static str,
    quality: Quality,
    resolution: Resolution,
    /// Filename mode latched for this batch. Changing the sidebar setting
    /// while running or paused only affects the next batch.
    file_name_mode: FileNameMode,
    /// Task id for every worker slot, parallel to `fractions` / `displayed`.
    item_ids: Vec<ItemId>,
    total: usize,
    finished: usize,
    succeeded: usize,
    failed: usize,
    fractions: Vec<f64>,
    displayed: Vec<f64>,
    stopping: bool,
}

impl BatchRun {
    fn active_elapsed(&self) -> f64 {
        self.active_elapsed + self.active_since.map(|t| t.elapsed().as_secs_f64()).unwrap_or(0.0)
    }

    fn pause_timer(&mut self) {
        if let Some(t) = self.active_since.take() {
            self.active_elapsed += t.elapsed().as_secs_f64();
        }
    }

    fn resume_timer(&mut self) {
        if self.active_since.is_none() {
            self.active_since = Some(Instant::now());
        }
    }
}

struct Completion {
    stopped: bool,
    done: usize,
    failed: usize,
    total: usize,
    elapsed: f64,
}

enum ProbeEvent {
    Version(String),
    Backend { key: &'static str, available: bool },
    Done,
}

#[derive(Clone, Debug)]
enum Action {
    AddFiles,
    AddFolder,
    LoadList,
    /// Empty the pending queue only; completed history is untouched.
    ClearQueue,
    RemoveSelected,
    ClearSelection,
    /// Empty the completed list only; pending tasks and outputs are untouched.
    ClearCompleted,
    /// Completed-list actions carry the stable task id, never a row index:
    /// the list keeps growing at the top while a batch finishes, and an open
    /// context menu must still act on the row it was opened for.
    RemoveCompleted(ItemId),
    /// Move a failed item from the completed list back into the pending queue.
    RequeueCompleted(ItemId),
    Start,
    Stop,
    Pause,
    Resume,
    ConfirmDiscardPaused,
    CloseDialogPauseExit,
    ToggleTheme,
    SetLang(Lang),
    /// Open the log window, or raise/focus it when it is already open.
    ShowLog,
    CopyLog,
    ClearLog,
    DismissNotice,
    OpenOutputFolder,
    ChooseOutput,
    ResetOutput,
    SelectBackend(&'static str),
    SetQuality(Quality),
    SetResolution(Resolution),
    SetFileNameMode(FileNameMode),
    StepConcurrency(i64),
    /// Reveal the source file of a pending/running row.
    RevealSource(ItemId),
    RevealCompletedSource(ItemId),
    RevealCompletedOutput(ItemId),
    ToggleCompletedError(ItemId),
    CopyPath(String),
    CloseDialogCancel,
    CloseDialogQuit,
    StartUpdate,
}

#[derive(Clone, Copy)]
enum BtnKind {
    Secondary,
    Ghost,
    Tonal,
    Primary,
    Danger,
}

#[derive(Clone, Copy)]
enum Icon {
    Plus,
    Folder,
    List,
    Trash,
    Close,
    Play,
    Pause,
    Stop,
    Copy,
}

impl Icon {
    fn paint(self, p: &egui::Painter, rect: Rect, color: Color32, w: f32, _bg: Color32) {
        match self {
            Icon::Plus => icons::plus(p, rect, color, w),
            Icon::Folder => icons::folder(p, rect, color, w),
            Icon::List => icons::list(p, rect, color, w),
            Icon::Trash => icons::trash(p, rect, color, w),
            Icon::Close => icons::close(p, rect, color, w),
            Icon::Play => icons::play(p, rect, color, w),
            Icon::Pause => icons::pause(p, rect, color, w),
            Icon::Stop => icons::stop(p, rect, color, w),
            Icon::Copy => icons::copy(p, rect, color, w),
        }
    }
}

// ------------------------------------------------------------------ helpers

fn system_language() -> Lang {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        extern "system" {
            fn GetUserDefaultUILanguage() -> u16;
        }
        let langid = unsafe { GetUserDefaultUILanguage() };
        return match langid & 0x03FF {
            0x04 => Lang::Zh,
            0x11 => Lang::Ja,
            _ => Lang::En,
        };
    }
    #[allow(unreachable_code)]
    Lang::En
}

fn clean_path(input: &str) -> String {
    let trimmed = input.trim().trim_matches('"');
    let mut s = trimmed.replace('/', "\\");
    while s.len() > 3 && s.ends_with('\\') {
        s.pop();
    }
    s
}

fn norm_key(path: &str) -> String {
    path.replace('/', "\\").trim_end_matches('\\').to_lowercase()
}

fn parent_dir(path: &str) -> String {
    Path::new(path).parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()
}

fn walk_videos(folder: &Path, out: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(folder) else { return };
    let mut files: Vec<PathBuf> = Vec::new();
    let mut dirs: Vec<PathBuf> = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            dirs.push(path);
        } else {
            files.push(path);
        }
    }
    files.sort_by(|a, b| a.file_name().cmp(&b.file_name()));
    for file in files {
        if naming::is_video_path(&file) {
            out.push(file.to_string_lossy().into_owned());
        }
    }
    dirs.sort();
    for dir in dirs {
        walk_videos(&dir, out);
    }
}

fn videos_in_folder(folder: &str) -> Vec<String> {
    let mut out = Vec::new();
    walk_videos(Path::new(folder), &mut out);
    out
}

fn with_alpha(c: Color32, a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (a.clamp(0.0, 1.0) * 255.0) as u8)
}

// ------------------------------------------------------------------ app

pub struct ConverterApp {
    lang: Lang,
    theme: ThemeKind,
    pal: Palette,

    output_text: String,
    concurrency: i64,
    quality: Quality,
    resolution: Resolution,
    /// Current filename mode preference (persisted). When Original is chosen
    /// while any unfinished source shares the output folder, it is switched to
    /// RandomSuffix and stays there after the conflict clears; Original simply
    /// becomes selectable again. It never switches back automatically.
    file_name_mode: FileNameMode,

    availability: Vec<(&'static str, ProbeState)>,
    selected_backend: Option<&'static str>,
    probing_done: bool,
    probe_rx: Option<Receiver<ProbeEvent>>,
    ffmpeg_cmd: String,
    ffmpeg_source: FfmpegSource,

    /// Tasks still to do: waiting rows plus the ones a running batch is
    /// working on. Pressing Start only ever takes items from here.
    queue: Vec<FileItem>,
    /// Finished attempts, newest first. Nothing here is ever submitted to a
    /// batch again unless the user explicitly requeues a failed one.
    completed: Vec<FileItem>,
    next_item_id: ItemId,
    selected: HashSet<usize>,
    focus_idx: Option<usize>,
    anchor_idx: Option<usize>,
    preview_dirty: bool,
    scroll_to_idx: Option<usize>,

    batch: Option<BatchRun>,
    worker_rx: Option<Receiver<WorkerEvent>>,
    next_batch_id: u64,
    completion: Option<Completion>,
    exit_after_stop: bool,
    exit_after_pause: bool,
    close_dialog: bool,
    /// Destructive confirmation shown when Stop is pressed on an already
    /// paused batch with saved progress.
    discard_paused_dialog: bool,

    log: Vec<LogLine>,
    /// Whether the separate native log window should be shown. Closing that
    /// window only clears this flag; the buffer stays here and the main header
    /// button opens a fresh window on the same history.
    log_window_open: bool,
    /// Raise/activate the freshly created log window on the next pass.
    log_focus_pending: bool,
    /// Native title-bar theme last applied to the log window, so light/dark
    /// switches reach the secondary HWND too.
    log_native_theme: Option<ThemeKind>,
    /// Follow the newest entry while the reader is at the bottom.
    log_stick: bool,
    has_errors: bool,
    copied_at: Option<Instant>,

    notice: Option<Notice>,
    status_text: String,
    output_dirty_at: Option<Instant>,
    last_frame: f64,
    /// When to re-send the saved native window theme after launch.
    theme_sync_at: Option<Instant>,

    // Self-update: one static-feed check at launch, then optional one-click install.
    update_phase: UpdatePhase,
    update_rx: Option<Receiver<UpdaterEvent>>,
    update_manifest: Option<ReleaseManifest>,
    update_failure: Option<UpdateFailure>,
    update_check_error: Option<String>,
    /// Present only in the freshly relaunched process: the hand-off report.
    update_report: Option<UpdateReport>,
}

impl ConverterApp {
    pub fn new(cc: &eframe::CreationContext<'_>, initial_paths: Vec<String>, update_report_path: Option<PathBuf>) -> Self {
        let restored_report = update_report_path
            .as_deref()
            .and_then(update::take_update_report)
            .filter(|r| r.to == update::CURRENT_VERSION);
        let saved = settings::SavedState::load();
        let lang = saved.language.as_deref().and_then(Lang::from_key).unwrap_or_else(system_language);
        let th = saved.theme.as_deref().and_then(ThemeKind::from_key).unwrap_or(ThemeKind::Dark);
        let ctx = &cc.egui_ctx;
        theme::install_fonts(ctx, lang);
        theme::install_style(ctx, th);
        ctx.send_viewport_cmd(ViewportCommand::SetTheme(match th {
            ThemeKind::Dark => egui::SystemTheme::Dark,
            ThemeKind::Light => egui::SystemTheme::Light,
        }));

        let (ffmpeg_cmd, ffmpeg_source) = ffmpeg::resolve_ffmpeg();
        let mut app = ConverterApp {
            lang,
            theme: th,
            pal: theme::palette(th),
            output_text: saved.output_dir.clone(),
            concurrency: saved.concurrency,
            quality: saved.quality,
            resolution: saved.resolution,
            file_name_mode: saved.file_name_mode,
            availability: ENCODER_BACKENDS.iter().map(|b| (b.key, ProbeState::Pending)).collect(),
            selected_backend: None,
            probing_done: false,
            probe_rx: None,
            ffmpeg_cmd,
            ffmpeg_source,
            queue: Vec::new(),
            completed: Vec::new(),
            next_item_id: 1,
            selected: HashSet::new(),
            focus_idx: None,
            anchor_idx: None,
            preview_dirty: false,
            scroll_to_idx: None,
            batch: None,
            worker_rx: None,
            next_batch_id: 1,
            completion: None,
            exit_after_stop: false,
            exit_after_pause: false,
            close_dialog: false,
            discard_paused_dialog: false,
            log: Vec::new(),
            log_window_open: false,
            log_focus_pending: false,
            log_native_theme: None,
            log_stick: true,
            has_errors: false,
            copied_at: None,
            notice: None,
            status_text: tr(lang, "ready").to_string(),
            output_dirty_at: None,
            last_frame: 0.0,
            theme_sync_at: Some(Instant::now()),
            update_phase: UpdatePhase::Idle,
            update_rx: None,
            update_manifest: None,
            update_failure: None,
            update_check_error: None,
            update_report: restored_report,
        };
        app.log_ffmpeg_source();
        app.start_probing();
        app.start_update_check();
        update::cleanup_old_binaries();
        app.restore_paused_session();
        if !initial_paths.is_empty() {
            app.handle_initial_paths(initial_paths);
        }
        app.enforce_file_name_policy();
        app
    }

    fn t(&self, key: &str) -> &'static str {
        tr(self.lang, key)
    }

    fn log(&mut self, text: String, tone: LogTone) {
        if self.log.len() > 4000 {
            let drop = self.log.len() - 3000;
            self.log.drain(0..drop);
        }
        if tone == LogTone::Bad {
            self.has_errors = true;
        }
        self.log.push(LogLine { stamp: local_clock(), text, tone });
        // A new entry is a reason to follow the tail if the window is open;
        // when it is closed, reopening starts at the bottom.
        if self.log_window_open {
            self.log_stick = true;
        }
    }

    fn log_normal(&mut self, text: impl Into<String>) {
        self.log(text.into(), LogTone::Normal);
    }

    fn save_now(&mut self) {
        let rec = settings::SettingsRecord {
            output_dir: self.output_text.trim(),
            concurrency: self.concurrency,
            encoder: self.selected_backend.unwrap_or(""),
            quality: self.quality,
            resolution: self.resolution,
            file_name_mode: self.file_name_mode,
            language: self.lang.key(),
            theme: self.theme.key(),
        };
        settings::save_current(&rec);
        self.output_dirty_at = None;
    }

    fn is_busy(&self) -> bool {
        self.batch.is_some()
    }

    /// Sources that still belong to unfinished work: pending rows, running
    /// rows and paused rows all stay in `queue`. Completed history is kept in
    /// `completed` and deliberately never locks filename settings.
    fn unfinished_sources(&self) -> Vec<String> {
        self.queue.iter().map(|f| f.path.clone()).collect()
    }

    fn original_file_name_blocked(&self) -> bool {
        let dir = clean_path(&settings::resolve_output_dir(&self.output_text));
        naming::original_name_blocked(&dir, &self.unfinished_sources())
    }

    /// What the sidebar and planner show right now. Normally this is simply
    /// the stored choice; choosing Original while the output folder is also
    /// an unfinished task's source folder is presented as forced RandomSuffix.
    fn effective_file_name_mode(&self) -> FileNameMode {
        let requested = self.file_name_mode;
        if requested == FileNameMode::Original && self.original_file_name_blocked() {
            FileNameMode::RandomSuffix
        } else {
            requested
        }
    }

    /// Materialise the forced switch once. The stored choice becomes
    /// RandomSuffix, so when the conflict later disappears Original merely
    /// becomes selectable again; it never flips back by itself.
    fn enforce_file_name_policy(&mut self) -> bool {
        if self.file_name_mode == FileNameMode::Original && self.original_file_name_blocked() {
            self.file_name_mode = FileNameMode::RandomSuffix;
            self.preview_dirty = true;
            self.save_now();
            let line = tf(self.lang, "log_filename_forced_suffix", &[]);
            self.log(line, LogTone::Dim);
            true
        } else {
            false
        }
    }

    fn backend(&self) -> Option<&'static Backend> {
        self.selected_backend.and_then(backend_by_key)
    }

    fn probe_state(&self, key: &str) -> ProbeState {
        self.availability.iter().find(|(k, _)| *k == key).map(|(_, s)| *s).unwrap_or(ProbeState::Pending)
    }

    // ---------------------------------------------------------------- probing

    fn log_ffmpeg_source(&mut self) {
        let text = match self.ffmpeg_source {
            FfmpegSource::Missing => tf(self.lang, "log_ffmpeg_missing_src", &[]),
            FfmpegSource::Bundled | FfmpegSource::Vendor => tf(self.lang, "log_ffmpeg_bundled", &[]),
            FfmpegSource::Beside => tf(self.lang, "log_ffmpeg_beside", &[("path", &self.ffmpeg_cmd)]),
            FfmpegSource::Path => tf(self.lang, "log_ffmpeg_path", &[("path", &self.ffmpeg_cmd)]),
        };
        self.log(text, LogTone::Dim);
    }

    fn start_probing(&mut self) {
        let (tx, rx) = mpsc::channel();
        let cmd = self.ffmpeg_cmd.clone();
        std::thread::spawn(move || {
            let version = ffmpeg::ffmpeg_version(&cmd);
            let _ = tx.send(ProbeEvent::Version(version));
            for backend in ENCODER_BACKENDS {
                let ok = ffmpeg::probe_backend(&cmd, backend);
                if tx.send(ProbeEvent::Backend { key: backend.key, available: ok }).is_err() {
                    return;
                }
            }
            let _ = tx.send(ProbeEvent::Done);
        });
        self.probe_rx = Some(rx);
    }

    fn poll_probe(&mut self, ctx: &egui::Context) {
        let mut events = Vec::new();
        if let Some(rx) = &self.probe_rx {
            while let Ok(ev) = rx.try_recv() {
                events.push(ev);
            }
        }
        if events.is_empty() {
            return;
        }
        for ev in events {
            match ev {
                ProbeEvent::Version(v) => {
                    if !v.is_empty() {
                        let line = tf(self.lang, "log_ffmpeg_version", &[("ver", &v)]);
                        self.log(line, LogTone::Dim);
                    }
                }
                ProbeEvent::Backend { key, available } => {
                    if let Some(slot) = self.availability.iter_mut().find(|(k, _)| *k == key) {
                        slot.1 = if available { ProbeState::Available } else { ProbeState::Unavailable };
                    }
                    if available && self.selected_backend.is_none() {
                        self.selected_backend = Some(key);
                    }
                }
                ProbeEvent::Done => {
                    self.probing_done = true;
                    self.probe_rx = None;
                    match self.selected_backend.and_then(backend_by_key) {
                        Some(b) => {
                            let line = tf(self.lang, "log_acceleration", &[("label", b.label)]);
                            self.log(line, LogTone::Accent);
                        }
                        None => {
                            let line = tf(self.lang, "log_no_encoder", &[]);
                            self.log(line, LogTone::Bad);
                        }
                    }
                    let lang = self.lang;
                    for backend in ENCODER_BACKENDS {
                        let ok = self.probe_state(backend.key) == ProbeState::Available;
                        let status = tr(lang, if ok { "log_available" } else { "log_unavailable" });
                        self.log_normal(format!("  {:<22} {}", backend.label, status));
                    }
                    self.log_encoder_info();
                }
            }
        }
        ctx.request_repaint();
    }

    fn log_encoder_info(&mut self) {
        let Some(backend) = self.backend() else { return };
        let lang = self.lang;
        let codec = tf(lang, "log_encoder_codec", &[("codec", backend.codec)]);
        let qargs = build_ffmpeg_args(backend.key, self.quality, Resolution::Source);
        // The tier's whole tail: common flags plus the AAC audio flags.
        let tail = common_tail(self.quality);
        // Only the encoder-specific arguments, not the tail.
        let specific: Vec<String> = qargs
            .iter()
            .skip(2)
            .take(qargs.len().saturating_sub(2 + tail.len()))
            .cloned()
            .collect();
        let qtext = specific.join(" ");
        let qline = tf(lang, "log_quality_args", &[("args", &qtext)]);
        let value = match self.resolution.size() {
            Some((w, h)) => tf(
                lang,
                "log_resolution_target",
                &[
                    ("label", tr(lang, self.resolution.label_key())),
                    ("w", &w.to_string()),
                    ("h", &h.to_string()),
                    ("filter", &scale_filter(self.resolution).unwrap_or_default()),
                ],
            ),
            None => tf(lang, "log_resolution_source", &[]),
        };
        let rline = tf(lang, "log_resolution", &[("value", &value)]);
        let cline = tf(lang, "log_common_args", &[("args", &tail.join(" "))]);
        for line in [codec, qline, rline, cline] {
            self.log(line, LogTone::Normal);
        }
    }

    // ---------------------------------------------------------------- list model

    fn add_paths(&mut self, paths: Vec<String>) -> (usize, usize) {
        let mut known: HashSet<String> = self.queue.iter().map(|f| f.path.to_lowercase()).collect();
        let mut added = 0usize;
        let mut duplicates = 0usize;
        for raw in paths {
            let path = clean_path(&raw);
            if path.is_empty() {
                continue;
            }
            let key = path.to_lowercase();
            if known.contains(&key) {
                duplicates += 1;
                continue;
            }
            known.insert(key);
            let id = self.next_item_id;
            self.next_item_id += 1;
            self.queue.push(FileItem::from_path(id, path));
            added += 1;
        }
        if added > 0 {
            self.preview_dirty = true;
            self.completion = None;
        }
        (added, duplicates)
    }

    /// Recompute the planned output path for every pending row (used if that
    /// attempt fails; pending rows themselves display their source path).
    /// Skipped while a batch runs: those paths were latched when it started,
    /// and editing the output folder mid-run only applies to added files.
    fn refresh_preview(&mut self) {
        if !self.preview_dirty || self.is_busy() {
            return;
        }
        let sources: Vec<String> = self.queue.iter().map(|f| f.path.clone()).collect();
        let dir = clean_path(&settings::resolve_output_dir(&self.output_text));
        let plan = naming::plan_outputs(&sources, &dir, self.file_name_mode);
        for (item, (_, dst)) in self.queue.iter_mut().zip(plan.into_iter()) {
            item.planned = Some(dst);
        }
        self.preview_dirty = false;
    }

    fn reset_rows(&mut self) {
        for f in &mut self.queue {
            f.status = RowStatus::Pending;
            f.expanded = false;
        }
    }

    /// Look up a task by its stable id across both lists. Finished rows are
    /// moved to `completed` straight away, yet the footer still needs their
    /// final status (a failure must not count as completed work).
    fn find_item(&self, id: ItemId) -> Option<&FileItem> {
        self.queue.iter().chain(self.completed.iter()).find(|f| f.id == id)
    }

    fn set_notice(&mut self, kind: NoticeKind, title: String, body: String) {
        self.notice = Some(Notice { kind, title, body });
    }

    fn set_status(&mut self, text: String) {
        self.status_text = text;
    }

    fn add_files_dialog(&mut self) {
        if self.is_busy() {
            self.set_notice(NoticeKind::Info, self.t("status_cannot_add").into(), String::new());
            return;
        }
        let picked = rfd::FileDialog::new()
            .set_title(self.t("fd_select_videos"))
            .add_filter(self.t("fd_video_files"), &["mp4", "mov", "mkv", "avi", "wmv", "flv", "webm", "m4v", "mts", "m2ts"])
            .add_filter(self.t("fd_all_files"), &["*"])
            .pick_files();
        let Some(paths) = picked else { return };
        let paths: Vec<String> = paths.into_iter().map(|p| p.to_string_lossy().into_owned()).collect();
        let (added, _) = self.add_paths(paths);
        let total = self.queue.len();
        let status = tf(self.lang, "status_added_files", &[("n", &added.to_string()), ("total", &total.to_string())]);
        self.set_status(status);
        let line = tf(self.lang, "log_added_files", &[("n", &added.to_string())]);
        self.log_normal(line);
        self.notice = None;
    }

    fn add_folder_dialog(&mut self) {
        if self.is_busy() {
            self.set_notice(NoticeKind::Info, self.t("status_cannot_add").into(), String::new());
            return;
        }
        let Some(folder) = rfd::FileDialog::new().set_title(self.t("fd_select_folder")).pick_folder() else { return };
        let folder = folder.to_string_lossy().into_owned();
        let videos = videos_in_folder(&folder);
        let (added, _) = self.add_paths(videos);
        let status = tf(self.lang, "status_added_folder", &[("n", &added.to_string())]);
        self.set_status(status);
        let line = tf(self.lang, "log_added_folder", &[("path", &folder), ("n", &added.to_string())]);
        self.log_normal(line);
        self.notice = None;
    }

    fn load_list_dialog(&mut self) {
        if self.is_busy() {
            self.set_notice(NoticeKind::Info, self.t("status_cannot_add").into(), String::new());
            return;
        }
        let Some(path) = rfd::FileDialog::new()
            .set_title(self.t("fd_select_list"))
            .add_filter(self.t("fd_text_files"), &["txt"])
            .add_filter(self.t("fd_all_files"), &["*"])
            .pick_file()
        else {
            return;
        };
        let path = path.to_string_lossy().into_owned();
        let _ = self.load_list_file(&path);
    }

    fn load_list_file(&mut self, path: &str) -> Result<usize, String> {
        match std::fs::read_to_string(path) {
            Ok(text) => {
                let base = Path::new(path).parent().map(|p| p.to_path_buf()).unwrap_or_default();
                let mut entries = Vec::new();
                for (i, raw) in text.lines().enumerate() {
                    let line = if i == 0 { raw.trim_start_matches('\u{feff}').trim() } else { raw.trim() };
                    if line.is_empty() || line.starts_with('#') {
                        continue;
                    }
                    let joined = if Path::new(line).is_absolute() {
                        PathBuf::from(line)
                    } else {
                        base.join(line)
                    };
                    if joined.is_file() {
                        entries.push(joined.to_string_lossy().into_owned());
                    }
                }
                let (added, _) = self.add_paths(entries);
                let status = tf(self.lang, "status_loaded_files", &[("n", &added.to_string()), ("path", path)]);
                self.set_status(status);
                let line = tf(self.lang, "log_loaded_list", &[("path", path), ("n", &added.to_string())]);
                self.log_normal(line);
                Ok(added)
            }
            Err(err) => {
                let body = tf(self.lang, "mb_load_failed", &[("err", &err.to_string())]);
                self.set_notice(NoticeKind::Error, self.t("mb_error_title").into(), body.clone());
                Err(body)
            }
        }
    }

    fn handle_drop(&mut self, paths: Vec<String>) {
        if self.is_busy() {
            self.set_status(self.t("status_cannot_add").into());
            self.set_notice(NoticeKind::Info, self.t("status_cannot_add").into(), String::new());
            return;
        }
        let mut total_added = 0usize;
        for raw in paths {
            let path = raw.trim().trim_matches('"').to_string();
            let p = Path::new(&path);
            if p.is_dir() {
                let videos = videos_in_folder(&path);
                let added = self.add_paths(videos).0;
                let line = tf(self.lang, "log_dropped_folder", &[("path", &path), ("n", &added.to_string())]);
                self.log_normal(line);
                total_added += added;
            } else if p.is_file() {
                if path.to_lowercase().ends_with(".txt") {
                    let before = self.queue.len();
                    let _ = self.load_list_file(&path);
                    total_added += self.queue.len().saturating_sub(before);
                    continue;
                }
                if naming::is_video_path(p) {
                    total_added += self.add_paths(vec![path]).0;
                }
            }
        }
        let status = tf(self.lang, "status_added_drop", &[("n", &total_added.to_string()), ("total", &self.queue.len().to_string())]);
        self.set_status(status);
        let line = tf(self.lang, "log_drop_complete", &[("n", &total_added.to_string())]);
        self.log_normal(line);
        if total_added > 0 {
            self.notice = None;
        }
    }

    fn handle_initial_paths(&mut self, args: Vec<String>) {
        let mut videos = Vec::new();
        for raw in args {
            let path = raw.trim().trim_matches('"').to_string();
            let p = Path::new(&path);
            if p.is_dir() {
                let line = tf(self.lang, "log_initial_folder", &[("path", &path)]);
                self.log_normal(line);
                videos.extend(videos_in_folder(&path));
            } else if p.is_file() {
                if path.to_lowercase().ends_with(".txt") {
                    let _ = self.load_list_file(&path);
                } else if naming::is_video_path(p) {
                    videos.push(path);
                }
            }
        }
        self.add_paths(videos);
        let status = tf(self.lang, "status_loaded_cmdline", &[("n", &self.queue.len().to_string())]);
        self.set_status(status);
    }

    fn remove_selected(&mut self) {
        if self.queue.is_empty() {
            return;
        }
        if self.is_busy() {
            self.set_status(self.t("status_cannot_add").into());
            return;
        }
        if self.selected.is_empty() {
            self.set_status(self.t("status_nothing_selected").into());
            return;
        }
        let mut indices: Vec<usize> = self.selected.iter().copied().collect();
        indices.sort_unstable();
        let removed = indices.len();
        for idx in indices.into_iter().rev() {
            if idx < self.queue.len() {
                self.queue.remove(idx);
            }
        }
        self.selected.clear();
        self.focus_idx = None;
        self.anchor_idx = None;
        self.preview_dirty = true;
        let status = tf(self.lang, "status_removed", &[("n", &removed.to_string()), ("total", &self.queue.len().to_string())]);
        self.set_status(status);
        let line = tf(self.lang, "log_removed", &[("n", &removed.to_string())]);
        self.log_normal(line);
        self.completion = None;
    }

    /// "Clear queue" empties only the pending queue. Anything already finished
    /// stays in the completed list as history.
    fn clear_queue(&mut self) {
        if self.is_busy() {
            self.set_status(self.t("status_cannot_add").into());
            return;
        }
        self.queue.clear();
        self.selected.clear();
        self.focus_idx = None;
        self.anchor_idx = None;
        self.preview_dirty = false;
        self.completion = None;
        self.set_status(self.t("status_queue_cleared").into());
    }

    /// "Clear completed" forgets the finished history. Pending rows and the
    /// files written to disk are left exactly as they are.
    fn clear_completed(&mut self) {
        self.completed.clear();
        self.completion = None;
        self.set_status(self.t("status_completed_cleared").into());
    }

    fn remove_completed(&mut self, id: ItemId) {
        let Some(pos) = self.completed.iter().position(|f| f.id == id) else { return };
        self.completed.remove(pos);
        self.completion = None;
        self.set_status(self.t("status_completed_removed").into());
    }

    /// Retry a failed attempt: it becomes a waiting task again. Successes are
    /// never requeued automatically or by accident, only failed rows offer it.
    fn requeue_completed(&mut self, id: ItemId) {
        if self.is_busy() {
            self.set_status(self.t("status_cannot_add").into());
            return;
        }
        let Some(pos) = self.completed.iter().position(|f| f.id == id) else { return };
        if !matches!(self.completed[pos].status, RowStatus::Failed { .. }) {
            return;
        }
        let key = self.completed[pos].path.to_lowercase();
        if self.queue.iter().any(|q| q.path.to_lowercase() == key) {
            self.set_status(self.t("status_already_pending").into());
            return;
        }
        let mut item = self.completed.remove(pos);
        item.status = RowStatus::Pending;
        item.expanded = false;
        item.planned = None;
        self.queue.push(item);
        self.preview_dirty = true;
        self.completion = None;
        let status = tf(self.lang, "status_requeued", &[("n", &self.queue.len().to_string())]);
        self.set_status(status);
    }

    // ---------------------------------------------------------------- batching

    fn begin_batch(&mut self, ctx: &egui::Context) {
        if self.is_busy() {
            self.set_notice(NoticeKind::Info, self.t("mb_busy_title").into(), self.t("mb_busy_msg").into());
            return;
        }
        if self.is_updating() {
            self.set_notice(NoticeKind::Info, self.t("update_running_title").into(), self.t("update_running_msg").into());
            return;
        }
        if self.queue.is_empty() {
            self.set_notice(NoticeKind::Warn, self.t("mb_no_files_title").into(), self.t("mb_no_files_msg").into());
            return;
        }
        if !self.probing_done {
            self.set_notice(NoticeKind::Info, self.t("probing").into(), String::new());
            return;
        }
        let Some(backend) = self.backend() else {
            self.set_notice(NoticeKind::Error, self.t("mb_no_encoder_title").into(), self.t("mb_no_encoder_msg").into());
            return;
        };
        let backend_key = backend.key;

        let output_dir = settings::resolve_output_dir(&self.output_text);
        let output_dir = clean_path(&output_dir);
        if self.output_text.trim().is_empty() {
            self.output_text = output_dir.clone();
            self.preview_dirty = true;
        }
        let created = std::fs::create_dir_all(&output_dir).is_ok() && Path::new(&output_dir).is_dir();
        if !created {
            let body = tf(self.lang, "mb_output_failed_msg", &[("path", &output_dir)]);
            self.set_notice(NoticeKind::Error, self.t("mb_output_failed_title").into(), body);
            return;
        }

        // Files deleted since they were added would otherwise fail one by one.
        let missing: Vec<String> = self.queue.iter().filter(|f| !Path::new(&f.path).is_file()).map(|f| f.path.clone()).collect();
        if !missing.is_empty() {
            for path in &missing {
                let line = tf(self.lang, "log_missing_source", &[("path", path)]);
                self.log(line, LogTone::Dim);
            }
            self.queue.retain(|f| Path::new(&f.path).is_file());
            self.selected.clear();
            self.focus_idx = None;
            self.anchor_idx = None;
            self.preview_dirty = true;
            let body = tf(self.lang, "mb_missing_source_msg", &[("n", &missing.len().to_string())]);
            self.set_notice(NoticeKind::Warn, self.t("mb_missing_source_title").into(), body);
            if self.queue.is_empty() {
                return;
            }
        } else {
            self.notice = None;
        }

        self.reset_rows();
        // Only the pending queue is submitted. Completed and failed rows stay
        // in the completed list and are never picked up again here.
        let sources: Vec<String> = self.queue.iter().map(|f| f.path.clone()).collect();
        let item_ids: Vec<ItemId> = self.queue.iter().map(|f| f.id).collect();
        // Defensive re-check right before planning: the batch must never use
        // original names when any of its unfinished sources shares the output
        // folder. `plan_outputs` enforces the same gate independently.
        self.enforce_file_name_policy();
        let file_name_mode = self.effective_file_name_mode();
        let plan = naming::plan_outputs(&sources, &output_dir, file_name_mode);
        let finals: Vec<String> = plan.iter().map(|(_, dst)| dst.clone()).collect();
        for (item, dst) in self.queue.iter_mut().zip(finals.iter()) {
            item.planned = Some(dst.clone());
        }
        self.preview_dirty = false;
        self.selected.clear();
        self.focus_idx = None;
        self.anchor_idx = None;

        let quality = self.quality;
        let resolution = self.resolution;
        let concurrency = self.concurrency.clamp(1, 16) as usize;
        let batch_id = self.next_batch_id;
        self.next_batch_id += 1;
        let total = sources.len();
        let job = BatchJob {
            batch_id,
            ffmpeg: self.ffmpeg_cmd.clone(),
            backend_key: backend.key.to_string(),
            quality,
            resolution,
            file_name_mode,
            concurrency,
            output_dir: output_dir.clone(),
            sources: sources.clone(),
            finals: finals.clone(),
        };
        let (control, rx) = worker::spawn_batch(job, None);
        self.worker_rx = Some(rx);
        self.batch = Some(BatchRun {
            id: batch_id,
            control: Some(control),
            active_elapsed: 0.0,
            active_since: Some(Instant::now()),
            phase: BatchPhase::Running,
            backend_key,
            quality,
            resolution,
            file_name_mode,
            item_ids,
            total,
            finished: 0,
            succeeded: 0,
            failed: 0,
            fractions: vec![0.0; total],
            displayed: vec![0.0; total],
            stopping: false,
        });
        self.completion = None;
        self.has_errors = false;
        self.copied_at = None;

        // Log the run exactly the way 1.0.2 did.
        let lang = self.lang;
        let qlabel = tr(lang, quality.label_key());
        let rlabel = tr(lang, resolution.label_key());
        let start_line = tf(
            lang,
            "log_start",
            &[
                ("total", &total.to_string()),
                ("n", &concurrency.to_string()),
                ("label", backend.label),
                ("quality", qlabel),
                ("resolution", rlabel),
            ],
        );
        self.log(start_line, LogTone::Accent);
        self.log_output_plan(&sources, &finals, &output_dir);
        if backend.codec == "libsvtav1" {
            let line = tf(lang, "log_cpu_slow", &[]);
            self.log(line, LogTone::Dim);
        }
        self.scroll_to_idx = Some(0);
        ctx.request_repaint();
    }

    fn log_output_plan(&mut self, sources: &[String], finals: &[String], output_dir: &str) {
        let lang = self.lang;
        let line = tf(lang, "log_output_dir", &[("path", output_dir)]);
        self.log_normal(line);
        let out_key = norm_key(output_dir);
        if !output_dir.is_empty() && sources.iter().all(|s| norm_key(&parent_dir(s)) == out_key) {
            let warn = tf(lang, "log_output_overwrites", &[]);
            self.log(warn, LogTone::Dim);
        }
        for (src, dst) in sources.iter().zip(finals.iter()) {
            let line = tf(lang, "log_output_planned", &[("src", src), ("dst", dst)]);
            self.log_normal(line);
        }
    }

fn saved_task_pct(task: &crate::session::SavedTask) -> Option<f64> {
        let total = task.duration?;
        if total > 0.0 && task.checkpoint.boundary > 0.0 {
            Some((task.checkpoint.boundary / total * 100.0).clamp(0.0, 100.0))
        } else {
            None
        }
    }

    /// Load an unfinished batch left by Pause-and-exit or a crash. It always
    /// comes back as Paused; nothing starts encoding until the user resumes.
    fn restore_paused_session(&mut self) {
        let Some(path) = session::manifest_path() else { return };
        let saved = match session::load(&path) {
            Ok(Some(s)) => s,
            Ok(None) => return,
            Err(err) => {
                self.set_notice(NoticeKind::Error, self.t("restore_failed_title").into(), err);
                return;
            }
        };
        let Some(backend) = backend_by_key(&saved.backend_key) else {
            self.set_notice(NoticeKind::Error, self.t("restore_failed_title").into(), self.t("restore_failed_body").into());
            return;
        };
        let (Some(quality), Some(resolution)) = (Quality::from_key(&saved.quality), Resolution::from_key(&saved.resolution)) else {
            self.set_notice(NoticeKind::Error, self.t("restore_failed_title").into(), self.t("restore_failed_body").into());
            return;
        };
        let saved_name_mode = FileNameMode::from_key(&saved.name_mode).unwrap_or(FileNameMode::Original);
        let n = saved.tasks.len();
        if n == 0 {
            return;
        }
        let mut ids = vec![0 as ItemId; n];
        let mut fractions = vec![0.0f64; n];
        let mut queue = Vec::new();
        let mut completed = Vec::new();
        let mut succeeded = 0usize;
        let mut failed = 0usize;
        let mut pending_count = 0usize;
        for task in &saved.tasks {
            if task.slot >= n {
                continue;
            }
            let id = self.next_item_id;
            self.next_item_id += 1;
            let mut item = FileItem::from_path(id, task.source.clone());
            item.planned = Some(task.final_path.clone());
            ids[task.slot] = id;
            match task.state {
                SavedState::Done => {
                    item.status = RowStatus::Done { final_path: task.final_path.clone() };
                    completed.insert(0, item);
                    fractions[task.slot] = 1.0;
                    succeeded += 1;
                }
                SavedState::Failed => {
                    let detail = task.detail.clone().filter(|d| !d.trim().is_empty()).unwrap_or_else(|| task.source.clone());
                    item.status = RowStatus::Failed { detail };
                    completed.insert(0, item);
                    failed += 1;
                }
                SavedState::Pending | SavedState::Active => {
                    if let Some(pct) = Self::saved_task_pct(task) {
                        fractions[task.slot] = (pct / 100.0).clamp(0.0, 1.0);
                        item.status = RowStatus::Paused { pct: Some(pct) };
                    } else {
                        item.status = RowStatus::Pending;
                    }
                    queue.push(item);
                    pending_count += 1;
                }
            }
        }
        if pending_count == 0 {
            // A fully finished manifest is stale (normal completion removes
            // it). Do not invent a paused batch with nothing left to resume.
            session::remove(&path);
            return;
        }
        let finished = succeeded + failed;
        self.queue = queue;
        self.completed = completed;
        self.selected.clear();
        self.focus_idx = None;
        self.anchor_idx = None;
        self.preview_dirty = false;
        let batch_id = self.next_batch_id;
        self.next_batch_id += 1;
        let displayed = fractions.clone();
        self.batch = Some(BatchRun {
            id: batch_id,
            control: None,
            active_elapsed: saved.active_ms as f64 / 1000.0,
            active_since: None,
            phase: BatchPhase::Paused,
            backend_key: backend.key,
            quality,
            resolution,
            file_name_mode: saved_name_mode,
            item_ids: ids,
            total: n,
            finished,
            succeeded,
            failed,
            fractions,
            displayed,
            stopping: false,
        });
        self.worker_rx = None;
        self.completion = None;
        self.exit_after_stop = false;
        self.exit_after_pause = false;
        self.close_dialog = false;
        self.discard_paused_dialog = false;
        self.set_status(self.t("paused").into());
        self.notice = Some(Notice {
            kind: NoticeKind::Info,
            title: self.t("restored_notice_title").into(),
            body: tf(
                self.lang,
                "restored_notice_msg",
                &[("pending", &pending_count.to_string()), ("done", &succeeded.to_string())],
            ),
        });
        let line = tf(self.lang, "log_session_restored", &[("pending", &pending_count.to_string()), ("done", &succeeded.to_string())]);
        self.log(line, LogTone::Accent);
    }

    /// Whole-batch pause. No new files are claimed; every active encoder is
    /// asked to flush through FFmpeg's own graceful `q`.
    fn pause_batch(&mut self, ctx: &egui::Context) {
        let Some(batch) = &mut self.batch else { return };
        if batch.phase != BatchPhase::Running || batch.stopping {
            return;
        }
        if let Some(control) = &batch.control {
            control.pause();
        }
        batch.phase = BatchPhase::Pausing;
        let line = tf(self.lang, "log_pause_requested", &[]);
        self.set_status(self.t("pausing").into());
        self.log(line, LogTone::Dim);
        ctx.request_repaint();
    }

    /// Stop from the transport. Already-paused batches must be confirmed
    /// because stopping there discards saved progress.
    fn request_stop(&mut self, ctx: &egui::Context) {
        let Some(batch) = &self.batch else { return };
        if batch.phase == BatchPhase::Paused && !batch.stopping {
            self.discard_paused_dialog = true;
            ctx.request_repaint();
            return;
        }
        self.stop_batch(ctx);
    }

    fn stop_batch(&mut self, ctx: &egui::Context) {
        let Some(batch) = &mut self.batch else { return };
        if let Some(control) = &batch.control {
            control.stop();
        }
        batch.stopping = true;
        let line = tf(self.lang, "log_stop_requested", &[]);
        self.set_status(self.t("stopping").into());
        self.log(line, LogTone::Dim);
        ctx.request_repaint();
    }

    /// Resume the paused whole batch from its validated disk manifest.
    fn resume_batch(&mut self, ctx: &egui::Context) {
        let ffmpeg_cmd = self.ffmpeg_cmd.clone();
        let Some(phase) = self.batch.as_ref().map(|b| b.phase) else { return };
        if phase != BatchPhase::Paused {
            return;
        }
        let Some(path) = session::manifest_path() else {
            self.set_notice(NoticeKind::Error, self.t("restore_failed_title").into(), self.t("resume_missing_body").into());
            return;
        };
        let saved = match session::load(&path) {
            Ok(Some(s)) => s,
            Ok(None) => {
                self.set_notice(NoticeKind::Error, self.t("restore_failed_title").into(), self.t("resume_missing_body").into());
                return;
            }
            Err(err) => {
                self.set_notice(NoticeKind::Error, self.t("restore_failed_title").into(), err);
                return;
            }
        };
        let job = {
            let Some(run) = self.batch.as_ref() else { return };
            BatchJob {
                batch_id: run.id,
                ffmpeg: ffmpeg_cmd,
                backend_key: run.backend_key.to_string(),
                quality: run.quality,
                resolution: run.resolution,
                file_name_mode: run.file_name_mode,
                concurrency: saved.concurrency,
                output_dir: saved.output_dir.clone(),
                sources: saved.tasks.iter().map(|t| t.source.clone()).collect(),
                finals: saved.tasks.iter().map(|t| t.final_path.clone()).collect(),
            }
        };
        let (control, rx) = worker::spawn_batch(job, Some(saved));
        if let Some(run) = &mut self.batch {
            run.control = Some(control);
            run.phase = BatchPhase::Running;
            run.stopping = false;
            run.resume_timer();
        }
        self.worker_rx = Some(rx);
        self.notice = None;
        self.completion = None;
        self.set_status(self.t("processing_status").into());
        let line = tf(self.lang, "log_resume_requested", &[]);
        self.log(line, LogTone::Accent);
        ctx.request_repaint();
    }

    /// Confirmed discard from a paused batch: no process is running, so drop
    /// the saved workspace and return unfinished rows to a neutral pending
    /// state, keeping completed history intact.
    fn confirm_discard_paused(&mut self, ctx: &egui::Context) {
        self.discard_paused_dialog = false;
        let Some(run) = self.batch.take() else { return };
        if run.phase != BatchPhase::Paused {
            self.batch = Some(run);
            return;
        }
        if let Ok(Some(saved)) = session::load(&session::manifest_path().unwrap_or_default()) {
            for task in &saved.tasks {
                if matches!(task.state, SavedState::Pending | SavedState::Active) {
                    session::remove_work_dir(Path::new(&task.work_dir), &saved.output_dir);
                }
            }
            let _ = std::fs::remove_dir_all(session::work_root(&saved.output_dir, &saved.uid));
            let base = session::hidden_work_base(&saved.output_dir);
            let _ = std::fs::remove_dir(base.join("work"));
            let _ = std::fs::remove_dir(base);
        }
        self.notice = None;
        if let Some(path) = session::manifest_path() {
            session::remove(&path);
        }
        for &id in &run.item_ids {
            if let Some(file) = self.queue.iter_mut().find(|f| f.id == id) {
                file.status = RowStatus::Pending;
                file.expanded = false;
            }
        }
        let elapsed = run.active_elapsed();
        self.completion = Some(Completion {
            stopped: true,
            done: run.succeeded,
            failed: run.failed,
            total: run.total,
            elapsed,
        });
        self.worker_rx = None;
        self.exit_after_stop = false;
        self.exit_after_pause = false;
        self.set_status(self.t("stopped_by_user").into());
        let line = tf(self.lang, "log_paused_discarded", &[]);
        self.log(line, LogTone::Dim);
        self.save_now();
        ctx.request_repaint();
    }

    fn poll_worker(&mut self, ctx: &egui::Context) {
        let mut events = Vec::new();
        if let Some(rx) = &self.worker_rx {
            while let Ok(ev) = rx.try_recv() {
                events.push(ev);
            }
        }
        if events.is_empty() {
            return;
        }
        let lang = self.lang;
        for ev in events {
            match ev {
                WorkerEvent::FileStarted { batch_id, idx } => {
                    let Some(batch) = self.batch.as_ref().filter(|b| b.id == batch_id) else { continue };
                    let Some(id) = batch.item_ids.get(idx).copied() else { continue };
                    let saved_pct = if batch.fractions[idx] > 0.0 { Some(batch.fractions[idx] * 100.0) } else { Some(0.0) };
                    let Some(file) = self.queue.iter_mut().find(|f| f.id == id) else { continue };
                    file.status = RowStatus::Running { pct: saved_pct, eta: None, finalizing: false };
                    file.expanded = false;
                    let path = file.path.clone();
                    let line = tf(lang, "log_queued", &[("path", &path)]);
                    self.log_normal(line);
                }
                WorkerEvent::FileProgress { batch_id, idx, pct, eta, .. } => {
                    let Some(batch) = &mut self.batch else { continue };
                    if batch.id != batch_id || idx >= batch.fractions.len() {
                        continue;
                    }
                    let Some(&id) = batch.item_ids.get(idx) else { continue };
                    if let Some(p) = pct {
                        batch.fractions[idx] = (p / 100.0).clamp(0.0, 1.0);
                    }
                    let Some(file) = self.queue.iter_mut().find(|f| f.id == id) else { continue };
                    if matches!(file.status, RowStatus::Running { finalizing: true, .. }) {
                        continue;
                    }
                    let shown = match &file.status {
                        RowStatus::Running { pct: Some(prev), .. } => Some(pct.unwrap_or(*prev)),
                        _ => Some(pct.unwrap_or(0.0)),
                    };
                    file.status = RowStatus::Running { pct: shown, eta, finalizing: false };
                }
                WorkerEvent::FileFinalizing { batch_id, idx } => {
                    let Some(batch) = &mut self.batch else { continue };
                    if batch.id != batch_id || idx >= batch.fractions.len() {
                        continue;
                    }
                    let Some(&id) = batch.item_ids.get(idx) else { continue };
                    batch.fractions[idx] = 1.0;
                    let Some(file) = self.queue.iter_mut().find(|f| f.id == id) else { continue };
                    file.status = RowStatus::Running { pct: Some(100.0), eta: None, finalizing: true };
                    let path = file.path.clone();
                    let line = tf(lang, "log_finalizing", &[("path", &path)]);
                    self.log(line, LogTone::Dim);
                }
                WorkerEvent::FileFinished { batch_id, idx, outcome } => {
                    let Some(batch) = &mut self.batch else { continue };
                    if batch.id != batch_id || idx >= batch.fractions.len() {
                        continue;
                    }
                    let Some(&id) = batch.item_ids.get(idx) else { continue };
                    // Finished rows leave the pending queue at once; `id` keeps
                    // this event attached to the right task regardless of how
                    // many neighbours have already moved.
                    let Some(pos) = self.queue.iter().position(|f| f.id == id) else { continue };
                    let source = self.queue[pos].path.clone();
                    match outcome {
                        FileOutcome::Done { final_path } => {
                            batch.finished += 1;
                            batch.succeeded += 1;
                            batch.fractions[idx] = 1.0;
                            batch.displayed[idx] = 1.0;
                            let mut item = self.queue.remove(pos);
                            item.status = RowStatus::Done { final_path: final_path.clone() };
                            item.expanded = false;
                            self.completed.insert(0, item);
                            self.selected.clear();
                            self.focus_idx = None;
                            self.anchor_idx = None;
                            let line = tf(lang, "log_done", &[("path", &final_path)]);
                            self.log(line, LogTone::Good);
                        }
                        FileOutcome::Failed { kind, detail } => {
                            batch.finished += 1;
                            batch.failed += 1;
                            // A failure is finished, not done: keep it out of the
                            // progress numerator so the ruler and ETA only measure
                            // work that can still produce an output.
                            batch.fractions[idx] = 0.0;
                            batch.displayed[idx] = 0.0;
                            let (log_text, row_detail) = match &kind {
                                FailKind::SpawnMissing => {
                                    (tf(lang, "log_ffmpeg_missing", &[("path", &source)]), detail.clone())
                                }
                                FailKind::SpawnOther(err) => {
                                    let base = tf(lang, "log_failed", &[("path", &source)]);
                                    (format!("{base}\n{err}"), err.clone())
                                }
                                FailKind::Exit(code) => {
                                    let base = tf(lang, "log_failed", &[("path", &source)]);
                                    let full = if detail.is_empty() { base } else { format!("{base}\n{detail}") };
                                    let rd = if detail.is_empty() {
                                        tf(lang, "err_exit", &[("code", &code.to_string())])
                                    } else {
                                        detail.clone()
                                    };
                                    (full, rd)
                                }
                                FailKind::Replace(err) => {
                                    let line = tf(lang, "log_replace_failed", &[("path", &source), ("err", err)]);
                                    (line, err.clone())
                                }
                            };
                            let row_detail = if row_detail.trim().is_empty() { source.clone() } else { row_detail };
                            let mut item = self.queue.remove(pos);
                            item.status = RowStatus::Failed { detail: row_detail };
                            item.expanded = false;
                            self.completed.insert(0, item);
                            self.selected.clear();
                            self.focus_idx = None;
                            self.anchor_idx = None;
                            self.log(log_text, LogTone::Bad);
                        }
                        FileOutcome::Canceled => {
                            batch.fractions[idx] = 0.0;
                            batch.displayed[idx] = 0.0;
                            let file = &mut self.queue[pos];
                            file.status = RowStatus::Pending;
                            file.expanded = false;
                            let line = tf(lang, "log_canceled", &[("path", &source)]);
                            self.log(line, LogTone::Dim);
                        }
                        FileOutcome::Paused { boundary, pct } => {
                            let saved_fraction = pct.unwrap_or(0.0) / 100.0;
                            batch.fractions[idx] = saved_fraction.clamp(0.0, 1.0);
                            batch.displayed[idx] = batch.fractions[idx];
                            let mut saved_line = None;
                            {
                                let file = &mut self.queue[pos];
                                if let (Some(p), true) = (pct, boundary > 0.0) {
                                    file.status = RowStatus::Paused { pct: Some(p) };
                                    let when = progress::format_seconds(boundary);
                                    saved_line = Some(tf(lang, "log_checkpoint_saved", &[("path", &source), ("time", &when), ("pct", &format!("{}", p.floor() as i64))]));
                                } else {
                                    file.status = RowStatus::Pending;
                                }
                                file.expanded = false;
                            }
                            if let Some(line) = saved_line {
                                self.log(line, LogTone::Dim);
                            }
                        }
                    }
                }
                WorkerEvent::AllFinished { batch_id, stopped, paused } => {
                    if self.batch.as_ref().map(|b| b.id) != Some(batch_id) {
                        continue;
                    }
                    if paused && !stopped {
                        let mut close_after = false;
                        if let Some(run) = &mut self.batch {
                            run.pause_timer();
                            run.phase = BatchPhase::Paused;
                            run.stopping = false;
                            run.control.take();
                            run.active_since = None;
                            for i in 0..run.displayed.len() {
                                run.displayed[i] = run.fractions[i];
                            }
                            let elapsed_ms = (run.active_elapsed() * 1000.0) as u64;
                            // Remember active (non-paused) elapsed time for UI restore.
                            if let Some(path) = session::manifest_path() {
                                if let Ok(Some(mut saved)) = session::load(&path) {
                                    saved.active_ms = elapsed_ms;
                                    let _ = session::save(&path, &saved);
                                }
                            }
                            let pending = self.queue.iter().filter(|f| matches!(f.status, RowStatus::Paused { .. } | RowStatus::Pending)).count();
                            let line = tf(lang, "log_pause_complete", &[("n", &pending.to_string())]);
                            self.log(line, LogTone::Normal);
                            self.set_status(self.t("paused").into());
                            self.notice = None;
                            self.completion = None;
                            self.worker_rx = None;
                            self.save_now();
                            if self.exit_after_pause {
                                close_after = true;
                            }
                        }
                        if close_after {
                            self.exit_after_pause = false;
                            ctx.send_viewport_cmd(ViewportCommand::Close);
                        }
                        ctx.request_repaint();
                        continue;
                    }
                    if let Some(mut run) = self.batch.take() {
                        run.pause_timer();
                        let elapsed = run.active_elapsed();
                        let stopped = stopped || run.stopping;
                        self.completion = Some(Completion {
                            stopped,
                            done: run.succeeded,
                            failed: run.failed,
                            total: run.total,
                            elapsed,
                        });
                        self.set_status(self.t(if stopped { "stopped_by_user" } else { "done" }).into());
                        // A failure leaves the error dot on the main header's log
                        // button. Never pop the log window over the main UI; the
                        // user opens it when they want to inspect what happened.
                        run.control.take();
                    }
                    self.worker_rx = None;
                    self.save_now();
                    ctx.request_repaint();
                    if self.exit_after_stop || self.exit_after_pause {
                        self.exit_after_stop = false;
                        self.exit_after_pause = false;
                        ctx.send_viewport_cmd(ViewportCommand::Close);
                    }
                }
            }
        }
        ctx.request_repaint();
    }

    // ---------------------------------------------------------------- settings / actions

    fn apply_action(&mut self, action: Action, ctx: &egui::Context) {
        match action {
            Action::AddFiles => self.add_files_dialog(),
            Action::AddFolder => self.add_folder_dialog(),
            Action::LoadList => self.load_list_dialog(),
            Action::ClearQueue => self.clear_queue(),
            Action::RemoveSelected => self.remove_selected(),
            Action::ClearSelection => {
                self.selected.clear();
                self.focus_idx = None;
                self.anchor_idx = None;
            }
            Action::ClearCompleted => self.clear_completed(),
            Action::RemoveCompleted(id) => self.remove_completed(id),
            Action::RequeueCompleted(id) => self.requeue_completed(id),
            Action::Start => self.begin_batch(ctx),
            Action::Stop => self.request_stop(ctx),
            Action::Pause => self.pause_batch(ctx),
            Action::Resume => self.resume_batch(ctx),
            Action::ConfirmDiscardPaused => self.confirm_discard_paused(ctx),
            Action::CloseDialogPauseExit => {
                self.close_dialog = false;
                self.save_now();
                if self.batch.is_some() {
                    self.exit_after_pause = true;
                    self.pause_batch(ctx);
                } else {
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
            }
            Action::ToggleTheme => {
                self.theme = self.theme.toggled();
                self.pal = theme::palette(self.theme);
                theme::install_style(ctx, self.theme);
                ctx.send_viewport_cmd(ViewportCommand::SetTheme(match self.theme {
                    ThemeKind::Dark => egui::SystemTheme::Dark,
                    ThemeKind::Light => egui::SystemTheme::Light,
                }));
                self.save_now();
                ctx.request_repaint();
            }
            Action::SetLang(lang) => {
                if lang != self.lang {
                    self.lang = lang;
                    theme::install_fonts(ctx, lang);
                    self.save_now();
                    ctx.request_repaint();
                }
            }
            Action::ShowLog => {
                if self.log_window_open {
                    // Already open (possibly behind the main window or
                    // minimized): raise it instead of creating a duplicate.
                    ctx.send_viewport_cmd_to(log_viewport_id(), ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd_to(log_viewport_id(), ViewportCommand::Focus);
                } else {
                    self.log_window_open = true;
                    self.log_focus_pending = true;
                    self.log_native_theme = None;
                    self.log_stick = true;
                }
                ctx.request_repaint();
            }
            Action::CopyLog => {
                let text: String = self.log.iter().map(LogLine::plain).collect::<Vec<_>>().join("\n");
                ctx.copy_text(text);
                self.copied_at = Some(Instant::now());
            }
            Action::ClearLog => {
                self.log.clear();
                self.has_errors = false;
                self.copied_at = None;
                self.log_stick = true;
            }
            Action::DismissNotice => self.notice = None,
            Action::OpenOutputFolder => {
                let dir = clean_path(&settings::resolve_output_dir(&self.output_text));
                explorer::open_folder(&dir);
            }
            Action::ChooseOutput => {
                if self.is_busy() {
                    return;
                }
                let current = self.output_text.trim().to_string();
                let start = if current.is_empty() {
                    self.queue.first().map(|f| f.folder.clone()).unwrap_or_else(settings::default_output_dir)
                } else {
                    current
                };
                let mut dialog = rfd::FileDialog::new().set_title(self.t("fd_select_output"));
                if Path::new(&start).is_dir() {
                    dialog = dialog.set_directory(&start);
                }
                if let Some(folder) = dialog.pick_folder() {
                    let folder = clean_path(&folder.to_string_lossy());
                    self.output_text = folder.clone();
                    self.preview_dirty = true;
                    self.enforce_file_name_policy();
                    self.refresh_preview();
                    let line = tf(self.lang, "log_output_dir", &[("path", &folder)]);
                    self.log_normal(line);
                    self.notice = None;
                    self.save_now();
                }
            }
            Action::ResetOutput => {
                if self.is_busy() {
                    return;
                }
                self.output_text = settings::default_output_dir();
                self.preview_dirty = true;
                self.enforce_file_name_policy();
                self.notice = None;
                self.save_now();
            }
            Action::SelectBackend(key) => {
                if self.probe_state(key) != ProbeState::Available {
                    return;
                }
                if self.selected_backend == Some(key) {
                    return;
                }
                self.selected_backend = Some(key);
                if let Some(backend) = backend_by_key(key) {
                    let line = tf(self.lang, "log_encoder_switched", &[("label", backend.label)]);
                    self.log(line, LogTone::Accent);
                }
                self.log_encoder_info();
                self.save_now();
            }
            Action::SetQuality(q) => {
                if self.quality == q {
                    return;
                }
                self.quality = q;
                let label = tr(self.lang, q.label_key());
                let line = tf(self.lang, "log_quality_switched", &[("label", label)]);
                self.log(line, LogTone::Accent);
                self.log_encoder_info();
                self.save_now();
            }
            Action::SetResolution(r) => {
                if self.resolution == r {
                    return;
                }
                self.resolution = r;
                let label = tr(self.lang, r.label_key());
                let line = tf(self.lang, "log_resolution_switched", &[("label", label)]);
                self.log(line, LogTone::Accent);
                self.log_encoder_info();
                self.save_now();
            }
            Action::SetFileNameMode(mode) => {
                // Original is not actionable while any unfinished source lives
                // in the output folder. RandomSuffix is always available.
                if mode == FileNameMode::Original && self.original_file_name_blocked() {
                    return;
                }
                if self.file_name_mode == mode {
                    return;
                }
                self.file_name_mode = mode;
                self.preview_dirty = true;
                let line = tf(self.lang, "log_filename_mode_switched", &[("mode", tr(self.lang, mode.label_key()))]);
                self.log(line, LogTone::Accent);
                self.save_now();
                ctx.request_repaint();
            }
            Action::StepConcurrency(delta) => {
                let next = (self.concurrency + delta).clamp(1, 16);
                if next != self.concurrency {
                    self.concurrency = next;
                    self.save_now();
                }
            }
            Action::RevealSource(id) => {
                if let Some(file) = self.queue.iter().find(|f| f.id == id) {
                    explorer::open_in_explorer(&file.path);
                }
            }
            Action::RevealCompletedSource(id) => {
                if let Some(file) = self.completed.iter().find(|f| f.id == id) {
                    explorer::open_in_explorer(&file.path);
                }
            }
            Action::RevealCompletedOutput(id) => {
                if let Some(FileItem { status: RowStatus::Done { final_path }, .. }) = self.completed.iter().find(|f| f.id == id) {
                    explorer::open_in_explorer(final_path);
                }
            }
            Action::ToggleCompletedError(id) => {
                if let Some(file) = self.completed.iter_mut().find(|f| f.id == id) {
                    if matches!(file.status, RowStatus::Failed { .. }) {
                        file.expanded = !file.expanded;
                    }
                }
            }
            Action::CopyPath(path) => {
                ctx.copy_text(path);
                self.copied_at = Some(Instant::now());
            }
            Action::StartUpdate => self.begin_update(ctx),
            Action::CloseDialogCancel => self.close_dialog = false,
            Action::CloseDialogQuit => {
                self.close_dialog = false;
                self.save_now();
                if self.is_busy() {
                    self.exit_after_stop = true;
                    self.stop_batch(ctx);
                } else {
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
            }
        }
    }
}

// ------------------------------------------------------------------ widgets

impl ConverterApp {
    fn button_colors(&self, kind: BtnKind, enabled: bool, hovered: bool, pressed: bool) -> (Color32, Color32, Stroke) {
        let p = &self.pal;
        if !enabled {
            return (p.raised, p.disabled, Stroke::new(1.0, p.line));
        }
        match kind {
            BtnKind::Primary => {
                let fill = if pressed { p.accent_pressed } else if hovered { p.accent_hover } else { p.accent };
                (fill, p.on_accent, Stroke::NONE)
            }
            BtnKind::Tonal => {
                let fill = if pressed { p.accent_tint } else if hovered { p.accent_tint_hi } else { p.accent_tint };
                let stroke = if hovered || pressed { p.accent } else { p.accent_border };
                (fill, p.accent_text, Stroke::new(1.0, stroke))
            }
            BtnKind::Secondary => {
                let fill = if pressed { p.pressed } else if hovered { p.raised_hover } else { p.raised };
                let stroke = if hovered || pressed { p.line_strong } else { p.line };
                (fill, p.text, Stroke::new(1.0, stroke))
            }
            BtnKind::Ghost => {
                let fill = if pressed { p.pressed } else if hovered { p.raised } else { Color32::TRANSPARENT };
                let stroke = if pressed { Stroke::new(1.0, p.line) } else { Stroke::NONE };
                (fill, if hovered { p.text } else { p.muted }, stroke)
            }
            BtnKind::Danger => {
                let fill = if pressed { p.danger_tint } else if hovered { icons::lerp_color(p.danger_tint, p.danger, 0.12) } else { p.danger_tint };
                let stroke = if hovered || pressed { p.danger } else { p.danger_border };
                (fill, p.danger, Stroke::new(1.0, stroke))
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn button(
        &self,
        ui: &mut Ui,
        rect: Rect,
        id: Id,
        label: &str,
        icon: Option<Icon>,
        kind: BtnKind,
        enabled: bool,
        font: FontId,
        radius: u8,
    ) -> (Response, bool) {
        let p = &self.pal;
        let sense = if enabled { Sense::click() } else { Sense::hover() };
        let mut resp = ui.interact(rect, id, sense);
        if enabled {
            resp = resp.on_hover_cursor(CursorIcon::PointingHand);
        }
        let hovered = enabled && resp.hovered();
        let pressed = enabled && resp.is_pointer_button_down_on();
        let key_click = enabled && resp.has_focus() && ui.input(|i| i.key_pressed(Key::Enter) || i.key_pressed(Key::Space));
        let (fill, fg, stroke) = self.button_colors(kind, enabled, hovered, pressed);
        let painter = ui.painter();
        if fill != Color32::TRANSPARENT {
            painter.rect_filled(rect, CornerRadius::same(radius), fill);
        }
        if stroke != Stroke::NONE {
            painter.rect_stroke(rect, CornerRadius::same(radius), stroke, StrokeKind::Inside);
        }
        // Focus ring sits outside the control, in amber.
        if resp.has_focus() && enabled {
            let ring = rect.expand(2.0);
            painter.rect_stroke(ring, CornerRadius::same(radius + 2), Stroke::new(1.5, p.accent), StrokeKind::Inside);
        }
        let icon_px = 15.0;
        let gap = 7.0;
        let text_w = painter.layout_no_wrap(label.to_string(), font.clone(), fg).size().x;
        let total_w = text_w + if icon.is_some() { icon_px + gap } else { 0.0 };
        let start_x = rect.center().x - total_w / 2.0;
        if let Some(ic) = icon {
            let ir = Rect::from_min_size(pos2(start_x, rect.center().y - icon_px / 2.0), Vec2::splat(icon_px));
            ic.paint(painter, ir, fg, 1.7, fill);
        }
        let tx = start_x + if icon.is_some() { icon_px + gap } else { 0.0 };
        painter.text(pos2(tx, rect.center().y), Align2::LEFT_CENTER, label, font, fg);
        let clicked = enabled && (resp.clicked() || key_click);
        (resp, clicked)
    }

    fn measure_button(&self, ui: &Ui, label: &str, icon: Option<Icon>, font: FontId, pad_x: f32) -> f32 {
        let tw = ui.painter().layout_no_wrap(label.to_string(), font, Color32::WHITE).size().x;
        tw + if icon.is_some() { 15.0 + 7.0 } else { 0.0 } + pad_x * 2.0
    }

    fn elide(&self, p: &egui::Painter, text: &str, font: &FontId, max_w: f32) -> String {
        if max_w <= 0.0 {
            return String::new();
        }
        let full = p.layout_no_wrap(text.to_string(), font.clone(), Color32::WHITE);
        if full.size().x <= max_w {
            return text.to_string();
        }
        let chars: Vec<char> = text.chars().collect();
        let mut lo = 0usize;
        let mut hi = chars.len();
        while lo < hi {
            let mid = (lo + hi + 1) / 2;
            let candidate: String = chars[..mid].iter().collect::<String>() + "…";
            let w = p.layout_no_wrap(candidate, font.clone(), Color32::WHITE).size().x;
            if w <= max_w {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        if lo == 0 {
            "…".to_string()
        } else {
            chars[..lo].iter().collect::<String>() + "…"
        }
    }

    fn elide_middle(&self, p: &egui::Painter, text: &str, font: &FontId, max_w: f32) -> String {
        if max_w <= 0.0 {
            return String::new();
        }
        let full = p.layout_no_wrap(text.to_string(), font.clone(), Color32::WHITE);
        if full.size().x <= max_w {
            return text.to_string();
        }
        let chars: Vec<char> = text.chars().collect();
        // Keep more of the tail than the head: folder names live at the end.
        for keep_total in (2..chars.len()).rev() {
            let head = keep_total / 3;
            let tail = keep_total - head;
            let candidate: String = chars[..head].iter().collect::<String>() + "…" + &chars[chars.len() - tail..].iter().collect::<String>();
            let w = p.layout_no_wrap(candidate.clone(), font.clone(), Color32::WHITE).size().x;
            if w <= max_w {
                return candidate;
            }
        }
        "…".to_string()
    }
}
// ------------------------------------------------------------------ frame

impl ConverterApp {
    pub fn update_ui(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        let dt = ((now - self.last_frame) as f32).clamp(0.0, 0.25);
        self.last_frame = now;

        // Closing the floating log window is local to that window: remember
        // that it is hidden, keep every entry, and keep the main batch running.
        let log_id = log_viewport_id();
        if self.log_window_open {
            let log_close_requested = ctx.input(|i| {
                i.raw.viewports.get(&log_id).map(|v| v.close_requested()).unwrap_or(false)
            });
            if log_close_requested {
                self.log_window_open = false;
                self.log_focus_pending = false;
                self.log_native_theme = None;
                self.copied_at = None;
            }
        }

        // The theme command sent while the window was being created can be lost;
        // once the event loop is running, re-apply the saved theme so a saved
        // light theme also gets a light native title bar on launch, not only
        // after a manual toggle.
        if let Some(at) = self.theme_sync_at {
            let settle = Duration::from_millis(260);
            if at.elapsed() >= settle {
                self.theme_sync_at = None;
                ctx.send_viewport_cmd(ViewportCommand::SetTheme(match self.theme {
                    ThemeKind::Dark => egui::SystemTheme::Dark,
                    ThemeKind::Light => egui::SystemTheme::Light,
                }));
                ctx.request_repaint();
            } else {
                ctx.request_repaint_after(settle - at.elapsed());
            }
        }

        // Native close button: ask before abandoning a running batch.
        let close_requested = ctx.input(|i| i.viewport().close_requested());
        if close_requested {
            if self.update_phase == UpdatePhase::Restarting {
                // The replacement has already been launched; let this process go.
                self.save_now();
            } else if let Some(batch) = &self.batch {
                if batch.phase == BatchPhase::Paused {
                    // Saved already: closing keeps the disk manifest for next
                    // launch. No progress can be lost here.
                    self.save_now();
                } else {
                    ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                    if self.close_dialog {
                        self.apply_action(Action::CloseDialogQuit, ctx);
                    } else {
                        self.close_dialog = true;
                    }
                }
            } else if self.is_updating() {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                self.set_notice(NoticeKind::Info, self.t("update_running_title").into(), self.t("update_running_msg").into());
            } else {
                self.save_now();
            }
        }

        self.poll_probe(ctx);
        self.poll_worker(ctx);
        self.poll_update(ctx);

        // Smooth the per-file progress so bars glide between ffmpeg reports.
        if let Some(batch) = &mut self.batch {
            if batch.phase != BatchPhase::Paused {
                for i in 0..batch.displayed.len() {
                    let target = batch.fractions[i].clamp(0.0, 1.0);
                    let cur = batch.displayed[i];
                    let k = if target >= 1.0 { 1.0 - (-dt * 14.0).exp() } else { 1.0 - (-dt * 7.0).exp() };
                    batch.displayed[i] = cur + (target - cur) * k as f64;
                }
            }
        }
        if let Some(t) = self.output_dirty_at {
            if t.elapsed() > Duration::from_millis(550) {
                self.save_now();
            }
        }
        if let Some(t) = self.copied_at {
            if t.elapsed() > Duration::from_millis(1600) {
                self.copied_at = None;
            }
        }

        // Files dropped onto the window.
        let dropped: Vec<String> = ctx.input(|i| {
            i.raw.dropped_files.iter().map(|f| f.path().to_string_lossy().into_owned()).collect()
        });
        if !dropped.is_empty() {
            self.handle_drop(dropped);
        }
        let drop_hover = ctx.input(|i| !i.raw.hovered_files.is_empty());
        if drop_hover {
            ctx.set_cursor_icon(CursorIcon::Copy);
        }

        // Adding/removing tasks or editing the output folder can create or clear
        // the same-folder conflict. Materialise a forced switch before any
        // preview is planned for this frame.
        self.enforce_file_name_policy();
        self.refresh_preview();

        let pal = self.pal.clone();
        let full = ui.max_rect();
        let painter = ui.painter().clone();
        painter.rect_filled(full, CornerRadius::ZERO, pal.bg);

        let header = Rect::from_min_max(full.min, pos2(full.max.x, full.min.y + HEADER_H));
        let footer = Rect::from_min_max(pos2(full.min.x, full.max.y - FOOTER_H), full.max);
        let body = Rect::from_min_max(pos2(full.min.x, header.bottom()), pos2(full.max.x, footer.top()));
        let sidebar_w = SIDEBAR_W.min((body.width() * 0.42).max(300.0));
        let sidebar = Rect::from_min_max(pos2(body.right() - sidebar_w, body.top()), body.max);
        let queue = Rect::from_min_max(body.min, pos2(body.right() - sidebar_w, body.bottom()));

        let mut actions: Vec<Action> = Vec::new();
        self.draw_header(ui, ctx, header, &mut actions);
        self.draw_sidebar(ui, ctx, sidebar, &mut actions);
        self.draw_queue(ui, ctx, queue, drop_hover, now as f32, &mut actions);
        self.draw_footer(ui, ctx, footer, &mut actions);
        if drop_hover {
            self.draw_drop_overlay(&painter, full, now as f32);
        }
        if self.close_dialog {
            self.draw_close_dialog(ctx);
        }
        if self.discard_paused_dialog {
            self.draw_discard_paused_dialog(ctx);
        }
        self.draw_update_dialogs(ctx);

        for action in actions {
            self.apply_action(action, ctx);
        }

        // The log lives in its own native viewport/window. It is rendered
        // immediately here (sharing `self` with the main UI without cloning or
        // locking the log), can take keyboard focus on its own, and simply
        // stops being shown when its X is clicked. The main window is never
        // resized or crowded by it.
        if self.log_window_open {
            let builder = egui::ViewportBuilder::default()
                .with_title(self.t("log_window_title"))
                .with_inner_size(LOG_WINDOW_SIZE)
                .with_min_inner_size(LOG_WINDOW_MIN_SIZE)
                .with_resizable(true)
                .with_active(true);
            let mut log_actions: Vec<Action> = Vec::new();
            ctx.show_viewport_immediate(log_id, builder, |ui, _class| {
                self.draw_log_window(ui, &mut log_actions);
            });
            if self.log_focus_pending {
                self.log_focus_pending = false;
                ctx.send_viewport_cmd_to(log_id, ViewportCommand::Focus);
                ctx.request_repaint();
            }
            if !log_actions.is_empty() {
                for action in log_actions {
                    self.apply_action(action, ctx);
                }
                ctx.request_repaint();
            }
        }

        // Keep the clock moving for the states that animate.
        let animating = self.batch.as_ref().map(|b| b.phase != BatchPhase::Paused).unwrap_or(false);
        let needs_clock = animating || !self.probing_done || self.queue.is_empty() || self.close_dialog || self.discard_paused_dialog || self.update_needs_poll();
        if needs_clock {
            ctx.request_repaint_after(Duration::from_millis(50));
        } else if self.copied_at.is_some() {
            ctx.request_repaint_after(Duration::from_millis(120));
        }
        if let Some(t) = self.output_dirty_at {
            let remain = Duration::from_millis(550).saturating_sub(t.elapsed());
            ctx.request_repaint_after(remain.max(Duration::from_millis(30)));
        }
    }

    fn draw_header(&mut self, ui: &mut Ui, _ctx: &egui::Context, rect: Rect, actions: &mut Vec<Action>) {
        let p = self.pal.clone();
        let lang = self.lang;
        let painter = ui.painter().clone();
        painter.rect_filled(rect, CornerRadius::ZERO, p.bar);
        painter.hline(rect.x_range(), rect.bottom() - 0.5, Stroke::new(1.0, p.line));
        // A thin amber glint along the very top, like light catching a panel edge.
        painter.hline(rect.x_range(), rect.top() + 0.5, Stroke::new(1.0, with_alpha(p.accent, if p.dark { 0.10 } else { 0.0 })));

        let cy = rect.center().y;
        let logo_size = 34.0;
        let logo_rect = Rect::from_min_size(pos2(rect.left() + PAD_X, cy - logo_size / 2.0), Vec2::splat(logo_size));
        icons::logo(&painter, logo_rect, &p);

        let wx = logo_rect.right() + 13.0;
        let word_font = theme::font_display(21.0);
        let r1 = painter.text(pos2(wx, cy - 7.0), Align2::LEFT_CENTER, "AV1", word_font.clone(), p.accent_text);
        let r2 = painter.text(pos2(r1.right(), cy - 7.0), Align2::LEFT_CENTER, " Batch Converter", word_font, p.text);
        painter.text(pos2(wx + 1.0, cy + 11.5), Align2::LEFT_CENTER, tr(lang, "tagline"), theme::font(11.5), p.muted);
        self.draw_header_update(ui, &painter, r2.right(), cy - 7.0, actions);

        let mut x = rect.right() - PAD_X;

        // Theme toggle.
        let theme_rect = Rect::from_center_size(pos2(x - 17.0, cy), Vec2::splat(34.0));
        x -= 34.0 + 8.0;
        let (resp, clicked) = self.button(ui, theme_rect, Id::new("btn_theme"), "", None, BtnKind::Ghost, true, theme::font(12.0), 9);
        let hovered = resp.hovered();
        let glyph_bg = if hovered { p.raised } else { p.bar };
        let glyph_col = if hovered { p.accent_text } else { p.muted };
        let glyph_rect = Rect::from_center_size(theme_rect.center(), Vec2::splat(17.0));
        if self.theme == ThemeKind::Dark {
            icons::sun(&painter, glyph_rect, glyph_col, 1.6);
        } else {
            icons::moon(&painter, glyph_rect, glyph_col, 1.6, glyph_bg);
        }
        let _ = resp.on_hover_text(tr(lang, "tip_theme"));
        if clicked {
            actions.push(Action::ToggleTheme);
        }

        // Language segmented pill: 中 | 日 | EN.
        let seg_w = [34.0f32, 34.0, 38.0];
        let pill_w: f32 = seg_w.iter().sum::<f32>() + 6.0;
        let pill_rect = Rect::from_center_size(pos2(x - pill_w / 2.0, cy), vec2(pill_w, 32.0));
        x -= pill_w + 8.0;
        painter.rect_filled(pill_rect, CornerRadius::same(9), p.raised);
        painter.rect_stroke(pill_rect, CornerRadius::same(9), Stroke::new(1.0, p.line), StrokeKind::Inside);
        let langs = [(Lang::Zh, "中"), (Lang::Ja, "日"), (Lang::En, "EN")];
        let mut sx = pill_rect.left() + 3.0;
        for ((l, label), sw) in langs.iter().zip(seg_w.iter()) {
            let cell = Rect::from_min_size(pos2(sx, pill_rect.top() + 3.0), vec2(*sw, 26.0));
            sx += *sw;
            let active = *l == lang;
            let r = ui.interact(cell, Id::new(("lang_seg", l.key())), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            let key_click = r.has_focus() && ui.input(|i| i.key_pressed(Key::Enter) || i.key_pressed(Key::Space));
            if active {
                painter.rect_filled(cell, CornerRadius::same(6), p.accent_tint);
                painter.rect_stroke(cell, CornerRadius::same(6), Stroke::new(1.0, p.accent_border), StrokeKind::Inside);
                painter.text(cell.center(), Align2::CENTER_CENTER, *label, theme::font_semibold(12.0), p.accent_text);
            } else {
                if r.hovered() {
                    painter.rect_filled(cell, CornerRadius::same(6), p.raised_hover);
                }
                let col = if r.hovered() { p.text } else { p.muted };
                painter.text(cell.center(), Align2::CENTER_CENTER, *label, theme::font(12.0), col);
            }
            if r.has_focus() {
                painter.rect_stroke(cell.expand(1.0), CornerRadius::same(7), Stroke::new(1.5, p.accent), StrokeKind::Inside);
            }
            let r = r.on_hover_text(tr(lang, "tip_language"));
            if r.clicked() || key_click {
                actions.push(Action::SetLang(*l));
            }
        }

        // Log window button. It always opens or raises the separate native log
        // window; closing that window (or its X) never discards the history.
        let log_open = self.log_window_open;
        let log_label = tr(lang, "show_log");
        let log_font = theme::font_semibold(12.5);
        let lw = self.measure_button(ui, log_label, Some(Icon::List), log_font.clone(), 11.0);
        let log_rect = Rect::from_center_size(pos2(x - lw / 2.0, cy), vec2(lw, 32.0));
        let lr = ui.interact(log_rect, Id::new("btn_log"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        let lkey = lr.has_focus() && ui.input(|i| i.key_pressed(Key::Enter) || i.key_pressed(Key::Space));
        let lhov = lr.hovered();
        let (lfill, lstroke, lfg) = if log_open {
            (p.accent_tint, Stroke::new(1.0, p.accent_border), p.accent_text)
        } else if lhov {
            (p.raised_hover, Stroke::new(1.0, p.line_strong), p.text)
        } else {
            (p.raised, Stroke::new(1.0, p.line), p.muted)
        };
        painter.rect_filled(log_rect, CornerRadius::same(9), lfill);
        painter.rect_stroke(log_rect, CornerRadius::same(9), lstroke, StrokeKind::Inside);
        if lr.has_focus() {
            painter.rect_stroke(log_rect.expand(2.0), CornerRadius::same(11), Stroke::new(1.5, p.accent), StrokeKind::Inside);
        }
        let ltw = painter.layout_no_wrap(log_label.to_string(), log_font.clone(), lfg).size().x;
        let total_w = 15.0 + 7.0 + ltw;
        let start_x = log_rect.center().x - total_w / 2.0;
        icons::list(&painter, Rect::from_min_size(pos2(start_x, log_rect.center().y - 7.5), Vec2::splat(15.0)), lfg, 1.6);
        painter.text(pos2(start_x + 22.0, log_rect.center().y), Align2::LEFT_CENTER, log_label, log_font, lfg);
        if self.has_errors && !log_open {
            painter.circle_filled(pos2(log_rect.right() - 7.0, log_rect.top() + 7.0), 3.4, p.danger);
        }
        let lr = lr.on_hover_text(tr(lang, if log_open { "log_window_focus_tip" } else { "show_log" }));
        if lr.clicked() || lkey {
            actions.push(Action::ShowLog);
        }
    }

    fn draw_drop_overlay(&self, painter: &egui::Painter, full: Rect, t: f32) {
        let p = &self.pal;
        let scrim = if p.dark {
            Color32::from_rgba_unmultiplied(10, 7, 6, 200)
        } else {
            Color32::from_rgba_unmultiplied(247, 243, 236, 220)
        };
        painter.rect_filled(full, CornerRadius::ZERO, scrim);
        let plate = full.shrink(16.0);
        draw_dashed_round_rect(painter, plate, 20.0, 11.0, 7.0, Stroke::new(2.0, p.accent));
        let c = full.center();
        let logo_rect = Rect::from_center_size(pos2(c.x, c.y - 66.0), Vec2::splat(54.0));
        // A gentle breathing of the drop ring: draw the mark and copy.
        let pulse = 0.75 + 0.25 * (t * 3.0).sin();
        painter.circle_filled(pos2(c.x, c.y - 14.0), 70.0, with_alpha(p.accent, 0.06 * pulse));
        icons::logo(painter, logo_rect, p);
        painter.text(pos2(c.x, c.y + 14.0), Align2::CENTER_CENTER, tr(self.lang, "drop_overlay_title"), theme::font_semibold(22.0), p.text);
        painter.text(pos2(c.x, c.y + 44.0), Align2::CENTER_CENTER, tr(self.lang, "drop_overlay_sub"), theme::font(13.0), p.muted);
    }

    fn draw_footer(&mut self, ui: &mut Ui, ctx: &egui::Context, rect: Rect, actions: &mut Vec<Action>) {
        let p = self.pal.clone();
        let lang = self.lang;
        let painter = ui.painter().clone();
        painter.rect_filled(rect, CornerRadius::ZERO, p.footer);
        painter.hline(rect.x_range(), rect.top() + 0.5, Stroke::new(1.0, p.line));
        let top = rect.top();
        let cy = rect.center().y;
        let x0 = rect.left() + PAD_X;
        let right = rect.right() - PAD_X;

        // Quiet shortcut: open the output folder.
        let out_rect = Rect::from_center_size(pos2(right - 18.0, cy), Vec2::splat(36.0));
        let (oresp, oclicked) = self.button(ui, out_rect, Id::new("btn_open_output"), "", None, BtnKind::Ghost, true, theme::font(12.0), 9);
        let ohover = oresp.hovered();
        icons::output_folder(&painter, Rect::from_center_size(out_rect.center(), Vec2::splat(17.0)), if ohover { p.accent_text } else { p.muted }, 1.6);
        let _ = oresp.on_hover_text(tr(lang, "menu_open_output"));
        if oclicked {
            actions.push(Action::OpenOutputFolder);
        }
        let right_limit = out_rect.left() - 16.0;

        // Transport cluster. Bottom-left always carries the one bright amber
        // action for this state: Start -> Pause -> Resume. Stop is an adjacent
        // coral danger control while running or paused.
        let btn_w = 204.0f32;
        let btn_h = 48.0f32;
        let btn_rect = Rect::from_center_size(pos2(x0 + btn_w / 2.0, cy), vec2(btn_w, btn_h));
        let btn_font = theme::font(15.0);
        let mut cluster_right = btn_rect.right();
        let mut show_secondary_stop = false;
        if let Some(batch) = &self.batch {
            let stopping = batch.stopping;
            let phase = batch.phase;
            if stopping {
                let (_, clicked) = self.button(ui, btn_rect, Id::new("btn_transport"), tr(lang, "stopping"), Some(Icon::Stop), BtnKind::Danger, false, btn_font, 12);
                let _ = clicked;
            } else {
                match phase {
                    BatchPhase::Running => {
                        let (_, clicked) = self.button(ui, btn_rect, Id::new("btn_transport"), tr(lang, "pause_conversion"), Some(Icon::Pause), BtnKind::Primary, true, btn_font.clone(), 12);
                        if clicked {
                            actions.push(Action::Pause);
                        }
                        show_secondary_stop = true;
                    }
                    BatchPhase::Pausing => {
                        let (_, clicked) = self.button(ui, btn_rect, Id::new("btn_transport"), tr(lang, "pausing"), Some(Icon::Pause), BtnKind::Primary, false, btn_font, 12);
                        let _ = clicked;
                        show_secondary_stop = true;
                    }
                    BatchPhase::Paused => {
                        let (_, clicked) = self.button(ui, btn_rect, Id::new("btn_transport"), tr(lang, "resume_conversion"), Some(Icon::Play), BtnKind::Primary, true, btn_font.clone(), 12);
                        if clicked {
                            actions.push(Action::Resume);
                        }
                        show_secondary_stop = true;
                    }
                }
            }
        } else {
            let has_files = !self.queue.is_empty();
            let (_, clicked) = self.button(ui, btn_rect, Id::new("btn_transport"), tr(lang, "start_conversion"), Some(Icon::Play), BtnKind::Primary, has_files, btn_font, 12);
            if clicked {
                actions.push(Action::Start);
            }
        }
        if show_secondary_stop {
            let stop_w = 124.0f32;
            let stop_rect = Rect::from_center_size(pos2(btn_rect.right() + 8.0 + stop_w / 2.0, cy), vec2(stop_w, btn_h));
            let (_, clicked) = self.button(ui, stop_rect, Id::new("btn_stop_secondary"), tr(lang, "stop_conversion"), Some(Icon::Stop), BtnKind::Danger, true, theme::font(15.0), 12);
            if clicked {
                actions.push(Action::Stop);
            }
            cluster_right = stop_rect.right();
        }

        let mid_left = cluster_right + 24.0;
        let show_readout = self.batch.is_some() || self.completion.is_some();
        let readout_w = 178.0f32;
        let (mid_right, readout_rect) = if show_readout {
            let rr = Rect::from_min_max(pos2(right_limit - readout_w, top + 12.0), pos2(right_limit, rect.bottom() - 8.0));
            let mr = rr.left() - 16.0;
            painter.vline(rr.left() - 8.0, egui::Rangef::new(top + 18.0, rect.bottom() - 18.0), Stroke::new(1.0, p.line));
            (mr, Some(rr))
        } else {
            (right_limit, None)
        };
        let mid_w = (mid_right - mid_left).max(10.0);

        if let Some(batch) = &self.batch {
            let finished = batch.finished;
            let phase = batch.phase;
            let paused = phase == BatchPhase::Paused && !batch.stopping;
            let title = if batch.stopping {
                tr(lang, "stopping").to_string()
            } else if phase == BatchPhase::Pausing {
                tr(lang, "saving_progress").to_string()
            } else if paused {
                tr(lang, "paused").to_string()
            } else {
                tf(lang, "processing", &[("done", &finished.to_string()), ("total", &batch.total.to_string())])
            };
            let title_font = theme::font_semibold(13.5);
            painter.text(pos2(mid_left, top + 23.0), Align2::LEFT_CENTER, &title, title_font.clone(), p.text);
            let backend = backend_by_key(batch.backend_key);
            let detail = format!(
                "{} · {} · {}",
                backend.map(|b| b.label).unwrap_or("?"),
                tr(lang, batch.quality.label_key()),
                tr(lang, batch.resolution.label_key())
            );
            let title_w = painter.layout_no_wrap(title, title_font, Color32::WHITE).size().x;
            let detail_font = theme::font(11.5);
            let detail = self.elide(&painter, &detail, &detail_font, mid_w - title_w - 18.0);
            painter.text(pos2(mid_right, top + 23.0), Align2::RIGHT_CENTER, detail, detail_font, p.faint);

            // Failed files are excluded from both sides of the ratio. While
            // running the displayed fractions glide; when paused they have
            // already been snapped to real closed-segment boundaries.
            let work_total = batch.total.saturating_sub(batch.failed).max(1) as f64;
            let work_done: f64 = batch
                .displayed
                .iter()
                .enumerate()
                .filter(|(i, _)| {
                    let failed = batch
                        .item_ids
                        .get(*i)
                        .and_then(|id| self.find_item(*id))
                        .map(|f| matches!(f.status, RowStatus::Failed { .. }))
                        .unwrap_or(false);
                    !failed
                })
                .map(|(_, v)| *v)
                .sum();
            let frac = (work_done / work_total).clamp(0.0, 1.0) as f32;
            let fill_col = if paused { p.muted } else { p.accent };
            self.draw_ruler(&painter, Rect::from_min_size(pos2(mid_left, top + 41.0), vec2(mid_w, 9.0)), frac, fill_col, false, paused, &p);

            if let Some(rr) = readout_rect {
                let elapsed = batch.active_elapsed();
                if paused {
                    painter.text(pos2(rr.right(), rr.top() + 11.0), Align2::RIGHT_CENTER, tr(lang, "saved_progress"), theme::font(11.5), p.muted);
                    let saved = format!("{}%", (frac * 100.0).floor() as i64);
                    painter.text(pos2(rr.right(), rr.top() + 38.0), Align2::RIGHT_CENTER, saved, theme::font_display(28.0), p.text);
                } else {
                    let eta = if frac > 0.01 { Some((elapsed / frac as f64 - elapsed).max(0.0)) } else { None };
                    painter.text(pos2(rr.right(), rr.top() + 11.0), Align2::RIGHT_CENTER, tr(lang, "time_left"), theme::font(11.5), p.muted);
                    let value = if batch.stopping || phase == BatchPhase::Pausing || frac >= 0.999 { "--".to_string() } else { progress::format_seconds_opt(eta) };
                    painter.text(pos2(rr.right(), rr.top() + 38.0), Align2::RIGHT_CENTER, value, theme::font_display(28.0), p.accent_text);
                }
            }
        } else if let Some(comp) = &self.completion {
            let title_key = if comp.stopped {
                "stopped_by_user"
            } else if comp.failed == 0 {
                "done"
            } else if comp.done == 0 {
                "all_failed"
            } else {
                "partial_done"
            };
            let title_col = if comp.stopped {
                p.text
            } else if comp.failed == 0 {
                p.success
            } else if comp.done == 0 {
                p.danger
            } else {
                p.accent_text
            };
            let title = tr(lang, title_key);
            let title_font = theme::font_semibold(13.5);
            let tr_title = painter.text(pos2(mid_left, top + 23.0), Align2::LEFT_CENTER, title, title_font.clone(), title_col);
            let detail = if comp.stopped {
                tf(
                    lang,
                    "batch_stopped_summary",
                    &[("done", &comp.done.to_string()), ("failed", &comp.failed.to_string()), ("total", &comp.total.to_string())],
                )
            } else if comp.failed > 0 {
                tf(lang, "batch_done_summary_failed", &[("done", &comp.done.to_string()), ("failed", &comp.failed.to_string())])
            } else {
                tf(lang, "batch_done_summary", &[("done", &comp.done.to_string()), ("total", &comp.total.to_string())])
            };
            let detail_col = if !comp.stopped && comp.failed > 0 { p.danger } else { p.muted };
            let detail_font = theme::font(12.0);
            let max_w = mid_right - (tr_title.right() + 16.0);
            let detail = self.elide(&painter, &detail, &detail_font, max_w);
            painter.text(pos2(tr_title.right() + 14.0, top + 23.0), Align2::LEFT_CENTER, detail, detail_font, detail_col);
            // The finished ruler only counts outputs that were actually kept.
            let frac = if comp.total == 0 { 0.0 } else { comp.done as f32 / comp.total as f32 };
            // Full success stays green; an interrupted or partly failed batch
            // drops back to amber so a green full bar always means all clear.
            let fill_col = if comp.stopped {
                p.accent_border
            } else if comp.failed > 0 {
                p.accent
            } else {
                p.success
            };
            self.draw_ruler(&painter, Rect::from_min_size(pos2(mid_left, top + 41.0), vec2(mid_w, 9.0)), frac.clamp(0.0, 1.0), fill_col, true, false, &p);
            if let Some(rr) = readout_rect {
                painter.text(pos2(rr.right(), rr.top() + 11.0), Align2::RIGHT_CENTER, tr(lang, "elapsed"), theme::font(11.5), p.muted);
                painter.text(pos2(rr.right(), rr.top() + 38.0), Align2::RIGHT_CENTER, progress::format_seconds(comp.elapsed), theme::font_display(28.0), p.accent_text);
            }
        } else {
            // Quiet idle state: what just happened, and where things are going.
            let title = self.status_text.clone();
            let title_font = theme::font_semibold(13.5);
            let dot_col = if self.queue.is_empty() { p.faint } else { p.accent };
            painter.circle_filled(pos2(mid_left + 4.0, cy - 8.0), 3.5, dot_col);
            painter.text(pos2(mid_left + 16.0, cy - 8.0), Align2::LEFT_CENTER, title, title_font, p.text);
            let sub_font = theme::font(11.5);
            if self.queue.is_empty() {
                painter.text(pos2(mid_left + 16.0, cy + 11.0), Align2::LEFT_CENTER, tr(lang, "idle_detail"), sub_font, p.faint);
            } else {
                let dir = clean_path(&settings::resolve_output_dir(&self.output_text));
                let arrow = Rect::from_center_size(pos2(mid_left + 21.0, cy + 11.0), Vec2::splat(11.0));
                icons::arrow_right(&painter, arrow, p.faint, 1.5);
                let max_w = right_limit - (mid_left + 34.0);
                let shown = self.elide_middle(&painter, &dir, &sub_font, max_w);
                painter.text(pos2(mid_left + 32.0, cy + 11.0), Align2::LEFT_CENTER, shown, sub_font, p.faint);
            }
        }
        let _ = ctx;
    }

    /// The signature instrument: a darkroom timer scale. Amber fill for live
    /// work, graduated ticks below, and a paper-white cursor riding the edge.
    fn draw_ruler(&self, painter: &egui::Painter, track: Rect, frac: f32, fill_col: Color32, complete: bool, neutral: bool, p: &Palette) {
        let radius = CornerRadius::same((track.height() / 2.0) as u8);
        painter.rect_filled(track, radius, p.well);
        painter.rect_stroke(track, radius, Stroke::new(1.0, p.line), StrokeKind::Inside);
        let frac = frac.clamp(0.0, 1.0);
        let fill_w = track.width() * frac;
        if fill_w > 1.0 {
            let fill = Rect::from_min_size(track.min, vec2(fill_w, track.height()));
            painter.rect_filled(fill, radius, fill_col);
        }
        let tick_top = track.bottom() + 3.0;
        for i in 0..=40 {
            let t = i as f32 / 40.0;
            let x = track.left() + track.width() * t;
            let major = i % 4 == 0;
            let len = if major { 6.0 } else { 3.0 };
            let passed = t <= frac + 1e-4;
            let col = if passed {
                if neutral {
                    if major { p.muted } else { with_alpha(p.muted, 0.68) }
                } else if major {
                    if complete { p.text } else { p.accent_text }
                } else {
                    with_alpha(p.accent_border, 0.95)
                }
            } else if major {
                p.line_strong
            } else {
                p.line
            };
            painter.line_segment([pos2(x, tick_top), pos2(x, tick_top + len)], Stroke::new(if major { 1.3 } else { 1.0 }, col));
        }
        for (t, label) in [(0.0f32, "0"), (0.25, "25"), (0.5, "50"), (0.75, "75"), (1.0, "100")] {
            let x = track.left() + track.width() * t;
            let passed = t <= frac + 1e-4;
            let col = if passed { if complete || neutral { p.muted } else { p.accent_text } } else { p.faint };
            let anchor = if t == 0.0 { Align2::LEFT_TOP } else if t == 1.0 { Align2::RIGHT_TOP } else { Align2::CENTER_TOP };
            painter.text(pos2(x, tick_top + 10.0), anchor, label, theme::font_mono(9.5), with_alpha(col, 0.9));
        }
        // Cursor.
        let mx = track.left() + track.width() * frac;
        let mcol = if complete { p.text } else { p.text };
        painter.line_segment([pos2(mx, track.top() - 4.0), pos2(mx, track.bottom() + 8.0)], Stroke::new(1.6, mcol));
        painter.circle_filled(pos2(mx, track.top() - 4.0), 2.2, mcol);
    }

    fn draw_close_dialog(&mut self, ctx: &egui::Context) {
        let p = self.pal.clone();
        let title = self.t("close_pause_title").to_string();
        let msg = self.t("close_pause_msg").to_string();
        let pause_quit = self.t("close_confirm_pause_quit").to_string();
        let stay = self.t("close_confirm_cancel").to_string();
        let stop_quit = self.t("close_confirm_quit").to_string();
        let mut result: Option<u8> = None;
        egui::Window::new(RichText::new(title).font(theme::font_semibold(16.0)).color(p.text))
            .collapsible(false)
            .resizable(false)
            .movable(false)
            .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
            .fixed_size([420.0, 190.0])
            .show(ctx, |ui| {
                ui.add_space(6.0);
                ui.label(RichText::new(msg).font(theme::font(13.0)).color(p.muted));
                ui.add_space(16.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add(egui::Button::new(RichText::new(pause_quit).font(theme::font_semibold(13.0)).color(p.on_accent)).fill(p.accent).stroke(Stroke::NONE)).clicked() {
                        result = Some(0);
                    }
                    ui.add_space(6.0);
                    if ui.add(egui::Button::new(RichText::new(stay).font(theme::font_semibold(13.0)).color(p.text)).fill(p.raised).stroke(Stroke::new(1.0, p.line_strong))).clicked() {
                        result = Some(1);
                    }
                    ui.add_space(6.0);
                    if ui.add(egui::Button::new(RichText::new(stop_quit).font(theme::font_semibold(13.0)).color(p.danger)).fill(p.danger_tint).stroke(Stroke::new(1.0, p.danger_border))).clicked() {
                        result = Some(2);
                    }
                });
            });
        match result {
            Some(0) => self.apply_action(Action::CloseDialogPauseExit, ctx),
            Some(1) => self.apply_action(Action::CloseDialogCancel, ctx),
            Some(2) => self.apply_action(Action::CloseDialogQuit, ctx),
            _ => {}
        }
    }

    /// Destructive confirmation for Stop while already paused. Nothing is
    /// killed here (there are no processes); confirming deletes checkpoints.
    fn draw_discard_paused_dialog(&mut self, ctx: &egui::Context) {
        let p = self.pal.clone();
        let title = self.t("discard_paused_title").to_string();
        let pending = self
            .batch
            .as_ref()
            .map(|b| b.item_ids.iter().filter(|id| self.queue.iter().any(|f| f.id == **id && matches!(f.status, RowStatus::Paused { .. } | RowStatus::Pending))).count())
            .unwrap_or(0);
        let msg = tf(self.lang, "discard_paused_msg", &[("n", &pending.to_string())]);
        let confirm = self.t("discard_paused_confirm").to_string();
        let keep = self.t("discard_paused_cancel").to_string();
        let mut result: Option<bool> = None;
        egui::Window::new(RichText::new(title).font(theme::font_semibold(16.0)).color(p.text))
            .collapsible(false)
            .resizable(false)
            .movable(false)
            .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
            .fixed_size([390.0, 190.0])
            .show(ctx, |ui| {
                ui.add_space(6.0);
                ui.label(RichText::new(msg).font(theme::font(13.0)).color(p.muted));
                ui.add_space(16.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add(egui::Button::new(RichText::new(confirm).font(theme::font_semibold(13.0)).color(p.danger)).fill(p.danger_tint).stroke(Stroke::new(1.0, p.danger_border))).clicked() {
                        result = Some(true);
                    }
                    ui.add_space(6.0);
                    if ui.add(egui::Button::new(RichText::new(keep).font(theme::font_semibold(13.0)).color(p.text)).fill(p.raised).stroke(Stroke::new(1.0, p.line_strong))).clicked() {
                        result = Some(false);
                    }
                });
            });
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            result = Some(false);
        }
        match result {
            Some(true) => self.apply_action(Action::ConfirmDiscardPaused, ctx),
            Some(false) => self.discard_paused_dialog = false,
            None => {}
        }
    }
}

fn draw_dashed_round_rect(painter: &egui::Painter, rect: Rect, radius: f32, dash: f32, gap: f32, stroke: Stroke) {
    let r = radius.min(rect.width() / 2.0).min(rect.height() / 2.0);
    let (x0, y0, x1, y1) = (rect.left(), rect.top(), rect.right(), rect.bottom());
    let mut pts: Vec<Pos2> = Vec::new();
    pts.push(pos2(x0 + r, y0));
    pts.push(pos2(x1 - r, y0));
    let steps = 8;
    for i in 1..=steps {
        let a = -std::f32::consts::FRAC_PI_2 + std::f32::consts::FRAC_PI_2 * i as f32 / steps as f32;
        pts.push(pos2(x1 - r + r * a.cos(), y0 + r + r * a.sin()));
    }
    pts.push(pos2(x1, y1 - r));
    for i in 1..=steps {
        let a = std::f32::consts::FRAC_PI_2 * i as f32 / steps as f32;
        pts.push(pos2(x1 - r + r * a.cos(), y1 - r + r * a.sin()));
    }
    pts.push(pos2(x0 + r, y1));
    for i in 1..=steps {
        let a = std::f32::consts::FRAC_PI_2 + std::f32::consts::FRAC_PI_2 * i as f32 / steps as f32;
        pts.push(pos2(x0 + r + r * a.cos(), y1 - r + r * a.sin()));
    }
    pts.push(pos2(x0, y0 + r));
    for i in 1..=steps {
        let a = std::f32::consts::PI + std::f32::consts::FRAC_PI_2 * i as f32 / steps as f32;
        pts.push(pos2(x0 + r + r * a.cos(), y0 + r + r * a.sin()));
    }
    let mut on = true;
    let mut remain = dash;
    let mut prev = pts[0];
    for &next in pts.iter().skip(1) {
        let seg_len = (next - prev).length();
        if seg_len <= f32::EPSILON {
            continue;
        }
        let dir = (next - prev) / seg_len;
        let mut t = 0.0;
        while t < seg_len - 1e-4 {
            let step = remain.min(seg_len - t);
            if on {
                painter.line_segment([prev + dir * t, prev + dir * (t + step)], stroke);
            }
            t += step;
            remain -= step;
            if remain <= 1e-4 {
                on = !on;
                remain = if on { dash } else { gap };
            }
        }
        prev = next;
    }
}

#[cfg(test)]
mod log_format_tests {
    use super::{clock_stamp, LogLine, LogTone};

    #[test]
    fn every_log_entry_carries_a_zero_padded_wall_clock_stamp() {
        assert_eq!(clock_stamp(0, 5, 9), "00:05:09");
        assert_eq!(clock_stamp(23, 59, 58), "23:59:58");
        let entry = LogLine { stamp: clock_stamp(9, 7, 3), text: "失败: C:\\视频\\a.mp4\nsecond line".into(), tone: LogTone::Bad };
        assert_eq!(entry.plain(), "[09:07:03] 失败: C:\\视频\\a.mp4\nsecond line");
    }
}

include!("app_queue.rs");

include!("app_sidebar.rs");

include!("app_update.rs");

impl eframe::App for ConverterApp {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.update_ui(ui, &ctx);
    }
}
