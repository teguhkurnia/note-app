use super::*;

impl Workspace {
    // ── Data ────────────────────────────────────────────────────────────────

    /// Recomputes the visible list and the sidebar counts.
    pub(super) fn refresh(&mut self, cx: &mut Context<Self>) {
        self.filter.query = self.search.read(cx).value().to_string();
        self.apply_scope();

        // Ask for one more than a page so "load more" is only offered when
        // something is actually left, without a second COUNT query.
        self.filter.limit = Some(PAGE_SIZE + 1);
        self.filter.offset = 0;

        let mut notes = match self.store.summaries(&self.filter) {
            Ok(notes) => notes,
            Err(err) => {
                self.notify(&format!("cannot list notes: {err}"), cx);
                Vec::new()
            }
        };

        self.has_more = notes.len() > PAGE_SIZE;
        notes.truncate(PAGE_SIZE);
        self.summaries = notes;
        self.rows = self.summaries.iter().map(RowData::from).collect();
        self.counts = self.store.counts().unwrap_or_default();
        self.notebook_counts = self.store.notebook_counts().unwrap_or_default();
        self.tag_counts = self.store.tags_with_counts().unwrap_or_default();
        cx.notify();
    }

    /// Writes the current [`Scope`] into the filter.
    pub(super) fn apply_scope(&mut self) {
        // Reset every dimension the scope can set. Leaving one behind made a
        // previous filter stick: switching from a tag to Templates kept the tag
        // clause and showed the same rows.
        self.filter.notebook = None;
        self.filter.status = None;
        self.filter.tag = None;
        self.filter.templates_only = false;
        self.filter.trash = false;

        match &self.scope {
            Scope::All => {}
            Scope::Templates => self.filter.templates_only = true,
            Scope::Notebook(index) => {
                self.filter.notebook = self.notebooks.get(*index).map(|n| n.id.clone());
            }
            Scope::Status(status) => self.filter.status = Some(*status),
            Scope::Tag(tag) => self.filter.tag = Some(tag.clone()),
            Scope::Trash => self.filter.trash = true,
        }
    }

    /// Appends the next page to the list.
    pub(super) fn load_more(&mut self, cx: &mut Context<Self>) {
        self.filter.offset = self.summaries.len();

        match self.store.summaries(&self.filter) {
            Ok(mut notes) => {
                self.has_more = notes.len() > PAGE_SIZE;
                notes.truncate(PAGE_SIZE);
                self.summaries.extend(notes);
                self.rows = self.summaries.iter().map(RowData::from).collect();
            }
            Err(err) => self.notify(&format!("cannot list notes: {err}"), cx),
        }
        cx.notify();
    }

    /// Switches the filter chip and reloads from the first page.
    pub(super) fn set_scope(&mut self, scope: Scope, cx: &mut Context<Self>) {
        self.scope = scope;
        self.refresh(cx);
    }

    /// The heading for the current scope, e.g. "All Notes" or "Work".
    pub(super) fn scope_title(&self) -> String {
        match &self.scope {
            Scope::All => "All Notes".to_string(),
            Scope::Templates => "Note Templates".to_string(),
            Scope::Notebook(index) => self
                .notebooks
                .get(*index)
                .map(|notebook| notebook.name.clone())
                .unwrap_or_else(|| "Notebook".to_string()),
            Scope::Status(status) => status.label().to_string(),
            Scope::Tag(tag) => format!("#{tag}"),
            Scope::Trash => "Trash".to_string(),
        }
    }
}
