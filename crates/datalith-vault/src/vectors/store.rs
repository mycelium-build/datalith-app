//! Per-model Turso vector database storage and multi-store management.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, anyhow, ensure};
use conv::ConvUtil as _;
use turso::Value;

use crate::catalog::VaultCatalog;
use crate::db::{FileIdentity, LocalDb, db_disk_size, remove_db_files, run_blocking, run_scoped};

use super::chunker::{ChunkConfig, DEFAULT_CHUNK_OVERLAP, DEFAULT_CHUNK_SIZE, NoteChunk};
use super::schema::{SCHEMA, encode_vector_blob};

const VECTORS_DIR_NAME: &str = "vectors";
const MAX_SLUG_CHARS: usize = 24;
const DELETE_BATCH_SIZE: usize = 64;
const CONTENT_FETCH_BATCH_SIZE: usize = 64;

/// Configuration stored on one vector database (editing triggers regeneration).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VectorStoreConfig {
    /// Chunk size in characters.
    pub chunk_size: usize,
    /// Trailing overlap in characters carried between adjacent chunks.
    pub chunk_overlap: usize,
    /// Requested output vector dimensions (`None` = auto / model default).
    pub requested_dimensions: Option<usize>,
}

impl Default for VectorStoreConfig {
    fn default() -> Self {
        Self {
            chunk_size: DEFAULT_CHUNK_SIZE,
            chunk_overlap: DEFAULT_CHUNK_OVERLAP,
            requested_dimensions: None,
        }
    }
}

impl VectorStoreConfig {
    /// Normalize chunk parameters while preserving `requested_dimensions`.
    #[must_use]
    pub fn normalized(self) -> Self {
        let chunk = ChunkConfig::normalized(self.chunk_size, self.chunk_overlap);
        Self {
            chunk_size: chunk.chunk_size,
            chunk_overlap: chunk.chunk_overlap,
            requested_dimensions: self.requested_dimensions,
        }
    }

    /// Chunking subset of this vector DB's config.
    #[must_use]
    pub const fn chunk_config(self) -> ChunkConfig {
        ChunkConfig {
            chunk_size: self.chunk_size,
            chunk_overlap: self.chunk_overlap,
        }
    }
}

/// Metadata & live stats of one vector database on disk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VectorStoreInfo {
    pub store_id: String,
    pub provider: String,
    pub model_id: String,
    /// `None` means auto (model default).
    pub requested_dimensions: Option<usize>,
    /// Actual resolved vector dimensionality stored in this DB (`0` if no chunks indexed yet).
    pub dimensions: usize,
    pub chunk_size: usize,
    pub chunk_overlap: usize,
    pub document_count: usize,
    pub chunk_count: usize,
    pub size_bytes: u64,
    pub created_ns: i64,
    pub updated_ns: i64,
}

impl VectorStoreInfo {
    /// Extract the store's [`VectorStoreConfig`].
    #[must_use]
    pub const fn config(&self) -> VectorStoreConfig {
        VectorStoreConfig {
            chunk_size: self.chunk_size,
            chunk_overlap: self.chunk_overlap,
            requested_dimensions: self.requested_dimensions,
        }
    }
}

/// One raw chunk hit returned from cosine-distance vector search.
#[derive(Clone, Debug)]
pub struct VectorChunkHit {
    pub path: PathBuf,
    pub heading: String,
    pub content: String,
    pub distance: f64,
    pub score: f32,
}

/// Metadata needed to initialize `store_meta` on a newly created vector DB.
#[derive(Clone, Debug)]
pub(super) struct StoreInit<'a> {
    pub(super) store_id: &'a str,
    pub(super) provider: &'a str,
    pub(super) model_id: &'a str,
    pub(super) config: VectorStoreConfig,
}

