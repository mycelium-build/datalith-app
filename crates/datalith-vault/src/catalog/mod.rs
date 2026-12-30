use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, mpsc};

use anyhow::{Context, Result, anyhow};
use notify::RecommendedWatcher;

mod browse;
mod database;
mod sync;
#[cfg(test)]
mod tests;
mod types;

use database::{Backlink, CatalogDatabase};

use crate::db::run_blocking;
use crate::search::{DEFAULT_SEARCH_LIMIT, SearchEngine, SearchHit, hybrid, semantic};
use crate::source::VaultSource;
use crate::vectors::{self, VectorStoreCache, VectorStoreInfo};
use datalith_core::file_types::RegisteredFileTypes;
use datalith_core::links::qualified_target;

const CATALOG_INITIALIZATION_STACK_SIZE: usize = 16 * 1024 * 1024;

pub use types::*;

struct CatalogInner {
    source: VaultSource,
    database: CatalogDatabase,
    vectors: VectorStoreCache,
    file_types: RegisteredFileTypes,
    search: Mutex<SearchEngine>,
    subscribers: Mutex<Vec<mpsc::Sender<CatalogEvent>>>,
    watcher: Mutex<Option<RecommendedWatcher>>,
    state: Mutex<CatalogState>,
    reconcile_lock: Mutex<()>,
}

#[derive(Clone)]
pub struct VaultCatalog {
    inner: Arc<CatalogInner>,
}

impl VaultCatalog {
    /// Opens the vault catalog and starts its initial synchronization.
    ///
    /// # Errors
    /// Returns an error if the vault, database, index or synchronization thread cannot be opened.
    pub fn open(root: &Path, file_types: RegisteredFileTypes) -> Result<Self> {
        Self::open_source(VaultSource::for_root(root)?, file_types)
    }

    /// The private cache root is also the logical prefix of provider documents.
    /// No filesystem watcher runs here. Call rescan after external changes.
    ///
    /// # Errors
    /// Fails if private storage or the worker cannot be opened.
    pub fn open_provider(
        root: PathBuf,
        scan: crate::source::Scan,
        file_types: RegisteredFileTypes,
    ) -> Result<Self> {
        run_blocking("open", move || {
            Self::open_source(VaultSource::Provider(root, scan), file_types)
        })?
    }

    /// Open a provider whose owner coordinates the initial scan with incoming writes.
    /// # Errors
    /// Fails if private storage or the worker cannot be opened.
    pub fn prepare_provider(
        root: PathBuf,
        scan: crate::source::Scan,
        file_types: RegisteredFileTypes,
    ) -> Result<Self> {
        run_blocking("open", move || {
            Self::prepare(VaultSource::Provider(root, scan), file_types)
        })?
    }

    /// Identify the committed search index paired with a provider inventory.
    /// # Errors
    /// Fails for a non-provider source or an unavailable index.
    pub fn provider_stamp(&self) -> Result<u64> {
        anyhow::ensure!(matches!(self.inner.source, VaultSource::Provider(..)));
        let search = self
            .inner
            .search
            .lock()
            .map_err(|_| anyhow!("Search lock poisoned"))?;
        Ok(search.indexer.index.load_metas()?.opstamp)
    }

    /// Resume a prepared provider only if both private stores still match its last scan.
    /// # Errors
    /// Fails when the catalogue cannot be queried or the index is unavailable.
    pub fn resume_provider(
        &self,
        stamp: u64,
        paths: &std::collections::BTreeSet<PathBuf>,
    ) -> Result<bool> {
        if self.provider_stamp()? != stamp {
            return Ok(false);
        }
        let database = self.inner.database.clone();
        let stored = run_blocking("inventory", move || {
            pollster::block_on(database.stored_paths())
        })??;
        if stored.len() != paths.len() || !stored.iter().all(|p| paths.contains(p)) {
            return Ok(false);
        }
        *self
            .inner
            .state
            .lock()
            .map_err(|_| anyhow!("Catalog lock poisoned"))? = CatalogState::Ready;
        Ok(true)
    }

