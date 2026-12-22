//! Opt-in test interface: a loopback-only HTTP control plane (`--test-mode`).
//!
//! This module is compiled only with the non-default `test-hooks` cargo
//! feature. It never creates a window, never touches the preview/mpv runtime
//! and only serves `127.0.0.1` with a mandatory bearer token.

pub mod http;
pub mod session;

pub use session::HeadlessSession;

use std::fs;
use std::io::Write;
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU16, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Version of the local test API.
pub const API_VERSION: u32 = 1;

// ---------------------------------------------------------------- startup config

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StartupError {
    MissingToken,
    MalformedToken,
    MissingConfig,
    MissingOutputRoot,
    InvalidOutputRoot,
    MissingReadyFile,
    ReadyFileParentMissing,
    ReadyFileExists,
    InvalidPort,
    InvalidFfmpeg,
}

impl StartupError {
    /// Startup/configuration problems are always exit code 2.
    pub fn exit_code(&self) -> i32 {
        2
    }
}

impl std::fmt::Display for StartupError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = match self {
            StartupError::MissingToken => "ANQUE_TEST_TOKEN is required",
            StartupError::MalformedToken => "ANQUE_TEST_TOKEN must be 32-128 ASCII [A-Za-z0-9_-] characters",
            StartupError::MissingConfig => "ANQUE_CONFIG is required in test mode",
            StartupError::MissingOutputRoot => "ANQUE_TEST_OUTPUT_DIR is required in test mode",
            StartupError::InvalidOutputRoot => "ANQUE_TEST_OUTPUT_DIR must be an absolute path",
            StartupError::MissingReadyFile => "ANQUE_TEST_READY_FILE is required in test mode",
            StartupError::ReadyFileParentMissing => "ANQUE_TEST_READY_FILE parent directory does not exist",
            StartupError::ReadyFileExists => "ANQUE_TEST_READY_FILE already exists",
            StartupError::InvalidPort => "ANQUE_TEST_PORT must be a decimal u16",
            StartupError::InvalidFfmpeg => "ANQUE_TEST_FFMPEG must point to an existing file",
        };
        f.write_str(text)
    }
}

impl std::error::Error for StartupError {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartupConfig {
    pub token: String,
    pub config_path: PathBuf,
    pub output_root: PathBuf,
    pub ready_file: PathBuf,
    pub port: u16,
    pub ffmpeg_override: Option<PathBuf>,
}

impl StartupConfig {
    /// Validate environment values without mutating process-global state.
    pub fn from_lookup<F>(lookup: F) -> Result<Self, StartupError>
    where
        F: Fn(&str) -> Option<String>,
    {
        let token = match lookup("ANQUE_TEST_TOKEN") {
            Some(v) if !v.is_empty() => v,
            _ => return Err(StartupError::MissingToken),
        };
        if token.len() < 32
            || token.len() > 128
            || !token.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        {
            return Err(StartupError::MalformedToken);
        }
        let config_text = lookup("ANQUE_CONFIG").map(|v| v.trim().to_string()).filter(|v| !v.is_empty()).ok_or(StartupError::MissingConfig)?;
        let output_text = lookup("ANQUE_TEST_OUTPUT_DIR")
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
            .ok_or(StartupError::MissingOutputRoot)?;
        let output_root = PathBuf::from(&output_text);
        if !output_root.is_absolute() {
            return Err(StartupError::InvalidOutputRoot);
        }
        let ready_text = lookup("ANQUE_TEST_READY_FILE")
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
            .ok_or(StartupError::MissingReadyFile)?;
        let ready_file = PathBuf::from(&ready_text);
        let parent_ok = ready_file
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map(|p| p.is_dir())
            .unwrap_or(false);
        if !parent_ok {
            return Err(StartupError::ReadyFileParentMissing);
        }
        let port = match lookup("ANQUE_TEST_PORT") {
            None => 0u16,
            Some(raw) => raw.parse::<u16>().map_err(|_| StartupError::InvalidPort)?,
        };
        let ffmpeg_override = match lookup("ANQUE_TEST_FFMPEG") {
            None => None,
            Some(raw) => {
                let path = PathBuf::from(raw.trim());
                if raw.trim().is_empty() || !path.is_file() {
                    return Err(StartupError::InvalidFfmpeg);
                }
                Some(path)
            }
        };
        Ok(StartupConfig {
            token,
            config_path: PathBuf::from(config_text),
            output_root,
            ready_file,
            port,
            ffmpeg_override,
        })
    }
}

// ---------------------------------------------------------------- server errors

#[derive(Debug)]
pub enum ServerError {
    Startup(StartupError),
    Bind(String),
    ReadyFile(String),
    Io(String),
}

impl ServerError {
    pub fn exit_code(&self) -> i32 {
        match self {
            ServerError::Startup(err) => err.exit_code(),
            ServerError::Bind(_) | ServerError::ReadyFile(_) => 3,
            ServerError::Io(_) => 4,
        }
    }
}

impl std::fmt::Display for ServerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ServerError::Startup(err) => write!(f, "{err}"),
            ServerError::Bind(msg) | ServerError::ReadyFile(msg) | ServerError::Io(msg) => f.write_str(msg),
        }
    }
}

