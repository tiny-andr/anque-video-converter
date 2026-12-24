//! Headless conversion engine shared by the production CLI and the opt-in
//! loopback test adapter. It never constructs an egui window.

pub mod runtime;
pub mod session;

pub use runtime::ServerShared;
pub use session::HeadlessSession;

/// Version of the headless control surface.
pub const API_VERSION: u32 = 1;

use std::path::PathBuf;

/// How a headless session may use the persisted GUI preferences file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConfigAccess {
    /// No preferences file at all.
    None,
    /// Load preferences, never write them (production CLI).
    ReadOnly(PathBuf),
    /// Load and save preferences (GUI-like/test sessions).
    ReadWrite(PathBuf),
}

/// Which output directories a session is allowed to create and write into.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OutputPolicy {
    /// Any user-chosen directory (production CLI).
    Any,
    /// Confined to the test root (opt-in HTTP test adapter).
    Under(PathBuf),
}

/// Options for opening a headless session. Credentials only apply to the
/// loopback test adapter; the CLI leaves the token empty.
pub struct SessionOptions {
    pub config: ConfigAccess,
    pub output_policy: OutputPolicy,
    pub ffmpeg: Option<String>,
    pub token: Option<String>,
}
