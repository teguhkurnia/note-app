//! Platform-independent utilities shared by every note-app target.
//!
//! This crate deliberately has no UI dependency so that a future mobile or web
//! shell can reuse the same paths, time formatting, and semantic color tokens.

pub mod constants;
pub mod error;
pub mod paths;
pub mod theme;
pub mod time;

pub use error::{Error, Result};
pub use paths::{AppPaths, DATA_DIR_ENV};
pub use time::Timestamp;
