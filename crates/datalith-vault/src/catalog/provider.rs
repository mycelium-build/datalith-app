//! Synchronization of private stores from relative provider paths.
use super::{CatalogState, VaultCatalog, sync};
use crate::db::run_blocking;
use crate::source::VaultSource;
use anyhow::{Result, anyhow};
use datalith_core::file_types::RegisteredFileTypes;
use std::path::PathBuf;

impl VaultCatalog {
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
}
