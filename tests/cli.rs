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
