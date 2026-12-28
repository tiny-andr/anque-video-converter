//! Anque Video Converter - core library shared by the app and its tests.

// egui 0.38 deprecates `Id::new` in favour of `Id::unique` / `IdSalt`, which
// have different semantics. Every id here is built from a stable literal or a
// stable widget key, so keep using `Id::new` until the call sites are migrated
// deliberately (not with a blind mechanical replacement).
#![allow(deprecated)]

pub mod a11y;
pub mod app;
pub mod batch_plan;
pub mod cli;
pub mod engine;
pub mod explorer;
pub mod estimate;
pub mod ffmpeg;
pub mod formats;
pub mod gl_fallback;
pub mod hdr2sdr;
pub mod i18n;
pub mod icons;
pub mod merge;
pub mod naming;
pub mod notifications;
pub mod onboarding;
pub mod p0;
pub mod platform;
pub mod presets;
pub mod preview;
pub mod progress;
pub mod settings;
pub mod shell_integration;
pub mod subtitles;
pub mod subtitle_style;
pub mod target_size;
pub mod task_exec;
pub mod task_model;
pub mod theme;
pub mod update;
pub mod worker;

#[cfg(feature = "test-hooks")]
pub mod test_hooks;
