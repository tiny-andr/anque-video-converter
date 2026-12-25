//! Sealing a task snapshot into one immutable worker batch.
//!
//! This module deliberately has no UI or thread ownership: the GUI scheduler
//! and the in-process agent surface both call `prepare_batch` so a task runs
//! with exactly the parameters, file order and per-file choices it was sealed
//! with. Starting the returned job, routing its events and moving on to the
//! next task are separate steps.

use std::path::Path;

use crate::batch_plan;
use crate::formats::{backend_by_key, first_backend_for};
use crate::naming;
use crate::p0;
use crate::p0::{OutputContent, TaskExtras};
use crate::task_model::{FailureReason, Task, TaskInput, TaskParams};
use crate::worker::BatchJob;

/// A reason the snapshot cannot be handed to the encoder yet. These are
/// pre-flight findings, not failed encodes: nothing has been spawned.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PrepareError {
    /// The task contains no inputs. `TaskQueue::enqueue` rejects this too; a
    /// defensive check here keeps hand-built snapshots safe.
    Empty,
    /// These source files disappeared or were moved after being added.
    MissingSources(Vec<String>),
    /// The output directory could not be created or is not a directory.
    OutputDir(String),
    /// The chosen video backend does not belong to this template's codec.
    EncoderUnavailable { codec: String, key: String },
    /// Remux-only copies streams without re-encoding, so trimming a file in
    /// such a task is not supported.
    TrimInRemux(String),
    /// Separate's fast path copies compressed video packets, so it cannot make
    /// the frame-exact cut that a trim range requires. Turn the switch off to
    /// re-encode the trimmed picture.
    TrimInVideoCopy(String),
    /// An attached subtitle file is not supported by the task's container.
    SubtitleUnsupported { file: String, subtitle: String, target: String },
    /// Hard-subtitle burn-in changes pixels, so it needs a task whose video
    /// is actually re-encoded (audio-only, remux and Separate's stream-copy
    /// fast path cannot carry it).
    BurnNeedsVideoReencode(String),
    /// Burn-in renders exactly one external subtitle file into the picture.
    BurnNeedsSingleSubtitle(String),
    /// The selected subtitle file's format cannot be rendered by libass.
    BurnSubtitleUnsupported { file: String, subtitle: String },
    /// A merge joins at least two ordered segments into one deliverable.
    MergeNeedsTwoSegments,
    /// Soft subtitle tracks are per-file attachments; a merged output would
    /// need a clear per-segment ownership rule. Merge supports burned
    /// subtitles (pixels) only until a multi-track policy is defined.
    MergeSoftSubtitlesUnsupported { file: String },
}

/// The immutable material needed to start and observe one task. Input ids are
/// the stable ids from the snapshot, not positions in the task queue.
#[derive(Clone, Debug)]
pub struct PreparedBatch {
    pub task_id: u64,
    pub job: BatchJob,
    pub item_ids: Vec<u64>,
    pub file_name_mode_forced: bool,
}

impl PreparedBatch {
    pub fn total(&self) -> usize {
        self.item_ids.len()
    }
}

fn clean_path(input: &str) -> String {
    let mut s = input.trim().trim_matches('"').replace('/', "\\");
    while s.len() > 3 && s.ends_with('\\') {
        s.pop();
    }
    s
}

fn file_name(path: &str) -> String {
    Path::new(path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.to_string())
}

