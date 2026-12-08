//! Language suggestions for a fenced code block.
//!
//! When the caret sits on the opening fence line — ` ```ru ` — the editor asks
//! this module for the languages that match, and inserting one only has to
//! rewrite the info string. The list is the broad syntect grammar set, which
//! covers far more languages than the editor's incremental tree-sitter
//! highlighter ships grammars for. That is deliberate: any of these names is a
//! valid fence token, so the suggestion stays useful even where the block is
//! not colourised.

use std::sync::OnceLock;

/// One suggested language: the string to write in the fence and a readable name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Language {
    /// Canonical token for the info string, e.g. `rust`.
    pub name: String,
    /// Human-readable title from the syntax definition, e.g. `Rust`.
    pub title: String,
}

/// Every known language, sorted by name and built once.
///
/// Loading the syntax set takes tens of milliseconds, so it is shared rather
/// than rebuilt per keystroke.
fn all() -> &'static [Language] {
    static LANGUAGES: OnceLock<Vec<Language>> = OnceLock::new();
    LANGUAGES.get_or_init(|| {
        let syntaxes = two_face::syntax::extra_newlines();
        let mut list: Vec<Language> = syntaxes
            .syntaxes()
            .iter()
            .filter(|syntax| {
                // Skip hidden/internal grammars and those without a usable name.
                !syntax.file_extensions.is_empty() || syntax.name.contains(' ')
            })
            .filter_map(|syntax| {
                let name = fence_token(&syntax.name)?;
                Some(Language {
                    name,
                    title: syntax.name.clone(),
                })
            })
            .collect();
        list.sort_by(|a, b| a.name.cmp(&b.name));
        list.dedup_by(|a, b| a.name == b.name);
        list
    })
}

/// Loads the language table ahead of the first keystroke.
///
/// Loading the syntax set costs tens of milliseconds, which shows up as lag the
/// first time a fence suggestion opens. Calling this during startup moves that
/// cost off the typing path.
pub fn warm_up() {
    let _ = all();
}

/// Turns a syntax title into the token people type in a fence.
///
/// syntect titles are display strings — `Bourne Again Shell (bash)`,
/// `AsciiDoc (Asciidoctor)`. The useful token is the short form: the alias in
/// parentheses when there is one, otherwise the title squeezed to one word.
fn fence_token(title: &str) -> Option<String> {
    let title = title.trim();

    // Prefer the parenthesised alias: `Bourne Again Shell (bash)` → `bash`.
    if let Some(open) = title.rfind('(')
        && let Some(close) = title[open..].find(')')
    {
        let alias = title[open + 1..open + close].trim();
        if !alias.is_empty() {
            return sanitize(alias);
        }
    }

    // Otherwise use the first word of the title: `Rust` → `rust`.
    sanitize(title.split_whitespace().next().unwrap_or(title))
}

/// Lowercases a candidate and rejects anything that cannot appear in a fence.
fn sanitize(candidate: &str) -> Option<String> {
    let token = candidate.trim().to_ascii_lowercase();
    if token.is_empty() || token.chars().any(|c| c.is_whitespace() || c == '`') {
        return None;
    }
    Some(token)
}

/// Short names people actually type, mapped onto a canonical token.
///
/// syntect names some languages for their file (`dockerfile`) or their formal
/// title, while everyone types `docker`, `ts`, `py`. These aliases make the
/// common spelling find the right entry.
const ALIASES: &[(&str, &str)] = &[
    ("docker", "dockerfile"),
    ("ts", "typescript"),
    ("js", "javascript"),
    ("jsx", "javascript"),
    ("tsx", "typescript"),
    ("py", "python"),
    ("rb", "ruby"),
    ("rs", "rust"),
    ("yml", "yaml"),
    ("md", "markdown"),
    ("sh", "shell-script"),
    ("cs", "c#"),
    ("cpp", "c++"),
    ("objc", "objective-c"),
    ("golang", "go"),
];