impl std::error::Error for ServerError {}

// ---------------------------------------------------------------- shared state

pub struct ServerShared {
    pub token: String,
    pub session: Mutex<HeadlessSession>,
    pub cv: Condvar,
    pub shutting_down: AtomicBool,
    pub active_connections: AtomicUsize,
    pub port: AtomicU16,
    pub pump: Mutex<Option<JoinHandle<()>>>,
}

impl ServerShared {
    pub fn lock_session(&self) -> MutexGuard<'_, HeadlessSession> {
        self.session.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn is_shutting_down(&self) -> bool {
        self.shutting_down.load(Ordering::SeqCst)
    }

    /// Begin shutdown exactly once: wake long-poll waiters and the accept loop.
    pub fn begin_shutdown(&self) {
        let first = !self.shutting_down.swap(true, Ordering::SeqCst);
        self.cv.notify_all();
        if first {
            let port = self.port.load(Ordering::SeqCst);
            if port != 0 {
                let addr = SocketAddr::from(([127, 0, 0, 1], port));
                let _ = TcpStream::connect_timeout(&addr, Duration::from_millis(500));
            }
        }
    }

    pub fn notify_events(&self) {
        self.cv.notify_all();
    }
}

// ---------------------------------------------------------------- ready file

struct ReadyFileGuard {
    path: PathBuf,
}

impl ReadyFileGuard {
    fn create(path: &Path, port: u16) -> Result<Self, ServerError> {
        if path.exists() {
            return Err(ServerError::Startup(StartupError::ReadyFileExists));
        }
        let parent = match path.parent() {
            Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
            _ => return Err(ServerError::ReadyFile("ready file path has no parent directory".into())),
        };
        if !parent.is_dir() {
            return Err(ServerError::Startup(StartupError::ReadyFileParentMissing));
        }
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        let temp = parent.join(format!(".anque-ready-{}-{}.tmp", std::process::id(), now.as_nanos()));
        let body = serde_json::json!({
            "api_version": API_VERSION,
            "app_version": crate::update::CURRENT_VERSION,
            "pid": std::process::id(),
            "port": port,
            "started_at_unix": now.as_secs(),
        })
        .to_string();
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)
            .map_err(|e| ServerError::ReadyFile(format!("cannot create ready temp file: {e}")))?;
        if let Err(e) = file.write_all(body.as_bytes()).and_then(|_| file.flush()) {
            let _ = fs::remove_file(&temp);
            return Err(ServerError::ReadyFile(format!("cannot write ready temp file: {e}")));
        }
        drop(file);
        if path.exists() {
            let _ = fs::remove_file(&temp);
            return Err(ServerError::Startup(StartupError::ReadyFileExists));
        }
        if let Err(e) = fs::rename(&temp, path) {
            let _ = fs::remove_file(&temp);
            if path.exists() {
                return Err(ServerError::Startup(StartupError::ReadyFileExists));
            }
            return Err(ServerError::ReadyFile(format!("cannot publish ready file: {e}")));
        }
        Ok(ReadyFileGuard { path: path.to_path_buf() })
    }
}

impl Drop for ReadyFileGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

// ---------------------------------------------------------------- lifecycle

pub struct RunningServer {
    pub port: u16,
    pub ready_file: PathBuf,
    shared: Arc<ServerShared>,
    join: Option<JoinHandle<i32>>,
}

impl RunningServer {
    /// Idempotent asynchronous shutdown request.
    pub fn shutdown(&self) {
        self.shared.begin_shutdown();
    }

    /// Wait for the accept thread and all cleanup; returns the process exit code.
    pub fn join(mut self) -> i32 {
        match self.join.take() {
            Some(handle) => handle.join().unwrap_or(4),
            None => 0,
        }
    }
}

impl Drop for RunningServer {
    fn drop(&mut self) {
        if self.join.is_some() {
            self.shared.begin_shutdown();
        }
    }
}

