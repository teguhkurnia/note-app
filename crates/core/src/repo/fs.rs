//! Filesystem storage: one markdown file per note, atomic writes, soft delete.

use std::path::{Path, PathBuf};

use shared::{Error, Result, error::IoContext as _};

use crate::markdown;
use crate::model::Note;

/// Owns the `notes/` and `trash/` directories.
#[derive(Debug, Clone)]
pub struct FsRepo {
    notes_dir: PathBuf,
    trash_dir: PathBuf,
}

impl FsRepo {
    pub fn new(notes_dir: PathBuf, trash_dir: PathBuf) -> Self {
        Self {
            notes_dir,
            trash_dir,
        }
    }

    pub fn notes_dir(&self) -> &Path {
        &self.notes_dir
    }

    /// All note files currently on disk, excluding the trash folder.
    pub fn list_files(&self) -> Result<Vec<PathBuf>> {
        list_markdown_files(&self.notes_dir)
    }

    /// Note files that were moved to the trash.
    pub fn list_trashed(&self) -> Result<Vec<PathBuf>> {
        list_markdown_files(&self.trash_dir)
    }

    /// Reads and parses a note file.
    pub fn read_file(&self, path: &Path) -> Result<Note> {
        let raw = std::fs::read_to_string(path).at(path)?;
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("untitled");
        Ok(markdown::parse_note(&raw, stem))
    }

    /// Writes a note using a temp file plus rename, so a crash mid-write never
    /// leaves a truncated note behind.
    ///
    /// The file name embeds a slug of the title and the short id. When a note
    /// is retitled, the old file is removed after the new one lands.
    pub fn write_note(&self, note: &Note) -> Result<PathBuf> {
        std::fs::create_dir_all(&self.notes_dir).at(&self.notes_dir)?;

        let file_name = format!("{}-{}.md", markdown::slugify(&note.title), note.id.short());
        let target = self.notes_dir.join(&file_name);
        let contents = markdown::render_note(note);

        let tmp = self.notes_dir.join(format!(".{file_name}.tmp"));
        std::fs::write(&tmp, contents.as_bytes()).at(&tmp)?;
        std::fs::rename(&tmp, &target).at(&target)?;

        // Remove any stale file for the same note under a previous title.
        for existing in list_markdown_files(&self.notes_dir)? {
            if existing == target {
                continue;
            }
            if existing
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.ends_with(&format!("-{}.md", note.id.short())))
            {
                let _ = std::fs::remove_file(&existing);
            }
        }

        Ok(target)
    }

    /// Moves a note file into the trash directory. Never deletes content.
    pub fn trash_file(&self, path: &Path) -> Result<PathBuf> {
        std::fs::create_dir_all(&self.trash_dir).at(&self.trash_dir)?;
        let name = path
            .file_name()
            .ok_or_else(|| Error::Storage(format!("invalid path: {}", path.display())))?;
        let mut dest = self.trash_dir.join(name);

        // Avoid clobbering a previously trashed file with the same name.
        if dest.exists() {
            let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("note");
            let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("md");
            let stamp = shared::Timestamp::now().unix();
            dest = self.trash_dir.join(format!("{stem}-{stamp}.{ext}"));
        }

        std::fs::rename(path, &dest).at(&dest)?;
        Ok(dest)
    }

    /// Restores a trashed file back into the notes directory.
    pub fn restore_file(&self, path: &Path) -> Result<PathBuf> {
        std::fs::create_dir_all(&self.notes_dir).at(&self.notes_dir)?;
        let name = path
            .file_name()
            .ok_or_else(|| Error::Storage(format!("invalid path: {}", path.display())))?;
        let dest = self.notes_dir.join(name);
        std::fs::rename(path, &dest).at(&dest)?;
        Ok(dest)
    }

    /// Finds the file that holds a note id, if one exists.
    pub fn find_by_id(&self, id: &crate::model::NoteId) -> Result<Option<PathBuf>> {
        let suffix = format!("-{}.md", id.short());
        Ok(list_markdown_files(&self.notes_dir)?
            .into_iter()
            .find(|path| {
                path.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.ends_with(&suffix))
            }))
    }
}

fn list_markdown_files(dir: &Path) -> Result<Vec<PathBuf>> {
    if !dir.exists() {
        return Ok(Vec::new());
    }
    let mut files = Vec::new();
    for entry in std::fs::read_dir(dir).at(dir)? {
        let entry = entry.at(dir)?;
        let path = entry.path();
        if path.extension().is_some_and(|ext| ext == "md") {
            files.push(path);
        }
    }
    files.sort();
    Ok(files)
}