/// Deterministic, human-friendly identifier for a `(provider, model_id)` pair.
///
/// Renaming a model alias does not change this id, and two providers serving the same
/// `model_id` get distinct databases.
#[must_use]
pub fn store_id(provider: &str, model_id: &str) -> String {
    let mut slug = String::new();
    let mut last_dash = true;
    for ch in model_id.chars() {
        if slug.chars().count() >= MAX_SLUG_CHARS {
            break;
        }
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            last_dash = false;
        } else if !last_dash {
            slug.push('-');
            last_dash = true;
        }
    }
    let slug = slug.trim_end_matches('-');
    let slug = if slug.is_empty() { "model" } else { slug };

    let hash = fnv1a_64(&[provider.as_bytes(), b"\0", model_id.as_bytes()]);
    let folded = u32::try_from((hash ^ (hash >> 32)) & 0xffff_ffff).unwrap_or(0);
    format!("{slug}-{folded:08x}")
}

/// 64-bit FNV-1a hash for deterministic, non-cryptographic store ID suffixes.
fn fnv1a_64(parts: &[&[u8]]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for part in parts {
        for byte in *part {
            hash = (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3);
        }
    }
    hash
}

/// Directory holding all per-model vector databases for the vault at `root`.
///
/// # Errors
///
/// Returns an error if the vault environment is not initialized or `root` is unknown.
pub fn vectors_dir(root: &Path) -> Result<PathBuf> {
    Ok(crate::environment::vault_dir(root)?.join(VECTORS_DIR_NAME))
}

/// Path to `<vectors_dir>/<store_id>.db`, validating `store_id` against path traversal.
///
/// # Errors
///
/// Returns an error when `store_id` is empty or contains invalid characters.
pub fn store_db_path(root: &Path, id: &str) -> Result<PathBuf> {
    validate_store_id(id)?;
    Ok(vectors_dir(root)?.join(format!("{id}.db")))
}

fn validate_store_id(id: &str) -> Result<()> {
    ensure!(!id.is_empty(), "Vector DB id cannot be empty");
    ensure!(
        id.chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_'),
        "Invalid vector DB id {id:?}"
    );
    Ok(())
}

/// List all vector databases present in `root`'s vectors folder, sorted by `store_id`.
///
/// # Errors
///
/// Returns an error if the vectors directory cannot be read.
pub fn list_stores(root: &Path) -> Result<Vec<VectorStoreInfo>> {
    let dir = vectors_dir(root)?;
    if !dir.is_dir() {
        return Ok(Vec::new());
    }
    let mut paths = Vec::new();
    for entry in fs::read_dir(&dir)
        .with_context(|| format!("Failed to read vectors directory {}", dir.display()))?
    {
        let entry = entry?;
        let path = entry.path();
        if path.extension().and_then(|ext| ext.to_str()) == Some("db") && path.is_file() {
            paths.push(path);
        }
    }
    paths.sort();

    run_blocking("vectors-list", move || {
        let mut stores = Vec::new();
        for path in paths {
            match pollster::block_on(read_store_info(&path)) {
                Ok(Some(info)) => stores.push(info),
                Ok(None) => {}
                Err(error) => {
                    eprintln!(
                        "Skipping unreadable vector database {}: {error}",
                        path.display()
                    );
                }
            }
        }
        stores.sort_by(|left, right| left.store_id.cmp(&right.store_id));
        Ok(stores)
    })?
}

/// Return metadata for the vector DB matching `(provider, model_id)` if it exists on disk.
///
/// # Errors
///
/// Returns an error if the database path is invalid or cannot be inspected.
pub fn find_store(root: &Path, provider: &str, model_id: &str) -> Result<Option<VectorStoreInfo>> {
    let id = store_id(provider, model_id);
    find_store_by_id(root, &id)
}

/// Return metadata for the vector DB with `id` if it exists on disk.
///
/// # Errors
///
/// Returns an error if `id` is invalid or the database cannot be inspected.
pub fn find_store_by_id(root: &Path, id: &str) -> Result<Option<VectorStoreInfo>> {
    let path = store_db_path(root, id)?;
    if !path.is_file() {
        return Ok(None);
    }
    run_blocking("vectors-info", move || {
        pollster::block_on(read_store_info(&path))
    })?
}

/// Whether a usable vector DB (with at least one indexed chunk) exists for `(provider, model_id)`.
#[must_use]
pub fn has_ready_store(root: &Path, provider: &str, model_id: &str) -> bool {
    find_store(root, provider, model_id)
        .ok()
        .flatten()
        .is_some_and(|info| info.chunk_count > 0 && info.dimensions > 0)
}

