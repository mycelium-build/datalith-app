//! Provider paths are logical keys below an app-private root.
use crate::documentation::{DATA_DIR, DOCUMENTATION};
use crate::{DocumentInfo, Entry, file_tree, storage::validate};
use crate::{MobileVault, VaultError};
use datalith_core::file_types::{FileKind, registered_file_types};
use datalith_vault::{
    CatalogState, VaultCatalog,
    catalog::pass::{Inventory, Pass, PassError, Priority},
    source::{ProviderFile, Snapshot},
};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak, mpsc};
use std::time::Duration;

mod verification;
use verification::Verification;
pub use verification::{VerificationProgress, VerificationState};

const MAX_READS: usize = 8;
const READ_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Debug, Eq, PartialEq, uniffi::Enum)]
pub enum IndexState {
    Loading,
    Ready,
    Empty,
    Error,
}

impl<T> From<std::sync::PoisonError<T>> for VaultError {
    fn from(_: std::sync::PoisonError<T>) -> Self {
        Self::Unavailable
    }
}

impl From<PassError> for VaultError {
    fn from(error: PassError) -> Self {
        match error {
            PassError::CacheBusy => Self::CacheBusy,
            PassError::Unavailable => Self::Unavailable,
        }
    }
}

#[derive(uniffi::Object)]
pub struct MobileCatalog {
    pub(crate) index: VaultCatalog,
    pass: Pass<Vec<Entry>>,
    failed: AtomicBool,
    cache_busy: AtomicBool,
    retry_queued: AtomicBool,
    verification: Mutex<Verification>,
    owner: Weak<Self>,
    pub(crate) session: Option<Arc<MobileVault>>,
}

impl MobileVault {
    pub(crate) fn snapshot_file(&self, path: &str, files: &mut Snapshot, size: Option<usize>) {
        let key = Path::new(path);
        if let Some(kind) = FileKind::for_path(key) {
            let body = kind
                .capabilities()
                .text_search
                .then(|| self.read_text(path.to_owned()).ok())
                .flatten();
            let size_bytes = size.and_then(|len| u64::try_from(len).ok());
            files.insert(
                key.to_owned(),
                ProviderFile {
                    body,
                    size_bytes,
                    ..ProviderFile::default()
                },
            );
        }
    }

    fn scan_read(&self, path: &Path, ready: &impl Fn() -> bool) -> Option<String> {
        {
            // A read admitted before pause can still be in the provider.
            // Wait for that path only, without holding the mutation lock.
            let (mut active, wait) = self
                .read_finished
                .wait_timeout_while(self.reading.lock().ok()?, READ_TIMEOUT, |paths| {
                    paths.contains(path)
                })
                .ok()?;
            if wait.timed_out()
                || active.len() >= MAX_READS
                || !ready()
                || !active.insert(path.to_owned())
            {
                return None;
            }
        }
        let result = self
            .provider
            .read(path.to_string_lossy().into_owned())
            .ok()
            .and_then(|b| String::from_utf8(b).ok());
        self.reading.lock().ok()?.remove(path);
        self.read_finished.notify_all();
        result
    }

    fn read_batch(
        self: &Arc<Self>,
        paths: &BTreeSet<PathBuf>,
        limit: usize,
        cursor: Option<&Path>,
        priority: Option<&Arc<Mutex<Priority>>>,
        ready: impl Fn() -> bool + Clone + Send + 'static,
    ) -> Result<mpsc::Receiver<(PathBuf, Option<String>)>, VaultError> {
        let mut queue = paths.iter().cloned().collect::<Vec<_>>();
        if let Some(last) = cursor {
            let at = queue.partition_point(|p| p.as_path() < last);
            queue.rotate_left(at);
        }
        let jobs = Arc::new(Mutex::new(queue));
        let (sender, receiver) = mpsc::sync_channel(0);
        let slots = MAX_READS.saturating_sub(self.reading.lock()?.len());
        for _ in 0..slots.min(paths.len()).min(limit) {
            let ready = ready.clone();
            let jobs = jobs.clone();
            let priority = priority.cloned();
            let sender = sender.clone();
            let vault = self.clone();
            std::thread::Builder::new()
                .name("catalog-read".into())
                .spawn(move || {
                    while let Some(path) = jobs.lock().ok().and_then(|mut queue| match &priority {
                        Some(order) => order.lock().ok()?.next(&mut queue),
                        None => queue.pop(),
                    }) {
                        // Yield to a pending write, but never hold the mutation lock
                        // while waiting on provider I/O.
                        if vault.mutation.lock().is_err() || !ready() {
                            break;
                        }
                        let body = vault.scan_read(&path, &ready);
                        if sender.send((path, body)).is_err() {
                            break;
                        }
                    }
                })
                .map_err(|_| VaultError::Unavailable)?;
        }
        Ok(receiver)
    }

