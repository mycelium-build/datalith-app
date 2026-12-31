//! Incremental synchronization and atomic regeneration for per-model vector databases.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};

use anyhow::{Context, Error, Result, ensure};

use crate::catalog::VaultCatalog;
use crate::db::{remove_db_files, remove_sidecars, run_scoped};
use crate::path::file_title;
use crate::source;

use super::chunker::{NoteChunk, chunk_note};
use super::store::{
    EmbeddedDocument, StoreInit, StoredDocMeta, VectorStore, VectorStoreConfig, store_db_path,
    store_id,
};

/// Target chunk count per embedding request + SQLite write transaction.
/// Matches `AiClient::MAX_EMBED_BATCH_SIZE` so multi-note vaults batch cleanly.
const EMBED_BATCH_CHUNKS: usize = 32;

static TEMP_DB_LOCK: Mutex<()> = Mutex::new(());

/// Attached by the embedding callback when the provider refuses the input itself.
/// Sync then skips the refused notes. Any other error stops the job.
#[derive(Debug)]
pub struct RejectedInput;

impl std::fmt::Display for RejectedInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("The embedding provider rejected the input")
    }
}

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
    /// Notes the provider refused. Sync leaves them out of search until they change.
    pub rejected: usize,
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
    let searchable = collect_searchable_docs(catalog)?;

    run_scoped("vectors-sync", move || {
        let store = catalog.vector_stores_cache().open_or_create(&root, &id)?;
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
/// If no live DB exists, an error publishes the finished batches and the next sync adds the rest.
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
    let _guard = TEMP_DB_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    let config = config.normalized();
    let root = catalog.root();
    let id = store_id(provider, model_id);
    let final_path = store_db_path(&root, &id)?;
    let tmp_path = temp_db_path(&final_path);
    remove_db_files(&tmp_path)?;

    let searchable = collect_searchable_docs(catalog)?;
    let (pending, _) = collect_dirty_documents(&root, &searchable, &HashMap::new(), config);

    let is_first_build = !final_path.exists();
    let tmp_for_worker = tmp_path.clone();
    let id_for_worker = id.clone();
    let build_result: Result<_> = run_scoped("vectors-regen", move || {
        let store = pollster::block_on(VectorStore::open_or_create(&tmp_for_worker))?;
        let init = StoreInit {
            store_id: &id_for_worker,
            provider,
            model_id,
            config,
        };
        let mut stats = SyncStats {
            store_id: id_for_worker.clone(),
            ..SyncStats::default()
        };
        let mut interrupted = None;
        if pending.is_empty() {
            on_progress(SyncProgress { done: 0, total: 0 });
            pollster::block_on(store.ensure_meta(&init, 0))?;
            stats.dimensions = pollster::block_on(store.read_meta())?.map_or(0, |m| m.dimensions);
        } else if let Err(error) = embed_and_write_batches(
            &store,
            &init,
            pending,
            &embed,
            cancel,
            &mut on_progress,
            &mut stats,
        ) {
            if !is_first_build || stats.indexed == 0 {
                return Err(error);
            }
            interrupted = Some(error);
        }
        if !stats.cancelled {
            ensure!(
                stats.rejected <= stats.indexed || (is_first_build && stats.indexed > 0),
                "The provider rejected {} note(s) and accepted {}. Reduce the chunk size or check the embedding model",
                stats.rejected,
                stats.indexed
            );
            pollster::block_on(store.checkpoint())?;
        }
        Ok((stats, interrupted))
    })?;

    let (stats, interrupted) = match build_result {
        Ok(built) => built,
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
    catalog.evict_vector_store(&id);
    interrupted.map_or(Ok(stats), Err)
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

        let mut embedded = embed_documents(&batch, init, embed);
        if embedded.as_ref().is_err_and(Error::is::<RejectedInput>) {
            embedded = embed_one_by_one(&batch, init, embed);
        }
        if cancel.load(Ordering::Relaxed) {
            stats.cancelled = true;
            break;
        }
        let to_write = embedded?;

        let dims = pollster::block_on(store.upsert_documents(init, &to_write))?;
        for doc in &to_write {
            if doc.chunks.is_empty() {
                stats.rejected = stats.rejected.saturating_add(1);
            } else {
                stats.indexed = stats.indexed.saturating_add(1);
            }
            stats.chunks = stats.chunks.saturating_add(doc.chunks.len());
        }
        if dims > 0 {
            stats.dimensions = dims;
        }
        done = done.saturating_add(batch.len());
        on_progress(SyncProgress { done, total });
    }
    Ok(())
}

fn embed_documents<'a, F>(
    docs: &'a [PendingDocument],
    init: &StoreInit<'_>,
    embed: &F,
) -> Result<Vec<EmbeddedDocument<'a>>>
where
    F: Fn(&[&str], Option<usize>) -> Result<Vec<Vec<f32>>>,
{
    let inputs: Vec<&str> = docs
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
    let mut vectors = vectors.into_iter();
    Ok(docs
        .iter()
        .map(|doc| EmbeddedDocument {
            relative_path: &doc.relative_path,
            meta: doc.meta,
            chunks: doc.chunks.iter().cloned().zip(&mut vectors).collect(),
        })
        .collect())
}

fn embed_one_by_one<'a, F>(
    docs: &'a [PendingDocument],
    init: &StoreInit<'_>,
    embed: &F,
) -> Result<Vec<EmbeddedDocument<'a>>>
where
    F: Fn(&[&str], Option<usize>) -> Result<Vec<Vec<f32>>>,
{
    embed(&["test"], init.config.requested_dimensions)
        .context("Could not embed a test input. Check the embedding model and its dimensions")?;
    let mut embedded = Vec::with_capacity(docs.len());
    for doc in docs {
        match embed_documents(std::slice::from_ref(doc), init, embed) {
            Ok(accepted) => embedded.extend(accepted),
            Err(error) if error.is::<RejectedInput>() => {
                eprintln!("Skipping note {}: {error:#}", doc.relative_path);
                embedded.push(EmbeddedDocument {
                    relative_path: &doc.relative_path,
                    meta: doc.meta,
                    chunks: Vec::new(),
                });
            }
            Err(error) => return Err(error),
        }
    }
    Ok(embedded)
}

fn collect_searchable_docs(catalog: &VaultCatalog) -> Result<Vec<(PathBuf, StoredDocMeta)>> {
    Ok(catalog
        .document_stats()?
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
        .collect())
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
