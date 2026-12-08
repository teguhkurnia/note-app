//! Markdown file format: YAML frontmatter plus a body.
//!
//! A note file looks like:
//!
//! ```text
//! ---
//! id: 0f8f...
//! title: Create a habit tracker
//! status: active
//! notebook: work
//! tags: [work, bug]
//! created: 2026-12-07T04:00:00+00:00
//! updated: 2026-12-07T05:00:00+00:00
//! ---
//!
//! ## Concept
//! ...
//! ```
//!
//! This module owns every rule about that shape so the filesystem layer only
//! moves bytes and the UI only renders strings.

use serde::{Deserialize, Serialize};
use shared::Timestamp;

use crate::model::{Note, NoteId, NoteStatus, NotebookId, TaskProgress};

const DELIMITER: &str = "---";

/// The YAML block, with defaults so a hand-written file can omit most fields.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Frontmatter {
    id: Option<NoteId>,
    title: Option<String>,
    #[serde(default)]
    status: NoteStatus,
    notebook: Option<NotebookId>,
    #[serde(default)]
    tags: Vec<String>,
    created: Option<Timestamp>,
    updated: Option<Timestamp>,
}

/// Splits an optional leading `---` block from the markdown body.
///
/// A closing delimiter is only accepted at the start of a line, so a `---` used
/// as a horizontal rule or inside a fenced code block does not terminate the
/// frontmatter early. Returns `None` when the file has no frontmatter.
pub fn split_frontmatter(raw: &str) -> (Option<&str>, &str) {
    let raw = raw.strip_prefix('\u{feff}').unwrap_or(raw);
    let mut lines = raw.split_inclusive('\n');

    let Some(first) = lines.next() else {
        return (None, raw);
    };
    if first.trim_end() != DELIMITER {
        return (None, raw);
    }

    let block_start = first.len();
    let mut offset = block_start;

    for line in lines {
        let trimmed = line.trim_end();
        if trimmed == DELIMITER || trimmed == "---\r" {
            let yaml = &raw[block_start..offset];
            let body = &raw[offset + line.len()..];
            return (Some(yaml), body);
        }
        offset += line.len();
    }

    // No closing delimiter: treat the whole file as body rather than losing text.
    (None, raw)
}

/// Extracts a title from the first ATX heading or the first non-empty line.
fn title_from_body(body: &str) -> Option<String> {
    for line in body.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let heading = trimmed.trim_start_matches('#');
        if heading.len() != trimmed.len() {
            let text = heading.trim();
            if !text.is_empty() {
                return Some(text.to_string());
            }
        }
        return Some(strip_inline_markup(trimmed));
    }
    None
}

/// Removes the most common inline markers so text reads as plain prose.
///
/// Paired emphasis delimiters are dropped wherever they occur; single
/// underscores are kept because they appear in ordinary words like `on_hold`.
fn strip_inline_markup(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();

    while let Some(ch) = chars.next() {
        match ch {
            '`' | '~' => {
                // Collapse runs of fence/emphasis characters.
                while chars.peek() == Some(&ch) {
                    chars.next();
                }
            }
            '*' | '_' => {
                if chars.peek() == Some(&ch) {
                    chars.next();
                } else {
                    // A lone `*` is emphasis; a lone `_` is usually intra-word.
                    if ch == '_' {
                        out.push('_');
                    }
                }
            }
            _ => out.push(ch),
        }
    }

    out.trim().to_string()
}

/// Parses a note from its on-disk text.
///
/// `fallback_name` (the file stem) is used to derive a stable id when the file
/// has no frontmatter id, so externally created notes keep their identity.
pub fn parse_note(raw: &str, fallback_name: &str) -> Note {
    let (yaml, body) = split_frontmatter(raw);
    let front = yaml
        .and_then(|yaml| serde_yaml_ng::from_str::<Frontmatter>(yaml).ok())
        .unwrap_or(Frontmatter {
            id: None,
            title: None,
            status: NoteStatus::default(),
            notebook: None,
            tags: Vec::new(),
            created: None,
            updated: None,
        });

    // The file ends with a newline for POSIX friendliness; the body itself is
    // stored without a trailing blank line so round-trips are exact.
    let body = body
        .trim_start_matches('\n')
        .trim_end_matches(['\n', '\r'])
        .to_string();
    let id = front
        .id
        .unwrap_or_else(|| NoteId::stable_from_name(fallback_name));
    let title = front
        .title
        .filter(|t| !t.trim().is_empty())
        .or_else(|| title_from_body(&body))
        .unwrap_or_else(|| "Untitled".to_string());
    let created = front.created.unwrap_or_default();
    let updated = front.updated.unwrap_or(created);

    Note {
        id,
        title,
        body,
        status: front.status,
        notebook: front.notebook.unwrap_or_default(),
        tags: front
            .tags
            .into_iter()
            .map(|tag| tag.trim().to_string())
            .filter(|tag| !tag.is_empty())
            .collect(),
        created,
        updated,
    }
}

/// Serializes a note into the canonical file text.
///
/// Field order is fixed so rewriting a note produces a stable diff, and a
/// trailing newline keeps the file POSIX-friendly.
pub fn render_note(note: &Note) -> String {
    let front = Frontmatter {
        id: Some(note.id),
        title: Some(note.title.clone()),
        status: note.status,
        notebook: Some(note.notebook.clone()),
        tags: note.tags.clone(),
        created: Some(note.created),
        updated: Some(note.updated),
    };

    let yaml = serde_yaml_ng::to_string(&front).unwrap_or_default();
    let yaml = yaml.trim_end();

    let mut out = String::with_capacity(yaml.len() + note.body.len() + 16);
    out.push_str(DELIMITER);
    out.push('\n');
    out.push_str(yaml);
    out.push('\n');
    out.push_str(DELIMITER);
    out.push('\n');

    if !note.body.is_empty() {
        out.push('\n');
        out.push_str(note.body.trim_end());
        out.push('\n');
    }
    out
}

/// Whether the line containing `offset` is inside a fenced code block, or is a
/// fence line itself. Used to keep table detection out of code samples.
fn in_fence(body: &str, offset: usize) -> bool {
    let offset = offset.min(body.len());
    let line_start = body[..offset].rfind('\n').map_or(0, |i| i + 1);
    let line_end = body[offset..].find('\n').map_or(body.len(), |i| offset + i);

    let mut open: Option<String> = None;
    for earlier in body[..line_start].split('\n') {
        if let Some(next) = fence_toggles(earlier, open.as_deref()) {
            open = next;
        }
    }
    open.is_some() || fence_toggles(&body[line_start..line_end], None).is_some()
}

fn fence_toggles(line: &str, current: Option<&str>) -> Option<Option<String>> {
    let trimmed = line.trim_start();
    let fence = trimmed.chars().next().filter(|c| *c == '`' || *c == '~')?;
    let run = trimmed.chars().take_while(|c| *c == fence).count();
    if run < 3 {
        return None;
    }
    match current {
        None => Some(Some(fence.to_string())),
        Some(open) if fence.to_string() == *open => Some(None),
        Some(_) => None,
    }
}

/// Counts task-list checkboxes in a body, ignoring fenced code blocks.
///
/// Recognizes `- [ ]`, `* [x]`, `+ [X]`, indented variants, and the `[x]`
/// forms with any case and surrounding spaces inside the brackets.
pub fn task_progress(body: &str) -> TaskProgress {
    let mut progress = TaskProgress::default();
    let mut open_fence: Option<String> = None;

    for line in body.lines() {
        if let Some(next) = fence_toggles(line, open_fence.as_deref()) {
            open_fence = next;
            continue;
        }
        if open_fence.is_some() {
            continue;
        }
        if let Some(done) = task_marker(line) {
            progress.total += 1;
            if done {
                progress.done += 1;
            }
        }
    }

    progress
}

/// Locates the task checkbox on one line.
///
/// Returns the byte range of the `[ ]`/`[x]` marker relative to `line`, plus
/// its checked state. The range is what a click in the editor rewrites, so it
/// must point at the brackets only, never at the bullet or the text.
fn task_marker_span(line: &str) -> Option<(std::ops::Range<usize>, bool)> {
    let indent = line.len() - line.trim_start().len();
    let trimmed = &line[indent..];
    let rest = trimmed
        .strip_prefix("- ")
        .or_else(|| trimmed.strip_prefix("* "))
        .or_else(|| trimmed.strip_prefix("+ "))?;

    // Distance from `line` start to the `[`.
    let after_bullet = indent + (trimmed.len() - rest.len());
    let leading = rest.len() - rest.trim_start().len();
    let bracket = after_bullet + leading;

    let inner = line[bracket..].strip_prefix('[')?;
    let close = inner.find(']')?;
    let mark = inner[..close].trim();
    let checked = match mark {
        "" => false,
        "x" | "X" => true,
        _ => return None,
    };

    Some((bracket..bracket + close + 2, checked))
}

/// Whether a line opens a task-list item, and whether it is checked.
fn task_marker(line: &str) -> Option<bool> {
    task_marker_span(line).map(|(_, checked)| checked)
}

/// Finds the task checkbox that a byte offset sits on.
///
/// Used when the pointer is over the editor: only a click that lands on the
/// `[ ]`/`[x]` marker toggles it, so the rest of the line stays editable —
/// clicking the task text places the caret instead of re-toggling the box.
/// Returns the marker's absolute range in `body` and its current state.
pub fn task_toggle_at_offset(body: &str, offset: usize) -> Option<(std::ops::Range<usize>, bool)> {
    let offset = offset.min(body.len());

    let start = body[..offset].rfind('\n').map_or(0, |i| i + 1);
    let end = body[offset..].find('\n').map_or(body.len(), |i| offset + i);
    let line = &body[start..end];

    // Fenced code blocks are content, not tasks.
    let mut open_fence: Option<String> = None;
    for line in body[..start].split('\n') {
        if let Some(next) = fence_toggles(line, open_fence.as_deref()) {
            open_fence = next;
        }
    }
    if open_fence.is_some() {
        return None;
    }

    let (span, checked) = task_marker_span(line)?;
    // The caret offset a click produces sits on a glyph, or just after it when
    // the click lands on its right half, so include the marker's end.
    if !(span.start..=span.end).contains(&(offset - start)) {
        return None;
    }
    Some((start + span.start..start + span.end, checked))
}

