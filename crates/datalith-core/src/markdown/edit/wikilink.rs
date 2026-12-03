//! The `[[wiki link]]` being typed at the caret, and the rules of its suggestions.
//!
//! Moved from `datalith-ui/src/editors/markdown/wikilink.rs`; the desktop popup and the mobile
//! keyboard bar both use them (architecture §11, decision 7).

use std::ops::Range;
use std::time::Duration;

use super::EditPlan;

/// Suggestions start once the query has this many characters.
pub const MIN_QUERY_CHARS: usize = 3;
/// The most suggestions asked from the catalog.
pub const MAX_SUGGESTIONS: usize = 16;
/// How long typing must pause before suggestions are queried.
pub const SUGGESTION_DEBOUNCE: Duration = Duration::from_millis(50);

/// A wiki link being typed: its query and the range a suggestion replaces.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WikiLink {
    /// The text after `[[`, trimmed.
    pub query: String,
    /// From `[[` to the caret, or past a `]]` right after the caret.
    pub range: Range<usize>,
}

impl WikiLink {
    /// Whether the query is long enough to suggest targets ([`MIN_QUERY_CHARS`]).
    #[must_use]
    pub fn suggests(&self) -> bool {
        self.query.chars().count() >= MIN_QUERY_CHARS
    }
}

/// The wiki link being typed at byte `offset`: a `[[` earlier on the line, not closed, and
/// without `|` or `#` after it. Its range ends after a `]]` that follows the caret.
#[must_use]
pub fn wiki_link_at(text: &str, offset: usize) -> Option<WikiLink> {
    if offset > text.len() || !text.is_char_boundary(offset) {
        return None;
    }

    let line_start = super::line_start(text, offset);
    let before = text.get(line_start..offset)?;
    let open_index = before.rfind("[[")?;
    let query = before.get(open_index.saturating_add(2)..)?;

    // A closed link or a link that already points at an anchor or label is not being edited any more.
    if query.contains("]]") || query.contains(['|', '#']) {
        return None;
    }

    let replace_start = line_start.checked_add(open_index)?;
    let after_end = text.len().min(offset.saturating_add(2));
    let replace_end = if text.get(offset..after_end) == Some("]]") {
        offset.saturating_add(2)
    } else {
        offset
    };

    Some(WikiLink {
        query: query.trim().to_string(),
        range: replace_start..replace_end,
    })
}

/// The wiki link at a caret whose query is long enough for suggestions. `None` for a selection.
#[must_use]
pub fn suggestion_context(text: &str, selection: &Range<usize>) -> Option<WikiLink> {
    if !selection.is_empty() {
        return None;
    }
    wiki_link_at(text, selection.start).filter(WikiLink::suggests)
}

/// Accepting a suggestion: `[[target]]` replaces the link, and the caret goes after it.
#[must_use]
pub fn accept(link: &WikiLink, target: &str) -> EditPlan {
    let replacement = format!("[[{target}]]");
    let caret = link.range.start.saturating_add(replacement.len());
    EditPlan::single(link.range.clone(), replacement, caret..caret)
}

/// The folder part and the name part of a query, as the suggestions highlight them: the last
/// folder before the last `/`, and what follows it.
#[must_use]
pub fn query_parts(query: &str) -> (Option<&str>, &str) {
    query
        .rsplit_once('/')
        .map_or((None, query), |(folder, name)| {
            (Some(folder.rsplit('/').next().unwrap_or(folder)), name)
        })
}

/// The first case-insensitive match of `needle` (trimmed) in `text`, as a byte range.
#[must_use]
pub fn highlight_in(text: &str, needle: &str) -> Option<Range<usize>> {
    let needle = needle.trim();
    if needle.is_empty() {
        return None;
    }

    let needle_folded = needle.to_lowercase();
    let needle_len = needle.chars().count();
    text.char_indices().find_map(|(start, _)| {
        let end = text
            .get(start..)?
            .char_indices()
            .nth(needle_len)
            .map_or(text.len(), |(offset, _)| start.saturating_add(offset));
        let candidate = text.get(start..end)?;
        (candidate.to_lowercase() == needle_folded).then_some(start..end)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_is_found_until_it_is_closed_or_labelled() {
        let link = wiki_link_at("see [[Alp]] now", 9).unwrap();
        assert_eq!(link.query, "Alp");
        assert_eq!(link.range, 4..11);
        assert_eq!(wiki_link_at("[[a]] b", 7), None);
        assert_eq!(wiki_link_at("[[a|b", 5), None);
        assert_eq!(wiki_link_at("[[a#b", 5), None);
        assert_eq!(wiki_link_at("[[ab\ncd", 7), None);
        assert_eq!(wiki_link_at("[[é", 3), None);
    }

    #[test]
    fn query_parts_and_highlights() {
        assert_eq!(query_parts("a/b/Note"), (Some("b"), "Note"));
        assert_eq!(query_parts("Note"), (None, "Note"));
        assert_eq!(highlight_in("Ünïcode Note", "note"), Some(10..14));
        assert_eq!(highlight_in("Note", "  "), None);
    }
}