    /// Apply relative provider paths without opening those paths on disk.
    /// # Errors
    /// Fails on an invalid source, database transaction or index commit.
    pub fn update_provider(
        &self,
        removed: Vec<PathBuf>,
        updates: crate::source::Snapshot,
    ) -> Result<()> {
        let inner = self.inner.clone();
        anyhow::ensure!(matches!(inner.source, VaultSource::Provider(..)));
        run_blocking("update", move || {
            let _guard = inner
                .reconcile_lock
                .lock()
                .map_err(|_| anyhow!("Catalog lock poisoned"))?;
            let root = inner.source.root();
            // The database API uses paths under the current root. Provider
            // snapshots and search terms keep their portable relative keys.
            let changed: Vec<_> = updates.keys().cloned().collect();
            let rooted = |paths: &[PathBuf]| paths.iter().map(|p| root.join(p)).collect::<Vec<_>>();
            pollster::block_on(inner.database.synchronize_snapshot(
                &rooted(&removed),
                &rooted(&changed),
                &inner.file_types,
                Some(&updates),
            ))?;
            let indexer = inner
                .search
                .lock()
                .map_err(|_| anyhow!("Search lock poisoned"))?
                .indexer
                .clone();
            indexer.apply_snapshot(&removed, &changed, Some(&updates))?;
            Ok(())
        })?
    }

    /// # Errors
    /// Fails for a non-provider vault or if a scan could not be completed.
    pub fn rescan(&self) -> Result<()> {
        let inner = self.inner.clone();
        anyhow::ensure!(matches!(inner.source, VaultSource::Provider(..)));
        run_blocking("rescan", move || {
            sync::sync_on_background_thread(&inner, &inner.file_types);
        })?;
        anyhow::ensure!(self.state() == CatalogState::Ready);
        Ok(())
    }

    fn prepare(source: VaultSource, file_types: RegisteredFileTypes) -> Result<Self> {
        let root = &source.root().into_owned();
        let database = pollster::block_on(CatalogDatabase::open(root))?;
        let search = SearchEngine::open_existing(root, file_types.clone())?;

        let inner = Arc::new(CatalogInner {
            source,
            database,
            vectors: VectorStoreCache::new(),
            file_types,
            search: Mutex::new(search),
            subscribers: Mutex::new(Vec::new()),
            watcher: Mutex::new(None),
            state: Mutex::new(CatalogState::Syncing),
            reconcile_lock: Mutex::new(()),
        });
        Ok(Self { inner })
    }

    fn open_source(source: VaultSource, file_types: RegisteredFileTypes) -> Result<Self> {
        let catalog = Self::prepare(source, file_types.clone())?;
        let inner = catalog.inner.clone();

        std::thread::Builder::new()
            .name("vault-catalog-sync".into())
            .stack_size(CATALOG_INITIALIZATION_STACK_SIZE)
            .spawn(move || {
                sync::sync_on_background_thread(&inner, &file_types);
            })
            .context("Failed to start Vault Catalog sync thread")?;

        Ok(catalog)
    }