/// Delete one vector DB (and its WAL/SHM sidecars). Returns `true` if the DB existed.
///
/// # Errors
///
/// Returns an error if `id` is invalid or file removal fails.
pub fn delete_store(root: &Path, id: &str) -> Result<bool> {
    let db_path = store_db_path(root, id)?;
    let existed = db_path.is_file();
    remove_db_files(&db_path)?;
    Ok(existed)
}

/// Delete every vector DB in the vault. Returns the number of deleted DBs.
///
/// # Errors
///
/// Returns an error if the directory cannot be scanned or files cannot be removed.
pub fn delete_all_stores(root: &Path) -> Result<usize> {
    let dir = vectors_dir(root)?;
    if !dir.is_dir() {
        return Ok(0);
    }
    let mut removed: usize = 0;
    for entry in fs::read_dir(&dir)? {
        let path = entry?.path();
        if path.extension().and_then(|ext| ext.to_str()) == Some("db") && path.is_file() {
            remove_db_files(&path)?;
            removed = removed.saturating_add(1);
        }
    }
    Ok(removed)
}

/// Prune removed vault paths from the vector DB identified by `id` (no AI call).
///
/// Reuses `catalog`'s cached [`LocalDb`] handle so pruning and search share one open database.
///
/// # Errors
///
/// Returns an error if the database cannot be opened or updated.
pub fn prune_store_paths(catalog: &VaultCatalog, id: &str, removed: &[PathBuf]) -> Result<usize> {
    if removed.is_empty() {
        return Ok(0);
    }
    let root = catalog.root();
    let db_path = store_db_path(&root, id)?;
    if !db_path.is_file() {
        return Ok(0);
    }
    let catalog = catalog.clone();
    let id = id.to_string();
    let removed = removed.to_vec();
    run_blocking("vectors-prune", move || {
        let Some(store) = catalog.vector_stores_cache().open_existing(&root, &id)? else {
            return Ok(0);
        };
        pollster::block_on(store.prune_paths(&root, &removed))
    })?
}

struct CachedVectorStore {
    identity: FileIdentity,
    store: VectorStore,
}

/// Per-vault cache of warm [`VectorStore`] handles, keyed by `store_id`
/// and validated against each `.db` file's [`FileIdentity`].
///
/// Both search reads and incremental/prune writes go through this cache so each `.db` file
/// keeps a single in-process [`LocalDb`] handle and shared page cache.
#[derive(Default)]
pub struct VectorStoreCache {
    entries: Mutex<HashMap<String, CachedVectorStore>>,
}

impl VectorStoreCache {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Drop any cached handle for `store_id`.
    pub(crate) fn evict(&self, store_id: &str) {
        self.entries
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(store_id);
    }

    /// Query `store_id` using a cached [`VectorStore`] handle,
    /// automatically reopening if the underlying `.db` file was atomically replaced (regen) or deleted.
    ///
    /// # Errors
    ///
    /// Returns an error when the database is missing, unreadable, or the query fails.
    pub fn search_chunks(
        &self,
        root: &Path,
        store_id: &str,
        query_vector: &[f32],
        limit: usize,
    ) -> Result<Vec<VectorChunkHit>> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        run_scoped("vectors-search", || {
            let store = self.open_existing(root, store_id)?.ok_or_else(|| {
                anyhow!("No vector database found for id {store_id}. Build it first.")
            })?;
            pollster::block_on(store.search_chunks(root, query_vector, limit))
        })?
    }

    /// Return the cached handle for an existing vector DB, opening it on the caller's worker thread
    /// if not cached or replaced on disk.
    pub(super) fn open_existing(&self, root: &Path, store_id: &str) -> Result<Option<VectorStore>> {
        let db_path = store_db_path(root, store_id)?;
        let Some(identity) = FileIdentity::of(&db_path) else {
            self.evict(store_id);
            return Ok(None);
        };
        if let Some(store) = self.cached_if_matching(store_id, identity) {
            return Ok(Some(store));
        }
        let store = pollster::block_on(VectorStore::open_existing(&db_path))?;
        self.insert_cached(store_id, identity, &store);
        Ok(Some(store))
    }

    /// Return the cached handle for `store_id`, or open/create it on the caller's worker thread.
    pub(super) fn open_or_create(&self, root: &Path, store_id: &str) -> Result<VectorStore> {
        let db_path = store_db_path(root, store_id)?;
        if let Some(identity) = FileIdentity::of(&db_path)
            && let Some(store) = self.cached_if_matching(store_id, identity)
        {
            return Ok(store);
        }
        let store = pollster::block_on(VectorStore::open_or_create(&db_path))?;
        if let Some(identity) = FileIdentity::of(&db_path) {
            self.insert_cached(store_id, identity, &store);
        }
        Ok(store)
    }

    fn cached_if_matching(&self, store_id: &str, identity: FileIdentity) -> Option<VectorStore> {
        let cache = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
        cache
            .get(store_id)
            .filter(|cached| cached.identity == identity)
            .map(|cached| cached.store.clone())
    }

    fn insert_cached(&self, store_id: &str, identity: FileIdentity, store: &VectorStore) {
        self.entries
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(
                store_id.to_string(),
                CachedVectorStore {
                    identity,
                    store: store.clone(),
                },
            );
    }
}

