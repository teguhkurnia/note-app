//! Slash-command definitions and the trigger parser.
//!
//! The editor asks this module two things: *is the caret inside a `/query`?*
//! and *what does this command do to the text?* Both are pure functions, so
//! the menu's behaviour can be tested without a window.

/// What a command inserts or changes in the note body.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlashAction {
    /// Insert a line prefix at the caret, e.g. `- [ ] `.
    InsertText(&'static str),
    /// Wrap the current selection with a pair, or insert an empty pair.
    WrapSelection {
        open: &'static str,
        close: &'static str,
    },
    /// Insert a multi-line skeleton with the caret placed at `caret_offset`
    /// bytes into the inserted text.
    InsertSnippet {
        text: &'static str,
        caret_offset: usize,
    },
}

/// One entry in the slash menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SlashCommand {
    /// What the user types after `/`.
    pub name: &'static str,
    /// One line of help, shown next to the name.
    pub description: &'static str,
    /// Extra words that should match the filter without being displayed.
    pub keywords: &'static [&'static str],
    pub action: SlashAction,
}

impl SlashCommand {
    /// Whether this command matches a typed filter, ignoring case.
    ///
    /// An empty filter matches everything, so `/` alone shows the full list.
    pub fn matches(&self, query: &str) -> bool {
        let query = query.trim().to_ascii_lowercase();
        if query.is_empty() {
            return true;
        }
        self.name.to_ascii_lowercase().contains(&query)
            || self
                .keywords
                .iter()
                .any(|word| word.to_ascii_lowercase().contains(&query))
    }
}

/// Every command the menu offers, in display order.
pub const COMMANDS: &[SlashCommand] = &[
    SlashCommand {
        name: "heading",
        description: "Heading",
        keywords: &["h1", "h2", "title"],
        action: SlashAction::InsertText("# "),
    },
    SlashCommand {
        name: "task",
        description: "Task item",
        keywords: &["todo", "checkbox", "checklist"],
        action: SlashAction::InsertText("- [ ] "),
    },
    SlashCommand {
        name: "bullet",
        description: "Bulleted list",
        keywords: &["list", "unordered", "ul"],
        action: SlashAction::InsertText("- "),
    },
    SlashCommand {
        name: "number",
        description: "Numbered list",
        keywords: &["ordered", "ol", "numbered"],
        action: SlashAction::InsertText("1. "),
    },
    SlashCommand {
        name: "quote",
        description: "Quote",
        keywords: &["blockquote"],
        action: SlashAction::InsertText("> "),
    },
    SlashCommand {
        name: "code",
        description: "Code block",
        keywords: &["fence", "snippet"],
        action: SlashAction::InsertSnippet {
            text: "```\n\n```\n",
            // Inside the empty fence, ready to type.
            caret_offset: 4,
        },
    },
    SlashCommand {
        name: "divider",
        description: "Divider",
        keywords: &["rule", "hr", "separator", "line"],
        action: SlashAction::InsertText("---\n"),
    },
    SlashCommand {
        name: "bold",
        description: "Bold",
        keywords: &["strong"],
        action: SlashAction::WrapSelection {
            open: "**",
            close: "**",
        },
    },
    SlashCommand {
        name: "italic",
        description: "Italic",
        keywords: &["em", "emphasis"],
        action: SlashAction::WrapSelection {
            open: "*",
            close: "*",
        },
    },
    SlashCommand {
        name: "link",
        description: "Link",
        keywords: &["url", "href"],
        action: SlashAction::InsertSnippet {
            text: "[](url)",
            // Between the brackets, where the label goes.
            caret_offset: 1,
        },
    },
    SlashCommand {
        name: "table",
        description: "Table",
        keywords: &["grid", "columns"],
        action: SlashAction::InsertSnippet {
            text: "| Column | Column |\n| --- | --- |\n| Cell | Cell |\n",
            caret_offset: 2,
        },
    },
];

/// The commands matching a filter, in order.
pub fn filtered(query: &str) -> Vec<&'static SlashCommand> {
    COMMANDS.iter().filter(|cmd| cmd.matches(query)).collect()
}

/// A `/query` the caret sits in, with its place in the text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlashQuery {
    /// Byte offset of the `/`.
    pub start: usize,
    /// Byte offset just after the last typed character.
    pub end: usize,
    /// Text after the `/`, which may be empty.
    pub query: String,
}

impl SlashQuery {
    /// The range the command replaces, `/query` included.
    pub fn source_range(&self) -> std::ops::Range<usize> {
        self.start..self.end
    }
}

/// Finds the `/query` the caret at `caret` is typing, if any.
///
/// A trigger is only valid at the start of a line or after whitespace, so a
/// slash inside a URL or an inline path does not open the menu. The query may
/// contain letters, digits and `-`, and stops at the first space: the menu is
/// for one word, not for a sentence.
pub fn trigger_at(text: &str, caret: usize) -> Option<SlashQuery> {
    let caret = caret.min(text.len());

    // Walk back to the `/` that starts this word.
    let before = &text[..caret];
    let slash = before.rfind('/')?;

    // The query must not contain whitespace; a space means the trigger ended.
    let query = &text[slash + 1..caret];
    if query.chars().any(char::is_whitespace) {
        return None;
    }
    if !query
        .chars()
        .all(|c| c.is_alphanumeric() || c == '-' || c == '_')
    {
        return None;
    }

    // Only at a word boundary: line start, or preceded by whitespace.
    let preceding = before[..slash].chars().next_back();
    if preceding.is_some_and(|c| !c.is_whitespace()) {
        return None;
    }

    Some(SlashQuery {
        start: slash,
        end: caret,
        query: query.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trigger_opens_at_line_start_and_after_space() {
        assert_eq!(
            trigger_at("/", 1),
            Some(SlashQuery {
                start: 0,
                end: 1,
                query: String::new()
            })
        );

        let text = "note /tas";
        assert_eq!(
            trigger_at(text, text.len()),
            Some(SlashQuery {
                start: 5,
                end: 9,
                query: "tas".to_string()
            })
        );
    }

    #[test]
    fn trigger_closes_on_space_or_mid_word() {
        let text = "/task done";
        assert_eq!(trigger_at(text, text.len()), None, "space ends the query");
        assert_eq!(trigger_at("path/to", 7), None, "not at a word boundary");
        assert_eq!(trigger_at("no slash", 4), None);
    }

    #[test]
    fn caret_inside_the_query_uses_text_before_it() {
        let text = "/task";
        // Caret after "tas".
        let found = trigger_at(text, 4).unwrap();
        assert_eq!(found.query, "tas");
        assert_eq!(found.source_range(), 0..4);
    }

    #[test]
    fn filter_matches_name_and_keywords() {
        let todos = filtered("todo");
        assert_eq!(todos.len(), 1);
        assert_eq!(todos[0].name, "task");

        assert_eq!(filtered("").len(), COMMANDS.len());
        assert!(filtered("zzz").is_empty());
        // Case-insensitive.
        assert_eq!(filtered("BOLD")[0].name, "bold");
    }

    #[test]
    fn every_command_is_reachable_by_its_name() {
        for cmd in COMMANDS {
            assert!(
                filtered(cmd.name).iter().any(|c| c.name == cmd.name),
                "{} is not reachable by name",
                cmd.name
            );
        }
    }
}
