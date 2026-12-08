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
    /// The link-format menu shown after pasting a bare URL.
    Link(LinkMenu),
}

/// Where the image size toolbar sits and which image it edits.
#[derive(Clone)]
pub struct ImageToolbar {
    /// Window-space anchor: the caret row's left/top, so the bar floats above it.
    pub anchor: gpui_kit::Point<gpui_kit::Pixels>,
    /// The alt text's byte range, which the preset rewrites.
    pub alt_range: std::ops::Range<usize>,
    /// Current caption with specifiers stripped, so resizing keeps it.
    pub caption: String,
    /// Preset matching the image's current width, highlighted in the bar.
    pub current: note_core::markdown::ImagePreset,
}

/// The state of the "paste URL as" menu.
pub struct LinkMenu {
    /// The pasted URL, which every format links to.
    pub url: String,
    /// The page title, fetched in the background; `None` until it arrives or
    /// when the fetch fails.
    pub title: Option<String>,
    /// Which format is highlighted.
    pub selected: usize,
    /// Buffer row the paste started on, so the popup sits under it.
    pub row: usize,
    /// Caret offset the paste landed at, so applying a format rewrites exactly
    /// the inserted URL.
    pub paste_start: usize,
    pub paste_end: usize,
}

impl LinkMenu {
    pub fn new(url: String, row: usize, paste_start: usize, paste_end: usize) -> Self {
        Self {
            url,
            title: None,
            selected: 1, // "With page title" is the common choice.
            row,
            paste_start,
            paste_end,
        }
    }

    /// A compact stand-in for the URL in the preview column, since the full URL
    /// rarely fits.
    fn sample_url(&self) -> String {
        const MAX: usize = 18;
        if self.url.chars().count() <= MAX {
            self.url.clone()
        } else {
            let head: String = self.url.chars().take(MAX - 1).collect();
            format!("{head}…")
        }
    }

