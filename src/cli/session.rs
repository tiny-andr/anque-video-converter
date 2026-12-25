//! Headless interactive/pipeable session REPL. Every transcode state change
//! is applied by the same engine actions the GUI-facing headless API uses.

use std::io::{IsTerminal, Write};
use std::sync::mpsc;
use std::time::Duration;

use serde_json::{json, Value};

use super::driver::Driver;
use super::error::{CliError, EXIT_OK, EXIT_RUN_FAILED, EXIT_STOPPED, EXIT_USAGE};
use super::inspect::probe_clip;
use super::render::{write_json_line, Renderer};

/// Split one REPL line into tokens. Backslashes are literal (Windows paths);
/// single or double quotes group whitespace. A leading `#` is a comment.
pub fn tokenize(line: &str) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_token = false;
    let mut quote: Option<char> = None;
    for ch in line.chars() {
        match quote {
            Some(q) => {
                if ch == q {
                    quote = None;
                } else {
                    cur.push(ch);
                }
            }
            None => match ch {
                '"' | '\'' => {
                    quote = Some(ch);
                    in_token = true;
                }
                c if c.is_whitespace() => {
                    if in_token {
                        out.push(std::mem::take(&mut cur));
                        in_token = false;
                    }
                }
                '#' if !in_token => {
                    break;
                }
                c => {
                    cur.push(c);
                    in_token = true;
                }
            },
        }
    }
    if quote.is_some() {
        return Err("unterminated quote".into());
    }
    if in_token {
        out.push(cur);
    }
    Ok(out)
}

fn parse_id(s: &str) -> Result<u64, CliError> {
    s.parse::<u64>().map_err(|_| CliError::usage("bad_id", format!("expected a numeric id, got {s}")))
}

fn parse_on_off(s: &str) -> Result<bool, CliError> {
    match s {
        "on" | "true" | "1" => Ok(true),
        "off" | "false" | "0" => Ok(false),
        _ => Err(CliError::usage("bad_switch", format!("expected on or off, got {s}"))),
    }
}

struct Repl {
    driver: Driver,
    renderer: Renderer,
    json: bool,
    running: bool,
    force_quit: bool,
    editing: Option<u64>,
    saw_failure: bool,
    last_exit: i32,
}

impl Repl {
    fn call(&mut self, action: Value) -> Result<Value, CliError> {
        self.driver.call(action).map_err(|e| CliError::from_engine(e, false))
    }

    fn emit_result(&self, out: &mut dyn Write, command: &str, value: &Value) {
        if self.json {
            let _ = write_json_line(out, &json!({"type": "result", "command": command, "ok": true, "result": value}));
        }
    }

    fn report(&self, e: &CliError, command: &str, out: &mut dyn Write, err: &mut dyn Write) {
        if self.json {
            let _ = write_json_line(out, &json!({"type": "error", "command": command, "code": e.code, "message": e.message, "suggestion": e.suggestion, "exit_code": e.exit}));
        } else {
            let _ = writeln!(err, "error: {e}");
        }
    }

    fn process_events(&mut self, events: Vec<Value>, out: &mut dyn Write, err: &mut dyn Write) {
        for e in events {
            match e["type"].as_str().unwrap_or("") {
                "task_failed" => self.saw_failure = true,
                "run_finished" => {
                    self.running = false;
                    let started = e["started"].as_bool().unwrap_or(true);
                    let stopped = e["stopped"].as_bool().unwrap_or(false);
                    let snap = self.driver.snapshot();
                    let last = &snap["last_batch"];
                    let done = last["done"].as_u64().unwrap_or(0);
                    let failed = last["failed"].as_u64().unwrap_or(0);
                    let total = last["total"].as_u64().unwrap_or(0);
                    let batch_stopped = stopped || last["stopped"].as_bool().unwrap_or(false);
                    self.last_exit = if !started && !self.saw_failure {
                        EXIT_OK
                    } else if batch_stopped && done < total {
                        EXIT_STOPPED
                    } else if failed > 0 || self.saw_failure {
                        EXIT_RUN_FAILED
                    } else {
                        EXIT_OK
                    };
                }
                _ => {}
            }
            self.renderer.handle_event(&e, out, err);
        }
    }

    fn drain(&mut self, out: &mut dyn Write, err: &mut dyn Write) {
        loop {
            let ev = self.driver.poll_events(500);
            if ev.is_empty() {
                break;
            }
            self.process_events(ev, out, err);
        }
    }