/// Unified handle to one per-model Turso vector database.
#[derive(Clone)]
pub struct VectorStore {
    db: LocalDb,
}

impl VectorStore {
    /// Open an existing vector database without creating files, changing `journal_mode`, or running DDL.
    pub async fn open_existing(db_path: &Path) -> Result<Self> {
        let db = LocalDb::open_existing(db_path, SCHEMA.version).await?;
        Ok(Self { db })
    }

    /// Open an existing vector database or initialize a new one on disk.
    pub(super) async fn open_or_create(db_path: &Path) -> Result<Self> {
        let db = LocalDb::open_or_create(db_path, SCHEMA).await?;
        Ok(Self { db })
    }

    pub(super) async fn read_meta(&self) -> Result<Option<StoreMetaRow>> {
        self.db
            .read(async |connection| read_meta_on(connection).await)
            .await
    }

    pub(super) async fn ensure_meta(
        &self,
        init: &StoreInit<'_>,
        detected_dimensions: usize,
    ) -> Result<()> {
        self.db
            .write(async |connection| ensure_meta_on(connection, init, detected_dimensions).await)
            .await
    }

    pub(super) async fn stored_meta(&self) -> Result<HashMap<String, StoredDocMeta>> {
        self.db
            .read(async |connection| {
                let mut rows = connection
                    .query(
                        "SELECT path, size_bytes, modified_ns FROM indexed_documents",
                        (),
                    )
                    .await?;
                let mut map = HashMap::new();
                while let Some(row) = rows.next().await? {
                    map.insert(
                        row.get::<String>(0)?,
                        StoredDocMeta {
                            size_bytes: row.get::<i64>(1)?,
                            modified_ns: row.get::<i64>(2)?,
                        },
                    );
                }
                Ok(map)
            })
            .await
    }

