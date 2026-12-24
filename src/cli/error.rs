//! CLI failures with stable exit codes (see tmp/cli-工作计划.md §3.3).

use crate::engine::session::ApiError;

pub const EXIT_OK: i32 = 0;
pub const EXIT_RUN_FAILED: i32 = 1;
pub const EXIT_USAGE: i32 = 2;
pub const EXIT_ENV: i32 = 3;
pub const EXIT_STOPPED: i32 = 4;

#[derive(Clone, Debug)]
pub struct CliError {
    pub exit: i32,
    pub code: String,
    pub message: String,
    pub suggestion: Option<String>,
}

impl CliError {
    pub fn usage(code: &str, message: impl Into<String>) -> Self {
        Self { exit: EXIT_USAGE, code: code.to_string(), message: message.into(), suggestion: None }
    }
    pub fn env(code: &str, message: impl Into<String>) -> Self {
        Self { exit: EXIT_ENV, code: code.to_string(), message: message.into(), suggestion: None }
    }
    pub fn stopped(message: impl Into<String>) -> Self {
        Self { exit: EXIT_STOPPED, code: "stopped".into(), message: message.into(), suggestion: None }
    }
    pub fn with_suggestion(mut self, suggestion: impl Into<String>) -> Self {
        self.suggestion = Some(suggestion.into());
        self
    }
    /// Plain-language explanation when an explicitly requested encoder (or
    /// raw advanced key) fails its real trial. `friendly` means the user chose
    /// it with `--accelerator` / `accelerator`, so name the family plainly and
    /// never send them to raw JSON keys just to understand what happened.
    pub fn explain_backend_unavailable(mut self, key: &str, friendly: bool) -> Self {
        if self.code != "backend_unavailable" {
            return self;
        }
        let Some(backend) = crate::formats::backend_by_key(key) else {
            return self;
        };
        if friendly {
            self.message = format!(
                "{} could not be started for {} on this PC; nothing was encoded.",
                backend.label,
                backend.video.display()
            );
            self.suggestion = Some(
                "choose another working encoder, or omit --accelerator so the program automatically prefers usable hardware and falls back to CPU. Run `anque_video_converter.exe encoders` to see what really works on this PC."
                    .into(),
            );
        } else {
            self.message = format!(
                "encoder {} ({key}) could not be started on this PC; nothing was encoded.",
                backend.label
            );
        }
        self
    }

    pub fn backend_unavailable(key: &str, friendly: bool) -> Self {
        let fallback = format!("encoder {key} could not be started on this PC");
        let mut err = Self::env("backend_unavailable", fallback).explain_backend_unavailable(key, friendly);
        if err.suggestion.is_none() {
            err.suggestion = Some("omit --accelerator/--backend to select a working encoder automatically".into());
        }
        err
    }

    pub fn from_engine(err: ApiError, during_run: bool) -> Self {
        let exit = if during_run {
            EXIT_RUN_FAILED
        } else if err.status == 400 {
            EXIT_USAGE
        } else {
            match err.code.as_str() {
                "ffmpeg_unavailable" | "no_encoder" | "backend_unavailable" | "subtitle_probe_failed"
                | "subtitle_extract_failed" | "clip_meta_unavailable" => EXIT_ENV,
                "remux_blocked" | "copy_video_blocked" | "burn_needs_video_reencode" | "subtitle_incompatible"
                | "subtitle_bitmap" | "no_files" | "no_tasks_checked" | "not_failed" | "already_pending"
                | "not_running" | "not_paused" | "no_active_batch" | "batch_busy" | "task_editing" | "events_expired" => EXIT_USAGE,
                _ => EXIT_ENV,
            }
        };
        let mut out = Self { exit, code: err.code, message: err.message, suggestion: None };
        for (k, v) in err.extra {
            if k == "suggestion" {
                if let Some(s) = v.as_str() {
                    out.suggestion = Some(s.to_string());
                }
            }
        }
        if out.suggestion.is_none() && matches!(out.code.as_str(), "backend_unavailable" | "no_encoder") {
            out.suggestion = Some("run `anque_video_converter.exe encoders --json` to see which encoders really work on this PC, or omit --accelerator/--backend to select automatically".into());
        }
        out
    }
}

impl std::fmt::Display for CliError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)?;
        if let Some(s) = &self.suggestion {
            write!(f, "\n  suggestion: {s}")?;
        }
        Ok(())
    }
}
