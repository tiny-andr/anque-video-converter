//! CLI parsing and run-mode resolution tests (default features).

use anque_video_converter::cli::{parse_args, resolve_mode, CliError, RunMode};

fn args(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

#[test]
fn paths_and_update_result_keep_existing_behavior() {
    let parsed = parse_args(args(&["a.mp4", "--update-result", "r.json", "b"]));
    assert_eq!(parsed.initial, vec!["a.mp4".to_string(), "b".to_string()]);
    assert_eq!(parsed.update_report.as_deref(), Some(std::path::Path::new("r.json")));
    assert!(!parsed.test_mode);
    assert_eq!(resolve_mode(parsed, true), Ok(RunMode::Gui));
}

#[test]
fn exact_test_mode_is_recognized_but_not_as_path() {
    let parsed = parse_args(args(&["--test-mode"]));
    assert!(parsed.test_mode);
    assert!(parsed.initial.is_empty());
    assert_eq!(resolve_mode(parsed, true), Ok(RunMode::TestServer));

    let other = parse_args(args(&["--test-mode-x"]));
    assert!(!other.test_mode);
    assert_eq!(other.initial, vec!["--test-mode-x".to_string()]);
    assert_eq!(resolve_mode(other, true), Ok(RunMode::Gui));
}

#[test]
fn test_mode_with_extra_args_or_update_result_is_rejected() {
    let with_path = parse_args(args(&["--test-mode", "a.mp4"]));
    assert_eq!(resolve_mode(with_path, true), Err(CliError::TestModeWithOtherArgs));
    assert_eq!(CliError::TestModeWithOtherArgs.exit_code(), 2);

    let with_update = parse_args(args(&["--test-mode", "--update-result", "r.json"]));
    assert_eq!(resolve_mode(with_update, true), Err(CliError::TestModeWithOtherArgs));

    // `--update-result` with no following value still counts as the flag.
    let bare_update = parse_args(args(&["--test-mode", "--update-result"]));
    assert!(bare_update.test_mode);
    assert_eq!(resolve_mode(bare_update, true), Err(CliError::TestModeWithOtherArgs));
}

#[test]
fn explorer_verb_marker_is_not_a_file_and_only_applies_to_gui_launches() {
    let parsed = parse_args(args(&["--shell-open", r"H:\片库\Episode 01.mp4"]));
    assert!(parsed.shell_open);
    assert_eq!(parsed.initial, vec![r"H:\片库\Episode 01.mp4".to_string()], "--shell-open itself is never added as a file");
    assert_eq!(resolve_mode(parsed.clone(), true), Ok(RunMode::Gui));
    let with_hooks = parse_args(args(&["--test-mode", "--shell-open"]));
    assert_eq!(resolve_mode(with_hooks, true), Err(CliError::TestModeWithOtherArgs));
    let normal = parse_args(args(&["a.mp4"]));
    assert!(!normal.shell_open, "direct CLI launches keep their original behavior");
}

#[test]
fn test_mode_without_compiled_hooks_is_rejected() {
    let parsed = parse_args(args(&["--test-mode"]));
    assert_eq!(resolve_mode(parsed, false), Err(CliError::TestHooksNotCompiled));
    assert_eq!(CliError::TestHooksNotCompiled.exit_code(), 2);
}

// ---------------------------------------------------------------- headless CLI

use anque_video_converter::cli::{classify, Invocation};
use anque_video_converter::cli::recipe::{parse_recipe_args, resolve_run};
use anque_video_converter::cli::session::tokenize;

fn classify_ok(list: &[&str]) -> Invocation {
    classify(list.iter().map(|s| s.to_string()).collect(), false).expect("valid command line")
}

#[test]
fn help_version_and_commands_classify_without_gui() {
    assert!(matches!(classify_ok(&["-h"]), Invocation::Help { topic: None, .. }));
    assert!(matches!(classify_ok(&["--help"]), Invocation::Help { topic: None, .. }));
    assert!(matches!(classify_ok(&["help", "run"]), Invocation::Help { topic: Some(t), .. } if t == "run"));
    assert!(matches!(classify_ok(&["run", "-h"]), Invocation::Help { topic: Some(t), .. } if t == "run"));
    assert_eq!(classify_ok(&["--version"]), Invocation::Version);
    assert_eq!(classify_ok(&["-V"]), Invocation::Version);
    assert_eq!(classify_ok(&["formats", "--json"]), Invocation::Formats { json: true });
    assert_eq!(classify_ok(&["encoders", "--codec", "h264"]), Invocation::Encoders { codec: Some("h264".into()), json: false });
    assert_eq!(classify_ok(&["probe", "--json", "a b.mp4"]), Invocation::Probe { paths: vec!["a b.mp4".into()], json: true });
    assert!(matches!(classify_ok(&["subtitles", "list", "a.mp4"]), Invocation::SubtitlesList { path, json: false } if path == "a.mp4"));
    assert!(matches!(classify_ok(&["subtitles", "extract", "a.mp4", "--stream", "2", "--out", "d"]), Invocation::SubtitlesExtract { ordinal, out: Some(d), .. } if ordinal == "2" && d == "d"));
    assert!(matches!(classify_ok(&["estimate", "a.mp4", "--quality", "low"]), Invocation::Estimate { .. }));
    assert!(matches!(classify_ok(&["session", "--json"]), Invocation::Session { .. }));
}

#[test]
fn unknown_options_fail_usage_and_double_dash_keeps_paths() {
    let err = classify(vec!["--nope".into()], false).unwrap_err();
    assert_eq!(err.exit, 2);
    assert_eq!(err.code, "unknown_option");
    let err = classify(vec!["formats".into(), "--wat".into()], false).unwrap_err();
    assert_eq!(err.exit, 2);
    // Bare words stay GUI paths; `--` inside probe keeps a dash-leading path.
    assert!(matches!(classify_ok(&["holiday.mp4"]), Invocation::Gui(p) if p.initial == vec!["holiday.mp4"]));
    assert_eq!(classify_ok(&["probe", "--", "-h", "--json"]), Invocation::Probe { paths: vec!["-h".into(), "--json".into()], json: false });
}

#[test]
fn test_mode_without_feature_is_still_refused_by_classifier() {
    let err = classify(vec!["--test-mode".into()], false).unwrap_err();
    assert_eq!(err.exit, 2);
    assert!(matches!(classify(vec!["--test-mode".into()], true), Ok(Invocation::TestServer)));
    assert!(classify(vec!["--test-mode".into(), "a.mp4".into()], true).is_err());
}

fn dummy_input(label: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("anque-cli-recipe-{label}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("input.mp4");
    if !file.exists() {
        std::fs::write(&file, b"placeholder").unwrap();
    }
    file
}

fn resolve(list: &[&str]) -> Result<anque_video_converter::cli::recipe::ResolvedRun, anque_video_converter::cli::error::CliError> {
    let raw: Vec<String> = list.iter().map(|s| s.to_string()).collect();
    let args = parse_recipe_args(&raw)?;
    resolve_run(&args)
}

#[test]
fn fresh_defaults_match_gui_draft_and_auto_backend_is_not_pretend_frozen() {
    let file = dummy_input("defaults");
    let plan = resolve(&[&file.to_string_lossy()]).unwrap();
    assert_eq!(plan.params["template"], "h264-mp4");
    assert_eq!(plan.params["output_content"], "full_video");
    assert_eq!(plan.params["quality"], "medium");
    assert_eq!(plan.params["resolution"], "source");
    assert_eq!(plan.params["file_name_mode"], "original");
    assert_eq!(plan.params["prores_profile"], "422_hq");
    assert!(plan.params.get("backend").is_none(), "auto must stay unresolved until the engine really probes");
    assert!(plan.params.get("loudness").is_none());
    assert!(plan.params.get("target_size_mib").is_none());
    assert!(plan.params.get("remux_only").is_none() || plan.params["remux_only"] == false);
}

#[test]
fn inapplicable_explicit_options_fail_usage_without_creating_output_dir() {
    let file = dummy_input("conflicts");
    let p = file.to_string_lossy().into_owned();
    let outdir = file.parent().unwrap().join("must-not-exist-out");
    let os = outdir.to_string_lossy().into_owned();
    for (args, code) in [
        (vec![p.as_str(), "--kind", "remux", "--target-size", "10", "--out", os.as_str()], "inapplicable_option"),
        (vec![p.as_str(), "--template", "prores-mov", "--target-size", "10", "--out", os.as_str()], "inapplicable_option"),
        (vec![p.as_str(), "--kind", "video-only", "--loudness", "--out", os.as_str()], "inapplicable_option"),
        (vec![p.as_str(), "--kind", "audio-only", "--resolution", "720p", "--out", os.as_str()], "inapplicable_option"),
        (vec![p.as_str(), "--custom-name", "x", "--out", os.as_str()], "inapplicable_option"),
        (vec![p.as_str(), "--name", "custom", "--out", os.as_str()], "missing_custom_name"),
        (vec![p.as_str(), "--subtitle", "a.srt", "--burn-subtitle", "b.srt", "--out", os.as_str()], "conflicting_options"),
        (vec![p.as_str(), "--copy-video-stream", "--reencode-video", "--out", os.as_str()], "conflicting_options"),
        (vec![p.as_str(), "--target-size", "0", "--out", os.as_str()], "bad_target_size"),
        (vec![p.as_str(), "--concurrency", "17", "--out", os.as_str()], "bad_concurrency"),
    ] {
        let err = resolve(&args).expect_err("must reject");
        assert_eq!(err.exit, 2, "{args:?}");
        assert_eq!(err.code, code, "{args:?}");
        assert!(!outdir.exists(), "validation must happen before creating {outdir:?}");
    }
}

#[test]
fn separate_copy_is_default_and_reencode_can_be_explicit() {
    let file = dummy_input("separate");
    let p = file.to_string_lossy().into_owned();
    let copy = resolve(&[p.as_str(), "--kind", "separate"]).unwrap();
    assert_eq!(copy.params["copy_video_stream"], true);
    let re = resolve(&[p.as_str(), "--kind", "separate", "--reencode-video", "--backend", "h264_cpu"]).unwrap();
    assert_eq!(re.params["copy_video_stream"], false);
    assert_eq!(re.params["backend"], "h264_cpu");
    // Explicit choice flags on another kind are still rejected.
    let err = resolve(&[p.as_str(), "--reencode-video"]).unwrap_err();
    assert_eq!(err.code, "inapplicable_option");
}

#[test]
fn repl_tokenizer_keeps_windows_backslashes_and_groups_quotes() {
    assert_eq!(tokenize(r#"add "C:\My Videos\ep 1.mp4" 'D:\a b\2.mp4'"#).unwrap(), vec!["add", r"C:\My Videos\ep 1.mp4", r"D:\a b\2.mp4"]);
    assert_eq!(tokenize(r"   # comment").unwrap(), Vec::<String>::new());
    assert_eq!(tokenize(r"out C:\Some Folder\out").unwrap(), vec!["out", r"C:\Some", r"Folder\out"]);
    assert!(tokenize("add \"unterminated").is_err());
    assert_eq!(tokenize(r"add \\server\share\a.mp4").unwrap(), vec!["add", r"\\server\share\a.mp4"]);
    assert_eq!(tokenize("name custom 我的 主名").unwrap(), vec!["name", "custom", "我的", "主名"]);
}

#[test]
fn json_renderer_emits_only_parseable_ndjson() {
    use anque_video_converter::cli::render::Renderer;
    let mut r = Renderer::new(true, false, true);
    let mut out = Vec::new();
    let mut err = Vec::new();
    r.handle_event(&serde_json::json!({"type":"file_progress","file_id":1,"pct":0.5,"eta":3.0}), &mut out, &mut err);
    r.handle_event(&serde_json::json!({"type":"log","text":"human text must not leak outside JSON"}), &mut out, &mut err);
    let text = String::from_utf8(out).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 2);
    for line in lines {
        let v: serde_json::Value = serde_json::from_str(line).unwrap();
        assert!(v["type"].is_string());
    }
    assert!(err.is_empty());
}

#[test]
fn quiet_human_renderer_suppresses_progress_but_keeps_failures() {
    use anque_video_converter::cli::render::Renderer;
    let mut r = Renderer::new(false, true, true);
    let mut out = Vec::new();
    let mut err = Vec::new();
    r.handle_event(&serde_json::json!({"type":"file_progress","file_id":1,"pct":0.2}), &mut out, &mut err);
    r.handle_event(&serde_json::json!({"type":"log","text":"noisy"}), &mut out, &mut err);
    r.handle_event(&serde_json::json!({"type":"file_finished","file_id":1,"outcome":"failed","error":{"human":"bad","suggestion":"fix"}}), &mut out, &mut err);
    let text = String::from_utf8(err).unwrap();
    assert!(!text.contains("noisy"));
    assert!(!text.contains("20%"));
    assert!(text.contains("FAILED"));
    assert!(text.contains("next: fix"));
}

#[test]
fn human_renderer_localizes_labels_for_zh_and_ja_and_keeps_failed_visible_in_quiet() {
    use anque_video_converter::cli::render::Renderer;
    use anque_video_converter::i18n::Lang;

    for (lang, failed_label, hint_label) in [(Lang::Zh, "失败", "建议"), (Lang::Ja, "失敗", "対処")] {
        let mut r = Renderer::new(false, true, true).with_lang(lang);
        let mut out = Vec::new();
        let mut err = Vec::new();
        r.handle_event(&serde_json::json!({"type":"file_finished","file_id":1,"outcome":"failed","error":{"human":"原因","suggestion":"建议"}}), &mut out, &mut err);
        let text = String::from_utf8(err).unwrap();
        assert!(text.contains(failed_label), "{lang:?}: {text}");
        assert!(text.contains(hint_label), "{lang:?}: {text}");
        assert!(!text.contains("next: fix"), "{lang:?}: {text}");
    }
    // JSON mode stays byte-for-byte contract-safe even with a language set.
    let mut r = Renderer::new(true, false, true).with_lang(Lang::Zh);
    let mut out = Vec::new();
    let mut err = Vec::new();
    r.handle_event(&serde_json::json!({"type":"log","text":"plain"}), &mut out, &mut err);
    let line = String::from_utf8(out).unwrap();
    assert!(serde_json::from_str::<serde_json::Value>(line.trim()).is_ok());
    assert!(err.is_empty());
}

#[test]
fn help_language_flag_is_not_mistaken_for_a_topic_and_all_three_languages_work() {
    use anque_video_converter::cli::help_text;
    use anque_video_converter::i18n::Lang;
    assert!(matches!(classify_ok(&["help", "--lang", "zh-CN"]), Invocation::Help { topic: None, lang: Some(l) } if l == "zh-CN"));
    assert!(matches!(classify_ok(&["--help", "--lang=ja"]), Invocation::Help { topic: None, lang: Some(l) } if l == "ja"));
    assert!(matches!(classify_ok(&["help", "session", "--lang", "zh-CN"]), Invocation::Help { topic: Some(t), lang: Some(l) } if t == "session" && l == "zh-CN"));
    assert!(matches!(classify_ok(&["run", "-h", "--lang=ja"]), Invocation::Help { topic: Some(t), lang: Some(l) } if t == "run" && l == "ja"));
    assert_eq!(classify_ok(&["help", "session", "--lang", "zh-CN"]), classify_ok(&["help", "--lang=zh-CN", "session"]));
    assert_eq!(classify(vec!["help".into(), "--lang".into(), "fr".into()], false).unwrap_err().code, "unknown_language");
    assert_eq!(Lang::from_key("zh-CN"), Some(Lang::Zh));
    assert_eq!(Lang::from_key("ja"), Some(Lang::Ja));
    assert_eq!(Lang::from_key("en"), Some(Lang::En));
    assert!(help_text(None, "zh").contains("无界面命令行"));
    assert!(help_text(None, "ja").contains("ヘッドレス CLI"));
    assert!(help_text(None, "en").contains("headless command line"));
    for lang in ["zh", "ja", "en"] {
        let top = help_text(None, lang);
        assert!(top.contains("--accelerator auto|nvidia|amd|intel|cpu"), "{lang} top-level help must lead with the friendly choice: {top}");
        assert!(top.contains("--backend KEY"), "{lang} top-level help keeps exact keys as advanced: {top}");
        for topic in ["formats", "encoders", "probe", "subtitles", "estimate", "run", "session"] {
            let text = help_text(Some(topic), lang);
            assert!(text.contains(topic), "{lang}/{topic}: {text}");
            assert!(!text.contains("Unknown help topic"));
        }
        for topic in ["encoders", "estimate", "run", "session"] {
            let text = help_text(Some(topic), lang);
            assert!(text.contains("accelerator"), "{lang}/{topic} must explain the friendly encoder choice: {text}");
        }
        let run_help = help_text(Some("run"), lang);
        assert!(run_help.contains("--backend") && run_help.contains("hevc-mp4"), "{lang}/run: {run_help}");
    }
    assert!(help_text(Some("estimate"), "zh").contains("不会被静默忽略"));
    assert!(help_text(Some("session"), "ja").contains("Ctrl+C"));
}

#[test]
fn estimate_validator_rejects_every_recipe_option_it_cannot_model() {
    use anque_video_converter::cli::inspect::validate_estimate_args;
    let file = dummy_input("estimate-flags");
    let p = file.to_string_lossy().into_owned();
    let allowed = parse_recipe_args(&args(&[&p, "--template", "hevc-mkv", "--quality", "low", "--resolution", "720p", "--backend", "auto", "--json", "--quiet"])).unwrap();
    validate_estimate_args(&allowed).expect("only flags that affect the sample estimate are accepted");
    let explicit_convert = parse_recipe_args(&args(&[&p, "--kind", "convert"])).unwrap();
    validate_estimate_args(&explicit_convert).expect("explicit convert is the default full-video estimate");
    for flags in [
        vec!["--kind", "remux"],
        vec!["--kind", "audio-only", "--audio-format", "flac"],
        vec!["--kind", "video-only"],
        vec!["--kind", "separate"],
        vec!["--kind", "merge"],
        vec!["--target-size", "25"],
        vec!["--loudness"],
        vec!["--prores-profile", "lt"],
        vec!["--trim", "0..24"],
        vec!["--subtitle", "sub.srt"],
        vec!["--name", "custom", "--custom-name", "x"],
        vec!["--out", "somewhere"],
        vec!["--concurrency", "2"],
        vec!["--dry-run"],
        vec!["--lang", "zh-CN"],
    ] {
        let mut raw = vec![p.as_str()];
        raw.extend(flags.iter().copied());
        let parsed = parse_recipe_args(&args(&raw)).unwrap();
        let err = validate_estimate_args(&parsed).expect_err("ignored recipe option must be rejected");
        assert_eq!(err.exit, 2, "{flags:?}");
        assert_eq!(err.code, "inapplicable_option", "{flags:?}");
    }
}

#[test]
fn merge_accepts_target_size_like_the_gui_and_task_contract() {
    let file = dummy_input("merge-target");
    let p = file.to_string_lossy().into_owned();
    let plan = resolve(&[p.as_str(), p.as_str(), "--kind", "merge", "--target-size", "25", "--quality", "low"]).unwrap();
    assert_eq!(plan.params["merge_sequence"], true);
    assert_eq!(plan.params["target_size_mib"], 25);
    let err = resolve(&[p.as_str(), p.as_str(), "--kind", "merge", "--copy-video-stream"]).unwrap_err();
    assert_eq!(err.code, "inapplicable_option");
}

#[test]
fn accelerator_names_are_friendly_case_insensitive_and_reject_typos() {
    use anque_video_converter::cli::recipe::{parse_accelerator, Accelerator};
    for (raw, want) in [
        ("auto", Accelerator::Auto),
        ("NVIDIA", Accelerator::Nvidia),
        (" amd ", Accelerator::Amd),
        ("Intel", Accelerator::Intel),
        ("CPU", Accelerator::Cpu),
    ] {
        assert_eq!(Accelerator::parse(raw), Some(want), "{raw:?}");
        assert_eq!(parse_accelerator(raw).unwrap(), want, "{raw:?}");
    }
    for raw in ["", "gpu", "h264_cpu", "hevc_intel", "nvidea", "auto,cpu"] {
        assert_eq!(Accelerator::parse(raw), None, "{raw:?}");
        let err = parse_accelerator(raw).expect_err("not a friendly accelerator name");
        assert_eq!((err.exit, err.code.as_str()), (2, "unknown_accelerator"), "{raw:?}");
        assert!(err.message.contains("auto, nvidia, amd, intel or cpu"), "plain choices: {}", err.message);
        assert!(err.suggestion.as_deref().unwrap_or("").contains("omit"), "{raw:?}");
    }
}

#[test]
fn unavailable_explicit_encoder_errors_name_the_choice_and_never_imply_fallback() {
    use anque_video_converter::cli::error::CliError;
    let friendly = CliError::backend_unavailable("hevc_amd", true);
    assert_eq!((friendly.exit, friendly.code.as_str()), (3, "backend_unavailable"));
    assert_eq!(friendly.message, "AMD GPU (AMF) could not be started for H.265 on this PC; nothing was encoded.");
    assert!(!friendly.message.contains("hevc_amd"), "humans who chose --accelerator amd should not have to decode a raw backend key: {}", friendly.message);
    let next = friendly.suggestion.as_deref().unwrap_or("");
    assert!(next.contains("omit --accelerator") && next.contains("falls back to CPU"), "automatic fallback is only suggested as an explicit alternative: {next}");
    assert!(next.contains("anque_video_converter.exe encoders`") && !next.contains("--json"), "point humans at the recommended-encoder report, not raw JSON: {next}");

    let advanced = CliError::backend_unavailable("hevc_amd", false);
    assert_eq!((advanced.exit, advanced.code.as_str()), (3, "backend_unavailable"));
    assert!(advanced.message.contains("hevc_amd") && advanced.message.contains("nothing was encoded"), "{}", advanced.message);
    assert!(advanced.suggestion.as_deref().unwrap_or("").contains("automatically"), "{:?}", advanced.suggestion);

    // Only the unavailable-encoder error is rewritten.
    let unchanged = CliError::env("ffmpeg_unavailable", "FFmpeg is not available").explain_backend_unavailable("hevc_amd", true);
    assert_eq!(unchanged.code, "ffmpeg_unavailable");
    assert_eq!(unchanged.message, "FFmpeg is not available");
    let unknown = CliError::backend_unavailable("not_a_real_key", true);
    assert_eq!(unknown.code, "backend_unavailable");
    assert!(unknown.suggestion.is_some());
}

#[test]
fn accelerator_maps_to_each_template_codec_family_and_its_software_candidates() {
    use anque_video_converter::cli::recipe::{accelerator_backend_candidates, Accelerator};
    use anque_video_converter::formats::{backend_by_key, template_by_id, VideoCodec, ALL_BACKENDS, OUTPUT_TEMPLATES};
    for template in OUTPUT_TEMPLATES {
        assert!(accelerator_backend_candidates(template, Accelerator::Auto).unwrap().is_empty(), "{}: auto stays engine-probed", template.id);
        let cpu: Vec<&str> = match template.video {
            VideoCodec::H264 => vec!["h264_cpu"],
            VideoCodec::Hevc => vec!["hevc_cpu"],
            VideoCodec::Av1 => vec!["cpu", "cpu_aom"],
            VideoCodec::Vp9 => vec!["vp9_cpu"],
            VideoCodec::ProRes => vec!["prores_cpu"],
        };
        assert_eq!(accelerator_backend_candidates(template, Accelerator::Cpu).unwrap(), cpu, "{}", template.id);
        for accelerator in [Accelerator::Nvidia, Accelerator::Amd, Accelerator::Intel] {
            let got = accelerator_backend_candidates(template, accelerator);
            let hardware = match (template.video, accelerator) {
                (VideoCodec::H264, Accelerator::Nvidia) => Some("h264_nvidia"),
                (VideoCodec::H264, Accelerator::Amd) => Some("h264_amd"),
                (VideoCodec::H264, Accelerator::Intel) => Some("h264_intel"),
                (VideoCodec::Hevc, Accelerator::Nvidia) => Some("hevc_nvidia"),
                (VideoCodec::Hevc, Accelerator::Amd) => Some("hevc_amd"),
                (VideoCodec::Hevc, Accelerator::Intel) => Some("hevc_intel"),
                (VideoCodec::Av1, Accelerator::Nvidia) => Some("nvidia"),
                (VideoCodec::Av1, Accelerator::Amd) => Some("amd"),
                (VideoCodec::Av1, Accelerator::Intel) => Some("intel"),
                _ => None,
            };
            match hardware {
                Some(key) => assert_eq!(got.unwrap(), vec![key], "{} + {}", template.id, accelerator.key()),
                None => {
                    let err = got.expect_err("VP9 and ProRes have no hardware encoder in this app");
                    assert_eq!((err.exit, err.code.as_str()), (2, "accelerator_not_available"), "{} + {}", template.id, accelerator.key());
                    assert!(err.message.contains("--accelerator auto or --accelerator cpu"), "plain next step: {}", err.message);
                    assert!(err.message.contains(accelerator.label()), "name what was requested: {}", err.message);
                }
            }
        }
    }
    // Every concrete backend that the real encoders probe can be recommended
    // back to a human using a friendly choice which reaches that same key.
    for backend in ALL_BACKENDS {
        let template = template_by_id(match backend.video {
            VideoCodec::H264 => "h264-mp4",
            VideoCodec::Hevc => "hevc-mp4",
            VideoCodec::Av1 => "av1-mp4",
            VideoCodec::Vp9 => "vp9-webm",
            VideoCodec::ProRes => "prores-mov",
        }).unwrap();
        let friendly = Accelerator::from_backend(backend).expect("every backend has a human-facing family");
        let candidates = accelerator_backend_candidates(template, friendly).unwrap();
        assert!(candidates.contains(&backend.key), "{} recommended as --accelerator {} must reach {}", backend.key, friendly.key(), backend.key);
        assert_eq!(backend_by_key(backend.key).unwrap().key, backend.key);
    }
}

#[test]
fn friendly_accelerator_resolves_per_template_while_raw_backend_stays_available() {
    let file = dummy_input("accelerator-resolve");
    let p = file.to_string_lossy().into_owned();
    let p = p.as_str();
    let cases: Vec<(Vec<&str>, Option<&str>)> = vec![
        (vec![p], None),
        (vec![p, "--accelerator", "auto"], None),
        (vec![p, "--accelerator", "NVIDIA"], Some("h264_nvidia")),
        (vec![p, "--accelerator=intel"], Some("h264_intel")),
        (vec![p, "--accelerator", "amd"], Some("h264_amd")),
        (vec![p, "--template", "h264-mkv", "--accelerator", "CPU"], Some("h264_cpu")),
        (vec![p, "--template", "hevc-mp4", "--accelerator", "intel"], Some("hevc_intel")),
        (vec![p, "--template", "hevc-mkv", "--accelerator", "AMD"], Some("hevc_amd")),
        (vec![p, "--template", "hevc-mp4", "--accelerator", "nvidia"], Some("hevc_nvidia")),
        (vec![p, "--template", "av1-mp4", "--accelerator", "nvidia"], Some("nvidia")),
        (vec![p, "--template", "av1-mkv", "--accelerator", "amd"], Some("amd")),
        (vec![p, "--template", "av1-webm", "--accelerator", "intel"], Some("intel")),
        (vec![p, "--template", "vp9-webm", "--accelerator", "cpu"], Some("vp9_cpu")),
        (vec![p, "--template", "prores-mov", "--accelerator", "cpu"], Some("prores_cpu")),
        (vec![p, "--template", "hevc-mp4", "--backend", "hevc_intel"], Some("hevc_intel")),
        (vec![p, "--template", "av1-mkv", "--backend", "cpu_aom"], Some("cpu_aom")),
        (vec![p, "--template", "hevc-mp4", "--backend", "auto"], None),
        (vec![p, "--kind", "separate", "--reencode-video", "--accelerator", "cpu"], Some("h264_cpu")),
    ];
    for (raw, expected) in cases {
        let plan = resolve(&raw).unwrap_or_else(|e| panic!("{raw:?} should resolve: {e}"));
        assert_eq!(plan.params.get("backend").and_then(|v| v.as_str()), expected, "{raw:?}");
    }
    let errors: Vec<(Vec<&str>, &str)> = vec![
        (vec![p, "--accelerator", "tensor"], "unknown_accelerator"),
        (vec![p, "--template", "hevc-mp4", "--accelerator", "hevc_intel"], "unknown_accelerator"),
        (vec![p, "--accelerator", "intel", "--backend", "h264_intel"], "conflicting_options"),
        (vec![p, "--template", "hevc-mp4", "--backend", "hevc_intel", "--accelerator", "intel"], "conflicting_options"),
        (vec![p, "--backend", "auto", "--accelerator", "auto"], "conflicting_options"),
        (vec![p, "--template", "hevc-mp4", "--backend", "h264_intel"], "backend_codec_mismatch"),
        (vec![p, "--template", "av1-mp4", "--backend", "hevc_nvidia"], "backend_codec_mismatch"),
        (vec![p, "--backend", "h264_gpu"], "unknown_backend"),
        (vec![p, "--template", "vp9-webm", "--accelerator", "nvidia"], "accelerator_not_available"),
        (vec![p, "--template", "prores-mov", "--accelerator", "amd"], "accelerator_not_available"),
        (vec![p, "--template", "vp9-mkv", "--accelerator", "intel"], "accelerator_not_available"),
        (vec![p, "--kind", "remux", "--accelerator", "cpu"], "inapplicable_option"),
        (vec![p, "--kind", "audio-only", "--accelerator", "cpu"], "inapplicable_option"),
        (vec![p, "--kind", "separate", "--accelerator", "cpu"], "inapplicable_option"),
    ];
    for (raw, code) in errors {
        let err = resolve(&raw).expect_err("must be rejected instead of silently falling back or ignoring");
        assert_eq!(err.exit, 2, "{raw:?}: {err}");
        assert_eq!(err.code, code, "{raw:?}: {err}");
    }
    let conflict = resolve(&[p, "--accelerator", "intel", "--backend", "h264_intel"]).unwrap_err();
    assert!(conflict.message.contains("cannot be combined"), "{}", conflict.message);
    assert!(conflict.message.contains("--accelerator"), "{}", conflict.message);
    let mismatch = resolve(&[p, "--template", "hevc-mp4", "--backend", "h264_intel"]).unwrap_err();
    assert!(mismatch.suggestion.as_deref().unwrap_or("").contains("--accelerator"), "guide humans to the friendly interface: {mismatch}");
}

#[test]
fn estimate_accepts_friendly_accelerator_and_rejects_conflicting_or_unknown_values() {
    use anque_video_converter::cli::inspect::{formats, validate_estimate_args};
    let file = dummy_input("estimate-accelerator");
    let p = file.to_string_lossy().into_owned();
    for choice in ["auto", "AUTO", "nvidia", "amd", "intel", "cpu"] {
        let parsed = parse_recipe_args(&args(&[&p, "--template", "hevc-mp4", "--accelerator", choice, "--json"])).unwrap();
        validate_estimate_args(&parsed).unwrap_or_else(|e| panic!("estimate should accept --accelerator {choice}: {e}"));
    }
    let both = parse_recipe_args(&args(&[&p, "--accelerator", "cpu", "--backend", "hevc_cpu"])).unwrap();
    let err = validate_estimate_args(&both).expect_err("estimate cannot take both spellings");
    assert_eq!((err.exit, err.code.as_str()), (2, "conflicting_options"));
    let unknown = parse_recipe_args(&args(&[&p, "--accelerator", "tensor"])).unwrap();
    let err = validate_estimate_args(&unknown).unwrap_err();
    assert_eq!((err.exit, err.code.as_str()), (2, "unknown_accelerator"));
    let mut out = Vec::new();
    formats(true, &mut out).unwrap();
    let value: serde_json::Value = serde_json::from_slice(&out).unwrap();
    assert_eq!(value["accelerator"], serde_json::json!(["auto", "nvidia", "amd", "intel", "cpu"]));
    assert_eq!(value["templates"].as_array().unwrap().len(), 10);
}

#[test]
fn release_entry_point_stays_a_waitable_console_exe_and_hides_owned_console_for_gui() {
    // A Windows-subsystem release exe makes PowerShell/cmd return without
    // waiting or capturing CLI output. Keep console subsystem in every profile,
    // and only hide a console the GUI launch itself owns.
    let main = include_str!("../src/main.rs");
    assert!(!main.contains("windows_subsystem = \"windows\""));
    assert!(main.contains("fn hide_owned_console_for_gui()"));
    let gui_pos = main.rfind("Invocation::Gui(").expect("GUI dispatch branch");
    let after_gui = &main[gui_pos..];
    let hide_pos = after_gui.find("hide_owned_console_for_gui();").expect("hide call after GUI branch");
    let first_gui_init = after_gui.find("eframe::run_native").expect("GUI initialization");
    assert!(hide_pos < first_gui_init, "console hiding must run only for the GUI branch");
    assert_eq!(main.matches("hide_owned_console_for_gui();").count(), 1);
}