    pub(super) async fn upsert_documents(
        &self,
        init: &StoreInit<'_>,
        documents: &[EmbeddedDocument<'_>],
    ) -> Result<usize> {
        let mut detected_dims = 0;
        for doc in documents {
            for (_, vec) in &doc.chunks {
                ensure!(
                    !vec.is_empty(),
                    "Empty embedding vector for {}",
                    doc.relative_path
                );
                if detected_dims == 0 {
                    detected_dims = vec.len();
                } else {
                    ensure!(
                        vec.len() == detected_dims,
                        "Inconsistent embedding dimensions within batch at {}",
                        doc.relative_path
                    );
                }
            }
        }
        if detected_dims == 0 {
            return Ok(0);
        }
        let now = now_ns();
        self.db
            .write(async |connection| {
                ensure_meta_on(connection, init, detected_dims).await?;
                for doc in documents {
                    connection
                        .execute(
                            "INSERT INTO indexed_documents(path, size_bytes, modified_ns, updated_ns) \
                             VALUES (?1, ?2, ?3, ?4) \
                             ON CONFLICT(path) DO UPDATE SET \
                                size_bytes = excluded.size_bytes, \
                                modified_ns = excluded.modified_ns, \
                                updated_ns = excluded.updated_ns",
                            (
                                doc.relative_path,
                                doc.meta.size_bytes,
                                doc.meta.modified_ns,
                                now,
                            ),
                        )
                        .await?;
                    // Cascading FK removes matching rows from `chunk_contents`.
                    connection
                        .execute(
                            "DELETE FROM chunk_vectors WHERE path = ?1",
                            [doc.relative_path],
                        )
                        .await?;
                    for (chunk, vector) in &doc.chunks {
                        let blob = encode_vector_blob(vector)?;
                        connection
                            .execute(
                                "INSERT INTO chunk_vectors(path, chunk_index, embedding) \
                                 VALUES (?1, ?2, vector8(?3))",
                                turso::params_from_iter([
                                    Value::Text(doc.relative_path.to_string()),
                                    Value::Integer(
                                        i64::try_from(chunk.chunk_index).unwrap_or(i64::MAX),
                                    ),
                                    Value::Blob(blob),
                                ]),
                            )
                            .await?;
                        let chunk_id = connection.last_insert_rowid();
                        connection
                            .execute(
                                "INSERT INTO chunk_contents(chunk_id, heading, content, char_start, char_end) \
                                 VALUES (?1, ?2, ?3, ?4, ?5)",
                                (
                                    chunk_id,
                                    chunk.heading.as_str(),
                                    chunk.content.as_str(),
                                    i64::try_from(chunk.char_start).unwrap_or(i64::MAX),
                                    i64::try_from(chunk.char_end).unwrap_or(i64::MAX),
                                ),
                            )
                            .await?;
                    }
                }
                connection
                    .execute("UPDATE store_meta SET updated_ns = ?1 WHERE id = 1", [now])
                    .await?;
                Ok(detected_dims)
            })
            .await
    }

    pub(super) async fn prune_paths(&self, root: &Path, removed: &[PathBuf]) -> Result<usize> {
        let rels: Vec<String> = removed
            .iter()
            .filter_map(|path| {
                path.strip_prefix(root)
                    .ok()
                    .map(|rel| rel.to_string_lossy().replace('\\', "/"))
            })
            .collect();
        self.prune_relative_paths(&rels).await
    }

    pub(super) async fn prune_relative_paths(&self, relative_paths: &[String]) -> Result<usize> {
        if relative_paths.is_empty() {
            return Ok(0);
        }
        let now = now_ns();
        self.db
            .write(async |connection| {
                let mut deleted: usize = 0;
                for batch in relative_paths.chunks(DELETE_BATCH_SIZE) {
                    let placeholders = (1..=batch.len())
                        .map(|index| format!("?{index}"))
                        .collect::<Vec<_>>()
                        .join(",");
                    let sql =
                        format!("DELETE FROM indexed_documents WHERE path IN ({placeholders})");
                    let params: Vec<Value> = batch.iter().map(|p| Value::Text(p.clone())).collect();
                    let changed = connection
                        .execute(sql, turso::params_from_iter(params))
                        .await?;
                    deleted = deleted.saturating_add(usize::try_from(changed).unwrap_or(0));
                }
                if deleted > 0 {
                    connection
                        .execute("UPDATE store_meta SET updated_ns = ?1 WHERE id = 1", [now])
                        .await?;
                }
                Ok(deleted)
            })
            .await
    }

    /// Two-phase semantic retrieval:
    /// 1. Hot scan over narrow `chunk_vectors` (`id`, `path`, `Float8` blob),
    ///    streaming in ascending cosine distance and keeping the best chunk per distinct note up to `limit`.
    /// 2. Cold primary-key lookup into `chunk_contents` only for the winning `<= limit` IDs.
    pub(super) async fn search_chunks(
        &self,
        vault_root: &Path,
        query_vector: &[f32],
        limit: usize,
    ) -> Result<Vec<VectorChunkHit>> {
        self.db
            .read(async |connection| {
                if let Some(meta) = read_meta_on(connection).await?
                    && meta.dimensions > 0
                {
                    ensure!(
                        query_vector.len() == meta.dimensions,
                        "Query vector has {} dimensions, but vector DB {} expects {}",
                        query_vector.len(),
                        meta.store_id,
                        meta.dimensions
                    );
                }
                let query_blob = encode_vector_blob(query_vector)?;
                let mut rows = connection
                    .query(
                        "SELECT id, path, vector_distance_cos(embedding, vector8(?1)) AS distance \
                         FROM chunk_vectors \
                         ORDER BY distance ASC",
                        turso::params_from_iter([Value::Blob(query_blob)]),
                    )
                    .await?;

                let mut seen_paths = HashSet::with_capacity(limit);
                let mut winners: Vec<(i64, String, f64)> = Vec::with_capacity(limit);
                while let Some(row) = rows.next().await? {
                    let distance = row.get::<f64>(2)?;
                    if !distance.is_finite() {
                        continue;
                    }
                    let rel_path = row.get::<String>(1)?;
                    if !seen_paths.insert(rel_path.clone()) {
                        continue;
                    }
                    let chunk_id = row.get::<i64>(0)?;
                    winners.push((chunk_id, rel_path, distance));
                    if winners.len() >= limit {
                        break;
                    }
                }
                drop(rows);

                if winners.is_empty() {
                    return Ok(Vec::new());
                }

                let mut contents = fetch_chunk_contents(connection, &winners).await?;
                let mut hits = Vec::with_capacity(winners.len());
                for (chunk_id, rel_path, distance) in winners {
                    let (heading, content) = contents.remove(&chunk_id).unwrap_or_default();
                    let similarity = (1.0 - distance).clamp(0.0, 1.0);
                    let score = similarity.approx_as::<f32>().unwrap_or(0.0);
                    hits.push(VectorChunkHit {
                        path: vault_root.join(rel_path),
                        heading,
                        content,
                        distance,
                        score,
                    });
                }
                Ok(hits)
            })
            .await
    }

    pub(super) async fn checkpoint(self) -> Result<()> {
        self.db.checkpoint().await
    }
}

async fn fetch_chunk_contents(
    connection: &turso::Connection,
    winners: &[(i64, String, f64)],
) -> Result<HashMap<i64, (String, String)>> {
    let mut map = HashMap::with_capacity(winners.len());
    for batch in winners.chunks(CONTENT_FETCH_BATCH_SIZE) {
        let placeholders = (1..=batch.len())
            .map(|index| format!("?{index}"))
            .collect::<Vec<_>>()
            .join(",");
        let sql = format!(
            "SELECT chunk_id, heading, content FROM chunk_contents WHERE chunk_id IN ({placeholders})"
        );
        let params: Vec<Value> = batch.iter().map(|(id, _, _)| Value::Integer(*id)).collect();
        let mut rows = connection
            .query(&sql, turso::params_from_iter(params))
            .await?;
        while let Some(row) = rows.next().await? {
            let id = row.get::<i64>(0)?;
            let heading = row.get::<String>(1)?;
            let content = row.get::<String>(2)?;
            map.insert(id, (heading, content));
        }
    }
    Ok(map)
}

async fn read_meta_on(connection: &turso::Connection) -> Result<Option<StoreMetaRow>> {
    let mut rows = connection
        .query(
            "SELECT store_id, provider, model_id, requested_dimensions, dimensions, \
             chunk_size, chunk_overlap, created_ns, updated_ns \
             FROM store_meta WHERE id = 1",
            (),
        )
        .await?;
    let Some(row) = rows.next().await? else {
        return Ok(None);
    };
    let requested_dimensions = match row.get_value(3)? {
        Value::Null => None,
        Value::Integer(value) => Some(usize::try_from(value).context("Negative dimensions")?),
        other => anyhow::bail!("Unexpected requested_dimensions value: {other:?}"),
    };
    Ok(Some(StoreMetaRow {
        store_id: row.get::<String>(0)?,
        provider: row.get::<String>(1)?,
        model_id: row.get::<String>(2)?,
        requested_dimensions,
        dimensions: usize::try_from(row.get::<i64>(4)?).context("Negative dimensions")?,
        chunk_size: usize::try_from(row.get::<i64>(5)?).context("Negative chunk_size")?,
        chunk_overlap: usize::try_from(row.get::<i64>(6)?).context("Negative chunk_overlap")?,
        created_ns: row.get::<i64>(7)?,
        updated_ns: row.get::<i64>(8)?,
    }))
}

async fn ensure_meta_on(
    connection: &turso::Connection,
    init: &StoreInit<'_>,
    detected_dimensions: usize,
) -> Result<()> {
    let now = now_ns();
    if let Some(meta) = read_meta_on(connection).await? {
        if meta.dimensions == 0 && detected_dimensions > 0 {
            connection
                .execute(
                    "UPDATE store_meta SET dimensions = ?1, updated_ns = ?2 WHERE id = 1",
                    (i64::try_from(detected_dimensions).unwrap_or(i64::MAX), now),
                )
                .await?;
        } else if detected_dimensions > 0 {
            ensure!(
                meta.dimensions == detected_dimensions,
                "Vector dimension mismatch for {}: store has {}, model returned {detected_dimensions}",
                meta.store_id,
                meta.dimensions
            );
        }
        return Ok(());
    }

    let requested_val = init
        .config
        .requested_dimensions
        .map_or(Value::Null, |dims| {
            Value::Integer(i64::try_from(dims).unwrap_or(i64::MAX))
        });
    let dims = if detected_dimensions > 0 {
        detected_dimensions
    } else {
        init.config.requested_dimensions.unwrap_or(0)
    };
    connection
        .execute(
            "INSERT INTO store_meta(\
                id, store_id, provider, model_id, requested_dimensions, dimensions, \
                chunk_size, chunk_overlap, created_ns, updated_ns\
             ) VALUES (1, ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            turso::params_from_iter([
                Value::Text(init.store_id.to_string()),
                Value::Text(init.provider.to_string()),
                Value::Text(init.model_id.to_string()),
                requested_val,
                Value::Integer(i64::try_from(dims).unwrap_or(i64::MAX)),
                Value::Integer(i64::try_from(init.config.chunk_size).unwrap_or(i64::MAX)),
                Value::Integer(i64::try_from(init.config.chunk_overlap).unwrap_or(i64::MAX)),
                Value::Integer(now),
                Value::Integer(now),
            ]),
        )
        .await?;
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct StoredDocMeta {
    pub(super) size_bytes: i64,
    pub(super) modified_ns: i64,
}

