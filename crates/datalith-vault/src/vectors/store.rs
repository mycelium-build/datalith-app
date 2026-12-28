//! Per-model Turso vector database storage and multi-store management.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, anyhow, ensure};
use conv::ConvUtil as _;
use turso::Value;

use super::chunker::{ChunkConfig, DEFAULT_CHUNK_OVERLAP, DEFAULT_CHUNK_SIZE, NoteChunk};
use super::schema::{encode_vector_json, initialize_schema, verify_schema_version};

const VECTORS_DIR_NAME: &str = "vectors";
pub(super) const VECTOR_WORKER_STACK_SIZE: usize = 8 * 1024 * 1024;
const MAX_SLUG_CHARS: usize = 24;
const DELETE_BATCH_SIZE: usize = 64;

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

    run_vector_blocking("list", move || {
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
    run_vector_blocking("info", move || pollster::block_on(read_store_info(&path)))?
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
/// # Errors
///
/// Returns an error if the database cannot be opened or updated.
pub fn prune_store_paths(root: &Path, id: &str, removed: &[PathBuf]) -> Result<usize> {
    if removed.is_empty() {
        return Ok(0);
    }
    let db_path = store_db_path(root, id)?;
    if !db_path.is_file() {
        return Ok(0);
    }
    let root = root.to_path_buf();
    let removed = removed.to_vec();
    run_vector_blocking("prune", move || {
        pollster::block_on(async {
            let store = VectorStore::open_writable(&db_path).await?;
            store.prune_paths(&root, &removed).await
        })
    })?
}

/// Query a vector DB by cosine distance for the top `chunk_limit` chunks.
///
/// # Errors
///
/// Returns an error if the DB is missing, vector dimensions mismatch, or the query fails.
pub fn search_store_chunks(
    root: &Path,
    id: &str,
    query_vector: &[f32],
    chunk_limit: usize,
) -> Result<Vec<VectorChunkHit>> {
    if chunk_limit == 0 {
        return Ok(Vec::new());
    }
    let db_path = store_db_path(root, id)?;
    ensure!(
        db_path.is_file(),
        "No vector database found for id {id}. Build it first."
    );
    let root = root.to_path_buf();
    let query_vector = query_vector.to_vec();
    run_vector_blocking("search", move || {
        pollster::block_on(async {
            let store = VectorStore::open_read_only(&db_path).await?;
            store.search_chunks(&root, &query_vector, chunk_limit).await
        })
    })?
}

pub(super) fn remove_db_files(db_path: &Path) -> Result<()> {
    for suffix in ["", "-wal", "-shm"] {
        let mut os = db_path.as_os_str().to_os_string();
        os.push(suffix);
        let candidate = PathBuf::from(os);
        if let Err(error) = fs::remove_file(&candidate)
            && error.kind() != std::io::ErrorKind::NotFound
        {
            return Err(error)
                .with_context(|| format!("Failed to remove vector file {}", candidate.display()));
        }
    }
    Ok(())
}

/// Open handle to one per-model Turso vector database.
pub(super) struct VectorStore {
    connection: turso::Connection,
}

impl VectorStore {
    /// Open an existing vector database for read-only inspection or search (no DDL or WAL writes).
    pub(super) async fn open_read_only(db_path: &Path) -> Result<Self> {
        ensure!(
            db_path.is_file(),
            "Vector database {} does not exist",
            db_path.display()
        );
        let db_path_text = db_path
            .to_str()
            .ok_or_else(|| anyhow!("Vector database path is not UTF-8"))?;
        let database = turso::Builder::new_local(db_path_text)
            .build()
            .await
            .with_context(|| format!("Failed to open vector database {}", db_path.display()))?;
        let connection = database.connect()?;
        drop(database);
        connection.busy_timeout(Duration::from_secs(5))?;
        verify_schema_version(&connection, db_path).await?;
        Ok(Self { connection })
    }

    /// Open (or create) a vector database for write operations (sync, regen, prune).
    pub(super) async fn open_writable(db_path: &Path) -> Result<Self> {
        if let Some(parent) = db_path.parent() {
            fs::create_dir_all(parent).with_context(|| {
                format!("Failed to create vectors directory {}", parent.display())
            })?;
        }
        let db_path_text = db_path
            .to_str()
            .ok_or_else(|| anyhow!("Vector database path is not UTF-8"))?;
        let database = turso::Builder::new_local(db_path_text)
            .build()
            .await
            .with_context(|| format!("Failed to open vector database {}", db_path.display()))?;
        let connection = database.connect()?;
        drop(database);
        connection.busy_timeout(Duration::from_secs(5))?;
        connection.execute("PRAGMA foreign_keys = ON", ()).await?;
        connection
            .execute("PRAGMA synchronous = NORMAL", ())
            .await?;
        initialize_schema(&connection, db_path).await?;
        Ok(Self { connection })
    }

    pub(super) async fn read_meta(&self) -> Result<Option<StoreMetaRow>> {
        let mut rows = self
            .connection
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

    pub(super) async fn ensure_meta(
        &self,
        init: &StoreInit<'_>,
        detected_dimensions: usize,
    ) -> Result<()> {
        let now = now_ns();
        let existing = self.read_meta().await?;
        if let Some(meta) = existing {
            if meta.dimensions == 0 && detected_dimensions > 0 {
                self.connection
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
        self.connection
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

    pub(super) async fn stored_meta(&self) -> Result<HashMap<String, StoredDocMeta>> {
        let mut rows = self
            .connection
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
        self.connection.execute("BEGIN IMMEDIATE", ()).await?;
        let result = async {
            self.ensure_meta(init, detected_dims).await?;
            for doc in documents {
                self.connection
                    .execute(
                        "INSERT INTO indexed_documents(path, size_bytes, modified_ns, updated_ns) \
                         VALUES (?1, ?2, ?3, ?4) \
                         ON CONFLICT(path) DO UPDATE SET \
                            size_bytes = excluded.size_bytes, \
                            modified_ns = excluded.modified_ns, \
                            updated_ns = excluded.updated_ns",
                        (doc.relative_path, doc.meta.size_bytes, doc.meta.modified_ns, now),
                    )
                    .await?;
                self.connection
                    .execute("DELETE FROM chunks WHERE path = ?1", [doc.relative_path])
                    .await?;
                for (chunk, vector) in &doc.chunks {
                    let encoded = encode_vector_json(vector)?;
                    self.connection
                        .execute(
                            "INSERT INTO chunks(\
                                path, chunk_index, heading, content, char_start, char_end, embedding\
                             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, vector32(?7))",
                            (
                                doc.relative_path,
                                i64::try_from(chunk.chunk_index).unwrap_or(i64::MAX),
                                chunk.heading.as_str(),
                                chunk.content.as_str(),
                                i64::try_from(chunk.char_start).unwrap_or(i64::MAX),
                                i64::try_from(chunk.char_end).unwrap_or(i64::MAX),
                                encoded.as_str(),
                            ),
                        )
                        .await?;
                }
            }
            self.connection
                .execute("UPDATE store_meta SET updated_ns = ?1 WHERE id = 1", [now])
                .await?;
            Ok::<_, anyhow::Error>(detected_dims)
        }
        .await;

        match result {
            Ok(dims) => {
                self.connection.execute("COMMIT", ()).await?;
                Ok(dims)
            }
            Err(error) => {
                let _ = self.connection.execute("ROLLBACK", ()).await;
                Err(error)
            }
        }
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
        self.connection.execute("BEGIN IMMEDIATE", ()).await?;
        let result = async {
            let mut deleted: usize = 0;
            for batch in relative_paths.chunks(DELETE_BATCH_SIZE) {
                let placeholders = (1..=batch.len())
                    .map(|index| format!("?{index}"))
                    .collect::<Vec<_>>()
                    .join(",");
                let sql = format!("DELETE FROM indexed_documents WHERE path IN ({placeholders})");
                let params: Vec<Value> = batch.iter().map(|p| Value::Text(p.clone())).collect();
                let changed = self
                    .connection
                    .execute(sql, turso::params_from_iter(params))
                    .await?;
                deleted = deleted.saturating_add(usize::try_from(changed).unwrap_or(0));
            }
            if deleted > 0 {
                self.connection
                    .execute("UPDATE store_meta SET updated_ns = ?1 WHERE id = 1", [now])
                    .await?;
            }
            Ok::<_, anyhow::Error>(deleted)
        }
        .await;

        match result {
            Ok(deleted) => {
                self.connection.execute("COMMIT", ()).await?;
                Ok(deleted)
            }
            Err(error) => {
                let _ = self.connection.execute("ROLLBACK", ()).await;
                Err(error)
            }
        }
    }

    pub(super) async fn search_chunks(
        &self,
        vault_root: &Path,
        query_vector: &[f32],
        limit: usize,
    ) -> Result<Vec<VectorChunkHit>> {
        if let Some(meta) = self.read_meta().await?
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
        let encoded = encode_vector_json(query_vector)?;
        let mut rows = self
            .connection
            .query(
                "SELECT path, heading, content, \
                 vector_distance_cos(embedding, vector32(?1)) AS distance \
                 FROM chunks \
                 ORDER BY distance ASC",
                [encoded.as_str()],
            )
            .await?;

        let mut seen_paths = HashSet::with_capacity(limit);
        let mut hits = Vec::with_capacity(limit);
        while let Some(row) = rows.next().await? {
            let distance = row.get::<f64>(3)?;
            if !distance.is_finite() {
                continue;
            }
            let rel_path = row.get::<String>(0)?;
            if !seen_paths.insert(rel_path.clone()) {
                continue;
            }
            let heading = row.get::<String>(1)?;
            let content = row.get::<String>(2)?;
            let similarity = (1.0 - distance).clamp(0.0, 1.0);
            let score = similarity.approx_as::<f32>().unwrap_or(0.0);
            hits.push(VectorChunkHit {
                path: vault_root.join(rel_path),
                heading,
                content,
                distance,
                score,
            });
            if hits.len() >= limit {
                break;
            }
        }
        Ok(hits)
    }

    pub(super) async fn checkpoint(self) -> Result<()> {
        let mut rows = self
            .connection
            .query("PRAGMA wal_checkpoint(TRUNCATE)", ())
            .await?;
        let _ = rows.next().await?;
        Ok(())
    }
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
    let store = VectorStore::open_read_only(db_path).await?;
    let Some(meta) = store.read_meta().await? else {
        return Ok(None);
    };
    let document_count = count_rows(&store.connection, "indexed_documents").await?;
    let chunk_count = count_rows(&store.connection, "chunks").await?;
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

fn db_disk_size(db_path: &Path) -> u64 {
    let mut total: u64 = 0;
    for suffix in ["", "-wal", "-shm"] {
        let mut os = db_path.as_os_str().to_os_string();
        os.push(suffix);
        if let Ok(meta) = fs::metadata(PathBuf::from(os)) {
            total = total.saturating_add(meta.len());
        }
    }
    total
}

fn now_ns() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| {
            i64::try_from(duration.as_nanos()).unwrap_or(i64::MAX)
        })
}

pub(super) fn run_vector_blocking<T>(
    label: &str,
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T>
where
    T: Send + 'static,
{
    std::thread::Builder::new()
        .name(format!("vault-vectors-{label}"))
        .stack_size(VECTOR_WORKER_STACK_SIZE)
        .spawn(work)
        .context("Failed to start vector worker thread")?
        .join()
        .map_err(|_| anyhow!("Vector {label} thread panicked"))
}
