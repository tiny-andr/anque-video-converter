//! Foreground `run`: freeze one task from recipe flags, execute it through the
//! headless engine, stream progress/NDJSON, accept stdin controls, summarize.

use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, TryRecvError};
use std::time::Duration;

use serde_json::{json, Value};

use super::driver::Driver;
use super::error::{CliError, EXIT_OK, EXIT_RUN_FAILED, EXIT_STOPPED};
use super::recipe::{self, RecipeArgs};
use super::render::{write_json_line, Renderer};

static INTERRUPTED: AtomicBool = AtomicBool::new(false);

#[cfg(windows)]
pub(super) struct CtrlGuard;

#[cfg(windows)]
unsafe extern "system" fn ctrl_handler(_ctrl_type: u32) -> i32 {
    INTERRUPTED.store(true, Ordering::SeqCst);
    1
}

#[cfg(windows)]
impl CtrlGuard {
    pub(super) fn install() -> Self {
        INTERRUPTED.store(false, Ordering::SeqCst);
        unsafe {
            let _ = windows_sys::Win32::System::Console::SetConsoleCtrlHandler(Some(ctrl_handler), 1);
        }
        CtrlGuard
    }
}

/// Consume one Ctrl+C/Ctrl+Break request for the foreground `run` or `session`
/// loop, which turns it into an orderly engine stop.
pub(super) fn take_interrupted() -> bool {
    INTERRUPTED.swap(false, Ordering::SeqCst)
}

#[cfg(windows)]
impl Drop for CtrlGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = windows_sys::Win32::System::Console::SetConsoleCtrlHandler(Some(ctrl_handler), 0);
        }
    }
}

#[cfg(not(windows))]
pub(super) struct CtrlGuard;
#[cfg(not(windows))]
impl CtrlGuard {
    pub(super) fn install() -> Self {
        CtrlGuard
    }
}
#[cfg(not(windows))]
pub(super) fn take_interrupted() -> bool {
    false
}

fn spawn_stdin_controls() -> mpsc::Receiver<String> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let stdin = std::io::stdin();
        loop {
            let mut line = String::new();
            match stdin.read_line(&mut line) {
                Ok(0) | Err(_) => break,
                Ok(_) => {
                    let cmd = line.trim().to_ascii_lowercase();
                    if cmd.is_empty() {
                        continue;
                    }
                    if tx.send(cmd).is_err() {
                        break;
                    }
                }
            }
        }
        // EOF just closes the control channel: a non-interactive run with
        // redirected stdin must continue to completion.
    });
    rx
}

fn print_status(driver: &Driver, renderer: &Renderer, out: &mut dyn Write, err: &mut dyn Write) {
    let snap = driver.snapshot();
    if renderer.json {
        let status = json!({"type": "status", "run": snap["run"], "tasks": snap["tasks"]});
        let _ = write_json_line(out, &status);
        return;
    }
    let target: &mut dyn Write = if renderer.events_to_stderr { err } else { out };
    let _ = writeln!(target, "state: {}", snap.pointer("/run/lifecycle").and_then(Value::as_str).unwrap_or("unknown"));
    if let Some(files) = snap.pointer("/run/files").and_then(Value::as_array) {
        for f in files {
            let id = f["id"].as_u64().unwrap_or(0);
            let state = f["state"].as_str().unwrap_or("");
            let pct = f["pct"].as_f64().map(|p| format!(" {:.0}%", p * 100.0)).unwrap_or_default();
            let _ = writeln!(target, "  {}: {state}{pct}", renderer.path_of(id));
        }
    }
}

