use super::*;

impl Workspace {
    /// Opens a note from the list into the note screen.
    pub(super) fn open_note(&mut self, id: NoteId, window: &mut Window, cx: &mut Context<Self>) {
        let note = match self.store.load(id) {
            Ok(Some(note)) => note,
            Ok(None) => {
                self.notify("that note no longer exists", cx);
                return;
            }
            Err(err) => {
                self.notify(&format!("cannot open the note: {err}"), cx);
                return;
            }
        };

        let editor = cx.new(|cx| {
            TextareaState::new(window, cx)
                .default_value(note.body.clone())
                .placeholder("Write markdown…")
        });
        let title = cx.new(|cx| {
            let mut state = TextareaState::new(window, cx)
                .soft_wrap(true)
                .default_value(note.title.clone())
                .placeholder("Untitled");
            // A textarea's layout is a fixed row count unless it is told to
            // grow; at the default of one row a long title scrolled inside the
            // field instead of showing all of it.
            state.set_auto_grow(1, 8, cx);
            state
        });
        let tag_input = cx.new(|cx| InputState::new(window, cx).placeholder("Add tag…"));

        let editor_subscription = cx.subscribe_in(&editor, window, |this, _, event, window, cx| {
            if matches!(event, InputEvent::Change) {
                this.save_open(window, cx);
            }
        });
        let title_subscription = cx.subscribe_in(&title, window, |this, _, event, window, cx| {
            if matches!(event, InputEvent::Change) {
                this.save_open(window, cx);
            }
        });
        let tag_subscription = cx.subscribe_in(&tag_input, window, |this, _, event, window, cx| {
            match event {
                InputEvent::PressEnter { .. } => this.commit_tag(window, cx),
                // Tapping anywhere else closes the field: a phone has no
                // Escape key.
                InputEvent::Blur if this.tag_editing => {
                    this.tag_editing = false;
                    cx.notify();
                }
                _ => {}
            }
        });

        self.dirty = false;
        self.save_task = None;
        self.tag_editing = false;
        self.open = Some(OpenNote {
            note,
            editor,
            title,
            tag_input,
        });
        self._subscriptions.push(editor_subscription);
        self._subscriptions.push(title_subscription);
        self._subscriptions.push(tag_subscription);
        self.screen = Screen::Note;
        self.mode = Mode::Preview;
        // Slide in from the list rather than cutting: the note comes from the
        // edge the back gesture returns to.
        self.nav = 0.0;
        self.animate_nav(1.0, cx);
    }

