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

/// Whether a line opens or closes a fenced code block (` ``` ` or `~~~`).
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

/// Finds the task checkbox that a byte offset sits on or next to.
///
/// Used when the pointer is over the editor: clicking anywhere on the line's
/// text should toggle that line's checkbox, so the offset only has to land on
/// the right line. Returns the marker's absolute range in `body` and its
/// current state.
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
    Some((start + span.start..start + span.end, checked))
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
    fn task_toggle_at_offset_finds_the_marker_on_the_clicked_line() {
        let body = "para\n\n- [ ] first\n- [x] second\n  + [ ] nested";

        // Anywhere on the third line toggles that line's marker.
        let (range, checked) = task_toggle_at_offset(body, body.find("first").unwrap()).unwrap();
        assert!(!checked);
        assert_eq!(&body[range], "[ ]");

        let (range, checked) = task_toggle_at_offset(body, body.find("second").unwrap()).unwrap();
        assert!(checked);
        assert_eq!(&body[range], "[x]");

        // An indented `+` bullet keeps the right range.
        let (range, checked) = task_toggle_at_offset(body, body.find("nested").unwrap()).unwrap();
        assert!(!checked);
        assert_eq!(&body[range], "[ ]");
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
}
