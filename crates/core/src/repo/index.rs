//! SQLite index over note files.
//!
//! The index is *derived*: every row can be rebuilt from the markdown files.
//! It exists so the sidebar counts, note list ordering, and full-text search
//! stay fast without re-parsing thousands of files on every keystroke.

use std::path::{Path, PathBuf};

use rusqlite::{Connection, OptionalExtension, params};
use shared::{Error, Result, Timestamp};

use crate::model::{
    Note, NoteFilter, NoteId, NoteStatus, NoteSummary, Notebook, NotebookId, StatusCounts,
    TaskProgress,
};

/// Bumped when the `notes` table shape changes. The index is derived, so a
/// mismatch is resolved by rebuilding from the markdown files.
const SCHEMA_VERSION: i64 = 2;

/// A queryable mirror of the notes on disk.
pub struct Index {
    conn: Connection,
}

impl Index {
    /// Opens (or creates) the database and applies migrations.
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|source| Error::Io {
                path: parent.to_path_buf(),
                source,
            })?;
        }
        let conn = Connection::open(path).map_err(db_err)?;
        Self::init(conn)
    }

    /// An in-memory index, used by tests.
    pub fn in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory().map_err(db_err)?)
    }

    fn init(conn: Connection) -> Result<Self> {
        // The index is derived data, so a schema change is handled by dropping
        // and rebuilding rather than by an in-place migration.
        conn.execute_batch(
            r#"
            PRAGMA journal_mode = WAL;
            PRAGMA foreign_keys = ON;

            CREATE TABLE IF NOT EXISTS meta (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );
            "#,
        )
        .map_err(db_err)?;

        let stored: Option<String> = conn
            .query_row(
                "SELECT value FROM meta WHERE key = 'schema_version'",
                [],
                |row| row.get(0),
            )
            .optional()
            .map_err(db_err)?;

        if stored.as_deref() != Some(SCHEMA_VERSION.to_string().as_str()) {
            conn.execute_batch(
                "DROP TABLE IF EXISTS notes;
                 DROP TABLE IF EXISTS note_tags;
                 DROP TABLE IF EXISTS notes_fts;",
            )
            .map_err(db_err)?;
        }

        conn.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS notebooks (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                position INTEGER NOT NULL DEFAULT 0
            );

            CREATE TABLE IF NOT EXISTS notes (
                id TEXT PRIMARY KEY,
                path TEXT NOT NULL,
                title TEXT NOT NULL,
                status TEXT NOT NULL,
                notebook TEXT NOT NULL,
                updated INTEGER NOT NULL,
                created INTEGER NOT NULL,
                excerpt TEXT NOT NULL,
                body TEXT NOT NULL DEFAULT '',
                done INTEGER NOT NULL DEFAULT 0,
                total INTEGER NOT NULL DEFAULT 0,
                trashed INTEGER NOT NULL DEFAULT 0
            );

            CREATE TABLE IF NOT EXISTS note_tags (
                note_id TEXT NOT NULL REFERENCES notes(id) ON DELETE CASCADE,
                tag TEXT NOT NULL,
                PRIMARY KEY (note_id, tag)
            );
            CREATE INDEX IF NOT EXISTS note_tags_tag ON note_tags(tag);

            CREATE VIRTUAL TABLE IF NOT EXISTS notes_fts USING fts5(
                note_id UNINDEXED,
                title,
                body
            );
            "#,
        )
        .map_err(db_err)?;

        let index = Self { conn };
        index.set_meta("schema_version", &SCHEMA_VERSION.to_string())?;
        Ok(index)
    }

    fn set_meta(&self, key: &str, value: &str) -> Result<()> {
        self.conn
            .execute(
                "INSERT INTO meta(key, value) VALUES (?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![key, value],
            )
            .map_err(db_err)?;
        Ok(())
    }

    fn meta(&self, key: &str) -> Result<Option<String>> {
        self.conn
            .query_row(
                "SELECT value FROM meta WHERE key = ?1",
                params![key],
                |row| row.get::<_, String>(0),
            )
            .optional()
            .map_err(db_err)
    }

    /// True when the stored schema version differs from the code.
    pub fn needs_rebuild(&self) -> Result<bool> {
        Ok(self
            .meta("schema_version")?
            .is_none_or(|v| v != SCHEMA_VERSION.to_string()))
    }

    /// Replaces the entire contents from a full scan of the note files.
    pub fn rebuild(
        &mut self,
        notes: &[(Note, PathBuf)],
        trashed: &[(Note, PathBuf)],
    ) -> Result<()> {
        let tx = self.conn.transaction().map_err(db_err)?;
        tx.execute("DELETE FROM notes", []).map_err(db_err)?;
        tx.execute("DELETE FROM note_tags", []).map_err(db_err)?;
        tx.execute("DELETE FROM notes_fts", []).map_err(db_err)?;
        tx.commit().map_err(db_err)?;

        for (note, path) in notes {
            self.upsert(note, path, false)?;
        }
        for (note, path) in trashed {
            self.upsert(note, path, true)?;
        }
        self.set_meta("schema_version", &SCHEMA_VERSION.to_string())?;
        Ok(())
    }

    /// Inserts or replaces one note row plus its tags and search text.
    pub fn upsert(&self, note: &Note, path: &Path, trashed: bool) -> Result<()> {
        let progress = note.progress();
        let excerpt = crate::markdown::excerpt(&note.body, 140);
        let path = path.to_string_lossy();

        self.conn
            .execute(
                "INSERT INTO notes
                    (id, path, title, status, notebook, updated, created, excerpt, body, done, total, trashed)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)
                 ON CONFLICT(id) DO UPDATE SET
                    path = excluded.path,
                    title = excluded.title,
                    status = excluded.status,
                    notebook = excluded.notebook,
                    updated = excluded.updated,
                    created = excluded.created,
                    excerpt = excluded.excerpt,
                    body = excluded.body,
                    done = excluded.done,
                    total = excluded.total,
                    trashed = excluded.trashed",
                params![
                    note.id.to_string(),
                    path,
                    note.title,
                    note.status.as_str(),
                    note.notebook.as_str(),
                    note.updated.unix(),
                    note.created.unix(),
                    excerpt,
                    note.body,
                    progress.done as i64,
                    progress.total as i64,
                    trashed as i64,
                ],
            )
            .map_err(db_err)?;

        self.conn
            .execute(
                "DELETE FROM note_tags WHERE note_id = ?1",
                params![note.id.to_string()],
            )
            .map_err(db_err)?;
        for tag in &note.tags {
            self.conn
                .execute(
                    "INSERT OR IGNORE INTO note_tags(note_id, tag) VALUES (?1, ?2)",
                    params![note.id.to_string(), tag],
                )
                .map_err(db_err)?;
        }

        self.conn
            .execute(
                "DELETE FROM notes_fts WHERE note_id = ?1",
                params![note.id.to_string()],
            )
            .map_err(db_err)?;
        self.conn
            .execute(
                "INSERT INTO notes_fts(note_id, title, body) VALUES (?1, ?2, ?3)",
                params![note.id.to_string(), note.title, note.body],
            )
            .map_err(db_err)?;

        Ok(())
    }

    /// Removes a note and its search text.
    pub fn remove(&self, id: NoteId) -> Result<()> {
        let id = id.to_string();
        self.conn
            .execute("DELETE FROM notes WHERE id = ?1", params![id])
            .map_err(db_err)?;
        self.conn
            .execute("DELETE FROM notes_fts WHERE note_id = ?1", params![id])
            .map_err(db_err)?;
        self.conn
            .execute("DELETE FROM note_tags WHERE note_id = ?1", params![id])
            .map_err(db_err)?;
        Ok(())
    }

    /// Notes matching a filter, newest first.
    ///
    /// Free-text queries go through FTS5 when the query has usable tokens, and
    /// fall back to matching against the stored row otherwise.
    pub fn query(&self, filter: &NoteFilter) -> Result<Vec<NoteSummary>> {
        let mut sql = String::from(
            "SELECT id, title, status, notebook, updated, excerpt, done, total, trashed,
                    COALESCE((SELECT group_concat(tag, char(31)) FROM note_tags WHERE note_id = notes.id), '')
             FROM notes WHERE trashed = ?1",
        );
        let mut args: Vec<Box<dyn rusqlite::ToSql>> = vec![Box::new(filter.trash as i64)];

        if let Some(notebook) = &filter.notebook {
            sql.push_str(" AND notebook = ?");
            args.push(Box::new(notebook.0.clone()));
        }
        if let Some(status) = filter.status {
            sql.push_str(" AND status = ?");
            args.push(Box::new(status.as_str().to_string()));
        }
        if let Some(tag) = &filter.tag {
            sql.push_str(" AND id IN (SELECT note_id FROM note_tags WHERE tag = ?)");
            args.push(Box::new(tag.clone()));
        }
        if filter.templates_only {
            sql.push_str(" AND id IN (SELECT note_id FROM note_tags WHERE lower(tag) = ?)");
            args.push(Box::new(crate::model::TEMPLATE_TAG.to_string()));
        }
        if let Some(tokens) = fts_query(&filter.query) {
            sql.push_str(" AND id IN (SELECT note_id FROM notes_fts WHERE notes_fts MATCH ?)");
            args.push(Box::new(tokens));
        }
        sql.push_str(" ORDER BY updated DESC");
        push_page(&mut sql, filter);

        let mut stmt = self.conn.prepare(&sql).map_err(db_err)?;
        let params: Vec<&dyn rusqlite::ToSql> = args.iter().map(|b| b.as_ref()).collect();
        let rows = stmt
            .query_map(params.as_slice(), row_to_summary)
            .map_err(db_err)?;

        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(db_err)?);
        }

        // FTS5 covers title and body but not tag names; when a query is
        // present and the FTS path yielded nothing, try tags too.
        if out.is_empty() && !filter.query.trim().is_empty() {
            return self.query_by_like(filter);
        }
        Ok(out)
    }

    /// Case-insensitive LIKE fallback used when FTS finds nothing.
    /// It scans the whole stored body, not just the short excerpt, so a word in
    /// the middle of a long note is still found (e.g. when the FTS prefix match
    /// misses a substring).
    fn query_by_like(&self, filter: &NoteFilter) -> Result<Vec<NoteSummary>> {
        let needle = format!("%{}%", filter.query.trim().to_lowercase());
        let mut sql = String::from(
            "SELECT id, title, status, notebook, updated, excerpt, done, total, trashed,
                    COALESCE((SELECT group_concat(tag, char(31)) FROM note_tags WHERE note_id = notes.id), '')
             FROM notes
             WHERE trashed = ?1
               AND (lower(title) LIKE ?2
                    OR lower(body) LIKE ?2
                    OR id IN (SELECT note_id FROM note_tags WHERE lower(tag) LIKE ?2))",
        );
        let mut args: Vec<Box<dyn rusqlite::ToSql>> =
            vec![Box::new(filter.trash as i64), Box::new(needle)];

        if let Some(notebook) = &filter.notebook {
            sql.push_str(" AND notebook = ?");
            args.push(Box::new(notebook.0.clone()));
        }
        if let Some(status) = filter.status {
            sql.push_str(" AND status = ?");
            args.push(Box::new(status.as_str().to_string()));
        }
        if let Some(tag) = &filter.tag {
            sql.push_str(" AND id IN (SELECT note_id FROM note_tags WHERE tag = ?)");
            args.push(Box::new(tag.clone()));
        }
        if filter.templates_only {
            sql.push_str(" AND id IN (SELECT note_id FROM note_tags WHERE lower(tag) = ?)");
            args.push(Box::new(crate::model::TEMPLATE_TAG.to_string()));
        }
        sql.push_str(" ORDER BY updated DESC");
        push_page(&mut sql, filter);

        let mut stmt = self.conn.prepare(&sql).map_err(db_err)?;
        let params: Vec<&dyn rusqlite::ToSql> = args.iter().map(|b| b.as_ref()).collect();
        let rows = stmt
            .query_map(params.as_slice(), row_to_summary)
            .map_err(db_err)?;

        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(db_err)?);
        }
        Ok(out)
    }

    /// Per-status counts for the sidebar badges.
    pub fn counts(&self) -> Result<StatusCounts> {
        let mut counts = StatusCounts::default();
        let mut stmt = self
            .conn
            .prepare("SELECT status, trashed, COUNT(*) FROM notes GROUP BY status, trashed")
            .map_err(db_err)?;
        let rows = stmt
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, i64>(2)?,
                ))
            })
            .map_err(db_err)?;

        for row in rows {
            let (status, trashed, count) = row.map_err(db_err)?;
            let trashed = trashed != 0;
            if trashed {
                counts.trashed += count as usize;
                continue;
            }
            counts.total += count as usize;
            match NoteStatus::from_str_opt(&status) {
                Some(NoteStatus::Active) => counts.active += count as usize,
                Some(NoteStatus::OnHold) => counts.on_hold += count as usize,
                Some(NoteStatus::Completed) => counts.completed += count as usize,
                Some(NoteStatus::Dropped) => counts.dropped += count as usize,
                None => {}
            }
        }
        Ok(counts)
    }

    /// Every tag with how many live notes use it, most used first.
    pub fn tags_with_counts(&self) -> Result<Vec<(String, usize)>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT t.tag, COUNT(*) FROM note_tags t
                 JOIN notes n ON n.id = t.note_id
                 WHERE n.trashed = 0
                 GROUP BY t.tag
                 ORDER BY COUNT(*) DESC, t.tag ASC",
            )
            .map_err(db_err)?;
        let rows = stmt
            .query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)? as usize))
            })
            .map_err(db_err)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(db_err)?);
        }
        Ok(out)
    }

    /// How many live notes each notebook holds, for the sidebar counts.
    ///
    /// Counted in the index rather than by listing notes per notebook: the
    /// sidebar needs a number beside every notebook, and asking for each
    /// notebook's list just to call `.len()` would read every row.
    pub fn notebook_counts(&self) -> Result<Vec<(NotebookId, usize)>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT notebook, COUNT(*) FROM notes
                 WHERE trashed = 0
                 GROUP BY notebook",
            )
            .map_err(db_err)?;
        let rows = stmt
            .query_map([], |row| {
                Ok((
                    NotebookId(row.get::<_, String>(0)?),
                    row.get::<_, i64>(1)? as usize,
                ))
            })
            .map_err(db_err)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(db_err)?);
        }
        Ok(out)
    }

    /// Returns the stored file path for a note, used to target updates.
    pub fn path_of(&self, id: NoteId) -> Result<Option<PathBuf>> {
        let path = self
            .conn
            .query_row(
                "SELECT path FROM notes WHERE id = ?1",
                params![id.to_string()],
                |row| row.get::<_, String>(0),
            )
            .optional()
            .map_err(db_err)?;
        Ok(path.map(PathBuf::from))
    }

    /// Seeds the notebook table when it is empty.
    pub fn seed_notebooks(&self, notebooks: &[Notebook]) -> Result<()> {
        let existing: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM notebooks", [], |row| row.get(0))
            .map_err(db_err)?;
        if existing > 0 {
            return Ok(());
        }
        for (position, notebook) in notebooks.iter().enumerate() {
            self.conn
                .execute(
                    "INSERT OR IGNORE INTO notebooks(id, name, position) VALUES (?1, ?2, ?3)",
                    params![notebook.id.as_str(), notebook.name, position as i64],
                )
                .map_err(db_err)?;
        }
        Ok(())
    }

    pub fn notebooks(&self) -> Result<Vec<Notebook>> {
        let mut stmt = self
            .conn
            .prepare("SELECT id, name FROM notebooks ORDER BY position ASC, name ASC")
            .map_err(db_err)?;
        let rows = stmt
            .query_map([], |row| {
                Ok(Notebook {
                    id: NotebookId(row.get::<_, String>(0)?),
                    name: row.get::<_, String>(1)?,
                })
            })
            .map_err(db_err)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(db_err)?);
        }
        Ok(out)
    }

    pub fn add_notebook(&self, notebook: &Notebook) -> Result<()> {
        let position: i64 = self
            .conn
            .query_row(
                "SELECT COALESCE(MAX(position), -1) + 1 FROM notebooks",
                [],
                |row| row.get(0),
            )
            .map_err(db_err)?;
        self.conn
            .execute(
                "INSERT INTO notebooks(id, name, position) VALUES (?1, ?2, ?3)",
                params![notebook.id.as_str(), notebook.name, position],
            )
            .map_err(db_err)?;
        Ok(())
    }

    /// Renames a notebook. The id (slug) stays fixed, so notes that reference
    /// it by `notebook:` need no rewriting.
    pub fn rename_notebook(&self, id: &NotebookId, name: &str) -> Result<()> {
        self.conn
            .execute(
                "UPDATE notebooks SET name = ?2 WHERE id = ?1",
                params![id.as_str(), name],
            )
            .map_err(db_err)?;
        Ok(())
    }

    /// Removes a notebook row. Callers reassign its notes first.
    pub fn remove_notebook(&self, id: &NotebookId) -> Result<()> {
        self.conn
            .execute("DELETE FROM notebooks WHERE id = ?1", params![id.as_str()])
            .map_err(db_err)?;
        Ok(())
    }
}

