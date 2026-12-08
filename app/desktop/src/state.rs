//! Application state: the note store plus the currently open note and its
//! debounced autosave.

use std::time::Duration;

use gpui_kit::component::input::{EditorState, InputEvent};
use gpui_kit::*;
use note_core::{Note, NoteFilter, NoteId, NoteStatus, NoteStore, NotebookId};
use shared::constants::{AUTOSAVE_DEBOUNCE_MS, FILTER_DEBOUNCE_MS};

use crate::prefs::LANGUAGE_ROW_H;

/// Which suggestion popup is showing, if any.
///
/// Both menus share one renderer; this is how the workspace says which one is
/// open and where its rows come from.
pub enum ActiveMenu {
    Slash(SlashMenu),
    Language(LanguageMenu),
    Emoji(EmojiMenu),
}

/// The state of the `:name:` emoji menu.
pub struct EmojiMenu {
    pub trigger: note_core::emoji::EmojiQuery,
    pub matches: Vec<&'static note_core::emoji::EmojiSuggestion>,
    pub selected: usize,
    pub row: usize,
}

impl EmojiMenu {
    fn new(trigger: note_core::emoji::EmojiQuery, row: usize) -> Option<Self> {
        let matches = note_core::emoji::matching(&trigger.query);
        if matches.is_empty() {
            return None;
        }
        Some(Self {
            trigger,
            matches,
            selected: 0,
            row,
        })
    }

    pub fn current(&self) -> Option<&'static note_core::emoji::EmojiSuggestion> {
        self.matches.get(self.selected).copied()
    }
}

impl ActiveMenu {
    /// The display model for the shared popup renderer.
    pub fn spec(&self) -> crate::suggestion::SuggestionSpec {
        use crate::suggestion::{SuggestionRow, SuggestionSpec};

        match self {
            Self::Slash(menu) => SuggestionSpec {
                header: format!("/{}", menu.trigger.query),
                row: menu.row,
                rows: menu
                    .matches
                    .iter()
                    .map(|command| SuggestionRow {
                        glyph: None,
                        lead: command.name.into(),
                        detail: command.description.into(),
                    })
                    .collect(),
                selected: menu.selected,
                lead_w: 84.,
            },
            Self::Language(menu) => SuggestionSpec {
                header: format!("``{}", menu.trigger.query),
                row: menu.row,
                rows: menu
                    .matches
                    .iter()
                    .map(|language| SuggestionRow {
                        glyph: None,
                        lead: language.name.clone().into(),
                        detail: language.title.clone().into(),
                    })
                    .collect(),
                selected: menu.selected,
                lead_w: 150.,
            },
            Self::Emoji(menu) => SuggestionSpec {
                header: format!(":{}", menu.trigger.query),
                row: menu.row,
                rows: menu
                    .matches
                    .iter()
                    .map(|emoji| SuggestionRow {
                        glyph: Some(emoji.glyph.clone().into()),
                        lead: format!(":{}:", emoji.shortcode).into(),
                        detail: emoji.name.clone().into(),
                    })
                    .collect(),
                selected: menu.selected,
                // Wider: the glyph sits before the shortcode column.
                lead_w: 130.,
            },
        }
    }

    /// Header line: what the user has typed of the trigger.
    ///
    /// Built directly rather than through `spec()`, because callers use it only
    /// to detect a change and building the full row list there would allocate
    /// every row on each keystroke.
    pub fn header(&self) -> String {
        match self {
            Self::Slash(menu) => format!("/{}", menu.trigger.query),
            Self::Language(menu) => format!("``{}", menu.trigger.query),
            Self::Emoji(menu) => format!(":{}", menu.trigger.query),
        }
    }

    /// Whether both menus come from the same trigger, so the highlight can be
    /// preserved across a refresh.
    pub fn same_kind(&self, other: &Self) -> bool {
        matches!(
            (self, other),
            (Self::Slash(_), Self::Slash(_))
                | (Self::Language(_), Self::Language(_))
                | (Self::Emoji(_), Self::Emoji(_))
        )
    }

    pub fn selected(&self) -> usize {
        match self {
            Self::Slash(menu) => menu.selected,
            Self::Language(menu) => menu.selected,
            Self::Emoji(menu) => menu.selected,
        }
    }

    pub fn len(&self) -> usize {
        match self {
            Self::Slash(menu) => menu.matches.len(),
            Self::Language(menu) => menu.matches.len(),
            Self::Emoji(menu) => menu.matches.len(),
        }
    }

    /// Moves the highlight, wrapping at both ends.
    pub fn move_selection(&mut self, delta: isize) {
        let len = self.len() as isize;
        if len == 0 {
            return;
        }
        let current = self.selected() as isize;
        let next = (current + delta).rem_euclid(len) as usize;
        match self {
            Self::Slash(menu) => menu.selected = next,
            Self::Language(menu) => menu.selected = next,
            Self::Emoji(menu) => menu.selected = next,
        }
    }

    /// Sets the highlight, e.g. when a row is clicked.
    pub fn select(&mut self, index: usize) {
        match self {
            Self::Slash(menu) => menu.selected = index,
            Self::Language(menu) => menu.selected = index,
            Self::Emoji(menu) => menu.selected = index,
        }
    }
}

/// Which panes the editor shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EditorMode {
    /// Markdown source only.
    Edit,
    /// Source next to a rendered preview.
    #[default]
    Split,
    /// Rendered preview only.
    Preview,
}

/// What the user selected in the sidebar, used to build a [`NoteFilter`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum SidebarSelection {
    #[default]
    AllNotes,
    Templates,
    Notebook(NotebookId),
    Status(NoteStatus),
    Tag(String),
    Trash,
}

