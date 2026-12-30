//! Full-text keyword search backed by Tantivy.

pub(crate) mod index;
mod query;

use std::ops::Range;
use std::path::{Path, PathBuf};

use anyhow::Result;
use tantivy::snippet::SnippetGenerator;
use tantivy::{TantivyDocument, collector::TopDocs, schema::Value};

use datalith_core::file_types::RegisteredFileTypes;

use crate::path::file_title;

use super::{SNIPPET_MAX_CHARS, SearchHit, fallback_snippet, flatten_whitespace};
use index::Indexer;
use query::build_query;

pub(crate) struct TextSearchEngine {
    pub(crate) indexer: Indexer,
}

impl TextSearchEngine {
    pub(crate) fn open_existing(root: &Path, file_types: RegisteredFileTypes) -> Result<Self> {
        let indexer = Indexer::open_existing(root, file_types)?;
        Ok(Self { indexer })
    }

    #[must_use]
    pub(crate) fn search(&self, query_str: &str, limit: usize) -> Vec<SearchHit> {
        if limit == 0 {
            return Vec::new();
        }
        let Ok(reader) = self.indexer.index.reader() else {
            return Vec::new();
        };
        let searcher = reader.searcher();
        // Images and bases are indexed without their extension.
        let query_str = query_str
            .split_whitespace()
            .map(|word| {
                let path = Path::new(word);
                if self.indexer.file_types.is_tracked(path) {
                    file_title(path)
                } else {
                    word.to_owned()
                }
            })
            .collect::<Vec<_>>()
            .join(" ");
        let query = build_query(
            &query_str,
            &searcher,
            self.indexer.name_field,
            self.indexer.content_field,
        );
        let snippet_generator =
            SnippetGenerator::create(&searcher, query.as_ref(), self.indexer.content_field)
                .ok()
                .map(|mut generator| {
                    generator.set_max_num_chars(SNIPPET_MAX_CHARS);
                    generator
                });
        let Ok(top_docs) = searcher.search(&query, &TopDocs::with_limit(limit).order_by_score())
        else {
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
    let prefix = if fragment_start > 0 { "…" } else { "" };
    let suffix = if fragment_end < content.len() {
        "…"
    } else {
        ""
    };
    let shift = prefix.len();

    let mut text = String::with_capacity(
        prefix
            .len()
            .saturating_add(fragment.len())
            .saturating_add(suffix.len()),
    );
    text.push_str(prefix);
    text.extend(fragment.chars().map(flatten_whitespace));
    text.push_str(suffix);

    let highlights = snippet
        .highlighted()
        .iter()
        .map(|range| range.start.saturating_add(shift)..range.end.saturating_add(shift))
        .collect();
    (text, highlights)
}
