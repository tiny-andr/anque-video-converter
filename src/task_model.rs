//! Task-queue model: each queued task owns a frozen parameter snapshot and a
//! list of inputs. The UI keeps editing a draft; enqueueing copies it here.
//!
//! This module is deliberately UI-free and FFmpeg-free so ordering, selection,
//! snapshot reset and failure classification can be tested as plain data.

use crate::formats::{FileNameMode, OutputTemplate, ProResProfile, Quality, Resolution};
use crate::p0::{AudioFormat, OutputContent, TaskExtras};

/// User-facing task family. This is the single source for the task badge in
/// the queue; modifiers such as loudness, trim or future target size are
/// parameters/tags, not kinds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TaskKind {
    Convert,
    Remux,
    AudioOnly,
    VideoOnly,
    Separate,
    /// Ordered same-template merge: all inputs are segments of one output.
    /// Selected through the merge window, which loads/reorders the segments
    /// and enqueues one task; it is not derived from single-file settings.
    Merge,
}

impl TaskKind {
    /// Kinds offered by the task-kind picker. Order is the menu order.
    pub const AVAILABLE: [TaskKind; 6] = [
        TaskKind::Convert,
        TaskKind::Remux,
        TaskKind::AudioOnly,
        TaskKind::VideoOnly,
        TaskKind::Separate,
        TaskKind::Merge,
    ];
    pub const ALL: [TaskKind; 6] = [
        TaskKind::Convert,
        TaskKind::Remux,
        TaskKind::AudioOnly,
        TaskKind::VideoOnly,
        TaskKind::Separate,
        TaskKind::Merge,
    ];

    pub fn key(self) -> &'static str {
        match self {
            TaskKind::Convert => "convert",
            TaskKind::Remux => "remux",
            TaskKind::AudioOnly => "audio_only",
            TaskKind::VideoOnly => "video_only",
            TaskKind::Separate => "separate",
            TaskKind::Merge => "merge",
        }
    }

    pub fn label_key(self) -> &'static str {
        match self {
            TaskKind::Convert => "task_kind_convert",
            TaskKind::Remux => "task_kind_remux",
            TaskKind::AudioOnly => "task_kind_audio_only",
            TaskKind::VideoOnly => "task_kind_video_only",
            TaskKind::Separate => "task_kind_separate",
            TaskKind::Merge => "task_kind_merge",
        }
    }

    /// Whether this kind can be chosen in the template menu right now.
    pub fn is_available_now(self) -> bool {
        Self::AVAILABLE.contains(&self)
    }

    /// Derive the kind from the legacy switches. Remux wins because the worker
    /// already restricts it to whole full-video files.
    pub fn from_settings(remux_only: bool, content: OutputContent) -> Option<TaskKind> {
        if remux_only {
            return (content == OutputContent::FullVideo).then_some(TaskKind::Remux);
        }
        match content {
            OutputContent::FullVideo => Some(TaskKind::Convert),
            OutputContent::AudioOnly => Some(TaskKind::AudioOnly),
            OutputContent::VideoOnly => Some(TaskKind::VideoOnly),
            OutputContent::Separate => Some(TaskKind::Separate),
        }
    }
}

/// Frozen, output-affecting parameters of one task. Runtime policy such as
/// concurrency is deliberately not part of this snapshot.
#[derive(Clone, Debug, PartialEq)]
pub struct TaskParams {
    pub template: &'static OutputTemplate,
    pub backend_key: String,
    pub quality: Quality,
    /// Target-size compression mode: fit the main output under this many MiB
    /// (1 MiB = 1024 × 1024 bytes). `None` uses the video quality tier above.
    /// When `Some`, the video encoder runs bitrate-targeted instead of the
    /// tier's CRF/CQ/QP; the tier is remembered but not used for video.
    pub target_size_mib: Option<u64>,
    /// Ordered same-template merge. `inputs` are segments in playback order
    /// and the task publishes exactly one output instead of one per input.
    /// Normalisation forces whole-picture full-video encoding with no
    /// stream-copy, remux or loudness shortcut.
    pub merge_sequence: bool,
    pub prores_profile: ProResProfile,
    pub resolution: Resolution,
    pub file_name_mode: FileNameMode,
    /// Literal main name for `FileNameMode::Custom`. Sanitized and frozen in
    /// this snapshot only; never persisted in app settings or carried into a
    /// fresh draft.
    pub custom_name: String,
    pub output_dir: String,
    pub output_content: OutputContent,
    pub audio_format: AudioFormat,
    pub remux_only: bool,
    pub loudness: bool,
    /// Separate-save only, and the fresh-draft default: copy the source's
    /// first video stream without decoding or re-encoding it. The value is
    /// kept while another task kind is selected, so returning to Separate
    /// remembers the user's choice; `copies_video_stream` decides whether it
    /// actually applies. Audio is unaffected and is still processed normally.
    pub copy_video_stream: bool,
}

impl TaskParams {
    /// Apply the same mutual-exclusion rules the legacy sidebar enforced, so
    /// a sealed task can never carry an impossible combination.
    pub fn normalized(mut self) -> Self {
        if self.file_name_mode == FileNameMode::Custom {
            self.custom_name = crate::naming::sanitize_custom_base(&self.custom_name);
        } else {
            self.custom_name.clear();
        }
        if self.merge_sequence {
            // A merge always encodes one full-video deliverable from every
            // segment. The remembered single-file switches stay harmless.
            self.output_content = OutputContent::FullVideo;
            self.remux_only = false;
            self.copy_video_stream = false;
            self.loudness = false;
        }
        if self.remux_only || self.output_content != OutputContent::FullVideo {
            self.remux_only = self.remux_only && self.output_content == OutputContent::FullVideo;
        }
        if self.remux_only {
            self.loudness = false;
        }
        if self.output_content == OutputContent::AudioOnly {
            // Audio-only has no video encoder/loudness dependency beyond the
            // audio encoder, and remux is already excluded above.
            self.target_size_mib = None;
            return self;
        }
        if self.output_content == OutputContent::VideoOnly {
            self.loudness = false;
        }
        if !self.supports_target_size() {
            self.target_size_mib = None;
        }
        if !self.target_size_mib.is_some_and(crate::target_size::is_valid_target_mib) {
            self.target_size_mib = None;
        }
        self
    }