impl SidebarSelection {
    pub fn title(&self, notebook_name: Option<&str>) -> String {
        match self {
            Self::AllNotes => "All Notes".to_string(),
            Self::Templates => "Note Templates".to_string(),
            Self::Notebook(id) => notebook_name
                .map(|n| n.to_string())
                .unwrap_or_else(|| id.as_str().to_string()),
            Self::Status(status) => status.label().to_string(),
            Self::Tag(tag) => format!("#{tag}"),
            Self::Trash => "Trash".to_string(),
        }
    }

    pub fn to_filter(&self, query: &str) -> NoteFilter {
        let mut filter = NoteFilter {
            query: query.to_string(),
            ..Default::default()
        };
        match self {
            Self::AllNotes => {}
            Self::Templates => filter.templates_only = true,
            Self::Notebook(id) => filter.notebook = Some(id.clone()),
            Self::Status(status) => filter.status = Some(*status),
            Self::Tag(tag) => filter.tag = Some(tag.clone()),
            Self::Trash => filter.trash = true,
        }
        filter
    }
}

/// The open note being edited, with its editor state and autosave task.
pub struct OpenNote {
    pub note: Note,
    pub editor: Entity<EditorState>,
    dirty: bool,
    save_task: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl OpenNote {
    pub fn new(note: Note, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let editor = cx.new(|cx| {
            EditorState::new(window, cx)
                .language("markdown")
                .line_number(true)
                .folding(false)
                .default_value(note.body.clone())
        });

        let subscription = cx.subscribe_in(&editor, window, |this, _state, event, window, cx| {
            if matches!(event, InputEvent::Change) {
                this.on_edited(window, cx);
            }
        });

        Self {
            note,
            editor,
            dirty: false,
            save_task: None,
            _subscriptions: vec![subscription],
        }
    }

    /// Pulls the current editor text into the note and schedules a save.
    fn on_edited(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.note.body = self.editor.read(cx).value().to_string();
        self.schedule_save(window, cx);
        cx.notify();
    }

    /// Marks the note dirty and (re)arms the debounce timer. Replacing the task
    /// cancels the previous timer, so only the last change in a burst writes.
    fn schedule_save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.dirty = true;
        self.save_task = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(AUTOSAVE_DEBOUNCE_MS))
                .await;
            this.update_in(cx, |this, _window, cx| {
                this.flush(cx);
            })
            .ok();
        }));
    }

    /// Writes the note if there are unsaved edits. Called by the debounce timer
    /// and before switching away from the note.
    pub fn flush(&mut self, cx: &mut Context<Self>) {
        if !self.dirty {
            return;
        }
        self.dirty = false;
        self.note.updated = shared::Timestamp::now();
        let note = self.note.clone();
        if let Err(err) = store_mut(cx).save(&note) {
            // Keep the note marked dirty so the next edit retries the write.
            self.dirty = true;
            tracing::error!("failed to save note {}: {err}", note.id);
        }
    }

    /// Changes the title and persists it immediately, since it also renames
    /// the file on disk.
    pub fn set_title(&mut self, title: String, cx: &mut Context<Self>) {
        let title = if title.trim().is_empty() {
            "Untitled".to_string()
        } else {
            title.trim().to_string()
        };
        if self.note.title == title {
            return;
        }
        self.note.title = title;
        self.dirty = true;
        self.flush(cx);
        cx.notify();
    }

    pub fn set_status(&mut self, status: NoteStatus, cx: &mut Context<Self>) {
        self.note.status = status;
        self.dirty = true;
        self.flush(cx);
        cx.notify();
    }

    pub fn set_notebook(&mut self, notebook: NotebookId, cx: &mut Context<Self>) {
        if self.note.notebook == notebook {
            return;
        }
        self.note.notebook = notebook;
        self.dirty = true;
        self.flush(cx);
        cx.notify();
    }

    pub fn add_tag(&mut self, tag: String, cx: &mut Context<Self>) {
        let tag = tag.trim().trim_start_matches('#').to_string();
        if tag.is_empty() || self.note.tags.iter().any(|t| t.eq_ignore_ascii_case(&tag)) {
            return;
        }
        self.note.tags.push(tag);
        self.dirty = true;
        self.flush(cx);
        cx.notify();
    }

    pub fn remove_tag(&mut self, tag: &str, cx: &mut Context<Self>) {
        self.note.tags.retain(|t| t != tag);
        self.dirty = true;
        self.flush(cx);
        cx.notify();
    }

    /// Wraps the selection in `marker`, or inserts an empty pair and puts the
    /// caret between them so the user can type immediately.
    pub fn wrap_selection(&mut self, marker: &str, window: &mut Window, cx: &mut Context<Self>) {
        let editor = self.editor.clone();
        editor.update(cx, |state, cx| {
            let selection = state.selected_range();
            let selected = state.value()[selection.clone()].to_string();
            let signed = state.is_selection_reversed();

            if selected.is_empty() {
                state.insert(format!("{marker}{marker}"), window, cx);
                let caret = selection.start + marker.len();
                state.set_selected_range(caret..caret, cx);
            } else {
                state.replace(format!("{marker}{selected}{marker}"), window, cx);
                let start = selection.start + marker.len();
                state.set_selected_range_with_direction(start..start + selected.len(), signed, cx);
            }
        });
        // Pull the new text into the note right away so the preview follows.
        self.note.body = self.editor.read(cx).value().to_string();
        self.schedule_save(window, cx);
        cx.notify();
    }

    /// Rewrites one task marker in the body, keeping the rest of the text
    /// intact. Called when a checkbox in the preview is clicked.
    pub fn toggle_task_at(
        &mut self,
        marker_range: std::ops::Range<usize>,
        checked: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let marker = if checked { "[x]" } else { "[ ]" };
        if marker_range.end > self.note.body.len() {
            return;
        }
        self.note.body.replace_range(marker_range, marker);

        // Keep the source editor in step so switching modes shows the change.
        let body = self.note.body.clone();
        self.editor
            .update(cx, |state, cx| state.set_value(body, window, cx));
        self.dirty = true;
        self.flush(cx);
        cx.notify();
    }

    /// Inserts a markdown link. With a selection, the text becomes the link
    /// label and the URL placeholder is selected so it can be typed over.
    pub fn insert_link(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let editor = self.editor.clone();
        editor.update(cx, |state, cx| {
            let selection = state.selected_range();
            let label = state.value()[selection.clone()].to_string();
            let label = if label.is_empty() {
                "link text".to_string()
            } else {
                label
            };

            state.replace(format!("[{label}](url)"), window, cx);
            // Select `url` so the next keystroke replaces it.
            let url_start = selection.start + 1 + label.len() + 2;
            state.set_selected_range(url_start..url_start + 3, cx);
        });

        self.note.body = self.editor.read(cx).value().to_string();
        self.schedule_save(window, cx);
        cx.notify();
    }

    /// Toggles a line prefix (`- `, `- [ ] `, `> `, `1. `) on every selected
    /// line, removing it when all lines already carry it.
    pub fn toggle_line_prefix(
        &mut self,
        prefix: &str,
        numbered: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let editor = self.editor.clone();
        editor.update(cx, |state, cx| {
            let text = state.value().to_string();
            let selection = state.selected_range();

            // Expand to whole lines.
            let start = text[..selection.start].rfind('\n').map_or(0, |i| i + 1);
            let end = text[selection.start..]
                .find('\n')
                .map_or(text.len(), |i| selection.start + i);
            let block = &text[start..end];

            let lines: Vec<&str> = block.split('\n').collect();
            let all_prefixed = lines.iter().all(|line| {
                let t = line.trim_start();
                if numbered {
                    // `1. `, `2. ` … any digit run followed by ". "
                    t.split_once(". ").is_some_and(|(n, _)| {
                        !n.is_empty() && n.chars().all(|c| c.is_ascii_digit())
                    })
                } else {
                    t.starts_with(prefix)
                }
            });

            let mut rebuilt = String::with_capacity(block.len() + lines.len() * 4);
            for (ix, line) in lines.iter().enumerate() {
                if ix > 0 {
                    rebuilt.push('\n');
                }
                let indent = &line[..line.len() - line.trim_start().len()];
                let body = line.trim_start();
                if all_prefixed {
                    let stripped = if numbered {
                        body.split_once(". ").map(|(_, rest)| rest).unwrap_or(body)
                    } else {
                        body.strip_prefix(prefix).unwrap_or(body)
                    };
                    rebuilt.push_str(indent);
                    rebuilt.push_str(stripped);
                } else {
                    rebuilt.push_str(indent);
                    if numbered {
                        rebuilt.push_str(&format!("{}. ", ix + 1));
                    } else {
                        rebuilt.push_str(prefix);
                    }
                    rebuilt.push_str(body);
                }
            }

            if rebuilt != block {
                state.set_selected_range(start..end, cx);
                state.replace(rebuilt, window, cx);
            }
        });

        self.note.body = self.editor.read(cx).value().to_string();
        self.schedule_save(window, cx);
        cx.notify();
    }
}

