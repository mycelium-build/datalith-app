//! Full-text keyword search backed by Tantivy.

pub(crate) mod index;
mod query;

use std::ops::Range;
use std::path::{Path, PathBuf};

use anyhow::Result;
use tantivy::snippet::SnippetGenerator;
use tantivy::{TantivyDocument, collector::TopDocs, schema::Value};

use datalith_core::file_types::RegisteredFileTypes;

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
        let query = build_query(
            query_str,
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn interrupted_first_creation_recovers_and_keeps_the_published_index() -> Result<()> {
        let root =
            std::env::temp_dir().join(format!("index-create-{:032x}", rand::random::<u128>()));
        let dir = crate::environment::vault_dir(&root)?.join("search_index");
        fs::create_dir_all(&dir)?;
        // Tantivy registers meta.json in the manifest before publishing it.
        fs::write(dir.join(".managed.json"), br#"["meta.json"]"#)?;
        let open = || {
            TextSearchEngine::open_existing(
                &root,
                datalith_core::file_types::registered_file_types(),
            )
        };
        let note = root.join("note.md");
        fs::write(&note, "orchard")?;
        open()?.indexer.apply(&[], &[note])?;
        anyhow::ensure!(
            open()?.search("orchard", 1).len() == 1,
            "Missing note after reopening"
        );
        fs::remove_dir_all(root)?;
        Ok(())
    }
}
