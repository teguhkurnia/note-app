//! Domain types for notes, notebooks, tags, and filters.
//!
//! These types are storage-agnostic: they appear in frontmatter, in the SQLite
//! index, and in the UI. Nothing here depends on a GUI framework.

use serde::{Deserialize, Serialize};
use shared::{Timestamp, theme};
use uuid::Uuid;

/// Stable identity for a note, stored in frontmatter as `id`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct NoteId(pub Uuid);

impl NoteId {
    pub fn new() -> Self {
        Self(Uuid::new_v4())
    }

    /// First eight hex characters, used in file names so the folder stays
    /// readable while the name remains stable across title changes.
    pub fn short(&self) -> String {
        let full = self.0.simple().to_string();
        full[..8].to_string()
    }

    /// Deterministic id for a file that has no `id` in its frontmatter, so
    /// re-scanning an externally created note keeps the same identity.
    pub fn stable_from_name(name: &str) -> Self {
        let mut h1: u64 = 0xcbf2_9ce4_8422_2325;
        let mut h2: u64 = 0x8422_2325_cbf2_9ce4;
        for byte in name.bytes() {
            h1 ^= byte as u64;
            h1 = h1.wrapping_mul(0x100_0000_01b3);
            h2 ^= (byte as u64).wrapping_add(0x9e37_79b9_7f4a_7c15);
            h2 = h2.wrapping_mul(0x100_0000_01b3);
        }
        let mut bytes = [0u8; 16];
        bytes[..8].copy_from_slice(&h1.to_be_bytes());
        bytes[8..].copy_from_slice(&h2.to_be_bytes());
        Self(Uuid::from_bytes(bytes))
    }
}

impl Default for NoteId {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Display for NoteId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl std::str::FromStr for NoteId {
    type Err = uuid::Error;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Uuid::parse_str(s).map(Self)
    }
}

/// Notebook identity, expressed as a slug so frontmatter stays human-readable
/// (`notebook: work` rather than an opaque UUID).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct NotebookId(pub String);

impl NotebookId {
    pub fn new(slug: impl Into<String>) -> Self {
        Self(slug.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Default for NotebookId {
    fn default() -> Self {
        Self("inbox".to_string())
    }
}

impl std::fmt::Display for NotebookId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Lifecycle state of a note, shown as a colored pill.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoteStatus {
    #[default]
    Active,
    OnHold,
    Completed,
    Dropped,
}

impl NoteStatus {
    pub const ALL: [Self; 4] = [Self::Active, Self::OnHold, Self::Completed, Self::Dropped];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::OnHold => "on_hold",
            Self::Completed => "completed",
            Self::Dropped => "dropped",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Active => "Active",
            Self::OnHold => "On Hold",
            Self::Completed => "Completed",
            Self::Dropped => "Dropped",
        }
    }

    pub fn color(self) -> theme::Rgb {
        match self {
            Self::Active => theme::status::ACTIVE,
            Self::OnHold => theme::status::ON_HOLD,
            Self::Completed => theme::status::COMPLETED,
            Self::Dropped => theme::status::DROPPED,
        }
    }

    pub fn from_str_opt(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|status| status.as_str() == s)
    }
}

/// Completed versus total task-list items in a note body.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TaskProgress {
    pub done: usize,
    pub total: usize,
}

impl TaskProgress {
    pub fn is_empty(self) -> bool {
        self.total == 0
    }

    pub fn label(self) -> String {
        format!("{} of {}", self.done, self.total)
    }
}

/// A notebook groups notes; the app seeds three by default.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Notebook {
    pub id: NotebookId,
    pub name: String,
}

impl Notebook {
    pub fn new(slug: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            id: NotebookId::new(slug),
            name: name.into(),
        }
    }

    /// The default set of notebooks created on first launch.
    pub fn defaults() -> Vec<Self> {
        vec![
            Self::new("inbox", "Inbox"),
            Self::new("work", "Work"),
            Self::new("projects", "Projects"),
        ]
    }
}

