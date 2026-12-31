//! Per-model Turso vector databases, hierarchical chunking, and incremental sync.

pub mod chunker;
mod schema;
mod store;
mod sync;

pub use chunker::{
    ChunkConfig, DEFAULT_CHUNK_OVERLAP, DEFAULT_CHUNK_SIZE, MAX_CHUNK_SIZE, MIN_CHUNK_SIZE,
    NoteChunk, chunk_note,
};
pub(crate) use store::VectorStoreCache;
pub use store::{
    VectorChunkHit, VectorStoreConfig, VectorStoreInfo, delete_all_stores, delete_store,
    find_store, find_store_by_id, has_ready_store, list_stores, prune_store_paths, store_db_path,
    store_id, vectors_dir,
};
pub use sync::{RejectedInput, SyncProgress, SyncStats, regen_store, sync_incremental};

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::time::Duration;

    use anyhow::bail;

    use super::*;
    use crate::catalog::VaultCatalog;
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

    fn temp_vault(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "datalith-vectors-{name}-{:032x}",
            rand::random::<u128>()
        ));
        fs::create_dir_all(&root).unwrap();
        root
    }

    /// Deterministic fake embedder producing normalized vectors of `dims` (default 4).
    #[allow(clippy::unnecessary_wraps)]
    fn fake_embed(inputs: &[&str], dims: Option<usize>) -> anyhow::Result<Vec<Vec<f32>>> {
        let dims = dims.unwrap_or(4).max(3);
        let mut out = Vec::with_capacity(inputs.len());
        for text in inputs {
            let mut vec = vec![0.0_f32; dims];
            let lower = text.to_lowercase();
            if lower.contains("rust") {
                vec[0] += 1.0;
            }
            if lower.contains("cooking") || lower.contains("pasta") {
                vec[1] += 1.0;
            }
            if lower.contains("database") || lower.contains("turso") {
                vec[2] += 1.0;
            }
            // Small fallback so vector is never zero
            let last = dims.saturating_sub(1);
            vec[last] += 0.05;
            let norm: f32 = vec.iter().map(|v| v * v).sum::<f32>().sqrt();
            for v in &mut vec {
                *v /= norm;
            }
            out.push(vec);
        }
        Ok(out)
    }

    #[test]
    fn incremental_sync_embeds_skips_prunes_and_searches() {
        let root = temp_vault("incremental");
        fs::write(
            root.join("Rust.md"),
            "# Rust\n\nOwnership and borrowing in Rust.",
        )
        .unwrap();
        fs::write(root.join("Pasta.md"), "# Pasta\n\nCooking pasta al dente.").unwrap();

        let catalog = VaultCatalog::open(&root, markdown_types()).unwrap();
        catalog.wait_until_ready(Duration::from_secs(5));

        let calls = AtomicUsize::new(0);
        let cancel = AtomicBool::new(false);
        let stats = sync_incremental(
            &catalog,
            "local",
            "nomic-embed-text",
            VectorStoreConfig::default(),
            |inputs, dims| {
                calls.fetch_add(inputs.len(), Ordering::Relaxed);
                fake_embed(inputs, dims)
            },
            &cancel,
            |_| {},
        )
        .unwrap();

        assert_eq!(stats.indexed, 2);
        assert_eq!(stats.skipped, 0);
        assert_eq!(stats.dimensions, 4);
        assert_eq!(calls.load(Ordering::Relaxed), 2);

        // Second sync without changes skips all notes and makes zero embed calls.
        let before = calls.load(Ordering::Relaxed);
        let second = sync_incremental(
            &catalog,
            "local",
            "nomic-embed-text",
            VectorStoreConfig::default(),
            |inputs, dims| {
                calls.fetch_add(inputs.len(), Ordering::Relaxed);
                fake_embed(inputs, dims)
            },
            &cancel,
            |_| {},
        )
        .unwrap();
        assert_eq!(second.indexed, 0);
        assert_eq!(second.skipped, 2);
        assert_eq!(calls.load(Ordering::Relaxed), before);

        // Cosine search ranks Rust note above Pasta for a Rust query.
        let cache = VectorStoreCache::new();
        let query_vec = fake_embed(&["rust"], None).unwrap().pop().unwrap();
        let hits = cache
            .search_chunks(&root, &stats.store_id, &query_vec, 5)
            .unwrap();
        assert_eq!(hits.len(), 2);
        assert!(hits[0].path.ends_with("Rust.md"));
        assert!(hits[0].score > hits[1].score);

        // Deleting a note and syncing prunes it cleanly.
        fs::remove_file(root.join("Pasta.md")).unwrap();
        catalog.refresh_paths(vec![root.join("Pasta.md")]);
        let third = sync_incremental(
            &catalog,
            "local",
            "nomic-embed-text",
            VectorStoreConfig::default(),
            fake_embed,
            &cancel,
            |_| {},
        )
        .unwrap();
        assert_eq!(third.pruned, 1);

        let info = find_store(&root, "local", "nomic-embed-text")
            .unwrap()
            .unwrap();
        assert_eq!(info.document_count, 1);
        assert_eq!(info.dimensions, 4);
        assert_eq!(info.requested_dimensions, None);

        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn hidden_notes_are_never_embedded() {
        let temp = temp_vault("hidden");
        let hidden_root = temp.join(".vault");
        for path in [".trash/a.md", "dir/.obsidian/b.md", "dir/.c.md", "dir/d.md"] {
            let path = hidden_root.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            let text = if path.ends_with("d.md") {
                "Rust"
            } else {
                "private"
            };
            fs::write(path, text).unwrap();
        }
        let catalog = VaultCatalog::open(&hidden_root, markdown_types()).unwrap();
        catalog.wait_until_ready(Duration::from_secs(5));

        let stats = sync_incremental(
            &catalog,
            "local",
            "example",
            VectorStoreConfig::default(),
            |inputs, dims| {
                assert!(inputs.iter().all(|text| !text.contains("private")));
                fake_embed(inputs, dims)
            },
            &AtomicBool::new(false),
            |_| {},
        )
        .unwrap();
        let query = fake_embed(&["rust"], None).unwrap().pop().unwrap();
        let hits = catalog.search_semantic(&stats.store_id, &query, 5).unwrap();
        assert_eq!(hits.len(), 1);
        assert!(hits[0].path.ends_with("dir/d.md"));

        let _ = fs::remove_dir_all(temp);
    }

    fn sync_or_regen(
        catalog: &VaultCatalog,
        regen: bool,
        embed: impl Fn(&[&str], Option<usize>) -> anyhow::Result<Vec<Vec<f32>>> + Send,
    ) -> anyhow::Result<SyncStats> {
        let config = VectorStoreConfig::default();
        let cancel = AtomicBool::new(false);
        if regen {
            regen_store(catalog, "local", "example", config, embed, &cancel, |_| {})
        } else {
            sync_incremental(catalog, "local", "example", config, embed, &cancel, |_| {})
        }
    }

    fn catalog_of(root: &std::path::Path, count: usize) -> VaultCatalog {
        for index in 0..count {
            fs::write(root.join(format!("{index:02}.md")), "original").unwrap();
        }
        let catalog = VaultCatalog::open(root, markdown_types()).unwrap();
        catalog.wait_until_ready(Duration::from_secs(5));
        catalog
    }

    fn edit(catalog: &VaultCatalog, name: &str, text: &str) {
        let path = catalog.root().join(name);
        fs::write(&path, text).unwrap();
        catalog.refresh_paths(vec![path]);
    }

    fn rejecting(
        word: &str,
    ) -> impl Fn(&[&str], Option<usize>) -> anyhow::Result<Vec<Vec<f32>>> + Send {
        move |inputs, dims| {
            if inputs.iter().any(|text| text.contains(word)) {
                return Err(anyhow::anyhow!("HTTP 400").context(RejectedInput));
            }
            fake_embed(inputs, dims)
        }
    }

    #[test]
    fn a_rejected_note_loses_its_results_and_is_skipped_until_it_changes() {
        let root = temp_vault("rejected");
        let catalog = catalog_of(&root, 3);
        let id = sync_or_regen(&catalog, false, fake_embed).unwrap().store_id;
        let query = fake_embed(&["query"], None).unwrap().pop().unwrap();
        let hits = || catalog.search_semantic(&id, &query, 5).unwrap().len();
        assert_eq!(hits(), 3);

        edit(&catalog, "00.md", "edited");
        edit(&catalog, "01.md", "refused");
        let stats = sync_or_regen(&catalog, false, rejecting("refused")).unwrap();
        assert_eq!((stats.indexed, stats.rejected), (1, 1));
        assert_eq!(hits(), 2);

        let stats = sync_or_regen(&catalog, false, rejecting("refused")).unwrap();
        assert_eq!((stats.rejected, stats.skipped), (0, 3));

        edit(&catalog, "01.md", "accepted now");
        let stats = sync_or_regen(&catalog, false, rejecting("refused")).unwrap();
        assert_eq!((stats.indexed, stats.rejected), (1, 0));
        assert_eq!(hits(), 3);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn a_provider_that_rejects_most_notes_keeps_the_existing_results() {
        let root = temp_vault("provider-wide");
        let catalog = catalog_of(&root, 3);
        sync_or_regen(&catalog, false, fake_embed).unwrap();
        edit(&catalog, "00.md", "edited");
        let chunks = || catalog.vector_stores().unwrap()[0].chunk_count;

        let reject_every_request = rejecting("");
        assert!(sync_or_regen(&catalog, false, reject_every_request).is_err());
        assert_eq!(chunks(), 3);
        let reject_two_of_three = rejecting("original");
        assert!(sync_or_regen(&catalog, true, reject_two_of_three).is_err());
        assert_eq!(chunks(), 3);
        let reject_one_of_three = rejecting("edited");
        assert!(sync_or_regen(&catalog, true, reject_one_of_three).is_ok());
        assert_eq!(chunks(), 2);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn a_failed_first_build_resumes_with_the_next_sync() {
        let root = temp_vault("resume");
        let catalog = catalog_of(&root, 40);
        let calls = AtomicUsize::new(0);
        let failed = sync_or_regen(&catalog, true, |inputs, dims| {
            if calls.fetch_add(1, Ordering::Relaxed) > 0 {
                bail!("provider unreachable");
            }
            fake_embed(inputs, dims)
        });
        assert!(failed.is_err());

        let stats = sync_or_regen(&catalog, false, fake_embed).unwrap();
        assert_eq!((stats.skipped, stats.indexed), (32, 8));
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn a_regeneration_waits_for_the_cancelled_one_to_clean_up() {
        let root = temp_vault("restart");
        let catalog = catalog_of(&root, 1);
        let config = VectorStoreConfig::default();
        let cancel = AtomicBool::new(false);
        let first_answered = AtomicBool::new(false);
        let (started_tx, started_rx) = std::sync::mpsc::channel();
        std::thread::scope(|scope| {
            let first = scope.spawn(|| {
                let embed = |inputs: &[&str], dims| {
                    started_tx.send(()).unwrap();
                    std::thread::sleep(Duration::from_millis(300));
                    first_answered.store(true, Ordering::Relaxed);
                    fake_embed(inputs, dims)
                };
                regen_store(&catalog, "local", "example", config, embed, &cancel, |_| {})
            });
            started_rx.recv().unwrap();
            cancel.store(true, Ordering::Relaxed);
            let second = sync_or_regen(&catalog, true, |inputs, dims| {
                assert!(first_answered.load(Ordering::Relaxed));
                fake_embed(inputs, dims)
            });
            assert!(first.join().unwrap().unwrap().cancelled);
            assert_eq!(second.unwrap().indexed, 1);
        });
        assert!(catalog.has_ready_vector_store("local", "example"));
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn multiple_models_coexist_and_atomic_regen_preserves_live_db_on_failure() {
        let root = temp_vault("multi-regen");
        fs::write(
            root.join("Notes.md"),
            "# Turso\n\nTurso database vector search.\n\n## More\n\nRust systems programming.",
        )
        .unwrap();

        let catalog = VaultCatalog::open(&root, markdown_types()).unwrap();
        catalog.wait_until_ready(Duration::from_secs(5));
        let cancel = AtomicBool::new(false);

        let a = regen_store(
            &catalog,
            "local",
            "model-a",
            VectorStoreConfig {
                chunk_size: 1000,
                chunk_overlap: 100,
                requested_dimensions: None,
            },
            fake_embed,
            &cancel,
            |_| {},
        )
        .unwrap();
        let b = regen_store(
            &catalog,
            "openai",
            "model-b",
            VectorStoreConfig {
                chunk_size: 500,
                chunk_overlap: 50,
                requested_dimensions: Some(6),
            },
            fake_embed,
            &cancel,
            |_| {},
        )
        .unwrap();

        let stores = list_stores(&root).unwrap();
        assert_eq!(stores.len(), 2);
        let b_info = find_store_by_id(&root, &b.store_id).unwrap().unwrap();
        assert_eq!(b_info.dimensions, 6);
        assert_eq!(b_info.requested_dimensions, Some(6));
        assert_eq!(b_info.chunk_size, 500);

        // Failing regen of model-a leaves its previous live DB untouched.
        let failed = regen_store(
            &catalog,
            "local",
            "model-a",
            VectorStoreConfig {
                chunk_size: 300,
                chunk_overlap: 30,
                requested_dimensions: Some(8),
            },
            |_, _| bail!("provider unreachable"),
            &cancel,
            |_| {},
        );
        assert!(failed.is_err());
        let a_after = find_store_by_id(&root, &a.store_id).unwrap().unwrap();
        assert_eq!(a_after.chunk_size, 1000);
        assert_eq!(a_after.dimensions, 4);

        // Deleting one leaves the other intact.
        assert!(delete_store(&root, &a.store_id).unwrap());
        assert_eq!(list_stores(&root).unwrap().len(), 1);
        assert_eq!(delete_all_stores(&root).unwrap(), 1);
        assert_eq!(list_stores(&root).unwrap().len(), 0);

        let _ = fs::remove_dir_all(root);
    }
}