    /// Copies the widgets' text back into the note and schedules a write.
    ///
    /// The write is debounced: saving on every keystroke meant a file write, a
    /// full-text re-index and a list query per character, which is what made a
    /// long note lag while typing. The in-memory note is updated immediately,
    /// so the preview and mode switches see the latest text.
    pub(super) fn save_open(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = self.open.as_mut() else {
            return;
        };

        // Reading the widgets copies their text, so skip it until something
        // actually changed the document. `value()` is O(document length).
        let body = open.editor.read(cx).value().to_string();
        // The title field wraps, so it can hold line breaks; a note title is
        // one line in the frontmatter, so they become spaces.
        let title = open.title.read(cx).value().replace('\n', " ");
        if body == open.note.body && title == open.note.title {
            return;
        }

        open.note.body = body;
        open.note.title = if title.trim().is_empty() {
            "Untitled".to_string()
        } else {
            title
        };
        open.note.updated = shared::Timestamp::now();
        self.dirty = true;

        // Replacing the handle cancels the previous timer, which is what makes
        // this a debounce rather than a stream of writes.
        self.save_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(SAVE_DEBOUNCE_MS))
                .await;
            this.update(cx, |this, cx| this.flush_save(cx)).ok();
        }));
    }

    /// Writes the open note if it has unsaved edits.
    pub(super) fn flush_save(&mut self, cx: &mut Context<Self>) {
        if !self.dirty {
            return;
        }

        let Some(open) = self.open.as_ref() else {
            self.dirty = false;
            return;
        };
        let note = open.note.clone();
        match self.store.save(&note) {
            Ok(()) => {
                self.dirty = false;
                // The list is not on screen while a note is open; it is
                // refreshed when the note closes.
            }
            Err(err) => self.notify(&format!("cannot save: {err}"), cx),
        }
    }

    pub(super) fn create_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // A new note is never trashed, so creating one from the trash would
        // otherwise drop the user into a note that is missing from the list
        // behind it.
        if self.scope == Scope::Trash {
            self.scope = Scope::All;
        }
        self.clear_selection(cx);

        let notebook = self
            .filter
            .notebook
            .clone()
            .unwrap_or_else(|| Notebook::defaults()[0].id.clone());

        match self.store.create(notebook) {
            Ok(note) => {
                self.refresh(cx);
                self.open_note(note.id, window, cx);
                self.mode = Mode::Edit;
                // A new note exists to be typed into; focus it so the keyboard
                // comes up without an extra tap. Selecting the placeholder
                // title means typing replaces "Untitled" instead of appending.
                if let Some(open) = self.open.as_ref() {
                    open.title.focus_handle(cx).focus(window, cx);
                    open.title
                        .update(cx, |title, cx| title.select_all(window, cx));
                }
                self.notify("New note", cx);
            }
            Err(err) => self.notify(&format!("cannot create a note: {err}"), cx),
        }
    }

    pub(super) fn close_note(&mut self, cx: &mut Context<Self>) {
        // Leaving the note is the one moment the debounce must not lose work:
        // write now rather than waiting for a timer that may never fire.
        self.flush_save(cx);
        // The note stays loaded while it slides out; `finish_close` drops it
        // when the animation lands.
        self.animate_nav(0.0, cx);
    }

    /// Clears the note once its exit animation has finished.
    pub(super) fn finish_close(&mut self, cx: &mut Context<Self>) {
        self.open = None;
        self.screen = Screen::List;
        self.nav = 0.0;
        // Give the shell focus back: the editor's textarea held it, and back
        // must reach the list again once it closes.
        self.refocus = true;
        self.refresh(cx);
    }

    /// Animates [`Self::nav`] to `target` (0 list, 1 note).
    pub(super) fn animate_nav(&mut self, target: f32, cx: &mut Context<Self>) {
        self.nav_gen += 1;
        let generation = self.nav_gen;
        let from = self.nav;

        if (from - target).abs() < 0.01 {
            self.nav = target;
            if target == 0.0 {
                self.finish_close(cx);
            }
            cx.notify();
            return;
        }

        cx.spawn(async move |this, cx| {
            // Same cadence as the drawer, driven by the clock rather than a
            // step count so a late frame does not stretch the transition.
            let start = std::time::Instant::now();
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(16))
                    .await;
                let (eased, done) = Self::animation_progress(start, NAV_MS);
                let value = from + (target - from) * eased;
                // `None` means a newer animation superseded this one.
                let step = this
                    .update(cx, |this, cx| -> Option<bool> {
                        if this.nav_gen != generation {
                            return None;
                        }
                        this.nav = if done { target } else { value };
                        cx.notify();
                        Some(done)
                    })
                    .ok()
                    .flatten();

                match step {
                    None => return,
                    Some(true) if target == 0.0 => {
                        // The note is dropped once it has slid away.
                        this.update(cx, |this, cx| {
                            if this.nav_gen == generation {
                                this.finish_close(cx);
                            }
                        })
                        .ok();
                        return;
                    }
                    Some(true) => return,
                    Some(false) => {}
                }
            }
        })
        .detach();
    }

    /// Rewrites a task marker and writes the note back.
    ///
    /// The editor is updated too: the preview and the source share one note,
    /// and leaving the textarea stale would let the next keystroke undo the
    /// toggle.
    pub(super) fn toggle_task_at(
        &mut self,
        marker_range: std::ops::Range<usize>,
        checked: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(open) = self.open.as_mut() else {
            return;
        };
        if marker_range.end > open.note.body.len() {
            return;
        }

        let marker = if checked { "[x]" } else { "[ ]" };
        open.note.body.replace_range(marker_range, marker);
        open.note.updated = shared::Timestamp::now();

        let body = open.note.body.clone();
        open.editor
            .update(cx, |state, cx| state.set_value(body, window, cx));

        let note = open.note.clone();
        if let Err(err) = self.store.save(&note) {
            self.notify(&format!("cannot save: {err}"), cx);
            return;
        }
        // The direct write above already persisted this change.
        self.dirty = false;
        cx.notify();
    }

    /// Shows or hides the inline tag field, focusing it when it opens.
    pub(super) fn toggle_tag_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.tag_editing = !self.tag_editing;
        if self.tag_editing
            && let Some(open) = self.open.as_ref()
        {
            // Deferred: the field is not in the tree until this update is
            // rendered, and focusing a widget that is not laid out yet drops
            // the focus again on the next frame.
            let tag_input = open.tag_input.clone();
            window.defer(cx, move |window, cx| {
                tag_input.update(cx, |input, cx| input.focus(window, cx));
            });
        }
        cx.notify();
    }

    /// Adds the typed tag and clears the field for the next one.
    pub(super) fn commit_tag(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let tag = {
            let Some(open) = self.open.as_mut() else {
                return;
            };
            let raw = open.tag_input.read(cx).value().to_string();
            let tag = raw.trim().trim_start_matches('#').trim().to_string();
            open.tag_input
                .update(cx, |input, cx| input.set_value("", window, cx));

            if tag.is_empty() || open.note.tags.iter().any(|t| t.eq_ignore_ascii_case(&tag)) {
                return;
            }
            open.note.tags.push(tag.clone());
            open.note.updated = shared::Timestamp::now();
            tag
        };

        self.dirty = true;
        self.flush_save(cx);
        self.refresh(cx);
        self.notify(&format!("Tag “{tag}” added"), cx);
    }

    /// Drops a tag from the open note.
    pub(super) fn remove_tag(&mut self, tag: &str, cx: &mut Context<Self>) {
        {
            let Some(open) = self.open.as_mut() else {
                return;
            };
            if !open.note.tags.iter().any(|existing| existing == tag) {
                return;
            }
            open.note.tags.retain(|existing| existing != tag);
            open.note.updated = shared::Timestamp::now();
        }

        self.dirty = true;
        self.flush_save(cx);
        self.refresh(cx);
        self.notify(&format!("Tag “{tag}” removed"), cx);
    }

    /// Moves the open note to another notebook.
    pub(super) fn move_to_notebook(
        &mut self,
        notebook: note_core::NotebookId,
        cx: &mut Context<Self>,
    ) {
        let Some(open) = self.open.as_mut() else {
            return;
        };
        if open.note.notebook == notebook {
            return;
        }
        open.note.notebook = notebook;
        open.note.updated = shared::Timestamp::now();

        let note = open.note.clone();
        if let Err(err) = self.store.save(&note) {
            self.notify(&format!("cannot move the note: {err}"), cx);
            return;
        }
        self.dirty = false;

        let name = self
            .notebooks
            .iter()
            .find(|notebook| notebook.id == note.notebook)
            .map(|notebook| notebook.name.clone())
            .unwrap_or_default();
        self.refresh(cx);
        self.notify(&format!("Moved to {name}"), cx);
    }

    pub(super) fn set_status(&mut self, status: NoteStatus, cx: &mut Context<Self>) {
        let Some(open) = self.open.as_mut() else {
            return;
        };
        open.note.status = status;
        open.note.updated = shared::Timestamp::now();

        let note = open.note.clone();
        if let Err(err) = self.store.save(&note) {
            self.notify(&format!("cannot change the status: {err}"), cx);
            return;
        }
        self.dirty = false;
        self.refresh(cx);
    }

    /// Moves the open note to the trash and returns to the list.
    pub(super) fn trash_open(&mut self, cx: &mut Context<Self>) {
        // Persist the last edits before the file is moved, not after.
        self.flush_save(cx);
        let Some(open) = self.open.take() else {
            return;
        };
        if let Err(err) = self.store.trash(open.note.id) {
            self.notify(&format!("cannot delete: {err}"), cx);
            return;
        }
        self.screen = Screen::List;
        self.nav = 0.0;
        self.refocus = true;
        self.refresh(cx);
        self.notify("Moved to trash", cx);
    }

    /// Handles the Android back button, which the platform delivers as Escape.
    ///
    /// Back is the navigation affordance a phone user reaches for first, so the
    /// shell walks the same stack the on-screen buttons do: close an open
    /// drawer, drop a selection, then leave the note for the list. On the list
    /// it sends the app to the background.
    pub(super) fn on_back_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        // Held keys repeat; one press should move one step.
        if event.keystroke.key != "escape" || event.is_held {
            return false;
        }

        if self.drawer > 0.0 {
            self.close_drawer(cx);
            return true;
        }

        if self.selecting {
            self.clear_selection(cx);
            return true;
        }

        if self.screen == Screen::Note {
            self.close_note(cx);
            return true;
        }

        // Nothing left to go back to: send the app to the background, which is
        // what back does on the root screen of an Android app.
        #[cfg(target_os = "android")]
        if let Err(err) = gpui_mobile::android::jni::move_task_to_back() {
            log::warn!("cannot move the task to the back: {err}");
        }
        true
    }
}
