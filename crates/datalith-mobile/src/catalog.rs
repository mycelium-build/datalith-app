//! Provider paths are logical keys below an app-private root.
use crate::documentation::{DATA_DIR, DOCUMENTATION};
use crate::{MobileVault, VaultError};
use datalith_core::file_types::{FileKind, registered_file_types};
use datalith_vault::{CatalogState, VaultCatalog, source::Snapshot};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};

#[derive(Debug, Eq, PartialEq, uniffi::Enum)]
pub enum IndexState {
    Loading,
    Ready,
    Empty,
    Error,
}

#[derive(Default)]
struct Inventory {
    tracked: BTreeSet<PathBuf>,
    skipped: BTreeSet<String>,
}

#[derive(uniffi::Object)]
pub struct MobileCatalog {
    pub(crate) index: VaultCatalog,
    inventory: Arc<Mutex<Inventory>>,
    pending: Mutex<Option<Snapshot>>,
    failed: AtomicBool,
    pub(crate) session: Option<Arc<MobileVault>>,
    pub(crate) undo: Mutex<Vec<crate::operations::Deleted>>,
}

impl MobileVault {
    pub(crate) fn snapshot_file(&self, path: &str, files: &mut Snapshot) {
        let path = Path::new(path);
        if let Some(kind) = FileKind::for_path(path) {
            let text = if kind.capabilities().text_search {
                self.read_text(path.to_string_lossy().into_owned()).ok()
            } else {
                None
            };
            files.insert(path.to_owned(), text);
        }
    }

    fn snapshot(&self, inventory: &Mutex<Inventory>) -> Result<Snapshot, VaultError> {
        let mut files = Snapshot::new();
        let (entries, excluded) = self.listing()?;
        let mut seen = Inventory::default();
        seen.skipped.extend(
            excluded
                .into_iter()
                .filter(|p| !p.split('/').any(|part| part.starts_with('.'))),
        );
        for entry in entries.into_iter().filter(|e| !e.folder) {
            if files.contains_key(Path::new(&entry.path)) {
                return Err(VaultError::Conflict);
            }
            // Yield between reads to any save that started during the previous callback.
            drop(self.mutation.lock().map_err(|_| VaultError::Unavailable)?);
            self.snapshot_file(&entry.path, &mut files);
        }
        seen.record(&[], &files);
        *inventory.lock().map_err(|_| VaultError::Unavailable)? = seen;
        Ok(files)
    }

    pub(crate) fn catalogs(&self) -> Vec<Arc<MobileCatalog>> {
        self.active
            .lock()
            .map_or_default(|active| active.iter().filter_map(Weak::upgrade).collect())
    }

    pub(crate) fn changed(&self, removed: Vec<PathBuf>, files: Snapshot) {
        let mut active = self.catalogs().into_iter();
        if let Some(first) = active.next() {
            for other in active {
                other.update(removed.clone(), files.clone());
            }
            first.update(removed, files);
        }
    }

    pub(crate) fn saved(&self, path: PathBuf, data: &str) {
        let Some(kind) = FileKind::for_path(&path) else {
            return;
        };
        let body = kind.capabilities().text_search.then(|| data.to_owned());
        self.changed(Vec::new(), Snapshot::from([(path, body)]));
    }
}

impl Inventory {
    fn record(&mut self, removed: &[PathBuf], files: &Snapshot) {
        for path in removed {
            self.tracked.remove(path);
            self.skipped.remove(path.to_string_lossy().as_ref());
        }
        for (path, body) in files {
            self.tracked.insert(path.clone());
            let name = path.to_string_lossy();
            if body.is_none()
                && FileKind::for_path(path).is_some_and(|k| k.capabilities().text_search)
            {
                self.skipped.insert(name.into_owned());
            } else {
                self.skipped.remove(name.as_ref());
            }
        }
    }
}
#[uniffi::export]
impl MobileVault {
    /// # Errors
    /// Requires startup with an absolute app data directory and a stable grant identity.
    pub fn open_catalog(self: Arc<Self>, identity: &str) -> Result<Arc<MobileCatalog>, VaultError> {
        let data = DATA_DIR
            .get()
            .filter(|dir| dir.is_absolute() && !identity.is_empty())
            .ok_or(VaultError::Unavailable)?;
        let mut key = String::new();
        for byte in Sha256::digest(identity) {
            write!(key, "{byte:02x}").map_err(|_| VaultError::Unavailable)?;
        }
        let root = data.join("mobile-vaults").join(key);
        let inventory = Arc::new(Mutex::default());
        let target = inventory.clone();
        let session = self.clone();
        let scan = Arc::new(move || session.snapshot(&target).map_err(io::Error::other));
        let index = VaultCatalog::prepare_provider(root, scan, registered_file_types())
            .map_err(|_| VaultError::Unavailable)?;
        let catalog = Arc::new(MobileCatalog {
            index,
            inventory,
            pending: Mutex::new(Some(Snapshot::new())),
            failed: AtomicBool::new(false),
            session: Some(self.clone()),
            undo: Mutex::default(),
        });
        let _guard = self.mutation.lock().map_err(|_| VaultError::Unavailable)?;
        let mut active = self.active.lock().map_err(|_| VaultError::Unavailable)?;
        active.retain(|c| c.strong_count() > 0);
        active.push(Arc::downgrade(&catalog));
        drop(active);
        let worker = catalog.clone();
        std::thread::Builder::new()
            .name("mobile-catalog".into())
            .spawn(move || {
                let _ = worker.scan();
            })
            .map_err(|_| VaultError::Unavailable)?;
        Ok(catalog)
    }
}

