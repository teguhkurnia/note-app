//! The display model shared by every suggestion popup.
//!
//! The `/` command menu, the code-fence language menu and the `:emoji` menu are
//! the same widget: a header showing what is being typed, and a list of rows
//! with an optional glyph, a short lead and a longer detail. They differ only in
//! where the rows come from, so the renderer takes this spec and knows nothing
//! about commands, languages or emoji.

use gpui_kit::SharedString;

/// One row in a suggestion popup.
pub struct SuggestionRow {
    /// Optional glyph shown before the lead, e.g. the emoji itself. Emoji rows
    /// would be unreadable as a shortcode alone.
    pub glyph: Option<SharedString>,
    /// Optional icon drawn before the lead, e.g. the link glyph on paste rows.
    pub icon: Option<gpui_kit::assets::IconName>,
    /// Short token on the left, e.g. `task` or `rust`.
    pub lead: SharedString,
    /// Longer description on the right, e.g. `Task item` or `Rust`.
    pub detail: SharedString,
    /// When set, the detail is right-aligned as a monospace preview (the link
    /// formats show their Markdown shape this way).
    pub preview: bool,
}

/// Everything the popup needs to draw itself.
pub struct SuggestionSpec {
    /// Text shown above the list, e.g. `/tas` or ` ```ru `.
    pub header: String,
    /// Buffer row of the trigger; resolved to a screen position at render time.
    pub row: usize,
    pub rows: Vec<SuggestionRow>,
    pub selected: usize,
    /// Width of the lead column, so a longer token list stays aligned.
    pub lead_w: f32,
    /// Width of the whole popup. Link rows carry a label plus a Markdown preview
    /// and need more room than the command and emoji lists.
    pub width: f32,
}
