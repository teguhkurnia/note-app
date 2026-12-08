use std::path::PathBuf;

use crate::error::{Error, Result};

/// Environment variable that overrides every derived path. Tests rely on it to
/// point the whole app at a temporary directory.
pub const DATA_DIR_ENV: &str = "NOTE_APP_DATA_DIR";

/// Resolved on-disk locations for the application.
///
/// Layout under [`Self::root`]:
/// ```text
/// notes/        one markdown file per note
/// trash/        deleted notes, kept until purged
/// assets/       pasted and dropped images, content-hashed
/// index.sqlite  derived search/metadata index (safe to delete)
/// config.json   window size, panel widths, theme
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppPaths {
    pub root: PathBuf,
}

impl AppPaths {
    /// Resolves paths from `NOTE_APP_DATA_DIR`, falling back to the platform
    /// data directory for `note-app`.
    pub fn resolve() -> Result<Self> {
        if let Some(dir) = std::env::var_os(DATA_DIR_ENV) {
            return Ok(Self {
                root: PathBuf::from(dir),
            });
        }

        let dirs =
            directories::ProjectDirs::from("io", "noteapp", "note-app").ok_or(Error::NoDataDir)?;
        Ok(Self {
            root: dirs.data_dir().to_path_buf(),
        })
    }

    /// Builds paths rooted at an explicit directory.
    pub fn at(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn notes_dir(&self) -> PathBuf {
        self.root.join("notes")
    }

    pub fn trash_dir(&self) -> PathBuf {
        self.root.join("trash")
    }

    /// Where pasted and dropped images live. Notes reference them with a path
    /// relative to the data root (`assets/<name>`), so the reference is stable
    /// regardless of where the notes folder is.
    pub fn assets_dir(&self) -> PathBuf {
        self.root.join("assets")
    }

    pub fn index_db(&self) -> PathBuf {
        self.root.join("index.sqlite")
    }

    pub fn config_file(&self) -> PathBuf {
        self.root.join("config.json")
    }

    /// Creates the directories the app writes to. Idempotent.
    pub fn ensure(&self) -> Result<()> {
        use crate::error::IoContext as _;
        for dir in [
            self.root.clone(),
            self.notes_dir(),
            self.trash_dir(),
            self.assets_dir(),
        ] {
            std::fs::create_dir_all(&dir).at(dir)?;
        }
        Ok(())
    }
}
