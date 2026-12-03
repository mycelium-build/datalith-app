mod index;
pub mod picker;
pub mod presentation;
mod query;
mod statistics;

use index::Indexer;
use query::build_query;
use statistics::{LiveStatistics, TokenCounts};
use tantivy::query::Bm25StatisticsProvider;

use std::ops::Range;
use std::path::{Path, PathBuf};

use anyhow::Result;
use tantivy::snippet::SnippetGenerator;
use tantivy::{TantivyDocument, collector::TopDocs, schema::Value};

use datalith_core::file_types::RegisteredFileTypes;

const MAX_SEARCH_RESULTS: usize = 25;
const SNIPPET_MAX_CHARS: usize = 140;

#[derive(Clone, Debug)]
pub struct SearchHit {
    pub path: PathBuf,
    pub score: f32,
    pub snippet: String,
    pub highlights: Vec<Range<usize>>,
}

pub(crate) struct SearchEngine {
    pub(crate) indexer: Indexer,
    provider_counts: Option<TokenCounts>,
}

impl SearchEngine {
    pub(crate) fn open_existing(root: &Path, file_types: RegisteredFileTypes) -> Result<Self> {
        let indexer = Indexer::open_existing(root, file_types)?;
        Ok(Self {
            indexer,
            provider_counts: crate::source::is_provider(root).then(TokenCounts::default),
        })
    }

    #[must_use]
    pub(crate) fn search(&self, query_str: &str) -> Vec<SearchHit> {
        let Ok(reader) = self.indexer.index.reader() else {
            return Vec::new();
        };
        let searcher = reader.searcher();
        let live = self.provider_counts.as_ref().map(|counts| LiveStatistics {
            searcher: &searcher,
            counts,
        });
        let stats = live.as_ref().map(|s| -> &dyn Bm25StatisticsProvider { s });
        let query = build_query(
            query_str,
            &searcher,
            self.indexer.name_field,
            self.indexer.content_field,
            stats,
        );
        let snippet_generator =
            SnippetGenerator::create(&searcher, query.as_ref(), self.indexer.content_field)
                .ok()
                .map(|mut generator| {
                    generator.set_max_num_chars(SNIPPET_MAX_CHARS);
                    generator
                });
        let Ok(top_docs) = searcher.search_with_statistics_provider(
            &query,
            &TopDocs::with_limit(MAX_SEARCH_RESULTS).order_by_score(),
            stats.unwrap_or(&searcher),
        ) else {
            return Vec::new();
        };

        let mut results = Vec::new();
        for (score, doc_address) in top_docs {
            if let Ok(doc) = searcher.doc::<TantivyDocument>(doc_address)
                && let Some(path) = doc
                    .get_first(self.indexer.path_field)
                    .and_then(|v| v.as_str())
                    .map(PathBuf::from)
            {
                let content = doc
                    .get_first(self.indexer.content_field)
                    .and_then(|v| v.as_str())
                    .unwrap_or_default();
                let (snippet, highlights) = snippet_generator.as_ref().map_or_else(
                    || fallback_snippet(content),
                    |generator| snippet_from_doc(generator, &doc, content),
                );
                results.push(SearchHit {
                    path,
                    score,
                    snippet,
                    highlights,
                });
            }
        }
        results
    }
}

fn snippet_from_doc(
    generator: &SnippetGenerator,
    doc: &TantivyDocument,
    content: &str,
) -> (String, Vec<Range<usize>>) {
    let snippet = generator.snippet_from_doc(doc);
    let fragment = snippet.fragment();
    if fragment.is_empty() {
        return fallback_snippet(content);
    }

    let Some(fragment_start) = content.find(fragment) else {
        return fallback_snippet(content);
    };
    let fragment_end = fragment_start.saturating_add(fragment.len());
    let highlights: Vec<Range<usize>> = snippet
        .highlighted()
        .iter()
        .map(|r| r.start.saturating_add(fragment_start)..r.end.saturating_add(fragment_start))
        .collect();
    excerpt(content, fragment_start..fragment_end, &highlights)
}

/// Bytes of text kept before the first matching word: a list shows an
/// excerpt in two lines, and the match must be in them.
const LEAD_IN: usize = 40;

