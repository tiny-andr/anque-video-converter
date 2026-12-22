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
use crate::task_model::Task;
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

/// Seal `task` into a worker job. `batch_id` is allocated by the caller so
/// event routing can ignore late messages from a previous run.
///
/// The snapshot is normalised once more here, never mutated: a remux task can
/// never carry loudness or a trim range into the encoder even if it was built
/// outside `TaskQueue::enqueue`.
pub fn prepare_batch(batch_id: u64, ffmpeg: &str, task: &Task, concurrency: usize) -> Result<PreparedBatch, PrepareError> {
    if task.inputs.is_empty() {
        return Err(PrepareError::Empty);
    }
    let params = task.params.clone().normalized();
    let sources: Vec<String> = task.inputs.iter().map(|i| i.path.clone()).collect();

    let missing: Vec<String> = sources.iter().filter(|p| !Path::new(p.as_str()).is_file()).cloned().collect();
    if !missing.is_empty() {
        return Err(PrepareError::MissingSources(missing));
    }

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
    if params.remux_only {
        if let Some((input, _)) = task.inputs.iter().zip(extras.iter()).find(|(_, e)| e.trim.is_some()) {
            return Err(PrepareError::TrimInRemux(file_name(&input.path)));
        }
    }
    if params.copies_video_stream() {
        if let Some((input, _)) = task.inputs.iter().zip(extras.iter()).find(|(_, e)| e.trim.is_some()) {
            return Err(PrepareError::TrimInVideoCopy(file_name(&input.path)));
        }
    }
    if params.output_content != OutputContent::AudioOnly {
        for (input, e) in task.inputs.iter().zip(extras.iter()) {
            if let Some(bad) = e.subtitles.iter().find(|s| !p0::subtitle_supported(s, params.template.container)) {
                return Err(PrepareError::SubtitleUnsupported {
                    file: file_name(&input.path),
                    subtitle: file_name(bad),
                    target: params.template.label().to_string(),
                });
            }
        }
    }

    let effective_mode = naming::effective_file_name_mode(params.file_name_mode, &output_dir, &sources);
    let file_name_mode_forced = effective_mode != params.file_name_mode;
    let plan = batch_plan::plan_batch(&sources, &output_dir, effective_mode, params.template, params.output_content, params.audio_format);
    let concurrency = concurrency.clamp(1, 16) as usize;
    let job = BatchJob {
        batch_id,
        ffmpeg: ffmpeg.to_string(),
        backend_key: encoder_key,
        template: params.template,
        quality: params.quality,
        prores_profile: params.prores_profile,
        resolution: params.resolution,
        file_name_mode: effective_mode,
        concurrency,
        output_dir,
        sources,
        finals: plan.finals,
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
        item_ids: task.inputs.iter().map(|i| i.id).collect(),
        job,
        file_name_mode_forced,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formats::{template_by_id, FileNameMode};
    use crate::p0::{AudioFormat, FrameRange, OutputContent};
    use crate::task_model::{TaskInput, TaskParams, TaskQueue};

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
            prores_profile: crate::formats::ProResProfile::DEFAULT,
            resolution: crate::formats::Resolution::Source,
            file_name_mode: FileNameMode::RandomSuffix,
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
        let prepared = prepare_batch(7, "ffmpeg", &task, 99).unwrap();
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
        assert_eq!(prepare_batch(1, "ffmpeg", &task, 1).unwrap_err(), PrepareError::MissingSources(vec![gone]));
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
        assert!(matches!(prepare_batch(1, "ffmpeg", &task, 1), Err(PrepareError::EncoderUnavailable { .. })));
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
        let prepared = prepare_batch(1, "ffmpeg", &task, 1).unwrap();
        assert_eq!(prepared.job.output_content, OutputContent::AudioOnly);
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
        assert!(matches!(prepare_batch(2, "ffmpeg", task, 1), Err(PrepareError::TrimInRemux(_))));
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
        let prepared = prepare_batch(1, "ffmpeg", &task, 1).unwrap();
        assert!(prepared.file_name_mode_forced);
        assert_eq!(prepared.job.file_name_mode, FileNameMode::RandomSuffix);
        assert_ne!(Path::new(&prepared.job.finals[0]), Path::new(&a));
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
        let prepared = prepare_batch(1, "ffmpeg", &task, 1).unwrap();
        assert!(prepared.job.copy_video_stream);
        assert_eq!(prepared.job.audio_format, AudioFormat::Mp3);
        assert_eq!(prepared.job.output_content, OutputContent::Separate);
        assert_eq!(prepared.job.backend_key, first_backend_for(prepared.job.template.video).key);

        // Turning the switch off restores the original encoder validation.
        p.copy_video_stream = false;
        let task = temp_task(p, &[a.to_string_lossy().into()]);
        assert!(matches!(prepare_batch(2, "ffmpeg", &task, 1), Err(PrepareError::EncoderUnavailable { .. })));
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
            prepare_batch(1, "ffmpeg", q.get(id).unwrap(), 1).unwrap_err(),
            PrepareError::TrimInVideoCopy("clip.mp4".into())
        );
        let inputs = q.get(id).unwrap().inputs.clone();
        let mut encode = params("h264-mp4", &out);
        encode.output_content = OutputContent::Separate;
        encode.copy_video_stream = false;
        assert!(q.update_snapshot(id, encode, inputs));
        let prepared = prepare_batch(2, "ffmpeg", q.get(id).unwrap(), 1).unwrap();
        assert!(!prepared.job.copy_video_stream, "disabled switch takes the frame-exact encoding path");
        std::fs::remove_dir_all(&dir).ok();
    }
}