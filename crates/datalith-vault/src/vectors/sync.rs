//! Incremental synchronization and atomic regeneration for per-model vector databases.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Context, Result, ensure};

use crate::catalog::VaultCatalog;
use crate::path::display_name;
use crate::source;

use super::chunker::{NoteChunk, chunk_note};
use super::store::{
    StoreInit, StoredDocMeta, VectorStore, VectorStoreConfig, remove_db_files, run_vector_blocking,
    store_db_path, store_id,
};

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
/// and embeds only added or modified notes.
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
    F: Fn(&[&str], Option<usize>) -> Result<Vec<Vec<f32>>>,
    P: FnMut(SyncProgress),
{
    let root = catalog.root();
    let id = store_id(provider, model_id);
    let db_path = store_db_path(&root, &id)?;
    let searchable = collect_searchable_docs(catalog);

    let (config, existing_meta) = {
        let db_path = db_path.clone();
        run_vector_blocking("sync-prepare", move || {
            pollster::block_on(async {
                let store = VectorStore::open(&db_path).await?;
                let config = store.read_meta().await?.map_or_else(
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
                let meta = store.stored_meta().await?;
                Ok::<_, anyhow::Error>((config, meta))
            })
        })??
    };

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
        let db_path = db_path.clone();
        run_vector_blocking("sync-prune", move || {
            pollster::block_on(async {
                let store = VectorStore::open(&db_path).await?;
                store.prune_relative_paths(&stale_paths).await
            })
        })??
    };

    let (dirty, skipped) = collect_dirty_documents(&root, &searchable, &existing_meta, config);
    let mut stats = SyncStats {
        store_id: id.clone(),
        skipped,
        pruned,
        ..SyncStats::default()
    };

    if dirty.is_empty() {
        stats.dimensions = ensure_empty_meta(db_path, id, provider, model_id, config)?;
        return Ok(stats);
    }

    embed_and_write_all(
        &db_path,
        &id,
        provider,
        model_id,
        config,
        dirty,
        &embed,
        cancel,
        &mut on_progress,
        &mut stats,
    )?;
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
        let Ok(content) = source::read_to_string(path) else {
            continue;
        };
        let name = display_name(path);
        let chunks = chunk_note(name, &content, &chunk_config);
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

fn ensure_empty_meta(
    db_path: PathBuf,
    id: String,
    provider: &str,
    model_id: &str,
    config: VectorStoreConfig,
) -> Result<usize> {
    let provider = provider.to_string();
    let model_id = model_id.to_string();
    run_vector_blocking("sync-meta", move || {
        pollster::block_on(async {
            let store = VectorStore::open(&db_path).await?;
            let init = StoreInit {
                store_id: &id,
                provider: &provider,
                model_id: &model_id,
                config,
            };
            store.ensure_meta(&init, 0).await?;
            Ok::<_, anyhow::Error>(store.read_meta().await?.map_or(0, |m| m.dimensions))
        })
    })?
}

#[allow(clippy::too_many_arguments)]
fn embed_and_write_all<F, P>(
    db_path: &Path,
    id: &str,
    provider: &str,
    model_id: &str,
    config: VectorStoreConfig,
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
    for (index, doc) in docs.into_iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            stats.cancelled = true;
            break;
        }
        let pairs = embed_document(&doc, config.requested_dimensions, embed)?;
        let chunk_count = pairs.len();
        let dims = write_document(
            db_path,
            id,
            provider,
            model_id,
            config,
            doc.relative_path,
            doc.meta,
            pairs,
        )?;
        stats.indexed = stats.indexed.saturating_add(1);
        stats.chunks = stats.chunks.saturating_add(chunk_count);
        if dims > 0 {
            stats.dimensions = dims;
        }
        on_progress(SyncProgress {
            done: index.saturating_add(1),
            total,
        });
    }
    Ok(())
}

/// Atomically rebuild the vector database for `(provider, model_id)` with `config`.
///
/// Writes into `<store_id>.db.tmp`, checkpoints WAL, and renames over `<store_id>.db`.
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
    F: Fn(&[&str], Option<usize>) -> Result<Vec<Vec<f32>>>,
    P: FnMut(SyncProgress),
{
    let config = config.normalized();
    let root = catalog.root();
    let id = store_id(provider, model_id);
    let final_path = store_db_path(&root, &id)?;
    let tmp_path = temp_db_path(&final_path);
    remove_db_files(&tmp_path)?;

    let searchable = collect_searchable_docs(catalog);
    let (pending, _) = collect_dirty_documents(&root, &searchable, &HashMap::new(), config);

    let mut stats = SyncStats {
        store_id: id.clone(),
        ..SyncStats::default()
    };

    let build_result: Result<()> = (|| {
        if pending.is_empty() {
            on_progress(SyncProgress { done: 0, total: 0 });
            ensure_empty_meta(tmp_path.clone(), id.clone(), provider, model_id, config)?;
        } else {
            embed_and_write_all(
                &tmp_path,
                &id,
                provider,
                model_id,
                config,
                pending,
                &embed,
                cancel,
                &mut on_progress,
                &mut stats,
            )?;
        }
        if !stats.cancelled {
            let tmp_clone = tmp_path.clone();
            run_vector_blocking("regen-checkpoint", move || {
                pollster::block_on(async {
                    let store = VectorStore::open(&tmp_clone).await?;
                    store.checkpoint().await
                })
            })??;
        }
        Ok(())
    })();

    if let Err(error) = build_result {
        let _ = remove_db_files(&tmp_path);
        return Err(error);
    }

    if stats.cancelled {
        let _ = remove_db_files(&tmp_path);
        return Ok(stats);
    }

    // Remove WAL/SHM sidecars on both temp and target before atomic rename.
    remove_sidecars(&tmp_path);
    remove_sidecars(&final_path);
    fs::rename(&tmp_path, &final_path).with_context(|| {
        format!(
            "Failed to swap regenerated vector DB {} into {}",
            tmp_path.display(),
            final_path.display()
        )
    })?;
    Ok(stats)
}

fn embed_document<F>(
    doc: &PendingDocument,
    requested_dimensions: Option<usize>,
    embed: &F,
) -> Result<Vec<(NoteChunk, Vec<f32>)>>
where
    F: Fn(&[&str], Option<usize>) -> Result<Vec<Vec<f32>>>,
{
    let inputs: Vec<&str> = doc
        .chunks
        .iter()
        .map(|chunk| chunk.embed_text.as_str())
        .collect();
    let vectors = embed(&inputs, requested_dimensions)?;
    ensure!(
        vectors.len() == doc.chunks.len(),
        "Embedder returned {} vectors for {} chunks of {}",
        vectors.len(),
        doc.chunks.len(),
        doc.relative_path
    );
    Ok(doc.chunks.iter().cloned().zip(vectors).collect())
}

#[allow(clippy::too_many_arguments)]
fn write_document(
    db_path: &Path,
    id: &str,
    provider: &str,
    model_id: &str,
    config: VectorStoreConfig,
    relative_path: String,
    meta: StoredDocMeta,
    pairs: Vec<(NoteChunk, Vec<f32>)>,
) -> Result<usize> {
    let db_path = db_path.to_path_buf();
    let id = id.to_string();
    let provider = provider.to_string();
    let model_id = model_id.to_string();
    run_vector_blocking("write-doc", move || {
        pollster::block_on(async {
            let store = VectorStore::open(&db_path).await?;
            let init = StoreInit {
                store_id: &id,
                provider: &provider,
                model_id: &model_id,
                config,
            };
            store
                .upsert_document(&init, &relative_path, meta, &pairs)
                .await
        })
    })?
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
