//! Emoji shortcode suggestions for `:name:` completion.
//!
//! Typing `:cactus` offers matching GitHub shortcodes; choosing one replaces the
//! typed text with the emoji character itself, so the note keeps plain text and
//! any Markdown viewer shows the glyph.

use std::cell::RefCell;
use std::sync::OnceLock;

/// One emoji suggestion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmojiSuggestion {
    /// Shortcode without colons, e.g. `cactus`.
    pub shortcode: String,
    /// The glyph that replaces the typed trigger, e.g. `🌵`.
    pub glyph: String,
    /// Human-readable name from the Unicode data.
    pub name: String,
    /// Name lowercased once at load, so matching never allocates per keystroke.
    name_lower: String,
}

/// Every emoji that has a shortcode, sorted by shortcode.
fn all() -> &'static [EmojiSuggestion] {
    static EMOJI: OnceLock<Vec<EmojiSuggestion>> = OnceLock::new();
    EMOJI.get_or_init(|| {
        let mut list: Vec<EmojiSuggestion> = emojis::iter()
            .filter_map(|emoji| {
                // Only emoji with a shortcode can be typed as `:name:`.
                let shortcode = emoji.shortcode()?;
                Some(EmojiSuggestion {
                    shortcode: shortcode.to_string(),
                    glyph: emoji.as_str().to_string(),
                    name: emoji.name().to_string(),
                    name_lower: emoji.name().to_ascii_lowercase(),
                })
            })
            .collect();
        list.sort_by(|a, b| a.shortcode.cmp(&b.shortcode));
        list.dedup_by(|a, b| a.shortcode == b.shortcode);
        list
    })
}

/// Loads the emoji table ahead of the first keystroke.
///
/// Building it costs a couple of milliseconds, which is visible as lag the first
/// time the menu opens. Calling this during startup moves that cost off the
/// typing path.
pub fn warm_up() {
    let _ = all();
}

thread_local! {
    /// Last query and its result.
    ///
    /// Typing `:cactus` runs five queries that mostly repeat work, and the list
    /// is small enough that re-scanning on every keystroke is the visible cost.
    /// Only the newest query is kept: the result is index-based, so it stays
    /// valid for the lifetime of the table.
    static LAST: RefCell<Option<(String, Vec<&'static EmojiSuggestion>)>> =
        const { RefCell::new(None) };
}

/// Emoji whose shortcode matches a typed prefix, best match first.
///
/// A prefix match ranks ahead of one that only contains the query, and an exact
/// match ranks ahead of both, so `:cactus` puts `cactus` first.
pub fn matching(query: &str) -> Vec<&'static EmojiSuggestion> {
    let query = query.trim().to_ascii_lowercase();
    if query.is_empty() {
        return Vec::new();
    }

    // The same query again — an unrelated redraw re-checking the same text — is
    // answered from the cache. Narrowing a previous *shorter* query is tempting
    // but wrong: its result was already cut to `MAX_SUGGESTIONS`, so filtering
    // it can drop matches a full scan would have found.
    if let Some(hit) = LAST.with_borrow(|last| {
        last.as_ref()
            .filter(|(cached, _)| cached == &query)
            .map(|(_, hits)| hits.clone())
    }) {
        return hit;
    }

    // Every emoji is considered: a substring query must still reach matches
    // whose shortcode does not start with it (`:act` finds `cactus`), so a
    // prefix index would be wrong here. The scan is cheap because the list is
    // sorted and each entry only does a few byte comparisons.
    let mut scored: Vec<(u8, &EmojiSuggestion)> = Vec::with_capacity(MAX_SUGGESTIONS);
    for emoji in all() {
        let code = emoji.shortcode.as_str();

        // Rank 0 and 1 need no substring search, which is the common case for a
        // prefix query; `contains` is only reached for the rest.
        let rank = if code == query {
            0
        } else if code.starts_with(&query) {
            1
        } else if code.contains(&query) {
            2
        } else if emoji.name_lower.contains(&query) {
            3
        } else {
            continue;
        };
        scored.push((rank, emoji));
    }

    // Only the top rows are shown, so a full sort is wasted work: selecting the
    // best `MAX_SUGGESTIONS` is linear, and a short sort of that subset fixes
    // their order.
    if scored.len() > MAX_SUGGESTIONS {
        scored.select_nth_unstable_by(MAX_SUGGESTIONS - 1, |(rank_a, a), (rank_b, b)| {
            rank_a.cmp(rank_b).then(a.shortcode.cmp(&b.shortcode))
        });
        scored.truncate(MAX_SUGGESTIONS);
    }
    scored
        .sort_by(|(rank_a, a), (rank_b, b)| rank_a.cmp(rank_b).then(a.shortcode.cmp(&b.shortcode)));
    let hits: Vec<&'static EmojiSuggestion> = scored.into_iter().map(|(_, e)| e).collect();
    LAST.with_borrow_mut(|last| *last = Some((query, hits.clone())));
    hits
}

