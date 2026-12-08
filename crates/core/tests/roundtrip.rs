//! Frontmatter parse/render round-trip and body edge cases.

use note_core::markdown::{
    excerpt, parse_note, render_note, slugify, split_frontmatter, task_progress,
};
use note_core::{Note, NoteId, NoteStatus, NotebookId, TaskProgress};
use shared::Timestamp;

fn sample_note() -> Note {
    Note {
        id: NoteId::new(),
        title: "Create a habit tracker".to_string(),
        body: "## Concept\n\nA tiny web app for tracking daily habits.\n\n## Tasks\n\n- [ ] Scaffold the project\n- [x] Set up routing\n".to_string(),
        status: NoteStatus::Active,
        notebook: NotebookId::new("work"),
        tags: vec!["work".to_string(), "bug".to_string()],
        created: Timestamp::from_unix(1_700_000_000).unwrap(),
        updated: Timestamp::from_unix(1_700_003_600).unwrap(),
    }
}

#[test]
fn frontmatter_round_trip_preserves_every_field() {
    let note = sample_note();
    let rendered = render_note(&note);
    let parsed = parse_note(&rendered, "ignored-name");

    assert_eq!(parsed.id, note.id);
    assert_eq!(parsed.title, note.title);
    assert_eq!(parsed.body.trim_end(), note.body.trim_end());
    assert_eq!(parsed.status, note.status);
    assert_eq!(parsed.notebook, note.notebook);
    assert_eq!(parsed.tags, note.tags);
    assert_eq!(parsed.created, note.created);
    assert_eq!(parsed.updated, note.updated);
}

#[test]
fn delimiter_inside_fenced_code_is_not_frontmatter_end() {
    let note = Note {
        body: "```\n---\nnot a delimiter\n---\n```\n\ntrailing\n".to_string(),
        ..sample_note()
    };
    let rendered = render_note(&note);
    let (yaml, body) = split_frontmatter(&rendered);

    assert!(yaml.is_some());
    assert!(body.contains("not a delimiter"));
    assert!(body.contains("trailing"));

    let parsed = parse_note(&rendered, "x");
    assert_eq!(parsed.body.trim_end(), note.body.trim_end());
}

#[test]
fn plain_markdown_without_frontmatter_uses_heading_as_title() {
    let raw = "# My Journal\n\nSome thoughts today.\n";
    let note = parse_note(raw, "my-journal");

    assert_eq!(note.title, "My Journal");
    assert_eq!(note.status, NoteStatus::Active);
    assert_eq!(note.notebook.as_str(), "inbox");
    assert!(note.tags.is_empty());
    // No frontmatter id: identity is derived from the file stem, stably.
    assert_eq!(note.id, parse_note(raw, "my-journal").id);
}

#[test]
fn task_progress_ignores_fence_and_counts_variants() {
    let body = "\
- [ ] one
* [x] two
  + [X] three
- [~] not a task
```md
- [x] hidden in code
```
- [ ] four
";
    assert_eq!(task_progress(body), TaskProgress { done: 2, total: 4 });
}

#[test]
fn excerpt_is_single_line_without_markdown() {
    let body = "# Title\n\n## Section\n\n- [ ] A **bold** item\n\n> quoted";
    let text = excerpt(body, 200);
    assert!(!text.contains('#'));
    assert!(!text.contains('*'));
    assert!(!text.contains('\n'));
    assert!(text.contains("A bold item"));
}

#[test]
fn slugify_is_filesystem_safe() {
    assert_eq!(
        slugify("Desk setup — monitor arm"),
        "desk-setup-monitor-arm"
    );
    assert_eq!(slugify("What/how: why?"), "what-how-why");
    assert_eq!(slugify("      "), "untitled");
}

#[test]
fn render_is_stable_across_two_passes() {
    let note = sample_note();
    let once = render_note(&note);
    let twice = render_note(&parse_note(&once, "x"));
    assert_eq!(once, twice);
}
