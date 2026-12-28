//! Incremental synchronization and atomic regeneration for per-model vector databases.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Context, Result, anyhow, ensure};

use crate::catalog::VaultCatalog;
use crate::path::file_title;
use crate::source;

use super::chunker::{NoteChunk, chunk_note};
use super::store::{
    EmbeddedDocument, StoreInit, StoredDocMeta, VECTOR_WORKER_STACK_SIZE, VectorStore,
    VectorStoreConfig, remove_db_files, store_db_path, store_id,
};

/// Target chunk count per embedding request + SQLite write transaction.
/// Matches `AiClient::MAX_EMBED_BATCH_SIZE` so multi-note vaults batch cleanly.
const EMBED_BATCH_CHUNKS: usize = 32;

/// Progress snapshot reported during incremental sync or regeneration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SyncProgress {
    pub done: usize,
    pub total: usize,
}

/// Summary of an incremental sync or regeneration run.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SyncStats {
    pub store_id: String,
    pub indexed: usize,
    pub skipped: usize,
    pub pruned: usize,
    pub chunks: usize,
    pub dimensions: usize,
    pub cancelled: bool,
}

struct PendingDocument {
    relative_path: String,
    meta: StoredDocMeta,
    chunks: Vec<NoteChunk>,
}

/// Incrementally synchronize the vector database for `(provider, model_id)` against `catalog`.
///
/// Prunes removed notes, skips notes whose `(size_bytes, modified_ns)` match `indexed_documents`,
/// and embeds only added or modified notes using a single open DB connection and multi-note batches.
/// Existing DB config (`chunk_size`, `requested_dimensions`) is respected,
/// `default_config` applies only when creating a new DB.
///
/// # Errors
///
/// Returns an error if the database cannot be opened/updated or the embedding callback fails.
pub fn sync_incremental<F, P>(
    catalog: &VaultCatalog,
    provider: &str,
    model_id: &str,
    default_config: VectorStoreConfig,
    embed: F,
    cancel: &AtomicBool,
    mut on_progress: P,
) -> Result<SyncStats>
where
    F: Fn(&[&str], Option<usize>) -> Result<Vec<Vec<f32>>> + Send,
    P: FnMut(SyncProgress) + Send,
{
    let root = catalog.root();
    let id = store_id(provider, model_id);
    let db_path = store_db_path(&root, &id)?;
    let searchable = collect_searchable_docs(catalog);

    run_vector_scoped("sync", move || {
        let store = pollster::block_on(VectorStore::open_writable(&db_path))?;
        let config = pollster::block_on(store.read_meta())?.map_or_else(
            || default_config.normalized(),
            |meta| {
                VectorStoreConfig {
                    chunk_size: meta.chunk_size,
                    chunk_overlap: meta.chunk_overlap,
                    requested_dimensions: meta.requested_dimensions,
                }
                .normalized()
            },
        );
        let existing_meta = pollster::block_on(store.stored_meta())?;

        let current_rel_set: HashSet<String> = searchable
            .iter()
            .filter_map(|(path, _)| relative_path_text(&root, path))
            .collect();
        let stale_paths: Vec<String> = existing_meta
            .keys()
            .filter(|stored| !current_rel_set.contains(*stored))
            .cloned()
            .collect();
        let pruned = if stale_paths.is_empty() {
            0
        } else {
            pollster::block_on(store.prune_relative_paths(&stale_paths))?
        };

        let (dirty, skipped) = collect_dirty_documents(&root, &searchable, &existing_meta, config);
        let mut stats = SyncStats {
            store_id: id.clone(),
            skipped,
            pruned,
            ..SyncStats::default()
        };
        let init = StoreInit {
            store_id: &id,
            provider,
            model_id,
            config,
        };

        if dirty.is_empty() {
            pollster::block_on(store.ensure_meta(&init, 0))?;
            stats.dimensions = pollster::block_on(store.read_meta())?.map_or(0, |m| m.dimensions);
            return Ok(stats);
        }

        embed_and_write_batches(
            &store,
            &init,
            dirty,
            &embed,
            cancel,
            &mut on_progress,
            &mut stats,
        )?;
        Ok(stats)
    })?
}

