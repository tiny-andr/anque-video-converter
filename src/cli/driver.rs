//! In-process driver over the production headless engine. It owns only
//! transport concerns: locking the session, starting the worker pump and
//! reading the event ring. No GUI type is constructed.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::engine::runtime::ServerShared;
use crate::engine::session::{spawn_pump, ApiError, HeadlessSession};
use crate::engine::{ConfigAccess, OutputPolicy, SessionOptions};

use super::error::CliError;

pub struct Driver {
    pub shared: Arc<ServerShared>,
    after: u64,
}

pub fn default_ffmpeg() -> Option<String> {
    let (cmd, source) = crate::ffmpeg::resolve_ffmpeg();
    if source == crate::ffmpeg::FfmpegSource::Missing {
        None
    } else {
        Some(cmd)
    }
}

impl Driver {
    /// Production session: saved preferences are read-only, any user output
    /// directory is allowed, and no bearer token is installed.
    pub fn open() -> Result<Self, CliError> {
        let config = match crate::settings::settings_path() {
            Some(path) if path.is_file() => ConfigAccess::ReadOnly(path),
            _ => ConfigAccess::None,
        };
        let session = HeadlessSession::open_with(SessionOptions {
            config,
            output_policy: OutputPolicy::Any,
            ffmpeg: default_ffmpeg(),
            token: None,
        })
        .map_err(|e| CliError::env("engine_open_failed", e))?;
        Ok(Self::from_session(session))
    }

    pub fn from_session(session: HeadlessSession) -> Self {
        Self { shared: Arc::new(ServerShared::new(session, String::new())), after: 0 }
    }

    pub fn call(&mut self, action: Value) -> Result<Value, ApiError> {
        let mut guard = self.shared.lock_session();
        let (result, _effect) = guard.apply_json(action)?;
        if let Some(rx) = guard.take_pump_receiver() {
            let handle = spawn_pump(Arc::clone(&self.shared), rx);
            let mut slot = self.shared.pump.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(old) = slot.take() {
                let _ = old.join();
            }
            *slot = Some(handle);
        }
        drop(guard);
        self.shared.notify_events();
        Ok(result)
    }

    pub fn snapshot(&self) -> Value {
        self.shared.lock_session().snapshot()
    }

    pub fn catalog(&self) -> Value {
        self.shared.lock_session().catalog()
    }

    pub fn raw_ffmpeg_ok(&self) -> Option<String> {
        let guard = self.shared.lock_session();
        // resolved at open time; a missing binary surfaces as engine error 503
        let _ = &*guard;
        default_ffmpeg()
    }

    /// Pull up to `limit` events after our cursor.
    pub fn poll_events(&mut self, limit: usize) -> Vec<Value> {
        for _ in 0..4 {
            let page = {
                let guard = self.shared.lock_session();
                guard.events_page(self.after, limit.clamp(1, 500))
            };
            match page {
                Ok(page) => {
                    self.after = page.next_after;
                    return page.events;
                }
                Err(_) => {
                    // Ring wrapped past our cursor: restart from the oldest
                    // retained sequence. Losing intermediate progress is fine.
                    self.after = 0;
                }
            }
        }
        Vec::new()
    }

    pub fn drain(&mut self) -> Vec<Value> {
        let mut out = Vec::new();
        loop {
            let batch = self.poll_events(500);
            if batch.is_empty() {
                break;
            }
            out.extend(batch);
        }
        out
    }

    /// Wait up to `timeout` for at least one event, returning everything that
    /// was available. Progress rendering throttles at the caller.
    pub fn wait_events(&mut self, timeout: Duration) -> Vec<Value> {
        let deadline = Instant::now() + timeout;
        loop {
            let events = self.poll_events(500);
            if !events.is_empty() {
                return events;
            }
            let now = Instant::now();
            if now >= deadline {
                return Vec::new();
            }
            let guard = self.shared.lock_session();
            let remaining = deadline.saturating_duration_since(now);
            let _ = self.shared.cv.wait_timeout(guard, remaining);
        }
    }

    pub fn lifecycle(&self) -> String {
        self.snapshot().pointer("/run/lifecycle").and_then(Value::as_str).unwrap_or("stopped").to_string()
    }

    /// Stop anything unfinished, let the pump consume cleanup events and wait
    /// for the worker coordinator. Published outputs are untouched.
    pub fn shutdown(&mut self) {
        {
            let mut guard = self.shared.lock_session();
            guard.request_stop_for_shutdown();
        }
        let pump = self.shared.pump.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(handle) = pump {
            let _ = handle.join();
        }
        let leftover = {
            let mut guard = self.shared.lock_session();
            guard.take_leftover_control_after_pump()
        };
        drop(leftover);
    }
}

impl Drop for Driver {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// A paused/active session must never be left running when a command returns.
pub fn action_str(action: &str) -> Value {
    json!({"action": action})
}

pub fn canonical_path(path: &str) -> PathBuf {
    PathBuf::from(path)
}
