//! End-to-end store behaviour over a real temporary directory.

use note_core::{Note, NoteFilter, NoteStatus, NoteStore, NotebookId};
use tempfile::TempDir;

fn store() -> (TempDir, NoteStore) {
    let dir = TempDir::new().unwrap();
    let store = NoteStore::open_at(dir.path()).unwrap();
    (dir, store)
}

fn note_in(store: &mut NoteStore, notebook: &str, title: &str, body: &str) -> Note {
    let mut note = store.create(NotebookId::new(notebook)).unwrap();
    note.title = title.to_string();
    note.body = body.to_string();
    store.save(&note).unwrap();
    note
}

#[test]
fn create_save_load_round_trip() {
    let (_dir, mut store) = store();
    let note = note_in(&mut store, "work", "First note", "hello **world**");

    let loaded = store.load(note.id).unwrap().expect("note should exist");
    assert_eq!(loaded.title, "First note");
    assert_eq!(loaded.body, "hello **world**");
    assert_eq!(loaded.notebook.as_str(), "work");
}

#[test]
fn atomic_write_leaves_no_temp_files() {
    let (dir, mut store) = store();
    let mut note = note_in(&mut store, "work", "Titled", "one");
    for i in 0..5 {
        note.body = format!("pass {i}");
        store.save(&note).unwrap();
    }

    let leftovers: Vec<_> = std::fs::read_dir(dir.path().join("notes"))
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|name| name.ends_with(".tmp"))
        .collect();
    assert!(leftovers.is_empty(), "temp files left: {leftovers:?}");

    let loaded = store.load(note.id).unwrap().unwrap();
    assert_eq!(loaded.body, "pass 4");
}

#[test]
fn rename_moves_file_and_keeps_single_copy() {
    let (dir, mut store) = store();
    let mut note = note_in(&mut store, "work", "Old title", "body");
    note.title = "Brand new title".to_string();
    store.save(&note).unwrap();

    let files: Vec<_> = std::fs::read_dir(dir.path().join("notes"))
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect();
    assert_eq!(files.len(), 1, "expected one file, got {files:?}");
    assert!(files[0].starts_with("brand-new-title"));
}

#[test]
fn delete_moves_to_trash_and_hides_from_list() {
    let (_dir, mut store) = store();
    let note = note_in(&mut store, "work", "Trash me", "bye");

    store.trash(note.id).unwrap();

    let live = store.summaries(&NoteFilter::default()).unwrap();
    assert!(live.is_empty(), "trashed note should not appear");

    let trashed = store.summaries(&NoteFilter::trash_only()).unwrap();
    assert_eq!(trashed.len(), 1);
    assert_eq!(trashed[0].id, note.id);

    store.restore(note.id).unwrap();
    let restored = store.summaries(&NoteFilter::default()).unwrap();
    assert_eq!(restored.len(), 1);
}

#[test]
fn counts_reflect_status_changes() {
    let (_dir, mut store) = store();
    let active = note_in(&mut store, "work", "A", "");
    let mut completed = note_in(&mut store, "work", "B", "");
    completed.status = NoteStatus::Completed;
    store.save(&completed).unwrap();

    let counts = store.counts().unwrap();
    assert_eq!(counts.total, 2);
    assert_eq!(counts.active, 1);
    assert_eq!(counts.completed, 1);
    assert_eq!(counts.of(NoteStatus::Active), 1);

    store.trash(active.id).unwrap();
    let counts = store.counts().unwrap();
    assert_eq!(counts.total, 1);
    assert_eq!(counts.trashed, 1);
}

#[test]
fn search_matches_body_not_only_title() {
    let (_dir, mut store) = store();
    note_in(
        &mut store,
        "work",
        "Unrelated title",
        "the needle lives in the body",
    );
    note_in(&mut store, "work", "Another", "nothing here");

    let hits = store
        .summaries(&NoteFilter {
            query: "needle".to_string(),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].title, "Unrelated title");
}