impl Render for OpenNote {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        // The editor pane renders `self.editor`; this view exists to own state.
        div().size_full().child(self.editor.clone())
    }
}

/// The app-wide store global.
pub struct NotesGlobal {
    pub store: NoteStore,
    pub notebooks: Vec<note_core::Notebook>,
}

impl Global for NotesGlobal {}

/// Installs the store so every view can reach it without threading a handle.
pub fn install(store: NoteStore, notebooks: Vec<note_core::Notebook>, cx: &mut App) {
    cx.set_global(NotesGlobal { store, notebooks });
}

/// Read-only access to the global store.
pub fn store(cx: &App) -> &NoteStore {
    &cx.global::<NotesGlobal>().store
}

/// Mutable access to the global store.
pub fn store_mut(cx: &mut App) -> &mut NoteStore {
    &mut cx.global_mut::<NotesGlobal>().store
}

/// The notebooks known to the app.
pub fn notebooks(cx: &App) -> &[note_core::Notebook] {
    &cx.global::<NotesGlobal>().notebooks
}

/// Human-readable label for a notebook id.
pub fn notebook_name(cx: &App, id: &NotebookId) -> String {
    notebooks(cx)
        .iter()
        .find(|n| &n.id == id)
        .map(|n| n.name.clone())
        .unwrap_or_else(|| id.as_str().to_string())
}

/// A soft toast shown at the bottom of the window.
pub struct Toast {
    pub message: String,
    /// Monotonic id for this toast. A timer only clears the toast it was
    /// started for, so a newer message is not dismissed by an older timer.
    id: u64,
}

/// The state of the code-fence language menu.
pub struct LanguageMenu {
    pub trigger: note_core::language::FenceQuery,
    /// Languages matching the typed prefix.
    pub matches: Vec<note_core::language::Language>,
    pub selected: usize,
    /// Buffer row of the fence line, resolved to a screen position at render.
    pub row: usize,
}

impl LanguageMenu {
    fn new(trigger: note_core::language::FenceQuery, row: usize) -> Option<Self> {
        let matches = note_core::language::matching(&trigger.query);
        if matches.is_empty() {
            return None;
        }
        Some(Self {
            trigger,
            matches,
            selected: 0,
            row,
        })
    }