/// Atomically rebuild the vector database for `(provider, model_id)` with `config`.
///
/// Writes into `<store_id>.db.tmp` over a single open connection, checkpoints WAL,
/// and renames over `<store_id>.db`.
/// On error or cancellation the temporary database is removed and the live DB stays untouched.
///
/// # Errors
///
/// Returns an error if the database cannot be created/swapped or the embedding callback fails.
pub fn regen_store<F, P>(
    catalog: &VaultCatalog,
    provider: &str,
    model_id: &str,
    config: VectorStoreConfig,
    embed: F,
    cancel: &AtomicBool,
    mut on_progress: P,
) -> Result<SyncStats>
where
    F: Fn(&[&str], Option<usize>) -> Result<Vec<Vec<f32>>> + Send,
    P: FnMut(SyncProgress) + Send,
{
    let config = config.normalized();
    let root = catalog.root();
    let id = store_id(provider, model_id);
    let final_path = store_db_path(&root, &id)?;
    let tmp_path = temp_db_path(&final_path);
    remove_db_files(&tmp_path)?;

    let searchable = collect_searchable_docs(catalog);
    let (pending, _) = collect_dirty_documents(&root, &searchable, &HashMap::new(), config);

    let tmp_for_worker = tmp_path.clone();
    let build_result: Result<SyncStats> = run_vector_scoped("regen", move || {
        let store = pollster::block_on(VectorStore::open_writable(&tmp_for_worker))?;
        let init = StoreInit {
            store_id: &id,
            provider,
            model_id,
            config,
        };
        let mut stats = SyncStats {
            store_id: id.clone(),
            ..SyncStats::default()
        };
        if pending.is_empty() {
            on_progress(SyncProgress { done: 0, total: 0 });
            pollster::block_on(store.ensure_meta(&init, 0))?;
            stats.dimensions = pollster::block_on(store.read_meta())?.map_or(0, |m| m.dimensions);
        } else {
            embed_and_write_batches(
                &store,
                &init,
                pending,
                &embed,
                cancel,
                &mut on_progress,
                &mut stats,
            )?;
        }
        if !stats.cancelled {
            pollster::block_on(store.checkpoint())?;
        }
        Ok(stats)
    })?;

    let stats = match build_result {
        Ok(stats) => stats,
        Err(error) => {
            let _ = remove_db_files(&tmp_path);
            return Err(error);
        }
    };

    if stats.cancelled {
        let _ = remove_db_files(&tmp_path);
        return Ok(stats);
    }

    remove_sidecars(&tmp_path);
    if let Err(error) = fs::rename(&tmp_path, &final_path) {
        let _ = remove_db_files(&tmp_path);
        return Err(error).with_context(|| {
            format!(
                "Failed to swap regenerated vector DB {} into {}",
                tmp_path.display(),
                final_path.display()
            )
        });
    }
    // Remove stale WAL/SHM sidecars from the replaced DB only after the rename succeeds.
    remove_sidecars(&final_path);
    Ok(stats)
}

fn collect_dirty_documents(
    root: &Path,
    searchable: &[(PathBuf, StoredDocMeta)],
    existing_meta: &HashMap<String, StoredDocMeta>,
    config: VectorStoreConfig,
) -> (Vec<PendingDocument>, usize) {
    let mut dirty = Vec::new();
    let mut skipped: usize = 0;
    let chunk_config = config.chunk_config();
    for (path, meta) in searchable {
        let Some(rel) = relative_path_text(root, path) else {
            continue;
        };
        if existing_meta.get(&rel).copied() == Some(*meta) {
            skipped = skipped.saturating_add(1);
            continue;
        }
        let content = match source::read_to_string(path) {
            Ok(content) => content,
            Err(error) => {
                eprintln!(
                    "Skipping unreadable note {} during vector sync: {error}",
                    path.display()
                );
                continue;
            }
        };
        let title = file_title(path);
        let chunks = chunk_note(&title, &content, &chunk_config);
        if !chunks.is_empty() {
            dirty.push(PendingDocument {
                relative_path: rel,
                meta: *meta,
                chunks,
            });
        }
    }
    (dirty, skipped)
}