    /// Target-size compression only makes sense where a lossy video encoder
    /// produces the single main picture: full-video convert and video-only,
    /// actually re-encoding (not remux, not the Separate fast copy, and not
    /// ProRes which is profile-driven and intra-only).
    pub fn supports_target_size(&self) -> bool {
        matches!(self.output_content, OutputContent::FullVideo | OutputContent::VideoOnly)
            && !self.remux_only
            && self.uses_video_encoder()
            && matches!(self.template.video, crate::formats::VideoCodec::H264 | crate::formats::VideoCodec::Hevc | crate::formats::VideoCodec::Av1 | crate::formats::VideoCodec::Vp9)
    }

    /// Effective target in MiB for encoding/summary; `None` means the normal
    /// quality tier drives the video encoder.
    pub fn targets_size(&self) -> Option<u64> {
        self.target_size_mib.filter(|m| crate::target_size::is_valid_target_mib(*m)).filter(|_| self.supports_target_size())
    }

    pub fn kind(&self) -> TaskKind {
        if self.merge_sequence {
            return TaskKind::Merge;
        }
        TaskKind::from_settings(self.remux_only, self.output_content).unwrap_or(match self.output_content {
            OutputContent::FullVideo => TaskKind::Convert,
            OutputContent::AudioOnly => TaskKind::AudioOnly,
            OutputContent::VideoOnly => TaskKind::VideoOnly,
            OutputContent::Separate => TaskKind::Separate,
        })
    }

    /// Whether the fast picture path applies: Separate with the switch on.
    pub fn copies_video_stream(&self) -> bool {
        !self.merge_sequence && self.output_content == OutputContent::Separate && self.copy_video_stream && !self.remux_only
    }

    /// Whether the video encoder / quality / ProRes / resolution controls
    /// apply. Remux, audio extraction and Separate's stream-copy fast path do
    /// not touch video encoding.
    pub fn uses_video_encoder(&self) -> bool {
        !self.remux_only && self.output_content != OutputContent::AudioOnly && !self.copies_video_stream()
    }

    /// Whether the video output template card applies.
    pub fn uses_video_template(&self) -> bool {
        self.output_content != OutputContent::AudioOnly
    }

    /// Loudness levelling only exists where audio is actually encoded.
    pub fn allows_loudness(&self) -> bool {
        !self.remux_only && !self.merge_sequence && !matches!(self.output_content, OutputContent::VideoOnly)
    }

    /// Standalone audio format is meaningful for audio-only output and the
    /// sidecar of separate output.
    pub fn shows_audio_format(&self) -> bool {
        matches!(self.output_content, OutputContent::AudioOnly | OutputContent::Separate)
    }

    /// Which controls the template menu should keep enabled for this kind.
    pub fn control_state(&self) -> ControlState {
        let kind = self.kind();
        let encodes_video = self.uses_video_encoder();
        ControlState {
            task_template: true,
            video_template: kind != TaskKind::AudioOnly,
            video_encoder: encodes_video,
            quality: encodes_video,
            resolution: encodes_video,
            audio_format: matches!(kind, TaskKind::AudioOnly | TaskKind::Separate),
            loudness: matches!(kind, TaskKind::Convert | TaskKind::AudioOnly | TaskKind::Separate),
            output_content: !matches!(kind, TaskKind::Remux | TaskKind::Merge),
            remux_switch: kind == TaskKind::Convert,
            copy_video_switch: kind == TaskKind::Separate,
            file_name_mode: kind != TaskKind::AudioOnly,
            output_dir: true,
        }
    }
}

/// Which sidebar groups stay interactive for a snapshot. Unchecked groups
/// are still drawn (dimmed) to teach the template's boundaries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ControlState {
    pub task_template: bool,
    pub video_template: bool,
    pub video_encoder: bool,
    pub quality: bool,
    pub resolution: bool,
    pub audio_format: bool,
    pub loudness: bool,
    pub output_content: bool,
    pub remux_switch: bool,
    /// Whether Separate's "copy video stream only (fast)" switch applies.
    pub copy_video_switch: bool,
    pub file_name_mode: bool,
    pub output_dir: bool,
}

/// One input file in a task snapshot, with the per-file P0 choices that were
/// attached to it when the task was sealed.
#[derive(Clone, Debug, PartialEq)]
pub struct TaskInput {
    pub id: u64,
    pub path: String,
    pub extras: TaskExtras,
}

impl TaskInput {
    pub fn new(id: u64, path: impl Into<String>) -> Self {
        Self { id, path: path.into(), extras: TaskExtras::default() }
    }
}

/// Progress of a sealed task. `Interrupted` keeps the ids already published
/// before the user pressed Stop; editing the snapshot clears that list so the
/// next run starts the whole task over. `Completed` is terminal and stays in
/// the queue at its original position: its status is shown on that same task
/// rather than in a separate completed list. A later run skips it.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum TaskState {
    #[default]
    Queued,
    Running,
    Interrupted { completed_inputs: Vec<u64> },
    Completed { done: usize, failed: usize },
}