/// A tag with its resolved display color.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tag {
    pub name: String,
    pub color: theme::Rgb,
}

impl Tag {
    pub fn new(name: impl Into<String>) -> Self {
        let name = name.into();
        let color = theme::tag_color(&name);
        Self { name, color }
    }
}

/// A full note, including its markdown body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    pub id: NoteId,
    pub title: String,
    pub body: String,
    pub status: NoteStatus,
    pub notebook: NotebookId,
    pub tags: Vec<String>,
    pub created: Timestamp,
    pub updated: Timestamp,
}

impl Note {
    /// A blank note in the given notebook, ready to be edited.
    pub fn new(notebook: NotebookId) -> Self {
        let now = Timestamp::now();
        Self {
            id: NoteId::new(),
            title: "Untitled".to_string(),
            body: String::new(),
            status: NoteStatus::Active,
            notebook,
            tags: Vec::new(),
            created: now,
            updated: now,
        }
    }

    pub fn progress(&self) -> TaskProgress {
        crate::markdown::task_progress(&self.body)
    }
}

/// The lightweight row the note list renders, without the body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoteSummary {
    pub id: NoteId,
    pub title: String,
    pub status: NoteStatus,
    pub notebook: NotebookId,
    pub tags: Vec<String>,
    pub updated: Timestamp,
    pub excerpt: String,
    pub progress: TaskProgress,
    pub trashed: bool,
}

/// Everything needed to produce a note list: which notebook, status, and tag,
/// plus the free-text query and whether to look in the trash.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NoteFilter {
    pub notebook: Option<NotebookId>,
    pub status: Option<NoteStatus>,
    pub tag: Option<String>,
    pub trash: bool,
    pub query: String,
    /// Restricts the result to notes built from a template. Templates are
    /// ordinary notes carrying the `template` tag, so the marker needs no
    /// separate storage or file format.
    pub templates_only: bool,
    /// Caps the number of rows returned. `None` means every match.
    ///
    /// The desktop renders its list with a virtual list over the full result,
    /// but a phone screen shows a handful of rows at a time, so a shell that
    /// pages can ask for a window instead of materialising the whole library.
    pub limit: Option<usize>,
    /// Rows to skip before the limit is applied, for paging.
    pub offset: usize,
}

/// Tag that marks a note as a reusable template.
pub const TEMPLATE_TAG: &str = "template";

impl NoteFilter {
    pub fn trash_only() -> Self {
        Self {
            trash: true,
            ..Self::default()
        }
    }

    pub fn matches_summary(&self, summary: &NoteSummary) -> bool {
        let has_tag = |wanted: &str| summary.tags.iter().any(|t| t.eq_ignore_ascii_case(wanted));

        self.trash == summary.trashed
            && self
                .notebook
                .as_ref()
                .is_none_or(|notebook| &summary.notebook == notebook)
            && self.status.is_none_or(|status| summary.status == status)
            && self.tag.as_deref().is_none_or(has_tag)
            && (!self.templates_only || has_tag(TEMPLATE_TAG))
    }
}

/// Counts per status plus the overall total, for the sidebar badges.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StatusCounts {
    pub total: usize,
    pub active: usize,
    pub on_hold: usize,
    pub completed: usize,
    pub dropped: usize,
    pub trashed: usize,
}

impl StatusCounts {
    pub fn of(&self, status: NoteStatus) -> usize {
        match status {
            NoteStatus::Active => self.active,
            NoteStatus::OnHold => self.on_hold,
            NoteStatus::Completed => self.completed,
            NoteStatus::Dropped => self.dropped,
        }
    }

    pub fn add(&mut self, status: NoteStatus, trashed: bool) {
        if trashed {
            self.trashed += 1;
        } else {
            self.total += 1;
            match status {
                NoteStatus::Active => self.active += 1,
                NoteStatus::OnHold => self.on_hold += 1,
                NoteStatus::Completed => self.completed += 1,
                NoteStatus::Dropped => self.dropped += 1,
            }
        }
    }
}
