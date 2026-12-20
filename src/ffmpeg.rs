//! Locating ffmpeg, asking it what it can do, and building its command lines.

use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use crate::presets::{quality_args, Backend, Quality};
use crate::progress::parse_duration;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Where the ffmpeg in use came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FfmpegSource {
    /// Dropped beside the program by the user: an explicit override.
    Beside,
    /// Unpacked from the executable itself.
    Bundled,
    /// The source-tree layout (`vendor/ffmpeg/ffmpeg.exe`).
    Vendor,
    /// Found on PATH.
    Path,
    Missing,
}

pub fn command_with_no_window(program: &str) -> Command {
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

fn program_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|p| p.to_path_buf()))
        .unwrap_or_default()
}

#[cfg(bundled_ffmpeg)]
const BUNDLED_FFMPEG: &[u8] =
    include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/vendor/ffmpeg/ffmpeg.exe"));

#[cfg(bundled_ffmpeg)]
fn unpack_bundled() -> Option<PathBuf> {
    // The bundled copy is unpacked once per user into LOCALAPPDATA rather
    // than a temp folder that disappears when the process exits.
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("TEMP").map(PathBuf::from))?;
    let dir = base.join("av1-batch-converter").join("runtime");
    let target = dir.join(format!("ffmpeg-{}.exe", BUNDLED_FFMPEG.len()));
    if let Ok(meta) = std::fs::metadata(&target) {
        if meta.len() == BUNDLED_FFMPEG.len() as u64 {
            return Some(target);
        }
    }
    std::fs::create_dir_all(&dir).ok()?;
    let mut temp = target.as_os_str().to_os_string();
    temp.push(".tmp");
    let temp = PathBuf::from(temp);
    if std::fs::write(&temp, BUNDLED_FFMPEG).is_err() {
        return None;
    }
    if std::fs::rename(&temp, &target).is_err() {
        let _ = std::fs::remove_file(&temp);
        return None;
    }
    Some(target)
}

#[cfg(not(bundled_ffmpeg))]
fn unpack_bundled() -> Option<PathBuf> {
    None
}

/// Resolve `(command, source)`. An explicit copy beside the exe wins, then the
/// bundled one, then the source-tree copy, then PATH.
pub fn resolve_ffmpeg() -> (String, FfmpegSource) {
    let program = program_dir();
    let beside = program.join("ffmpeg").join("ffmpeg.exe");
    if beside.is_file() {
        return (beside.to_string_lossy().into_owned(), FfmpegSource::Beside);
    }
    if let Some(bundled) = unpack_bundled() {
        if bundled.is_file() {
            return (bundled.to_string_lossy().into_owned(), FfmpegSource::Bundled);
        }
    }
    let vendor = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("vendor")
        .join("ffmpeg")
        .join("ffmpeg.exe");
    if vendor.is_file() {
        return (vendor.to_string_lossy().into_owned(), FfmpegSource::Vendor);
    }
    if let Some(found) = find_on_path("ffmpeg.exe").or_else(|| find_on_path("ffmpeg")) {
        return (found.to_string_lossy().into_owned(), FfmpegSource::Path);
    }
    ("ffmpeg".to_string(), FfmpegSource::Missing)
}

fn find_on_path(exe: &str) -> Option<PathBuf> {
    let paths = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&paths) {
        let candidate = dir.join(exe);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

/// Run a short-lived child with a deadline, collecting stdout and stderr.
fn run_collect(mut cmd: Command, timeout: Duration) -> Option<(bool, String, String)> {
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child: Child = cmd.spawn().ok()?;
    let mut stdout_pipe = child.stdout.take()?;
    let mut stderr_pipe = child.stderr.take()?;
    let out_thread = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stdout_pipe.read_to_end(&mut buf);
        buf
    });
    let err_thread = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stderr_pipe.read_to_end(&mut buf);
        buf
    });
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => {
                if started.elapsed() > timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    break None;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(_) => break None,
        }
    };
    let stdout = String::from_utf8_lossy(&out_thread.join().unwrap_or_default()).into_owned();
    let stderr = String::from_utf8_lossy(&err_thread.join().unwrap_or_default()).into_owned();
    status.map(|s| (s.success(), stdout, stderr))
}

/// First line of `ffmpeg -version`, or "" when it cannot be run.
pub fn ffmpeg_version(ffmpeg: &str) -> String {
    let mut cmd = command_with_no_window(ffmpeg);
    cmd.args(["-hide_banner", "-version"]);
    match run_collect(cmd, Duration::from_secs(15)) {
        Some((_, stdout, _)) => stdout.lines().next().unwrap_or("").trim().to_string(),
        None => String::new(),
    }
}

pub const PROBE_INPUT: &[&str] = &["-f", "lavfi", "-i", "testsrc2=s=256x256:r=30", "-frames:v", "2"];

/// True if the encoder really initializes here (device present and codec
/// supported). Availability is probed by actually running the encoder once.
pub fn probe_backend(ffmpeg: &str, backend: &Backend) -> bool {
    let mut cmd = command_with_no_window(ffmpeg);
    cmd.args(["-hide_banner", "-loglevel", "error"]);
    cmd.args(PROBE_INPUT);
    cmd.args(["-c:v", backend.codec]);
    cmd.args(quality_args(backend, Quality::Medium));
    cmd.args(["-f", "null", "-"]);
    matches!(run_collect(cmd, Duration::from_secs(20)), Some((true, _, _)))
}

/// Probe every backend in preference order.
pub fn detect_backends(ffmpeg: &str) -> Vec<(&'static str, bool)> {
    crate::presets::ENCODER_BACKENDS
        .iter()
        .map(|b| (b.key, probe_backend(ffmpeg, b)))
        .collect()
}

/// Arguments for one encode.
///
/// `-progress pipe:1` gives the GUI something to show; `-nostats` keeps the
/// status noise out. The temp file replaces the final name, so a crashed run
/// never leaves a complete-looking video. `-f mp4` is not optional: the work
/// file ends in `.av1part`, which ffmpeg does not recognise as an extension.
pub fn ffmpeg_command(ffmpeg: &str, source: &str, backend_args: &[String], work_path: &str) -> Vec<String> {
    let mut cmd = vec![
        ffmpeg.to_string(),
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
        "-nostats".into(),
        "-progress".into(),
        "pipe:1".into(),
        "-i".into(),
        source.to_string(),
    ];
    cmd.extend(backend_args.iter().cloned());
    cmd.extend(["-f".into(), "mp4".into(), "-y".into(), work_path.to_string()]);
    cmd
}

/// Length of the media in seconds, from ffmpeg's own input info. The encode
/// runs at `-loglevel error`, which suppresses the Duration banner, so this
/// separate no-output call reads it. Returns None when it cannot be read.
pub fn probe_duration(ffmpeg: &str, source: &str) -> Option<f64> {
    let mut cmd = command_with_no_window(ffmpeg);
    cmd.args(["-hide_banner", "-i", source]);
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
    let mut child = cmd.spawn().ok()?;
    let mut total = None;
    if let Some(stderr) = child.stderr.take() {
        let reader = BufReader::new(stderr);
        for line in reader.lines().map_while(Result::ok) {
            if line.contains("Duration:") {
                total = parse_duration(&line);
                break;
            }
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    total
}