pub(super) struct EmbeddedDocument<'a> {
    pub(super) relative_path: &'a str,
    pub(super) meta: StoredDocMeta,
    pub(super) chunks: Vec<(NoteChunk, Vec<f32>)>,
}

#[derive(Clone, Debug)]
pub(super) struct StoreMetaRow {
    pub(super) store_id: String,
    pub(super) provider: String,
    pub(super) model_id: String,
    pub(super) requested_dimensions: Option<usize>,
    pub(super) dimensions: usize,
    pub(super) chunk_size: usize,
    pub(super) chunk_overlap: usize,
    pub(super) created_ns: i64,
    pub(super) updated_ns: i64,
}

async fn read_store_info(db_path: &Path) -> Result<Option<VectorStoreInfo>> {
    let store = VectorStore::open_existing(db_path).await?;
    store
        .db
        .read(async |connection| {
            let Some(meta) = read_meta_on(connection).await? else {
                return Ok(None);
            };
            let document_count = count_rows(connection, "indexed_documents").await?;
            let chunk_count = count_rows(connection, "chunk_vectors").await?;
            let size_bytes = db_disk_size(db_path);
            Ok(Some(VectorStoreInfo {
                store_id: meta.store_id,
                provider: meta.provider,
                model_id: meta.model_id,
                requested_dimensions: meta.requested_dimensions,
                dimensions: meta.dimensions,
                chunk_size: meta.chunk_size,
                chunk_overlap: meta.chunk_overlap,
                document_count,
                chunk_count,
                size_bytes,
                created_ns: meta.created_ns,
                updated_ns: meta.updated_ns,
            }))
        })
        .await
}

async fn count_rows(connection: &turso::Connection, table: &str) -> Result<usize> {
    let sql = format!("SELECT count(*) FROM {table}");
    let mut rows = connection.query(&sql, ()).await?;
    let count = rows
        .next()
        .await?
        .map(|row| row.get::<i64>(0))
        .transpose()?
        .unwrap_or_default();
    Ok(usize::try_from(count).unwrap_or(0))
}

fn now_ns() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| {
            i64::try_from(duration.as_nanos()).unwrap_or(i64::MAX)
        })
}