    fn scan_listing(&self, seen: &mut Inventory<Vec<Entry>>) -> Result<Vec<Entry>, VaultError> {
        let mut names = Vec::new();
        let mut folders = Vec::new();
        for entry in self.provider.list()? {
            let path = entry.path;
            if validate(&path).is_err() {
                if !path.split('/').any(|part| part.starts_with('.')) {
                    seen.skipped.insert(path);
                }
                continue;
            }
            if entry.folder {
                folders.push(path);
                continue;
            }
            if !entry.available {
                seen.skipped.insert(path.clone());
            }
            let file = ProviderFile {
                size_bytes: entry.size_bytes,
                modified_ns: entry.modified_ns,
                created_ns: entry.created_ns,
                body: None,
            };
            if !seen.track(&path, file, entry.revision, entry.weak_metadata) {
                return Err(VaultError::Conflict);
            }
            names.push(path);
        }
        Ok(file_tree(names, folders))
    }

    pub(crate) fn catalogs(&self) -> Vec<Arc<MobileCatalog>> {
        self.active
            .lock()
            .map_or_default(|active| active.iter().filter_map(Weak::upgrade).collect())
    }

    pub(crate) fn changed(&self, removed: Vec<PathBuf>, mut files: Snapshot) {
        // A successful write has no provider timestamp until the next listing.
        let now = datalith_vault::catalog::pass::now_ns();
        for file in files.values_mut() {
            file.modified_ns = now;
        }
        let active = self.catalogs();
        if let Some((first, rest)) = active.split_first() {
            for other in rest {
                other.update(removed.clone(), files.clone());
            }
            first.update(removed, files);
        }
    }

    pub(crate) fn saved(&self, path: PathBuf, data: &[u8]) {
        let Some(kind) = FileKind::for_path(&path) else {
            return;
        };
        let file = ProviderFile {
            body: kind
                .capabilities()
                .text_search
                .then(|| std::str::from_utf8(data).ok().map(str::to_owned))
                .flatten(),
            size_bytes: u64::try_from(data.len()).ok(),
            ..ProviderFile::default()
        };
        self.changed(Vec::new(), Snapshot::from([(path, file)]));
    }
}

pub fn private_root(identity: &str) -> Result<PathBuf, VaultError> {
    let data = DATA_DIR
        .get()
        .filter(|dir| dir.is_absolute() && !identity.is_empty())
        .ok_or(VaultError::Unavailable)?;
    let mut key = String::new();
    for byte in Sha256::digest(identity) {
        write!(key, "{byte:02x}").map_err(|_| VaultError::Unavailable)?;
    }
    let root = data.join("mobile-vaults").join(key);
    crate::operations::backups::migrate(&root)?;
    Ok(root)
}

#[uniffi::export]
impl MobileVault {
    /// # Errors
    /// Requires startup with an absolute app data directory and a stable grant identity.
    pub fn open_catalog(self: Arc<Self>, identity: &str) -> Result<Arc<MobileCatalog>, VaultError> {
        self.open_prioritized(identity, Vec::new())
    }

    /// The first path is the selected note, followed by recently opened documents.
    /// # Errors
    /// Requires a stable grant identity and writable private storage.
    pub fn open_prioritized(
        self: Arc<Self>,
        identity: &str,
        paths: Vec<String>,
    ) -> Result<Arc<MobileCatalog>, VaultError> {
        let (index, pass) = Pass::open(private_root(identity)?, paths)?;
        let catalog = Arc::new_cyclic(|owner| MobileCatalog {
            owner: owner.clone(),
            verification: Mutex::default(),
            index,
            pass,
            failed: AtomicBool::new(false),
            cache_busy: AtomicBool::new(false),
            retry_queued: AtomicBool::new(false),
            session: Some(self.clone()),
        });
        let _guard = self.mutation.lock()?;
        let mut active = self.active.lock()?;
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
        owner: Weak::new(),
        verification: Mutex::default(),
        index,
        pass: Pass::default(),
        failed: AtomicBool::new(false),
        cache_busy: AtomicBool::new(false),
        retry_queued: AtomicBool::new(false),
        session: None,
    })
}
impl MobileCatalog {
    pub(crate) fn link_paths(&self) -> crate::files::LinkPaths {
        use crate::files::LinkPaths;
        if self.session.is_some() {
            let Ok(i) = self.pass.inventory.lock() else {
                return LinkPaths::default();
            };
            return LinkPaths::new(i.paths().filter_map(|path| path.to_str()));
        }
        let root = self.index.root();
        LinkPaths::new(
            self.index
                .paths()
                .iter()
                .filter_map(|p| p.strip_prefix(&root).ok()?.to_str()),
        )
    }