pub fn spawn(config: StartupConfig) -> Result<RunningServer, ServerError> {
    fs::create_dir_all(&config.output_root).map_err(|e| ServerError::Io(format!("cannot create output root: {e}")))?;
    let root = fs::canonicalize(&config.output_root).map_err(|e| ServerError::Io(format!("cannot canonicalize output root: {e}")))?;

    let ffmpeg = match &config.ffmpeg_override {
        Some(path) => Some(path.to_string_lossy().into_owned()),
        None => {
            let (cmd, source) = crate::ffmpeg::resolve_ffmpeg();
            if source == crate::ffmpeg::FfmpegSource::Missing {
                None
            } else {
                Some(cmd)
            }
        }
    };
    let mut session = HeadlessSession::open(&config.config_path, &root, ffmpeg).map_err(ServerError::Io)?;
    session.set_token(&config.token);

    let listener = TcpListener::bind(("127.0.0.1", config.port))
        .map_err(|e| ServerError::Bind(format!("cannot bind 127.0.0.1:{}: {e}", config.port)))?;
    let port = listener
        .local_addr()
        .map_err(|e| ServerError::Io(format!("cannot read bound address: {e}")))?
        .port();
    let guard = ReadyFileGuard::create(&config.ready_file, port)?;
    let shared = Arc::new(ServerShared {
        token: config.token.clone(),
        session: Mutex::new(session),
        cv: Condvar::new(),
        shutting_down: AtomicBool::new(false),
        active_connections: AtomicUsize::new(0),
        port: AtomicU16::new(port),
        pump: Mutex::new(None),
    });
    let accept_shared = Arc::clone(&shared);
    let join = std::thread::spawn(move || {
        let _guard = guard;
        accept_loop(listener, Arc::clone(&accept_shared));
        cleanup_after_shutdown(&accept_shared);
        0
    });
    Ok(RunningServer { port, ready_file: config.ready_file.clone(), shared, join: Some(join) })
}

struct ConnGuard(Arc<ServerShared>);
impl Drop for ConnGuard {
    fn drop(&mut self) {
        self.0.active_connections.fetch_sub(1, Ordering::SeqCst);
    }
}

fn accept_loop(listener: TcpListener, shared: Arc<ServerShared>) {
    loop {
        if shared.is_shutting_down() {
            break;
        }
        match listener.accept() {
            Ok((stream, _)) => {
                if shared.is_shutting_down() {
                    drop(stream);
                    break;
                }
                let prev = shared.active_connections.fetch_add(1, Ordering::SeqCst);
                if prev >= http::MAX_CONNECTIONS {
                    shared.active_connections.fetch_sub(1, Ordering::SeqCst);
                    std::thread::spawn(move || http::write_overloaded(stream));
                    continue;
                }
                let guard_shared = Arc::clone(&shared);
                let handler_shared = Arc::clone(&shared);
                let spawned = std::thread::Builder::new().name("anque-test-conn".into()).spawn(move || {
                    let _guard = ConnGuard(guard_shared);
                    http::serve_connection_with(stream, move |req| http::dispatch(&handler_shared, req));
                });
                if spawned.is_err() {
                    shared.active_connections.fetch_sub(1, Ordering::SeqCst);
                }
            }
            Err(_) => {
                if shared.is_shutting_down() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    }
}

/// Stop any active batch, wait for its pump and worker cleanup so scratch work
/// directories and helper FFmpeg children are gone before the ready file is removed.
fn cleanup_after_shutdown(shared: &Arc<ServerShared>) {
    {
        let mut session = shared.lock_session();
        session.request_stop_for_shutdown();
    }
    let pump = shared.pump.lock().unwrap_or_else(|e| e.into_inner()).take();
    if let Some(handle) = pump {
        let _ = handle.join();
    }
    let leftover = {
        let mut session = shared.lock_session();
        session.take_leftover_control_after_pump()
    };
    if let Some(control) = leftover {
        drop(control);
    }
}

pub fn run(config: StartupConfig) -> i32 {
    match spawn(config) {
        Ok(server) => server.join(),
        Err(err) => {
            eprintln!("anque test mode: {err}");
            err.exit_code()
        }
    }
}

pub fn run_from_env() -> i32 {
    match StartupConfig::from_lookup(|k| std::env::var(k).ok()) {
        Ok(config) => run(config),
        Err(err) => {
            eprintln!("anque test mode: invalid startup configuration: {err}");
            err.exit_code()
        }
    }
}