/// What pressing Enter on the caret's line should do in a Markdown body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Continuation {
    /// Continue the current list item or quote: insert this text at the caret.
    /// It starts with a newline and carries the next item's prefix.
    Insert(String),
    /// The current item has no content: delete this range to end the list.
    Remove(std::ops::Range<usize>),
    /// Replace a byte range with `text`, then move the caret to `caret`.
    /// Used for structural edits such as growing a table, where the insertion
    /// point is not the caret itself.
    Edit {
        range: std::ops::Range<usize>,
        text: String,
        caret: usize,
    },
}

/// A list or quote prefix found at the start of a line.
struct LinePrefix {
    /// Bytes the source prefix occupies, excluding indentation.
    prefix_len: usize,
    /// Prefix for the next item, excluding indentation.
    next: String,
}

/// Recognizes the list/quote marker a line starts with.
fn line_prefix(rest: &str) -> Option<LinePrefix> {
    // Blockquote: a run of `>` markers, each optionally followed by a space.
    // The depth is kept so `> > ` continues as `> > `.
    if rest.starts_with('>') {
        let bytes = rest.as_bytes();
        let mut idx = 0;
        let mut depth = 0;
        while bytes.get(idx) == Some(&b'>') {
            depth += 1;
            idx += 1;
            if bytes.get(idx) == Some(&b' ') {
                idx += 1;
            }
        }
        return Some(LinePrefix {
            prefix_len: idx,
            next: "> ".repeat(depth),
        });
    }

    // Task list item: `- [ ] ` / `* [x] ` / `+ [ ] `. A new item is unchecked.
    if let Some((span, _checked)) = task_marker_span(rest) {
        let bullet = &rest[..1];
        let mut prefix_len = span.end;
        if rest[prefix_len..].starts_with(' ') {
            prefix_len += 1;
        }
        return Some(LinePrefix {
            prefix_len,
            next: format!("{bullet} [ ] "),
        });
    }

    // Plain bullet: `- ` / `* ` / `+ `.
    if let Some(bullet) = rest.chars().next().filter(|c| matches!(c, '-' | '*' | '+'))
        && rest[1..].starts_with(' ')
    {
        return Some(LinePrefix {
            prefix_len: 2,
            next: format!("{bullet} "),
        });
    }

    // Ordered list: `1. ` or `1) `, continued with the next number.
    let digits = rest.chars().take_while(|c| c.is_ascii_digit()).count();
    if digits > 0 {
        let after = &rest[digits..];
        if let Some(delim) = after.chars().next().filter(|c| *c == '.' || *c == ')')
            && after[1..].starts_with(' ')
            && let Ok(number) = rest[..digits].parse::<u64>()
        {
            return Some(LinePrefix {
                prefix_len: digits + 2,
                next: format!("{}{delim} ", number + 1),
            });
        }
    }

    None
}

/// Decides how Enter continues the line the caret sits on.
///
/// Returns `None` for ordinary prose and fenced code, so Enter keeps its
/// default behavior there. Handles task lists (`- [ ] `), bullet lists
/// (`- `, `* `, `+ `), ordered lists (`1. `, `1) `) and blockquotes (`> `):
/// it preserves indentation, increments ordered numbers, and ends the list
/// when the current item is empty.
pub fn continuation_at(body: &str, caret: usize) -> Option<Continuation> {
    let caret = caret.min(body.len());
    let line_start = body[..caret].rfind('\n').map_or(0, |i| i + 1);
    let line_end = body[caret..].find('\n').map_or(body.len(), |i| caret + i);
    let line = &body[line_start..line_end];

    // Fenced code is content, and the fence lines themselves are not items:
    // Enter there is a plain newline.
    if in_fence(body, caret) {
        return None;
    }

    // A caret inside a table adds a row instead of continuing a list.
    if let Some(edit) = table_enter(body, caret) {
        return Some(edit);
    }

    let indent = line.len() - line.trim_start().len();
    let rest = &line[indent..];
    let ctx = line_prefix(rest)?;

    // A caret inside the marker itself is not past it; let the editor act.
    let prefix_end = line_start + indent + ctx.prefix_len;
    if caret < prefix_end {
        return None;
    }

    let content = &line[indent + ctx.prefix_len..];
    if content.trim().is_empty() {
        // Empty item: drop the whole marker (and its indent) so Enter ends the
        // list and leaves a blank line instead of a stray prefix.
        return Some(Continuation::Remove(line_start..prefix_end));
    }

    Some(Continuation::Insert(format!(
        "\n{}{}",
        &line[..indent],
        ctx.next
    )))
}

/// A contiguous block of pipe-table lines, located by byte range.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableBlock {
    /// Byte range covering the whole table, header through last row.
    pub range: std::ops::Range<usize>,
    /// The table's lines, header and delimiter included.
    pub lines: Vec<TableLine>,
}

/// One physical line of a pipe table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableLine {
    /// Byte range of the whole line, excluding its terminating newline.
    pub range: std::ops::Range<usize>,
    /// Byte ranges of each cell's text, in order (pipes excluded).
    pub cells: Vec<std::ops::Range<usize>>,
    /// Whether this is the `| --- | --- |` delimiter row.
    pub delimiter: bool,
}

/// Whether a line reads as a pipe-table row: it contains a `|` and, once the
/// leading/trailing pipes are removed, has at least one cell.
fn is_table_row(line: &str) -> bool {
    let trimmed = line.trim();
    trimmed.len() >= 2
        && trimmed.starts_with('|')
        && trimmed.ends_with('|')
        && trimmed.contains('|')
}

/// Whether a row is the `| --- | :---: |` delimiter between header and body.
fn is_delimiter_row(line: &str) -> bool {
    if !is_table_row(line) {
        return false;
    }
    let mut saw_cell = false;
    for range in split_row_cells(line) {
        let cell = line[range].trim();
        let cell = cell.strip_prefix(':').unwrap_or(cell);
        let cell = cell.strip_suffix(':').unwrap_or(cell);
        if cell.is_empty() || !cell.chars().all(|c| c == '-') {
            return false;
        }
        saw_cell = true;
    }
    saw_cell
}

/// The byte ranges of a row's cells, relative to the start of `line`.
///
/// Splits on unescaped `|` and drops the empty edge cells produced by the
/// leading and trailing pipes, so `| a | b |` yields the ranges of `a` and `b`.
fn split_row_cells(line: &str) -> Vec<std::ops::Range<usize>> {
    let mut ranges = Vec::new();
    let bytes = line.as_bytes();
    let mut cell_start = 0;
    let mut idx = 0;
    while idx < bytes.len() {
        match bytes[idx] {
            b'\\' => idx += 2,
            b'|' => {
                ranges.push(cell_start..idx);
                cell_start = idx + 1;
                idx += 1;
            }
            _ => idx += 1,
        }
    }
    ranges.push(cell_start..bytes.len());

    // The first and last slices are the empty gaps outside the edge pipes.
    if ranges.len() >= 2 {
        ranges.remove(0);
        ranges.pop();
    }
    ranges
}

/// Finds the pipe table containing `offset`, if the offset is on one of its rows.
///
/// Walks out from the caret's line while lines still read as table rows, so a
/// caret anywhere inside the block — header, delimiter, or body — resolves to
/// the same table.
pub fn table_at(body: &str, offset: usize) -> Option<TableBlock> {
    let offset = offset.min(body.len());
    let line_start = body[..offset].rfind('\n').map_or(0, |i| i + 1);
    let line_end = body[offset..].find('\n').map_or(body.len(), |i| offset + i);
    if !is_table_row(&body[line_start..line_end]) {
        return None;
    }

    // Expand upward to the first table row.
    let mut start = line_start;
    while start > 0 {
        let prev_end = start - 1;
        let prev_start = body[..prev_end].rfind('\n').map_or(0, |i| i + 1);
        if !is_table_row(&body[prev_start..prev_end]) {
            break;
        }
        start = prev_start;
    }

    // Expand downward to the last table row.
    let mut end = line_end;
    while end < body.len() {
        let next_start = end + 1;
        let next_end = body[next_start..]
            .find('\n')
            .map_or(body.len(), |i| next_start + i);
        if !is_table_row(&body[next_start..next_end]) {
            break;
        }
        end = next_end;
    }

    let mut lines = Vec::new();
    let mut cursor = start;
    while cursor <= end && cursor <= body.len() {
        let this_end = body[cursor..].find('\n').map_or(body.len(), |i| cursor + i);
        let text = &body[cursor..this_end];
        // Cell ranges come back relative to the line; lift them to body offsets.
        let cells = split_row_cells(text)
            .into_iter()
            .map(|r| cursor + r.start..cursor + r.end)
            .collect();
        lines.push(TableLine {
            range: cursor..this_end,
            cells,
            delimiter: is_delimiter_row(text),
        });
        cursor = this_end + 1;
    }

    Some(TableBlock {
        range: start..end,
        lines,
    })
}

/// Ensures a row ends with a closing `|`, so a half-typed header
/// (`| Name | Age`) becomes a valid one (`| Name | Age |`).
fn ensure_trailing_pipe(line: &str) -> String {
    let trimmed = line.trim_end();
    if trimmed.ends_with('|') {
        trimmed.to_string()
    } else {
        format!("{trimmed}|")
    }
}

/// The number of cells in a closed row (`| a | b |` → 2). A row without edge
/// pipes is sealed first, so the empty edge slices split correctly.
fn column_count(line: &str) -> usize {
    let closed = ensure_trailing_pipe(line);
    split_row_cells(&closed).len()
}

/// The `| --- | --- |` separator for a table of `columns` columns.
fn delimiter_row(columns: usize) -> String {
    let mut row = String::from("|");
    for _ in 0..columns {
        row.push_str(" --- |");
    }
    row
}

/// A blank body row of `columns` columns, e.g. `|  |  |`.
fn empty_row(columns: usize) -> String {
    let mut row = String::from("|");
    for _ in 0..columns.max(1) {
        row.push_str("  |");
    }
    row
}