fn summary_for(snapshot: &Value, task_id: u64, stopped: bool) -> Value {
    let task = snapshot["tasks"].as_array().and_then(|a| a.iter().find(|t| t["id"].as_u64() == Some(task_id)));
    let mut inputs: Vec<Value> = task.and_then(|t| t["inputs"].as_array()).cloned().unwrap_or_default();
    let merge = task.map(|t| t.pointer("/params/merge_sequence").and_then(Value::as_bool).unwrap_or(false)).unwrap_or(false);
    if merge {
        // Ordered merge joins every segment into one deliverable (slot 0).
        inputs.truncate(1);
    }
    let completed: Vec<Value> = snapshot["completed"].as_array().cloned().unwrap_or_default();
    let mut outputs = Vec::new();
    let mut done = 0u64;
    let mut failed = 0u64;
    for input in &inputs {
        let id = input["id"].as_u64().unwrap_or(0);
        let path = input["path"].as_str().unwrap_or("").to_string();
        // New engine records are prepended, so the first match is the newest.
        let rec = completed.iter().find(|c| c["id"].as_u64() == Some(id) && c["task_id"].as_u64() == Some(task_id));
        match rec {
            Some(c) if c["status"].as_str() == Some("done") => {
                done += 1;
                outputs.push(json!({"input": path, "status": "done", "final_path": c["final_path"], "sidecar_path": c["sidecar_path"]}));
            }
            Some(c) => {
                failed += 1;
                outputs.push(json!({"input": path, "status": "failed", "detail": c["detail"], "error": c["error"]}));
            }
            None => {
                outputs.push(json!({"input": path, "status": "not_finished"}));
            }
        }
    }
    let total = inputs.len() as u64;
    let completed_state = task.map(|t| t["state"] == "completed").unwrap_or(false);
    let exit_code = if stopped && done < total {
        EXIT_STOPPED
    } else if failed > 0 || !completed_state {
        if done == 0 && total > 0 && !completed_state {
            EXIT_STOPPED
        } else {
            EXIT_RUN_FAILED
        }
    } else {
        EXIT_OK
    };
    json!({
        "type": "summary",
        "ok": exit_code == EXIT_OK,
        "exit_code": exit_code,
        "task_id": task_id,
        "done": done,
        "failed": failed,
        "total": total,
        "stopped": stopped,
        "outputs": outputs,
    })
}

fn print_summary(summary: &Value, out: &mut dyn Write) {
    let outputs = summary["outputs"].as_array().cloned().unwrap_or_default();
    let _ = writeln!(out, "Task #{}: {} succeeded, {} failed, {} total", summary["task_id"], summary["done"], summary["failed"], summary["total"]);
    for o in outputs {
        match o["status"].as_str().unwrap_or("") {
            "done" => {
                let _ = writeln!(out, "  output: {}", o["final_path"].as_str().unwrap_or("?"));
                if let Some(s) = o["sidecar_path"].as_str() {
                    let _ = writeln!(out, "  audio:  {s}");
                }
            }
            "failed" => {
                let human = o.pointer("/error/human").and_then(Value::as_str).unwrap_or("failed");
                let _ = writeln!(out, "  failed: {}: {human}", o["input"].as_str().unwrap_or("?"));
            }
            "not_finished" => {
                let _ = writeln!(out, "  not finished: {}", o["input"].as_str().unwrap_or("?"));
            }
            _ => {}
        }
    }
}

pub fn run_recipe(raw_args: &[String], out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    // Detect the output mode before parsing so even an unknown option after
    // --json is reported as a machine-readable NDJSON error on stdout.
    let wants_json = raw_args.iter().take_while(|a| a.as_str() != "--").any(|a| a == "--json");
    let args = match recipe::parse_recipe_args(raw_args) {
        Ok(a) => a,
        Err(e) => return report_error(&e, wants_json, out, err),
    };
    let json = args.json;
    match execute(&args, out, err) {
        Ok(code) => code,
        Err(e) => report_error(&e, json, out, err),
    }
}

fn report_error(e: &CliError, json: bool, out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    if json {
        let _ = write_json_line(out, &json!({"type": "error", "code": e.code, "message": e.message, "suggestion": e.suggestion, "exit_code": e.exit}));
    } else {
        let _ = writeln!(err, "error: {e}");
    }
    e.exit
}

/// The engine reports an unavailable explicit encoder as a generic trial
/// failure. Keep the stable error code, but explain it in the vocabulary the
/// caller actually used: a friendly accelerator label, or the advanced key.
fn annotate_backend_failure(err: CliError, args: &RecipeArgs, plan: &recipe::ResolvedRun) -> CliError {
    if err.code != "backend_unavailable" {
        return err;
    }
    let Some(key) = plan.params.get("backend").and_then(Value::as_str) else {
        return err;
    };
    let friendly = args
        .accelerator
        .as_deref()
        .and_then(recipe::Accelerator::parse)
        .map(|a| a != recipe::Accelerator::Auto)
        .unwrap_or(false);
    if friendly || args.backend.is_some() {
        err.explain_backend_unavailable(key, friendly)
    } else {
        err
    }
}