    fn handle_line(&mut self, line: &str, out: &mut dyn Write, err: &mut dyn Write) -> bool {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            return true;
        }
        let tokens = match tokenize(trimmed) {
            Ok(t) if !t.is_empty() => t,
            Ok(_) => return true,
            Err(e) => {
                self.report(&CliError::usage("bad_syntax", e), "", out, err);
                return true;
            }
        };
        let cmd = tokens[0].as_str();
        let a = &tokens[1..];
        let res = self.dispatch(cmd, a, out, err);
        match res {
            Ok(keep) => keep,
            Err(e) => {
                self.report(&e, cmd, out, err);
                true
            }
        }
    }

    fn dispatch(&mut self, cmd: &str, a: &[String], out: &mut dyn Write, err: &mut dyn Write) -> Result<bool, CliError> {
        let need = |n: usize| -> Result<(), CliError> {
            if a.len() < n {
                Err(CliError::usage("missing_argument", format!("{cmd} needs at least {n} argument(s); see help")))
            } else {
                Ok(())
            }
        };
        match cmd {
            "help" | "?" => {
                if self.json {
                    self.emit_result(out, cmd, &json!({"help": HELP.trim()}));
                } else {
                    let _ = writeln!(out, "{HELP}");
                }
            }
            "template" => {
                need(1)?;
                let v = self.call(json!({"action": "select_template", "template": a[0]}))?;
                self.emit_result(out, cmd, &v);
            }
            "backend" => {
                need(1)?;
                let v = if a[0] == "auto" {
                    self.call(json!({"action": "select_backend_auto"}))?
                } else {
                    self.call(json!({"action": "select_backend", "backend": a[0]}))
                        .map_err(|e| e.explain_backend_unavailable(&a[0], false))?
                };
                self.emit_result(out, cmd, &v);
            }
            "accelerator" => {
                need(1)?;
                let choice = super::recipe::parse_accelerator(&a[0])?;
                // Friendly vendor/mode choice maps through the current
                // template's codec family; the engine still freezes and runs
                // the canonical backend key exactly like an advanced choice.
                let snap = self.driver.snapshot();
                let template_id = snap.pointer("/settings/template").and_then(Value::as_str).unwrap_or("h264-mp4");
                let template = crate::formats::template_by_id(template_id).ok_or_else(|| CliError::env("engine_protocol", format!("engine reported an unknown current template: {template_id}")))?;
                let mut args = super::recipe::RecipeArgs::default();
                args.accelerator = Some(a[0].clone());
                let v = match super::recipe::resolve_backend_choice(&args, template)? {
                    Some(key) => self.call(json!({"action": "select_backend", "backend": key}))
                        .map_err(|e| e.explain_backend_unavailable(key, choice != super::recipe::Accelerator::Auto))?,
                    None => self.call(json!({"action": "select_backend_auto"}))?,
                };
                self.emit_result(out, cmd, &v);
            }
            "quality" => {
                need(1)?;
                let v = self.call(json!({"action": "set_quality", "quality": a[0]}))?;
                self.emit_result(out, cmd, &v);
            }
            "resolution" => {
                need(1)?;
                let v = self.call(json!({"action": "set_resolution", "resolution": a[0]}))?;
                self.emit_result(out, cmd, &v);
            }
            "prores" => {
                need(1)?;
                let v = self.call(json!({"action": "set_prores_profile", "profile": a[0]}))?;
                self.emit_result(out, cmd, &v);
            }
            "audio-format" => {
                need(1)?;
                let v = self.call(json!({"action": "set_audio_format", "format": a[0]}))?;
                self.emit_result(out, cmd, &v);
            }
            "loudness" => {
                need(1)?;
                let enabled = parse_on_off(&a[0])?;
                let v = self.call(json!({"action": "set_loudness", "enabled": enabled}))?;
                self.emit_result(out, cmd, &v);
            }
            "copy-video" => {
                need(1)?;
                let enabled = parse_on_off(&a[0])?;
                let v = self.call(json!({"action": "set_copy_video_stream", "enabled": enabled}))?;
                self.emit_result(out, cmd, &v);
            }
            "target-size" => {
                need(1)?;
                let v = if a[0] == "off" {
                    self.call(json!({"action": "set_target_size", "size_mib": null}))?
                } else {
                    let n = a[0].parse::<u64>().map_err(|_| CliError::usage("bad_target_size", "target size must be whole MiB or off"))?;
                    self.call(json!({"action": "set_target_size", "size_mib": n}))?
                };
                self.emit_result(out, cmd, &v);
            }
            "kind" => {
                need(1)?;
                let v = match a[0].as_str() {
                    "convert" | "convert " => {
                        self.call(json!({"action": "set_merge_sequence", "enabled": false}))?;
                        self.call(json!({"action": "set_remux_only", "enabled": false}))?;
                        self.call(json!({"action": "set_output_content", "content": "full_video"}))?
                    }
                    "remux" => {
                        self.call(json!({"action": "set_merge_sequence", "enabled": false}))?;
                        self.call(json!({"action": "set_output_content", "content": "full_video"}))?;
                        self.call(json!({"action": "set_remux_only", "enabled": true}))?
                    }
                    "audio-only" | "audio_only" => {
                        self.call(json!({"action": "set_merge_sequence", "enabled": false}))?;
                        self.call(json!({"action": "set_remux_only", "enabled": false}))?;
                        self.call(json!({"action": "set_output_content", "content": "audio_only"}))?
                    }
                    "video-only" | "video_only" => {
                        self.call(json!({"action": "set_merge_sequence", "enabled": false}))?;
                        self.call(json!({"action": "set_remux_only", "enabled": false}))?;
                        self.call(json!({"action": "set_output_content", "content": "video_only"}))?
                    }
                    "separate" => {
                        self.call(json!({"action": "set_merge_sequence", "enabled": false}))?;
                        self.call(json!({"action": "set_remux_only", "enabled": false}))?;
                        self.call(json!({"action": "set_output_content", "content": "separate"}))?
                    }
                    "merge" => {
                        self.call(json!({"action": "set_remux_only", "enabled": false}))?;
                        self.call(json!({"action": "set_output_content", "content": "full_video"}))?;
                        self.call(json!({"action": "set_merge_sequence", "enabled": true}))?
                    }
                    other => return Err(CliError::usage("unknown_kind", format!("unknown kind: {other}")).with_suggestion("convert, remux, audio-only, video-only, separate, merge")),
                };
                self.emit_result(out, cmd, &v);
            }
            "name" => {
                need(1)?;
                let v = match a[0].as_str() {
                    "original" => {
                        self.call(json!({"action": "set_file_name_mode", "mode": "original"}))?;
                        self.call(json!({"action": "set_custom_name", "name": ""}))?
                    }
                    "random_suffix" | "random-suffix" => {
                        self.call(json!({"action": "set_file_name_mode", "mode": "random_suffix"}))?;
                        self.call(json!({"action": "set_custom_name", "name": ""}))?
                    }
                    "custom" => {
                        let name = a[1..].join(" ");
                        if name.trim().is_empty() {
                            return Err(CliError::usage("missing_custom_name", "usage: name custom <main name>"));
                        }
                        self.call(json!({"action": "set_file_name_mode", "mode": "custom"}))?;
                        self.call(json!({"action": "set_custom_name", "name": name}))?
                    }
                    other => return Err(CliError::usage("unknown_name_mode", format!("unknown name mode: {other}"))),
                };
                self.emit_result(out, cmd, &v);
            }
            "out" => {
                need(1)?;
                let raw = a.join(" ");
                let abs = std::path::absolute(&raw).map_err(|e| CliError::env("bad_output_dir", e.to_string()))?;
                let v = self.call(json!({"action": "set_output_dir", "path": abs.to_string_lossy()}))?;
                self.emit_result(out, cmd, &v);
            }
            "concurrency" => {
                need(1)?;
                let n = a[0].parse::<u32>().map_err(|_| CliError::usage("bad_concurrency", "concurrency must be an integer 1..=16"))?;
                if !(1..=16).contains(&n) {
                    return Err(CliError::usage("bad_concurrency", "concurrency must be in 1..=16"));
                }
                let v = self.call(json!({"action": "set_concurrency", "value": n}))?;
                self.emit_result(out, cmd, &v);
            }
            "add" => {
                need(1)?;
                let v = self.call(json!({"action": "add_files", "paths": a}))?;
                if !self.json {
                    let added = v["added"].as_array().cloned().unwrap_or_default();
                    let _ = writeln!(out, "Added {} draft item(s).", added.len());
                    for it in added {
                        let subs = it["subtitles"].as_array().map(|s| s.len()).unwrap_or(0);
                        let _ = writeln!(out, "  #{} {} ({subs} external subtitle(s) discovered)", it["id"], it["path"].as_str().unwrap_or(""));
                    }
                    for sk in v["skipped"].as_array().cloned().unwrap_or_default() {
                        let _ = writeln!(out, "  skipped {} ({})", sk["path"].as_str().unwrap_or(""), sk["reason"].as_str().unwrap_or(""));
                    }
                }
                self.emit_result(out, cmd, &v);
            }
            "remove" => {
                need(1)?;
                let mut ids = Vec::new();
                for x in a {
                    ids.push(parse_id(x)?);
                }
                let v = self.call(json!({"action": "remove_pending", "ids": ids}))?;
                if !self.json {
                    let _ = writeln!(out, "Removed {}.", v["removed"]);
                }
                self.emit_result(out, cmd, &v);
            }
            "clear-draft" => {
                let v = self.call(json!({"action": "clear_queue"}))?;
                self.emit_result(out, cmd, &v);
            }
            "show" => {
                let snap = self.driver.snapshot();
                if self.json {
                    self.emit_result(out, cmd, &json!({"settings": snap["settings"], "draft": snap["draft"], "tasks": snap["tasks"], "run": snap["run"]}));
                } else {
                    let _ = writeln!(out, "draft settings: {}", serde_json::to_string(&snap["settings"]).unwrap_or_default());
                    if let Some(q) = snap["queue"].as_array() {
                        let _ = writeln!(out, "draft files: {}", q.len());
                        for it in q {
                            let _ = writeln!(out, "  #{} {} extras={}", it["id"], it["path"].as_str().unwrap_or(""), serde_json::to_string(&it["extras"]).unwrap_or_default());
                        }
                    }
                }
            }
            "probe" => {
                need(1)?;
                let v = if let Ok(id) = a[0].parse::<u64>() {
                    self.call(json!({"action": "probe_clip", "id": id}))?
                } else {
                    let ff = super::driver::default_ffmpeg().ok_or_else(|| CliError::env("ffmpeg_unavailable", "FFmpeg is not available"))?;
                    let meta = probe_clip(&ff, &a[0]).map_err(|e| CliError::env("clip_meta_unavailable", e))?;
                    json!({"path": a[0], "duration_sec": meta.duration_sec, "fps": meta.fps, "width": meta.width, "height": meta.height, "total_frames": meta.total_frames})
                };
                if !self.json {
                    let _ = writeln!(out, "{}", serde_json::to_string_pretty(&v).unwrap_or_default());
                }
                self.emit_result(out, cmd, &v);
            }
            "trim" => {
                need(2)?;
                let id = parse_id(&a[0])?;
                let (s, e) = a[1].split_once("..").ok_or_else(|| CliError::usage("bad_trim", "usage: trim <draft-id> START..END (inclusive frames)"))?;
                let start = s.parse::<u64>().map_err(|_| CliError::usage("bad_trim", "start frame must be a non-negative integer"))?;
                let end = e.parse::<u64>().map_err(|_| CliError::usage("bad_trim", "end frame must be a non-negative integer"))?;
                if start > end {
                    return Err(CliError::usage("bad_trim", "start frame must not be after end frame"));
                }
                let snap = self.driver.snapshot();
                let path = snap["queue"].as_array().and_then(|q| q.iter().find(|i| i["id"].as_u64() == Some(id))).and_then(|i| i["path"].as_str()).ok_or_else(|| CliError::usage("unknown_draft_item", format!("no draft item #{id}")))?;
                let ff = super::driver::default_ffmpeg().ok_or_else(|| CliError::env("ffmpeg_unavailable", "FFmpeg is not available"))?;
                let meta = probe_clip(&ff, path).map_err(|e| CliError::env("clip_meta_unavailable", e))?;
                if end >= meta.total_frames {
                    return Err(CliError::usage("trim_out_of_range", format!("end frame {end} is outside the source (last frame is {})", meta.total_frames.saturating_sub(1))));
                }
                let v = self.call(json!({"action": "set_trim", "id": id, "start_frame": start, "end_frame": end, "fps": meta.fps}))?;
                self.emit_result(out, cmd, &v);
            }
            "untrim" => {
                need(1)?;
                let id = parse_id(&a[0])?;
                let v = self.call(json!({"action": "clear_trim", "id": id}))?;
                self.emit_result(out, cmd, &v);
            }
            "subtitles" => {
                need(2)?;
                let id = parse_id(&a[0])?;
                let v = self.call(json!({"action": "set_subtitles", "id": id, "paths": &a[1..]}))?;
                self.emit_result(out, cmd, &v);
            }
            "burn" => {
                need(2)?;
                let id = parse_id(&a[0])?;
                let enabled = parse_on_off(&a[1])?;
                let v = self.call(json!({"action": "set_subtitle_burn", "id": id, "enabled": enabled}))?;
                self.emit_result(out, cmd, &v);
            }
            "subtitle-style" => {
                need(2)?;
                let id = parse_id(&a[0])?;
                let v = self.call(json!({"action": "set_subtitle_style", "id": id, "style": a[1]}))?;
                self.emit_result(out, cmd, &v);
            }
            "remove-subtitles" => {
                need(2)?;
                let id = parse_id(&a[0])?;
                let mut ord = Vec::new();
                for x in &a[1..] {
                    ord.push(x.parse::<usize>().map_err(|_| CliError::usage("bad_subtitle_ordinal", format!("bad ordinal {x}")))?);
                }
                let v = self.call(json!({"action": "set_removed_subtitles", "id": id, "ordinals": ord}))?;
                self.emit_result(out, cmd, &v);
            }
            "subs" => {
                need(3)?;
                let id = parse_id(&a[1])?;
                match a[0].as_str() {
                    "list" => {
                        let v = self.call(json!({"action": "list_embedded_subtitles", "id": id}))?;
                        if !self.json {
                            let _ = writeln!(out, "{}", serde_json::to_string_pretty(&v["streams"]).unwrap_or_default());
                        }
                        self.emit_result(out, cmd, &v);
                    }
                    "extract" => {
                        let mut ordinal: Option<u64> = None;
                        let mut out_dir: Option<String> = None;
                        let mut i = 2;
                        while i < a.len() {
                            match a[i].as_str() {
                                "--stream" => {
                                    i += 1;
                                    let raw = a.get(i).ok_or_else(|| CliError::usage("missing_value", "--stream needs a number"))?;
                                    ordinal = Some(raw.parse::<u64>().map_err(|_| CliError::usage("bad_subtitle_ordinal", "stream must be a non-negative integer"))?);
                                }
                                "--out" => {
                                    i += 1;
                                    let raw = a.get(i).ok_or_else(|| CliError::usage("missing_value", "--out needs a directory"))?;
                                    out_dir = Some(raw.clone());
                                }
                                other => return Err(CliError::usage("unknown_option", format!("unknown subs extract option: {other}"))),
                            }
                            i += 1;
                        }
                        let ordinal = ordinal.ok_or_else(|| CliError::usage("missing_option", "subs extract needs --stream N"))?;
                        // --out is one-off: pass an explicit destination to the
                        // engine without touching the draft's output directory.
                        let action = match out_dir {
                            Some(dir) => {
                                let abs = std::path::absolute(&dir).map_err(|e| CliError::env("bad_output_dir", e.to_string()))?;
                                json!({"action": "extract_subtitle", "id": id, "ordinal": ordinal, "out_dir": abs.to_string_lossy()})
                            }
                            None => json!({"action": "extract_subtitle", "id": id, "ordinal": ordinal}),
                        };
                        let v = self.call(action)?;
                        if !self.json {
                            let _ = writeln!(out, "Extracted {} ({} bytes)", v["path"].as_str().unwrap_or(""), v["bytes"]);
                        }
                        self.emit_result(out, cmd, &v);
                    }
                    other => return Err(CliError::usage("unknown_subcommand", format!("unknown subs subcommand: {other} (list|extract)"))),
                }
            }
            "enqueue" => {
                let v = self.call(json!({"action": "tasks.enqueue"}))?;
                if !self.json {
                    let _ = writeln!(out, "Enqueued task #{} ({}, {} input(s)).", v["task"]["id"], v["task"]["kind"].as_str().unwrap_or(""), v["task"]["inputs"].as_array().map(|x| x.len()).unwrap_or(0));
                }
                self.emit_result(out, cmd, &v);
            }
            "tasks" => {
                let snap = self.driver.snapshot();
                let tasks = snap["tasks"].clone();
                if !self.json {
                    if tasks.as_array().map(|x| x.is_empty()).unwrap_or(true) {
                        let _ = writeln!(out, "No sealed tasks.");
                    }
                    for t in tasks.as_array().cloned().unwrap_or_default() {
                        let id = t["id"].as_u64().unwrap_or(0);
                        let mark = if t["checked"].as_bool().unwrap_or(false) { "[x]" } else { "[ ]" };
                        let comp = if t["completion"].is_object() { format!(" done={} failed={}", t["completion"]["done"], t["completion"]["failed"]) } else { String::new() };
                        let _ = writeln!(out, "  #{id} {mark} {:<10} {:<12} {} input(s){comp}", t["kind"].as_str().unwrap_or(""), t["state"].as_str().unwrap_or(""), t["inputs"].as_array().map(|x| x.len()).unwrap_or(0));
                    }
                }
                self.emit_result(out, cmd, &json!({"tasks": tasks}));
            }
            "task" => {
                need(2)?;
                let id = parse_id(&a[1])?;
                match a[0].as_str() {
                    "show" | "get" => {
                        let v = self.call(json!({"action": "tasks.get", "id": id}))?;
                        if !self.json {
                            let _ = writeln!(out, "{}", serde_json::to_string_pretty(&v["task"]).unwrap_or_default());
                        }
                        self.emit_result(out, cmd, &v);
                    }
                    "remove" | "drop" => {
                        let v = self.call(json!({"action": "tasks.remove", "ids": [id]}))?;
                        if !self.json {
                            let _ = writeln!(out, "Removed task(s): {}", v["removed"]);
                        }
                        self.emit_result(out, cmd, &v);
                    }
                    other => return Err(CliError::usage("unknown_subcommand", format!("unknown task subcommand: {other} (show|remove)"))),
                }
            }
            "check" => {
                need(1)?;
                let v = match a[0].as_str() {
                    "all" => self.call(json!({"action": "tasks.select_all", "checked": true}))?,
                    "none" => self.call(json!({"action": "tasks.select_all", "checked": false}))?,
                    raw => {
                        let id = parse_id(raw)?;
                        let state = a.get(1).map(|s| s.as_str()).unwrap_or("on");
                        let checked = parse_on_off(state)?;
                        self.call(json!({"action": "tasks.set_checked", "ids": [id], "checked": checked}))?
                    }
                };
                self.emit_result(out, cmd, &v);
            }
            "move" => {
                need(2)?;
                let id = parse_id(&a[0])?;
                let to = a[1].parse::<u64>().map_err(|_| CliError::usage("bad_position", "position must be a non-negative integer"))?;
                let v = self.call(json!({"action": "tasks.move", "id": id, "to": to}))?;
                self.emit_result(out, cmd, &v);
            }
            "tasks-clear" => {
                let v = self.call(json!({"action": "tasks.clear"}))?;
                self.emit_result(out, cmd, &v);
            }
            "edit" => {
                need(1)?;
                let id = parse_id(&a[0])?;
                let v = self.call(json!({"action": "tasks.begin_edit", "id": id}))?;
                self.editing = Some(id);
                if !self.json {
                    let _ = writeln!(out, "Editing frozen task #{id} as a working copy. Use recipe commands, then `save` or `cancel`.");
                }
                self.emit_result(out, cmd, &v);
            }
            "save" => {
                let Some(id) = self.editing else {
                    return Err(CliError::usage("not_editing", "no task is being edited"));
                };
                let v = self.call(json!({"action": "tasks.update_snapshot", "id": id}))?;
                self.editing = None;
                if !self.json {
                    let _ = writeln!(out, "Saved task #{id}; it is queued again for the next start.");
                }
                self.emit_result(out, cmd, &v);
            }
            "cancel" => {
                if self.editing.is_none() {
                    return Err(CliError::usage("not_editing", "no task is being edited"));
                }
                let v = self.call(json!({"action": "tasks.cancel_edit"}))?;
                self.editing = None;
                self.emit_result(out, cmd, &v);
            }
            "start" => {
                let v = if a.is_empty() {
                    self.call(json!({"action": "start"}))?
                } else {
                    let mut ids = Vec::new();
                    for x in a {
                        ids.push(parse_id(x)?);
                    }
                    self.call(json!({"action": "start", "task_ids": ids}))?
                };
                if matches!(v["lifecycle"].as_str(), Some("running") | Some("lifecycle_running")) {
                    self.running = true;
                    self.saw_failure = false;
                    self.last_exit = 0;
                } else if !self.json {
                    let _ = writeln!(out, "No batch started; see the log above or `tasks` for the outcome.");
                }
                self.emit_result(out, cmd, &v);
            }
            "pause" => {
                let v = self.call(json!({"action": "pause"}))?;
                self.emit_result(out, cmd, &v);
            }
            "resume" => {
                let v = self.call(json!({"action": "resume"}))?;
                self.emit_result(out, cmd, &v);
            }
            "stop" => {
                let v = self.call(json!({"action": "stop"}))?;
                self.emit_result(out, cmd, &v);
            }
            "status" | "watch" => {
                let snap = self.driver.snapshot();
                if self.json {
                    self.emit_result(out, cmd, &json!({"run": snap["run"], "tasks": snap["tasks"]}));
                } else {
                    let _ = writeln!(out, "state: {}", snap.pointer("/run/lifecycle").and_then(Value::as_str).unwrap_or("unknown"));
                    for f in snap.pointer("/run/files").and_then(Value::as_array).cloned().unwrap_or_default() {
                        let _ = writeln!(out, "  file #{}: {} pct={} eta={}", f["id"], f["state"].as_str().unwrap_or(""), f["pct"], f["eta"]);
                    }
                    for t in snap["tasks"].as_array().cloned().unwrap_or_default() {
                        let _ = writeln!(out, "  task #{}: {} checked={}", t["id"], t["state"].as_str().unwrap_or(""), t["checked"]);
                    }
                }
            }
            "wait" => {
                if !self.running {
                    if !self.json {
                        let _ = writeln!(out, "No active run.");
                    } else {
                        self.emit_result(out, cmd, &json!({"waiting": false, "finished": true, "exit_code": self.last_exit}));
                    }
                } else {
                    // Block this command until this run actually finishes.
                    // Events keep streaming meanwhile; queued input waits.
                    while self.running {
                        if super::run::take_interrupted() {
                            let _ = self.call(json!({"action": "stop"}));
                        }
                        let events = self.driver.wait_events(Duration::from_millis(80));
                        self.process_events(events, out, err);
                    }
                    self.emit_result(out, cmd, &json!({"waiting": true, "finished": true, "exit_code": self.last_exit}));
                }
            }
            "log" => {
                if a.first().map(|s| s.as_str()) == Some("clear") {
                    let v = self.call(json!({"action": "clear_log"}))?;
                    self.emit_result(out, cmd, &v);
                } else if self.json {
                    self.emit_result(out, cmd, &json!({"logs": "streamed as event objects on this channel"}));
                } else {
                    let _ = writeln!(out, "Log lines are printed as they happen; use `status` for a live summary.");
                }
            }
            "redetect" => {
                let v = self.call(json!({"action": "redetect_encoders"}))?;
                self.emit_result(out, cmd, &v);
            }
            "clear-log" => {
                let v = self.call(json!({"action": "clear_log"}))?;
                self.emit_result(out, cmd, &v);
            }
            "requeue-failed" => {
                return Err(CliError::usage("use_edit", "failed inputs stay in their completed task slot; use `edit <task-id>`, change the recipe if needed, then `save` and `start` to rerun that task").with_suggestion("tasks; edit <id>; save; start"));
            }
            "quit" | "exit" => {
                let force = a.first().map(|s| s.as_str()) == Some("--force");
                if self.running {
                    if !force {
                        let _ = writeln!(err, "A run is active. Use `stop` or `wait`, or `quit --force` to stop it and clean up.");
                        return Ok(true);
                    }
                    let _ = self.call(json!({"action": "stop"}));
                    self.force_quit = true;
                    self.emit_result(out, cmd, &json!({"stopping": true}));
                    return Ok(true);
                }
                return Ok(false);
            }
            other => {
                return Err(CliError::usage("unknown_command", format!("unknown command: {other}")).with_suggestion("help"));
            }
        }
        Ok(true)
    }
}