/// A fresh row matching the column count of a (closed) `template` line.
fn empty_row_like(template: &str) -> String {
    empty_row(column_count(template))
}

/// Enter on a pipe line: seal the row and keep the table growing.
///
/// Two cases:
/// - A `|`-led block with no delimiter row is a header still being typed.
///   Enter seals its trailing pipe, then inserts the `| --- |` delimiter for
///   exactly its column count plus one blank body row, and drops the caret in
///   that row's first cell.
/// - A formed table gets a new body row appended, sealing the caret's line
///   first when it is the last one.
fn table_enter(body: &str, caret: usize) -> Option<Continuation> {
    if in_fence(body, caret) {
        return None;
    }
    let caret = caret.min(body.len());
    let line_start = body[..caret].rfind('\n').map_or(0, |i| i + 1);
    let line_end = body[caret..].find('\n').map_or(body.len(), |i| caret + i);
    if !body[line_start..line_end].trim_start().starts_with('|') {
        return None;
    }

    // The contiguous block of lines that start with `|`. Unlike `table_at`, this
    // tolerates a still-open header (no trailing pipe yet, no delimiter).
    let mut block_start = line_start;
    while block_start > 0 {
        let prev_end = block_start - 1;
        let prev_start = body[..prev_end].rfind('\n').map_or(0, |i| i + 1);
        if !body[prev_start..prev_end].trim_start().starts_with('|') {
            break;
        }
        block_start = prev_start;
    }
    let mut block_end = line_end;
    while block_end < body.len() {
        let next_start = block_end + 1;
        let next_end = body[next_start..]
            .find('\n')
            .map_or(body.len(), |i| next_start + i);
        if !body[next_start..next_end].trim_start().starts_with('|') {
            break;
        }
        block_end = next_end;
    }

    let has_delimiter = {
        let mut cursor = block_start;
        let mut found = false;
        while cursor <= block_end && cursor <= body.len() {
            let this_end = body[cursor..].find('\n').map_or(body.len(), |i| cursor + i);
            if is_delimiter_row(&body[cursor..this_end]) {
                found = true;
                break;
            }
            cursor = this_end + 1;
        }
        found
    };

    // A trailing pipe the caret's line lacks, appended at end of the line so the
    // edit is a pure insertion (undo and scroll position both survive).
    let seal = {
        let line = body[line_start..line_end].trim_end();
        if line.ends_with('|') {
            String::new()
        } else {
            "|".to_string()
        }
    };
    let seal_len = seal.len();

    if !has_delimiter {
        // Header with no table under it yet. Only the block's last line is a
        // header we can seal; anywhere else Enter is a plain newline.
        if line_end != block_end {
            return None;
        }
        let columns = column_count(&body[line_start..line_end]);
        if columns == 0 {
            return None;
        }
        let delimiter = delimiter_row(columns);
        let empty = empty_row(columns);
        // Seal the header, then the delimiter and a blank body row below it.
        let text = format!("{seal}\n{delimiter}\n{empty}");
        let empty_start = line_end + seal_len + 1 + delimiter.len() + 1;
        return Some(Continuation::Edit {
            range: line_end..line_end,
            text,
            caret: empty_start + 2,
        });
    }

    // A formed table: grow it with a new row. When the caret's row is the last
    // one (the usual case), seal it in the same edit so the table stays valid.
    if line_end == block_end {
        let new_row = empty_row(column_count(&body[line_start..line_end]));
        let text = format!("{seal}\n{new_row}");
        let new_row_start = line_end + seal_len + 1;
        return Some(Continuation::Edit {
            range: line_end..line_end,
            text,
            caret: new_row_start + 2,
        });
    }

    // Caret on an earlier row: append below the table without touching it.
    let last_start = body[..block_end].rfind('\n').map_or(0, |i| i + 1);
    let new_row = empty_row(column_count(&body[last_start..block_end]));
    Some(Continuation::Edit {
        range: block_end..block_end,
        text: format!("\n{new_row}"),
        caret: block_end + 3,
    })
}

/// Where a Tab (or Shift+Tab) should move the caret inside a table, or `None`
/// when the caret is not in a table. Falls off the end by adding a row.
///
/// Returns the byte range to replace (empty for a pure move) plus the caret
/// position and any text to insert, so the caller can drive the editor without
/// knowing the table layout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableNav {
    pub range: std::ops::Range<usize>,
    pub text: String,
    pub caret: usize,
}

/// Moves the caret one cell right (`direction > 0`) or left within a table.
///
/// At the last cell, Tab appends a row and lands in its first cell. At the
/// first cell, Shift+Tab does nothing beyond moving to cell start.
pub fn table_tab(body: &str, caret: usize, direction: i8) -> Option<TableNav> {
    if direction == 0 || in_fence(body, caret) {
        return None;
    }
    let table = table_at(body, caret)?;

    // Flatten every non-delimiter cell into caret anchors: (start, end).
    let mut anchors: Vec<std::ops::Range<usize>> = Vec::new();
    for line in &table.lines {
        if line.delimiter {
            continue;
        }
        for cell in &line.cells {
            // Trim surrounding spaces so the caret lands on the text.
            let text = &body[cell.clone()];
            let lead = text.len() - text.trim_start().len();
            let trimmed = text.trim();
            let start = cell.start + lead;
            let end = start + trimmed.len();
            anchors.push(start..end);
        }
    }

    // The cell the caret currently sits in (or is just after).
    let current = anchors
        .iter()
        .position(|a| caret >= a.start.saturating_sub(1) && caret <= a.end);
    let current = current?;

    let target = current as isize + direction as isize;
    if target >= 0 && (target as usize) < anchors.len() {
        let anchor = &anchors[target as usize];
        return Some(TableNav {
            range: anchor.end..anchor.end,
            text: String::new(),
            caret: anchor.end,
        });
    }

    // Tab past the last cell: grow the table and enter the new first cell.
    if direction > 0 {
        let last = table.lines.last()?;
        let row = empty_row_like(&body[last.range.clone()]);
        let insert_at = last.range.end;
        return Some(TableNav {
            range: insert_at..insert_at,
            text: format!("\n{row}"),
            caret: insert_at + 3,
        });
    }

    // Shift+Tab before the first cell: park at its start, no structural change.
    let first = anchors.first()?;
    Some(TableNav {
        range: first.start..first.start,
        text: String::new(),
        caret: first.start,
    })
}

/// The width, in spaces, that one level of list nesting adds.
///
/// Tab indents a list item by exactly one level so it becomes a child of the
/// item above it. Two spaces match the repository's Markdown style and nest
/// cleanly under both `- ` (2 columns) and `1. ` (3 columns) parents.
pub const LIST_INDENT: usize = 2;

/// One line of a list, as far as nesting and numbering care.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListLine {
    /// Bytes indentation occupies at the start of the line.
    pub indent: usize,
    /// The bullet or number, e.g. `-`, `*`, `1.`.
    pub marker: String,
    /// Whether this is an ordered item, so it is a renumbering candidate.
    pub ordered: bool,
    /// Whether the marker is a task checkbox (never renumbered).
    pub task: bool,
    /// The numeric value of an ordered marker, if it has one.
    pub number: Option<u64>,
}

/// Parses the marker of a single line, if it is a list item.
///
/// Quotes and prose return `None`. The marker excludes the trailing space so
/// renumbering can rewrite just the number.
pub fn list_line(line: &str) -> Option<ListLine> {
    let indent = line.len() - line.trim_start().len();
    let rest = &line[indent..];

    if let Some((span, _checked)) = task_marker_span(rest) {
        return Some(ListLine {
            indent,
            marker: rest[..span.start].trim().to_string(),
            ordered: false,
            task: true,
            number: None,
        });
    }

    // Ordered item: digits followed by `.` or `)` and a space.
    let digits = rest.chars().take_while(|c| c.is_ascii_digit()).count();
    if digits > 0 {
        let after = &rest[digits..];
        if let Some(delim) = after.chars().next().filter(|c| *c == '.' || *c == ')')
            && after[1..].starts_with(' ')
        {
            return Some(ListLine {
                indent,
                marker: format!("{}{delim}", &rest[..digits]),
                ordered: true,
                task: false,
                number: rest[..digits].parse().ok(),
            });
        }
    }

    // Plain bullet.
    if let Some(bullet) = rest.chars().next().filter(|c| matches!(c, '-' | '*' | '+'))
        && rest[1..].starts_with(' ')
    {
        return Some(ListLine {
            indent,
            marker: bullet.to_string(),
            ordered: false,
            task: false,
            number: None,
        });
    }

    None
}

/// Rewrites the numbers of ordered items in `lines` so every nesting level
/// counts up from 1.
///
/// A level's counter restarts when the list drops to a shallower depth and rises
/// again, so each nested list is numbered independently. Bullets and task markers
/// are left untouched — their per-level colour is a decoration, not a document
/// change. Idempotent, so applying it after every edit is safe.
pub fn renumber_list(lines: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::with_capacity(lines.len());
    // Per depth: the next ordered number at that level.
    let mut counters: Vec<u64> = Vec::new();

    for line in lines {
        let Some(parsed) = list_line(line) else {
            out.push(line.clone());
            counters.clear();
            continue;
        };

        let depth = parsed.indent / LIST_INDENT;
        // Dropping to a shallower depth forgets the deeper counters, so a level
        // re-entered later starts again at 1.
        counters.truncate(depth + 1);
        while counters.len() < depth + 1 {
            counters.push(1);
        }

        if parsed.ordered {
            let n = counters[depth];
            counters[depth] = n + 1;
            let content = &line[parsed.indent..];
            // Everything after the marker and its single trailing space.
            let after_marker = &content[parsed.marker.len() + 1..];
            let indent = &line[..parsed.indent];
            let delim = parsed.marker.chars().last().unwrap_or('.');
            out.push(format!("{indent}{n}{delim} {after_marker}"));
        } else {
            out.push(line.clone());
        }
    }

    out
}

