//! Real FFmpeg end-to-end tests for the shipped executable's headless CLI.
//! Run with:
//!   cargo test --offline --locked --test cli_e2e -- --ignored --test-threads=1
//! All fixtures and outputs live under the git-ignored tmp/ and are removed.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anque_video_converter::ffmpeg::{count_audio_samples, count_video_frames};

fn manifest() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn exe() -> &'static str {
    env!("CARGO_BIN_EXE_anque_video_converter")
}

fn ffmpeg() -> String {
    let path = manifest().join("vendor").join("ffmpeg").join("ffmpeg.exe");
    assert!(path.is_file(), "bundled/vendor FFmpeg missing at {path:?}");
    path.to_string_lossy().into_owned()
}

fn scratch(label: &str) -> PathBuf {
    let dir = manifest().join("tmp").join(format!("cli-e2e-cargo-{label}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn make_sample(dir: &Path) -> PathBuf {
    let path = dir.join("source clip.mp4");
    let status = Command::new(ffmpeg())
        .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc2=s=320x180:r=25", "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000", "-t", "3", "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-c:a", "aac", "-b:a", "128k"])
        .arg(&path)
        .status()
        .expect("run ffmpeg");
    assert!(status.success());
    path
}

#[test]
#[ignore]
fn cli_run_real_ffmpeg_e2e_verifies_frames_custom_name_and_source_read_only() {
    let dir = scratch("run");
    let source = make_sample(&dir);
    let before = std::fs::read(&source).unwrap();
    let outdir = dir.join("成片 目录");
    let output = Command::new(exe())
        .args(["run"])
        .arg(&source)
        .arg("--out")
        .arg(&outdir)
        .args(["--backend", "h264_cpu", "--quality", "low", "--trim", "0..24", "--name", "custom", "--custom-name", "成片 01", "--json"])
        .output()
        .expect("run CLI");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "exit={:?}\nstdout:\n{stdout}\nstderr:\n{}", output.status.code(), String::from_utf8_lossy(&output.stderr));
    let lines: Vec<&str> = stdout.lines().collect();
    let mut parsed = Vec::new();
    for line in &lines {
        parsed.push(serde_json::from_str::<serde_json::Value>(line).unwrap_or_else(|e| panic!("non-JSON stdout line {line:?}: {e}")));
    }
    let summary = parsed.last().expect("summary");
    assert_eq!(summary["type"], "summary");
    assert_eq!(summary["exit_code"], 0);
    assert_eq!(summary["done"], 1);
    let final_path = PathBuf::from(summary["outputs"][0]["final_path"].as_str().unwrap());
    assert_eq!(final_path.file_name().unwrap().to_string_lossy(), "成片 01.mp4");
    assert!(final_path.is_file());
    assert!(std::fs::metadata(&final_path).unwrap().len() > 0);
    // Frame-exact inclusive trim: frames 0..=24 -> 25 decoded frames, not just a container duration check.
    assert_eq!(count_video_frames(&ffmpeg(), &final_path.to_string_lossy()).unwrap(), 25);
    assert!(count_audio_samples(&ffmpeg(), &final_path.to_string_lossy()).unwrap() > 0);
    assert_eq!(std::fs::read(&source).unwrap(), before, "source bytes must be untouched");

    // Read-only probe shares no writes and reports the real synthetic clip.
    let probed = Command::new(exe()).args(["probe", "--json"]).arg(&source).output().unwrap();
    assert!(probed.status.success());
    let p: serde_json::Value = serde_json::from_slice(&probed.stdout).unwrap();
    assert_eq!(p[0]["total_frames"], 75);
    assert_eq!(p[0]["fps"], 25.0);

    // Bad explicit option is usage exit 2 before any output directory exists.
    let bad_out = dir.join("never-created");
    let bad = Command::new(exe()).args(["run"]).arg(&source).args(["--kind", "remux", "--target-size", "5", "--out"]).arg(&bad_out).output().unwrap();
    assert_eq!(bad.status.code(), Some(2));
    assert!(!bad_out.exists());

    // estimate must not silently ignore recipe options it cannot model.
    let bad_est = Command::new(exe()).args(["estimate"]).arg(&source).args(["--kind", "remux", "--json"]).output().unwrap();
    assert_eq!(bad_est.status.code(), Some(2), "stderr: {}", String::from_utf8_lossy(&bad_est.stderr));
    let est_err: serde_json::Value = serde_json::from_slice(&bad_est.stdout).expect("estimate rejection is NDJSON");
    assert_eq!(est_err["type"], "error");
    assert_eq!(est_err["code"], "inapplicable_option");

    // Merge really accepts target-size in the CLI too; dry-run proves the
    // frozen plan without starting a long two-pass encode.
    let second = dir.join("second clip.mp4");
    std::fs::copy(&source, &second).unwrap();
    let plan = Command::new(exe()).arg("run").arg(&source).arg(&second).args(["--kind", "merge", "--target-size", "25", "--backend", "h264_cpu", "--dry-run", "--json"]).output().unwrap();
    assert_eq!(plan.status.code(), Some(0), "stdout: {}\nstderr: {}", String::from_utf8_lossy(&plan.stdout), String::from_utf8_lossy(&plan.stderr));
    let frozen: serde_json::Value = serde_json::from_slice(&plan.stdout).unwrap();
    assert_eq!(frozen["type"], "plan");
    assert_eq!(frozen["task"]["params"]["merge_sequence"], true);
    assert_eq!(frozen["task"]["params"]["target_size_mib"], 25);
    assert_eq!(frozen["task"]["inputs"].as_array().unwrap().len(), 2);

    // Preflight failure produces exactly one terminal run_finished and a failed summary.
    let preflight = Command::new(exe()).arg("run").arg(&source).arg(&source).args(["--kind", "merge", "--backend", "h264_cpu", "--json"]).output().unwrap();
    let preflight_out = String::from_utf8_lossy(&preflight.stdout);
    assert_eq!(preflight.status.code(), Some(1), "stdout:\n{preflight_out}\nstderr:\n{}", String::from_utf8_lossy(&preflight.stderr));
    let events = parse_lines(&preflight_out);
    let finishes: Vec<_> = events.iter().filter(|e| e["type"] == "run_finished").collect();
    assert_eq!(finishes.len(), 1, "one terminal event per run: {preflight_out}");
    assert_eq!(finishes[0]["started"], true);
    assert_eq!(finishes[0]["stopped"], false);
    let summary = events.last().unwrap();
    assert_eq!(summary["type"], "summary");
    assert_eq!(summary["exit_code"], 1);
    assert_eq!(summary["failed"], 1);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[ignore]
fn cli_session_pipe_real_ffmpeg_e2e_waits_for_active_run_on_eof() {
    let dir = scratch("session");
    let source = make_sample(&dir);
    let outdir = dir.join("out");
    let script = format!(
        "template h264-mp4\naccelerator cpu\nquality low\nname random-suffix\nout {}\nadd \"{}\"\nenqueue\nstart\n",
        outdir.display(),
        source.display()
    );
    let mut child = Command::new(exe())
        .args(["session", "--json", "--lang", "en"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn session");
    child.stdin.take().unwrap().write_all(script.as_bytes()).unwrap();
    // stdin is closed here by dropping the pipe; EOF must wait for completion.
    let output = child.wait_with_output().expect("wait session");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(output.status.code(), Some(0), "stdout:\n{stdout}\nstderr:\n{}", String::from_utf8_lossy(&output.stderr));
    let lines = parse_lines(&stdout);
    let selected = result_index(&lines, "accelerator");
    assert_eq!(lines[selected]["result"]["backend"], "h264_cpu", "friendly session choice maps to the canonical key after a real trial: {stdout}");
    assert_eq!(lines[selected]["result"]["available"], true);
    let dir_entries: Vec<_> = std::fs::read_dir(&outdir).unwrap().flatten().collect();
    assert_eq!(dir_entries.len(), 1, "one published output expected, got {dir_entries:?}");
    let file = dir_entries[0].path();
    assert_eq!(file.extension().and_then(|e| e.to_str()), Some("mp4"));
    assert!(count_video_frames(&ffmpeg(), &file.to_string_lossy()).unwrap() > 0);
    for line in stdout.lines() {
        let value: serde_json::Value = serde_json::from_str(line).unwrap_or_else(|e| panic!("non-JSON session stdout {line:?}: {e}"));
        assert!(value["type"].is_string(), "{line}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

fn parse_lines(stdout: &str) -> Vec<serde_json::Value> {
    stdout
        .lines()
        .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap_or_else(|e| panic!("non-JSON session stdout {line:?}: {e}")))
        .collect()
}

fn result_index(lines: &[serde_json::Value], command: &str) -> usize {
    lines
        .iter()
        .position(|v| v["type"] == "result" && v["command"] == command)
        .unwrap_or_else(|| panic!("missing result for `{command}` in {}", lines.len()))
}

fn write_commands(stdin: &mut impl Write, lines: &[String]) {
    for line in lines {
        stdin.write_all(line.as_bytes()).unwrap();
        stdin.write_all(b"\n").unwrap();
    }
    stdin.flush().unwrap();
}

#[test]
#[ignore]
fn cli_session_draft_start_and_wait_are_synchronized_under_piped_stdin() {
    let dir = scratch("draft-start-wait");
    let source = make_sample(&dir);
    let outdir = dir.join("draft out");
    // No enqueue: `start` runs the current draft batch. `wait` must block
    // until it finishes even though status/quit are already buffered on stdin.
    let script = format!(
        "template h264-mp4\naccelerator cpu\nquality low\nout \"{}\"\nadd \"{}\"\nstart\nwait\nstatus\nquit\n",
        outdir.display(), source.display()
    );
    let mut child = Command::new(exe())
        .args(["session", "--json", "--lang", "en"])
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped())
        .spawn().unwrap();
    child.stdin.take().unwrap().write_all(script.as_bytes()).unwrap();
    let output = child.wait_with_output().unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(output.status.code(), Some(0), "stdout:\n{stdout}\nstderr:\n{}", String::from_utf8_lossy(&output.stderr));
    let lines = parse_lines(&stdout);
    let start = result_index(&lines, "start");
    assert_eq!(lines[start]["result"]["lifecycle"], "lifecycle_running", "draft start response must report that it is active");
    let finished = lines.iter().position(|v| v["type"] == "run_finished").expect("draft batch emits run_finished");
    let waited = result_index(&lines, "wait");
    let status = result_index(&lines, "status");
    assert!(finished < waited, "wait result must come after run_finished");
    assert_eq!(lines[waited]["result"]["finished"], true);
    assert_eq!(lines[waited]["result"]["exit_code"], 0);
    assert!(waited < status, "status was buffered before wait and must run only afterwards");
    assert_eq!(lines[status]["result"]["run"]["lifecycle"], "lifecycle_stopped");
    assert!(matches!(lines[finished]["stopped"].as_bool(), Some(false)));
    let entries: Vec<_> = std::fs::read_dir(&outdir).unwrap_or_else(|e| panic!("draft output dir missing: {e}")).flatten().collect();
    assert_eq!(entries.len(), 1, "draft start must finish and publish one output: {entries:?}");
    assert!(count_video_frames(&ffmpeg(), &entries[0].path().to_string_lossy()).unwrap() > 0);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[ignore]
fn cli_session_stop_then_resume_keeps_cumulative_completion_and_stop_exit_code() {
    let dir = scratch("resume-counts");
    let first = make_sample(&dir);
    let second = dir.join("second input.mp4");
    std::fs::copy(&first, &second).unwrap();
    let outdir = dir.join("resumed out");
    let mut child = Command::new(exe())
        .args(["session", "--json", "--lang", "en"])
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped())
        .spawn().unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let mut reader = BufReader::new(child.stdout.take().unwrap());
    write_commands(&mut stdin, &[
        "template h264-mp4".into(), "backend h264_cpu".into(), "quality low".into(), "concurrency 1".into(),
        format!("out \"{}\"", outdir.display()),
        format!("add \"{}\" \"{}\"", first.display(), second.display()),
        "enqueue".into(), "start".into(),
    ]);
    let mut lines = Vec::new();
    let mut sent_stop = false;
    let mut resumed = false;
    let mut tasks_after_resume: Option<serde_json::Value> = None;
    let mut stop_exit: Option<i64> = None;
    let mut waits_seen = 0usize;
    loop {
        let mut line = String::new();
        let n = reader.read_line(&mut line).unwrap();
        if n == 0 { break; }
        let value: serde_json::Value = serde_json::from_str(&line).unwrap_or_else(|e| panic!("non-JSON session stdout {line:?}: {e}"));
        if value["type"] == "file_finished" && value["outcome"] == "done" && !sent_stop {
            // First input published; stop while the second is still running.
            write_commands(&mut stdin, &["stop".into()]);
            sent_stop = true;
        }
        if value["type"] == "run_finished" && value["stopped"] == true && sent_stop && !resumed {
            write_commands(&mut stdin, &["wait".into(), "start".into(), "wait".into(), "tasks".into(), "quit".into()]);
            resumed = true;
        }
        if value["type"] == "result" && value["command"] == "wait" {
            waits_seen += 1;
            if waits_seen == 1 { stop_exit = value["result"]["exit_code"].as_i64(); }
        }
        if value["type"] == "result" && value["command"] == "tasks" {
            tasks_after_resume = Some(value["result"]["tasks"].clone());
        }
        lines.push(value);
    }
    let output = child.wait_with_output().unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(sent_stop && resumed, "scripted stop/resume was not reached: {} lines, stderr: {stderr}", lines.len());
    assert_eq!(stop_exit, Some(4), "the stopped run exits 4");
    assert_eq!(output.status.code(), Some(0), "resumed run finishes successfully; stderr: {stderr}");
    let tasks = tasks_after_resume.expect("tasks after resume");
    assert_eq!(tasks[0]["state"], "completed");
    assert_eq!(tasks[0]["completion"], serde_json::json!({"done": 2, "failed": 0}), "completion counts both portions, not just the resumed batch");
    let mut outputs: Vec<PathBuf> = std::fs::read_dir(&outdir).unwrap().flatten().map(|e| e.path()).collect();
    outputs.sort();
    assert_eq!(outputs.len(), 2, "both inputs published: {outputs:?}");
    for output_path in outputs {
        assert!(count_video_frames(&ffmpeg(), &output_path.to_string_lossy()).unwrap() > 0);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[ignore]
fn cli_session_subtitle_extract_out_is_one_off_and_never_moves_task_output_dir() {
    let dir = scratch("sub-extract-out");
    let srt = dir.join("caption.srt");
    std::fs::write(&srt, "1\n00:00:00,000 --> 00:00:01,000\nhello from a real embedded track\n").unwrap();
    let source = dir.join("captioned source.mp4");
    let status = Command::new(ffmpeg()).args(["-hide_banner", "-loglevel", "error", "-y",
        "-f", "lavfi", "-i", "testsrc2=s=320x180:r=25", "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000"])
        .arg("-i").arg(&srt)
        .args(["-map", "0:v:0", "-map", "1:a:0", "-map", "2:s:0", "-t", "2", "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-c:a", "aac", "-c:s", "mov_text"]).arg(&source)
        .status().expect("build embedded subtitle fixture");
    assert!(status.success());
    let outdir = dir.join("deliverables");
    let subsdir = dir.join("exported subs");
    let script = format!(
        "template h264-mp4\nbackend h264_cpu\nquality low\nconcurrency 1\nout \"{}\"\nadd \"{}\"\nsubs extract 1 --stream 0 --out \"{}\"\nenqueue\nstart\nwait\ntasks\nquit\n",
        outdir.display(), source.display(), subsdir.display()
    );
    let mut child = Command::new(exe()).args(["session", "--json", "--lang", "en"])
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    child.stdin.take().unwrap().write_all(script.as_bytes()).unwrap();
    let output = child.wait_with_output().unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(output.status.code(), Some(0), "stdout:\n{stdout}\nstderr:\n{}", String::from_utf8_lossy(&output.stderr));
    let lines = parse_lines(&stdout);
    let extract = result_index(&lines, "subs");
    assert_eq!(lines[extract]["result"]["bytes"].as_u64().unwrap() > 0, true);
    let tasks = result_index(&lines, "tasks");
    assert_eq!(lines[tasks]["result"]["tasks"][0]["completion"], serde_json::json!({"done": 1, "failed": 0}));
    let subs_entries: Vec<_> = std::fs::read_dir(&subsdir).unwrap_or_else(|e| panic!("subtitle export dir missing: {e}")).flatten().collect();
    assert_eq!(subs_entries.len(), 1, "only the extracted subtitle belongs in --out: {subs_entries:?}");
    assert_eq!(subs_entries[0].path().extension().and_then(|e| e.to_str()), Some("srt"));
    let out_entries: Vec<_> = std::fs::read_dir(&outdir).unwrap_or_else(|e| panic!("draft deliverables dir missing: {e}")).flatten().collect();
    assert_eq!(out_entries.len(), 1, "only the video deliverable belongs in the draft output dir: {out_entries:?}");
    assert_eq!(out_entries[0].path().extension().and_then(|e| e.to_str()), Some("mp4"));
    assert!(count_video_frames(&ffmpeg(), &out_entries[0].path().to_string_lossy()).unwrap() > 0);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[ignore]
fn cli_accelerator_real_run_estimate_recommendations_and_plain_errors() {
    let dir = scratch("accelerator");
    let source = make_sample(&dir);
    let outdir = dir.join("friendly out");

    // Friendly choice -> canonical backend in the really trialled frozen plan.
    let plan = Command::new(exe()).arg("run").arg(&source)
        .args(["--template", "h264-mp4", "--accelerator", "CPU", "--quality", "low", "--out"])
        .arg(&outdir)
        .args(["--dry-run", "--json"]).output().unwrap();
    let plan_out = String::from_utf8_lossy(&plan.stdout);
    assert_eq!(plan.status.code(), Some(0), "stdout: {plan_out}\nstderr: {}", String::from_utf8_lossy(&plan.stderr));
    let frozen: serde_json::Value = serde_json::from_slice(&plan.stdout).unwrap();
    assert_eq!(frozen["type"], "plan");
    assert_eq!(frozen["task"]["params"]["template"], "h264-mp4");
    assert_eq!(frozen["task"]["params"]["backend"], "h264_cpu", "friendly CPU choice must stay in the H.264 family: {plan_out}");

    // The same human option drives a real encode through the normal verified pipeline.
    let run = Command::new(exe()).arg("run").arg(&source)
        .args(["--template", "h264-mp4", "--accelerator", "cpu", "--quality", "low", "--out"])
        .arg(&outdir)
        .arg("--json").output().unwrap();
    let run_out = String::from_utf8_lossy(&run.stdout);
    assert_eq!(run.status.code(), Some(0), "stdout: {run_out}\nstderr: {}", String::from_utf8_lossy(&run.stderr));
    let events = parse_lines(&run_out);
    let summary = events.last().expect("summary");
    assert_eq!(summary["type"], "summary");
    assert_eq!(summary["exit_code"], 0);
    assert_eq!(summary["done"], 1);
    let final_path = PathBuf::from(summary["outputs"][0]["final_path"].as_str().unwrap());
    assert!(final_path.is_file(), "real output: {final_path:?}");
    assert!(count_video_frames(&ffmpeg(), &final_path.to_string_lossy()).unwrap() > 0);

    // Estimate accepts the same friendly spelling and reports the canonical backend it really sampled.
    let estimate = Command::new(exe()).arg("estimate").arg(&source)
        .args(["--template", "h264-mp4", "--quality", "low", "--accelerator", "cpu", "--json"]).output().unwrap();
    let estimate_out = String::from_utf8_lossy(&estimate.stdout);
    assert_eq!(estimate.status.code(), Some(0), "stdout: {estimate_out}\nstderr: {}", String::from_utf8_lossy(&estimate.stderr));
    let estimated: serde_json::Value = serde_json::from_slice(&estimate.stdout).unwrap();
    assert_eq!(estimated["template"], "h264-mp4");
    assert_eq!(estimated["backend"], "h264_cpu");
    assert!(estimated["estimated_bytes"].as_u64().unwrap() > 0);
    assert_eq!(estimated["estimate_not_guarantee"], true);

    // Plain usage failures happen before any output directory is created.
    for (label, flags, code) in [
        ("typo", vec!["--accelerator", "tensor"], "unknown_accelerator"),
        ("conflict", vec!["--accelerator", "cpu", "--backend", "h264_cpu"], "conflicting_options"),
        ("unsupported", vec!["--template", "vp9-webm", "--accelerator", "nvidia"], "accelerator_not_available"),
        ("audio", vec!["--kind", "audio-only", "--accelerator", "intel"], "inapplicable_option"),
    ] {
        let never = dir.join(format!("never-created-{label}"));
        let bad = Command::new(exe()).arg("run").arg(&source).args(&flags).arg("--out").arg(&never).args(["--dry-run", "--json"]).output().unwrap();
        let stdout = String::from_utf8_lossy(&bad.stdout);
        assert_eq!(bad.status.code(), Some(2), "{label}: stdout: {stdout}\nstderr: {}", String::from_utf8_lossy(&bad.stderr));
        let error: serde_json::Value = serde_json::from_slice(&bad.stdout).unwrap_or_else(|e| panic!("{label}: expected NDJSON error, got {stdout:?}: {e}"));
        assert_eq!(error["type"], "error", "{label}");
        assert_eq!(error["code"], code, "{label}: {error}");
        assert_eq!(error["exit_code"], 2, "{label}");
        assert!(!never.exists(), "{label}: invalid command must not create {never:?}");
    }

    // Human encoder inspection highlights the recommendation and the friendly way to request it.
    let human = Command::new(exe()).args(["encoders", "--codec", "prores"]).output().unwrap();
    let human_out = String::from_utf8_lossy(&human.stdout);
    assert_eq!(human.status.code(), Some(0), "{human_out}\n{}", String::from_utf8_lossy(&human.stderr));
    assert!(human_out.contains("Recommended for prores on this PC: CPU (prores_ks). To request it: --accelerator cpu"), "{human_out}");
    assert!(human_out.contains("[available"), "{human_out}");
    assert!(human_out.contains("--backend interface for scripts/agents"), "{human_out}");
    // Machine output keeps its existing keys and adds no presentation text.
    let machine = Command::new(exe()).args(["encoders", "--codec", "prores", "--json"]).output().unwrap();
    assert_eq!(machine.status.code(), Some(0), "{}", String::from_utf8_lossy(&machine.stderr));
    let encoded: serde_json::Value = serde_json::from_slice(&machine.stdout).unwrap();
    assert!(encoded["ffmpeg"].is_string());
    assert_eq!(encoded["backends"][0]["key"], "prores_cpu");
    assert_eq!(encoded["backends"][0]["available"], true);
    assert!(encoded.get("accelerator").is_none(), "JSON shape stays unchanged: {encoded}");

    let _ = std::fs::remove_dir_all(&dir);
}