pub const HELP: &str = "\
Draft recipe:
  template <id>              quality <high|medium|low>
  accelerator <auto|nvidia|amd|intel|cpu>   friendly encoder choice; omit/auto is recommended
  backend <exact-key|auto>                  advanced exact key for scripts/agents
                                            (set template first; accelerator maps per codec)
  resolution <key>           prores <profile>           kind <convert|remux|audio-only|video-only|separate|merge>
  audio-format <fmt>         loudness <on|off>          copy-video <on|off>
  target-size <MiB|off>      name <original|random_suffix|custom [label]>   out <dir>
  concurrency <1..16>        show
Draft files (ids from `add`):
  add <path>...              remove <id>...             clear-draft
  probe <id|path>            trim <id> START..END       untrim <id>
  subtitles <id> <path>...   burn <id> <on|off>         subtitle-style <id> <auto|unified>
  remove-subtitles <id> N... subs list <id>             subs extract <id> --stream N [--out DIR]
Sealed task queue:
  enqueue                    tasks                      task show <id>            task remove <id>
  check all|none|<id> <on|off>   move <id> <position>   tasks-clear
  edit <id> ... save|cancel
Run control:
  start [task-id...]         pause                      resume                    stop
  status | watch             wait                       log [clear]               redetect
  help                       quit [--force]