impl TaskState {
    pub fn is_interrupted(&self) -> bool {
        matches!(self, TaskState::Interrupted { .. })
    }

    pub fn is_completed(&self) -> bool {
        matches!(self, TaskState::Completed { .. })
    }

    pub fn completion_counts(&self) -> Option<(usize, usize)> {
        match self {
            TaskState::Completed { done, failed } => Some((*done, *failed)),
            _ => None,
        }
    }

    pub fn completed_inputs(&self) -> &[u64] {
        match self {
            TaskState::Interrupted { completed_inputs } => completed_inputs,
            _ => &[],
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Task {
    pub id: u64,
    pub params: TaskParams,
    pub inputs: Vec<TaskInput>,
    /// Participates in the next Start in vector order. New tasks default true.
    pub checked: bool,
    pub state: TaskState,
}

impl Task {
    pub fn kind(&self) -> TaskKind {
        self.params.kind()
    }
}

/// The ordered list of sealed tasks. Pure operations here are the single
/// implementation used by both the GUI and the in-process agent surface.
#[derive(Clone, Debug, Default)]
pub struct TaskQueue {
    tasks: Vec<Task>,
    next_task_id: u64,
    next_input_id: u64,
}

impl TaskQueue {
    pub fn new(starting_task_id: u64, starting_input_id: u64) -> Self {
        Self { tasks: Vec::new(), next_task_id: starting_task_id.max(1), next_input_id: starting_input_id.max(1) }
    }

    pub fn tasks(&self) -> &[Task] {
        &self.tasks
    }

    pub fn len(&self) -> usize {
        self.tasks.len()
    }

    pub fn is_empty(&self) -> bool {
        self.tasks.is_empty()
    }

    pub fn get(&self, id: u64) -> Option<&Task> {
        self.tasks.iter().find(|t| t.id == id)
    }

    pub fn get_mut(&mut self, id: u64) -> Option<&mut Task> {
        self.tasks.iter_mut().find(|t| t.id == id)
    }

    pub fn index_of(&self, id: u64) -> Option<usize> {
        self.tasks.iter().position(|t| t.id == id)
    }

    pub fn alloc_input_id(&mut self) -> u64 {
        let id = self.next_input_id;
        self.next_input_id = self.next_input_id.saturating_add(1).max(1);
        id
    }

    /// Seal a new task at the tail, checked by default. Refuses an empty
    /// input list.
    pub fn enqueue(&mut self, params: TaskParams, inputs: Vec<TaskInput>) -> Option<u64> {
        if inputs.is_empty() {
            return None;
        }
        let id = self.next_task_id;
        self.next_task_id = self.next_task_id.saturating_add(1).max(1);
        self.tasks.push(Task { id, params: params.normalized(), inputs, checked: true, state: TaskState::Queued });
        Some(id)
    }

    pub fn remove(&mut self, id: u64) -> Option<Task> {
        self.index_of(id).map(|i| self.tasks.remove(i))
    }

    pub fn clear(&mut self) -> Vec<Task> {
        std::mem::take(&mut self.tasks)
    }

    pub fn set_checked(&mut self, id: u64, checked: bool) -> bool {
        let Some(task) = self.get_mut(id) else { return false };
        // A finished task never participates in another Start. Editing its
        // snapshot is the explicit way to make it runnable again.
        if task.state.is_completed() {
            return false;
        }
        task.checked = checked;
        true
    }

    /// Whether any unfinished task is currently selected for the next Start.
    pub fn has_checked_runnable(&self) -> bool {
        self.tasks.iter().any(|t| t.checked && !matches!(t.state, TaskState::Running | TaskState::Completed { .. }))
    }

    /// Number of unfinished tasks. Completed tasks remain visible in place
    /// but are no longer part of the selectable queue.
    pub fn active_len(&self) -> usize {
        self.tasks.iter().filter(|t| !t.state.is_completed()).count()
    }

    /// Master checkbox only speaks for unfinished tasks.
    pub fn all_checked(&self) -> bool {
        let mut any = false;
        for task in &self.tasks {
            if task.state.is_completed() {
                continue;
            }
            any = true;
            if !task.checked {
                return false;
            }
        }
        any
    }

    pub fn checked_count(&self) -> usize {
        self.tasks.iter().filter(|t| t.checked && !t.state.is_completed()).count()
    }

    /// Flip every unfinished task's selection independently. Completed work is
    /// terminal and never becomes runnable again through a selection toggle.
    pub fn invert_checked(&mut self) -> usize {
        let mut changed = 0;
        for task in &mut self.tasks {
            if task.state.is_completed() {
                continue;
            }
            task.checked = !task.checked;
            changed += 1;
        }
        changed
    }

    /// Move a task so it ends up at `to` in the resulting order (clamped).
    /// Returns false for unknown ids or a no-op position.
    pub fn move_task(&mut self, id: u64, to: usize) -> bool {
        let Some(from) = self.index_of(id) else { return false };
        let to = to.min(self.tasks.len().saturating_sub(1));
        if from == to {
            return false;
        }
        let task = self.tasks.remove(from);
        self.tasks.insert(to, task);
        true
    }

    /// First checked task that still needs work, in display order. Tasks
    /// added while a run is active are therefore picked up automatically;
    /// completed tasks stay in place for display but are never picked again.
    pub fn next_runnable(&self) -> Option<&Task> {
        self.tasks
            .iter()
            .find(|t| t.checked && !matches!(t.state, TaskState::Running | TaskState::Completed { .. }))
    }

    /// Ids already published by an interrupted task that still have to run.
    /// A completed task has no pending inputs.
    pub fn pending_inputs(&self, id: u64) -> Vec<&TaskInput> {
        let Some(task) = self.get(id) else { return Vec::new() };
        if task.state.is_completed() {
            return Vec::new();
        }
        let done = task.state.completed_inputs();
        task.inputs.iter().filter(|input| !done.contains(&input.id)).collect()
    }

    /// Mark a task as finished in place. The inputs stay in the snapshot and
    /// the counts only summarise their final outcomes.
    pub fn mark_completed(&mut self, id: u64, done: usize, failed: usize) -> bool {
        let Some(task) = self.get_mut(id) else { return false };
        task.state = TaskState::Completed { done, failed };
        true
    }

    /// Mark a running task as interrupted, remembering which inputs were
    /// already published so a plain Resume/Start can continue the remainder.
    pub fn mark_interrupted(&mut self, id: u64, completed_inputs: Vec<u64>) -> bool {
        let Some(task) = self.get_mut(id) else { return false };
        // A merge is atomic: its segments are private intermediates and only
        // the joined film is published. Stopping discards all partial work, so
        // no segment is ever marked as a finished input to skip on resume.
        let valid: Vec<u64> = if task.params.merge_sequence {
            Vec::new()
        } else {
            task.inputs.iter().map(|i| i.id).filter(|i| completed_inputs.contains(i)).collect()
        };
        task.state = TaskState::Interrupted { completed_inputs: valid };
        true
    }

    /// Edit a task's frozen snapshot. Any partial progress or completed
    /// outcome is discarded so the whole task is queued again and, if checked,
    /// re-executed from the first input on the next Start.
    pub fn update_snapshot(&mut self, id: u64, params: TaskParams, inputs: Vec<TaskInput>) -> bool {
        if inputs.is_empty() {
            return false;
        }
        let Some(task) = self.get_mut(id) else { return false };
        task.params = params.normalized();
        task.inputs = inputs;
        task.state = TaskState::Queued;
        true
    }

    pub fn set_state(&mut self, id: u64, state: TaskState) -> bool {
        let Some(task) = self.get_mut(id) else { return false };
        task.state = state;
        true
    }
}

/// Queue lifecycle shown by the bottom status bar. Only these three states
/// are user-facing; completion summaries live elsewhere.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lifecycle {
    Stopped,
    Running,
    Paused,
}

impl Lifecycle {
    pub fn key(self) -> &'static str {
        match self {
            Lifecycle::Stopped => "lifecycle_stopped",
            Lifecycle::Running => "lifecycle_running",
            Lifecycle::Paused => "lifecycle_paused",
        }
    }

    /// Whether the status bar shows the looping sweep. Paused is a frozen,
    /// neutral state; stopped is static.
    pub fn sweeps(self) -> bool {
        self == Lifecycle::Running
    }
}

/// Stable machine-readable failure reasons. Each maps to a human explanation
/// and suggestion in i18n while the raw engine text stays untouched for search.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FailureReason {
    FfmpegMissing,
    SourceMissing,
    EncoderUnavailable,
    VideoIntegrity,
    AudioFailed,
    OutputUnwritable,
    OutputPublishFailed,
    SubtitleUnsupported,
    NoAudioTrack,
    InvalidCombination,
    EncoderFailed,
    Unknown,
    TargetSize,
    ColorUnsupported,
    SubtitleConfig,
}