    pub fn current(&self) -> Option<&note_core::language::Language> {
        self.matches.get(self.selected)
    }
}

/// The state of the `/` menu: where the trigger is and which row is picked.
pub struct SlashMenu {
    pub trigger: note_core::slash::SlashQuery,
    /// Rows currently shown, already filtered by the typed query.
    pub matches: Vec<&'static note_core::slash::SlashCommand>,
    /// Highlighted row.
    pub selected: usize,
    /// Buffer row holding the trigger. The screen position is resolved when
    /// rendering, because the row is not laid out yet at the moment the trigger
    /// is first detected.
    pub row: usize,
}

impl SlashMenu {
    /// Builds the menu for a trigger, or `None` when nothing matches so an
    /// unknown `/word` does not leave an empty popup on screen.
    fn new(trigger: note_core::slash::SlashQuery, row: usize) -> Option<Self> {
        let matches = note_core::slash::filtered(&trigger.query);
        if matches.is_empty() {
            return None;
        }
        Some(Self {
            trigger,
            matches,
            selected: 0,
            row,
        })
    }

    pub fn current(&self) -> Option<&'static note_core::slash::SlashCommand> {
        self.matches.get(self.selected).copied()
    }
}

/// The root view: owns the sidebar selection, filter text, and open note.
pub struct Workspace {
    pub selection: SidebarSelection,
    pub filter_input: Entity<gpui_kit::component::input::InputState>,
    pub title_input: Entity<gpui_kit::component::input::InputState>,
    pub tag_input: Entity<gpui_kit::component::input::InputState>,
    pub open: Option<Entity<OpenNote>>,
    pub mode: EditorMode,
    pub tag_editor_visible: bool,
    /// The suggestion popup that is open, if any. One field for both menus: the
    /// renderer takes a single display model, so the view never needs to know
    /// which kind is showing.
    pub active_menu: Option<ActiveMenu>,
    /// Set for one edit after a suggestion is applied, so the inserted text
    /// cannot immediately re-arm the menu.
    suppress_suggestion_once: bool,
    /// Scroll state of the suggestion popup, shared by both menus.
    pub suggestion_scroll: ScrollHandle,
    /// Kept alive so the editor's changes keep feeding `refresh_slash`.
    slash_subscription: Option<Subscription>,
    /// Kept alive so selection changes reposition the selection toolbar.
    selection_subscription: Option<Subscription>,
    /// Makes the workspace root a keyboard target so window key bindings reach
    /// its `on_action` handlers.
    pub focus_handle: FocusHandle,
    /// Where the selection toolbar should appear: the top-left of the selected
    /// text, in window coordinates. `None` when nothing is selected.
    pub selection_anchor: Option<gpui_kit::Point<gpui_kit::Pixels>>,
    /// Height of the window content area, recorded each frame. The slash menu
    /// uses it to decide whether it fits below the active line.
    pub window_height: gpui_kit::Pixels,
    /// Persisted panel widths, read once at startup and rewritten on resize.
    pub sidebar_width: f32,
    pub list_width: f32,
    pub sidebar_collapsed: bool,
    query: String,
    _subscriptions: Vec<Subscription>,
    filter_task: Option<Task<()>>,
    title_task: Option<Task<()>>,
    pub toast: Option<Toast>,
    /// Counter feeding `Toast::id`.
    toast_seq: u64,
    /// Kept alive so the dismiss timer is not cancelled immediately.
    toast_task: Option<Task<()>>,
}

impl Workspace {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let filter_input = cx.new(|cx| {
            gpui_kit::component::input::InputState::new(window, cx).placeholder("Filter")
        });
        let title_input = cx.new(|cx| {
            gpui_kit::component::input::InputState::new(window, cx).placeholder("Untitled")
        });
        let tag_input = cx.new(|cx| {
            gpui_kit::component::input::InputState::new(window, cx).placeholder("Add tag…")
        });

        let filter_sub =
            cx.subscribe_in(&filter_input, window, |this, state, event, window, cx| {
                if matches!(event, InputEvent::Change) {
                    this.on_filter_typed(state.read(cx).value().to_string(), window, cx);
                }
            });
        let title_sub = cx.subscribe_in(&title_input, window, |this, state, event, window, cx| {
            if matches!(event, InputEvent::Change) {
                this.on_title_typed(state.read(cx).value().to_string(), window, cx);
            }
        });
        let tag_sub = cx.subscribe_in(&tag_input, window, |this, state, event, window, cx| {
            if let InputEvent::PressEnter { .. } = event {
                let tag = state.read(cx).value().to_string();
                this.commit_tag(tag, window, cx);
            }
        });

        let config = crate::prefs::Config::load(store(cx).paths());

        let mut this = Self {
            selection: SidebarSelection::AllNotes,
            filter_input,
            title_input,
            tag_input,
            open: None,
            mode: config.mode(),
            tag_editor_visible: false,
            suppress_suggestion_once: false,
            suggestion_scroll: ScrollHandle::new(),
            slash_subscription: None,
            selection_subscription: None,
            focus_handle: cx.focus_handle(),
            selection_anchor: None,
            window_height: px(0.),
            sidebar_width: config
                .sidebar_width
                .unwrap_or(shared::constants::SIDEBAR_WIDTH),
            list_width: config
                .list_width
                .unwrap_or(shared::constants::NOTE_LIST_WIDTH),
            sidebar_collapsed: false,
            query: String::new(),
            _subscriptions: vec![filter_sub, title_sub, tag_sub],
            filter_task: None,
            title_task: None,
            toast: None,
            toast_seq: 0,
            toast_task: None,
            active_menu: None,
        };

