//! Vault search: full-text (Tantivy), semantic (Turso vectors), hybrid (weighted RRF),
//! and the quick-switcher picker.

pub mod excerpt;
pub mod hybrid;
pub mod names;
pub mod picker;
pub mod semantic;
pub mod text;

use std::ops::Range;
use std::path::PathBuf;

/// Default maximum search results returned when no explicit limit is given.
pub const DEFAULT_SEARCH_LIMIT: usize = 25;
pub(crate) const SNIPPET_MAX_CHARS: usize = 140;

/// Search strategy used for a vault query.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SearchMode {
    /// Full-text keyword & fuzzy-prefix search via Tantivy.
    #[default]
    Text,
    /// Weighted Reciprocal Rank Fusion combining full-text and semantic search.
    Hybrid,
    /// Pure vector cosine-similarity search against the active embedding DB.
    Semantic,
}

#[derive(Clone, Debug)]
pub struct SearchHit {
    pub path: PathBuf,
    pub score: f32,
    pub snippet: String,
    pub highlights: Vec<Range<usize>>,
}

pub(crate) use text::TextSearchEngine as SearchEngine;

pub(crate) fn fallback_snippet(content: &str) -> (String, Vec<Range<usize>>) {
    let mut text: String = content
        .chars()
        .take(SNIPPET_MAX_CHARS)
        .map(flatten_whitespace)
        .collect();
    if text.chars().count() < content.chars().count() {
        text.push('…');
    }
    (text, Vec::new())
}

pub(crate) const fn flatten_whitespace(ch: char) -> char {
    match ch {
        '\n' | '\r' | '\t' => ' ',
        other => other,
    }
}