/// Languages matching a typed prefix, best match first.
///
/// An empty query returns the whole list, so ` ``` ` alone offers everything.
/// A name that starts with the query sorts ahead of one that only contains it.
pub fn matching(query: &str) -> Vec<Language> {
    let query = query.trim().to_ascii_lowercase();
    if query.is_empty() {
        return all().to_vec();
    }

    // An exact alias match wins outright, ahead of any partial name match.
    let alias_target = ALIASES
        .iter()
        .find(|(alias, _)| *alias == query)
        .map(|(_, target)| *target);

    let mut scored: Vec<(u8, &Language)> = all()
        .iter()
        .filter_map(|language| {
            let name = language.name.as_str();
            let title = language.title.to_ascii_lowercase();

            let rank = if Some(name) == alias_target {
                0
            } else if name.starts_with(&query) || title.starts_with(&query) {
                1
            } else if name.contains(&query) || title.contains(&query) {
                2
            } else {
                return None;
            };
            Some((rank, language))
        })
        .collect();

    scored.sort_by(|(rank_a, a), (rank_b, b)| rank_a.cmp(rank_b).then(a.name.cmp(&b.name)));
    scored.into_iter().map(|(_, l)| l.clone()).collect()
}

/// An open code fence whose info string the caret is typing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FenceQuery {
    /// Byte range of the typed info string (after the backticks), which the
    /// chosen language replaces.
    pub start: usize,
    pub end: usize,
    /// What has been typed so far, possibly empty.
    pub query: String,
}

impl FenceQuery {
    pub fn source_range(&self) -> std::ops::Range<usize> {
        self.start..self.end
    }
}

/// Detects an opening fence line the caret is typing a language into.
///
/// Only the *opening* fence counts: a closing fence (` ``` ` on its own) must
/// not open the menu, or it would reappear every time a block ends. The fence
/// also has to be at the start of its line, and the info string cannot contain
/// whitespace — one word, like the slash menu.
pub fn fence_at(text: &str, caret: usize) -> Option<FenceQuery> {
    let caret = caret.min(text.len());

    let line_start = text[..caret].rfind('\n').map_or(0, |i| i + 1);
    let line = &text[line_start..caret];

    // A fence is a run of at least three backticks or tildes at line start.
    let fence_char = line.chars().next().filter(|c| *c == '`' || *c == '~')?;
    let fence_len = line.chars().take_while(|c| *c == fence_char).count();
    if fence_len < 3 {
        return None;
    }

    let rest = &line[fence_len..];
    let info_start = line_start + fence_len + (rest.len() - rest.trim_start().len());
    let query = text[info_start..caret].to_string();

    // One word only: a space after the language means the info string is done.
    if query.chars().any(char::is_whitespace) {
        return None;
    }

    Some(FenceQuery {
        start: info_start,
        end: caret,
        query,
    })
}

/// How to finish a fence once a language is chosen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FenceCompletion {
    /// The text that replaces the typed info string.
    pub text: String,
    /// Caret position after the edit, as an absolute byte offset.
    pub caret: usize,
}

/// Completes a fence with `language`, optionally adding the closing fence.
///
/// Choosing a language on an opening fence that has nothing after it inserts
/// the language and, when the block is not already closed, a body line and the
/// closing fence with the caret between them — so the user can type straight
/// into the block. If the line already has content, or a closing fence exists
/// below, only the language is written.
pub fn complete_fence(text: &str, query: &FenceQuery, language: &str) -> FenceCompletion {
    let caret_after_name = query.start + language.len();

    let line_end = text[query.end..]
        .find('\n')
        .map_or(text.len(), |i| query.end + i);
    let trailing = &text[query.end..line_end];

    // Text after the caret on the fence line means the info string is still
    // being edited; completing it would move that text, so leave it alone.
    if !trailing.trim().is_empty() {
        return FenceCompletion {
            text: language.to_string(),
            caret: caret_after_name,
        };
    }

    if closing_fence_follows(text, line_end) {
        return FenceCompletion {
            text: language.to_string(),
            caret: caret_after_name,
        };
    }

    FenceCompletion {
        // A blank body line, then the closing fence.
        text: format!("{language}\n\n```"),
        // Land on the body line, ready to type.
        caret: caret_after_name + 1,
    }
}