/// A list or quote marker's byte range in the body, with its nesting depth.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarkerSpan {
    /// Byte range of the marker itself (bullet, number, checkbox, or `>`).
    pub range: std::ops::Range<usize>,
    /// How deeply the marker nests; `0` is top level. Used to pick its colour.
    pub depth: usize,
}

/// Collects every list/quote marker in `body` with the depth it nests at.
///
/// The editor colours each marker by `depth` so nesting reads at a glance.
/// Fenced code is skipped, and blockquote markers count as nesting depth too, so
/// `> - item` is one level deeper than `- item`.
pub fn marker_spans(body: &str) -> Vec<MarkerSpan> {
    let mut spans = Vec::new();
    let mut offset = 0;
    let mut open_fence: Option<String> = None;

    for line in body.split('\n') {
        let line_start = offset;
        offset += line.len() + 1;

        if let Some(next) = fence_toggles(line, open_fence.as_deref()) {
            open_fence = next;
            continue;
        }
        if open_fence.is_some() {
            continue;
        }

        // Leading indentation is list nesting; each `>` after it adds a level.
        let bytes = line.as_bytes();
        let base_depth = (line.len() - line.trim_start().len()) / LIST_INDENT;
        let mut pos = line.len() - line.trim_start().len();
        let mut quotes = 0;
        while bytes.get(pos) == Some(&b'>') {
            spans.push(MarkerSpan {
                range: line_start + pos..line_start + pos + 1,
                depth: base_depth + quotes,
            });
            quotes += 1;
            pos += 1;
            if bytes.get(pos) == Some(&b' ') {
                pos += 1;
            }
        }

        // A list marker may follow the quotes; its own indentation adds depth.
        let rest = &line[pos..];
        if let Some(parsed) = list_line(rest) {
            let marker_start = line_start + pos + parsed.indent;
            let len = if parsed.task {
                task_marker_span(&rest[parsed.indent..])
                    .map_or(parsed.marker.len(), |(span, _)| span.end)
            } else {
                parsed.marker.len()
            };
            spans.push(MarkerSpan {
                range: marker_start..marker_start + len,
                depth: base_depth + quotes + parsed.indent / LIST_INDENT,
            });
        }
    }

    spans
}

/// The fraction (0.0–1.0) of a scrollable region that is scrolled.
///
/// `offset` follows GPUI's convention (0 at the top, negative as you scroll
/// down). Returns 0 when the content fits the viewport, so a region that cannot
/// scroll never drives a paired region anywhere.
pub fn scroll_fraction(offset: f64, content: f64, viewport: f64) -> f64 {
    let scrollable = content - viewport;
    if scrollable <= 0.0 || offset >= 0.0 {
        return 0.0;
    }
    (-offset / scrollable).clamp(0.0, 1.0)
}

/// The scroll offset that places a region at `fraction` of its scrollable range.
///
/// The inverse of [`scroll_fraction`], used to move a paired region to the same
/// proportional position. Returns 0 (the top) when the content fits the viewport.
pub fn offset_for_fraction(fraction: f64, content: f64, viewport: f64) -> f64 {
    let scrollable = content - viewport;
    if scrollable <= 0.0 {
        return 0.0;
    }
    -(fraction.clamp(0.0, 1.0) * scrollable)
}

/// The line the caret sits on, as a byte range into the body.
pub fn caret_line_range(body: &str, caret: usize) -> std::ops::Range<usize> {
    let caret = caret.min(body.len());
    let start = body[..caret].rfind('\n').map_or(0, |i| i + 1);
    let end = body[caret..].find('\n').map_or(body.len(), |i| caret + i);
    start..end
}

/// What a formatting toggle should do to the current selection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InlineEdit {
    /// Replace `range` with `text`, then select `selection` afterwards.
    Replace {
        range: std::ops::Range<usize>,
        text: String,
        selection: std::ops::Range<usize>,
    },
    /// Insert `text` at `at` (an empty selection), then place the caret.
    Insert {
        at: usize,
        text: String,
        caret: usize,
    },
}

/// Toggles an inline emphasis marker (`**`, `*`, `~~`, `` ` ``) around a selection.
///
/// This is what makes the floating toolbar a *toggle* rather than an "add one
/// more layer" button. Given the selected text and the marker:
/// - If the selected text is already exactly `{m}inner{m}`, the markers are
///   removed (un-bold/italic/strike/code).
/// - Else, if the marker sits just outside the selection (`**|sel|**`), those
///   outer markers are removed.
/// - Else the selection is wrapped, or — with nothing selected — an empty pair
///   is inserted and the caret placed between the markers.
///
/// Returns the edit to apply, with byte offsets in `body`.
pub fn toggle_inline_marker(
    body: &str,
    selection: std::ops::Range<usize>,
    marker: &str,
) -> InlineEdit {
    let start = selection.start.min(body.len());
    let end = selection.end.min(body.len()).max(start);
    let selected = &body[start..end];
    let m = marker.len();

    // Case 1: the selection itself carries the markers (`**x**`).
    if selected.len() >= 2 * m
        && selected.starts_with(marker)
        && selected.ends_with(marker)
        && selected.len() > 2 * m
    {
        let inner = &selected[m..selected.len() - m];
        let text = inner.to_string();
        return InlineEdit::Replace {
            range: start..end,
            text,
            selection: start..start + inner.len(),
        };
    }

    // Case 2: the markers sit just outside the selection (`**|x|**`).
    if start >= m
        && end + m <= body.len()
        && body[..start].ends_with(marker)
        && body[end..].starts_with(marker)
        && !marker.is_empty()
    {
        let outer_start = start - m;
        let outer_end = end + m;
        // For `*`, do not strip half of a `**` run: require the outer marker not
        // to be doubled, so toggling italic on `**x**` is a wrap, not a mangling.
        let marker_byte = marker.as_bytes()[0];
        let doubled_before = outer_start >= 1 && body.as_bytes()[outer_start - 1] == marker_byte;
        let doubled_after = body.as_bytes().get(outer_end) == Some(&marker_byte);
        if !(marker.len() == 1 && (doubled_before || doubled_after)) {
            let inner = body[start..end].to_string();
            return InlineEdit::Replace {
                range: outer_start..outer_end,
                text: inner,
                selection: outer_start..outer_start + (end - start),
            };
        }
    }

    // Case 3: nothing selected — insert an empty pair, caret between.
    if start == end {
        return InlineEdit::Insert {
            at: start,
            text: format!("{marker}{marker}"),
            caret: start + m,
        };
    }

    // Case 4: wrap the selection.
    InlineEdit::Replace {
        range: start..end,
        text: format!("{marker}{selected}{marker}"),
        selection: start + m..start + m + (end - start),
    }
}

/// Indents (`direction > 0`) or outdents the caret's list item by one level.
///
/// Indenting moves the item one level deeper but never more than one level under
/// the nearest list item above it, so a stray one-space indent snaps to the
/// canonical [`LIST_INDENT`] and a level is never skipped. Outdenting moves it
/// one level up, as far as the top level. Returns the new body and caret, with
/// the whole list renumbered afterwards, or `None` when the line is not a list
/// item or cannot move further in this direction.
pub fn smart_indent(body: &str, caret: usize, direction: i8) -> Option<(String, usize)> {
    let caret = caret.min(body.len());
    let range = caret_line_range(body, caret);
    let line = &body[range.clone()];

    let parsed = list_line(line)?;
    let current_depth = parsed.indent / LIST_INDENT;

    let target_depth = if direction > 0 {
        // One level deeper, but never past a child of the item above.
        let parent_cap = parent_depth(body, range.start).map_or(0, |d| d + 1);
        (current_depth + 1).min(parent_cap)
    } else {
        current_depth.saturating_sub(1)
    };
    if target_depth == current_depth {
        return None;
    }

    // Rewrite only the line's indentation, keeping the marker and text intact.
    let new_indent = " ".repeat(target_depth * LIST_INDENT);
    let new_line = format!("{new_indent}{}", &line[parsed.indent..]);
    let indent_delta = new_indent.len() as isize - parsed.indent as isize;

    // Splice the line back, then renumber the surrounding list so ordered items
    // follow the new nesting.
    let mut rebuilt = String::with_capacity(body.len() + 8);
    rebuilt.push_str(&body[..range.start]);
    rebuilt.push_str(&new_line);
    rebuilt.push_str(&body[range.end..]);
    let renumbered = renumber_around(&rebuilt, range.start);

    // Put the caret back on the same character it was on.
    let new_caret = (caret as isize + indent_delta).max(0) as usize;
    Some((renumbered, new_caret))
}

/// Renumbers the contiguous list containing `line_start`, returning the new body.
fn renumber_around(body: &str, line_start: usize) -> String {
    let block = list_block_range(body, line_start);
    let block_text = &body[block.clone()];
    let lines: Vec<String> = block_text.lines().map(|l| l.to_string()).collect();
    let renumbered = renumber_list(&lines);
    let joined = renumbered.join("\n");

    let mut out = String::with_capacity(body.len() + 8);
    out.push_str(&body[..block.start]);
    out.push_str(&joined);
    out.push_str(&body[block.end..]);
    out
}

/// The byte range of the contiguous non-blank list block containing `offset`.
fn list_block_range(body: &str, offset: usize) -> std::ops::Range<usize> {
    let offset = offset.min(body.len());
    let mut start = body[..offset].rfind('\n').map_or(0, |i| i + 1);
    let mut end = body[offset..].find('\n').map_or(body.len(), |i| offset + i);

    // Walk up to the first line of the block.
    let mut cursor = start;
    while cursor > 0 {
        let prev_start = body[..cursor - 1].rfind('\n').map_or(0, |i| i + 1);
        let prev = &body[prev_start..cursor - 1];
        if prev.trim().is_empty() {
            break;
        }
        start = prev_start;
        cursor = prev_start;
    }

    // Walk down to the last line of the block.
    let mut cursor = end;
    while cursor < body.len() {
        let next_start = cursor + 1;
        let next_end = body[next_start..]
            .find('\n')
            .map_or(body.len(), |i| next_start + i);
        let next = &body[next_start..next_end];
        if next.trim().is_empty() {
            break;
        }
        end = next_end;
        cursor = next_end;
    }

    start..end
}