impl FailureReason {
    pub fn human_key(self) -> &'static str {
        match self {
            FailureReason::FfmpegMissing => "fail_human_ffmpeg_missing",
            FailureReason::SourceMissing => "fail_human_source_missing",
            FailureReason::EncoderUnavailable => "fail_human_encoder_unavailable",
            FailureReason::VideoIntegrity => "fail_human_video_integrity",
            FailureReason::AudioFailed => "fail_human_audio_failed",
            FailureReason::OutputUnwritable => "fail_human_output_unwritable",
            FailureReason::OutputPublishFailed => "fail_human_output_publish_failed",
            FailureReason::SubtitleUnsupported => "fail_human_subtitle_unsupported",
            FailureReason::NoAudioTrack => "fail_human_no_audio",
            FailureReason::InvalidCombination => "fail_human_invalid_combination",
            FailureReason::EncoderFailed => "fail_human_encoder_failed",
            FailureReason::Unknown => "fail_human_unknown",
            FailureReason::TargetSize => "fail_human_target_size",
            FailureReason::ColorUnsupported => "fail_human_color_unsupported",
            FailureReason::SubtitleConfig => "fail_human_subtitle_config",
        }
    }

    pub fn suggestion_key(self) -> &'static str {
        match self {
            FailureReason::FfmpegMissing => "fail_fix_ffmpeg_missing",
            FailureReason::SourceMissing => "fail_fix_source_missing",
            FailureReason::EncoderUnavailable => "fail_fix_encoder_unavailable",
            FailureReason::VideoIntegrity => "fail_fix_video_integrity",
            FailureReason::AudioFailed => "fail_fix_audio_failed",
            FailureReason::OutputUnwritable => "fail_fix_output_unwritable",
            FailureReason::OutputPublishFailed => "fail_fix_output_publish_failed",
            FailureReason::SubtitleUnsupported => "fail_fix_subtitle_unsupported",
            FailureReason::NoAudioTrack => "fail_fix_no_audio",
            FailureReason::InvalidCombination => "fail_fix_invalid_combination",
            FailureReason::EncoderFailed => "fail_fix_encoder_failed",
            FailureReason::Unknown => "fail_fix_unknown",
            FailureReason::TargetSize => "fail_fix_target_size",
            FailureReason::ColorUnsupported => "fail_fix_color_unsupported",
            FailureReason::SubtitleConfig => "fail_fix_subtitle_config",
        }
    }
}

