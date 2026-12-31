//! Synchronization of private stores from relative provider paths.
use super::{CatalogState, VaultCatalog, sync};
use crate::db::run_blocking;
use crate::source::{Snapshot, VaultSource};
use anyhow::{Result, anyhow};
use datalith_core::file_types::RegisteredFileTypes;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

pub(super) type CreationDates = Vec<(PathBuf, i64)>;

fn lock<T>(mutex: &Mutex<T>) -> Result<MutexGuard<'_, T>> {
    mutex.lock().map_err(|_| anyhow!("Catalog lock poisoned"))
}

impl VaultCatalog {
    /// Open a provider whose owner coordinates the initial scan with incoming writes.
    /// # Errors
    /// Fails if private storage or the worker cannot be opened.
    pub fn prepare_provider(root: PathBuf, file_types: RegisteredFileTypes) -> Result<Self> {
        run_blocking("open", move || {
            Self::prepare(VaultSource::Provider(root), file_types)
        })?
    }

    /// Identify the committed search index paired with a provider inventory.
    pub(super) fn provider_stamp(&self) -> Result<u64> {
        anyhow::ensure!(matches!(self.inner.source, VaultSource::Provider(..)));
        let search = lock(&self.inner.search)?;
        Ok(search.indexer.index.load_metas()?.opstamp)
    }

    /// Resume a prepared provider only if both private stores still match its last scan.
    pub(super) fn resume_provider(
        &self,
        stamp: u64,
        paths: &super::pass::Versions,
    ) -> Result<Option<CreationDates>> {
        if self.provider_stamp()? != stamp {
            return Ok(None);
        }
        let database = self.inner.database.clone();
        let stored = run_blocking("inventory", move || {
            pollster::block_on(database.provider_dates())
        })??;
        if stored.len() != paths.len() || !stored.iter().all(|(p, _)| paths.contains_key(p)) {
            return Ok(None);
        }
        *lock(&self.inner.state)? = CatalogState::Ready;
        Ok(Some(stored))
    }

    // Creation time is independent of the content revision. Update old caches
    // and metadata-only changes without re-reading bodies or touching search.
    pub(super) fn refresh_dates(&self, mut dates: CreationDates, files: &Snapshot) -> Result<()> {
        dates.retain_mut(|(path, old)| {
            let Some(new) = files.get(path).and_then(|file| file.created_ns) else {
                return false;
            };
            std::mem::replace(old, new) != new
        });
        if !dates.is_empty() {
            let database = self.inner.database.clone();
            run_blocking("dates", move || {
                pollster::block_on(database.update_dates(dates))
            })??;
        }
        Ok(())
    }

    /// Apply relative provider paths without opening those paths on disk.
    pub(super) fn update_provider(&self, removed: Vec<PathBuf>, updates: Snapshot) -> Result<()> {
        let inner = self.inner.clone();
        anyhow::ensure!(matches!(inner.source, VaultSource::Provider(..)));
        run_blocking("update", move || {
            let _guard = lock(&inner.reconcile_lock)?;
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
            let indexer = lock(&inner.search)?.indexer.clone();
            indexer.apply_snapshot(&removed, &changed, Some(&updates))?;
            Ok(())
        })?
    }

    pub(super) fn rescan(&self, files: Snapshot) -> Result<()> {
        let inner = self.inner.clone();
        anyhow::ensure!(matches!(inner.source, VaultSource::Provider(..)));
        run_blocking("rescan", move || {
            sync::sync_on_background_thread(&inner, &inner.file_types, Some(&files));
        })?;
        anyhow::ensure!(self.state() == CatalogState::Ready);
        Ok(())
    }
}