fn db_err(err: rusqlite::Error) -> Error {
    Error::Storage(err.to_string())
}

/// Appends `LIMIT`/`OFFSET` for a filter that asks for a page.
///
/// The values are literals rather than bound parameters: both are plain
/// `usize`s built by the caller, never user text, so there is nothing to
/// escape and the statement needs no extra argument plumbing.
fn push_page(sql: &mut String, filter: &NoteFilter) {
    // An offset without a limit is not a page; it is ignored rather than
    // emitting a bare `OFFSET`, which SQLite rejects without `LIMIT`.
    if let Some(limit) = filter.limit {
        sql.push_str(&format!(" LIMIT {limit}"));
        if filter.offset > 0 {
            sql.push_str(&format!(" OFFSET {}", filter.offset));
        }
    }
}

/// Turns free text into an FTS5 query: each word becomes a quoted prefix term.
///
/// Returns `None` when nothing searchable is left, so callers skip the clause
/// instead of matching everything with an empty query.
fn fts_query(input: &str) -> Option<String> {
    let tokens: Vec<String> = input
        .split_whitespace()
        .map(|word| {
            word.replace(['"', '\'', '*', '(', ')', ':', '^', '-'], "")
                .to_lowercase()
        })
        .filter(|word| !word.is_empty())
        .map(|word| format!("\"{word}\"*"))
        .collect();

    if tokens.is_empty() {
        None
    } else {
        Some(tokens.join(" "))
    }
}

fn row_to_summary(row: &rusqlite::Row<'_>) -> rusqlite::Result<NoteSummary> {
    let tags: String = row.get(9)?;
    let updated: i64 = row.get(4)?;
    Ok(NoteSummary {
        id: row
            .get::<_, String>(0)?
            .parse()
            .map_err(|_| rusqlite::Error::InvalidQuery)?,
        title: row.get(1)?,
        status: NoteStatus::from_str_opt(&row.get::<_, String>(2)?).unwrap_or_default(),
        notebook: NotebookId(row.get(3)?),
        updated: Timestamp::from_unix(updated).unwrap_or_default(),
        excerpt: row.get(5)?,
        progress: TaskProgress {
            done: row.get::<_, i64>(6)? as usize,
            total: row.get::<_, i64>(7)? as usize,
        },
        trashed: row.get::<_, i64>(8)? != 0,
        tags: tags
            .split('\u{1f}')
            .filter(|t| !t.is_empty())
            .map(|t| t.to_string())
            .collect(),
    })
}