/// Human explanation + suggestion + the untouched engine output.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FailureReport {
    pub reason: FailureReason,
    pub raw: String,
}

impl FailureReport {
    pub fn new(raw: impl Into<String>) -> Self {
        let raw = raw.into();
        let reason = classify_failure(&raw);
        Self { reason, raw }
    }
}

/// Best-effort classification of worker/FFmpeg detail strings. It only picks
/// the friendly heading; the raw detail is always kept verbatim.
pub fn classify_failure(detail: &str) -> FailureReason {
    let d = detail.to_ascii_lowercase();
    let has = |needle: &str| d.contains(needle);
    if has("frame check failed") || has("frame integrity") || has("ended early") {
        return FailureReason::VideoIntegrity;
    }
    if has("audio check failed") || has("audio sidecar") || has("audio export") || has("audio pass") {
        return FailureReason::AudioFailed;
    }
    if has("subtitle is not supported") || has("subtitle") && has("not supported") {
        return FailureReason::SubtitleUnsupported;
    }
    if has("source has no audio stream") || has("no audio stream to") {
        return FailureReason::NoAudioTrack;
    }
    if has("remux only works") || has("cannot be combined with") || has("trim range is invalid") {
        return FailureReason::InvalidCombination;
    }
    if has("cannot create work folder") || has("cannot create segment folder") || has("cannot write concat list") {
        return FailureReason::OutputUnwritable;
    }
    if has("access is denied") || has("permission denied") || has("no space left on device") || has("disk full") || has("read-only file system") {
        return FailureReason::OutputUnwritable;
    }
    if has("could not open output") || has("cannot open output") || has("failed to open output") {
        return FailureReason::OutputUnwritable;
    }
    if has("failed to publish") || has("could not be saved") || has("could not be moved") || has("replace") && has("failed") {
        return FailureReason::OutputPublishFailed;
    }
    if has("no such file or directory") || has("does not exist") || has("error opening input") || has("no such file") {
        return FailureReason::SourceMissing;
    }
    if has("unknown encoder") || has("encoder not found") || has("no capable devices found") || has("no device available") || has("device creation failed") || has("failed to create") && has("encoder") || has("no usable encoder") {
        return FailureReason::EncoderUnavailable;
    }
    if detail.trim().is_empty() {
        return FailureReason::Unknown;
    }
    if has("encoder") || has("conversion failed") || has("error while opening") || has("error initializing") || has("invalid argument") || has("ffmpeg") || has("exited with code") {
        return FailureReason::EncoderFailed;
    }
    FailureReason::Unknown
}

