use std::path::PathBuf;

/// Errors surfaced by the storage and domain layers.
///
/// Kept free of database-specific types so this crate stays UI- and
/// backend-agnostic; `note-core` maps its own errors into these variants.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("i/o error at {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("storage error: {0}")]
    Storage(String),

    #[error("invalid markdown frontmatter: {0}")]
    Frontmatter(String),

    #[error("note {0} not found")]
    NoteNotFound(String),

    #[error("no data directory available; set NOTE_APP_DATA_DIR to override")]
    NoDataDir,

    #[error("unsupported or unrecognized image format")]
    UnsupportedImage,
}

pub type Result<T> = std::result::Result<T, Error>;

/// Adds path context to an i/o result so callers see which file failed.
pub trait IoContext<T> {
    fn at(self, path: impl Into<PathBuf>) -> Result<T>;
}

impl<T> IoContext<T> for std::result::Result<T, std::io::Error> {
    fn at(self, path: impl Into<PathBuf>) -> Result<T> {
        let path = path.into();
        self.map_err(|source| Error::Io { path, source })
    }
}