/// The excerpt of `content` within `fragment` that shows its first match:
/// it starts at most [`LEAD_IN`] bytes before it, at a word, and after the
/// front matter unless the match is a property. `highlights` are byte ranges
/// of `content`; the returned ones are ranges of the excerpt.
fn excerpt(
    content: &str,
    fragment: Range<usize>,
    highlights: &[Range<usize>],
) -> (String, Vec<Range<usize>>) {
    let body = content
        .len()
        .saturating_sub(without_frontmatter(content).len());
    let mut start = fragment.start;
    if let Some(first) = highlights.first().map(|r| r.start) {
        if body <= first {
            start = start.max(body);
        }
        if first.saturating_sub(start) > LEAD_IN {
            let mut cut = first.saturating_sub(LEAD_IN);
            while !content.is_char_boundary(cut) {
                cut = cut.saturating_add(1);
            }
            start = content
                .get(cut..first)
                .and_then(|lead| lead.find(char::is_whitespace))
                .map_or(cut, |space| cut.saturating_add(space));
        }
    }
    let Some(rest) = content.get(start..fragment.end) else {
        return fallback_snippet(content);
    };
    let trimmed = rest.trim_start();
    start = start.saturating_add(rest.len().saturating_sub(trimmed.len()));

    let prefix = if start > 0 { "…" } else { "" };
    let suffix = if fragment.end < content.len() {
        "…"
    } else {
        ""
    };
    let mut text = String::with_capacity(
        prefix
            .len()
            .saturating_add(trimmed.len())
            .saturating_add(suffix.len()),
    );
    text.push_str(prefix);
    // One byte for one byte, so the ranges still match.
    text.extend(trimmed.chars().map(flatten_whitespace));
    text.push_str(suffix);

    let highlights = highlights
        .iter()
        .filter(|r| r.start >= start && r.end <= fragment.end)
        .map(|r| {
            let shift = |at: usize| at.saturating_sub(start).saturating_add(prefix.len());
            shift(r.start)..shift(r.end)
        })
        .collect();
    (text, highlights)
}

/// The opening of a document when no word of the query is in its text: the
/// prose after any YAML front matter, which reads as raw properties.
fn fallback_snippet(content: &str) -> (String, Vec<Range<usize>>) {
    let content = without_frontmatter(content).trim_start();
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

/// `content` after a leading `---` … `---` block.
fn without_frontmatter(content: &str) -> &str {
    let Some(rest) = content
        .strip_prefix("---\n")
        .or_else(|| content.strip_prefix("---\r\n"))
    else {
        return content;
    };
    let mut offset: usize = 0;
    for line in rest.split_inclusive('\n') {
        offset = offset.saturating_add(line.len());
        if line.trim_end() == "---" {
            return rest.get(offset..).unwrap_or_default();
        }
    }
    content
}

const fn flatten_whitespace(ch: char) -> char {
    match ch {
        '\n' | '\r' | '\t' => ' ',
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fallback_excerpt_skips_the_front_matter() {
        let note = "---\ntitle: Reading Queue\nstatus: done\n---\n\nAn essay on attention.\n";
        assert_eq!(fallback_snippet(note).0, "An essay on attention. ");
        assert_eq!(fallback_snippet("Plain text").0, "Plain text");
        // An unclosed block is text, not properties.
        assert_eq!(fallback_snippet("---\nnot closed").0, "--- not closed");
    }

    fn shown(content: &str, word: &str) -> (String, String) {
        let at = content.find(word).unwrap_or_default();
        let found = Range {
            start: at,
            end: at.saturating_add(word.len()),
        };
        let (text, highlights) = excerpt(content, 0..content.len(), std::slice::from_ref(&found));
        let marked = highlights
            .first()
            .and_then(|r| text.get(r.clone()))
            .unwrap_or_default()
            .to_owned();
        (text, marked)
    }

    #[test]
    fn an_excerpt_starts_after_the_front_matter_and_near_its_match() {
        let note = "---\ntitle: Reading Queue\ntags:\n  - index\n---\n\nAn index note linking the library together.";
        let (text, marked) = shown(note, "library");
        assert_eq!(text, "…An index note linking the library together.");
        assert_eq!(marked, "library");

        let long = format!("{} the persimmon ripens.", "word ".repeat(30));
        let (text, marked) = shown(&long, "persimmon");
        assert!(text.starts_with('…') && text.len() < 60, "{text}");
        assert_eq!(marked, "persimmon");
    }

    #[test]
    fn a_match_in_a_property_keeps_the_front_matter() {
        let note = "---\ntags: library\n---\nBody.";
        let (text, marked) = shown(note, "library");
        assert!(text.starts_with("--- tags: library"), "{text}");
        assert_eq!(marked, "library");
    }
}