/// Whether any later line opens with a fence, which would close this block.
fn closing_fence_follows(text: &str, from: usize) -> bool {
    text[from.min(text.len())..].lines().any(|line| {
        let trimmed = line.trim_start();
        trimmed.starts_with("```") || trimmed.starts_with("~~~")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fence_opens_on_the_info_string() {
        let text = "```ru";
        let found = fence_at(text, text.len()).unwrap();
        assert_eq!(found.query, "ru");
        assert_eq!(found.source_range(), 3..5);
    }

    #[test]
    fn fence_with_space_before_language_still_anchors_the_token() {
        let text = "``` rust";
        let found = fence_at(text, text.len()).unwrap();
        assert_eq!(found.query, "rust");
        assert_eq!(found.source_range(), 4..8);
    }

    #[test]
    fn closing_fence_and_plain_text_do_not_open_it() {
        assert_eq!(fence_at("```", 3).unwrap().query, "");
        // A fence inside a line is not an opening fence.
        assert_eq!(fence_at("text ```", 8), None);
        // Two backticks are inline code, not a fence.
        assert_eq!(fence_at("``ru", 4), None);
        // Typing past the language closes it.
        assert_eq!(fence_at("```rust extra", 13), None);
    }

    #[test]
    fn tilde_fences_are_recognised() {
        let text = "~~~py";
        assert_eq!(fence_at(text, text.len()).unwrap().query, "py");
    }

    #[test]
    fn matching_prefers_prefixes_then_sorts() {
        let rust = matching("rus");
        assert_eq!(rust.first().map(|l| l.name.as_str()), Some("rust"));

        // Empty query lists everything, and the list is not empty.
        assert!(matching("").len() > 50);
        // Unknown input yields nothing.
        assert!(matching("zzzznotalanguage").is_empty());
    }

    #[test]
    fn important_languages_are_present() {
        for name in [
            "rust",
            "python",
            "javascript",
            "typescript",
            "go",
            "json",
            "yaml",
            "sql",
            "html",
            "css",
            "c",
            "java",
            "ruby",
            "php",
            "swift",
            "kotlin",
            "xml",
            "toml",
            "markdown",
        ] {
            assert!(all().iter().any(|l| l.name == name), "missing {name}");
        }
    }

    #[test]
    fn list_size_is_sane() {
        assert!(all().len() > 50, "the syntax set should be broad");
    }

    #[test]
    fn aliases_resolve_to_the_expected_entry() {
        for (alias, expected) in [
            ("docker", "dockerfile"),
            ("ts", "typescript"),
            ("py", "python"),
        ] {
            let hits = matching(alias);
            assert_eq!(
                hits.first().map(|l| l.name.as_str()),
                Some(expected),
                "alias {alias} should rank {expected} first"
            );
        }
    }

    #[test]
    fn completion_closes_an_open_block() {
        let text = "```ru";
        let query = fence_at(text, text.len()).unwrap();
        let done = complete_fence(text, &query, "rust");

        assert_eq!(done.text, "rust\n\n```");
        // Caret sits at the start of the empty body line: after "```rust\n".
        // Fence is 3 bytes, the name 4, the newline 1.
        assert_eq!(done.caret, 8);
    }

    #[test]
    fn completion_skips_closing_when_one_already_follows() {
        let text = "```ru\n\n```";
        let query = fence_at(text, 5).unwrap();
        let done = complete_fence(text, &query, "rust");

        assert_eq!(done.text, "rust", "an existing closing fence is enough");
        assert_eq!(done.caret, 7);
    }

    #[test]
    fn completion_leaves_trailing_text_alone() {
        let text = "```ru title";
        let query = fence_at(text, 5).unwrap();
        let done = complete_fence(text, &query, "rust");

        assert_eq!(done.text, "rust");
    }

    #[test]
    fn every_suggested_token_survives_a_fence() {
        for language in all() {
            assert!(
                !language.name.chars().any(char::is_whitespace),
                "{} would break the fence",
                language.name
            );
        }
    }
}