#[test]
fn search_matches_tags_and_is_case_insensitive() {
    let (_dir, mut store) = store();
    let mut note = note_in(&mut store, "work", "Tagged", "body");
    note.tags = vec!["Research".to_string()];
    store.save(&note).unwrap();

    let hits = store
        .summaries(&NoteFilter {
            query: "research".to_string(),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(hits.len(), 1);
}

#[test]
fn filter_by_tag_notebook_and_status() {
    let (_dir, mut store) = store();
    let mut work = note_in(&mut store, "work", "Work note", "");
    work.tags = vec!["bug".to_string()];
    store.save(&work).unwrap();
    note_in(&mut store, "projects", "Project note", "");

    let by_notebook = store
        .summaries(&NoteFilter {
            notebook: Some(NotebookId::new("work")),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(by_notebook.len(), 1);

    let by_tag = store
        .summaries(&NoteFilter {
            tag: Some("bug".to_string()),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(by_tag.len(), 1);
    assert_eq!(by_tag[0].title, "Work note");

    let by_status = store
        .summaries(&NoteFilter {
            status: Some(NoteStatus::Completed),
            ..Default::default()
        })
        .unwrap();
    assert!(by_status.is_empty());
}

#[test]
fn index_rebuilds_after_database_is_deleted() {
    let (dir, mut store) = store();
    let mut note = note_in(&mut store, "work", "Persistent", "findme in body");
    note.tags = vec!["keep".to_string()];
    store.save(&note).unwrap();

    let db = dir.path().join("index.sqlite");
    std::fs::remove_file(&db).ok();
    for suffix in ["-wal", "-shm"] {
        std::fs::remove_file(dir.path().join(format!("index.sqlite{suffix}"))).ok();
    }
    drop(store);

    let store = NoteStore::open_at(dir.path()).unwrap();
    let all = store.summaries(&NoteFilter::default()).unwrap();
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].title, "Persistent");
    assert_eq!(all[0].tags, vec!["keep".to_string()]);
    assert_eq!(all[0].progress.total, 0);

    let hits = store
        .summaries(&NoteFilter {
            query: "findme".to_string(),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(hits.len(), 1, "FTS should be rebuilt from files");
}

#[test]
fn duplicate_titles_do_not_overwrite_each_other() {
    let (dir, mut store) = store();
    note_in(&mut store, "work", "Same name", "first");
    note_in(&mut store, "work", "Same name", "second");

    let files = std::fs::read_dir(dir.path().join("notes")).unwrap().count();
    assert_eq!(files, 2, "each note must get its own file");

    let all = store.summaries(&NoteFilter::default()).unwrap();
    assert_eq!(all.len(), 2);
}

#[test]
fn excerpt_and_progress_are_indexed_for_the_list() {
    let (_dir, mut store) = store();
    note_in(
        &mut store,
        "work",
        "Tracker",
        "## Tasks\n\n- [x] one\n- [ ] two\n- [ ] three",
    );

    let rows = store.summaries(&NoteFilter::default()).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].progress.done, 1);
    assert_eq!(rows[0].progress.total, 3);
    assert!(rows[0].excerpt.contains("one"));
}

#[test]
fn external_file_edit_is_picked_up_on_reopen() {
    let (dir, mut store) = store();
    let note = note_in(&mut store, "work", "External", "original");
    let path = dir
        .path()
        .join("notes")
        .read_dir()
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();

    // Simulate another editor rewriting the file with a new body.
    let mut updated = note.clone();
    updated.body = "edited outside the app".to_string();
    std::fs::write(&path, note_core::markdown::render_note(&updated)).unwrap();
    drop(store);

    let store = NoteStore::open_at(dir.path()).unwrap();
    let loaded = store.load(note.id).unwrap().unwrap();
    assert_eq!(loaded.body, "edited outside the app");
    let hits = store
        .summaries(&NoteFilter {
            query: "outside".to_string(),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(hits.len(), 1);
}

#[test]
fn notebooks_are_seeded_and_extensible() {
    let (_dir, mut store) = store();
    let seeded = store.notebooks().unwrap();
    assert_eq!(seeded.len(), 3);
    assert_eq!(seeded[0].id.as_str(), "inbox");

    store
        .add_notebook(&note_core::Notebook::new("journal", "Journal"))
        .unwrap();
    let after = store.notebooks().unwrap();
    assert_eq!(after.len(), 4);
    assert!(after.iter().any(|n| n.name == "Journal"));
}

#[test]
fn rename_notebook_keeps_its_notes() {
    let (_dir, mut store) = store();
    note_in(&mut store, "work", "Hidden task", "x");

    store
        .rename_notebook(&NotebookId::new("work"), "Job")
        .unwrap();

    // The display name changed, but the id (and the note's reference) did not.
    let notebooks = store.notebooks().unwrap();
    let work = notebooks.iter().find(|n| n.id.as_str() == "work").unwrap();
    assert_eq!(work.name, "Job");

    let notes = store
        .summaries(&NoteFilter {
            notebook: Some(NotebookId::new("work")),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(notes.len(), 1);
}

#[test]
fn rename_notebook_rejects_an_empty_name() {
    let (_dir, mut store) = store();
    assert!(
        store
            .rename_notebook(&NotebookId::new("work"), "   ")
            .is_err()
    );
}

#[test]
fn delete_notebook_moves_notes_to_another() {
    let (_dir, mut store) = store();
    note_in(&mut store, "projects", "Plan", "body");

    store
        .delete_notebook(&NotebookId::new("projects"), &NotebookId::new("inbox"))
        .unwrap();

    // The notebook is gone and its note now lives in Inbox, on disk too.
    assert!(
        !store
            .notebooks()
            .unwrap()
            .iter()
            .any(|n| n.id.as_str() == "projects")
    );
    let inbox_notes = store
        .summaries(&NoteFilter {
            notebook: Some(NotebookId::new("inbox")),
            ..Default::default()
        })
        .unwrap();
    assert!(inbox_notes.iter().any(|n| n.title == "Plan"));

    // A fresh open (which rebuilds the index from files) still sees the move.
    let reopened = NoteStore::open_at(store.paths().root.clone()).unwrap();
    let inbox_notes = reopened
        .summaries(&NoteFilter {
            notebook: Some(NotebookId::new("inbox")),
            ..Default::default()
        })
        .unwrap();
    assert!(inbox_notes.iter().any(|n| n.title == "Plan"));
}

#[test]
fn delete_notebook_refuses_the_inbox() {
    let (_dir, mut store) = store();
    assert!(
        store
            .delete_notebook(&NotebookId::new("inbox"), &NotebookId::new("work"))
            .is_err()
    );
}

#[test]
fn status_counts_sum_to_total() {
    let (_dir, mut store) = store();
    let specs = [
        ("a", NoteStatus::Active),
        ("b", NoteStatus::Active),
        ("c", NoteStatus::Active),
        ("d", NoteStatus::Completed),
        ("e", NoteStatus::OnHold),
        ("f", NoteStatus::Dropped),
    ];
    for (title, status) in specs {
        let mut note = note_in(&mut store, "work", title, "");
        note.status = status;
        store.save(&note).unwrap();
    }

    let c = store.counts().unwrap();
    assert_eq!(c.total, 6);
    assert_eq!(
        c.active + c.on_hold + c.completed + c.dropped,
        c.total,
        "per-status buckets must add up to the total"
    );
    assert_eq!(c.active, 3);
}

#[test]
fn trashed_note_still_loads_its_body() {
    let (_dir, mut store) = store();
    let note = note_in(
        &mut store,
        "work",
        "Trashed body",
        "content that must survive",
    );
    store.trash(note.id).unwrap();

    // The Trash view lists it, so opening it must not give an empty editor.
    let loaded = store
        .load(note.id)
        .unwrap()
        .expect("trashed note should still load");
    assert_eq!(loaded.body, "content that must survive");
    assert!(store.is_trashed(note.id).unwrap());
}

#[test]
fn search_finds_a_word_deep_inside_a_long_body() {
    let (_dir, mut store) = store();
    // Push the interesting word far past the 140-char excerpt window.
    let filler = "lorem ipsum ".repeat(40);
    let body = format!("{filler}zagreb");
    note_in(&mut store, "work", "Long note", &body);

    let hits = store
        .summaries(&NoteFilter {
            query: "zagreb".to_string(),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(hits.len(), 1, "the LIKE fallback must scan the whole body");
}

#[test]
fn schema_bump_rebuilds_an_old_index() {
    let (dir, mut store) = store();
    let note = note_in(&mut store, "work", "Survives upgrade", "findme");
    drop(store);

    // Simulate an index written by an older schema version.
    {
        let conn = rusqlite::Connection::open(dir.path().join("index.sqlite")).unwrap();
        conn.execute_batch(
            "INSERT INTO meta(key, value) VALUES ('schema_version','1')
             ON CONFLICT(key) DO UPDATE SET value='1';",
        )
        .unwrap();
    }

    let store = NoteStore::open_at(dir.path()).unwrap();
    let all = store.summaries(&NoteFilter::default()).unwrap();
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].title, "Survives upgrade");

    let hits = store
        .summaries(&NoteFilter {
            query: "findme".to_string(),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(hits.len(), 1, "the rebuilt index must be searchable");
    assert_eq!(store.load(note.id).unwrap().unwrap().body, "findme");
}

#[test]
fn templates_are_notes_carrying_the_template_tag() {
    let (_dir, mut store) = store();
    let mut template = note_in(&mut store, "work", "Weekly review template", "## Headings");
    template.tags = vec![note_core::model::TEMPLATE_TAG.to_string()];
    store.save(&template).unwrap();
    note_in(&mut store, "work", "Ordinary note", "body");

    let templates = store
        .summaries(&NoteFilter {
            templates_only: true,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(templates.len(), 1);
    assert_eq!(templates[0].title, "Weekly review template");

    // The ordinary list still shows both.
    assert_eq!(store.summaries(&NoteFilter::default()).unwrap().len(), 2);
}

#[test]
fn limit_and_offset_page_through_results() {
    let (_dir, mut store) = store();
    for index in 0..5 {
        note_in(&mut store, "work", &format!("Note {index}"), "");
    }

    let page = |limit: Option<usize>, offset: usize| {
        store
            .summaries(&NoteFilter {
                limit,
                offset,
                ..Default::default()
            })
            .unwrap()
    };

    // No limit keeps the whole list, as every desktop view expects.
    assert_eq!(page(None, 0).len(), 5);
    assert_eq!(page(Some(2), 0).len(), 2);
    assert_eq!(page(Some(2), 4).len(), 1);
    assert_eq!(page(Some(10), 0).len(), 5);

    // An offset alone must not drop rows: SQLite rejects `OFFSET` without
    // `LIMIT`, so the filter ignores it instead.
    assert_eq!(page(None, 3).len(), 5);

    // Paging must be stable: consecutive windows never overlap.
    let first = page(Some(2), 0);
    let second = page(Some(2), 2);
    assert!(first.iter().all(|a| second.iter().all(|b| a.id != b.id)));
}