/// Pure pre-flight validation of a snapshot's parameter/input combination.
/// Both the GUI (before freezing or updating a task) and `prepare_batch` call
/// this, so an incompatible subtitle or trim range is reported at the exact
/// moment the user commits instead of failing only when the worker starts.
pub fn validate_task_inputs(params: &TaskParams, inputs: &[TaskInput]) -> Result<(), PrepareError> {
    let params = params.clone().normalized();
    let extras: Vec<TaskExtras> = inputs.iter().map(|i| i.extras.clone()).collect();
    if params.merge_sequence {
        if inputs.len() < 2 {
            return Err(PrepareError::MergeNeedsTwoSegments);
        }
        if let Some((input, _)) = inputs.iter().zip(extras.iter()).find(|(_, e)| !e.burn_in && !e.subtitles.is_empty()) {
            return Err(PrepareError::MergeSoftSubtitlesUnsupported { file: file_name(&input.path) });
        }
    }
    if params.remux_only {
        if let Some((input, _)) = inputs.iter().zip(extras.iter()).find(|(_, e)| e.trim.is_some()) {
            return Err(PrepareError::TrimInRemux(file_name(&input.path)));
        }
    }
    if params.copies_video_stream() {
        if let Some((input, _)) = inputs.iter().zip(extras.iter()).find(|(_, e)| e.trim.is_some()) {
            return Err(PrepareError::TrimInVideoCopy(file_name(&input.path)));
        }
    }
    for (input, e) in inputs.iter().zip(extras.iter()) {
        if e.burn_in {
            if !params.uses_video_encoder() {
                return Err(PrepareError::BurnNeedsVideoReencode(file_name(&input.path)));
            }
            if e.subtitles.len() != 1 {
                return Err(PrepareError::BurnNeedsSingleSubtitle(file_name(&input.path)));
            }
            if !p0::burn_in_supported(&e.subtitles[0]) {
                return Err(PrepareError::BurnSubtitleUnsupported {
                    file: file_name(&input.path),
                    subtitle: file_name(&e.subtitles[0]),
                });
            }
        }
    }
    if params.output_content != OutputContent::AudioOnly {
        for (input, e) in inputs.iter().zip(extras.iter()) {
            if e.burn_in {
                // Burned subtitles are rendered to pixels; the target
                // container never has to carry a subtitle track codec.
                continue;
            }
            if let Some(bad) = e.subtitles.iter().find(|s| !p0::subtitle_supported(s, params.template.container)) {
                return Err(PrepareError::SubtitleUnsupported {
                    file: file_name(&input.path),
                    subtitle: file_name(bad),
                    target: params.template.label().to_string(),
                });
            }
        }
    }
    Ok(())
}

/// Friendly reason for a pre-flight finding, shared by GUI and headless engine.
pub fn prepare_error_reason(err: &PrepareError) -> FailureReason {
    use PrepareError::*;
    match err {
        Empty => FailureReason::InvalidCombination,
        MissingSources(_) => FailureReason::SourceMissing,
        OutputDir(_) => FailureReason::OutputUnwritable,
        EncoderUnavailable { .. } => FailureReason::EncoderUnavailable,
        SubtitleUnsupported { .. } | BurnSubtitleUnsupported { .. } | MergeSoftSubtitlesUnsupported { .. } => FailureReason::SubtitleUnsupported,
        BurnNeedsVideoReencode(_) | BurnNeedsSingleSubtitle(_) => FailureReason::SubtitleConfig,
        TrimInRemux(_) | TrimInVideoCopy(_) | MergeNeedsTwoSegments => FailureReason::InvalidCombination,
    }
}

/// Localized plain-language detail for a pre-flight finding. The GUI error
/// panel and the headless engine's JSON `error.raw` both use this so users
/// never have to read English internal strings.
pub fn prepare_error_detail(lang: crate::i18n::Lang, err: &PrepareError) -> String {
    use crate::i18n::tf;
    use PrepareError::*;
    match err {
        Empty => tf(lang, "prep_err_empty", &[]),
        MissingSources(paths) => tf(lang, "prep_err_missing_sources", &[("files", &paths.join("\n"))]),
        OutputDir(dir) => tf(lang, "prep_err_output_dir", &[("dir", dir)]),
        EncoderUnavailable { codec, key } => tf(lang, "prep_err_encoder_unavailable", &[("codec", codec), ("key", key)]),
        TrimInRemux(file) => tf(lang, "prep_err_trim_in_remux", &[("file", file)]),
        TrimInVideoCopy(file) => tf(lang, "prep_err_trim_in_video_copy", &[("file", file)]),
        SubtitleUnsupported { file, subtitle, target } => tf(
            lang,
            "prep_err_subtitle_unsupported",
            &[("file", file), ("subtitle", subtitle), ("target", target)],
        ),
        BurnNeedsVideoReencode(file) => tf(lang, "prep_err_burn_needs_video_reencode", &[("file", file)]),
        BurnNeedsSingleSubtitle(file) => tf(lang, "prep_err_burn_needs_single_subtitle", &[("file", file)]),
        BurnSubtitleUnsupported { file, subtitle } => tf(
            lang,
            "prep_err_burn_subtitle_unsupported",
            &[("file", file), ("subtitle", subtitle)],
        ),
        MergeNeedsTwoSegments => tf(lang, "prep_err_merge_needs_two_segments", &[]),
        MergeSoftSubtitlesUnsupported { file } => tf(lang, "prep_err_merge_soft_subtitles", &[("file", file)]),
    }
}

