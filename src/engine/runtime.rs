//! Shared in-process host for a [`super::HeadlessSession`]: a mutex-protected
//! session, a condition variable for event watchers, and the pump thread that
//! feeds worker events back into the session. Transport adapters (the CLI and
//! the opt-in HTTP test server) own their own I/O around this host.

use std::net::{SocketAddr, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU16, AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::Duration;

use super::session::HeadlessSession;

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
    pub fn new(session: HeadlessSession, token: String) -> Self {
        Self {
            token,
            session: Mutex::new(session),
            cv: Condvar::new(),
            shutting_down: AtomicBool::new(false),
            active_connections: AtomicUsize::new(0),
            port: AtomicU16::new(0),
            pump: Mutex::new(None),
        }
    }

    pub fn lock_session(&self) -> MutexGuard<'_, HeadlessSession> {
        self.session.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn is_shutting_down(&self) -> bool {
        self.shutting_down.load(Ordering::SeqCst)
    }

    /// Begin shutdown exactly once: wake long-poll waiters and, for the HTTP
    /// test adapter, poke the accept loop through a loopback connection.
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
