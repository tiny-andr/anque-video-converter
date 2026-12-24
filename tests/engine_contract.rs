//! Production headless engine contracts that do not need a real encoder:
//! preference boundaries, output policy, frozen custom names and clean startup.

use std::path::PathBuf;

use anque_video_converter::engine::{ConfigAccess, HeadlessSession, OutputPolicy, SessionOptions};
use serde_json::json;

fn scratch(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("anque-engine-contract-{label}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn production(config: ConfigAccess) -> SessionOptions {
    SessionOptions { config, output_policy: OutputPolicy::Any, ffmpeg: None, token: None }
}

#[test]
fn read_only_session_never_rewrites_config_and_preserves_unrelated_preferences() {
    let dir = scratch("readonly");
    let config = dir.join("prefs.json");
    let original = br#"{"sentinel_unknown_key":12345,"notify_volume":37,"context_menu_enabled":true,"window_size":[1400,900]}"#;
    std::fs::write(&config, original).unwrap();
    let mut session = HeadlessSession::open_with(production(ConfigAccess::ReadOnly(config.clone()))).unwrap();

    let out = dir.join("new-out");
    session.apply_json(json!({"action":"select_template","template":"hevc-mp4"})).unwrap();
    session.apply_json(json!({"action":"set_output_dir","path": out.to_string_lossy()})).unwrap();
    session.apply_json(json!({"action":"set_concurrency","value":3})).unwrap();
    session.apply_json(json!({"action":"set_language","language":"en"})).unwrap();
    session.apply_json(json!({"action":"set_language","language":"zh-CN"})).unwrap();
    assert_eq!(session.snapshot()["settings"]["language"], "zh");
    session.apply_json(json!({"action":"set_language","language":"en"})).unwrap();
    session.apply_json(json!({"action":"set_custom_name","name":"frozen-name"})).unwrap();

    assert_eq!(std::fs::read(&config).unwrap(), original, "CLI/read-only use must not rewrite GUI preferences");
    let snap = session.snapshot();
    assert_eq!(snap["settings"]["template"], "hevc-mp4");
    assert_eq!(snap["settings"]["concurrency"], 3);
    assert_eq!(snap["settings"]["custom_name"], "frozen-name");
    assert!(out.is_dir(), "the chosen output directory itself is still created on request");
}

#[test]
fn headless_entry_points_read_the_integrity_preference_without_exposing_a_writer() {
    let dir = scratch("integrity-pref");
    let config = dir.join("prefs.json");
    let original = br#"{"verify_output_integrity":true,"sentinel":"keep"}"#;
    std::fs::write(&config, original).unwrap();
    let mut enabled = HeadlessSession::open_with(production(ConfigAccess::ReadOnly(config.clone()))).unwrap();
    assert_eq!(enabled.snapshot()["settings"]["verify_output_integrity"], true, "CLI/engine sees the GUI opt-in");
    assert_eq!(std::fs::read(&config).unwrap(), original, "opening never rewrites the preference file");
    let err = enabled.apply_json(json!({"action":"set_verify_output_integrity","enabled":false})).unwrap_err();
    assert_eq!(err.status, 400, "headless API must not offer a second writer for GUI preferences");

    let defaults = HeadlessSession::open_with(production(ConfigAccess::None)).unwrap();
    assert_eq!(defaults.snapshot()["settings"]["verify_output_integrity"], false, "absent preference is off");
    let malformed: serde_json::Map<String, serde_json::Value> = json!({"verify_output_integrity":"true"}).as_object().unwrap().clone();
    assert!(!anque_video_converter::settings::SavedState::from_map(&malformed).verify_output_integrity);
}

#[test]
fn any_output_policy_accepts_dirs_outside_launch_root_but_under_still_rejects_escape() {
    let dir = scratch("policy");
    let launch_root = dir.join("launch-root");
    std::fs::create_dir_all(&launch_root).unwrap();
    let outside = dir.join("elsewhere").join("output");
    std::fs::create_dir_all(outside.parent().unwrap()).unwrap();

    let mut production_session = HeadlessSession::open_with(production(ConfigAccess::None)).unwrap();
    let ok = production_session
        .apply_json(json!({"action":"set_output_dir","path": outside.to_string_lossy()}))
        .expect("production CLI may write to a user-chosen absolute output dir");
    let reported = PathBuf::from(ok.0["output_dir"].as_str().unwrap());
    assert_eq!(std::fs::canonicalize(&reported).unwrap(), std::fs::canonicalize(&outside).unwrap());

    let mut test_session = HeadlessSession::open(&dir.join("no-config.json"), &launch_root, None).unwrap();
    let err = test_session
        .apply_json(json!({"action":"set_output_dir","path": outside.to_string_lossy()}))
        .expect_err("the test adapter must remain confined to its root");
    assert!(err.message.contains("inside the test output root"));
    // Sibling-prefix escape must also remain rejected for the test adapter.
    let sibling = dir.join("launch-root-evil");
    std::fs::create_dir_all(&sibling).unwrap();
    let err = test_session
        .apply_json(json!({"action":"set_output_dir","path": sibling.to_string_lossy()}))
        .expect_err("prefix-sibling path is outside the root");
    assert!(message(&err).contains("inside the test output root") || message(&err).contains("resolved"));
}

fn message(err: &anque_video_converter::engine::session::ApiError) -> &str {
    &err.message
}

#[test]
fn production_open_is_silent_and_has_no_token_to_redact() {
    let session = HeadlessSession::open_with(production(ConfigAccess::None)).unwrap();
    let page = session.events_page(0, 50).unwrap();
    assert!(page.events.is_empty(), "no 'Test mode ready' or other test-only announcement in production: {:?}", page.events);
    let cat = session.catalog();
    assert!(cat["templates"].as_array().unwrap().iter().any(|t| t["id"] == "h264-mp4"));
}

#[test]
fn custom_name_is_sanitized_frozen_and_reported_in_task_json() {
    let dir = scratch("custom-name");
    let input = dir.join("input.mp4");
    std::fs::write(&input, b"placeholder").unwrap();
    let out = dir.join("out");
    let mut session = HeadlessSession::open_with(production(ConfigAccess::None)).unwrap();
    let raw = " ::: 成片 <01> ";
    let expected = anque_video_converter::naming::sanitize_custom_base(raw);
    assert!(!expected.is_empty());
    // Audio-only uses no video encoder, so enqueue needs no FFmpeg probe here.
    let (result, _) = session
        .apply_json(json!({
            "action":"tasks.enqueue",
            "paths":[input.to_string_lossy()],
            "params":{
                "template":"h264-mp4",
                "output_content":"audio_only",
                "audio_format":"flac",
                "file_name_mode":"custom",
                "custom_name": raw,
                "output_dir": out.to_string_lossy()
            }
        }))
        .unwrap();
    assert_eq!(result["task"]["params"]["custom_name"], json!(expected));
    assert_eq!(result["task"]["params"]["file_name_mode"], "custom");
    assert_eq!(result["task"]["state"], "queued");
    assert_eq!(std::fs::read(&input).unwrap(), b"placeholder", "sealing never touches the source");
}

#[test]
fn explicit_unavailable_backend_is_rejected_before_a_task_is_frozen() {
    let dir = scratch("bad-backend");
    let input = dir.join("input.mp4");
    std::fs::write(&input, b"placeholder").unwrap();
    let mut session = HeadlessSession::open_with(production(ConfigAccess::None)).unwrap();
    let err = session
        .apply_json(json!({
            "action":"tasks.enqueue",
            "paths":[input.to_string_lossy()],
            "params":{"template":"h264-mp4","backend":"prores_cpu","output_dir": dir.join("out").to_string_lossy()}
        }))
        .expect_err("wrong codec family must fail before enqueue");
    assert_eq!(err.status, 400);
    assert!(err.message.contains("does not belong"));
    assert!(session.snapshot()["tasks"].as_array().unwrap().is_empty());
}

#[test]
fn new_draft_actions_round_trip_custom_name_merge_and_auto_backend() {
    let mut session = HeadlessSession::open_with(production(ConfigAccess::ReadOnly(PathBuf::from("Z:/definitely/not/a/config.json")))).unwrap();
    session.apply_json(json!({"action":"set_custom_name","name":"My Cut"})).unwrap();
    session.apply_json(json!({"action":"set_file_name_mode","mode":"custom"})).unwrap();
    session.apply_json(json!({"action":"set_merge_sequence","enabled":true})).unwrap();
    session.apply_json(json!({"action":"select_backend_auto"})).unwrap();
    let snap = session.snapshot();
    assert_eq!(snap["settings"]["custom_name"], "My Cut");
    assert_eq!(snap["settings"]["file_name_mode"], "custom");
    assert_eq!(snap["settings"]["merge_sequence"], true);
    assert_eq!(snap["settings"]["backend"], serde_json::Value::Null);
    assert!(!PathBuf::from("Z:/definitely/not/a/config.json").exists(), "read-only missing config is never created");
}