/// # Errors
/// Returns an error if the embedded documentation cache cannot be opened.
#[uniffi::export]
pub fn documentation_catalog() -> Result<MobileCatalog, VaultError> {
    let index = std::thread::Builder::new()
        .stack_size(16 * 1024 * 1024)
        .spawn(|| VaultCatalog::open(&DOCUMENTATION.root(), registered_file_types()))
        .map_err(|_| VaultError::Unavailable)?
        .join()
        .map_err(|_| VaultError::Unavailable)?
        .map_err(|_| VaultError::Unavailable)?;
    Ok(MobileCatalog {
        index,
        inventory: Arc::default(),
        pending: Mutex::default(),
        failed: AtomicBool::new(false),
        session: None,
        undo: Mutex::default(),
    })
}
impl MobileCatalog {
    pub(crate) fn rebase_skipped(&self, from: &str, to: &str) {
        if let Ok(mut inventory) = self.inventory.lock() {
            inventory.skipped = inventory
                .skipped
                .iter()
                .map(|p| crate::operations::rebase(p, from, to))
                .collect();
        }
    }

    fn apply(&self, removed: Vec<PathBuf>, changes: Snapshot) -> Result<(), VaultError> {
        if removed.is_empty() && changes.is_empty() {
            return Ok(());
        }
        self.inventory
            .lock()
            .map_err(|_| VaultError::Unavailable)?
            .record(&removed, &changes);
        self.index
            .update_provider(removed, changes)
            .map_err(|_| VaultError::Unavailable)
    }

    pub(crate) fn update(&self, removed: Vec<PathBuf>, changes: Snapshot) {
        if let Ok(mut pending) = self.pending.lock()
            && let Some(queue) = pending.as_mut()
        {
            queue.extend(changes);
            return;
        }
        // A cache error must never make the caller retry a committed provider write.
        if self.apply(removed, changes).is_err() {
            self.failed.store(true, Ordering::Release);
        }
    }

    fn scan(&self) -> Result<(), VaultError> {
        let mut result = self.index.rescan().map_err(|_| VaultError::Unavailable);
        loop {
            let mut pending = self.pending.lock().map_err(|_| VaultError::Unavailable)?;
            let writes = pending.take().unwrap_or_default();
            if writes.is_empty() || result.is_err() {
                self.failed.store(result.is_err(), Ordering::Release);
                return result;
            }
            *pending = Some(Snapshot::new());
            drop(pending);
            result = self.apply(Vec::new(), writes);
        }
    }
}

#[uniffi::export]
impl MobileCatalog {
    #[must_use]
    pub fn skipped_files(&self) -> Vec<String> {
        self.inventory
            .lock()
            .map_or_default(|inventory| inventory.skipped.iter().cloned().collect())
    }

    #[must_use]
    pub fn state(&self) -> IndexState {
        if self.pending.lock().is_ok_and(|p| p.is_some()) {
            return IndexState::Loading;
        }
        if self.failed.load(Ordering::Acquire) {
            return IndexState::Error;
        }
        match self.index.state() {
            CatalogState::Syncing => IndexState::Loading,
            CatalogState::Failed => IndexState::Error,
            CatalogState::Ready
                if self.session.is_some()
                    && self.inventory.lock().is_ok_and(|i| i.tracked.is_empty()) =>
            {
                IndexState::Empty
            }
            CatalogState::Ready => IndexState::Ready,
        }
    }

    /// # Errors
    /// A failed provider scan leaves the previous index unavailable until a successful retry.
    pub fn refresh(&self) -> Result<(), VaultError> {
        let session = self.session.as_ref().ok_or(VaultError::Unavailable)?;
        {
            let _guard = session
                .mutation
                .lock()
                .map_err(|_| VaultError::Unavailable)?;
            let mut pending = self.pending.lock().map_err(|_| VaultError::Unavailable)?;
            if pending.is_some() {
                return Err(VaultError::Indexing);
            }
            *pending = Some(Snapshot::new());
        }
        self.scan()
    }
}