/// The nesting depth of the nearest list item above `line_start`, if any.
fn parent_depth(body: &str, line_start: usize) -> Option<usize> {
    if line_start == 0 {
        return None;
    }
    for line in body[..line_start].lines().rev() {
        if let Some(parsed) = list_line(line) {
            return Some(parsed.indent / LIST_INDENT);
        }
        // A blank line ends the contiguous list.
        if line.trim().is_empty() {
            break;
        }
    }
    None
}

/// Builds a single-line plain-text preview for the note list.
///
/// Strips heading markers, list bullets, emphasis, and code fences so the row
/// shows readable prose rather than markdown syntax.
pub fn excerpt(body: &str, max_chars: usize) -> String {
    let mut out = String::new();
    let mut open_fence = false;

    for line in body.lines() {
        if fence_toggles(line, if open_fence { Some("`") } else { None }).is_some() {
            open_fence = !open_fence;
            continue;
        }
        if open_fence {
            continue;
        }

        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('|') {
            continue;
        }
        if trimmed.chars().all(|c| c == '-' || c == '*' || c == '_') && trimmed.len() >= 3 {
            continue;
        }

        let mut text = trimmed.trim_start_matches('#').trim_start();
        for bullet in ["- ", "* ", "+ "] {
            if let Some(rest) = text.strip_prefix(bullet) {
                text = rest;
                break;
            }
        }
        // Drop task markers so the excerpt starts with real content.
        if let Some(marker_start) = text.find('[')
            && let Some(marker_end) = text.find(']')
            && marker_end == marker_start + 2
        {
            text = text[marker_end + 1..].trim_start();
        }
        if let Some(rest) = text.strip_prefix('>') {
            text = rest.trim_start();
        }

        let cleaned = strip_inline_markup(text);
        if cleaned.is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(&cleaned);
        if out.chars().count() >= max_chars {
            break;
        }
    }

    truncate_chars(&out, max_chars)
}

/// Truncates on a char boundary, appending an ellipsis when shortened.
fn truncate_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let cut: String = text.chars().take(max_chars.saturating_sub(1)).collect();
    format!("{}…", cut.trim_end())
}

/// Converts a title into a lowercase, hyphenated file-name slug.
pub fn slugify(title: &str) -> String {
    let mut slug = String::with_capacity(title.len());
    let mut last_was_dash = false;

    for ch in title.chars() {
        if ch.is_alphanumeric() {
            for lower in ch.to_lowercase() {
                slug.push(lower);
            }
            last_was_dash = false;
        } else if !last_was_dash && !slug.is_empty() {
            slug.push('-');
            last_was_dash = true;
        }
    }

    let trimmed = slug.trim_matches('-');
    if trimmed.is_empty() {
        "untitled".to_string()
    } else {
        truncate_chars(trimmed, 60).trim_matches('-').to_string()
    }
}

/// A way to insert a pasted URL as Markdown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkFormat {
    /// Just the URL: `https://example.com`.
    Plain,
    /// `[Page Title](https://example.com)`.
    Titled,
    /// `[](https://example.com)` — an empty label ready to type into.
    EmptyTitle,
    /// `<https://example.com>`, the autolink form that survives some renderers.
    AngleBrackets,
}

impl LinkFormat {
    /// Every format, in the order the menu shows them.
    pub const ALL: [LinkFormat; 4] = [
        LinkFormat::Plain,
        LinkFormat::Titled,
        LinkFormat::EmptyTitle,
        LinkFormat::AngleBrackets,
    ];

    /// Short label for the menu row.
    pub fn label(self) -> &'static str {
        match self {
            LinkFormat::Plain => "Plain URL",
            LinkFormat::Titled => "With page title",
            LinkFormat::EmptyTitle => "With empty title",
            LinkFormat::AngleBrackets => "With angle brackets",
        }
    }
}

/// The URL a paste would link, if the clipboard is exactly one http(s) URL.
///
/// Only a clipboard that is a single URL counts: surrounding prose, whitespace
/// beyond the URL, or a non-http scheme means the paste is ordinary text and the
/// menu should not appear.
pub fn pasted_url(text: &str) -> Option<&str> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    // A URL has no internal whitespace; more than one word is prose.
    if trimmed.chars().any(char::is_whitespace) {
        return None;
    }
    // Schemes are ASCII, so a case-insensitive byte-prefix check is safe and
    // never splits a multibyte character.
    let is_http = trimmed
        .get(..7)
        .is_some_and(|s| s.eq_ignore_ascii_case("http://"))
        || trimmed
            .get(..8)
            .is_some_and(|s| s.eq_ignore_ascii_case("https://"));
    if !is_http {
        return None;
    }
    Some(trimmed)
}

/// Renders `url` in the chosen format. `title` is the fetched page title, if it
/// has arrived; formats that use it fall back to the URL when it is missing.
pub fn render_link(url: &str, title: Option<&str>, format: LinkFormat) -> String {
    let title = title.map(str::trim).filter(|t| !t.is_empty());
    match format {
        LinkFormat::Plain => url.to_string(),
        LinkFormat::Titled => match title {
            Some(title) => format!("[{}]({url})", escape_link_text(title)),
            None => format!("[{url}]({url})"),
        },
        LinkFormat::EmptyTitle => format!("[]({url})"),
        LinkFormat::AngleBrackets => format!("<{url}>"),
    }
}

/// Escapes the characters that would break a Markdown link label.
fn escape_link_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '[' | ']' => {
                out.push('\\');
                out.push(ch);
            }
            '\n' | '\r' => out.push(' '),
            _ => out.push(ch),
        }
    }
    out
}

/// Extracts the `<title>` text from an HTML document, decoding common entities.
///
/// Case-insensitive, tolerant of attributes on `<title>`, and returns `None`
/// when the page has no title. Kept dependency-free so it can run anywhere.
pub fn extract_title(html: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    let open = lower.find("<title")?;
    // Skip past the tag's own `>` (there may be attributes).
    let after_open = open + lower[open..].find('>')? + 1;
    let close = lower[after_open..].find("</title")? + after_open;
    let raw = html.get(after_open..close)?.trim();
    if raw.is_empty() {
        return None;
    }
    let decoded = decode_entities(raw);
    let collapsed = decoded.split_whitespace().collect::<Vec<_>>().join(" ");
    (!collapsed.is_empty()).then_some(collapsed)
}

/// Decodes the handful of HTML entities that commonly appear in titles.
fn decode_entities(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let tail = &rest[amp..];
        let Some(semi) = tail.find(';') else {
            out.push_str(tail);
            return out;
        };
        let entity = &tail[1..semi];
        let decoded = match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" | "#39" => Some('\''),
            "nbsp" => Some(' '),
            other => other
                .strip_prefix("#x")
                .or_else(|| other.strip_prefix("#X"))
                .and_then(|hex| u32::from_str_radix(hex, 16).ok())
                .or_else(|| other.strip_prefix('#').and_then(|n| n.parse().ok()))
                .and_then(char::from_u32),
        };
        match decoded {
            Some(ch) => out.push(ch),
            None => out.push_str(&tail[..=semi]),
        }
        rest = &tail[semi + 1..];
    }
    out.push_str(rest);
    out
}

/// A parsed image size, following Marp's alt-text syntax.
///
/// The value is the raw token as written (`200px`, `50%`, `200`), so the app can
/// pass it straight to GPUI's length parser without re-interpreting units. A bare
/// number is treated as pixels by both the writer and the renderer.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ImageSize {
    pub width: Option<String>,
    pub height: Option<String>,
    /// Alt text with the size specifiers removed, e.g. `Diagram` for
    /// `![Diagram w:50%](…)`.
    pub caption: String,
}

impl ImageSize {
    /// Whether no size was given (the image renders at its natural size).
    pub fn is_auto(&self) -> bool {
        self.width.is_none() && self.height.is_none()
    }
}

/// Matches a size specifier token like `w:200`, `width:50%`, `h:120px`,
/// `height:4em`, returning `(is_width, value)`.
///
/// Recognizes the Marp shorthand (`w:`/`h:`) and long form (`width:`/`height:`).
/// The value is kept verbatim; validation of the unit happens at render time.
fn size_specifier(token: &str) -> Option<(bool, &str)> {
    let (key, value) = token.split_once(':')?;
    if value.is_empty() {
        return None;
    }
    match key {
        "w" | "width" => Some((true, value)),
        "h" | "height" => Some((false, value)),
        _ => None,
    }
}

/// Extracts Marp size specifiers from image alt text.
///
/// `![Diagram w:50%](url)` yields width `50%` and caption `Diagram`. Specifiers
/// may appear anywhere and in any order; the caption keeps every other word, so
/// a label is never lost when an image is resized. With no specifier the whole
/// alt is the caption.
pub fn parse_image_size(alt: &str) -> ImageSize {
    let mut size = ImageSize::default();
    let mut caption_words: Vec<&str> = Vec::new();

    for token in alt.split_whitespace() {
        match size_specifier(token) {
            Some((true, value)) => {
                if size.width.is_none() {
                    size.width = Some(value.to_string());
                }
            }
            Some((false, value)) => {
                if size.height.is_none() {
                    size.height = Some(value.to_string());
                }
            }
            None => caption_words.push(token),
        }
    }

    size.caption = caption_words.join(" ");
    size
}

/// Writes `size` back into an image's alt text, preserving the caption.
///
/// Auto sizing removes both specifiers. The specifiers are appended after the
/// caption in `w:`/`h:` shorthand form, which is what Marp and the toolbar both
/// produce.
pub fn format_image_alt(caption: &str, size: &ImageSize) -> String {
    let mut parts: Vec<String> = Vec::new();
    let caption = caption.trim();
    if !caption.is_empty() {
        parts.push(caption.to_string());
    }
    if let Some(width) = &size.width {
        parts.push(format!("w:{width}"));
    }
    if let Some(height) = &size.height {
        parts.push(format!("h:{height}"));
    }
    parts.join(" ")
}