fn execute(args: &RecipeArgs, out: &mut dyn Write, err: &mut dyn Write) -> Result<i32, CliError> {
    // Install the console handler before any probe/FFmpeg child exists so a
    // Ctrl+C during preflight never leaves an unmanaged child behind.
    let _ctrl = CtrlGuard::install();
    let plan = recipe::resolve_run(args)?;
    let mut driver = Driver::open()?;
    if let Some(lang) = &plan.lang {
        driver.call(json!({"action": "set_language", "language": lang})).map_err(|e| CliError::from_engine(e, false))?;
    }
    if let Some(n) = plan.concurrency {
        driver.call(json!({"action": "set_concurrency", "value": n})).map_err(|e| CliError::from_engine(e, false))?;
    }
    let enq = driver
        .call(json!({
            "action": "tasks.enqueue",
            "paths": plan.paths,
            "params": plan.params,
            "extras": plan.extras,
        }))
        .map_err(|e| annotate_backend_failure(CliError::from_engine(e, false), args, &plan))?;
    let task = enq["task"].clone();
    let task_id = task["id"].as_u64().ok_or_else(|| CliError::env("engine_protocol", "enqueue response had no task id"))?;

    if plan.dry_run {
        if plan.json {
            write_json_line(out, &json!({"type": "plan", "dry_run": true, "task": task}))?;
        } else {
            writeln!(out, "Dry run: task #{task_id} was frozen; nothing was encoded.").map_err(|e| CliError::env("output_failed", e.to_string()))?;
            writeln!(out, "{}", serde_json::to_string_pretty(&task).unwrap_or_default()).map_err(|e| CliError::env("output_failed", e.to_string()))?;
        }
        return Ok(EXIT_OK);
    }

    let mut snap = driver.snapshot();
    let lang = snap["settings"]["language"].as_str().and_then(crate::i18n::Lang::from_key).unwrap_or(crate::i18n::Lang::En);
    let mut renderer = Renderer::new(plan.json, plan.quiet, true).with_lang(lang);
    renderer.learn_snapshot(&snap);
    // Discard events emitted during setup; the run's own stream starts now.
    driver.drain();
    let _ = &mut snap;
    let controls = spawn_stdin_controls();
    driver
        .call(json!({"action": "start", "task_ids": [task_id]}))
        .map_err(|e| CliError::from_engine(e, false))?;

    let mut finished = false;
    let mut stopped = false;
    let mut stop_requested = false;
    let mut control_closed = false;
    while !finished {
        if take_interrupted() && !stop_requested {
            stop_requested = true;
            let _ = driver.call(json!({"action": "stop"}));
        }
        if !control_closed {
            loop {
                match controls.try_recv() {
                    Ok(cmd) => match cmd.as_str() {
                        "pause" => {
                            if let Err(e) = driver.call(json!({"action": "pause"})) {
                                let _ = writeln!(err, "pause: {}", e.message);
                            }
                        }
                        "resume" => {
                            if let Err(e) = driver.call(json!({"action": "resume"})) {
                                let _ = writeln!(err, "resume: {}", e.message);
                            }
                        }
                        "stop" => {
                            if !stop_requested {
                                stop_requested = true;
                                if let Err(e) = driver.call(json!({"action": "stop"})) {
                                    let _ = writeln!(err, "stop: {}", e.message);
                                }
                            }
                        }
                        "status" => print_status(&driver, &renderer, out, err),
                        other => {
                            if !plan.json {
                                let _ = writeln!(err, "unknown control: {other} (use pause, resume, stop, status)");
                            }
                        }
                    },
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        control_closed = true;
                        break;
                    }
                }
            }
        }
        let events = driver.wait_events(Duration::from_millis(80));
        if events.is_empty() && matches!(driver.lifecycle().as_str(), "stopped" | "lifecycle_stopped") {
            // Defensive: normally run_finished is already in the ring.
            let s = driver.snapshot();
            if matches!(s.pointer("/run/lifecycle").and_then(Value::as_str), Some("stopped") | Some("lifecycle_stopped")) {
                let ev = driver.drain();
                for e in ev {
                    if e["type"] == "run_finished" {
                        stopped = e["stopped"].as_bool().unwrap_or(false);
                        finished = true;
                    }
                    renderer.handle_event(&e, out, err);
                }
                if !finished {
                    finished = true;
                }
            }
        }
        for e in events {
            if e["type"] == "run_finished" {
                finished = true;
                stopped = e["stopped"].as_bool().unwrap_or(false);
            }
            renderer.handle_event(&e, out, err);
        }
    }
    // Flush any trailing cleanup logs.
    for e in driver.drain() {
        renderer.handle_event(&e, out, err);
    }
    let snap = driver.snapshot();
    let summary = summary_for(&snap, task_id, stopped);
    let code = summary["exit_code"].as_i64().unwrap_or(EXIT_RUN_FAILED as i64) as i32;
    if plan.json {
        write_json_line(out, &summary)?;
    } else {
        print_summary(&summary, out);
    }
    Ok(code)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summary_uses_newest_completed_record_for_each_input() {
        // Engine records are newest-first: a rerun prepends a replacement.
        let snapshot = json!({
            "tasks": [{
                "id": 7,
                "state": "completed",
                "params": {"merge_sequence": false},
                "inputs": [{"id": 10, "path": "clip.mp4"}]
            }],
            "completed": [
                {"id": 10, "task_id": 7, "status": "done", "final_path": "fresh.mp4"},
                {"id": 10, "task_id": 7, "status": "failed"}
            ]
        });
        let summary = summary_for(&snapshot, 7, false);
        assert_eq!(summary["done"], 1);
        assert_eq!(summary["failed"], 0);
        assert_eq!(summary["outputs"][0]["final_path"], "fresh.mp4");
    }

    #[cfg(windows)]
    #[test]
    fn console_ctrl_handler_claims_the_event_and_requests_orderly_stop() {
        let guard = CtrlGuard::install();
        // The handler must return TRUE (handled) and never terminate inline:
        // the session/run event loops perform engine stop and child cleanup.
        assert_eq!(unsafe { ctrl_handler(0) }, 1);
        assert!(take_interrupted(), "handler records a pending stop request");
        assert!(!take_interrupted(), "the request is consumed once by the event loop");
        drop(guard);
    }

    #[test]
    fn unavailable_encoder_from_engine_is_explained_in_callers_terms() {
        let plan = recipe::ResolvedRun {
            kind: recipe::Kind::Convert,
            params: json!({"backend": "hevc_amd"}),
            extras: Vec::new(),
            paths: Vec::new(),
            concurrency: None,
            json: true,
            quiet: true,
            dry_run: true,
            lang: None,
        };
        let generic = || CliError::env("backend_unavailable", "encoder could not be started");
        let friendly_args = RecipeArgs { accelerator: Some("AMD".into()), ..RecipeArgs::default() };
        let explained = annotate_backend_failure(generic(), &friendly_args, &plan);
        assert_eq!((explained.exit, explained.code.as_str()), (3, "backend_unavailable"));
        assert_eq!(explained.message, "AMD GPU (AMF) could not be started for H.265 on this PC; nothing was encoded.");
        assert!(explained.suggestion.as_deref().unwrap_or("").contains("omit --accelerator"));

        let raw_args = RecipeArgs { backend: Some("hevc_amd".into()), ..RecipeArgs::default() };
        let advanced = annotate_backend_failure(generic(), &raw_args, &plan);
        assert!(advanced.message.contains("hevc_amd") && advanced.message.contains("nothing was encoded"), "{}", advanced.message);

        // Automatic choice failures and unrelated errors keep their original text.
        let auto_args = RecipeArgs { accelerator: Some("auto".into()), ..RecipeArgs::default() };
        assert_eq!(annotate_backend_failure(generic(), &auto_args, &plan).message, "encoder could not be started");
        let other = annotate_backend_failure(CliError::env("no_encoder", "nothing works"), &friendly_args, &plan);
        assert_eq!(other.message, "nothing works");
    }

    #[test]
    fn run_parse_errors_honor_json_mode_on_stdout() {
        let raw = vec!["--json".to_string(), "--definitely-bogus".to_string()];
        let mut out = Vec::new();
        let mut err = Vec::new();
        let code = run_recipe(&raw, &mut out, &mut err);
        assert_eq!(code, 2);
        let text = String::from_utf8(out).unwrap();
        let value: Value = serde_json::from_str(text.lines().next().expect("one JSON error line")).unwrap();
        assert_eq!(value["type"], "error");
        assert_eq!(value["exit_code"], 2);
        assert!(err.is_empty(), "JSON mode must not leak a human error on stderr");
    }
}
