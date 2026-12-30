//! Vector-based semantic search backed by per-model Turso vector databases.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use anyhow::Result;

use crate::vectors;

use super::{SNIPPET_MAX_CHARS, SearchHit, flatten_whitespace};

/// Extra distinct-note headroom fetched so recently deleted notes filtered against `live_paths` still leave `limit` live results.
const DELETED_NOTE_HEADROOM: usize = 16;

/// Search `store_id` for the closest notes to `query_vector`, filtering against `live_paths`
/// so deleted notes never appear even before debounced cleanup runs.
///
/// # Errors
///
/// Returns an error when the vector DB is missing, dimensions mismatch, or the query fails.
pub(crate) fn search<S: std::hash::BuildHasher>(
    cache: &vectors::VectorStoreCache,
    vault_root: &Path,
    store_id: &str,
    live_paths: &HashSet<PathBuf, S>,
    query_vector: &[f32],
    limit: usize,
) -> Result<Vec<SearchHit>> {
    if limit == 0 {
        return Ok(Vec::new());
    }
    let candidate_limit = limit.saturating_add(DELETED_NOTE_HEADROOM);
    let chunk_hits = cache.search_chunks(vault_root, store_id, query_vector, candidate_limit)?;
    Ok(filter_live_hits(chunk_hits, live_paths, limit))
}

fn filter_live_hits<S: std::hash::BuildHasher>(
    chunk_hits: Vec<vectors::VectorChunkHit>,
    live_paths: &HashSet<PathBuf, S>,
    limit: usize,
) -> Vec<SearchHit> {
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
    results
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
        let cache = vectors::VectorStoreCache::new();
        let live: HashSet<PathBuf> = std::iter::once(multi.clone()).collect();
        let hits = search(&cache, &root, &stats.store_id, &live, &[1.0, 0.0], 10).unwrap();

        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].path, multi);
        assert!(hits[0].snippet.contains("Part One"));
        assert!(hits[0].score > 0.99);

        // Querying for the second chunk must return Part Two's heading/snippet, not Part One's.
        let beta_hits = search(&cache, &root, &stats.store_id, &live, &[0.0, 1.0], 10).unwrap();
        assert_eq!(beta_hits.len(), 1);
        assert_eq!(beta_hits[0].path, multi);
        assert!(
            beta_hits[0].snippet.contains("Part Two"),
            "expected Part Two snippet, got {:?}",
            beta_hits[0].snippet
        );
        assert!(beta_hits[0].score > 0.99);

        let _ = fs::remove_dir_all(root);
    }
}
