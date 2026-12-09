//! Domain model and storage for note-app.
//!
//! The crate is GUI-agnostic: it knows how to parse and write markdown files,
//! keep a derived SQLite index in step, and answer list/search/count queries.
//! A shell (desktop, mobile, web) only has to render what this crate returns.

pub mod assets;
pub mod emoji;
pub mod language;
pub mod markdown;
pub mod model;
pub mod repo;
pub mod sample;
pub mod slash;
pub mod store;

pub use model::{
    Note, NoteFilter, NoteId, NoteStatus, NoteSummary, Notebook, NotebookId, StatusCounts, Tag,
    TaskProgress,
};
pub use store::NoteStore;
