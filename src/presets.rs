//! Compatibility facade for the original preset module.
//!
//! Formats, quality tiers, resolutions and the backend tables now live in
//! [`crate::formats`]. Existing imports through `presets::*` keep resolving to
//! the same names.

pub use crate::formats::*;