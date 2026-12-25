//! Human progress and NDJSON event rendering. In `--json` mode stdout carries
//! only one JSON object per line; human narration goes to stderr.

use std::collections::HashMap;
use std::io::Write;
use std::time::{Duration, Instant};

use serde_json::Value;

use super::error::CliError;
use crate::i18n::{tf, Lang};

pub struct Renderer {
    pub json: bool,
    pub quiet: bool,
    /// When true, human event lines go to stderr (foreground `run`).
    pub events_to_stderr: bool,
    pub lang: Lang,
    paths: HashMap<u64, String>,
    last_progress: HashMap<u64, (Instant, i64)>,
}

impl Renderer {
    pub fn new(json: bool, quiet: bool, events_to_stderr: bool) -> Self {
        Self { json, quiet, events_to_stderr, lang: Lang::En, paths: HashMap::new(), last_progress: HashMap::new() }
    }

    /// Localize human narration to match the engine's `--lang` logs. `--json`
    /// NDJSON output is untouched by this setting.
    pub fn with_lang(mut self, lang: Lang) -> Self {
        self.lang = lang;
        self
    }

    pub fn learn_snapshot(&mut self, snap: &Value) {
        if let Some(tasks) = snap["tasks"].as_array() {
            for t in tasks {
                if let Some(inputs) = t["inputs"].as_array() {
                    for i in inputs {
                        if let (Some(id), Some(path)) = (i["id"].as_u64(), i["path"].as_str()) {
                            self.paths.insert(id, path.to_string());
                        }
                    }
                }
            }
        }
        if let Some(q) = snap["queue"].as_array() {
            for i in q {
                if let (Some(id), Some(path)) = (i["id"].as_u64(), i["path"].as_str()) {
                    self.paths.insert(id, path.to_string());
                }
            }
        }
    }

    pub fn path_of(&self, id: u64) -> String {
        self.paths.get(&id).cloned().unwrap_or_else(|| format!("file #{id}"))
    }

    fn human(&self, out: &mut dyn Write, err: &mut dyn Write, text: &str) {
        let target: &mut dyn Write = if self.events_to_stderr { err } else { out };
        let _ = writeln!(target, "{text}");
    }

    pub fn handle_event(&mut self, event: &Value, out: &mut dyn Write, err: &mut dyn Write) {
        if self.json {
            let _ = writeln!(out, "{}", serde_json::to_string(event).unwrap_or_default());
            return;
        }
        let kind = event["type"].as_str().unwrap_or("");
        let file_id = event["file_id"].as_u64().unwrap_or(0);
        let lang = self.lang;
        match kind {
            "log" => {
                if !self.quiet {
                    let tone = event["tone"].as_str().unwrap_or("normal");
                    let prefix = match tone {
                        "bad" => tf(lang, "cli_prefix_error", &[]),
                        "good" => tf(lang, "cli_prefix_ok", &[]),
                        _ => String::new(),
                    };
                    let text = event["text"].as_str().unwrap_or("");
                    self.human(out, err, &format!("{prefix}{text}"));
                }
            }
            "task_started" => {
                if !self.quiet {
                    let task = event["task_id"].as_u64().unwrap_or(0);
                    let kind_key = event["kind"].as_str().unwrap_or("");
                    let total = event["total"].as_u64().unwrap_or(0);
                    self.human(out, err, &tf(lang, "cli_task_started", &[
                        ("task", &task.to_string()), ("kind", kind_key), ("total", &total.to_string()),
                    ]));
                }
            }
            "file_started" => {
                if !self.quiet {
                    self.human(out, err, &tf(lang, "cli_file_started", &[("path", &self.path_of(file_id))]));
                }
            }
            "file_progress" => {
                if self.quiet {
                    return;
                }
                let pct = event["pct"].as_f64().map(|p| (p * 100.0).round() as i64);
                let now = Instant::now();
                let previous = self.last_progress.get(&file_id).copied();
                let should = match previous {
                    None => true,
                    Some((at, last_pct)) => now.duration_since(at) >= Duration::from_millis(500) || pct.map(|p| (p - last_pct).abs() >= 10).unwrap_or(false),
                };
                if should {
                    self.last_progress.insert(file_id, (now, pct.unwrap_or(0)));
                    let pct_text = pct.map(|p| format!("{p:>3}%")).unwrap_or_else(|| "  ?%".into());
                    let eta = event["eta"].as_f64().map(format_clock).unwrap_or_else(|| "--:--".into());
                    self.human(out, err, &tf(lang, "cli_file_progress", &[
                        ("path", &self.path_of(file_id)), ("pct", &pct_text), ("eta", &eta),
                    ]));
                }
            }
            "file_finalizing" => {
                if !self.quiet {
                    self.human(out, err, &tf(lang, "cli_file_finalizing", &[("path", &self.path_of(file_id))]));
                }
            }
            "color_adapted" => {
                if !self.quiet {
                    self.human(out, err, &tf(lang, "cli_color_adapted", &[("source", event["source"].as_str().unwrap_or("HDR"))]));
                }
            }
            "file_finished" => {
                let outcome = event["outcome"].as_str().unwrap_or("");
                match outcome {
                    "done" => {
                        if !self.quiet {
                            let path = event["final_path"].as_str().unwrap_or("?");
                            self.human(out, err, &tf(lang, "cli_file_done", &[("path", path)]));
                            if let Some(s) = event["sidecar_path"].as_str() {
                                self.human(out, err, &tf(lang, "cli_sidecar_done", &[("path", s)]));
                            }
                        }
                    }
                    "failed" => {
                        let path = self.path_of(file_id);
                        let human = event.pointer("/error/human").and_then(Value::as_str).unwrap_or("encoding failed");
                        let hint = event.pointer("/error/suggestion").and_then(Value::as_str).unwrap_or("");
                        self.human(out, err, &tf(lang, "cli_file_failed", &[("path", &path), ("human", human)]));
                        if !hint.is_empty() {
                            self.human(out, err, &tf(lang, "cli_file_next", &[("hint", hint)]));
                        }
                    }
                    "canceled" => {
                        if !self.quiet {
                            self.human(out, err, &tf(lang, "cli_file_canceled", &[("path", &self.path_of(file_id))]));
                        }
                    }
                    _ => {}
                }
            }
            "task_interrupted" => {
                if !self.quiet {
                    let task = event["task_id"].as_u64().unwrap_or(0);
                    let remaining = event["remaining"].as_u64().unwrap_or(0);
                    self.human(out, err, &tf(lang, "cli_task_interrupted", &[
                        ("task", &task.to_string()), ("remaining", &remaining.to_string()),
                    ]));
                }
            }
            _ => {}
        }
    }
}

pub fn format_clock(seconds: f64) -> String {
    if !seconds.is_finite() || seconds < 0.0 {
        return "--:--".into();
    }
    let total = seconds.round() as u64;
    if total >= 3600 {
        format!("{}:{:02}:{:02}", total / 3600, (total % 3600) / 60, total % 60)
    } else {
        format!("{:02}:{:02}", total / 60, total % 60)
    }
}

pub fn write_json_line(out: &mut dyn Write, value: &Value) -> Result<(), CliError> {
    writeln!(out, "{}", serde_json::to_string(value).unwrap_or_default()).map_err(|e| CliError::env("output_failed", e.to_string()))
}