    pub(crate) fn rebase_skipped(&self, from: &str, to: &str) {
        if let Ok(mut i) = self.pass.inventory.lock() {
            i.skipped = i
                .skipped
                .iter()
                .map(|p| crate::operations::rebase(p, from, to))
                .collect();
        }
    }

    pub(crate) fn update(&self, removed: Vec<PathBuf>, changes: Snapshot) {
        if let Ok(mut pending) = self.pass.pending.lock()
            && let Some(queue) = pending.as_mut()
        {
            if let Ok(mut inventory) = self.pass.inventory.lock() {
                inventory.record(&removed, &changes);
            }
            queue.extend(changes);
            return;
        }
        // A cache error must never make the caller retry a committed provider write.
        if let Err(error) = self.pass.update(&self.index, removed, changes) {
            self.update_failed(&error.into());
        }
    }

    fn update_failed(&self, error: &VaultError) {
        self.cache_busy
            .store(matches!(error, VaultError::CacheBusy), Ordering::Release);
        self.failed.store(true, Ordering::Release);
        self.retry_scan();
    }

    // Re-read the provider instead of replaying a write that may already be obsolete.
    fn retry_scan(&self) {
        if self.pass.cancelled.load(Ordering::Acquire)
            || self.retry_queued.swap(true, Ordering::AcqRel)
        {
            return;
        }
        let owner = self.owner.clone();
        if std::thread::Builder::new()
            .name("catalog-retry".into())
            .spawn(move || {
                std::thread::sleep(Duration::from_millis(500));
                if let Some(catalog) = owner.upgrade() {
                    catalog.retry_queued.store(false, Ordering::Release);
                    if catalog.failed.load(Ordering::Acquire) {
                        let _ = catalog.refresh();
                    }
                }
            })
            .is_err()
        {
            self.retry_queued.store(false, Ordering::Release);
        }
    }

    pub(crate) fn exclude_pending(
        &self,
        root: &Path,
        hits: &mut Vec<datalith_vault::search::SearchHit>,
    ) {
        if let Ok(pending) = self.pass.pending.lock()
            && let Some(changes) = pending.as_ref()
        {
            hits.retain(|hit| {
                hit.path
                    .strip_prefix(root)
                    .is_ok_and(|path| !changes.contains_key(path))
            });
        }
    }

    fn reconcile(&self) -> Result<(), VaultError> {
        let session = self.session.as_ref().ok_or(VaultError::Unavailable)?;
        let cancelled = self.pass.cancelled.clone();
        self.pass.run(
            &self.index,
            |text| Sha256::digest(text).into(),
            |seen| session.scan_listing(seen),
            |paths, priority| {
                let active = move || !cancelled.load(Ordering::Acquire);
                let reads = session.read_batch(paths, MAX_READS, None, Some(priority), active)?;
                // Abandon stalled foreign callbacks without releasing their read slots.
                Ok(std::iter::from_fn(move || {
                    reads.recv_timeout(READ_TIMEOUT).ok()
                }))
            },
        )?;
        self.pass.check_active().map_err(Into::into)
    }

    fn scan(&self) -> Result<(), VaultError> {
        // Preserve unresolved work for retry without disabling the whole vault.
        let _ = self.clean_restore_stages();
        let _ = self.recover_move();
        let mut result = self.reconcile();
        loop {
            let mut pending = self.pass.pending.lock()?;
            let writes = pending.take().unwrap_or_default();
            if writes.is_empty() || result.is_err() {
                self.cache_busy.store(
                    matches!(&result, Err(VaultError::CacheBusy)),
                    Ordering::Release,
                );
                self.failed.store(result.is_err(), Ordering::Release);
                if result.is_ok() {
                    self.begin_verification()?;
                } else if matches!(result, Err(VaultError::CacheBusy)) {
                    self.retry_scan();
                }
                return result;
            }
            *pending = Some(Snapshot::new());
            drop(pending);
            result = self
                .pass
                .update(&self.index, Vec::new(), writes)
                .map_err(Into::into);
        }
    }
}