        // Open the most recent note so the first launch is not an empty canvas.
        this.open_most_recent(window, cx);
        this
    }

    /// Applies a toolbar command to the open note's editor.
    pub fn apply_format(
        &mut self,
        format: crate::views::editor_pane::Format,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use crate::views::editor_pane::Format;

        let Some(open) = self.open.clone() else {
            return;
        };
        open.update(cx, |note, cx| match format {
            Format::Bold => note.wrap_selection("**", window, cx),
            Format::Italic => note.wrap_selection("*", window, cx),
            Format::Strike => note.wrap_selection("~~", window, cx),
            Format::Code => note.wrap_selection("`", window, cx),
            Format::Link => note.insert_link(window, cx),
            Format::BulletList => note.toggle_line_prefix("- ", false, window, cx),
            Format::TaskList => note.toggle_line_prefix("- [ ] ", false, window, cx),
            Format::Quote => note.toggle_line_prefix("> ", false, window, cx),
        });
        cx.notify();
    }

    /// Shows or hides the inline tag editor.
    pub fn toggle_tag_editor(&mut self, cx: &mut Context<Self>) {
        self.tag_editor_visible = !self.tag_editor_visible;
        cx.notify();
    }

    /// Adds the typed tag to the open note and clears the field.
    fn commit_tag(&mut self, tag: String, window: &mut Window, cx: &mut Context<Self>) {
        let tag = tag.trim().trim_start_matches('#').to_string();
        if tag.is_empty() {
            return;
        }
        if let Some(open) = self.open.clone() {
            open.update(cx, |note, cx| note.add_tag(tag, cx));
            self.tag_input
                .update(cx, |input, cx| input.set_value("", window, cx));
            self.tag_editor_visible = false;
            cx.notify();
        }
    }

    /// Removes a tag from the open note.
    pub fn remove_tag(&mut self, tag: &str, cx: &mut Context<Self>) {
        if let Some(open) = self.open.clone() {
            let tag = tag.to_string();
            open.update(cx, |note, cx| note.remove_tag(&tag, cx));
            cx.notify();
        }
    }

    /// Sets the status of the open note.
    pub fn set_status(&mut self, status: NoteStatus, cx: &mut Context<Self>) {
        if let Some(open) = self.open.clone() {
            open.update(cx, |note, cx| note.set_status(status, cx));
            cx.notify();
        }
    }

    /// Switches the editor pane mode.
    pub fn set_mode(&mut self, mode: EditorMode, cx: &mut Context<Self>) {
        if self.mode == mode {
            return;
        }
        self.flush_open(cx);
        self.mode = mode;
        self.save_preferences(cx);
        cx.notify();
    }

    /// Persists panel widths and the editor mode. Cheap: one small file.
    pub fn save_preferences(&self, cx: &App) {
        let config = crate::prefs::Config {
            sidebar_width: Some(self.sidebar_width),
            list_width: Some(self.list_width),
            editor_mode: Some(self.mode.as_str().to_string()),
        };
        config.save(store(cx).paths());
    }

    /// Records the widths the user dragged to, and persists them.
    pub fn set_panel_widths(&mut self, sidebar: f32, list: f32, cx: &mut Context<Self>) {
        if (self.sidebar_width - sidebar).abs() < 0.5 && (self.list_width - list).abs() < 0.5 {
            return;
        }
        self.sidebar_width = sidebar;
        self.list_width = list;
        self.save_preferences(cx);
    }

    /// Toggles the sidebar column without losing its remembered width.
    pub fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        self.sidebar_collapsed = !self.sidebar_collapsed;
        cx.notify();
    }

    /// Creates a note and selects the title so it can be typed over right away.
    pub fn new_note_shortcut(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.create_note(window, cx);
        let title_input = self.title_input.clone();
        window.defer(cx, move |window, cx| {
            title_input.update(cx, |input, cx| {
                let len = input.value().len();
                input.set_selected_range(0..len, cx);
                input.focus(window, cx);
            });
        });
    }

    /// Puts the caret in the filter box.
    pub fn focus_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let filter = self.filter_input.clone();
        filter.update(cx, |input, cx| input.focus(window, cx));
        cx.notify();
    }

    /// Debounced title edits: the title also renames the file, so wait for the
    /// user to pause instead of writing on every keystroke.
    fn on_title_typed(&mut self, value: String, window: &mut Window, cx: &mut Context<Self>) {
        self.title_task = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(AUTOSAVE_DEBOUNCE_MS))
                .await;
            this.update_in(cx, |this, _window, cx| {
                if let Some(open) = this.open.clone() {
                    open.update(cx, |note, cx| note.set_title(value.clone(), cx));
                    cx.notify();
                }
            })
            .ok();
        }));
    }

    /// Pushes the open note's title into the title input without echoing a
    /// change event back into the note.
    fn sync_title_input(&mut self, note: &Note, window: &mut Window, cx: &mut Context<Self>) {
        self.title_input.update(cx, |input, cx| {
            if input.value().as_ref() != note.title {
                input.set_value(note.title.clone(), window, cx);
            }
        });
    }

    fn open_most_recent(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let first = store(cx)
            .summaries(&NoteFilter::default())
            .ok()
            .and_then(|rows| rows.first().map(|r| r.id));
        if let Some(id) = first {
            self.open_note(id, window, cx);
        }
    }

    fn on_filter_typed(&mut self, value: String, window: &mut Window, cx: &mut Context<Self>) {
        self.filter_task = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(FILTER_DEBOUNCE_MS))
                .await;
            this.update_in(cx, |this, window, cx| {
                this.query = value;
                this.ensure_open_matches_filter(window, cx);
                cx.notify();
            })
            .ok();
        }));
    }

    pub fn filter(&self) -> NoteFilter {
        self.selection.to_filter(&self.query)
    }

    /// Switches the sidebar filter and reloads the list.
    pub fn select(
        &mut self,
        selection: SidebarSelection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.selection == selection {
            return;
        }
        self.flush_open(cx);
        self.selection = selection;
        self.ensure_open_matches_filter(window, cx);
        cx.notify();
    }

    /// Recomputes where the selection toolbar belongs.
    ///
    /// Runs whenever the editor notifies, which includes selection changes. The
    /// toolbar sits above the first line of the selection, so the anchor is that
    /// row's top edge; `None` clears it when the selection is empty (a plain
    /// caret) or the row is not laid out.
    pub fn refresh_selection_toolbar(
        &mut self,
        editor: &Entity<EditorState>,
        cx: &mut Context<Self>,
    ) {
        use gpui_kit::component::input::RopeExt as _;

        let anchor = {
            let state = editor.read(cx);
            let selection = state.selected_range();
            if selection.is_empty() {
                None
            } else {
                let row = state.text().offset_to_point(selection.start).row;
                state
                    .row_bounds(row)
                    .map(|bounds| gpui_kit::point(bounds.origin.x, bounds.origin.y))
            }
        };

        if self.selection_anchor != anchor {
            self.selection_anchor = anchor;
            cx.notify();
        }
    }

    /// Re-reads the caret and opens, updates, or closes the language menu.
    ///
    /// Runs on the same editor notification as the slash menu; the two never
    /// show at once because a fence line cannot also be a `/` trigger.
    /// Re-reads the caret and opens, updates, or closes the suggestion menu.
    ///
    /// Both triggers are checked here, in priority order: a fence line cannot
    /// also be a `/` trigger, so at most one menu is ever open.
    pub fn refresh_suggestions(&mut self, cx: &mut Context<Self>) {
        let Some(open) = self.open.clone() else {
            self.active_menu = None;
            return;
        };
        let editor = open.read(cx).editor.clone();
        let (text, caret) = {
            let state = editor.read(cx);
            (state.value().to_string(), state.selected_range().end)
        };

        // Suppressed for one edit after a suggestion is applied, so the text it
        // inserted cannot re-arm the menu.
        if self.suppress_suggestion_once {
            self.suppress_suggestion_once = false;
            if self.active_menu.take().is_some() {
                cx.notify();
            }
            return;
        }

        // Only the buffer row is recorded here: this frame is not laid out yet,
        // so a screen position fetched now would belong to the previous frame.
        let row = {
            use gpui_kit::component::input::RopeExt as _;
            editor.read(cx).text().offset_to_point(caret).row
        };

        // Priority: a fence info string, then a `/` command, then an emoji.
        // Only one can be open, and a fence line or `/` cannot also be `:`.
        let next = note_core::language::fence_at(&text, caret)
            .and_then(|trigger| LanguageMenu::new(trigger, row))
            .map(ActiveMenu::Language)
            .or_else(|| {
                note_core::slash::trigger_at(&text, caret)
                    .and_then(|trigger| SlashMenu::new(trigger, row))
                    .map(ActiveMenu::Slash)
            })
            .or_else(|| {
                note_core::emoji::trigger_at(&text, caret)
                    .and_then(|trigger| EmojiMenu::new(trigger, row))
                    .map(ActiveMenu::Emoji)
            });

        // Preserve the highlighted row when the same menu stays open, so typing
        // another character does not jump the selection back to the top.
        let next = next.map(|mut menu| {
            if let Some(current) = &self.active_menu
                && current.same_kind(&menu)
            {
                menu.select(current.selected());
            }
            menu
        });

        let changed = match (&self.active_menu, &next) {
            (None, None) => false,
            (Some(_), None) | (None, Some(_)) => true,
            (Some(a), Some(b)) => a.header() != b.header(),
        };

        let kind_changed = !matches!(
            (&self.active_menu, &next),
            (Some(a), Some(b)) if a.same_kind(b)
        );
        self.active_menu = next;

        // A different list means the old scroll position is meaningless.
        if kind_changed {
            self.suggestion_scroll.set_offset(point(px(0.), px(0.)));
        }

        if changed || kind_changed {
            cx.notify();
        }
    }

    /// Applies the highlighted suggestion and closes the menu.
    pub fn confirm_suggestion(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(menu) = self.active_menu.take() else {
            return false;
        };
        self.suppress_suggestion_once = true;

        match menu {
            ActiveMenu::Slash(menu) => self.apply_slash(menu, window, cx),
            ActiveMenu::Language(menu) => self.apply_language(menu, window, cx),
            ActiveMenu::Emoji(menu) => self.apply_emoji(menu, window, cx),
        }
        cx.notify();
        true
    }

    /// Moves the highlight and keeps the selected row on screen.
    pub fn move_suggestion(&mut self, delta: isize, cx: &mut Context<Self>) -> bool {
        let Some(menu) = &mut self.active_menu else {
            return false;
        };
        if menu.len() == 0 {
            return false;
        }
        menu.move_selection(delta);
        let selected = menu.selected();
        self.scroll_suggestion_into_view(selected);
        cx.notify();
        true
    }

    /// Scrolls the list just enough to show `index`.
    ///
    /// Rows are a fixed height, so the offset is derived from the index instead
    /// of accumulated from painted bounds: `child_bounds` are only refreshed on
    /// the next paint, and chaining corrections off them overshoots.
    fn scroll_suggestion_into_view(&self, index: usize) {
        let viewport_h = self.suggestion_scroll.bounds().size.height;
        if viewport_h <= px(0.) {
            return;
        }
        let row_h = px(LANGUAGE_ROW_H);
        let row_top = row_h * index as f32;
        let row_bottom = row_top + row_h;

        let mut offset = self.suggestion_scroll.offset();
        let scrolled = -offset.y;

        if row_top < scrolled {
            offset.y = -row_top;
        } else if row_bottom > scrolled + viewport_h {
            offset.y = -(row_bottom - viewport_h);
        } else {
            return;
        }
        self.suggestion_scroll.set_offset(offset);
    }

    /// Closes the suggestion menu. Returns false when it was already closed.
    pub fn dismiss_suggestion(&mut self, cx: &mut Context<Self>) -> bool {
        if self.active_menu.take().is_some() {
            cx.notify();
            true
        } else {
            false
        }
    }

    /// Writes a slash command's result into the editor.
    fn apply_slash(&mut self, menu: SlashMenu, window: &mut Window, cx: &mut Context<Self>) {
        let Some(command) = menu.current() else {
            return;
        };
        let range = menu.trigger.source_range();
        let Some(open) = self.open.clone() else {
            return;
        };
        let editor = open.read(cx).editor.clone();

        editor.update(cx, |state, cx| {
            state.set_selected_range(range.clone(), cx);
            match command.action {
                note_core::slash::SlashAction::InsertText(text) => state.replace(text, window, cx),
                note_core::slash::SlashAction::WrapSelection { open, close } => {
                    state.replace(format!("{open}{close}"), window, cx);
                    let caret = range.start + open.len();
                    state.set_selected_range(caret..caret, cx);
                }
                note_core::slash::SlashAction::InsertSnippet { text, caret_offset } => {
                    state.replace(text, window, cx);
                    let caret = range.start + caret_offset;
                    state.set_selected_range(caret..caret, cx);
                }
            }
        });
    }

    /// Writes a chosen language into the fence, closing the block when needed.
    fn apply_language(&mut self, menu: LanguageMenu, window: &mut Window, cx: &mut Context<Self>) {
        let Some(language) = menu.current().cloned() else {
            return;
        };
        let range = menu.trigger.source_range();
        let Some(open) = self.open.clone() else {
            return;
        };
        let editor = open.read(cx).editor.clone();

        // Complete against the live text: the info string may already be
        // followed by a body line or a closing fence.
        let text = editor.read(cx).value().to_string();
        let completion = note_core::language::complete_fence(&text, &menu.trigger, &language.name);

        editor.update(cx, |state, cx| {
            state.set_selected_range(range.clone(), cx);
            state.replace(completion.text.as_str(), window, cx);
            state.set_selected_range(completion.caret..completion.caret, cx);
        });
    }

    /// Replaces the `:query` with the chosen emoji.
    fn apply_emoji(&mut self, menu: EmojiMenu, window: &mut Window, cx: &mut Context<Self>) {
        let Some(emoji) = menu.current() else {
            return;
        };
        let range = menu.trigger.source_range();
        let Some(open) = self.open.clone() else {
            return;
        };
        let editor = open.read(cx).editor.clone();

        let text = note_core::emoji::completion_text(&emoji.glyph);
        editor.update(cx, |state, cx| {
            state.set_selected_range(range.clone(), cx);
            state.replace(text.as_str(), window, cx);
            let caret = range.start + text.len();
            state.set_selected_range(caret..caret, cx);
        });
    }

    /// Loads a note into the editor, flushing any pending edits first.
    pub fn open_note(&mut self, id: NoteId, window: &mut Window, cx: &mut Context<Self>) {
        if self.open.as_ref().is_some_and(|o| o.read(cx).note.id == id) {
            return;
        }
        self.flush_open(cx);
        self.reset_tag_editor(window, cx);

        let Ok(Some(note)) = store(cx).load(id) else {
            return;
        };
        self.sync_title_input(&note, window, cx);
        let open = cx.new(|cx| OpenNote::new(note, window, cx));

        // The slash menu is rendered by this view, so it must observe the
        // editor too: `OpenNote` cannot notify a popup it does not own.
        let editor = open.read(cx).editor.clone();
        let slash_sub = cx.subscribe_in(&editor, window, |this, _state, event, _window, cx| {
            if matches!(event, InputEvent::Change) {
                this.refresh_suggestions(cx);
            }
        });
        self.slash_subscription = Some(slash_sub);

        // Selecting text does not emit an `InputEvent`, but it does notify the
        // editor. Observing that is how the selection toolbar learns to appear
        // and move.
        let selection_sub = cx.observe(&editor, |this, editor, cx| {
            this.refresh_selection_toolbar(&editor, cx);
        });
        self.selection_subscription = Some(selection_sub);

        self.open = Some(open);
        cx.notify();
    }

    /// Closes the inline tag field and clears whatever was typed, so switching
    /// notes always lands on the "+ Add Tags" chip rather than a stale editor.
    fn reset_tag_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.tag_editor_visible && self.tag_input.read(cx).value().is_empty() {
            return;
        }
        self.tag_editor_visible = false;
        self.tag_input.update(cx, |input, cx| {
            input.set_value("", window, cx);
        });
    }

    /// Persists edits on the currently open note, if any.
    pub fn flush_open(&mut self, cx: &mut Context<Self>) {
        if let Some(open) = &self.open {
            open.update(cx, |note, cx| note.flush(cx));
        }
    }

    /// Creates a blank note in the notebook implied by the current filter and
    /// opens it for editing.
    pub fn create_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let notebook = match &self.selection {
            SidebarSelection::Notebook(id) => id.clone(),
            _ => NotebookId::default(),
        };
        let note = match store_mut(cx).create(notebook) {
            Ok(note) => note,
            Err(err) => {
                self.show_toast(format!("Could not create note: {err}"), cx);
                return;
            }
        };
        self.reset_tag_editor(window, cx);
        self.sync_title_input(&note, window, cx);
        self.open = Some(cx.new(|cx| OpenNote::new(note, window, cx)));
        cx.notify();
    }

    /// Moves the open note to the trash.
    pub fn delete_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = self.open.take() else {
            return;
        };
        let id = open.read(cx).note.id;
        if let Err(err) = store_mut(cx).trash(id) {
            self.show_toast(format!("Could not delete note: {err}"), cx);
            return;
        }

        // Select the next note so the pane is not left blank.
        let next = store(cx)
            .summaries(&self.filter())
            .ok()
            .and_then(|rows| rows.first().map(|r| r.id));
        self.reset_tag_editor(window, cx);
        if let Some(id) = next
            && let Ok(Some(note)) = store(cx).load(id)
        {
            self.sync_title_input(&note, window, cx);
            self.open = Some(cx.new(|cx| OpenNote::new(note, window, cx)));
        }
        cx.notify();
    }

    /// Moves the open note into another notebook.
    pub fn move_note_to(&mut self, notebook: NotebookId, cx: &mut Context<Self>) {
        if let Some(open) = self.open.clone() {
            open.update(cx, |note, cx| note.set_notebook(notebook, cx));
            // The note may have just left the notebook the list is filtered to.
            self.show_toast("Note moved".to_string(), cx);
            cx.notify();
        }
    }

    /// Adds a notebook with a generated unique name and selects it.
    ///
    /// Renaming is a later milestone; the generated name keeps the id and the
    /// display name in step so nothing in the sidebar can collide.
    pub fn create_notebook(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let existing = notebooks(cx).len();
        let mut n = existing + 1;
        let (name, slug) = loop {
            let name = format!("Notebook {n}");
            let slug = note_core::markdown::slugify(&name);
            if !notebooks(cx).iter().any(|nb| nb.id.as_str() == slug) {
                break (name, slug);
            }
            n += 1;
        };

        let notebook = note_core::Notebook::new(slug, name);
        if let Err(err) = store_mut(cx).add_notebook(&notebook) {
            self.show_toast(format!("Could not add notebook: {err}"), cx);
            return;
        }
        let fresh = store(cx).notebooks().unwrap_or_default();
        cx.global_mut::<NotesGlobal>().notebooks = fresh;

        self.select(SidebarSelection::Notebook(notebook.id), window, cx);
        cx.notify();
    }

    /// Saves and reports a transient toast.
    pub fn show_toast(&mut self, message: String, cx: &mut Context<Self>) {
        self.toast_seq += 1;
        let id = self.toast_seq;
        self.toast = Some(Toast { message, id });

        // Dismiss on a timer. Replacing the task cancels the previous timer, and
        // the id check makes a late wake-up from a superseded timer harmless.
        self.toast_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(
                    shared::constants::TOAST_DURATION_MS,
                ))
                .await;
            this.update(cx, |this, cx| {
                if this.toast.as_ref().is_some_and(|toast| toast.id == id) {
                    this.toast = None;
                    cx.notify();
                }
            })
            .ok();
        }));
        cx.notify();
    }

    /// Whether the currently open note is in the trash, which changes the
    /// destructive action from "move to trash" to restore / delete forever.
    pub fn open_is_trashed(&self, cx: &App) -> bool {
        self.open
            .as_ref()
            .is_some_and(|open| store(cx).is_trashed(open.read(cx).note.id).unwrap_or(false))
    }

    /// Brings the open note back out of the trash.
    pub fn restore_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.open.as_ref().map(|o| o.read(cx).note.id) else {
            return;
        };
        if let Err(err) = store_mut(cx).restore(id) {
            self.show_toast(format!("Could not restore note: {err}"), cx);
            return;
        }
        self.show_toast("Note restored".to_string(), cx);

        // If the Trash view is active the note no longer belongs to it.
        if self.selection == SidebarSelection::Trash {
            self.open = None;
            self.reset_tag_editor(window, cx);
            self.select(SidebarSelection::AllNotes, window, cx);
        }
        cx.notify();
    }

    /// Deletes the open note from disk for good.
    pub fn purge_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = self.open.take() else {
            return;
        };
        let id = open.read(cx).note.id;
        if let Err(err) = store_mut(cx).purge(id) {
            self.show_toast(format!("Could not delete note: {err}"), cx);
            return;
        }
        self.show_toast("Note deleted permanently".to_string(), cx);
        self.reset_tag_editor(window, cx);

        let next = store(cx)
            .summaries(&self.filter())
            .ok()
            .and_then(|rows| rows.first().map(|r| r.id));
        if let Some(id) = next
            && let Ok(Some(note)) = store(cx).load(id)
        {
            self.sync_title_input(&note, window, cx);
            self.open = Some(cx.new(|cx| OpenNote::new(note, window, cx)));
        }
        cx.notify();
    }

    /// Called after the note list reloads so the open note follows the filter.
    pub fn ensure_open_matches_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rows = store(cx).summaries(&self.filter()).unwrap_or_default();
        let current = self.open.as_ref().map(|o| o.read(cx).note.id);
        let still_visible = current.is_some_and(|id| rows.iter().any(|r| r.id == id));
        if still_visible {
            return;
        }
        match rows.first() {
            Some(row) => self.open_note(row.id, window, cx),
            None => self.open = None,
        }
    }
}