    pub fn current(&self) -> note_core::markdown::LinkFormat {
        note_core::markdown::LinkFormat::ALL[self.selected.min(3)]
    }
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
                        icon: None,
                        lead: command.name.into(),
                        detail: command.description.into(),
                        preview: false,
                    })
                    .collect(),
                selected: menu.selected,
                lead_w: 84.,
                width: 340.,
            },
            Self::Language(menu) => SuggestionSpec {
                header: format!("``{}", menu.trigger.query),
                row: menu.row,
                rows: menu
                    .matches
                    .iter()
                    .map(|language| SuggestionRow {
                        glyph: None,
                        icon: None,
                        lead: language.name.clone().into(),
                        detail: language.title.clone().into(),
                        preview: false,
                    })
                    .collect(),
                selected: menu.selected,
                lead_w: 150.,
                width: 340.,
            },
            Self::Emoji(menu) => SuggestionSpec {
                header: format!(":{}", menu.trigger.query),
                row: menu.row,
                rows: menu
                    .matches
                    .iter()
                    .map(|emoji| SuggestionRow {
                        glyph: Some(emoji.glyph.clone().into()),
                        icon: None,
                        lead: format!(":{}:", emoji.shortcode).into(),
                        detail: emoji.name.clone().into(),
                        preview: false,
                    })
                    .collect(),
                selected: menu.selected,
                // Wider: the glyph sits before the shortcode column.
                lead_w: 130.,
                width: 340.,
            },
            Self::Link(menu) => SuggestionSpec {
                header: format!("Paste {} as", menu.url),
                row: menu.row,
                rows: note_core::markdown::LinkFormat::ALL
                    .iter()
                    .map(|format| {
                        // Until the background fetch resolves, the titled row
                        // shows that it is still loading rather than a URL label.
                        let loading_title = *format == note_core::markdown::LinkFormat::Titled
                            && menu.title.is_none();
                        let detail = if loading_title {
                            format!("[Loading…]({})", menu.sample_url())
                        } else {
                            note_core::markdown::render_link(
                                &menu.sample_url(),
                                menu.title.as_deref(),
                                *format,
                            )
                        };
                        SuggestionRow {
                            glyph: None,
                            icon: Some(gpui_kit::assets::IconName::Link),
                            lead: format.label().into(),
                            detail: detail.into(),
                            preview: true,
                        }
                    })
                    .collect(),
                selected: menu.selected,
                lead_w: 168.,
                width: 420.,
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
            Self::Link(menu) => format!("Paste {} as", menu.url),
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
                | (Self::Link(_), Self::Link(_))
        )
    }

    pub fn selected(&self) -> usize {
        match self {
            Self::Slash(menu) => menu.selected,
            Self::Language(menu) => menu.selected,
            Self::Emoji(menu) => menu.selected,
            Self::Link(menu) => menu.selected,
        }
    }

    pub fn len(&self) -> usize {
        match self {
            Self::Slash(menu) => menu.matches.len(),
            Self::Language(menu) => menu.matches.len(),
            Self::Emoji(menu) => menu.matches.len(),
            Self::Link(_) => note_core::markdown::LinkFormat::ALL.len(),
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
            Self::Link(menu) => menu.selected = next,
        }
    }

    /// Sets the highlight, e.g. when a row is clicked.
    pub fn select(&mut self, index: usize) {
        match self {
            Self::Slash(menu) => menu.selected = index,
            Self::Language(menu) => menu.selected = index,
            Self::Emoji(menu) => menu.selected = index,
            Self::Link(menu) => menu.selected = index,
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

/// The smallest single-range edit that turns `old` into `new`: the byte range to
/// replace and its replacement text. Used so structural edits keep the editor's
/// undo history and scroll position instead of being a whole-document reset.
fn splice_edit(old: &str, new: &str) -> (std::ops::Range<usize>, String) {
    let old_bytes = old.as_bytes();
    let new_bytes = new.as_bytes();

    // Common prefix, kept on a UTF-8 boundary in both strings.
    let mut start = 0;
    while start < old_bytes.len()
        && start < new_bytes.len()
        && old_bytes[start] == new_bytes[start]
        && old.is_char_boundary(start + 1)
        && new.is_char_boundary(start + 1)
    {
        start += 1;
    }
    // Common suffix, without crossing the prefix, also on a boundary.
    let mut end = 0;
    while end < old_bytes.len() - start
        && end < new_bytes.len() - start
        && old_bytes[old_bytes.len() - 1 - end] == new_bytes[new_bytes.len() - 1 - end]
        && old.is_char_boundary(old_bytes.len() - 1 - end)
        && new.is_char_boundary(new_bytes.len() - 1 - end)
    {
        end += 1;
    }

    let old_end = old_bytes.len() - end;
    let new_end = new_bytes.len() - end;
    (start..old_end, new[start..new_end].to_string())
}

/// The open note being edited, with its editor state and autosave task.
pub struct OpenNote {
    pub note: Note,
    pub editor: Entity<EditorState>,
    dirty: bool,
    save_task: Option<Task<()>>,
    /// Owns the list-marker colour collection. Kept so the decorations survive;
    /// dropping it would release them.
    marker_decorations: Option<gpui_kit::component::input::TextDecorationCollection>,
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

        let mut this = Self {
            note,
            editor,
            dirty: false,
            save_task: None,
            marker_decorations: None,
            _subscriptions: vec![subscription],
        };
        this.recolor_markers(cx);
        this
    }

    /// Pulls the current editor text into the note and schedules a save.
    fn on_edited(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.note.body = self.editor.read(cx).value().to_string();
        self.recolor_markers(cx);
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

    /// Toggles `marker` around the selection: wraps it, or unwraps it when the
    /// selection already carries the marker. With nothing selected, inserts an
    /// empty pair and puts the caret between them. Toggling is what keeps the
    /// floating toolbar from stacking markers (`********text********`).
    pub fn wrap_selection(&mut self, marker: &str, window: &mut Window, cx: &mut Context<Self>) {
        let editor = self.editor.clone();
        editor.update(cx, |state, cx| {
            let selection = state.selected_range();
            let signed = state.is_selection_reversed();
            let body = state.value().to_string();

            match note_core::markdown::toggle_inline_marker(&body, selection, marker) {
                note_core::markdown::InlineEdit::Insert { at, text, caret } => {
                    state.set_selected_range(at..at, cx);
                    state.replace(text.as_str(), window, cx);
                    state.set_selected_range(caret..caret, cx);
                }
                note_core::markdown::InlineEdit::Replace {
                    range,
                    text,
                    selection,
                } => {
                    state.set_selected_range(range, cx);
                    state.replace(text.as_str(), window, cx);
                    state.set_selected_range_with_direction(selection, signed, cx);
                }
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
        self.recolor_markers(cx);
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

    /// Continues the list, quote, or action item the caret sits on when Enter
    /// is pressed. Returns `false` when the line is ordinary prose, so the
    /// caller lets the editor insert a plain newline.
    ///
    /// The next item reuses the current indentation and marker; an ordered
    /// item increments its number. On an empty item the marker is removed
    /// instead, which ends the list the way Markdown editors do.
    pub fn continue_list(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let editor = self.editor.clone();
        let mut handled = false;
        editor.update(cx, |state, cx| {
            let text = state.value().to_string();
            let caret = state.cursor();
            match note_core::markdown::continuation_at(&text, caret) {
                Some(note_core::markdown::Continuation::Insert(text)) => {
                    state.replace(text.as_str(), window, cx);
                    handled = true;
                }
                Some(note_core::markdown::Continuation::Remove(range)) => {
                    state.set_selected_range(range, cx);
                    state.replace("", window, cx);
                    handled = true;
                }
                Some(note_core::markdown::Continuation::Edit { range, text, caret }) => {
                    state.set_selected_range(range, cx);
                    state.replace(text.as_str(), window, cx);
                    state.set_selected_range(caret..caret, cx);
                    handled = true;
                }
                None => {}
            }
        });
        handled
    }

    /// Indents (`direction > 0`) or outdents the caret's list item by one level,
    /// renumbering the list afterward. Returns `false` when the caret is not on a
    /// list item, so the caller can fall back to the editor's own Tab handling.
    pub fn indent_list_item(
        &mut self,
        direction: i8,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let editor = self.editor.clone();
        editor.update(cx, |state, cx| {
            let text = state.value().to_string();
            let caret = state.cursor();
            let Some((new_text, new_caret)) =
                note_core::markdown::smart_indent(&text, caret, direction)
            else {
                return false;
            };
            // Apply as a minimal splice so undo history and the scroll position
            // survive; `set_value` would reset both.
            let (range, replacement) = splice_edit(&text, &new_text);
            state.set_selected_range(range, cx);
            state.replace(replacement, window, cx);
            state.set_selected_range(new_caret..new_caret, cx);
            true
        })
    }

    /// Moves the caret between table cells on Tab / Shift+Tab, growing the table
    /// when Tab runs off the last cell. Returns `false` when the caret is not in
    /// a table, so the caller falls back to list indent or the editor's Tab.
    pub fn table_tab(
        &mut self,
        direction: i8,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let editor = self.editor.clone();
        editor.update(cx, |state, cx| {
            let text = state.value().to_string();
            let caret = state.cursor();
            let Some(nav) = note_core::markdown::table_tab(&text, caret, direction) else {
                return false;
            };
            state.set_selected_range(nav.range, cx);
            if !nav.text.is_empty() {
                state.replace(nav.text.as_str(), window, cx);
            }
            state.set_selected_range(nav.caret..nav.caret, cx);
            true
        })
    }

    /// Repaints the editor's list markers so each nesting level has its own
    /// colour. Cheap and idempotent; called after every body change.
    pub fn recolor_markers(&mut self, cx: &mut Context<Self>) {
        let colors = crate::theme::marker_colors();
        let body = self.editor.read(cx).value().to_string();
        let decorations = note_core::markdown::marker_spans(&body)
            .into_iter()
            .map(|span| {
                let color = colors[span.depth % colors.len()];
                gpui_kit::component::input::TextDecoration::new(
                    span.range,
                    gpui_kit::HighlightStyle {
                        color: Some(color),
                        font_weight: Some(gpui_kit::FontWeight::SEMIBOLD),
                        ..Default::default()
                    },
                )
            })
            .collect();

        // Replace the whole collection each time; reuse the handle when present
        // so decorations do not accumulate.
        match &self.marker_decorations {
            Some(collection) => collection.set(decorations, cx),
            None => {
                let collection = self.editor.update(cx, |state, cx| {
                    state.create_decorations_collection(decorations, cx)
                });
                self.marker_decorations = Some(collection);
            }
        }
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
    /// Scroll state of the rendered preview. In Split view this follows the
    /// source editor's scroll position proportionally.
    pub preview_scroll: ScrollHandle,
    /// Set while the preview has just scrolled the editor, so the editor's
    /// resulting notifies are not mistaken for the user scrolling the editor.
    ///
    /// `set_scroll_y_f64` is deferred: the first notify still reports the old
    /// offset, and only after the next layout does it report the offset we asked
    /// for. Driving the preview from that stale echo yanks it back, then forward
    /// — the visible jitter. Holds `(old, requested)`; a notify matching either
    /// is swallowed, while any other offset is a real move and clears the guard,
    /// so it can never lock out.
    pending_editor_sync: std::cell::Cell<Option<(f64, f64)>>,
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
    /// Where the image size toolbar should appear, and what image it targets.
    /// `None` when the caret is not inside an image.
    pub image_toolbar: Option<ImageToolbar>,
    /// Height of the window content area, recorded each frame. The slash menu
    /// uses it to decide whether it fits below the active line.
    pub window_height: gpui_kit::Pixels,
    /// Persisted panel widths, read once at startup and rewritten on resize.
    pub sidebar_width: f32,
    pub list_width: f32,
    pub sidebar_collapsed: bool,
    /// Focus mode hides both the sidebar and the note list, leaving only the
    /// editor. Independent of `sidebar_collapsed`, which it overrides while on.
    pub focus_mode: bool,
    /// Inline notebook rename: the notebook being renamed, if any. The row shows
    /// `notebook_input` in place of its label while this is `Some`.
    pub renaming_notebook: Option<NotebookId>,
    pub notebook_input: Entity<gpui_kit::component::input::InputState>,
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
        let notebook_input = cx.new(|cx| {
            gpui_kit::component::input::InputState::new(window, cx).placeholder("Notebook name")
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
        let notebook_sub = cx.subscribe_in(
            &notebook_input,
            window,
            |this, state, event, window, cx| match event {
                InputEvent::PressEnter { .. } => {
                    let name = state.read(cx).value().to_string();
                    this.commit_notebook_rename(name, window, cx);
                }
                InputEvent::Blur => this.cancel_notebook_rename(cx),
                _ => {}
            },
        );

        let config = crate::prefs::Config::load(store(cx).paths());

        let mut this = Self {
            selection: SidebarSelection::AllNotes,
            filter_input,
            title_input,
            tag_input,
            notebook_input,
            open: None,
            mode: config.mode(),
            tag_editor_visible: false,
            suppress_suggestion_once: false,
            suggestion_scroll: ScrollHandle::new(),
            preview_scroll: ScrollHandle::new(),
            pending_editor_sync: std::cell::Cell::new(None),
            slash_subscription: None,
            selection_subscription: None,
            focus_handle: cx.focus_handle(),
            selection_anchor: None,
            image_toolbar: None,
            window_height: px(0.),
            sidebar_width: config
                .sidebar_width
                .unwrap_or(shared::constants::SIDEBAR_WIDTH),
            list_width: config
                .list_width
                .unwrap_or(shared::constants::NOTE_LIST_WIDTH),
            sidebar_collapsed: false,
            focus_mode: false,
            renaming_notebook: None,
            query: String::new(),
            _subscriptions: vec![filter_sub, title_sub, tag_sub, notebook_sub],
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
        // The suggestion popup and the selection/image toolbars are anchored to
        // the source editor, which the preview hides. Drop them so nothing
        // floats over the rendered note when leaving Edit/Split.
        if mode == EditorMode::Preview {
            self.active_menu = None;
            self.selection_anchor = None;
            self.image_toolbar = None;
        }
        self.save_preferences(cx);
        cx.notify();
    }

    /// Whether the source editor is on screen, and so whether editor-anchored
    /// popups (the suggestion menu and the floating toolbars) belong.
    pub fn editor_visible(&self) -> bool {
        self.mode != EditorMode::Preview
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

    /// Toggles focus mode, which hides the sidebar and the note list so only the
    /// editor remains. The remembered panel widths survive, so leaving focus
    /// mode restores the previous layout.
    pub fn toggle_focus_mode(&mut self, cx: &mut Context<Self>) {
        self.focus_mode = !self.focus_mode;
        cx.notify();
    }

    /// Whether the sidebar column should be drawn: never in focus mode.
    pub fn sidebar_visible(&self) -> bool {
        !self.focus_mode && !self.sidebar_collapsed
    }

    /// Whether the note-list column should be drawn: hidden in focus mode.
    pub fn note_list_visible(&self) -> bool {
        !self.focus_mode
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

        // The image size toolbar follows the caret: it appears when the caret is
        // inside an `![alt](url)`, so resizing never needs a separate selection.
        let image_toolbar = {
            let state = editor.read(cx);
            let caret = state.selected_range().end;
            let body = state.value().to_string();
            note_core::markdown::image_at_offset(&body, caret).and_then(|image| {
                let row = state.text().offset_to_point(caret).row;
                let current = note_core::markdown::ImagePreset::from_size(&image.size);
                state.row_bounds(row).map(|bounds| ImageToolbar {
                    anchor: gpui_kit::point(bounds.origin.x, bounds.origin.y),
                    alt_range: image.alt_range,
                    caption: image.size.caption,
                    current,
                })
            })
        };

        let changed = match (&self.image_toolbar, &image_toolbar) {
            (None, None) => false,
            (Some(_), None) | (None, Some(_)) => true,
            (Some(a), Some(b)) => a.alt_range != b.alt_range || a.current != b.current,
        };
        if changed {
            self.image_toolbar = image_toolbar;
            cx.notify();
        }
    }

    /// Keeps the preview in Split view scrolled to the same proportional position
    /// as the source editor (editor → preview).
    ///
    /// Proportional rather than line-locked because the two sides lay out at
    /// different heights — the rendered preview has no line numbers and wraps
    /// differently — so mapping by fraction keeps top aligned to top and bottom
    /// to bottom.
    pub fn sync_preview_scroll(&self, editor: &Entity<EditorState>, cx: &mut App) {
        if self.mode != EditorMode::Split {
            return;
        }

        let (editor_offset, editor_content, editor_viewport) = {
            let state = editor.read(cx);
            (
                state.scroll_y_f64(),
                state.content_height_f64(),
                f64::from(f32::from(state.input_bounds().size.height)),
            )
        };

        // A programmatic editor scroll is deferred, so its notify arrives first
        // with the old offset and again after layout with the requested one.
        // Neither is the user scrolling the editor, so do not drive the preview
        // from them — that echo is what made the preview jitter.
        if let Some((old, requested)) = self.pending_editor_sync.get() {
            if (editor_offset - requested).abs() < 1.0 {
                // Settled on the offset we asked for: the echo is fully drained.
                self.pending_editor_sync.set(None);
                return;
            }
            if (editor_offset - old).abs() < 1.0 {
                // Still the pre-layout echo; keep waiting for it to settle.
                return;
            }
            // A different offset: the user moved the editor. Sync from it.
            self.pending_editor_sync.set(None);
        }

        let fraction =
            note_core::markdown::scroll_fraction(editor_offset, editor_content, editor_viewport);

        // The preview's scroll handle reports `max_offset` as its full scrollable
        // range (content minus viewport), so the target offset is just the
        // fraction of that range, negative like every GPUI scroll offset.
        let max_scroll = f64::from(f32::from(self.preview_scroll.max_offset().y));
        let target = note_core::markdown::offset_for_fraction(fraction, max_scroll, 0.0);
        let current = f64::from(f32::from(self.preview_scroll.offset().y));
        // Only move it when the rounded pixel actually changes, so a keystroke
        // that does not scroll never causes a redraw of the preview.
        if (target - current).abs() >= 1.0 {
            let x = self.preview_scroll.offset().x;
            self.preview_scroll
                .set_offset(gpui_kit::point(x, gpui_kit::px(target as f32)));
        }
    }

    /// Scrolls the source editor to match the preview's position (preview →
    /// editor), so scrolling either pane moves the other in Split view.
    ///
    /// Driven by the preview's real scroll events, not by programmatic offset
    /// changes, so it never reacts to the editor→preview push above.
    pub fn sync_editor_scroll(&mut self, cx: &mut Context<Self>) {
        if self.mode != EditorMode::Split {
            return;
        }
        let Some(open) = self.open.clone() else {
            return;
        };
        let editor = open.read(cx).editor.clone();

        let max_scroll = f64::from(f32::from(self.preview_scroll.max_offset().y));
        if max_scroll <= 0.0 {
            return;
        }
        let preview_offset = f64::from(f32::from(self.preview_scroll.offset().y));
        let fraction = note_core::markdown::scroll_fraction(preview_offset, max_scroll, 0.0);

        // Map the fraction onto the editor's own scrollable range.
        let (editor_content, editor_viewport) = {
            let state = editor.read(cx);
            (
                state.content_height_f64(),
                f64::from(f32::from(state.input_bounds().size.height)),
            )
        };
        let target =
            note_core::markdown::offset_for_fraction(fraction, editor_content, editor_viewport);
        let current = editor.read(cx).scroll_y_f64();
        if (target - current).abs() < 1.0 {
            // Already in step; nothing to push and no echo to expect.
            self.pending_editor_sync.set(None);
            return;
        }

        // Record the move we are about to make so the editor's resulting
        // notifies (stale offset, then settled offset) are swallowed instead of
        // scrolling the preview back.
        self.pending_editor_sync.set(Some((current, target)));
        editor.update(cx, |state, cx| state.set_scroll_y_f64(target, cx));
    }

    /// Applies a size preset to the image the toolbar targets.
    ///
    /// Rewrites only the alt text, preserving any caption, and moves the caret to
    /// stay inside the image so the toolbar remains visible for another choice.
    pub fn apply_image_preset(
        &mut self,
        preset: note_core::markdown::ImagePreset,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(toolbar) = self.image_toolbar.clone() else {
            return;
        };
        let Some(open) = self.open.clone() else {
            return;
        };
        let editor = open.read(cx).editor.clone();

        // Build the new alt: keep the caption, set (or clear) the width specifier.
        let size = note_core::markdown::ImageSize {
            width: preset.width_token().map(str::to_string),
            height: None,
            caption: toolbar.caption.clone(),
        };
        let new_alt = note_core::markdown::format_image_alt(&size.caption, &size);

        editor.update(cx, |state, cx| {
            let len = state.value().len();
            let start = toolbar.alt_range.start.min(len);
            let end = toolbar.alt_range.end.min(len);
            state.set_selected_range(start..end, cx);
            state.replace(new_alt.as_str(), window, cx);
            // Land the caret back inside the image so the toolbar tracks it.
            let caret = start + new_alt.len();
            state.set_selected_range(caret..caret, cx);
        });
    }

    /// Saves a pasted or dropped image under `assets/` and inserts an image
    /// Markdown reference at the caret. Returns `false` when the bytes are not a
    /// supported image, so the caller can fall back to other paste handling.
    pub fn insert_image_bytes(
        &mut self,
        bytes: Vec<u8>,
        ext_hint: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(open) = self.open.clone() else {
            return false;
        };
        let stored = match note_core::assets::save_image(store(cx).paths(), &bytes, ext_hint) {
            Ok(stored) => stored,
            Err(_) => return false,
        };
        let editor = open.read(cx).editor.clone();
        let markdown = format!("![]({})", stored.markdown_path);
        editor.update(cx, |state, cx| state.replace(markdown.as_str(), window, cx));
        cx.notify();
        true
    }

    /// Copies a dropped image file into `assets/` and inserts it at the caret.
    pub fn insert_image_file(
        &mut self,
        source: &std::path::Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(open) = self.open.clone() else {
            return false;
        };
        let stored = match note_core::assets::save_image_file(store(cx).paths(), source) {
            Ok(stored) => stored,
            Err(_) => return false,
        };
        let editor = open.read(cx).editor.clone();
        let markdown = format!("![]({})", stored.markdown_path);
        editor.update(cx, |state, cx| state.replace(markdown.as_str(), window, cx));
        cx.notify();
        true
    }

    /// Handles a paste that may carry an image or a URL.
    ///
    /// An image on the clipboard is stored and inserted as image Markdown. A bare
    /// http(s) URL opens the link-format menu (the URL is written into the buffer
    /// immediately so the menu rewrites text already there, and the title is
    /// fetched in the background). Anything else returns `false` so the editor
    /// pastes normally.
    pub fn paste_rich(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(clipboard) = cx.read_from_clipboard() else {
            return false;
        };

        // An image entry wins over any text representation the clipboard also has.
        for entry in clipboard.entries() {
            if let gpui_kit::ClipboardEntry::Image(image) = entry {
                let ext = match image.format {
                    gpui_kit::ImageFormat::Png => "png",
                    gpui_kit::ImageFormat::Jpeg => "jpg",
                    gpui_kit::ImageFormat::Gif => "gif",
                    gpui_kit::ImageFormat::Webp => "webp",
                    gpui_kit::ImageFormat::Bmp => "bmp",
                    gpui_kit::ImageFormat::Svg => "svg",
                    _ => "png",
                };
                return self.insert_image_bytes(image.bytes.clone(), Some(ext), window, cx);
            }
        }

        let Some(text) = clipboard.text() else {
            return false;
        };
        let Some(url) = note_core::markdown::pasted_url(&text) else {
            return false;
        };
        let Some(open) = self.open.clone() else {
            return false;
        };
        let url = url.to_string();
        let editor = open.read(cx).editor.clone();

        // Insert the URL first, so the menu edits real text and an Escape still
        // leaves the URL pasted (the plain-URL outcome).
        let (paste_start, paste_end, row) = editor.update(cx, |state, cx| {
            use gpui_kit::component::input::RopeExt as _;
            let start = state.selected_range().start;
            state.replace(url.as_str(), window, cx);
            let end = start + url.len();
            let row = state.text().offset_to_point(end).row;
            (start, end, row)
        });

        // `refresh_suggestions` keeps a link menu while its URL is intact, so the
        // Change this insert emitted will not clear the menu we open here.
        self.active_menu = Some(ActiveMenu::Link(LinkMenu::new(
            url.clone(),
            row,
            paste_start,
            paste_end,
        )));
        self.suggestion_scroll.set_offset(point(px(0.), px(0.)));
        cx.notify();

        self.fetch_link_title(url, cx);
        true
    }

    /// Fetches the page title off the UI thread and refreshes the menu when it
    /// arrives. Never moves focus or blocks the editor.
    fn fetch_link_title(&mut self, url: String, cx: &mut Context<Self>) {
        let http = cx.http_client();
        let fetch_url = url.clone();
        let task = cx.spawn(async move |this, cx| {
            use futures::AsyncReadExt as _;
            let title = async move {
                let mut response = http.get(&fetch_url, ().into(), true).await.ok()?;
                if !response.status().is_success() {
                    return None;
                }
                let mut body = Vec::new();
                response.body_mut().read_to_end(&mut body).await.ok()?;
                // Titles live in the head; cap the read to keep memory sane.
                let html = String::from_utf8_lossy(&body[..body.len().min(64 * 1024)]);
                note_core::markdown::extract_title(&html)
            }
            .await;

            let Some(title) = title else {
                return;
            };
            this.update(cx, |this, cx| {
                // Only fold the title into the menu still showing this URL.
                if let Some(ActiveMenu::Link(menu)) = &mut this.active_menu
                    && menu.url == url
                {
                    menu.title = Some(title);
                    cx.notify();
                }
            })
            .ok();
        });
        // Detached: the menu does not need to own the fetch, and dropping it on
        // dismiss would be fine too, but keeping it running lets a quick reopen
        // already have the title.
        task.detach();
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

        // A link menu lives through buffer changes as long as its pasted URL is
        // still intact at the recorded range — the paste insert itself, and a
        // click into the URL, must not dismiss it. Any edit that displaces the
        // URL falls through so the menu closes.
        if let Some(ActiveMenu::Link(menu)) = &self.active_menu {
            let intact = menu.paste_end <= text.len()
                && text.get(menu.paste_start..menu.paste_end) == Some(menu.url.as_str());
            if intact {
                return;
            }
        }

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
            ActiveMenu::Link(menu) => self.apply_link(menu, window, cx),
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

    /// Rewrites the just-pasted URL in the chosen link format.
    fn apply_link(&mut self, menu: LinkMenu, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = self.open.clone() else {
            return;
        };
        let editor = open.read(cx).editor.clone();
        let rendered =
            note_core::markdown::render_link(&menu.url, menu.title.as_deref(), menu.current());

        editor.update(cx, |state, cx| {
            // Replace exactly the pasted URL. Clamp to the live buffer so a
            // concurrent edit cannot make the range panic.
            let end = menu.paste_end.min(state.value().len());
            let start = menu.paste_start.min(end);
            state.set_selected_range(start..end, cx);
            state.replace(rendered.as_str(), window, cx);
            // Empty-title format lands the caret inside the `[]` to type the label.
            if menu.current() == note_core::markdown::LinkFormat::EmptyTitle {
                state.set_selected_range(start + 1..start + 1, cx);
            } else {
                let caret = start + rendered.len();
                state.set_selected_range(caret..caret, cx);
            }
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
        // and move, and how the preview scroll follows the source in Split view
        // (scrolling also notifies the editor).
        let selection_sub = cx.observe(&editor, |this, editor, cx| {
            this.refresh_selection_toolbar(&editor, cx);
            this.sync_preview_scroll(&editor, cx);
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

    /// Starts inline rename of a notebook: seeds the input with the current
    /// name, marks the row as editing, and focuses the field.
    pub fn begin_notebook_rename(
        &mut self,
        id: note_core::NotebookId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let name = notebook_name(cx, &id);
        self.renaming_notebook = Some(id);
        self.notebook_input
            .update(cx, |input, cx| input.set_value(name, window, cx));
        let input = self.notebook_input.clone();
        window.defer(cx, move |window, cx| {
            input.update(cx, |input, cx| {
                let len = input.value().len();
                input.set_selected_range(0..len, cx);
                input.focus(window, cx);
            });
        });
        cx.notify();
    }

    /// Commits the inline rename to the store, unless it was cancelled.
    fn commit_notebook_rename(
        &mut self,
        name: String,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(id) = self.renaming_notebook.take() else {
            return;
        };
        self.rename_notebook(id, name, cx);
        cx.notify();
    }

    /// Abandons the inline rename without touching the store.
    fn cancel_notebook_rename(&mut self, cx: &mut Context<Self>) {
        if self.renaming_notebook.take().is_some() {
            cx.notify();
        }
    }

    /// Renames a notebook and refreshes the cached list used by every view.
    pub fn rename_notebook(
        &mut self,
        id: note_core::NotebookId,
        name: String,
        cx: &mut Context<Self>,
    ) {
        if name.trim().is_empty() {
            return;
        }
        if let Err(err) = store_mut(cx).rename_notebook(&id, &name) {
            self.show_toast(format!("Could not rename notebook: {err}"), cx);
            return;
        }
        self.refresh_notebooks(cx);
        cx.notify();
    }

    /// Deletes a notebook, moving its notes into Inbox first. The selection
    /// falls back to All Notes when the deleted notebook was selected.
    pub fn delete_notebook(&mut self, id: note_core::NotebookId, cx: &mut Context<Self>) {
        // Land any pending edits before the store retargets notes on disk, so an
        // open note is not written back afterwards with the stale notebook.
        self.flush_open(cx);

        let inbox = note_core::NotebookId::new("inbox");
        if let Err(err) = store_mut(cx).delete_notebook(&id, &inbox) {
            self.show_toast(format!("Could not delete notebook: {err}"), cx);
            return;
        }
        self.refresh_notebooks(cx);

        // Keep the open note's in-memory copy in step with the disk move.
        if let Some(open) = &self.open
            && open.read(cx).note.notebook == id
        {
            open.update(cx, |note, cx| note.set_notebook(inbox.clone(), cx));
        }

        if matches!(&self.selection, SidebarSelection::Notebook(sel) if sel == &id) {
            self.selection = SidebarSelection::AllNotes;
        }
        cx.notify();
    }

    /// Re-reads the notebooks into the global cache the views render from.
    fn refresh_notebooks(&mut self, cx: &mut Context<Self>) {
        let fresh = store(cx).notebooks().unwrap_or_default();
        cx.global_mut::<NotesGlobal>().notebooks = fresh;
    }

    /// Adds a notebook with a generated unique name and selects it.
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