/// A parsed CSS-ish length from an image size token.
///
/// The UI layer turns this into a GPUI length; keeping the parse here makes the
/// unit rules testable without a window. Percentages carry the fraction
/// (`50%` → `0.5`), everything else carries pixels (`200px` or a bare `200` →
/// `200.0`). CSS units GPUI cannot lay out (`em`, `cm`, …) return `None`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ImageLength {
    /// A fraction of the available width, e.g. `0.5` for `50%`.
    Percent(f32),
    /// An absolute size in logical pixels.
    Pixels(f32),
}

/// Parses an image size token such as `50%`, `200px`, or a bare `200`.
pub fn parse_image_length(token: &str) -> Option<ImageLength> {
    let token = token.trim();
    if let Some(percent) = token.strip_suffix('%') {
        return percent
            .trim()
            .parse::<f32>()
            .ok()
            .map(|v| ImageLength::Percent(v / 100.));
    }
    let number = token.strip_suffix("px").map(str::trim).unwrap_or(token);
    number.parse::<f32>().ok().map(ImageLength::Pixels)
}

/// A size preset the resize toolbar offers, matching the Inkdrop reference.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImagePreset {
    /// Natural size: no specifier.
    Auto,
    /// 30% of the available width.
    Small,
    /// 50% of the available width.
    Half,
    /// 100% of the available width.
    Full,
}

impl ImagePreset {
    pub const ALL: [ImagePreset; 4] = [
        ImagePreset::Auto,
        ImagePreset::Small,
        ImagePreset::Half,
        ImagePreset::Full,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ImagePreset::Auto => "Auto",
            ImagePreset::Small => "Small",
            ImagePreset::Half => "Half",
            ImagePreset::Full => "Full",
        }
    }

    /// The width token this preset writes, or `None` for Auto.
    pub fn width_token(self) -> Option<&'static str> {
        match self {
            ImagePreset::Auto => None,
            ImagePreset::Small => Some("30%"),
            ImagePreset::Half => Some("50%"),
            ImagePreset::Full => Some("100%"),
        }
    }

    /// The preset that matches a current width token, so the toolbar can
    /// highlight it. Falls back to Auto when the size is not one of the presets.
    pub fn from_size(size: &ImageSize) -> Self {
        match size.width.as_deref() {
            Some("30%") => ImagePreset::Small,
            Some("50%") => ImagePreset::Half,
            Some("100%") => ImagePreset::Full,
            _ => ImagePreset::Auto,
        }
    }
}

/// An inline image found in the Markdown source, located by its byte span.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceImage {
    /// Byte range of the whole `![alt](url)` construct.
    pub range: std::ops::Range<usize>,
    /// Byte range of just the alt text (between `![` and `]`).
    pub alt_range: std::ops::Range<usize>,
    /// Byte range of the URL (between `(` and `)`).
    pub url_range: std::ops::Range<usize>,
    pub url: String,
    pub alt: String,
    pub size: ImageSize,
}