#[uniffi::export]
impl MobileCatalog {
    #[must_use]
    /// A hint for display only. Never use cached paths to authorize a write.
    pub fn cached_tree(&self) -> Vec<Entry> {
        let root = self.index.root();
        let files = self
            .index
            .paths()
            .into_iter()
            .filter_map(|p| p.strip_prefix(&root).ok()?.to_str().map(str::to_owned))
            .filter(|p| validate(p).is_ok())
            .collect();
        file_tree(files, Vec::new())
    }

    #[must_use]
    pub fn search_revision(&self) -> u64 {
        self.pass.revision.load(Ordering::Acquire)
    }

    /// Slow the producer while the user is interacting. The synchronous
    /// channel bounds outstanding provider reads even during a long gesture.
    pub fn user_activity(&self) {
        self.defer_verification();
        if let Ok(mut p) = self.pass.priority.lock() {
            p.interaction = Some(std::time::Instant::now());
        }
    }

    pub fn prioritize(&self, path: String) {
        if self.state() == IndexState::Loading
            && let Ok(mut p) = self.pass.priority.lock()
        {
            p.paths.push(path.into());
        }
    }

    /// Called only when the owning window leaves this grant.
    pub fn cancel_scan(&self) {
        self.pass.cancelled.store(true, Ordering::Release);
        let _ = self.cancel_verification();
    }

    /// Link resolution needs the complete list of names, not the text index.
    #[must_use]
    pub fn awaiting_listing(&self) -> bool {
        self.state() == IndexState::Loading
            && self.pass.inventory.lock().is_ok_and(|i| i.tree.is_none())
    }

    #[must_use]
    /// The most recent scan listing, visible before any text reads. Use session.entries
    /// for the live tree after structural changes.
    pub fn scan_tree(&self) -> Option<Vec<Entry>> {
        self.pass.inventory.lock().ok()?.tree.clone()
    }

    /// True only for a file whose size, date and version match the last complete pass,
    /// so a notification about it needs no new pass. Any doubt gives false.
    #[must_use]
    pub fn is_unchanged(&self, document: &DocumentInfo) -> bool {
        let (Some(size), Some(modified), Some(token)) = (
            document.size_bytes,
            document.modified_ns,
            document.revision.as_deref(),
        ) else {
            return false;
        };
        !document.folder
            && document.available
            && self.state() == IndexState::Ready
            && self
                .pass
                .inventory
                .lock()
                .is_ok_and(|i| i.is_current(&document.path, size, modified, token))
    }

    #[must_use]
    pub fn skipped_files(&self) -> Vec<String> {
        let Ok(i) = self.pass.inventory.lock() else {
            return Vec::new();
        };
        i.skipped.iter().cloned().collect()
    }

    #[must_use]
    pub fn cache_busy(&self) -> bool {
        self.state() == IndexState::Error && self.cache_busy.load(Ordering::Acquire)
    }

    #[must_use]
    pub fn state(&self) -> IndexState {
        if self.pass.cancelled.load(Ordering::Acquire) {
            return IndexState::Error;
        }
        if self.pass.pending.lock().is_ok_and(|p| p.is_some()) {
            return IndexState::Loading;
        }
        if self.failed.load(Ordering::Acquire) {
            return IndexState::Error;
        }
        match self.index.state() {
            CatalogState::Syncing => IndexState::Loading,
            CatalogState::Failed => IndexState::Error,
            CatalogState::Ready if self.session.is_some() && self.pass.is_empty() => {
                IndexState::Empty
            }
            CatalogState::Ready => IndexState::Ready,
        }
    }

    /// # Errors
    /// A failed provider scan leaves the previous index unavailable until a successful retry.
    pub fn refresh(&self) -> Result<(), VaultError> {
        self.pass.check_active()?;
        let session = self.session.as_ref().ok_or(VaultError::Unavailable)?;
        {
            let _guard = session.mutation.lock()?;
            let mut pending = self.pass.pending.lock()?;
            if pending.is_some() {
                return Err(VaultError::Indexing);
            }
            self.cancel_verification()?;
            *pending = Some(Snapshot::new());
        }
        self.scan()
    }
}
