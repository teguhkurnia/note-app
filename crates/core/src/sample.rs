//! First-run sample notes, so the app opens with something to look at.
//!
//! Seeding only happens when the notes directory is empty; a user who deletes
//! every note can delete the folder to get the samples back, and nothing is
//! ever written over existing files.

use crate::model::{Note, NoteStatus, NotebookId};
use crate::store::NoteStore;
use shared::Timestamp;

/// Sample content mirroring the reference design so the UI can be compared
/// against it directly.
struct Sample {
    title: &'static str,
    notebook: &'static str,
    status: NoteStatus,
    tags: &'static [&'static str],
    age_hours: i64,
    body: &'static str,
}

const SAMPLES: &[Sample] = &[
    Sample {
        title: "Note list scrolling stutters with 3k notes",
        notebook: "work",
        status: NoteStatus::Active,
        tags: &["work", "bug"],
        age_hours: 2,
        body: "## Concept\n\nScrolling the note list stutters badly once the library \
grows past three thousand notes.\n\n## Tasks\n\n- [x] Reproduce with a seeded library\n\
- [x] Profile the row render path\n- [ ] Cache the excerpt per note\n- [ ] Re-measure\n\n\
## Notes\n\nThe row rebuilds its status icon and tags on every frame. Caching the \
plain-text excerpt per note should remove most of the work.",
    },
    Sample {
        title: "App hangs when pasting a 5,000-row table",
        notebook: "work",
        status: NoteStatus::Active,
        tags: &["work", "bug"],
        age_hours: 5,
        body: "## Concept\n\nPasting a large Markdown table freezes the editor for \
several seconds.\n\n## Tasks\n\n- [x] Confirm the freeze is layout, not parsing\n\
- [ ] Move table measurement off the UI thread\n- [ ] Cap table rows rendered per frame\n\n\
## Implementation\n\n| Stack | Choice |\n| --- | --- |\n| Framework | React |\n\
| Styling | Tailwind |",
    },
    Sample {
        title: "Pick a local vector store for semantic search",
        notebook: "work",
        status: NoteStatus::Active,
        tags: &["work", "research"],
        age_hours: 24,
        body: "## Goal\n\nSemantic search over ~3k notes, all on-device.\n\n## Tasks\n\n\
- [x] Shortlist candidates\n- [ ] Benchmark recall against keyword search\n\
- [ ] Decide on an embedding model\n\n## Notes\n\nUse the marker syntax to highlight \
`note-taking` in prose. Keep the index rebuildable from the markdown files.",
    },
    Sample {
        title: "How a release goes out",
        notebook: "projects",
        status: NoteStatus::Completed,
        tags: &["work"],
        age_hours: 24 * 4,
        body: "## Concept\n\nWriting this down because I re-derived it last week.\n\n\
## Steps\n\n1. Cut the release branch\n2. Run the full test suite\n3. Tag and publish\n\n\
## Notes\n\n> Ship the MVP first. Charts and streaks can wait for v2.",
    },
    Sample {
        title: "Migration guide: Prettier -> oxfmt & ESLint -> oxlint",
        notebook: "projects",
        status: NoteStatus::OnHold,
        tags: &["work"],
        age_hours: 24 * 2,
        body: "## Concept\n\nSwapping Prettier for oxfmt and ESLint for oxlint across \
the monorepo.\n\n## Tasks\n\n- [x] Read the migration docs\n- [ ] Update CI\n\
- [ ] Remove the old configs\n\n## Notes\n\n```tsx\nfunction App() {\n  return <div>Hello</div>;\n}\n```",
    },
    Sample {
        title: "BM25 for ranking search results",
        notebook: "projects",
        status: NoteStatus::Active,
        tags: &["research"],
        age_hours: 24 * 7,
        body: "## Concept\n\nReading up on ranking before building the search index.\n\n\
## Notes\n\nBM25 is a good default for note search: it rewards rare terms and normalizes \
for document length. FTS5 ships with it.",
    },
    Sample {
        title: "Desk setup — monitor arm",
        notebook: "inbox",
        status: NoteStatus::Completed,
        tags: &["personal"],
        age_hours: 24 * 5,
        body: "## Concept\n\nSwitched to a monitor arm so the desk stays clear.\n\n\
## Notes\n\nClamp holds fine on the 3cm top. Cable tray routed underneath.",
    },
    Sample {
        title: "Table of contents panel for long notes",
        notebook: "work",
        status: NoteStatus::Dropped,
        tags: &["work"],
        age_hours: 24 * 9,
        body: "## Concept\n\nA small outline panel that follows the headings while \
scrolling.\n\n## Notes\n\nDropped for now — the three-column layout is already busy.",
    },
];

/// Marker written once the samples have been seeded.
const SEED_MARKER: &str = "samples-seeded";

/// Writes the sample notes on a genuinely fresh install.
///
/// Only runs when the notes directory has never been populated: a marker file
/// records that seeding happened, so deleting every note later does not bring
/// the samples back on the next launch.
pub fn populate_if_empty(store: &mut NoteStore) -> shared::Result<()> {
    let marker = store.paths().root.join(SEED_MARKER);
    if marker.exists() {
        return Ok(());
    }

    let is_fresh = store
        .summaries(&crate::model::NoteFilter::default())?
        .is_empty()
        && store
            .summaries(&crate::model::NoteFilter::trash_only())?
            .is_empty();

    if is_fresh {
        let now = Timestamp::now();
        for sample in SAMPLES {
            let mut note = Note::new(NotebookId::new(sample.notebook));
            note.title = sample.title.to_string();
            note.body = sample.body.to_string();
            note.status = sample.status;
            note.tags = sample.tags.iter().map(|t| t.to_string()).collect();
            note.created =
                Timestamp::from_unix(now.unix() - sample.age_hours * 3600).unwrap_or(now);
            note.updated = note.created;
            store.save(&note)?;
        }
    }

    // Record the attempt either way: an existing library also means "already
    // seeded", and this stops us from writing on every later launch.
    let _ = std::fs::write(&marker, b"");
    Ok(())
}
