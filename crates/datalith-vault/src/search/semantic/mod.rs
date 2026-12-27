//! Vector-based semantic search backed by per-model Turso vector databases.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use anyhow::Result;

use crate::vectors;

use super::{SNIPPET_MAX_CHARS, SearchHit, flatten_whitespace};

/// Oversampling factor so multi-chunk notes still yield `limit` distinct notes.
const CHUNK_OVERSAMPLE_FACTOR: usize = 4;
const MIN_CHUNK_CANDIDATES: usize = 20;

/// Search `store_id` for the closest notes to `query_vector`, filtering against `live_paths`
/// so deleted notes never appear even before debounced cleanup runs.
///
/// # Errors
///
/// Returns an error when the vector DB is missing, dimensions mismatch, or the query fails.
pub fn search<S: std::hash::BuildHasher>(
    vault_root: &Path,
    store_id: &str,
    live_paths: &HashSet<PathBuf, S>,
    query_vector: &[f32],
    limit: usize,
) -> Result<Vec<SearchHit>> {
    if limit == 0 {
        return Ok(Vec::new());
    }
    let chunk_limit = limit
        .saturating_mul(CHUNK_OVERSAMPLE_FACTOR)
        .max(MIN_CHUNK_CANDIDATES);
    let chunk_hits = vectors::search_store_chunks(vault_root, store_id, query_vector, chunk_limit)?;

    let mut seen_notes = HashSet::with_capacity(limit);
    let mut results = Vec::with_capacity(limit);
    for hit in chunk_hits {
        if !live_paths.contains(&hit.path) {
            continue;
        }
        if !seen_notes.insert(hit.path.clone()) {
            continue;
        }
        results.push(SearchHit {
            path: hit.path,
            score: hit.score,
            snippet: chunk_snippet(&hit.heading, &hit.content),
            highlights: Vec::new(),
        });
        if results.len() >= limit {
            break;
        }
    }
    Ok(results)
}

fn chunk_snippet(heading: &str, content: &str) -> String {
    let raw = if heading.is_empty() {
        content.to_string()
    } else {
        format!("{heading}: {content}")
    };
    let mut text: String = raw
        .chars()
        .take(SNIPPET_MAX_CHARS)
        .map(flatten_whitespace)
        .collect();
    if raw.chars().count() > SNIPPET_MAX_CHARS {
        text.push('…');
    }
    text
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::atomic::AtomicBool;
    use std::time::Duration;

    use super::*;
    use crate::catalog::VaultCatalog;
    use crate::vectors::{VectorStoreConfig, regen_store};
    use datalith_core::file_types::{FileTypeCapabilities, RegisteredFileTypes};

    fn markdown_types() -> RegisteredFileTypes {
        RegisteredFileTypes::new([(
            "md".into(),
            FileTypeCapabilities {
                text_search: true,
                wiki_links: true,
                yaml_frontmatter: true,
            },
        )])
    }

    #[test]
    fn deduplicates_chunks_per_note_and_filters_deleted_paths() {
        let root = std::env::temp_dir().join(format!(
            "datalith-semantic-search-{:032x}",
            rand::random::<u128>()
        ));
        fs::create_dir_all(&root).unwrap();
        let multi = root.join("Multi.md");
        let gone = root.join("Gone.md");
        fs::write(&multi, "# Part One\n\nAlpha.\n\n# Part Two\n\nBeta.").unwrap();
        fs::write(&gone, "# Gone\n\nAlpha.").unwrap();

        let catalog = VaultCatalog::open(&root, markdown_types()).unwrap();
        catalog.wait_until_ready(Duration::from_secs(5));
        let cancel = AtomicBool::new(false);

        let stats = regen_store(
            &catalog,
            "local",
            "fake",
            VectorStoreConfig::default(),
            |inputs, _| {
                Ok(inputs
                    .iter()
                    .map(|text| {
                        if text.contains("Alpha") {
                            vec![1.0_f32, 0.0]
                        } else {
                            vec![0.0_f32, 1.0]
                        }
                    })
                    .collect())
            },
            &cancel,
            |_| {},
        )
        .unwrap();

        // Only `multi` is in `live_paths` (simulating `gone` deleted before prune).
        let live: HashSet<PathBuf> = std::iter::once(multi.clone()).collect();
        let hits = search(&root, &stats.store_id, &live, &[1.0, 0.0], 10).unwrap();

        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].path, multi);
        assert!(hits[0].snippet.contains("Part One"));
        assert!(hits[0].score > 0.99);

        let _ = fs::remove_dir_all(root);
    }
}