    #[cfg(any(test, feature = "test-support"))]
    /// # Panics
    /// Panics when synchronization exceeds the test timeout.
    pub fn wait_until_ready(&self, timeout: std::time::Duration) {
        let start = std::time::Instant::now();
        loop {
            let state = self.inner.state.lock().ok().map(|s| *s);
            if matches!(state, Some(CatalogState::Ready | CatalogState::Failed)) {
                break;
            }
            assert!(
                start.elapsed() <= timeout,
                "VaultCatalog sync did not complete within {timeout:?}"
            );
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }

    #[must_use]
    pub fn state(&self) -> CatalogState {
        self.inner
            .state
            .lock()
            .map_or(CatalogState::Syncing, |s| *s)
    }

    #[must_use]
    pub fn root(&self) -> PathBuf {
        self.inner.source.root().into_owned()
    }

    #[must_use]
    pub fn has_yaml_frontmatter(&self, path: &Path) -> bool {
        self.inner
            .file_types
            .capabilities(path)
            .is_some_and(|capabilities| capabilities.yaml_frontmatter)
    }

    /// Whether `path` has a registered file type with `text_search` capability.
    #[must_use]
    pub fn is_searchable(&self, path: &Path) -> bool {
        self.inner
            .file_types
            .capabilities(path)
            .is_some_and(|capabilities| capabilities.text_search)
    }

    #[must_use]
    pub fn paths(&self) -> Vec<PathBuf> {
        let database = self.inner.database.clone();
        run_blocking("paths", move || {
            pollster::block_on(database.stored_paths()).unwrap_or_default()
        })
        .unwrap_or_default()
    }

    #[must_use]
    pub(crate) fn document_stats(&self) -> Vec<(PathBuf, i64, i64)> {
        let database = self.inner.database.clone();
        run_blocking("document_stats", move || {
            pollster::block_on(database.stored_document_stats()).unwrap_or_default()
        })
        .unwrap_or_default()
    }

    /// Returns up to `limit` suggestions for a partially typed wiki-link target.
    ///
    /// Matching is case-insensitive over the display label and the vault-relative path.
    /// `excluded` is normally the note being edited and is left out of its own suggestions.
    ///
    /// Catalog failures are reported as an empty list.
    /// The popup already hides when there is nothing to show
    /// and a broken catalog must not interrupt typing.
    #[must_use]
    pub fn suggest_wiki_links(
        &self,
        query: &str,
        excluded: Option<&Path>,
        limit: usize,
    ) -> Vec<WikiLinkMatch> {
        // The first failure is logged; later ones are silent to avoid one warning per keystroke.
        static LOGGED_FAILURE: std::sync::Once = std::sync::Once::new();

        let database = self.inner.database.clone();
        let root = self.root();
        let excluded = excluded
            .and_then(|path| path.strip_prefix(&root).ok())
            .map(database::path_text);
        let query = query.to_lowercase();
        let result = run_blocking("wiki_links", move || {
            pollster::block_on(database.suggest_wiki_links(&query, excluded.as_deref(), limit))
        })
        .and_then(std::convert::identity);
        result.unwrap_or_else(|error| {
            LOGGED_FAILURE.call_once(|| {
                eprintln!("Wiki-link suggestions failed: {error}");
            });
            Vec::new()
        })
    }

    /// Resolves the target to insert for an accepted wiki-link suggestion.
    ///
    /// This is a single duplicate-name query, run once per accepted suggestion
    /// rather than on every keystroke. If the query fails, the qualified path
    /// is used because it is always safe.
    #[must_use]
    pub fn wiki_link_target(&self, path: &str, label: &str) -> String {
        let database = self.inner.database.clone();
        let path = path.to_string();
        let label = label.to_string();
        let fallback = qualified_target(&path);
        run_blocking("wiki_link_target", move || {
            pollster::block_on(database.wiki_link_target(&path, &label))
        })
        .ok()
        .and_then(Result::ok)
        .unwrap_or(fallback)
    }

    #[must_use]
    pub fn events(&self) -> mpsc::Receiver<CatalogEvent> {
        let (sender, receiver) = mpsc::channel();
        if let Ok(mut subscribers) = self.inner.subscribers.lock() {
            subscribers.push(sender);
        }
        receiver
    }

    #[must_use]
    pub fn search(&self, query: &str) -> Vec<SearchHit> {
        self.search_text(query, DEFAULT_SEARCH_LIMIT)
    }

    #[must_use]
    pub fn search_text(&self, query: &str, limit: usize) -> Vec<SearchHit> {
        let mut hits = self
            .inner
            .search
            .lock()
            .map_or_default(|search| search.search(query, limit));
        if let VaultSource::Provider(root, _) = &self.inner.source {
            for hit in &mut hits {
                hit.path = root.join(&hit.path);
            }
        }
        hits
    }

    /// Semantic cosine-similarity search against `store_id`, filtered to live catalog paths.
    ///
    /// # Errors
    ///
    /// Returns an error if the vector DB is missing, dimensions mismatch, or the query fails.
    pub fn search_semantic(
        &self,
        store_id: &str,
        query_vector: &[f32],
        limit: usize,
    ) -> Result<Vec<SearchHit>> {
        let live_paths: HashSet<PathBuf> = self.paths().into_iter().collect();
        semantic::search(
            &self.inner.vectors,
            &self.root(),
            store_id,
            &live_paths,
            query_vector,
            limit,
        )
    }

    /// Hybrid search combining full-text and semantic results via weighted RRF.
    ///
    /// `semantic_weight` is clamped to `0.0..=1.0` (`0.0` = full text, `1.0` = full semantic).
    ///
    /// # Errors
    ///
    /// Returns an error if semantic retrieval fails when `semantic_weight > 0.0`.
    pub fn search_hybrid(
        &self,
        store_id: &str,
        query: &str,
        query_vector: &[f32],
        semantic_weight: f32,
        limit: usize,
    ) -> Result<Vec<SearchHit>> {
        let weight = semantic_weight.clamp(0.0, 1.0);
        if weight <= 0.0 {
            return Ok(self.search_text(query, limit));
        }
        if weight >= 1.0 {
            return self.search_semantic(store_id, query_vector, limit);
        }
        let candidate_limit = limit.saturating_mul(3).max(50);
        let text_hits = self.search_text(query, candidate_limit);
        let semantic_hits = self.search_semantic(store_id, query_vector, candidate_limit)?;
        Ok(hybrid::fuse(text_hits, semantic_hits, weight, limit))
    }

    pub(crate) fn vector_stores_cache(&self) -> &VectorStoreCache {
        &self.inner.vectors
    }

    /// Drop any cached handle for `store_id` (for example after an atomic rebuild or before deletion).
    pub fn evict_vector_store(&self, store_id: &str) {
        self.inner.vectors.evict(store_id);
    }

    /// List all vector databases present in this vault.
    ///
    /// # Errors
    ///
    /// Returns an error if the vectors directory cannot be read.
    pub fn vector_stores(&self) -> Result<Vec<VectorStoreInfo>> {
        vectors::list_stores(&self.root())
    }

    /// Whether a ready vector DB (with at least one indexed chunk) exists for `(provider, model_id)`.
    #[must_use]
    pub fn has_ready_vector_store(&self, provider: &str, model_id: &str) -> bool {
        vectors::has_ready_store(&self.root(), provider, model_id)
    }

    #[must_use]
    pub fn resolve(&self, authored: &str) -> Option<PathBuf> {
        let database = self.inner.database.clone();
        let authored = authored.to_string();
        run_blocking("resolve", move || {
            pollster::block_on(database.resolve_path(&authored)).unwrap_or_default()
        })
        .unwrap_or_default()
    }

    #[must_use]
    pub fn resolve_paths(
        &self,
        targets: std::collections::BTreeSet<String>,
    ) -> std::collections::BTreeMap<String, Option<PathBuf>> {
        let database = self.inner.database.clone();
        run_blocking("resolve", move || {
            pollster::block_on(database.resolve_paths(targets)).unwrap_or_default()
        })
        .unwrap_or_default()
    }

    /// Relative source, ordinal and authored target, including unresolved links.
    /// Providers can resolve these against a fresh listing before moving a file.
    /// # Errors
    /// Returns an error if the catalog cannot be read.
    pub fn authored_links(&self) -> Result<Vec<(String, usize, String)>> {
        let database = self.inner.database.clone();
        run_blocking("authored-links", move || {
            pollster::block_on(database.authored_links())
        })?
    }

    pub(crate) fn backlinks_under(&self, target: &Path) -> Result<Vec<Backlink>> {
        let root = self.root();
        let database = self.inner.database.clone();
        let target = target.to_path_buf();
        run_blocking("backlinks", move || {
            pollster::block_on(database.backlinks_under(&target)).map(|links| {
                links
                    .into_iter()
                    .map(|mut link| {
                        link.source = root.join(link.source);
                        link.target_path = root.join(link.target_path);
                        link
                    })
                    .collect()
            })
        })?
    }

    /// Reconciles the given paths into the database synchronously
    /// (blocking until done).
    /// Lets a caller that just wrote to disk guarantee that a following `query_base` sees the fresh frontmatter,
    /// instead of losing the race against the async notify watcher.
    pub fn refresh_paths(&self, paths: Vec<PathBuf>) {
        let inner = self.inner.clone();
        let _ = run_blocking("refresh", move || sync::reconcile_paths(&inner, paths));
    }

    pub(crate) async fn query_on_worker(
        &self,
        query: BaseQuery,
        cancelled: &std::sync::atomic::AtomicBool,
    ) -> Result<BaseSelection> {
        self.inner
            .database
            .query_cancellable(query, cancelled)
            .await
    }

    // Callers await from UI code even though the body runs on a blocking thread.
    #[allow(clippy::unused_async, clippy::unused_async_trait_impl)]
    ///
    /// # Errors
    /// Returns an error if the selection cannot be compiled or queried.
    pub async fn query_base(&self, query: BaseQuery) -> Result<BaseSelection> {
        let database = self.inner.database.clone();
        run_blocking("query", move || {
            pollster::block_on(database.query_base(query))
        })?
    }
}