/// Seal `task` into a worker job. `batch_id` is allocated by the caller so
/// event routing can ignore late messages from a previous run.
///
/// The snapshot is normalised once more here, never mutated: a remux task can
/// never carry loudness or a trim range into the encoder even if it was built
/// outside `TaskQueue::enqueue`.
///
/// `verify_output_integrity` is latched onto the worker job for this batch
/// only. It enables the expensive post-encode full-decode count passes; the
/// caller's persistent preference is never read or changed here.
pub fn prepare_batch(
    batch_id: u64,
    ffmpeg: &str,
    task: &Task,
    concurrency: usize,
    verify_output_integrity: bool,
) -> Result<PreparedBatch, PrepareError> {
    if task.inputs.is_empty() {
        return Err(PrepareError::Empty);
    }
    let params = task.params.clone().normalized();
    let sources: Vec<String> = task.inputs.iter().map(|i| i.path.clone()).collect();

    let missing: Vec<String> = sources.iter().filter(|p| !Path::new(p.as_str()).is_file()).cloned().collect();
    if !missing.is_empty() {
        return Err(PrepareError::MissingSources(missing));
    }
    validate_task_inputs(&params, &task.inputs)?;

    let output_dir = clean_path(&crate::settings::resolve_output_dir(&params.output_dir));
    let output_ready = std::fs::create_dir_all(&output_dir).is_ok() && Path::new(&output_dir).is_dir();
    if !output_ready {
        return Err(PrepareError::OutputDir(output_dir));
    }

    let encoder_key: String = if params.uses_video_encoder() {
        let usable = backend_by_key(&params.backend_key)
            .filter(|b| b.video == params.template.video)
            .map(|b| b.key);
        match usable {
            Some(key) => key.to_string(),
            None => {
                return Err(PrepareError::EncoderUnavailable {
                    codec: params.template.video.display().to_string(),
                    key: params.backend_key.clone(),
                })
            }
        }
    } else {
        // Never launched for these kinds; the worker only needs a well-formed
        // placeholder while audio-only/remux paths bypass the video encoder.
        first_backend_for(params.template.video).key.to_string()
    };

    let extras: Vec<TaskExtras> = task.inputs.iter().map(|i| i.extras.clone()).collect();

    let effective_mode = naming::effective_file_name_mode(params.file_name_mode, &output_dir, &sources);
    let file_name_mode_forced = effective_mode != params.file_name_mode;
    let plan = batch_plan::plan_batch_named(
        &sources,
        &output_dir,
        effective_mode,
        &params.custom_name,
        params.template,
        params.output_content,
        params.audio_format,
    );
    // A merge is one deliverable named after its first segment by default, or
    // explicitly by the user's custom name. The other inputs are normalized
    // into that single output, not published beside it. Pass the same custom
    // text so the single-output plan is literal even when it differs from the
    // first segment's original name.
    let finals: Vec<String> = if params.merge_sequence {
        let ext = p0::output_extension(params.template, params.output_content, params.audio_format);
        naming::plan_outputs_named(&sources[..1], &output_dir, effective_mode, ext, &params.custom_name)
            .into_iter()
            .map(|(_, dst)| dst)
            .collect()
    } else {
        plan.finals
    };
    let concurrency = concurrency.clamp(1, 16) as usize;
    let job = BatchJob {
        batch_id,
        ffmpeg: ffmpeg.to_string(),
        backend_key: encoder_key,
        template: params.template,
        quality: params.quality,
        target_size_mib: params.targets_size(),
        merge: params.merge_sequence,
        prores_profile: params.prores_profile,
        resolution: params.resolution,
        file_name_mode: effective_mode,
        concurrency,
        verify_output_integrity,
        output_dir,
        sources,
        finals,
        output_content: params.output_content,
        audio_format: params.audio_format,
        remux_only: params.remux_only,
        loudness: params.loudness,
        // Only the Separate fast path uses this; other kinds carry false here.
        copy_video_stream: params.copies_video_stream(),
        extras,
    };
    Ok(PreparedBatch {
        task_id: task.id,
        // Merge emits one output/outcome (slot 0); its remaining input ids
        // stay in the sealed snapshot as ordered segments.
        item_ids: if params.merge_sequence { vec![task.inputs[0].id] } else { task.inputs.iter().map(|i| i.id).collect() },
        job,
        file_name_mode_forced,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formats::{template_by_id, FileNameMode};
    use crate::p0::{AudioFormat, FrameRange, OutputContent};
    use crate::task_model::{TaskInput, TaskKind, TaskParams, TaskQueue};

    fn scratch(label: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("anque-task-exec-{label}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn params(template_key: &str, out: &Path) -> TaskParams {
        TaskParams {
            template: template_by_id(template_key).expect("known template"),
            backend_key: "h264_cpu".into(),
            quality: crate::formats::Quality::High,
            target_size_mib: None,
            merge_sequence: false,
            prores_profile: crate::formats::ProResProfile::DEFAULT,
            resolution: crate::formats::Resolution::Source,
            file_name_mode: FileNameMode::RandomSuffix,
            custom_name: String::new(),
            output_dir: out.to_string_lossy().into_owned(),
            output_content: OutputContent::FullVideo,
            audio_format: AudioFormat::M4a,
            remux_only: false,
            loudness: false,
            copy_video_stream: true,
        }
    }

    fn temp_task(params: TaskParams, sources: &[String]) -> Task {
        let mut q = TaskQueue::new(1, 1);
        let inputs: Vec<TaskInput> = sources.iter().map(|p| TaskInput::new(q.alloc_input_id(), p.clone())).collect();
        let id = q.enqueue(params, inputs).unwrap();
        q.get(id).unwrap().clone()
    }

    #[test]
    fn sealed_snapshot_becomes_one_job_with_stable_ids_and_order() {
        let dir = scratch("order");
        let a = dir.join("b.mp4");
        let b = dir.join("a.mp4");
        std::fs::write(&a, b"x").unwrap();
        std::fs::write(&b, b"x").unwrap();
        let out = dir.join("out");
        let task = temp_task(params("h264-mp4", &out), &[b.to_string_lossy().into(), a.to_string_lossy().into()]);
        let prepared = prepare_batch(7, "ffmpeg", &task, 99, true).unwrap();
        assert_eq!(prepared.task_id, task.id);
        assert_eq!(prepared.item_ids, task.inputs.iter().map(|i| i.id).collect::<Vec<_>>());
        assert_eq!(prepared.job.batch_id, 7);
        assert_eq!(prepared.job.sources, vec![b.to_string_lossy().to_string(), a.to_string_lossy().to_string()]);
        assert_eq!(prepared.job.finals.len(), 2);
        assert!(prepared.job.finals[0].ends_with(".mp4"));
        assert_eq!(prepared.job.concurrency, 16, "worker concurrency is clamped");
        assert_eq!(prepared.job.backend_key, "h264_cpu");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn missing_sources_are_reported_before_any_job_exists() {
        let dir = scratch("missing");
        let gone = dir.join("gone.mp4").to_string_lossy().into_owned();
        let task = temp_task(params("h264-mp4", &dir.join("out")), &[gone.clone()]);
        assert_eq!(prepare_batch(1, "ffmpeg", &task, 1, true).unwrap_err(), PrepareError::MissingSources(vec![gone]));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn wrong_codec_backend_is_rejected_instead_of_silently_substituted() {
        let dir = scratch("backend");
        let a = dir.join("a.mp4");
        std::fs::write(&a, b"x").unwrap();
        let mut p = params("hevc-mp4", &dir.join("out"));
        p.backend_key = "h264_cpu".into();
        let task = temp_task(p, &[a.to_string_lossy().into()]);
        assert!(matches!(prepare_batch(1, "ffmpeg", &task, 1, true), Err(PrepareError::EncoderUnavailable { .. })));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn prepare_batch_latches_the_output_integrity_preference_on_each_job() {
        let dir = scratch("integrity-latch");
        let a = dir.join("a.mp4");
        std::fs::write(&a, b"x").unwrap();
        let task = temp_task(params("h264-mp4", &dir.join("out")), &[a.to_string_lossy().into()]);
        assert!(!prepare_batch(1, "ffmpeg", &task, 1, false).unwrap().job.verify_output_integrity);
        assert!(prepare_batch(2, "ffmpeg", &task, 1, true).unwrap().job.verify_output_integrity);
        assert!(task.params.uses_video_encoder(), "the preference is a job policy, not a task recipe change");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn audio_only_bypasses_video_backend_but_remux_trim_is_rejected() {
        let dir = scratch("audio");
        let a = dir.join("a.mp4");
        std::fs::write(&a, b"x").unwrap();
        let out = dir.join("out");
        let mut p = params("h264-mp4", &out);
        p.output_content = OutputContent::AudioOnly;
        p.backend_key = "not-an-encoder".into();
        let task = temp_task(p, &[a.to_string_lossy().into()]);
        let prepared = prepare_batch(1, "ffmpeg", &task, 1, true).unwrap();
        assert_eq!(prepared.job.output_content, OutputContent::AudioOnly);
        assert!(prepared.job.verify_output_integrity);
        assert!(!prepared.job.loudness);
        assert_eq!(prepared.job.backend_key, first_backend_for(prepared.job.template.video).key);

        let mut q = TaskQueue::new(1, 1);
        let mut p = params("h264-mp4", &out);
        p.remux_only = true;
        p.loudness = true;
        let mut extras = TaskExtras::default();
        extras.trim = FrameRange::new(0, 0);
        let mut input = TaskInput::new(q.alloc_input_id(), a.to_string_lossy().to_string());
        input.extras = extras;
        let id = q.enqueue(p, vec![input]).unwrap();
        let task = q.get(id).unwrap();
        assert!(matches!(prepare_batch(2, "ffmpeg", task, 1, true), Err(PrepareError::TrimInRemux(_))));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn original_names_in_a_shared_folder_are_forced_to_random_suffix() {
        let dir = scratch("names");
        let a = dir.join("clip.mp4");
        std::fs::write(&a, b"x").unwrap();
        let mut p = params("h264-mp4", &dir);
        p.file_name_mode = FileNameMode::Original;
        let task = temp_task(p, &[a.to_string_lossy().into()]);
        let prepared = prepare_batch(1, "ffmpeg", &task, 1, true).unwrap();
        assert!(prepared.file_name_mode_forced);
        assert_eq!(prepared.job.file_name_mode, FileNameMode::RandomSuffix);
        assert_ne!(Path::new(&prepared.job.finals[0]), Path::new(&a));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn custom_names_are_snapshotted_safely_even_beside_sources_and_for_a_merged_deliverable() {
        let dir = scratch("custom-names");
        let a = dir.join("a.mkv");
        let b = dir.join("b.mkv");
        std::fs::write(&a, b"x").unwrap();
        std::fs::write(&b, b"y").unwrap();
        let out = dir.join("out");
        let mut p = params("h264-mkv", &out);
        p.file_name_mode = FileNameMode::Custom;
        p.custom_name = r"成片:第一集?".into();
        let task = temp_task(p.clone(), &[a.to_string_lossy().into(), b.to_string_lossy().into()]);
        let prepared = prepare_batch(1, "ffmpeg", &task, 1, true).unwrap();
        assert!(!prepared.file_name_mode_forced, "a literal custom name is safe even where Original is not");
        assert_eq!(prepared.job.file_name_mode, FileNameMode::Custom);
        assert_eq!(Path::new(&prepared.job.finals[0]), out.join("成片_第一集_.mkv"));
        assert_eq!(Path::new(&prepared.job.finals[1]), out.join("成片_第一集_ (2).mkv"));

        // Merge publishes one file: it takes the custom name itself rather
        // than being renamed to the first segment's stem.
        let mut merged = p;
        merged.merge_sequence = true;
        merged.custom_name = "年度合辑".into();
        let task = temp_task(merged, &[a.to_string_lossy().into(), b.to_string_lossy().into()]);
        let prepared = prepare_batch(2, "ffmpeg", &task, 1, true).unwrap();
        assert_eq!(prepared.job.finals, vec![out.join("年度合辑.mkv").to_string_lossy().into_owned()]);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn separate_video_copy_bypasses_backend_until_the_switch_is_turned_off() {
        let dir = scratch("separate-copy-preflight");
        let a = dir.join("a.mp4");
        std::fs::write(&a, b"x").unwrap();
        let out = dir.join("out");
        let mut p = params("hevc-mp4", &out);
        p.output_content = OutputContent::Separate;
        p.audio_format = AudioFormat::Mp3;
        p.backend_key = "not-an-encoder".into();
        assert!(p.copy_video_stream, "the snapshot default is the fast copy path");
        let task = temp_task(p.clone(), &[a.to_string_lossy().into()]);
        let prepared = prepare_batch(1, "ffmpeg", &task, 1, true).unwrap();
        assert!(prepared.job.copy_video_stream);
        assert_eq!(prepared.job.audio_format, AudioFormat::Mp3);
        assert_eq!(prepared.job.output_content, OutputContent::Separate);
        assert_eq!(prepared.job.backend_key, first_backend_for(prepared.job.template.video).key);

        // Turning the switch off restores the original encoder validation.
        p.copy_video_stream = false;
        let task = temp_task(p, &[a.to_string_lossy().into()]);
        assert!(matches!(prepare_batch(2, "ffmpeg", &task, 1, true), Err(PrepareError::EncoderUnavailable { .. })));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn separate_video_copy_rejects_trim_but_reencoding_accepts_it() {
        let dir = scratch("separate-copy-trim");
        let a = dir.join("clip.mp4");
        std::fs::write(&a, b"x").unwrap();
        let out = dir.join("out");
        let mut q = TaskQueue::new(1, 1);
        let mut p = params("h264-mp4", &out);
        p.output_content = OutputContent::Separate;
        let mut extras = TaskExtras::default();
        extras.trim = FrameRange::new(0, 23);
        let mut input = TaskInput::new(q.alloc_input_id(), a.to_string_lossy().to_string());
        input.extras = extras;
        let id = q.enqueue(p, vec![input]).unwrap();
        assert_eq!(
            prepare_batch(1, "ffmpeg", q.get(id).unwrap(), 1, true).unwrap_err(),
            PrepareError::TrimInVideoCopy("clip.mp4".into())
        );
        let inputs = q.get(id).unwrap().inputs.clone();
        let mut encode = params("h264-mp4", &out);
        encode.output_content = OutputContent::Separate;
        encode.copy_video_stream = false;
        assert!(q.update_snapshot(id, encode, inputs));
        let prepared = prepare_batch(2, "ffmpeg", q.get(id).unwrap(), 1, true).unwrap();
        assert!(!prepared.job.copy_video_stream, "disabled switch takes the frame-exact encoding path");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn burn_in_preflight_requires_one_supported_subtitle_and_a_reencoding_kind() {
        let dir = scratch("burn-preflight");
        let a = dir.join("clip.mp4");
        std::fs::write(&a, b"x").unwrap();
        let srt = dir.join("clip.srt");
        std::fs::write(&srt, b"1\n00:00:00,000 --> 00:00:01,000\nhi\n").unwrap();
        let out = dir.join("out");
        let mut q = TaskQueue::new(1, 1);
        let mut extras = TaskExtras::default();
        extras.subtitles = vec![srt.to_string_lossy().into_owned()];
        extras.burn_in = true;
        let mut input = TaskInput::new(q.alloc_input_id(), a.to_string_lossy().to_string());
        input.extras = extras.clone();
        // Convert re-encodes video: ASS/SRT burn is allowed even when the
        // container would reject that file as a soft track (ASS into MP4).
        let p = params("h264-mp4", &out);
        let mut ass_extras = extras.clone();
        let ass = dir.join("clip.ass");
        std::fs::write(&ass, b"[Script Info]\n").unwrap();
        ass_extras.subtitles = vec![ass.to_string_lossy().into_owned()];
        let mut ass_input = TaskInput::new(q.alloc_input_id(), a.to_string_lossy().to_string());
        ass_input.extras = ass_extras;
        let id = q.enqueue(p.clone(), vec![ass_input.clone()]).unwrap();
        let prepared = prepare_batch(3, "ffmpeg", q.get(id).unwrap(), 1, true).unwrap();
        assert!(prepared.job.extras[0].burn_in);
        // Video-only also re-encodes the picture and accepts burn-in.
        let mut vo = p.clone();
        vo.output_content = OutputContent::VideoOnly;
        let id = q.enqueue(vo, vec![ass_input.clone()]).unwrap();
        assert!(prepare_batch(4, "ffmpeg", q.get(id).unwrap(), 1, true).is_ok());

        // Remux only, audio only and Separate's copy fast path copy or omit
        // the picture, so burn-in is rejected before anything starts.
        let mut remux = p.clone();
        remux.remux_only = true;
        let id = q.enqueue(remux, vec![ass_input.clone()]).unwrap();
        assert_eq!(prepare_batch(5, "ffmpeg", q.get(id).unwrap(), 1, true).unwrap_err(), PrepareError::BurnNeedsVideoReencode("clip.mp4".into()));
        let mut audio = p.clone();
        audio.output_content = OutputContent::AudioOnly;
        let id = q.enqueue(audio, vec![ass_input.clone()]).unwrap();
        assert_eq!(prepare_batch(6, "ffmpeg", q.get(id).unwrap(), 1, true).unwrap_err(), PrepareError::BurnNeedsVideoReencode("clip.mp4".into()));
        let mut separate_copy = p.clone();
        separate_copy.output_content = OutputContent::Separate;
        separate_copy.copy_video_stream = true;
        let id = q.enqueue(separate_copy.clone(), vec![ass_input.clone()]).unwrap();
        assert_eq!(prepare_batch(7, "ffmpeg", q.get(id).unwrap(), 1, true).unwrap_err(), PrepareError::BurnNeedsVideoReencode("clip.mp4".into()));
        // Turning the fast copy off makes Separate a real re-encode again.
        separate_copy.copy_video_stream = false;
        let id = q.enqueue(separate_copy, vec![ass_input.clone()]).unwrap();
        assert!(prepare_batch(8, "ffmpeg", q.get(id).unwrap(), 1, true).is_ok());

        // Exactly one supported text subtitle is required.
        let mut two = extras.clone();
        two.subtitles.push(ass.to_string_lossy().into_owned());
        let mut two_input = input.clone();
        two_input.id = q.alloc_input_id();
        two_input.extras = two;
        let id = q.enqueue(p.clone(), vec![two_input]).unwrap();
        assert_eq!(prepare_batch(9, "ffmpeg", q.get(id).unwrap(), 1, true).unwrap_err(), PrepareError::BurnNeedsSingleSubtitle("clip.mp4".into()));
        let mut bad = extras.clone();
        bad.subtitles = vec![dir.join("clip.sup").to_string_lossy().into_owned()];
        let mut bad_input = input.clone();
        bad_input.id = q.alloc_input_id();
        bad_input.extras = bad;
        let id = q.enqueue(p.clone(), vec![bad_input]).unwrap();
        assert!(matches!(prepare_batch(10, "ffmpeg", q.get(id).unwrap(), 1, true), Err(PrepareError::BurnSubtitleUnsupported { .. })));
        // Soft mode keeps the original container compatibility rule: ASS cannot be
        // soft-embedded into MOV, while burn-in only outputs pixels and is
        // independent of the container's subtitle codecs.
        let mut mov = params("prores-mov", &out);
        mov.backend_key = "prores_cpu".into();
        let mut soft_ass = ass_input.clone();
        soft_ass.extras.burn_in = false;
        let id = q.enqueue(mov.clone(), vec![soft_ass]).unwrap();
        assert!(matches!(prepare_batch(11, "ffmpeg", q.get(id).unwrap(), 1, true), Err(PrepareError::SubtitleUnsupported { .. })));
        let mov_burn = ass_input;
        let id = q.enqueue(mov, vec![mov_burn]).unwrap();
        assert!(prepare_batch(12, "ffmpeg", q.get(id).unwrap(), 1, true).is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn merge_snapshot_becomes_one_ordered_output_job_with_trim_burn_and_target_support() {
        let dir = scratch("merge-plan");
        let first = dir.join("first.mp4");
        let second = dir.join("second.mkv");
        std::fs::write(&first, b"a").unwrap();
        std::fs::write(&second, b"b").unwrap();
        let out = dir.join("out");
        let mut q = TaskQueue::new(1, 1);
        let mut p = params("h264-mp4", &out);
        p.merge_sequence = true;
        // Merge normalization ignores impossible single-file shortcuts.
        p.output_content = OutputContent::AudioOnly;
        p.loudness = true;
        p.remux_only = true;
        p.target_size_mib = Some(25);
        let srt = dir.join("burn.srt");
        std::fs::write(&srt, "1\n00:00:00,000 --> 00:00:01,000\nhello\n").unwrap();
        let a = TaskInput {
            id: q.alloc_input_id(),
            path: second.to_string_lossy().into_owned(),
            extras: TaskExtras { subtitles: vec![srt.to_string_lossy().into_owned()], burn_in: true, ..Default::default() },
        };
        let b = TaskInput { id: q.alloc_input_id(), path: first.to_string_lossy().into_owned(), extras: TaskExtras::default() };
        let id = q.enqueue(p.clone(), vec![a.clone(), b.clone()]).unwrap();
        let task = q.get(id).unwrap();
        assert_eq!(task.kind(), TaskKind::Merge);
        assert_eq!(task.params.output_content, OutputContent::FullVideo);
        assert!(!task.params.remux_only && !task.params.loudness && !task.params.copies_video_stream());
        let prepared = prepare_batch(1, "ffmpeg", task, 4, true).unwrap();
        assert!(prepared.job.merge);
        assert_eq!(prepared.job.output_content, OutputContent::FullVideo);
        assert_eq!(prepared.job.finals.len(), 1, "one merged deliverable, not one per segment");
        assert_eq!(prepared.job.sources, vec![second.to_string_lossy().to_string(), first.to_string_lossy().to_string()], "user order is preserved verbatim");
        assert_eq!(prepared.item_ids, vec![a.id], "one worker outcome keyed to the first snapshot input id");
        assert_eq!(prepared.total(), 1);
        assert_eq!(prepared.job.extras.len(), 2);
        assert!(prepared.job.extras[0].burn_in);
        assert_eq!(prepared.job.target_size_mib, Some(25), "target-size mode applies to the one merged film");
        assert!(prepared.job.finals[0].ends_with(".mp4"));

        // Fewer than two segments is refused before anything starts.
        let id = q.enqueue(p.clone(), vec![b.clone()]).unwrap();
        assert_eq!(prepare_batch(2, "ffmpeg", q.get(id).unwrap(), 1, true).unwrap_err(), PrepareError::MergeNeedsTwoSegments);
        // Soft subtitle tracks are per-file choices and cannot be merged yet.
        let mut soft = b.clone();
        soft.id = q.alloc_input_id();
        soft.extras.subtitles = vec![srt.to_string_lossy().into_owned()];
        let id = q.enqueue(p.clone(), vec![a.clone(), soft]).unwrap();
        assert_eq!(prepare_batch(3, "ffmpeg", q.get(id).unwrap(), 1, true).unwrap_err(), PrepareError::MergeSoftSubtitlesUnsupported { file: "first.mp4".into() });
        // Per-segment frame-exact trim is allowed on any segment.
        let mut trimmed = a.clone();
        trimmed.id = q.alloc_input_id();
        trimmed.extras.trim = Some(FrameRange::from_times(0, 24, 0.0, 1.0).unwrap());
        let id = q.enqueue(p, vec![trimmed, b]).unwrap();
        assert!(prepare_batch(4, "ffmpeg", q.get(id).unwrap(), 1, true).is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn validate_task_inputs_matches_prepare_batch_and_localizes_details() {
        let dir = scratch("validate-parity");
        let a = dir.join("a.mp4");
        std::fs::write(&a, b"x").unwrap();
        let out = dir.join("out");
        let mut q = TaskQueue::new(1, 1);
        let mut p = params("h264-mp4", &out);
        p.remux_only = true;
        let mut extras = TaskExtras::default();
        extras.trim = FrameRange::new(0, 10);
        let input = TaskInput { id: q.alloc_input_id(), path: a.to_string_lossy().into_owned(), extras };
        let id = q.enqueue(p, vec![input.clone()]).unwrap();
        let task = q.get(id).unwrap().clone();
        let expected = prepare_batch(1, "ffmpeg", &task, 1, true).unwrap_err();
        assert_eq!(expected, PrepareError::TrimInRemux("a.mp4".into()));
        assert_eq!(validate_task_inputs(&task.params, &task.inputs), Err(expected.clone()));

        let mut burn = params("h264-mp4", &out);
        burn.remux_only = false;
        let mut e = TaskExtras::default();
        e.burn_in = true;
        let mut bi = input.clone();
        bi.id = q.alloc_input_id();
        bi.extras = e;
        let bid = q.enqueue(burn, vec![bi]).unwrap();
        let btask = q.get(bid).unwrap().clone();
        assert_eq!(validate_task_inputs(&btask.params, &btask.inputs), Err(PrepareError::BurnNeedsSingleSubtitle("a.mp4".into())));
        assert_eq!(prepare_batch(2, "ffmpeg", &btask, 1, true).unwrap_err(), PrepareError::BurnNeedsSingleSubtitle("a.mp4".into()));

        let mut soft = params("prores-mov", &out);
        soft.backend_key = "prores_cpu".into();
        let mut se = TaskExtras::default();
        se.subtitles = vec![dir.join("a.ass").to_string_lossy().into_owned()];
        let mut si = input.clone();
        si.id = q.alloc_input_id();
        si.extras = se;
        let sid = q.enqueue(soft, vec![si]).unwrap();
        let stask = q.get(sid).unwrap().clone();
        let sub_err = validate_task_inputs(&stask.params, &stask.inputs).unwrap_err();
        assert_eq!(prepare_batch(3, "ffmpeg", &stask, 1, true).unwrap_err(), sub_err);
        for lang in [crate::i18n::Lang::En, crate::i18n::Lang::Zh, crate::i18n::Lang::Ja] {
            let detail = prepare_error_detail(lang, &sub_err);
            assert!(!detail.contains('{'), "unfilled placeholder in {detail}");
            assert!(detail.contains("a.mp4") && detail.contains("a.ass"), "{detail}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}