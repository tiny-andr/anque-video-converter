//! Command-line parsing shared by the GUI entry point and its tests.
//!
//! `--update-result <report.json>` keeps working exactly as before, positional
//! arguments stay initial file/folder paths, and the exact `--test-mode` flag
//! is only recognised when it is the sole argument. The test server is still
//! gated by the non-default `test-hooks` cargo feature in `resolve_mode`.

use std::path::PathBuf;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ParsedArgs {
    /// Positional file/folder arguments for the GUI, in their original order.
    pub initial: Vec<String>,
    /// Path passed to `--update-result`, if one followed the flag.
    pub update_report: Option<PathBuf>,
    /// True when the exact `--test-mode` argument was present.
    pub test_mode: bool,
    /// True when `--update-result` appeared at all (even without a value).
    pub saw_update_result: bool,
    /// True when Explorer's per-file verb launched us with `--shell-open`.
    /// The remaining positional arguments are the selected videos; they go
    /// through the single-instance hand-off instead of opening extra windows.
    pub shell_open: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunMode {
    Gui,
    TestServer,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CliError {
    TestModeWithOtherArgs,
    TestHooksNotCompiled,
}

impl CliError {
    /// Stable process exit code for invalid command lines.
    pub fn exit_code(self) -> i32 {
        2
    }
}

/// Linear scan preserving the original argument semantics.
pub fn parse_args(args: impl IntoIterator<Item = String>) -> ParsedArgs {
    let mut parsed = ParsedArgs::default();
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        if arg == "--update-result" {
            parsed.saw_update_result = true;
            parsed.update_report = args.next().map(PathBuf::from);
        } else if arg == "--test-mode" {
            parsed.test_mode = true;
        } else if arg == crate::shell_integration::SHELL_OPEN_FLAG {
            parsed.shell_open = true;
        } else {
            parsed.initial.push(arg);
        }
    }
    parsed
}

/// Decide whether to start the GUI or the opt-in loopback test server.
pub fn resolve_mode(parsed: ParsedArgs, hooks_compiled: bool) -> Result<RunMode, CliError> {
    if !parsed.test_mode {
        return Ok(RunMode::Gui);
    }
    if !parsed.initial.is_empty() || parsed.saw_update_result || parsed.update_report.is_some() || parsed.shell_open {
        return Err(CliError::TestModeWithOtherArgs);
    }
    if !hooks_compiled {
        return Err(CliError::TestHooksNotCompiled);
    }
    Ok(RunMode::TestServer)
}
