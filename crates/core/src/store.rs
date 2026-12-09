//! The single entry point the UI talks to.
//!
//! [`NoteStore`] keeps the filesystem and the index in step: writes always go
//! to the markdown file first, then the index is updated from the same value.
//! If the index is deleted, [`NoteStore::open`] rebuilds it by scanning files.

use std::path::PathBuf;

use shared::{AppPaths, Result};

use crate::model::{Note, NoteFilter, NoteId, NoteSummary, Notebook, NotebookId, StatusCounts};
use crate::repo::{FsRepo, Index};

/// Owns both storage layers and exposes note-level operations.
pub struct NoteStore {
    paths: AppPaths,
    fs: FsRepo,
    index: Index,
}

impl NoteStore {
    /// Opens the store, creating directories, seeding defaults, and reconciling
    /// the index with what is actually on disk.
    pub fn open(paths: AppPaths) -> Result<Self> {
        paths.ensure()?;
        let fs = FsRepo::new(paths.notes_dir(), paths.trash_dir());
        let index = Index::open(&paths.index_db())?;
        index.seed_notebooks(&Notebook::defaults())?;

        let mut store = Self { paths, fs, index };
        store.sync_index()?;
        Ok(store)
    }

    /// Opens a store rooted at an arbitrary directory, for tests.
    pub fn open_at(root: impl Into<PathBuf>) -> Result<Self> {
        Self::open(AppPaths::at(root))
    }

    pub fn paths(&self) -> &AppPaths {
        &self.paths
    }

    /// Reconciles the index with the filesystem by scanning every note file.
    /// Cheap enough to run on launch and removes any chance of index drift.
    pub fn sync_index(&mut self) -> Result<()> {
        let mut live = Vec::new();
        for path in self.fs.list_files()? {
            let note = self.fs.read_file(&path)?;
            live.push((note, path));
        }
        let mut trashed = Vec::new();
        for path in self.fs.list_trashed()? {
            let note = self.fs.read_file(&path)?;
            trashed.push((note, path));
        }
        self.index.rebuild(&live, &trashed)
    }

    /// Creates a new note file and indexes it.
    pub fn create(&mut self, notebook: NotebookId) -> Result<Note> {
        let note = Note::new(notebook);
        let path = self.fs.write_note(&note)?;
        self.index.upsert(&note, &path, false)?;
        Ok(note)
    }

    /// Writes a note to disk exactly as given and updates the index.
    ///
    /// The store never rewrites `updated` on its own: callers that are making
    /// an edit set the timestamp, which keeps imported and seeded notes at
    /// their original times.
    pub fn save(&mut self, note: &Note) -> Result<()> {
        let path = self.fs.write_note(note)?;
        self.index.upsert(note, &path, false)?;
        Ok(())
    }

    /// Loads the full note from disk.
    ///
    /// Searches the live notes first, then the trash, so a note opened from the
    /// Trash view shows its content instead of an empty editor.
    pub fn load(&self, id: NoteId) -> Result<Option<Note>> {
        if let Some(path) = self.fs.find_by_id(&id)? {
            return Ok(Some(self.fs.read_file(&path)?));
        }
        for path in self.fs.list_trashed()? {
            let note = self.fs.read_file(&path)?;
            if note.id == id {
                return Ok(Some(note));
            }
        }
        Ok(None)
    }

    /// Whether the note lives in the trash right now.
    pub fn is_trashed(&self, id: NoteId) -> Result<bool> {
        Ok(self.load(id)?.is_some() && self.fs.find_by_id(&id)?.is_none())
    }

    /// Moves a note to the trash and marks it in the index.
    pub fn trash(&mut self, id: NoteId) -> Result<()> {
        let Some(path) = self.fs.find_by_id(&id)? else {
            return Ok(());
        };
        let dest = self.fs.trash_file(&path)?;
        let note = self.fs.read_file(&dest)?;
        self.index.upsert(&note, &dest, true)?;
        Ok(())
    }

    /// Restores a note from the trash back into the notes directory.
    pub fn restore(&mut self, id: NoteId) -> Result<()> {
        for path in self.fs.list_trashed()? {
            let note = self.fs.read_file(&path)?;
            if note.id == id {
                let dest = self.fs.restore_file(&path)?;
                self.index.upsert(&note, &dest, false)?;
                return Ok(());
            }
        }
        Ok(())
    }

    /// Permanently removes a note file and its index row.
    pub fn purge(&mut self, id: NoteId) -> Result<()> {
        if let Some(path) = self.fs.find_by_id(&id)? {
            std::fs::remove_file(&path).ok();
        }
        for path in self.fs.list_trashed()? {
            if let Ok(note) = self.fs.read_file(&path)
                && note.id == id
            {
                std::fs::remove_file(&path).ok();
            }
        }
        self.index.remove(id)
    }

    pub fn summaries(&self, filter: &NoteFilter) -> Result<Vec<NoteSummary>> {
        self.index.query(filter)
    }

    pub fn counts(&self) -> Result<StatusCounts> {
        self.index.counts()
    }

    pub fn tags_with_counts(&self) -> Result<Vec<(String, usize)>> {
        self.index.tags_with_counts()
    }

    pub fn notebooks(&self) -> Result<Vec<Notebook>> {
        self.index.notebooks()
    }

    /// How many live notes each notebook holds.
    pub fn notebook_counts(&self) -> Result<Vec<(NotebookId, usize)>> {
        self.index.notebook_counts()
    }

    pub fn add_notebook(&mut self, notebook: &Notebook) -> Result<()> {
        self.index.add_notebook(notebook)
    }

    /// Renames a notebook's display name, keeping its id (and so every note's
    /// `notebook:` reference) unchanged.
    pub fn rename_notebook(&mut self, id: &NotebookId, name: &str) -> Result<()> {
        let name = name.trim();
        if name.is_empty() {
            return Err(shared::Error::Storage(
                "a notebook name cannot be empty".to_string(),
            ));
        }
        self.index.rename_notebook(id, name)
    }

    /// Deletes a notebook, moving its notes (on disk and in the index) to
    /// `move_to` first so no note is left pointing at a missing notebook. The
    /// Inbox cannot be deleted: it is the target other deletions fall back to.
    pub fn delete_notebook(&mut self, id: &NotebookId, move_to: &NotebookId) -> Result<()> {
        if id.as_str() == "inbox" {
            return Err(shared::Error::Storage(
                "the Inbox notebook cannot be deleted".to_string(),
            ));
        }

        // Reassign every live note in this notebook. Notes are file-first, so
        // each is read, retargeted, and written back before the index reflects
        // it. Trashed notes keep their old `notebook:` until restored; that is
        // harmless because a deleted notebook simply no longer appears.
        let filter = NoteFilter {
            notebook: Some(id.clone()),
            ..Default::default()
        };
        for summary in self.index.query(&filter)? {
            if let Some(mut note) = self.load(summary.id)? {
                note.notebook = move_to.clone();
                self.save(&note)?;
            }
        }

        self.index.remove_notebook(id)
    }
}
