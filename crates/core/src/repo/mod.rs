//! Storage backends: the markdown files (source of truth) and the derived
//! SQLite index used for listing and search.

pub mod fs;
pub mod index;

pub use fs::FsRepo;
pub use index::Index;
