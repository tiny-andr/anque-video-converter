//! Pure acceptance tests for multi-format output: registry order and defaults,
//! codec/container/audio validity, per-template naming, FFmpeg commands, the
//! ProRes profile model, backend discovery and settings migration. No encodes.

use std::fs;
use std::sync::atomic::{AtomicU32, Ordering};

use anque_video_converter::ffmpeg::{audio_command_for, finalize_command_for, video_run_command_for};
use anque_video_converter::formats::*;
use anque_video_converter::naming::{
    next_free_output_path_for, original_output_name_with_ext, original_name_blocked, plan_outputs_for,
    suffixed_output_name_with_ext, PART_SUFFIX,
};
use anque_video_converter::p0::AudioFormat;
use anque_video_converter::settings::SavedState;

static N: AtomicU32 = AtomicU32::new(0);

fn scratch(tag: &str) -> std::path::PathBuf {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("anque-formats-core-{}-{tag}-{n}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn strs(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

fn pos(cmd: &[String], flag: &str) -> usize {
    cmd.iter().position(|a| a == flag).unwrap_or_else(|| panic!("missing {flag}: {cmd:?}"))
}

#[test]
fn h264_mp4_aac_is_the_product_default() {
    let t = default_template();
    assert_eq!(t.id, "h264-mp4");
    assert_eq!(t.video, VideoCodec::H264);
    assert_eq!(t.container, Container::Mp4);
    assert_eq!(t.audio, AudioCodec::Aac);
    assert_eq!(t.label(), "H.264 MP4");
    // A fresh launch is always the new-task default: H.264 MP4 with default
    // recipe values. Legacy recipe keys are ignored entirely.
    let fresh = SavedState::from_map(&serde_json::Map::new());
    assert_eq!(fresh.concurrency, 1);
    assert_eq!(fresh.language, None);
    assert_eq!(fresh.theme, None);
    assert_eq!(default_template().id, "h264-mp4");
    assert_eq!(Quality::DEFAULT, Quality::Medium);
    assert_eq!(Resolution::DEFAULT, Resolution::Source);
    assert_eq!(FileNameMode::DEFAULT, FileNameMode::Original);
    assert_eq!(ProResProfile::DEFAULT, ProResProfile::Hq);
    assert_eq!(AudioFormat::DEFAULT, AudioFormat::Mp3, "fresh audio extraction defaults to MP3");
    for legacy in [
        serde_json::json!({"output_template": "av1-webm", "prores_profile": "4444_xq"}),
        serde_json::json!({"output_template": "h264-mp4", "quality": "high"}),
        serde_json::json!({"output_template": "vvc-mp4", "resolution": "1080p", "file_name_mode": "random_suffix"}),
        serde_json::json!({"output_content": "audio_only", "audio_format": "flac", "loudness": true}),
    ] {
        let map = legacy.as_object().unwrap().clone();
        let restored = SavedState::from_map(&map);
        assert_eq!(restored.concurrency, 1);
        assert_eq!(restored.language, None);
        assert_eq!(restored.theme, None);
        assert_eq!(default_template().id, "h264-mp4");
    }
}

#[test]
fn codec_and_template_order_follow_the_product_decision() {
    let codecs: Vec<&str> = VideoCodec::ALL.iter().map(|c| c.heading()).collect();
    assert_eq!(codecs, vec!["H.264 / AVC", "H.265 / HEVC", "AV1", "VP9", "Apple ProRes"]);
    let ids: Vec<&str> = OUTPUT_TEMPLATES.iter().map(|t| t.id).collect();
    assert_eq!(
        ids,
        vec!["h264-mp4", "h264-mkv", "hevc-mp4", "hevc-mkv", "av1-mp4", "av1-mkv", "av1-webm", "vp9-webm", "vp9-mkv", "prores-mov"]
    );
    // The menu draws OUTPUT_TEMPLATES grouped in VideoCodec::ALL order; make
    // sure registry order and heading order agree.
    let mut last = 0usize;
    let mut seen = Vec::new();
    for t in OUTPUT_TEMPLATES {
        let idx = VideoCodec::ALL.iter().position(|c| *c == t.video).unwrap();
        assert!(idx >= last, "templates are not grouped in display order");
        if idx != last || seen.last().copied() != Some(t.video) {
            if seen.last().copied() != Some(t.video) {
                seen.push(t.video);
            }
            last = idx;
        }
    }
    assert_eq!(seen, VideoCodec::ALL.to_vec());
    // H.266/VVC is deliberately not a codec value at all.
    assert_eq!(VideoCodec::ALL.len(), 5);
    assert_eq!(template_by_id("vvc-mp4"), None);
    assert_eq!(template_by_id("h264-webm"), None);
}

#[test]
fn only_the_four_user_chosen_templates_are_recommended_and_labels_are_plain_pairs() {
    let recommended: Vec<&str> = OUTPUT_TEMPLATES.iter().filter(|t| t.recommended).map(|t| t.id).collect();
    assert_eq!(recommended, vec!["h264-mp4", "hevc-mp4", "av1-mp4", "vp9-mkv"]);
    for t in OUTPUT_TEMPLATES {
        let label = t.label();
        assert_eq!(label, format!("{} {}", t.video.display(), t.container.display()));
        assert!(!label.contains('→') && !label.contains("->"), "template labels are pairs, not conversion arrows: {label}");
        // Audio is fixed by each template and deliberately absent from the label.
        for hidden in ["AAC", "Opus", "PCM", "kbps"] {
            assert!(!label.contains(hidden), "{label} leaks fixed audio detail");
        }
    }
    assert_eq!(template_by_id("vp9-mkv").unwrap().label(), "VP9 MKV");
    assert_eq!(template_by_id("prores-mov").unwrap().label(), "ProRes MOV");
}

#[test]
fn every_builtin_template_is_valid_and_webm_can_never_carry_aac() {
    for t in OUTPUT_TEMPLATES {
        assert!(t.is_valid(), "{} is not a valid combination", t.id);
        assert_eq!(t.extension(), t.container.extension());
        assert!(t.extension().starts_with('.'));
        assert_eq!(template_by_id(t.id), Some(t));
    }
    for container in [Container::Mp4, Container::Mkv, Container::WebM, Container::Mov] {
        assert!(!container.allows_audio(AudioCodec::Aac) || container != Container::WebM);
    }
    // WebM: only AV1/VP9 video and Opus audio here. AAC is rejected outright.
    assert!(!combination_is_valid(VideoCodec::Av1, Container::WebM, AudioCodec::Aac));
    assert!(!combination_is_valid(VideoCodec::H264, Container::WebM, AudioCodec::Opus));
    assert!(combination_is_valid(VideoCodec::Av1, Container::WebM, AudioCodec::Opus));
    assert!(combination_is_valid(VideoCodec::Vp9, Container::WebM, AudioCodec::Opus));
    for t in templates_for(VideoCodec::Vp9) {
        assert_eq!(t.audio, AudioCodec::Opus);
    }
    assert_eq!(templates_for(VideoCodec::Av1).find(|t| t.container == Container::Mp4).unwrap().audio, AudioCodec::Aac);
    assert_eq!(templates_for(VideoCodec::Av1).find(|t| t.container == Container::Mkv).unwrap().audio, AudioCodec::Aac);
    assert_eq!(template_for(VideoCodec::Av1, Container::WebM).unwrap().audio, AudioCodec::Opus);
    // H.264/H.265 only MP4/MKV; ProRes only MOV with PCM.
    for video in [VideoCodec::H264, VideoCodec::Hevc] {
        let containers: Vec<Container> = templates_for(video).map(|t| t.container).collect();
        assert_eq!(containers, vec![Container::Mp4, Container::Mkv]);
        assert!(templates_for(video).all(|t| t.audio == AudioCodec::Aac));
    }
    assert!(!combination_is_valid(VideoCodec::ProRes, Container::Mp4, AudioCodec::Aac));
    assert!(!combination_is_valid(VideoCodec::ProRes, Container::Mov, AudioCodec::Aac));
    assert!(combination_is_valid(VideoCodec::ProRes, Container::Mov, AudioCodec::PcmS24le));
    let prores: Vec<&str> = templates_for(VideoCodec::ProRes).map(|t| t.id).collect();
    assert_eq!(prores, vec!["prores-mov"]);
}

#[test]
fn container_extensions_muxers_and_faststart_rules() {
    let rows = [
        (Container::Mp4, ".mp4", "mp4", true),
        (Container::Mkv, ".mkv", "matroska", false),
        (Container::WebM, ".webm", "webm", false),
        (Container::Mov, ".mov", "mov", true),
    ];
    for (c, ext, muxer, fast) in rows {
        assert_eq!(c.extension(), ext);
        assert_eq!(c.muxer(), muxer);
        assert_eq!(c.faststart(), fast);
    }
    assert_eq!(AudioCodec::Aac.work_extension(), "m4a");
    assert_eq!(AudioCodec::Opus.work_extension(), "ogg");
    assert_eq!(AudioCodec::PcmS24le.work_extension(), "wav");
    assert_eq!(AudioCodec::Opus.encoder(), "libopus");
    assert_eq!(AudioCodec::PcmS24le.encoder(), "pcm_s24le");
    assert_eq!(AudioCodec::PcmS24le.bitrate_kbps(Quality::High), None);
    assert_eq!(AudioCodec::Opus.bitrate_kbps(Quality::Low), Some("96"));
}

#[test]
fn audio_pass_arguments_follow_the_template_audio_codec() {
    for (q, rate) in [(Quality::High, "192k"), (Quality::Medium, "128k"), (Quality::Low, "96k")] {
        assert_eq!(audio_encode_args_for(AudioCodec::Aac, q), strs(&["-vn", "-c:a", "aac", "-b:a", rate]));
        assert_eq!(audio_encode_args_for(AudioCodec::Opus, q), strs(&["-vn", "-c:a", "libopus", "-b:a", rate]));
    }
    assert_eq!(audio_encode_args_for(AudioCodec::PcmS24le, Quality::High), strs(&["-vn", "-c:a", "pcm_s24le"]));

    let aac = audio_command_for("ffmpeg.exe", r"C:\in\ep.mov", AudioCodec::Aac, Quality::High, r"E:\work\audio.m4a");
    assert_eq!(aac[pos(&aac, "-f") + 1], "mp4");
    assert_eq!(aac.last().unwrap(), r"E:\work\audio.m4a");
    let opus = audio_command_for("ffmpeg.exe", r"C:\in\ep.mov", AudioCodec::Opus, Quality::Medium, r"E:\work\audio.ogg");
    assert_eq!(opus[pos(&opus, "-f") + 1], "ogg");
    assert!(opus.windows(2).any(|w| w[0] == "-c:a" && w[1] == "libopus"));
    assert!(opus.windows(2).any(|w| w[0] == "-b:a" && w[1] == "128k"));
    assert_eq!(opus.iter().filter(|a| *a == "-c:a").count(), 1);
    assert_eq!(opus.last().unwrap(), r"E:\work\audio.ogg");
    let pcm = audio_command_for("ffmpeg.exe", r"C:\in\ep.mov", AudioCodec::PcmS24le, Quality::Low, r"E:\work\audio.wav");
    assert_eq!(pcm[pos(&pcm, "-f") + 1], "wav");
    assert!(!pcm.contains(&"-b:a".to_string()), "PCM has no bitrate knob: {pcm:?}");
    assert!(pcm.windows(2).any(|w| w[0] == "-c:a" && w[1] == "pcm_s24le"));
    assert_eq!(pcm.last().unwrap(), r"E:\work\audio.wav");
    assert!(pos(&pcm, "-vn") > pos(&pcm, "-i"));
}

#[test]
fn final_assembly_muxes_into_the_template_container() {
    // MP4 keeps the exact original faststart order.
    let mp4 = finalize_command_for("ffmpeg.exe", r"E:\work\v.ffconcat", Some(r"E:\work\audio.m4a"), r"E:\out\ep.mp4.part", Container::Mp4);
    let c = pos(&mp4, "-c");
    assert_eq!(&mp4[c..], strs(&["-c", "copy", "-movflags", "+faststart", "-f", "mp4", r"E:\out\ep.mp4.part"]).as_slice());

    let mov = finalize_command_for("ffmpeg.exe", r"E:\work\v.ffconcat", Some(r"E:\work\audio.wav"), r"E:\out\ep.mov.part", Container::Mov);
    assert!(mov.windows(2).any(|w| w[0] == "-movflags" && w[1] == "+faststart"));
    assert!(mov.windows(2).any(|w| w[0] == "-f" && w[1] == "mov"));
    assert!(mov.windows(2).any(|w| w[0] == "-map" && w[1] == "1:a:0"));
    assert!(mov.windows(2).any(|w| w[0] == "-c" && w[1] == "copy"), "audio is never re-encoded at assembly");
    assert_eq!(mov.last().unwrap(), r"E:\out\ep.mov.part");

    for (container, muxer, audio) in [
        (Container::Mkv, "matroska", r"E:\work\audio.m4a"),
        (Container::WebM, "webm", r"E:\work\audio.ogg"),
        (Container::Mkv, "matroska", r"E:\work\audio.ogg"),
    ] {
        let cmd = finalize_command_for("ffmpeg.exe", r"E:\work\v.ffconcat", Some(audio), r"E:\out\ep.part", container);
        assert!(!cmd.contains(&"-movflags".to_string()), "{container:?} must not receive MP4-only flags: {cmd:?}");
        assert!(!cmd.iter().any(|a| a == "+faststart"));
        assert!(cmd.windows(2).any(|w| w[0] == "-f" && w[1] == muxer));
        assert!(cmd.windows(2).any(|w| w[0] == "-c" && w[1] == "copy"));
        assert_eq!(cmd.last().unwrap(), r"E:\out\ep.part");
    }
    // A silent source maps video only, for every container.
    let silent = finalize_command_for("ffmpeg.exe", r"E:\work\v.ffconcat", None, r"E:\out\silent.webm.part", Container::WebM);
    assert_eq!(silent.iter().filter(|a| *a == "-i").count(), 1);
    assert!(!silent.windows(2).any(|w| w[0] == "-map" && w[1] == "1:a:0"));
    assert!(silent.windows(2).any(|w| w[0] == "-f" && w[1] == "webm"));
}

#[test]
fn intermediate_segments_keep_av1_on_mp4_and_use_matroska_for_vp9_and_prores() {
    let args = strs(&["-c:v", "whatever", "-g", "240"]);
    for (video, muxer, ext) in [
        (VideoCodec::Av1, "mp4", ".mp4"),
        (VideoCodec::H264, "mp4", ".mp4"),
        (VideoCodec::Hevc, "mp4", ".mp4"),
        (VideoCodec::Vp9, "matroska", ".mkv"),
        (VideoCodec::ProRes, "matroska", ".mkv"),
    ] {
        assert_eq!(video.segment_format(), (muxer, ext));
        let cmd = video_run_command_for("ffmpeg.exe", "in.mkv", &args, None, r"E:\work\run_000", r"E:\work\run_000\list.csv", video);
        assert!(cmd.windows(2).any(|w| w[0] == "-segment_format" && w[1] == muxer), "{video:?}");
        assert_eq!(cmd.last().unwrap(), &format!(r"E:\work\run_000\seg_%05d{ext}"));
        assert!(!cmd.iter().any(|a| a.contains("faststart")));
        assert!(!cmd.iter().any(|a| a == "-c:a"));
    }
}

#[test]
fn naming_uses_the_template_extension_for_both_modes() {
    let tmp = scratch("names");
    let out = tmp.to_string_lossy().into_owned();
    let src = r"D:\in\旅行.final.mkv".to_string();
    for template in OUTPUT_TEMPLATES {
        let ext = template.extension();
        assert_eq!(original_output_name_with_ext(&src, ext), format!("旅行.final{ext}"));
        assert!(suffixed_output_name_with_ext(&src, "qmix", ext).ends_with(&format!("-qmix{ext}")));
        let plan = plan_outputs_for(&[src.clone()], &out, FileNameMode::Original, ext);
        let dst = std::path::Path::new(&plan[0].1);
        assert_eq!(dst.extension().unwrap().to_str().unwrap(), &ext[1..]);
        assert_eq!(dst.file_name().unwrap().to_string_lossy(), format!("旅行.final{ext}"));
        let random = plan_outputs_for(&[src.clone()], &out, FileNameMode::RandomSuffix, ext);
        let name = std::path::Path::new(&random[0].1).file_name().unwrap().to_string_lossy().into_owned();
        assert!(name.starts_with("旅行.final-") && name.ends_with(ext), "{name}");
        let suffix = &name["旅行.final-".len()..name.len() - ext.len()];
        assert_eq!(suffix.len(), 4);
        assert!(suffix.bytes().all(|b| b.is_ascii_lowercase()));
        assert!(!std::path::Path::new(&random[0].1).exists());
    }
    // Existing finished file with the target extension is numbered, not overwritten.
    fs::write(std::path::Path::new(&out).join("ep.webm"), b"existing").unwrap();
    let src = r"C:\in\ep.mp4".to_string();
    let plan = plan_outputs_for(&[src.clone()], &out, FileNameMode::Original, ".webm");
    assert!(plan[0].1.ends_with(r"ep (2).webm"), "{}", plan[0].1);
    let (next, work) = next_free_output_path_for(std::path::Path::new(&out), "ep.webm", &src, FileNameMode::Original, ".webm");
    assert_eq!(next.file_name().unwrap().to_string_lossy(), "ep (2).webm");
    // If that numbered name is also taken, the next free number is chosen.
    fs::write(std::path::Path::new(&out).join("ep (2).webm"), b"existing").unwrap();
    let (next, work2) = next_free_output_path_for(std::path::Path::new(&out), "ep.webm", &src, FileNameMode::Original, ".webm");
    assert_eq!(next.file_name().unwrap().to_string_lossy(), "ep (3).webm");
    assert!(work.to_string_lossy().ends_with(PART_SUFFIX));
    assert!(work2.to_string_lossy().ends_with(PART_SUFFIX));
    for _ in 0..30 {
        let (candidate, work) = next_free_output_path_for(std::path::Path::new(&out), "ep-abcd.webm", &src, FileNameMode::RandomSuffix, ".webm");
        let name = candidate.file_name().unwrap().to_string_lossy().into_owned();
        assert!(name.starts_with("ep-") && name.ends_with(".webm") && name.len() == 12, "{name}");
        assert!(!candidate.exists());
        assert!(work.to_string_lossy().ends_with(PART_SUFFIX));
    }
    // Same-folder rule is unchanged: original names are blocked regardless of extension.
    assert!(!original_name_blocked(&out, &[src.clone()]));
    let source_inside_output = std::path::Path::new(&out).join("ep.webm").to_string_lossy().into_owned();
    assert!(original_name_blocked(&out, &[source_inside_output]));
    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn prores_profiles_are_real_named_profiles_not_lossy_tiers() {
    let labels: Vec<&str> = ProResProfile::ALL.iter().map(|p| p.display()).collect();
    assert_eq!(labels, vec!["Proxy", "LT", "422", "422 HQ", "4444", "4444 XQ"]);
    assert_eq!(ProResProfile::DEFAULT, ProResProfile::Hq);
    let ffmpeg: Vec<&str> = ProResProfile::ALL.iter().map(|p| p.ffmpeg_profile()).collect();
    assert_eq!(ffmpeg, vec!["proxy", "lt", "standard", "hq", "4444", "4444xq"]);
    let keys: Vec<&str> = ProResProfile::ALL.iter().map(|p| p.key()).collect();
    assert_eq!(keys, vec!["proxy", "lt", "422", "422_hq", "4444", "4444_xq"]);
    for p in ProResProfile::ALL {
        assert_eq!(ProResProfile::from_key(p.key()), Some(p));
        let args = build_video_args_for("prores_cpu", Quality::High, p, Resolution::Source);
        assert_eq!(args, build_video_args_for("prores_cpu", Quality::Low, p, Resolution::Source));
        assert_eq!(&args[..2], strs(&["-c:v", "prores_ks"]).as_slice());
        assert!(args.windows(2).any(|w| w[0] == "-profile:v" && w[1] == p.ffmpeg_profile()));
        assert!(args.windows(2).any(|w| w[0] == "-pix_fmt" && w[1] == p.pixel_format()));
        assert!(args.windows(2).any(|w| w[0] == "-vendor" && w[1] == "apl0"));
        assert_eq!(&args[args.len() - 2..], strs(&["-g", "240"]).as_slice());
        assert!(!args.iter().any(|a| ["-crf", "-cq", "-qp_i", "-global_quality", "-c:a", "-b:a"].contains(&a.as_str())));
    }
    assert_eq!(knob_summary_for("prores_cpu", Quality::Medium, ProResProfile::Hq), "10-bit 4:2:2");
    assert_eq!(knob_summary_for("prores_cpu", Quality::Medium, ProResProfile::Four4444Xq), "12-bit 4:4:4");
}

#[test]
fn backends_are_grouped_by_codec_in_preference_order() {
    let keys = |c: VideoCodec| backends_for(c).map(|b| b.key).collect::<Vec<_>>();
    assert_eq!(keys(VideoCodec::H264), vec!["h264_nvidia", "h264_amd", "h264_intel", "h264_cpu"]);
    assert_eq!(keys(VideoCodec::Hevc), vec!["hevc_nvidia", "hevc_amd", "hevc_intel", "hevc_cpu"]);
    assert_eq!(keys(VideoCodec::Av1), vec!["nvidia", "amd", "intel", "cpu", "cpu_aom"]);
    assert_eq!(keys(VideoCodec::Vp9), vec!["vp9_cpu"]);
    assert_eq!(keys(VideoCodec::ProRes), vec!["prores_cpu"]);
    assert_eq!(ALL_BACKENDS.len(), 15);
    assert_eq!(ENCODER_BACKENDS.len(), 5, "legacy AV1 table stays intact");
    assert_eq!(first_backend_for(VideoCodec::H264).codec, "h264_nvenc");
    for codec in VideoCodec::ALL {
        for b in backends_for(codec) {
            assert_eq!(b.video, codec);
            assert_eq!(backend_by_key(b.key).unwrap().key, b.key);
            if codec == VideoCodec::ProRes {
                assert!(!b.hardware);
                continue;
            }
            let tiers: Vec<&[&str]> = Quality::ALL.iter().map(|q| quality_args(b, *q)).collect();
            assert!(tiers.iter().all(|t| !t.is_empty()), "{} has empty tier args", b.key);
            assert!(tiers.iter().all(|t| t.len() == tiers[0].len()), "{} tier lengths differ", b.key);
            // Only numeric quality knobs move, and High is always the lower quantizer.
            let mut diffs = 0;
            for i in 0..tiers[0].len() {
                let vals: Vec<i32> = tiers.iter().map(|t| t[i].parse::<i32>().unwrap_or(0)).collect();
                if tiers.iter().any(|t| t[i] != tiers[1][i]) {
                    diffs += 1;
                    assert!(vals[0] < vals[1] && vals[1] < vals[2], "{} tier order at index {i}: {vals:?}", b.key);
                    assert!(tiers.iter().all(|t| !t[i].parse::<i32>().is_err()));
                }
            }
            assert!(diffs > 0, "{} quality knob never moves", b.key);
            let args = build_video_args_for(b.key, Quality::Medium, ProResProfile::DEFAULT, Resolution::Source);
            assert_eq!(args[0], "-c:v");
            assert_eq!(args[1], b.codec);
            assert_eq!(&args[args.len() - 2..], strs(&["-g", "240"]).as_slice());
            assert!(!args.iter().any(|a| a == "-c:a" || a == "-b:a" || a == "-movflags" || a == "+faststart"));
            // The sidebar shows only the tier's changing quality target. Fixed
            // effort/mode flags stay in the real command/log, not repeated in
            // every row where they would just add jargon.
            let value = |flag: &str| args.windows(2).find(|w| w[0] == flag).map(|w| w[1].as_str()).expect("quality knob argument");
            let expected = match b.family {
                EncoderFamily::Nvenc => format!("CQ {}", value("-cq")),
                EncoderFamily::Amf => format!("QP {}", value("-qp_i")),
                EncoderFamily::Qsv => format!("Global {}", value("-global_quality")),
                EncoderFamily::X264 | EncoderFamily::X265 | EncoderFamily::Vp9 | EncoderFamily::SvtAv1 | EncoderFamily::Aom => format!("CRF {}", value("-crf")),
                EncoderFamily::ProRes => unreachable!("ProRes handled above"),
            };
            let summary = knob_summary_for(b.key, Quality::Medium, ProResProfile::DEFAULT);
            assert_eq!(summary, expected, "{} summary must contain only the changing value", b.key);
            for noise in ["veryslow", "veryfast", "lookahead", "preset", "Preset", "VBR", "CQP", "cpu-used", "P7", "·"] {
                assert!(!summary.contains(noise), "{} summary leaks fixed encoder detail {noise:?}: {summary}", b.key);
            }
        }
    }
    assert_eq!(knob_summary_for("h264_nvidia", Quality::Medium, ProResProfile::DEFAULT), "CQ 28");
    // The one pace hint requested for the encoder list: only software x264.
    let notes: Vec<(&str, &str)> = ALL_BACKENDS.iter().filter_map(|b| b.speed_note().map(|n| (b.key, n))).collect();
    assert_eq!(notes, vec![("h264_cpu", "encoder_note_low_speed")]);
    // The hint is localized rather than a hard-coded English phrase.
    assert_eq!(anque_video_converter::i18n::tr(anque_video_converter::i18n::Lang::Zh, notes[0].1), "较慢");
    assert_eq!(anque_video_converter::i18n::tr(anque_video_converter::i18n::Lang::Ja, notes[0].1), "低速");
    assert_eq!(anque_video_converter::i18n::tr(anque_video_converter::i18n::Lang::En, notes[0].1), "low speed");
    assert_eq!(knob_summary_for("h264_cpu", Quality::Medium, ProResProfile::DEFAULT), "CRF 23");
    assert_eq!(knob_summary_for("hevc_cpu", Quality::High, ProResProfile::DEFAULT), "CRF 22");
    assert_eq!(knob_summary_for("vp9_cpu", Quality::Low, ProResProfile::DEFAULT), "CRF 38");
    assert_eq!(knob_summary_for("h264_amd", Quality::Medium, ProResProfile::DEFAULT), "QP 28");
}

#[test]
fn staged_common_args_keep_the_original_av1_mp4_tail_and_drop_mp4_only_flags_elsewhere() {
    let av1 = template_by_id("av1-mp4").unwrap();
    for q in Quality::ALL {
        assert_eq!(staged_common_args(av1, q), common_tail(q));
    }
    let av1_mkv = template_by_id("av1-mkv").unwrap();
    let mkv = staged_common_args(av1_mkv, Quality::High);
    assert_eq!(mkv, strs(&["-g", "240", "-c:a", "aac", "-b:a", "192k"]));
    let webm = staged_common_args(template_by_id("vp9-webm").unwrap(), Quality::Medium);
    assert_eq!(webm, strs(&["-g", "240", "-c:a", "libopus", "-b:a", "128k"]));
    let prores = staged_common_args(template_by_id("prores-mov").unwrap(), Quality::Low);
    assert_eq!(prores, strs(&["-g", "240", "-movflags", "+faststart", "-c:a", "pcm_s24le"]));
    for t in OUTPUT_TEMPLATES {
        let args = staged_common_args(t, Quality::Medium);
        if matches!(t.container, Container::Mkv | Container::WebM) {
            assert!(!args.iter().any(|a| a == "-movflags" || a == "+faststart"), "{}: {args:?}", t.id);
        }
    }
}

/// QSV's numeric presets are inverted relative to NVENC: 7 means veryfast and
/// 1 means veryslow. The old H.264/HEVC tables asked for 7, which made the
/// untouched hardware default visibly smear 1080p HDR content. Keep every
/// Intel video tier on the quality-biased preset and keep lookahead bounded.
#[test]
fn intel_qsv_tiers_use_veryslow_and_bounded_lookahead() {
    for (key, tiers) in [
        ("h264_intel", [(Quality::Low, "28"), (Quality::Medium, "22"), (Quality::High, "18")]),
        ("hevc_intel", [(Quality::Low, "28"), (Quality::Medium, "24"), (Quality::High, "20")]),
    ] {
        for (quality, gq) in tiers {
            let args = build_video_args_for(key, quality, ProResProfile::DEFAULT, Resolution::Source);
            let pair = |flag: &str, value: &str| args.windows(2).any(|w| w[0] == flag && w[1] == value);
            assert!(pair("-preset", "1"), "{key} {quality:?} must use QSV veryslow: {args:?}");
            assert!(!pair("-preset", "7"), "{key} {quality:?} must never ask QSV for veryfast: {args:?}");
            assert!(pair("-global_quality", gq), "{key} {quality:?} expected measured GQ {gq}: {args:?}");
            assert!(pair("-look_ahead", "1") && pair("-look_ahead_depth", "10"), "{key} {quality:?} lacks bounded lookahead: {args:?}");
            // Every tier shares the same preset and lookahead, so the sidebar
            // shows only the Global value that actually differs. FFmpeg's
            // internal preset name ("veryslow") and the repeated effort copy
            // must not leak into the user-facing summary.
            let summary = knob_summary_for(key, quality, ProResProfile::DEFAULT);
            assert_eq!(summary, format!("Global {gq}"), "{key} {quality:?}");
            for noise in ["veryslow", "veryfast", "lookahead", "精细压缩", "Thorough"] {
                assert!(!summary.to_lowercase().contains(&noise.to_lowercase()), "{key} {quality:?}: summary must contain only the changing value, got {summary}");
            }
        }
    }
    // The legacy AV1 table had the same inverted preset, corrected to
    // veryslow without adding untested lookahead arguments to that path.
    let av1 = build_video_args_for("intel", Quality::Medium, ProResProfile::DEFAULT, Resolution::Source);
    assert!(av1.windows(2).any(|w| w[0] == "-preset" && w[1] == "1"), "{av1:?}");
    assert!(!av1.iter().any(|a| a == "-look_ahead"), "{av1:?}");
}

/// Regression guard for the libx265 CPU frame-loss bug: every quality tier
/// of the software HEVC backend must disable B-frames while keeping the
/// existing GOP length. Without this, the segment muxer lost ~3 frames per cut.
#[test]
fn libx265_cpu_tiers_disable_b_frames_for_lossless_segmentation() {
    for q in Quality::ALL {
        let args = build_video_args_for("hevc_cpu", q, ProResProfile::DEFAULT, Resolution::Source);
        assert_eq!(&args[args.len() - 2..], strs(&["-g", "240"]).as_slice());
        let p = args.iter().position(|a| a == "-x265-params").expect("x265 params present");
        assert_eq!(args[p + 1], "bframes=0");
        assert_eq!(args.iter().filter(|a| *a == "-x265-params").count(), 1);
    }
    // Hardware HEVC encoders are unaffected and must not inherit CPU-only args.
    for key in ["hevc_intel", "hevc_nvidia", "hevc_amd"] {
        let args = build_video_args_for(key, Quality::Medium, ProResProfile::DEFAULT, Resolution::Source);
        assert!(!args.iter().any(|a| a == "-x265-params"), "{key} must not carry libx265 params");
    }
}
/// The reversed QSV preset was copied into every Intel table (AV1, H.264,
/// HEVC) and into target-size mode, because each codec carried its own preset
/// literal and summary. All QSV paths now inherit the named semantic constant
/// and the summary is read back from the emitted args. This guards every QSV
/// codec and both rate-control modes, not only the two H.264/HEVC quality rows.
#[test]
fn every_qsv_path_uses_the_quality_biased_preset_and_summarizes_what_it_sends() {
    use anque_video_converter::target_size::target_video_args;

    assert_eq!(QSV_PRESET_VERYSLOW, "1", "bundled FFmpeg numbers QSV presets backwards: 1 is veryslow");
    let qsv: Vec<&Backend> = ALL_BACKENDS.iter().filter(|b| b.family == EncoderFamily::Qsv).collect();
    assert_eq!(
        qsv.iter().map(|b| b.key).collect::<Vec<_>>(),
        vec!["intel", "h264_intel", "hevc_intel"],
        "AV1, H.264 and HEVC each have an Intel QSV backend"
    );
    assert!(ALL_BACKENDS.iter().filter(|b| b.short == "QSV").all(|b| b.family == EncoderFamily::Qsv));
    for backend in qsv {
        assert!(backend.hardware);
        let mut previous_gq: Option<f64> = None;
        // Quality::ALL is High, Medium, Low; quantization rises as quality falls.
        for quality in Quality::ALL {
            let args = build_video_args_for(backend.key, quality, ProResProfile::DEFAULT, Resolution::Source);
            let value = |flag: &str| args.windows(2).find(|w| w[0] == flag).map(|w| w[1].as_str());
            assert_eq!(value("-preset"), Some(QSV_PRESET_VERYSLOW), "{} {quality:?} must ask QSV for veryslow: {args:?}", backend.key);
            assert_ne!(value("-preset"), Some("7"), "{} {quality:?} must never ask QSV for veryfast: {args:?}", backend.key);
            let gq: f64 = value("-global_quality").and_then(|v| v.parse().ok()).expect("QSV tier has numeric global_quality");
            if let Some(previous) = previous_gq {
                assert!(gq > previous, "{} {quality:?}: lower quality must use a higher quantizer: {args:?}", backend.key);
            }
            previous_gq = Some(gq);
            let summary = knob_summary_for(backend.key, quality, ProResProfile::DEFAULT);
            assert_eq!(summary, format!("Global {}", value("-global_quality").unwrap()), "{} summary drifted from args: {summary}", backend.key);
            for noise in ["veryslow", "veryfast", "lookahead", "·"] {
                assert!(!summary.to_lowercase().contains(noise), "{} summary must contain only the changing Global value: {summary}", backend.key);
            }
        }
        let target = target_video_args(backend, 1500, None);
        let target_preset = target.windows(2).find(|w| w[0] == "-preset").map(|w| w[1].as_str());
        let tier_preset = quality_args(backend, Quality::Medium).chunks_exact(2).find(|p| p[0] == "-preset").map(|p| p[1]);
        assert_eq!(target_preset, tier_preset, "{} target-size mode must inherit the same QSV preset as its quality tiers: {target:?}", backend.key);
        assert_eq!(target_preset, Some(QSV_PRESET_VERYSLOW));
        assert!(!target.iter().any(|a| a == "-look_ahead" || a == "-look_ahead_depth"), "{} target-size mode deliberately omits lookahead: {target:?}", backend.key);
        assert!(target.windows(2).any(|w| w == ["-maxrate", "1500k"]) && target.windows(2).any(|w| w == ["-bufsize", "3000k"]));
    }
}