/// Classify a worker failure using both the structured kind and raw detail.
pub fn classify_worker_failure(kind: &crate::worker::FailKind, detail: &str) -> FailureReason {
    use crate::worker::FailKind;
    match kind {
        FailKind::TargetSize(_) => FailureReason::TargetSize,
        FailKind::ColorUnsupported(_) => FailureReason::ColorUnsupported,
        FailKind::SpawnMissing => FailureReason::FfmpegMissing,
        FailKind::Replace(_) => FailureReason::OutputPublishFailed,
        FailKind::SpawnOther(_) if detail.to_ascii_lowercase().contains("subtitle") => FailureReason::SubtitleUnsupported,
        _ => classify_failure(detail),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formats::default_template;

    fn params() -> TaskParams {
        TaskParams {
            template: default_template(),
            backend_key: "h264_cpu".into(),
            quality: Quality::Medium,
            target_size_mib: None,
            merge_sequence: false,
            prores_profile: ProResProfile::DEFAULT,
            resolution: Resolution::Source,
            file_name_mode: FileNameMode::Original,
            custom_name: String::new(),
            output_dir: "C:/out".into(),
            output_content: OutputContent::FullVideo,
            audio_format: AudioFormat::M4a,
            remux_only: false,
            loudness: false,
            copy_video_stream: true,
        }
    }

    #[test]
    fn task_kind_is_derived_from_legacy_switches() {
        assert_eq!(params().kind(), TaskKind::Convert);
        let mut p = params();
        p.output_content = OutputContent::AudioOnly;
        assert_eq!(p.kind(), TaskKind::AudioOnly);
        p.output_content = OutputContent::VideoOnly;
        assert_eq!(p.kind(), TaskKind::VideoOnly);
        p.output_content = OutputContent::Separate;
        assert_eq!(p.kind(), TaskKind::Separate);
        p.remux_only = true;
        assert_eq!(p.kind(), TaskKind::Separate, "remux only applies to whole full video; worker normalizes before enqueue");
        assert_eq!(TaskKind::from_settings(true, OutputContent::FullVideo), Some(TaskKind::Remux));
        assert!(TaskKind::Merge.is_available_now(), "the merge window is now reachable from the task-kind picker");
        assert_eq!(TaskKind::AVAILABLE.len(), 6);
        assert_eq!(TaskKind::AVAILABLE[5], TaskKind::Merge);
    }

    #[test]
    fn normalization_clears_impossible_combinations() {
        let mut p = params();
        p.remux_only = true;
        p.loudness = true;
        let n = p.clone().normalized();
        assert!(!n.loudness);
        assert_eq!(n.kind(), TaskKind::Remux);
        let cs = n.control_state();
        assert!(cs.video_template && cs.output_dir);
        assert!(!cs.video_encoder && !cs.quality && !cs.resolution && !cs.loudness && !cs.remux_switch);

        let mut p2 = params();
        p2.remux_only = true;
        p2.output_content = OutputContent::AudioOnly;
        let n2 = p2.normalized();
        assert!(!n2.remux_only);
        assert_eq!(n2.kind(), TaskKind::AudioOnly);
        let cs2 = n2.control_state();
        assert!(!cs2.video_template && !cs2.video_encoder && cs2.audio_format && cs2.loudness && !cs2.copy_video_switch);
    }

    #[test]
    fn separate_copies_video_by_default_and_only_dims_video_encoding_when_on() {
        let mut p = params();
        p.output_content = OutputContent::Separate;
        p.backend_key = "not-an-encoder".into();
        p.quality = Quality::Low;
        p.resolution = Resolution::Hd720;
        p.prores_profile = ProResProfile::Proxy;
        assert!(p.copy_video_stream, "fresh tasks default to the fast stream-copy path");
        assert!(p.copies_video_stream());
        assert!(!p.uses_video_encoder(), "the fast path never needs a video encoder");
        let on = p.control_state();
        assert!(on.copy_video_switch && on.audio_format && on.loudness && on.video_template && on.file_name_mode);
        assert!(!on.video_encoder && !on.quality && !on.resolution, "all picture-encoding controls are disabled");
        assert!(!on.remux_switch && on.output_content);

        p.copy_video_stream = false;
        assert!(!p.copies_video_stream());
        assert!(p.uses_video_encoder());
        let off = p.control_state();
        assert!(off.video_encoder && off.quality && off.resolution, "turning it off restores every encoding control");
        assert!(off.copy_video_switch && off.audio_format && off.loudness, "audio and its format stay available");
        assert_eq!(p.quality, Quality::Low, "disabled choices are preserved, not overwritten");
        assert_eq!(p.resolution, Resolution::Hd720);
        assert_eq!(p.prores_profile, ProResProfile::Proxy);

        // The switch is Separate-only: a stale value cannot change other kinds.
        let mut convert = params();
        convert.copy_video_stream = true;
        assert!(!convert.copies_video_stream() && convert.uses_video_encoder());
        let cc = convert.control_state();
        assert!(cc.video_encoder && cc.quality && cc.resolution && !cc.copy_video_switch);
    }

    #[test]
    fn enqueue_appends_checked_tasks_at_tail_and_rejects_empty() {
        let mut q = TaskQueue::new(1, 1);
        assert_eq!(q.enqueue(params(), vec![]), None);
        let a = q.enqueue(params(), vec![TaskInput::new(1, "a.mp4")]).unwrap();
        let mut p2 = params();
        p2.quality = Quality::High;
        let b = q.enqueue(p2.clone(), vec![TaskInput::new(2, "b.mp4")]).unwrap();
        assert_eq!((a, b), (1, 2));
        assert!(q.all_checked());
        assert_eq!(q.checked_count(), 2);
        assert_eq!(q.next_runnable().unwrap().id, 1);
        assert_eq!(q.get(b).unwrap().params.quality, Quality::High);
        assert_eq!(q.get(a).unwrap().params.quality, Quality::Medium);
    }

    #[test]
    fn selection_and_order_drive_next_runnable_and_running_appends() {
        let mut q = TaskQueue::new(1, 1);
        let a = q.enqueue(params(), vec![TaskInput::new(1, "a.mp4")]).unwrap();
        let b = q.enqueue(params(), vec![TaskInput::new(2, "b.mp4")]).unwrap();
        let c = q.enqueue(params(), vec![TaskInput::new(3, "c.mp4")]).unwrap();
        q.set_state(a, TaskState::Running);
        assert_eq!(q.next_runnable().unwrap().id, b);
        q.set_checked(b, false);
        assert_eq!(q.next_runnable().unwrap().id, c);
        assert!(q.move_task(c, 0));
        assert_eq!(q.tasks().iter().map(|t| t.id).collect::<Vec<_>>(), vec![c, a, b]);
        q.set_state(a, TaskState::Queued);
        // A task enqueued while running joins the tail checked and is picked up.
        let d = q.enqueue(params(), vec![TaskInput::new(4, "d.mp4")]).unwrap();
        q.set_checked(c, false);
        assert_eq!(q.next_runnable().unwrap().id, a);
        q.set_state(a, TaskState::Running);
        assert_eq!(q.next_runnable().unwrap().id, d);
        assert!(!q.move_task(999, 0));
        assert!(!q.move_task(d, q.len() - 1));
    }

    #[test]
    fn invert_checked_flips_only_unfinished_tasks() {
        let mut q = TaskQueue::new(1, 1);
        let a = q.enqueue(params(), vec![TaskInput::new(1, "a.mp4")]).unwrap();
        let b = q.enqueue(params(), vec![TaskInput::new(2, "b.mp4")]).unwrap();
        let c = q.enqueue(params(), vec![TaskInput::new(3, "c.mp4")]).unwrap();
        q.set_checked(b, false);
        q.mark_completed(a, 1, 0);
        assert_eq!(q.invert_checked(), 2, "only unfinished tasks participate");
        assert!(q.get(a).unwrap().checked, "a completed card keeps its saved checkmark untouched");
        assert!(q.get(b).unwrap().checked);
        assert!(!q.get(c).unwrap().checked);
        assert_eq!(q.checked_count(), 1);
        assert_eq!(q.next_runnable().unwrap().id, b);
        assert_eq!(q.invert_checked(), 2, "inverting again restores the previous unfinished selection");
        assert!(!q.get(b).unwrap().checked);
        assert!(q.get(c).unwrap().checked);
        assert!(q.get(a).unwrap().checked);
    }

    #[test]
    fn interrupted_task_continues_remainder_but_snapshot_edit_restarts_all() {
        let mut q = TaskQueue::new(1, 1);
        let id = q.enqueue(params(), vec![TaskInput::new(10, "a.mp4"), TaskInput::new(11, "b.mp4"), TaskInput::new(12, "c.mp4")]).unwrap();
        q.set_state(id, TaskState::Running);
        q.mark_interrupted(id, vec![10, 999]);
        let t = q.get(id).unwrap();
        assert_eq!(t.state.completed_inputs(), &[10]);
        assert_eq!(q.pending_inputs(id).iter().map(|i| i.id).collect::<Vec<_>>(), vec![11, 12]);
        assert!(q.next_runnable().is_some(), "interrupted checked task is runnable for its remainder");
        let mut newp = params();
        newp.quality = Quality::Low;
        assert!(q.update_snapshot(id, newp, vec![TaskInput::new(10, "a.mp4"), TaskInput::new(11, "b.mp4")]));
        let t = q.get(id).unwrap();
        assert_eq!(t.state, TaskState::Queued, "editing a half-done snapshot clears partial progress");
        assert_eq!(q.pending_inputs(id).len(), 2, "whole task reruns from the first input");
        assert_eq!(t.params.quality, Quality::Low);
        assert!(!q.update_snapshot(id, params(), vec![]));
    }

    #[test]
    fn completed_task_stays_in_place_is_skipped_and_edit_requeues_it() {
        let mut q = TaskQueue::new(1, 1);
        let a = q.enqueue(params(), vec![TaskInput::new(1, "a.mp4")]).unwrap();
        let b = q.enqueue(params(), vec![TaskInput::new(2, "b.mp4"), TaskInput::new(3, "c.mp4")]).unwrap();
        let c = q.enqueue(params(), vec![TaskInput::new(4, "d.mp4")]).unwrap();
        assert!(q.mark_completed(a, 1, 0));
        assert!(q.mark_completed(b, 1, 1));
        let t = q.get(a).unwrap();
        assert_eq!(t.state, TaskState::Completed { done: 1, failed: 0 });
        assert_eq!(t.state.completion_counts(), Some((1, 0)));
        assert_eq!(q.tasks().iter().map(|t| t.id).collect::<Vec<_>>(), vec![a, b, c], "finished tasks keep their slots");
        assert_eq!(q.next_runnable().unwrap().id, c, "completed tasks are never picked again");
        assert!(q.pending_inputs(a).is_empty());
        assert_eq!(q.checked_count(), 1, "only unfinished tasks count as selected");
        assert_eq!(q.active_len(), 1);
        assert!(!q.set_checked(a, false), "a completed task cannot be toggled");
        assert!(q.get(a).unwrap().checked, "its stored selection is left intact for an explicit edit");
        assert!(q.has_checked_runnable());
        // Editing the finished snapshot clears its outcome and makes it runnable again.
        assert!(q.update_snapshot(a, params(), vec![TaskInput::new(1, "a.mp4")]));
        assert_eq!(q.get(a).unwrap().state, TaskState::Queued);
        assert_eq!(q.get(a).unwrap().state.completion_counts(), None);
        assert_eq!(q.next_runnable().unwrap().id, a);
        assert_eq!(q.checked_count(), 2);
        // Removing or clearing completed tasks works like any other slot.
        assert!(q.remove(b).is_some());
        assert_eq!(q.tasks().iter().map(|t| t.id).collect::<Vec<_>>(), vec![a, c]);
    }

    #[test]
    fn lifecycle_codes_and_sweep() {
        assert_eq!(Lifecycle::Stopped.key(), "lifecycle_stopped");
        assert!(Lifecycle::Running.sweeps());
        assert!(!Lifecycle::Paused.sweeps());
        assert!(!Lifecycle::Stopped.sweeps());
    }

    #[test]
    fn failure_reports_keep_raw_text_and_pick_friendly_reason() {
        let raw = "frame check failed: source decoded 432 video frames, encoded segments decoded 429; output was not published";
        let r = FailureReport::new(raw);
        assert_eq!(r.reason, FailureReason::VideoIntegrity);
        assert_eq!(r.raw, raw);
        assert_eq!(classify_failure("Error opening output files: Permission denied"), FailureReason::OutputUnwritable);
        assert_eq!(classify_failure("Unknown encoder 'libx265'"), FailureReason::EncoderUnavailable);
        assert_eq!(classify_failure("No such file or directory"), FailureReason::SourceMissing);
        assert_eq!(classify_failure("subtitle is not supported by the target container: a.pgs"), FailureReason::SubtitleUnsupported);
        assert_eq!(classify_failure("source has no audio stream to extract"), FailureReason::NoAudioTrack);
        assert_eq!(classify_failure("something completely unexpected"), FailureReason::Unknown);
        assert_eq!(classify_worker_failure(&crate::worker::FailKind::SpawnMissing, ""), FailureReason::FfmpegMissing);
        assert_eq!(classify_worker_failure(&crate::worker::FailKind::Replace("exists".into()), "x"), FailureReason::OutputPublishFailed);
    }

    #[test]
    fn structured_failures_pick_specific_human_and_fix_keys() {
        use crate::worker::FailKind;

        let target = "target-size check failed: assembled output is 12.30 MB, above the requested 10 MB cap (CPU encoder)";
        assert_eq!(classify_worker_failure(&FailKind::TargetSize(target.into()), target), FailureReason::TargetSize);
        assert_eq!(classify_worker_failure(&FailKind::ColorUnsupported("Dolby Vision Profile 5 无法安全转换".into()), "中文"), FailureReason::ColorUnsupported);
        assert_eq!(
            crate::task_exec::prepare_error_reason(&crate::task_exec::PrepareError::BurnNeedsSingleSubtitle("a.mp4".into())),
            FailureReason::SubtitleConfig
        );
    }

    #[test]
    fn target_size_is_mutually_exclusive_with_modes_that_do_not_encode_a_lossy_main_picture() {
        use crate::formats::{template_by_id, VideoCodec};

        let mut p = params();
        p.target_size_mib = Some(100);
        let n = p.clone().normalized();
        assert_eq!(n.targets_size(), Some(100));
        assert_eq!(n.quality, Quality::Medium, "the remembered tier survives as the fallback when target mode is left");
        assert_eq!(n.kind(), TaskKind::Convert);

        p.output_content = OutputContent::VideoOnly;
        assert_eq!(p.clone().normalized().targets_size(), Some(100), "video-only still has a targetable lossy encoder and drops audio from the budget");

        for (content, remux) in [
            (OutputContent::FullVideo, true),
            (OutputContent::AudioOnly, false),
            (OutputContent::Separate, false),
        ] {
            let mut q = params();
            q.target_size_mib = Some(100);
            q.output_content = content;
            q.remux_only = remux;
            let normalized = q.normalized();
            assert_eq!(normalized.targets_size(), None, "{content:?} remux={remux} must not keep target mode");
            assert_eq!(normalized.target_size_mib, None);
        }
        // Separate's stream-copy preference is irrelevant: Separate as a kind
        // is not offered target mode even when it re-encodes.
        let mut sep = params();
        sep.target_size_mib = Some(100);
        sep.output_content = OutputContent::Separate;
        sep.copy_video_stream = false;
        assert!(!sep.supports_target_size());
        assert_eq!(sep.normalized().target_size_mib, None);

        let prores = template_by_id("prores-mov").unwrap();
        assert_eq!(prores.video, VideoCodec::ProRes);
        assert_eq!(prores.audio.bitrate_kbps(TARGET_QUALITY_FOR_TEST), None, "ProRes's PCM soundtrack has no nominal bitrate to budget");
        let mut pr = params();
        pr.target_size_mib = Some(100);
        pr.template = prores;
        pr.backend_key = "prores_cpu".into();
        let normalized = pr.normalized();
        assert_eq!(normalized.target_size_mib, None);
        assert_eq!(normalized.targets_size(), None);

        // Zero is not a size cap; non-normalized helper never reports it.
        let mut zero = params();
        zero.target_size_mib = Some(0);
        assert_eq!(zero.targets_size(), None);
        assert_eq!(zero.normalized().target_size_mib, None);
        // Absurdly large caps are never carried into an encoder job either;
        // the interactive/API validation rejects them explicitly beforehand.
        let mut huge = params();
        huge.target_size_mib = Some(100_000_000);
        assert_eq!(huge.targets_size(), None);
        assert_eq!(huge.normalized().target_size_mib, None);
        let mut over_by_one = params();
        over_by_one.target_size_mib = Some(u64::from(crate::target_size::MAX_TARGET_MIB) + 1);
        assert_eq!(over_by_one.normalized().target_size_mib, None);
        let mut maximum = params();
        maximum.target_size_mib = Some(u64::from(crate::target_size::MAX_TARGET_MIB));
        assert_eq!(maximum.normalized().targets_size(), Some(u64::from(crate::target_size::MAX_TARGET_MIB)));

        // Every lossy video family keeps target mode for full-video convert.
        for id in ["h264-mp4", "h264-mkv", "hevc-mp4", "hevc-mkv", "av1-mp4", "av1-mkv", "av1-webm", "vp9-webm", "vp9-mkv"] {
            let mut q = params();
            q.target_size_mib = Some(50);
            q.template = template_by_id(id).unwrap();
            assert_eq!(q.normalized().targets_size(), Some(50), "{id}");
        }
    }
    const TARGET_QUALITY_FOR_TEST: Quality = Quality::Medium;


    #[test]
    fn merge_is_its_own_kind_and_normalizes_to_one_full_video_targetable_encode() {
        let mut p = params();
        p.merge_sequence = true;
        p.output_content = OutputContent::AudioOnly;
        p.remux_only = true;
        p.loudness = true;
        p.copy_video_stream = true;
        p.target_size_mib = Some(25);
        let n = p.normalized();
        assert_eq!(n.kind(), TaskKind::Merge);
        assert_eq!(n.output_content, OutputContent::FullVideo);
        assert!(!n.remux_only && !n.loudness && !n.copies_video_stream());
        assert!(n.uses_video_encoder());
        assert_eq!(n.targets_size(), Some(25), "the one merged film can be capped as a whole");
        let cs = n.control_state();
        assert!(cs.quality && cs.video_encoder && cs.video_template && cs.resolution);
        assert!(!cs.output_content && !cs.remux_switch && !cs.copy_video_switch && !cs.loudness, "single-file kind switches do not apply while editing a merge snapshot");
        assert!(!cs.audio_format, "merge uses the template soundtrack");

        // ProRes has no nominal bitrate budget, so target mode is dropped with it.
        let mut prores = params();
        prores.merge_sequence = true;
        prores.template = crate::formats::template_by_id("prores-mov").unwrap();
        prores.backend_key = "prores_cpu".into();
        prores.target_size_mib = Some(25);
        let normalized = prores.normalized();
        assert_eq!(normalized.kind(), TaskKind::Merge);
        assert_eq!(normalized.target_size_mib, None);
        // An ordinary task is never mistaken for a merge.
        assert_ne!(params().kind(), TaskKind::Merge);
        assert!(!params().merge_sequence);
    }

}