//! Layout and timing constants shared by the shell and its views.

pub const SIDEBAR_WIDTH: f32 = 240.0;
pub const SIDEBAR_MIN_WIDTH: f32 = 200.0;
pub const SIDEBAR_MAX_WIDTH: f32 = 340.0;

pub const NOTE_LIST_WIDTH: f32 = 340.0;
pub const NOTE_LIST_MIN_WIDTH: f32 = 260.0;
pub const NOTE_LIST_MAX_WIDTH: f32 = 520.0;

pub const MIN_WINDOW_WIDTH: f32 = 900.0;
pub const MIN_WINDOW_HEIGHT: f32 = 600.0;

/// Idle delay before an edited note is written to disk.
pub const AUTOSAVE_DEBOUNCE_MS: u64 = 400;

/// Delay before a typed filter query is applied to the note list.
pub const FILTER_DEBOUNCE_MS: u64 = 150;

/// How long a transient toast stays on screen.
pub const TOAST_DURATION_MS: u64 = 2200;