/// Finds the inline image whose source span contains `caret`, if any.
///
/// Used to place the resize toolbar: it should appear when the caret sits inside
/// an `![alt](url)` construct. Reference-style and HTML images are ignored;
/// only the common inline form is editable this way.
pub fn image_at_offset(body: &str, caret: usize) -> Option<SourceImage> {
    let caret = caret.min(body.len());
    let mut search = 0;
    while let Some(open) = body[search..].find("![") {
        let open = search + open;
        // The alt closes at the first `]` that is followed by `(`. A malformed
        // image ends the search; there is nothing further to match.
        let alt_close = open + 2 + body[open + 2..].find("](")?;
        let url_open = alt_close + 1; // the `(`
        let url_close = url_open + 1 + body[url_open + 1..].find(')')?;

        let end = url_close + 1;
        if caret >= open && caret <= end {
            let alt = body[open + 2..alt_close].to_string();
            let size = parse_image_size(&alt);
            return Some(SourceImage {
                range: open..end,
                alt_range: open + 2..alt_close,
                url_range: url_open + 1..url_close,
                url: body[url_open + 1..url_close].to_string(),
                alt,
                size,
            });
        }
        search = end;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_requires_leading_delimiter() {
        assert_eq!(split_frontmatter("# Hello"), (None, "# Hello"));
        assert_eq!(
            split_frontmatter("---\na: 1\n---\nbody"),
            (Some("a: 1\n"), "body")
        );
    }

    #[test]
    fn horizontal_rule_in_body_is_not_frontmatter() {
        let raw = "---\ntitle: x\n---\n\npara\n\n---\n\nmore";
        let (yaml, body) = split_frontmatter(raw);
        assert_eq!(yaml, Some("title: x\n"));
        assert!(body.contains("more"));
    }

    #[test]
    fn renumber_counts_ordered_items_per_level() {
        let lines: Vec<String> = ["1. a", "1. b", "1. c", "  1. child", "  1. child2", "1. d"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let out = renumber_list(&lines);
        assert_eq!(out[0], "1. a");
        assert_eq!(out[1], "2. b");
        assert_eq!(out[2], "3. c");
        assert_eq!(
            out[3], "  1. child",
            "a deeper level starts at its own first number"
        );
        assert_eq!(out[4], "  2. child2");
        // Back at the top level, the counter continues from where it was.
        assert_eq!(out[5], "4. d");
    }

    #[test]
    fn renumber_is_idempotent() {
        let lines: Vec<String> = ["1. a", "2. b", "3. c"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(renumber_list(&lines), lines);
    }

    #[test]
    fn smart_indent_nests_to_the_parent_level() {
        let body = "1. a\n2. b";
        // Indenting the second item makes it a child, restarting at 1.
        let (out, _) = smart_indent(body, body.len(), 1).unwrap();
        assert_eq!(out, "1. a\n  1. b");

        // Outdenting returns it to the top level, where it counts as 2 again.
        let (out2, _) = smart_indent(&out, out.len(), -1).unwrap();
        assert_eq!(out2, "1. a\n2. b");
    }

    #[test]
    fn smart_indent_snaps_invalid_indentation() {
        // A one-space indent is nested but not a whole level; indenting snaps it
        // to the canonical two spaces so it is exactly one level under `- a`.
        let body = "- a\n - b";
        let (out, _) = smart_indent(body, body.len(), 1).unwrap();
        assert_eq!(out, "- a\n  - b");

        // Already one level under the parent: Tab has nothing further to do.
        assert_eq!(smart_indent(&out, out.len(), 1), None);
    }

    #[test]
    fn smart_indent_goes_a_level_deeper_under_a_nested_item() {
        // With `- a > - b`, a third item indented once becomes a sibling of `b`,
        // and indented again becomes its child.
        let body = "- a\n  - b\n- c";
        let (out, _) = smart_indent(body, body.len(), 1).unwrap();
        assert_eq!(out, "- a\n  - b\n  - c");
        let (out2, _) = smart_indent(&out, out.len(), 1).unwrap();
        assert_eq!(out2, "- a\n  - b\n    - c");
    }

    #[test]
    fn smart_indent_leaves_prose_alone() {
        assert_eq!(smart_indent("just prose", 5, 1), None);
        // Top-level cannot outdent.
        assert_eq!(smart_indent("- a", 3, -1), None);
    }

    #[test]
    fn marker_spans_track_depth_and_skip_code() {
        let body = "1. top\n  1. child\n- bullet\n```\n- [ ] code\n```";
        let spans = marker_spans(body);
        let depths: Vec<usize> = spans.iter().map(|s| s.depth).collect();
        assert_eq!(depths, vec![0, 1, 0]);

        // The marker range points at the number, not the text.
        assert_eq!(&body[spans[0].range.clone()], "1.");
        assert_eq!(&body[spans[1].range.clone()], "1.");
    }

    #[test]
    fn marker_spans_count_quotes_as_depth() {
        let body = "> - quoted";
        let spans = marker_spans(body);
        // The `>` marker at depth 0, the bullet at depth 1.
        assert_eq!(spans.len(), 2);
        assert_eq!(spans[0].depth, 0);
        assert_eq!(&body[spans[0].range.clone()], ">");
        assert_eq!(spans[1].depth, 1);
        assert_eq!(&body[spans[1].range.clone()], "-");
    }

    #[test]
    fn task_markers_variants() {
        let body = "- [ ] a\n* [x] b\n  + [X] c\n- [~] nope\nplain line";
        assert_eq!(task_progress(body), TaskProgress { done: 2, total: 3 });
    }

    #[test]
    fn fenced_code_tasks_are_ignored() {
        let body = "- [ ] real\n```\n- [x] inside\n```\n- [x] after";
        assert_eq!(task_progress(body), TaskProgress { done: 1, total: 2 });
    }

    #[test]
    fn task_toggle_at_offset_finds_the_marker_under_the_click() {
        let body = "para\n\n- [ ] first\n- [x] second\n  + [ ] nested";

        // A click on the `[ ]` marker toggles that line's checkbox.
        let (range, checked) = task_toggle_at_offset(body, body.find("[ ]").unwrap()).unwrap();
        assert!(!checked);
        assert_eq!(&body[range], "[ ]");

        let (range, checked) = task_toggle_at_offset(body, body.find("[x]").unwrap()).unwrap();
        assert!(checked);
        assert_eq!(&body[range], "[x]");

        // An indented `+` bullet keeps the right range.
        let (range, checked) =
            task_toggle_at_offset(body, body.find("[ ] nested").unwrap()).unwrap();
        assert!(!checked);
        assert_eq!(&body[range], "[ ]");
    }

    #[test]
    fn task_toggle_at_offset_ignores_clicks_on_the_task_text() {
        let body = "para\n\n- [ ] first\n- [x] second\n  + [ ] nested";

        // Clicking the task text must place the caret, not toggle the box.
        assert!(task_toggle_at_offset(body, body.find("first").unwrap()).is_none());
        assert!(task_toggle_at_offset(body, body.find("second").unwrap()).is_none());
        assert!(task_toggle_at_offset(body, body.find("nested").unwrap()).is_none());
    }

    #[test]
    fn task_toggle_at_offset_ignores_plain_lines_and_fences() {
        let body = "just text\n```\n- [ ] inside a fence\n```";
        assert!(task_toggle_at_offset(body, 2).is_none());
        assert!(
            task_toggle_at_offset(body, body.find("inside").unwrap()).is_none(),
            "a task marker inside a code fence is content, not a checkbox"
        );
    }

    #[test]
    fn continuation_continues_task_items() {
        let body = "- [x] done";
        // Caret at end of the task text.
        assert_eq!(
            continuation_at(body, body.len()),
            Some(Continuation::Insert("\n- [ ] ".to_string()))
        );

        // An indented task keeps its indentation and starts unchecked.
        let body = "  - [ ] first";
        assert_eq!(
            continuation_at(body, body.len()),
            Some(Continuation::Insert("\n  - [ ] ".to_string()))
        );
    }

    #[test]
    fn continuation_ends_task_list_on_empty_item() {
        let body = "- [ ] one\n- [ ] ";
        let caret = body.len();
        let second_line = body.rfind("- [ ] ").unwrap();
        assert_eq!(
            continuation_at(body, caret),
            Some(Continuation::Remove(second_line..caret))
        );
    }

    #[test]
    fn continuation_handles_bullets_and_quotes() {
        assert_eq!(
            continuation_at("- item", 6),
            Some(Continuation::Insert("\n- ".to_string()))
        );
        assert_eq!(
            continuation_at("* item", 6),
            Some(Continuation::Insert("\n* ".to_string()))
        );
        assert_eq!(
            continuation_at("> quote", 7),
            Some(Continuation::Insert("\n> ".to_string()))
        );
        assert_eq!(
            continuation_at(">> deep", 7),
            Some(Continuation::Insert("\n> > ".to_string()))
        );
    }

    #[test]
    fn continuation_increments_ordered_lists() {
        assert_eq!(
            continuation_at("1. first", 8),
            Some(Continuation::Insert("\n2. ".to_string()))
        );
        assert_eq!(
            continuation_at("3) third", 8),
            Some(Continuation::Insert("\n4) ".to_string()))
        );
    }

    #[test]
    fn continuation_ignores_prose_and_code() {
        assert_eq!(continuation_at("just prose", 10), None);
        // Inside a fence, and on the fence lines themselves, Enter is a newline.
        let body = "```\n- [ ] inside\n```";
        assert_eq!(continuation_at(body, body.find("inside").unwrap()), None);
        assert_eq!(continuation_at("```rust", 7), None);
        // A caret before the marker is not a continuation.
        assert_eq!(continuation_at("- item", 1), None);
    }

    #[test]
    fn excerpt_drops_markup() {
        let body = "# Title\n\n## Concept\n\nA tiny **web app** for tracking.";
        assert_eq!(
            excerpt(body, 100),
            "Title Concept A tiny web app for tracking."
        );
    }

    #[test]
    fn excerpt_truncates_with_ellipsis() {
        let body = "abcdefghijklmnopqrstuvwxyz";
        let out = excerpt(body, 10);
        assert_eq!(out.chars().count(), 10);
        assert!(out.ends_with('…'));
    }

    #[test]
    fn slugify_basic() {
        assert_eq!(slugify("Create a habit tracker"), "create-a-habit-tracker");
        assert_eq!(
            slugify("  Migrate: Prettier → oxfmt "),
            "migrate-prettier-oxfmt"
        );
        assert_eq!(slugify("!!!"), "untitled");
    }

    #[test]
    fn pasted_url_only_accepts_a_bare_http_url() {
        assert_eq!(
            pasted_url("https://example.com/a?b=c"),
            Some("https://example.com/a?b=c")
        );
        assert_eq!(
            pasted_url("  http://example.com  "),
            Some("http://example.com")
        );
        // Prose, multiple words, or a non-http scheme is not a link paste.
        assert_eq!(pasted_url("see https://example.com"), None);
        assert_eq!(pasted_url("https://example.com two"), None);
        assert_eq!(pasted_url("ftp://example.com"), None);
        assert_eq!(pasted_url("example.com"), None);
        assert_eq!(pasted_url(""), None);
    }

    #[test]
    fn render_link_covers_every_format() {
        let url = "https://example.com";
        assert_eq!(render_link(url, None, LinkFormat::Plain), url);
        assert_eq!(
            render_link(url, Some("Example"), LinkFormat::Titled),
            "[Example](https://example.com)"
        );
        // Without a title the label falls back to the URL.
        assert_eq!(
            render_link(url, None, LinkFormat::Titled),
            "[https://example.com](https://example.com)"
        );
        assert_eq!(
            render_link(url, Some("X"), LinkFormat::EmptyTitle),
            "[](https://example.com)"
        );
        assert_eq!(
            render_link(url, Some("X"), LinkFormat::AngleBrackets),
            "<https://example.com>"
        );
    }

    #[test]
    fn render_link_escapes_brackets_in_the_title() {
        assert_eq!(
            render_link("https://e.com", Some("a [b] c"), LinkFormat::Titled),
            "[a \\[b\\] c](https://e.com)"
        );
    }

    #[test]
    fn image_size_parses_marp_specifiers() {
        let size = parse_image_size("w:200px");
        assert_eq!(size.width.as_deref(), Some("200px"));
        assert_eq!(size.height, None);
        assert_eq!(size.caption, "");

        // Long form, height only, and shorthand mix, caption preserved.
        let size = parse_image_size("Diagram width:50% h:120");
        assert_eq!(size.width.as_deref(), Some("50%"));
        assert_eq!(size.height.as_deref(), Some("120"));
        assert_eq!(size.caption, "Diagram");

        assert!(parse_image_size("").is_auto());
        assert!(parse_image_size("Just a caption").is_auto());
    }

    #[test]
    fn image_alt_round_trips_through_format() {
        let size = parse_image_size("Diagram w:50%");
        assert_eq!(format_image_alt(&size.caption, &size), "Diagram w:50%");

        // Auto removes the specifier but keeps the caption.
        let auto = ImageSize {
            width: None,
            height: None,
            caption: "Diagram".into(),
        };
        assert_eq!(format_image_alt("Diagram", &auto), "Diagram");
    }

    #[test]
    fn image_length_parses_units() {
        assert_eq!(parse_image_length("50%"), Some(ImageLength::Percent(0.5)));
        assert_eq!(
            parse_image_length("200px"),
            Some(ImageLength::Pixels(200.0))
        );
        // A bare number is pixels; whitespace is tolerated.
        assert_eq!(parse_image_length("200"), Some(ImageLength::Pixels(200.0)));
        assert_eq!(
            parse_image_length(" 100% "),
            Some(ImageLength::Percent(1.0))
        );
        // Units GPUI cannot lay out, and junk, are rejected.
        assert_eq!(parse_image_length("4em"), None);
        assert_eq!(parse_image_length("wide"), None);
        assert_eq!(parse_image_length(""), None);
    }

    #[test]
    fn image_presets_map_to_widths() {
        assert_eq!(ImagePreset::Small.width_token(), Some("30%"));
        assert_eq!(ImagePreset::Half.width_token(), Some("50%"));
        assert_eq!(ImagePreset::Full.width_token(), Some("100%"));
        assert_eq!(ImagePreset::Auto.width_token(), None);

        let half = parse_image_size("w:50%");
        assert_eq!(ImagePreset::from_size(&half), ImagePreset::Half);
        assert_eq!(
            ImagePreset::from_size(&parse_image_size("w:200px")),
            ImagePreset::Auto,
            "a hand-typed size is not a preset"
        );
    }

    #[test]
    fn image_at_offset_finds_the_enclosing_image() {
        let body = "before ![cat w:50%](assets/cat.png) after";
        let url_start = body.find("assets/cat.png").unwrap();

        let found = image_at_offset(body, url_start).unwrap();
        assert_eq!(found.url, "assets/cat.png");
        assert_eq!(found.alt, "cat w:50%");
        assert_eq!(found.size.width.as_deref(), Some("50%"));
        assert_eq!(&body[found.range.clone()], "![cat w:50%](assets/cat.png)");
        // Alt and URL ranges point at the right substrings.
        assert_eq!(&body[found.alt_range.clone()], "cat w:50%");
        assert_eq!(&body[found.url_range.clone()], "assets/cat.png");

        // Outside the image there is none.
        assert!(image_at_offset(body, 0).is_none());
        assert!(image_at_offset("plain text", 3).is_none());
    }

    #[test]
    fn extract_title_finds_and_decodes_the_title() {
        let html = "<html><head><TITLE lang=\"en\">Hello &amp; World</TITLE></head></html>";
        assert_eq!(extract_title(html).as_deref(), Some("Hello & World"));

        // Numeric entities, whitespace collapse, and a missing title.
        assert_eq!(
            extract_title("<title>  a\n  b &#8212; c </title>").as_deref(),
            Some("a b — c")
        );
        assert_eq!(extract_title("<p>no title</p>"), None);
        assert_eq!(extract_title("<title>   </title>"), None);
    }

    #[test]
    fn table_at_finds_the_block_from_any_row() {
        let body = "intro\n| a | b |\n| --- | --- |\n| c | d |\nafter";
        let header = body.find("| a").unwrap();
        let delimiter = body.find("| ---").unwrap();
        let row = body.find("| c").unwrap();

        for offset in [header, delimiter, row] {
            let table = table_at(body, offset).expect("offset is inside the table");
            assert_eq!(table.lines.len(), 3);
            assert!(table.lines[1].delimiter, "middle row is the delimiter");
            assert!(!table.lines[0].delimiter);
        }

        // Prose on either side is not part of the table.
        assert!(table_at(body, 0).is_none());
        assert!(table_at(body, body.len()).is_none());
    }

    #[test]
    fn split_row_cells_handles_escaped_pipes() {
        let line = "| a \\| b | c |";
        let ranges = split_row_cells(line);
        let cells: Vec<&str> = ranges.iter().map(|r| &line[r.start..r.end]).collect();
        assert_eq!(cells, vec![" a \\| b ", " c "]);
    }

    #[test]
    fn enter_in_a_table_appends_a_row_and_enters_the_first_cell() {
        let body = "| a | b |\n| --- | --- |\n| c | d |";
        let caret = body.find("| c").unwrap() + 3;
        let action = continuation_at(body, caret).expect("Enter inside a table is handled");
        let Continuation::Edit { range, text, caret } = action else {
            panic!("expected an Edit continuation, got {action:?}");
        };
        // The row is already sealed, so the edit is a pure insertion at its end.
        assert_eq!(range.start, body.len());
        assert_eq!(range.end, body.len());
        assert_eq!(text, "\n|  |  |");
        // Caret lands in the first cell of the new row.
        assert_eq!(caret, body.len() + 3);
    }

    #[test]
    fn enter_seals_an_open_row_before_adding_the_next_one() {
        // The row has no trailing pipe yet; Enter must close it first.
        let body = "| a | b |\n| --- | --- |\n| c | d";
        let caret = body.len();
        let action = continuation_at(body, caret).expect("Enter inside a table is handled");
        let Continuation::Edit { range, text, caret } = action else {
            panic!("expected an Edit continuation, got {action:?}");
        };
        assert_eq!(range.start, body.len());
        assert_eq!(text, "|\n|  |  |");
        // Caret sits in the first cell of the appended row.
        assert_eq!(caret, body.len() + 1 + 1 + 2);
    }

    #[test]
    fn enter_after_a_lone_header_builds_the_delimiter_for_its_columns() {
        // Three columns, still open: no trailing pipe, no delimiter row.
        let body = "| Name | Age | City";
        let caret = body.len();
        let action = continuation_at(body, caret).expect("a pipe header is handled");
        let Continuation::Edit { range, text, caret } = action else {
            panic!("expected an Edit continuation, got {action:?}");
        };
        assert_eq!(range.start, body.len());
        assert_eq!(range.end, body.len());
        // Trailing pipe, a three-column delimiter, then a blank three-cell row.
        assert_eq!(text, "|\n| --- | --- | --- |\n|  |  |  |");
        // Caret lands in the first cell of the blank body row: past the seal
        // pipe, the delimiter line, then the row's leading `| `.
        let row_start = body.len() + "|".len() + 1 + "| --- | --- | --- |".len() + 1;
        assert_eq!(caret, row_start + 2);
    }

    #[test]
    fn enter_after_a_header_counts_columns_from_the_pipes() {
        for (header, expected) in [
            ("| One |", "| --- |"),
            ("| One | Two |", "| --- | --- |"),
            ("| a | b | c | d |", "| --- | --- | --- | --- |"),
        ] {
            let action = continuation_at(header, header.len()).expect("header handled");
            let Continuation::Edit { text, .. } = action else {
                panic!("expected an Edit continuation");
            };
            assert_eq!(
                text,
                format!("\n{expected}\n{}", empty_row_text(expected.len()))
            );
        }
    }

    /// The blank body row matching a delimiter's column count, for tests.
    fn empty_row_text(delimiter_len: usize) -> String {
        let columns = delimiter_len / " --- |".len();
        let mut row = String::from("|");
        for _ in 0..columns {
            row.push_str("  |");
        }
        row
    }

    #[test]
    fn enter_on_prose_that_starts_without_a_pipe_is_not_a_table() {
        assert_eq!(continuation_at("just prose", 10), None);
        // A pipe mid-line, not at the start, is prose too.
        assert_eq!(continuation_at("value | other", 13), None);
    }

    #[test]
    fn the_table_enter_builds_a_block_that_parses_back_as_a_table() {
        // Apply the edit the way the editor would, then read it back.
        let header = "| Name | Age";
        let Continuation::Edit { text, .. } =
            continuation_at(header, header.len()).expect("header handled")
        else {
            panic!("expected an Edit continuation");
        };
        let body = format!("{header}{text}");
        let table = table_at(&body, 0).expect("the result is a table");
        assert_eq!(table.lines.len(), 3, "header, delimiter, one body row");
        assert!(table.lines[1].delimiter);
        assert!(!table.lines[0].delimiter);
        // Two columns everywhere, matching the header.
        for line in &table.lines {
            assert_eq!(line.cells.len(), 2, "row {:?}", &body[line.range.clone()]);
        }
    }

    #[test]
    fn scroll_fraction_maps_offset_to_a_ratio() {
        // Nothing to scroll: always the top.
        assert_eq!(scroll_fraction(0.0, 100.0, 100.0), 0.0);
        assert_eq!(scroll_fraction(-50.0, 100.0, 100.0), 0.0);
        // At the top.
        assert_eq!(scroll_fraction(0.0, 400.0, 100.0), 0.0);
        // Halfway down: scrollable range is 300, offset -150.
        assert!((scroll_fraction(-150.0, 400.0, 100.0) - 0.5).abs() < 1e-9);
        // At the bottom.
        assert!((scroll_fraction(-300.0, 400.0, 100.0) - 1.0).abs() < 1e-9);
        // Over-scrolled is clamped, never past 1.
        assert_eq!(scroll_fraction(-999.0, 400.0, 100.0), 1.0);
    }

    #[test]
    fn offset_for_fraction_is_the_inverse_of_scroll_fraction() {
        // Nothing to scroll: always the top.
        assert_eq!(offset_for_fraction(0.5, 100.0, 100.0), 0.0);
        // A fraction maps onto the scrollable range, negated like every offset.
        assert!((offset_for_fraction(0.5, 400.0, 100.0) + 150.0).abs() < 1e-9);
        assert_eq!(offset_for_fraction(1.0, 400.0, 100.0), -300.0);
        assert_eq!(offset_for_fraction(0.0, 400.0, 100.0), 0.0);
        // Clamped past the ends.
        assert_eq!(offset_for_fraction(2.0, 400.0, 100.0), -300.0);

        // Round-trip: offset → fraction → offset lands where it started.
        for offset in [0.0, -50.0, -150.0, -300.0] {
            let fraction = scroll_fraction(offset, 400.0, 100.0);
            let back = offset_for_fraction(fraction, 400.0, 100.0);
            assert!(
                (back - offset).abs() < 1e-9,
                "{offset} → {fraction} → {back}"
            );
        }
    }

    #[test]
    fn toggle_inline_marker_wraps_then_unwraps() {
        // Wrap a bare selection.
        let body = "Risiko";
        assert_eq!(
            toggle_inline_marker(body, 0..6, "**"),
            InlineEdit::Replace {
                range: 0..6,
                text: "**Risiko**".to_string(),
                selection: 2..8,
            }
        );

        // Toggling again on the inner text removes the markers (no stacking).
        assert_eq!(
            toggle_inline_marker("**Risiko**", 2..8, "**"),
            InlineEdit::Replace {
                range: 0..10,
                text: "Risiko".to_string(),
                selection: 0..6,
            }
        );

        // Selecting the whole wrapped run also unwraps it.
        assert_eq!(
            toggle_inline_marker("a **Risiko** b", 2..12, "**"),
            InlineEdit::Replace {
                range: 2..12,
                text: "Risiko".to_string(),
                selection: 2..8,
            }
        );
    }

    #[test]
    fn toggle_inline_marker_empty_selection_inserts_a_pair() {
        assert_eq!(
            toggle_inline_marker("", 0..0, "**"),
            InlineEdit::Insert {
                at: 0,
                text: "****".to_string(),
                caret: 2,
            }
        );
    }

    #[test]
    fn toggle_inline_marker_handles_each_marker() {
        // Italic, strike, and inline code all round-trip.
        for (marker, wrapped) in [("*", "*x*"), ("~~", "~~x~~"), ("`", "`x`")] {
            let InlineEdit::Replace {
                text, selection, ..
            } = toggle_inline_marker("x", 0..1, marker)
            else {
                panic!("expected a wrap");
            };
            assert_eq!(text, wrapped);
            assert_eq!(
                toggle_inline_marker(&text, selection, marker),
                InlineEdit::Replace {
                    range: 0..text.len(),
                    text: "x".to_string(),
                    selection: 0..1,
                }
            );
        }
    }

    #[test]
    fn toggling_italic_on_bold_wraps_instead_of_stripping_half() {
        // Selection is the inner `x` of `**x**`. Toggling `*` must not peel a
        // stray `*` off the `**` run; it wraps the inner `x`, so the result is
        // `***x***` (bold + italic) rather than a mangled `*x*`.
        let body = "**x**";
        let InlineEdit::Replace { range, text, .. } = toggle_inline_marker(body, 2..3, "*") else {
            panic!("expected a replace");
        };
        let applied = format!("{}{}{}", &body[..range.start], text, &body[range.end..]);
        assert_eq!(applied, "***x***");
    }

    #[test]
    fn tab_in_a_table_walks_cells_and_grows_past_the_last() {
        let body = "| a | b |\n| --- | --- |\n| c | d |";

        // From `a` (first header cell), Tab goes to `b`.
        let a_end = body.find("a").unwrap() + 1;
        let nav = table_tab(body, a_end, 1).expect("inside a table");
        assert_eq!(nav.text, "");
        // The caret lands at the end of `b`'s text.
        let b_end = body.find(" b").unwrap() + 2;
        assert_eq!(nav.caret, b_end);

        // From the last cell (`d`), Tab appends a new row.
        let d_end = body.rfind("d").unwrap() + 1;
        let nav = table_tab(body, d_end, 1).expect("inside a table");
        assert_eq!(nav.text, "\n|  |  |");
        assert_eq!(nav.caret, body.len() + 3);

        // Shift+Tab from `b` goes back to `a`.
        let b = body.find("b").unwrap();
        let nav = table_tab(body, b, -1).expect("inside a table");
        assert_eq!(nav.text, "");
        assert_eq!(nav.caret, a_end);
    }

    #[test]
    fn table_helpers_ignore_prose_and_fenced_code() {
        assert!(table_at("plain text", 3).is_none());
        assert!(table_tab("plain text", 3, 1).is_none());

        let fenced = "```\n| a | b |\n| - | - |\n```";
        // The lines look like a table but live in a code fence, so neither Enter
        // nor Tab may treat them as one.
        let inner = fenced.find("| a").unwrap() + 3;
        assert!(continuation_at(fenced, inner).is_none());
        assert!(table_tab(fenced, inner, 1).is_none());
    }
}
