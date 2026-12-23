//! Shared batch planning: effective file-name mode, P0-aware output extension
//! and separate-audio sidecar paths. Used by both `ConverterApp::begin_batch`
//! and the headless test session so both always plan identical destinations.

use crate::formats::{FileNameMode, OutputTemplate};
use crate::p0::{self, AudioFormat, OutputContent};
use crate::naming;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BatchPlan {
    pub file_name_mode: FileNameMode,
    pub finals: Vec<String>,
    pub sidecars: Vec<Option<String>>,
}

/// Plan final destinations and separate-audio sidecars for one batch.
pub fn plan_batch(
    sources: &[String],
    output_dir: &str,
    requested_mode: FileNameMode,
    template: &OutputTemplate,
    content: OutputContent,
    audio: AudioFormat,
) -> BatchPlan {
    plan_batch_named(sources, output_dir, requested_mode, "", template, content, audio)
}

/// Planning with the draft's optional custom main name. Ignored unless the
/// effective mode is `FileNameMode::Custom`.
pub fn plan_batch_named(
    sources: &[String],
    output_dir: &str,
    requested_mode: FileNameMode,
    custom_name: &str,
    template: &OutputTemplate,
    content: OutputContent,
    audio: AudioFormat,
) -> BatchPlan {
    let mode = naming::effective_file_name_mode(requested_mode, output_dir, sources);
    let ext = p0::output_extension(template, content, audio);
    let finals: Vec<String> = naming::plan_outputs_named(sources, output_dir, mode, ext, custom_name)
        .into_iter()
        .map(|(_, dst)| dst)
        .collect();
    let sidecars = finals
        .iter()
        .map(|f| (content == OutputContent::Separate).then(|| p0::sidecar_audio_path(f, audio)))
        .collect();
    BatchPlan { file_name_mode: mode, finals, sidecars }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formats::template_by_id;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU32, Ordering};

    static N: AtomicU32 = AtomicU32::new(0);

    fn scratch(tag: &str) -> PathBuf {
        let n = N.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!("anque-batch-plan-{}-{}-{}", std::process::id(), tag, n));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn template(id: &str) -> &'static OutputTemplate {
        template_by_id(id).unwrap()
    }

    #[test]
    fn same_folder_sources_force_random_suffix_and_keep_template_extension() {
        let dir = scratch("same");
        let source = dir.join("clip.mp4");
        fs::write(&source, b"x").unwrap();
        let sources = vec![source.to_string_lossy().into_owned()];
        let out = dir.to_string_lossy().into_owned();
        let plan = plan_batch(&sources, &out, FileNameMode::Original, template("h264-mp4"), OutputContent::FullVideo, AudioFormat::M4a);
        assert_eq!(plan.file_name_mode, FileNameMode::RandomSuffix);
        assert_eq!(plan.sidecars, vec![None]);
        let final_path = &plan.finals[0];
        assert!(final_path.to_lowercase().ends_with(".mp4"), "{final_path}");
        assert_eq!(Path::new(final_path).parent().unwrap(), dir.as_path());
        assert_ne!(Path::new(final_path), source.as_path(), "source must never be a destination");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn different_folder_keeps_original_and_numbers_collisions() {
        let root = scratch("diff");
        let a = root.join("src_a");
        let b = root.join("src_b");
        let out = root.join("out");
        fs::create_dir_all(&a).unwrap();
        fs::create_dir_all(&b).unwrap();
        fs::create_dir_all(&out).unwrap();
        let sa = a.join("ep.mp4");
        let sb = b.join("ep.mp4");
        fs::write(&sa, b"a").unwrap();
        fs::write(&sb, b"b").unwrap();
        let sources = vec![sa.to_string_lossy().into_owned(), sb.to_string_lossy().into_owned()];
        let plan = plan_batch(&sources, &out.to_string_lossy(), FileNameMode::Original, template("h264-mp4"), OutputContent::FullVideo, AudioFormat::M4a);
        assert_eq!(plan.file_name_mode, FileNameMode::Original);
        let names: Vec<String> = plan
            .finals
            .iter()
            .map(|f| Path::new(f).file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, vec!["ep.mp4".to_string(), "ep (2).mp4".to_string()]);
        assert_eq!(plan.sidecars, vec![None, None]);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn plan_is_deterministic_for_repeated_calls() {
        let root = scratch("deterministic");
        let a = root.join("src_a");
        let b = root.join("src_b");
        let out = root.join("out");
        fs::create_dir_all(&a).unwrap();
        fs::create_dir_all(&b).unwrap();
        fs::create_dir_all(&out).unwrap();
        let sa = a.join("movie.mkv");
        let sb = b.join("movie.mkv");
        fs::write(&sa, b"a").unwrap();
        fs::write(&sb, b"b").unwrap();
        let sources = vec![sa.to_string_lossy().into_owned(), sb.to_string_lossy().into_owned()];
        let out_text = out.to_string_lossy().into_owned();
        let first = plan_batch(&sources, &out_text, FileNameMode::Original, template("h264-mp4"), OutputContent::FullVideo, AudioFormat::M4a);
        let second = plan_batch(&sources, &out_text, FileNameMode::Original, template("h264-mp4"), OutputContent::FullVideo, AudioFormat::M4a);
        assert_eq!(first, second);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn audio_only_uses_audio_extension_and_no_sidecar() {
        let root = scratch("audio");
        let src = root.join("clip.mkv");
        let out = root.join("out");
        fs::create_dir_all(&out).unwrap();
        fs::write(&src, b"x").unwrap();
        let sources = vec![src.to_string_lossy().into_owned()];
        let plan = plan_batch(&sources, &out.to_string_lossy(), FileNameMode::Original, template("h264-mp4"), OutputContent::AudioOnly, AudioFormat::Flac);
        assert!(plan.finals[0].to_lowercase().ends_with(".flac"), "{:?}", plan.finals);
        assert_eq!(plan.sidecars, vec![None]);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn separate_appends_sidecar_next_to_video_final() {
        let root = scratch("separate");
        let src = root.join("clip.mkv");
        let out = root.join("out");
        fs::create_dir_all(&out).unwrap();
        fs::write(&src, b"x").unwrap();
        let sources = vec![src.to_string_lossy().into_owned()];
        let plan = plan_batch(&sources, &out.to_string_lossy(), FileNameMode::Original, template("h264-mp4"), OutputContent::Separate, AudioFormat::Flac);
        assert!(plan.finals[0].to_lowercase().ends_with(".mp4"), "{:?}", plan.finals);
        let sidecar = plan.sidecars[0].as_ref().expect("sidecar planned");
        assert_eq!(sidecar, &p0::sidecar_audio_path(&plan.finals[0], AudioFormat::Flac));
        assert!(sidecar.to_lowercase().ends_with("_audio.flac"), "{sidecar}");
        assert_eq!(Path::new(sidecar).parent().unwrap(), out.as_path());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn video_only_and_remux_keep_template_extension() {
        let root = scratch("extensions");
        let src = root.join("clip.mov");
        let out = root.join("out");
        fs::create_dir_all(&out).unwrap();
        fs::write(&src, b"x").unwrap();
        let sources = vec![src.to_string_lossy().into_owned()];
        let out_text = out.to_string_lossy().into_owned();
        let video_only = plan_batch(&sources, &out_text, FileNameMode::Original, template("hevc-mp4"), OutputContent::VideoOnly, AudioFormat::Flac);
        assert!(video_only.finals[0].to_lowercase().ends_with(".mp4"));
        assert_eq!(video_only.sidecars, vec![None]);
        let full = plan_batch(&sources, &out_text, FileNameMode::Original, template("h264-mkv"), OutputContent::FullVideo, AudioFormat::Flac);
        assert!(full.finals[0].to_lowercase().ends_with(".mkv"));
        assert_eq!(full.sidecars, vec![None]);
        let _ = fs::remove_dir_all(&root);
    }
}
