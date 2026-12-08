//! Actions, key bindings, and persisted UI preferences.
//!
//! Preferences live in `config.json` next to the notes and index, so panel
//! widths and the editor mode survive a restart without touching note data.

use gpui_kit::App;
use serde::{Deserialize, Serialize};
use shared::AppPaths;

use crate::state::EditorMode;

pub const LANGUAGE_LIST_MAX_H: f32 = 150.;
pub const LANGUAGE_ROW_H: f32 = 26.;

/// Keyboard shortcuts, dispatched to the focused `Workspace`.
pub mod actions {
    gpui_kit::actions!(
        note_app,
        [
            NewNote,
            SaveNote,
            Quit,
            FocusFilter,
            ToggleSidebar,
            ToggleFocusMode,
            ToggleEditorMode,
            SlashConfirm,
            SlashUp,
            SlashDown,
            SlashDismiss,
        ]
    );
}

/// Context that the slash menu's keys are bound in.
///
/// The wrapper around the editor declares it (alongside `Input`) only while the
/// menu is open, so the keymap prefers these bindings over the editor's own
/// Enter and arrow bindings for exactly that window.
pub const SLASH_CONTEXT: &str = "SlashMenu";

/// The context that gives our bindings precedence while the workspace is focused.
pub const KEY_CONTEXT: &str = "NoteApp";

/// Registers the app's key bindings. `secondary` maps to Cmd on macOS and Ctrl
/// elsewhere, so one binding serves both.
///
/// Two deliberate choices:
///
/// - [`KeyBinding::load`] instead of [`KeyBinding::new`]: `new` parses with a
///   dummy keyboard mapper that does not understand `secondary-`, and panics.
/// - Every binding carries [`KEY_CONTEXT`] instead of an empty context. A
///   binding with no context is weighted as *deepest* by the keymap
///   (`binding_enabled` returns `contexts.len()`), which would override the
///   editor's own bindings — `Ctrl+F` would steal the editor's find. With the
///   context set, a focused input outranks the app and keeps its shortcuts.
pub fn bind_keys(cx: &mut App) {
    use actions::*;
    use gpui_kit::{Action, KeyBinding, KeyBindingContextPredicate};

    let context = std::rc::Rc::new(
        KeyBindingContextPredicate::parse(KEY_CONTEXT)
            .expect("the app key context is a valid identifier"),
    );

    let bindings = [
        ("secondary-n", Box::new(NewNote) as Box<dyn Action>),
        ("secondary-s", Box::new(SaveNote)),
        ("secondary-q", Box::new(Quit)),
        ("secondary-f", Box::new(FocusFilter)),
        ("secondary-\\", Box::new(ToggleSidebar)),
        ("secondary-shift-f", Box::new(ToggleFocusMode)),
        ("secondary-e", Box::new(ToggleEditorMode)),
    ];

    // Slash-menu keys. Bound under `SLASH_CONTEXT` so they can take Enter and
    // the arrows away from the editor when the menu is showing.
    let slash_context = std::rc::Rc::new(
        KeyBindingContextPredicate::parse(SLASH_CONTEXT)
            .expect("the slash key context is a valid predicate"),
    );
    let slash_bindings = [
        ("enter", Box::new(SlashConfirm) as Box<dyn Action>),
        ("up", Box::new(SlashUp)),
        ("down", Box::new(SlashDown)),
        ("escape", Box::new(SlashDismiss)),
    ];
    let mut loaded: Vec<KeyBinding> = slash_bindings
        .into_iter()
        .filter_map(|(keystrokes, action)| {
            KeyBinding::load(
                keystrokes,
                action,
                Some(slash_context.clone()),
                false,
                None,
                cx,
            )
            .ok()
        })
        .collect();

    loaded.extend(
        bindings
            .into_iter()
            .filter_map(|(keystrokes, action)| {
                let context = context.clone();
                match KeyBinding::load(keystrokes, action, Some(context), false, None, cx) {
                    Ok(binding) => Some(binding),
                    Err(err) => {
                        tracing::warn!("skipping key binding {keystrokes}: {err}");
                        None
                    }
                }
            })
            .collect::<Vec<_>>(),
    );

    cx.bind_keys(loaded);
}

/// Persisted window state. Every field is optional so an older or partially
/// written config still loads.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Config {
    #[serde(default)]
    pub sidebar_width: Option<f32>,
    #[serde(default)]
    pub list_width: Option<f32>,
    #[serde(default)]
    pub editor_mode: Option<String>,
}

impl Config {
    /// Reads `config.json`, falling back to defaults for a missing or unreadable
    /// file. Preferences are a convenience, never a reason to fail startup.
    pub fn load(paths: &AppPaths) -> Self {
        std::fs::read_to_string(paths.config_file())
            .ok()
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default()
    }

    /// Writes the config, creating the data directory if needed.
    pub fn save(&self, paths: &AppPaths) {
        let _ = paths.ensure();
        if let Ok(raw) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(paths.config_file(), raw);
        }
    }

    pub fn mode(&self) -> EditorMode {
        match self.editor_mode.as_deref() {
            Some("edit") => EditorMode::Edit,
            Some("preview") => EditorMode::Preview,
            _ => EditorMode::Split,
        }
    }
}

impl EditorMode {
    /// Stable identifier used in `config.json`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Edit => "edit",
            Self::Split => "split",
            Self::Preview => "preview",
        }
    }

    /// Cycles Edit → Split → Preview → Edit for the toggle shortcut.
    pub fn next(self) -> Self {
        match self {
            Self::Edit => Self::Split,
            Self::Split => Self::Preview,
            Self::Preview => Self::Edit,
        }
    }
}