fn embed_and_write_batches<F, P>(
    store: &VectorStore,
    init: &StoreInit<'_>,
    docs: Vec<PendingDocument>,
    embed: &F,
    cancel: &AtomicBool,
    on_progress: &mut P,
    stats: &mut SyncStats,
) -> Result<()>
where
    F: Fn(&[&str], Option<usize>) -> Result<Vec<Vec<f32>>>,
    P: FnMut(SyncProgress),
{
    let total = docs.len();
    on_progress(SyncProgress { done: 0, total });

    let mut done: usize = 0;
    let mut iter = docs.into_iter().peekable();
    while iter.peek().is_some() {
        if cancel.load(Ordering::Relaxed) {
            stats.cancelled = true;
            break;
        }

        let mut batch = Vec::new();
        let mut batch_chunks: usize = 0;
        while let Some(next) = iter.peek() {
            let next_len = next.chunks.len();
            if !batch.is_empty() && batch_chunks.saturating_add(next_len) > EMBED_BATCH_CHUNKS {
                break;
            }
            if let Some(doc) = iter.next() {
                batch_chunks = batch_chunks.saturating_add(doc.chunks.len());
                batch.push(doc);
            }
        }

        let inputs: Vec<&str> = batch
            .iter()
            .flat_map(|doc| doc.chunks.iter().map(|chunk| chunk.embed_text.as_str()))
            .collect();
        let vectors = embed(&inputs, init.config.requested_dimensions)?;
        ensure!(
            vectors.len() == inputs.len(),
            "Embedder returned {} vectors for {} chunks",
            vectors.len(),
            inputs.len()
        );

        let mut vec_iter = vectors.into_iter();
        let mut to_write = Vec::with_capacity(batch.len());
        for doc in &batch {
            let mut pairs = Vec::with_capacity(doc.chunks.len());
            for chunk in &doc.chunks {
                let vector = vec_iter
                    .next()
                    .ok_or_else(|| anyhow!("Missing embedding vector for {}", doc.relative_path))?;
                pairs.push((chunk.clone(), vector));
            }
            to_write.push(EmbeddedDocument {
                relative_path: doc.relative_path.as_str(),
                meta: doc.meta,
                chunks: pairs,
            });
        }

        let dims = pollster::block_on(store.upsert_documents(init, &to_write))?;
        let batch_docs = batch.len();
        stats.indexed = stats.indexed.saturating_add(batch_docs);
        stats.chunks = stats.chunks.saturating_add(batch_chunks);
        if dims > 0 {
            stats.dimensions = dims;
        }
        done = done.saturating_add(batch_docs);
        on_progress(SyncProgress { done, total });
    }
    Ok(())
}

fn collect_searchable_docs(catalog: &VaultCatalog) -> Vec<(PathBuf, StoredDocMeta)> {
    catalog
        .document_stats()
        .into_iter()
        .filter(|(path, _, _)| catalog.is_searchable(path))
        .map(|(path, size_bytes, modified_ns)| {
            (
                path,
                StoredDocMeta {
                    size_bytes,
                    modified_ns,
                },
            )
        })
        .collect()
}

fn relative_path_text(root: &Path, path: &Path) -> Option<String> {
    path.strip_prefix(root)
        .ok()
        .map(|rel| rel.to_string_lossy().replace('\\', "/"))
}

fn temp_db_path(final_path: &Path) -> PathBuf {
    let mut os = final_path.as_os_str().to_os_string();
    os.push(".tmp");
    PathBuf::from(os)
}

fn remove_sidecars(db_path: &Path) {
    for suffix in ["-wal", "-shm"] {
        let mut os = db_path.as_os_str().to_os_string();
        os.push(suffix);
        let _ = fs::remove_file(PathBuf::from(os));
    }
}

fn run_vector_scoped<T, F>(label: &str, work: F) -> Result<T>
where
    T: Send,
    F: FnOnce() -> T + Send,
{
    std::thread::scope(|scope| {
        std::thread::Builder::new()
            .name(format!("vault-vectors-{label}"))
            .stack_size(VECTOR_WORKER_STACK_SIZE)
            .spawn_scoped(scope, work)
            .context("Failed to start vector worker thread")?
            .join()
            .map_err(|_| anyhow!("Vector {label} thread panicked"))
    })
}