/// A `:query` the caret is typing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmojiQuery {
    /// Byte offset of the leading `:`.
    pub start: usize,
    /// Byte offset just after the typed text.
    pub end: usize,
    /// Text after the colon, which may be empty.
    pub query: String,
}

impl EmojiQuery {
    pub fn source_range(&self) -> std::ops::Range<usize> {
        self.start..self.end
    }

    /// The full trigger including the colons, e.g. `:cactus:`.
    pub fn trigger(&self) -> String {
        format!(":{}", self.query)
    }
}

/// How many characters must follow the colon before the menu opens.
pub const MIN_QUERY_CHARS: usize = 2;

/// Most suggestions returned for one query.
///
/// The popup shows a handful of rows at a time, so returning every match only
/// costs time building elements nobody sees: `:ca` alone matches over a hundred
/// shortcodes. The cap keeps a keystroke cheap and the list scannable.
pub const MAX_SUGGESTIONS: usize = 24;

/// Detects a `:query` the caret is typing.
///
/// Only opened at a word boundary, so a time (`10:30`) or a URL scheme does not
/// trigger it. At least [`MIN_QUERY_CHARS`] characters must be typed: a single
/// letter matches too many shortcodes to be useful.
pub fn trigger_at(text: &str, caret: usize) -> Option<EmojiQuery> {
    let caret = caret.min(text.len());
    let before = &text[..caret];

    let colon = before.rfind(':')?;
    let query = &before[colon + 1..caret];

    // Two characters minimum. One letter matches hundreds of shortcodes, so the
    // popup would open on the first keystroke and distract more than it helps.
    if query.chars().count() < MIN_QUERY_CHARS {
        return None;
    }
    // One word: a space ends the trigger.
    if query.chars().any(char::is_whitespace) {
        return None;
    }
    if !query
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '+')
    {
        return None;
    }

    // Word boundary before the colon: line start or whitespace. This keeps
    // `10:30` and `https://` from opening the menu.
    let preceding = before[..colon].chars().next_back();
    if preceding.is_some_and(|c| !c.is_whitespace() && c != '(' && c != '[') {
        return None;
    }

    Some(EmojiQuery {
        start: colon,
        end: caret,
        query: query.to_string(),
    })
}

/// What choosing an emoji replaces the trigger with.
///
/// Emoji are written as the glyph plus a trailing space, which is what readers
/// expect and what keeps the next word separated.
pub fn completion_text(glyph: &str) -> String {
    format!("{glyph} ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trigger_opens_after_whitespace() {
        let text = "hi :cactus";
        let found = trigger_at(text, text.len()).unwrap();
        assert_eq!(found.query, "cactus");
        assert_eq!(found.source_range(), 3..10);
    }

    #[test]
    fn trigger_requires_a_word_boundary() {
        // Time and URL schemes must not trigger.
        assert_eq!(trigger_at("10:30", 5), None);
        assert_eq!(trigger_at("https://x", 9), None);
        // After an opening bracket is fine.
        assert!(trigger_at("(:smile", 7).is_some());
    }

    #[test]
    fn bare_colon_and_spaces_do_not_open_it() {
        assert_eq!(trigger_at(":", 1), None);
        assert_eq!(trigger_at(":two words", 10), None);
    }

    #[test]
    fn a_single_letter_is_not_enough() {
        assert_eq!(trigger_at(":c", 2), None, "one letter is too broad");
        assert!(trigger_at(":ca", 3).is_some(), "two letters open it");
    }

    #[test]
    fn matching_ranks_exact_then_prefix() {
        let hits = matching("cactus");
        assert_eq!(hits.first().map(|e| e.shortcode.as_str()), Some("cactus"));
        assert_eq!(hits.first().map(|e| e.glyph.as_str()), Some("🌵"));
    }

    #[test]
    fn empty_query_lists_nothing() {
        assert!(matching("").is_empty());
    }

    #[test]
    fn unknown_query_has_no_matches() {
        assert!(matching("zzznotanemoji").is_empty());
    }

    #[test]
    fn completion_is_glyph_plus_space() {
        assert_eq!(completion_text("🌵"), "🌵 ");
    }

    #[test]
    fn results_are_capped() {
        // A broad query would otherwise return well over a hundred rows.
        assert!(matching("ca").len() <= MAX_SUGGESTIONS);
    }

    #[test]
    fn the_catalog_is_reasonably_large() {
        assert!(all().len() > 1000, "expected the full gemoji set");
    }
}