Quote paths with spaces using double quotes. Backslashes in Windows paths are literal.
Pausing freezes live FFmpeg children in this process only; it is not a checkpoint and does not release memory.";

pub fn run_session(raw_args: &[String], out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let mut json = false;
    let mut lang: Option<String> = None;
    let mut i = 0;
    while i < raw_args.len() {
        match raw_args[i].as_str() {
            "--json" => json = true,
            "--lang" => {
                i += 1;
                if i >= raw_args.len() {
                    let _ = writeln!(err, "error: --lang needs a value");
                    return EXIT_USAGE;
                }
                lang = Some(raw_args[i].clone());
            }
            other => {
                let _ = writeln!(err, "error: unknown session option: {other}");
                return EXIT_USAGE;
            }
        }
        i += 1;
    }
    // Ctrl+C/Ctrl+Break requests an orderly engine stop, exactly like `run`;
    // dropping the guard restores the console handler on every return path.
    let _ctrl = super::run::CtrlGuard::install();
    let mut driver = match Driver::open() {
        Ok(d) => d,
        Err(e) => {
            let _ = writeln!(err, "error: {e}");
            return e.exit;
        }
    };
    if let Some(l) = &lang {
        if let Err(e) = driver.call(json!({"action": "set_language", "language": l})) {
            let _ = writeln!(err, "error: {}: {}", e.code, e.message);
            return EXIT_USAGE;
        }
    }
    let active_lang = lang.as_deref().and_then(crate::i18n::Lang::from_key)
        .or_else(|| driver.snapshot()["settings"]["language"].as_str().and_then(crate::i18n::Lang::from_key))
        .unwrap_or(crate::i18n::Lang::En);
    let mut repl = Repl {
        driver,
        renderer: Renderer::new(json, false, false).with_lang(active_lang),
        json,
        running: false,
        force_quit: false,
        editing: None,
        saw_failure: false,
        last_exit: EXIT_OK,
    };
    let (tx, rx) = mpsc::channel::<String>();
    std::thread::spawn(move || {
        let stdin = std::io::stdin();
        loop {
            let mut line = String::new();
            match stdin.read_line(&mut line) {
                Ok(0) | Err(_) => break,
                Ok(_) => {
                    if tx.send(line).is_err() {
                        break;
                    }
                }
            }
        }
    });
    let tty = std::io::stdin().is_terminal() && !json;
    if tty {
        let _ = write!(out, "anque> ");
        let _ = out.flush();
    }
    let mut control_closed = false;
    loop {
        if !repl.running && control_closed {
            break;
        }
        if super::run::take_interrupted() {
            if repl.running {
                // The handler only sets a flag; the engine performs stop and
                // cleanup so frozen FFmpeg children are never orphaned.
                let _ = repl.call(json!({"action": "stop"}));
            } else {
                // Idle interactive Ctrl+C ends the session with the last
                // run's exit status (0 when nothing ran).
                break;
            }
        }
        if !control_closed {
            enum Incoming {
                Line(String),
                Empty,
                Closed,
            }
            // Always poll with a timeout, even while idle, so Ctrl+C is
            // observed promptly instead of blocking forever on stdin.
            let received = match rx.recv_timeout(Duration::from_millis(60)) {
                Ok(line) => Incoming::Line(line),
                Err(mpsc::RecvTimeoutError::Timeout) => Incoming::Empty,
                Err(mpsc::RecvTimeoutError::Disconnected) => Incoming::Closed,
            };
            match received {
                Incoming::Line(line) => {
                    let keep = repl.handle_line(&line, out, err);
                    repl.drain(out, err);
                    if !keep && !repl.running {
                        break;
                    }
                }
                Incoming::Empty => {}
                Incoming::Closed => {
                    if repl.running {
                        control_closed = true;
                    } else {
                        break;
                    }
                }
            }
        }
        if repl.running {
            let ev = repl.driver.wait_events(Duration::from_millis(60));
            if !ev.is_empty() {
                repl.process_events(ev, out, err);
                repl.drain(out, err);
            }
            if !repl.running && repl.force_quit {
                break;
            }
            if !repl.running && control_closed {
                break;
            }
            if !repl.running && tty && !repl.force_quit {
                let _ = write!(out, "anque> ");
                let _ = out.flush();
            }
        }
        if repl.force_quit && !repl.running {
            break;
        }
    }
    repl.driver.shutdown();
    repl.last_exit
}
