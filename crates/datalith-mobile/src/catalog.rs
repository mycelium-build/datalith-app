//! Provider paths are logical keys below an app-private root.
use crate::documentation::{DATA_DIR, DOCUMENTATION};
use crate::{Entry, file_tree, storage::validate};
use crate::{MobileVault, VaultError};
use datalith_core::file_types::{FileKind, registered_file_types};
use datalith_vault::{
    CatalogState, VaultCatalog,
    source::{ProviderFile, Snapshot},
};
use sha2::{Digest, Sha256};
use std::collections::{BTreeSet, HashMap};
use std::fmt::Write as _;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak, mpsc};
use std::time::{Duration, Instant};

mod checkpoint;
mod verification;
use verification::Verification;
pub use verification::{VerificationProgress, VerificationState};

const MAX_READS: usize = 8;
const READ_TIMEOUT: Duration = Duration::from_secs(2);
const BATCH_BYTES: usize = 4 * 1024 * 1024;

#[derive(Debug, Eq, PartialEq, uniffi::Enum)]
pub enum IndexState {
    Loading,
    Ready,
    Empty,
    Error,
}

const CACHE_VERSION: u8 = 5;
// Retain the risk of a same-tick edit across interruptions, even if a later
// batch commits well after this file was read. Older caches lack the last flag.
#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
struct Revision(
    u64,
    i64,
    Option<String>,
    Option<[u8; 32]>,
    #[serde(default)] bool,
);

fn racy(time: i64) -> bool {
    std::time::UNIX_EPOCH
        .elapsed()
        .ok()
        .and_then(|d| i64::try_from(d.as_nanos()).ok())
        .is_none_or(|now| now.saturating_sub(time) <= 2_000_000_000)
}
type Versions = HashMap<PathBuf, Option<Revision>>;

#[derive(Default)]
struct Inventory {
    tracked: Versions,
    verify: BTreeSet<PathBuf>,
    initial_batch: Option<Snapshot>,
    tree: Option<Vec<Entry>>,
    skipped: BTreeSet<String>,
}

#[derive(Default)]
struct Priority {
    paths: Vec<PathBuf>,
    interaction: Option<Instant>,
    opened: HashMap<PathBuf, [u8; 32]>,
}

impl Priority {
    fn next(&mut self, jobs: &mut Vec<PathBuf>) -> Option<PathBuf> {
        while let Some(next) = self.paths.pop() {
            if let Some(i) = jobs.iter().position(|p| *p == next) {
                return Some(jobs.swap_remove(i));
            }
        }
        jobs.pop()
    }
}

#[derive(uniffi::Object)]
pub struct MobileCatalog {
    pub(crate) index: VaultCatalog,
    inventory: Arc<Mutex<Inventory>>,
    pending: Mutex<Option<Snapshot>>,
    priority: Arc<Mutex<Priority>>,
    cancelled: Arc<AtomicBool>,
    revision: AtomicU64,
    failed: AtomicBool,
    cache_busy: AtomicBool,
    retry_queued: AtomicBool,
    verification: Mutex<Verification>,
    owner: Weak<Self>,
    pub(crate) session: Option<Arc<MobileVault>>,
}

impl MobileVault {
    pub(crate) fn snapshot_file(&self, path: &str, files: &mut Snapshot, size: Option<usize>) {
        let path = Path::new(path);
        if let Some(kind) = FileKind::for_path(path) {
            let text = if kind.capabilities().text_search {
                self.read_text(path.to_string_lossy().into_owned()).ok()
            } else {
                None
            };
            files.insert(
                path.to_owned(),
                ProviderFile {
                    body: text,
                    size_bytes: size.and_then(|len| u64::try_from(len).ok()),
                    modified_ns: None,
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
        let occupied = self
            .reading
            .lock()
            .map_err(|_| VaultError::Unavailable)?
            .len();
        for _ in 0..MAX_READS
            .saturating_sub(occupied)
            .min(paths.len())
            .min(limit)
        {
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

    fn scan_listing(&self, catalog: &MobileCatalog) -> Result<(Inventory, Snapshot), VaultError> {
        let mut listed = Snapshot::new();
        let mut seen = Inventory::default();
        let mut names = Vec::new();
        let mut folders = Vec::new();
        let listing = self.provider.list()?;
        for entry in listing {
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
            if FileKind::for_path(Path::new(&path)).is_some() {
                let revision = match (entry.size_bytes, entry.modified_ns, entry.revision) {
                    (size, time, Some(id)) if !id.is_empty() => Some(Revision(
                        size.unwrap_or(u64::MAX),
                        time.unwrap_or_default(),
                        Some(id),
                        None,
                        false,
                    )),
                    (Some(size), Some(time), None) if time > 0 && entry.weak_metadata => {
                        Some(Revision(size, time, None, None, racy(time)))
                    }
                    _ => None,
                };
                listed.insert(
                    PathBuf::from(&path),
                    ProviderFile {
                        size_bytes: entry.size_bytes,
                        modified_ns: entry.modified_ns,
                        body: None,
                    },
                );
                if seen
                    .tracked
                    .insert(PathBuf::from(&path), revision)
                    .is_some()
                {
                    return Err(VaultError::Conflict);
                }
            }
            names.push(path);
        }
        let tree = file_tree(names, folders);
        catalog.publish_inventory(Inventory {
            tracked: seen
                .tracked
                .keys()
                .cloned()
                .map(|path| (path, None))
                .collect(),
            tree: Some(tree),
            ..Inventory::default()
        })?;
        Ok((seen, listed))
    }

    fn snapshot(
        self: &Arc<Self>,
        catalog: &MobileCatalog,
        previous: &Versions,
        mut commit: impl FnMut(Snapshot, &Versions) -> Result<(), VaultError>,
    ) -> Result<(), VaultError> {
        let mut files = Snapshot::new();
        let (mut seen, mut listed) = self.scan_listing(catalog)?;
        catalog.check_active()?;
        let mut waiting = seen.reads_for(previous, &mut listed, &mut files);
        let cancelled = catalog.cancelled.clone();
        let receiver = self.read_batch(
            &waiting,
            MAX_READS,
            None,
            Some(&catalog.priority),
            move || !cancelled.load(Ordering::Acquire),
        )?;
        let mut threshold = 32;
        let mut interval = Duration::from_secs(1);
        let mut text_count = 0usize;
        let mut started = Instant::now();
        let mut bytes = 0usize;
        while !waiting.is_empty() {
            catalog.check_active()?;
            if catalog.priority.lock().is_ok_and(|p| {
                p.interaction
                    .is_some_and(|t| t.elapsed() < Duration::from_millis(250))
            }) {
                std::thread::sleep(Duration::from_millis(2));
            }
            let Ok((path, body)) = receiver.recv_timeout(READ_TIMEOUT) else {
                // Foreign callbacks cannot be cancelled. Abandon this receiver,
                // keep their slots reserved and retry missing paths next scan.
                for path in waiting {
                    seen.skipped.insert(path.to_string_lossy().into_owned());
                    seen.tracked.insert(path.clone(), None);
                    files.insert(path.clone(), listed.remove(&path).unwrap_or_default());
                }
                break;
            };
            waiting.remove(&path);
            text_count = text_count.saturating_add(1);
            if body.is_none() {
                seen.skipped.insert(path.to_string_lossy().into_owned());
            }
            if let Some(revision) = seen.tracked.get_mut(&path) {
                match (revision.as_mut(), &body) {
                    (Some(Revision(size, _, token, digest, _)), Some(text))
                        if token.is_some() || usize::try_from(*size).ok() == Some(text.len()) =>
                    {
                        if token.is_none() {
                            *digest = Some(Sha256::digest(text).into());
                        }
                    }
                    _ => *revision = None,
                }
            }
            bytes = bytes.saturating_add(body.as_ref().map_or(0, String::len));
            let mut file = listed.remove(&path).unwrap_or_default();
            file.body = body;
            files.insert(path, file);
            if !waiting.is_empty()
                && (bytes >= BATCH_BYTES
                    || text_count >= threshold
                    || started.elapsed() >= interval)
            {
                commit(std::mem::take(&mut files), &seen.tracked)?;
                threshold = 2048;
                interval = interval.saturating_mul(2).min(Duration::from_secs(8));
                text_count = 0;
                bytes = 0;
                started = Instant::now();
            }
        }
        commit(files, &seen.tracked)?;
        catalog.publish_inventory(seen)
    }

    pub(crate) fn catalogs(&self) -> Vec<Arc<MobileCatalog>> {
        self.active
            .lock()
            .map_or_default(|active| active.iter().filter_map(Weak::upgrade).collect())
    }

    pub(crate) fn changed(&self, removed: Vec<PathBuf>, mut files: Snapshot) {
        // A successful write has no provider timestamp until the next listing.
        let now = std::time::UNIX_EPOCH
            .elapsed()
            .ok()
            .and_then(|d| i64::try_from(d.as_nanos()).ok());
        for file in files.values_mut() {
            file.modified_ns = now;
        }
        let mut active = self.catalogs().into_iter();
        if let Some(first) = active.next() {
            for other in active {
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
            modified_ns: None,
        };
        self.changed(Vec::new(), Snapshot::from([(path, file)]));
    }
}

impl Inventory {
    fn reads_for(
        &mut self,
        previous: &Versions,
        listed: &mut Snapshot,
        files: &mut Snapshot,
    ) -> BTreeSet<PathBuf> {
        let mut waiting = BTreeSet::new();
        for (path, revision) in &mut self.tracked {
            let name = path.to_string_lossy();
            if self.skipped.contains(name.as_ref()) {
                files.insert(path.clone(), listed.remove(path).unwrap_or_default());
                *revision = None;
            } else if let Some(Revision(_, _, Some(id), _, _)) = revision
                && let Some(Some(Revision(_, _, Some(old), _, _))) = previous.get(path)
                && id == old
            {
                *revision = previous.get(path).cloned().flatten();
            } else if let Some(Revision(size, time, None, digest, recent)) = revision
                && let Some(Some(Revision(old_size, old_time, None, Some(hash), risky))) =
                    previous.get(path)
                && size == old_size
                && time == old_time
            {
                *recent |= *risky;
                *digest = Some(*hash);
                if *recent {
                    self.verify.insert(path.clone());
                }
            } else if revision.is_none() || previous.get(path) != Some(revision) {
                if FileKind::for_path(path).is_some_and(|k| k.capabilities().text_search) {
                    waiting.insert(path.clone());
                } else {
                    files.insert(path.clone(), listed.remove(path).unwrap_or_default());
                }
            }
        }
        waiting
    }

    fn record(&mut self, removed: &[PathBuf], files: &Snapshot) {
        for path in removed {
            self.tracked.remove(path);
            self.skipped.remove(path.to_string_lossy().as_ref());
        }
        for (path, file) in files {
            self.tracked.insert(path.clone(), None);
            let name = path.to_string_lossy();
            if file.body.is_none()
                && FileKind::for_path(path).is_some_and(|k| k.capabilities().text_search)
            {
                self.skipped.insert(name.into_owned());
            } else {
                self.skipped.remove(name.as_ref());
            }
        }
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
        let root = private_root(identity)?;
        let inventory = Arc::new(Mutex::new(Inventory::default()));
        let target = inventory.clone();
        let scan = Arc::new(move || {
            target
                .lock()
                .map_err(|_| io::Error::other("Inventory lock"))?
                .initial_batch
                .take()
                .ok_or_else(|| io::Error::other("No initial batch"))
        });
        let index = VaultCatalog::prepare_provider(root, scan, registered_file_types())
            .map_err(|_| VaultError::Unavailable)?;
        let catalog = Arc::new_cyclic(|owner| MobileCatalog {
            owner: owner.clone(),
            verification: Mutex::default(),
            index,
            inventory,
            pending: Mutex::new(Some(Snapshot::new())),
            priority: Arc::new(Mutex::new(Priority {
                paths: paths.into_iter().rev().map(PathBuf::from).collect(),
                ..Priority::default()
            })),
            cancelled: Arc::default(),
            revision: AtomicU64::default(),
            failed: AtomicBool::new(false),
            cache_busy: AtomicBool::new(false),
            retry_queued: AtomicBool::new(false),
            session: Some(self.clone()),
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
        owner: Weak::new(),
        verification: Mutex::default(),
        index,
        inventory: Arc::default(),
        pending: Mutex::default(),
        priority: Arc::default(),
        cancelled: Arc::default(),
        revision: AtomicU64::default(),
        failed: AtomicBool::new(false),
        cache_busy: AtomicBool::new(false),
        retry_queued: AtomicBool::new(false),
        session: None,
    })
}
impl MobileCatalog {
    // A provider listing can predate an app write. Publish names and later revisions
    // under the same lock order as update, keeping those newer paths visible throughout.
    fn publish_inventory(&self, mut seen: Inventory) -> Result<(), VaultError> {
        let pending = self.pending.lock().map_err(|_| VaultError::Unavailable)?;
        let mut current = self.inventory.lock().map_err(|_| VaultError::Unavailable)?;
        if let Some(changes) = pending.as_ref() {
            seen.record(&[], changes);
        }
        drop(pending);
        if seen.tree.is_none() {
            seen.tree = current.tree.take();
        }
        *current = seen;
        drop(current);
        Ok(())
    }

    pub(crate) fn link_paths(&self) -> crate::files::LinkPaths {
        use crate::files::LinkPaths;
        if self.session.is_some() {
            return self.inventory.lock().map_or_else(
                |_| LinkPaths::default(),
                |inventory| {
                    LinkPaths::new(inventory.tracked.keys().filter_map(|path| path.to_str()))
                },
            );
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
        if let Ok(mut inventory) = self.inventory.lock() {
            inventory.skipped = inventory
                .skipped
                .iter()
                .map(|p| crate::operations::rebase(p, from, to))
                .collect();
        }
    }

    fn apply(
        &self,
        removed: Vec<PathBuf>,
        changes: Snapshot,
        verified: Option<(&Path, Revision)>,
    ) -> Result<(), VaultError> {
        if removed.is_empty() && changes.is_empty() {
            return Ok(());
        }
        let mut inventory = self.inventory.lock().map_err(|_| VaultError::Unavailable)?;
        inventory.record(&removed, &changes);
        if let Some((path, revision)) = &verified {
            inventory
                .tracked
                .insert(path.to_path_buf(), Some(revision.clone()));
        }
        drop(inventory);
        let root = self.index.root();
        let _lock = cache_lock(&root, Duration::ZERO)?;
        let path = root.join("versions.json");
        let previous = take_versions(&path)?;
        let stamp = self.index.provider_stamp().ok();
        let next = previous
            .filter(|(old, _)| Some(*old) == stamp)
            .map(|(_, mut versions)| {
                for path in &removed {
                    versions.remove(path);
                }
                versions.extend(changes.keys().cloned().map(|p| (p, None)));
                if let Some((path, revision)) = verified {
                    versions.insert(path.to_path_buf(), Some(revision));
                }
                versions
            });
        self.index
            .update_provider(removed, changes)
            .map_err(|_| VaultError::Unavailable)?;
        self.revision.fetch_add(1, Ordering::Release);
        if let Some(versions) = next {
            self.checkpoint(&path, &versions)?;
        }
        Ok(())
    }

    pub(crate) fn update(&self, removed: Vec<PathBuf>, changes: Snapshot) {
        if let Ok(mut pending) = self.pending.lock()
            && let Some(queue) = pending.as_mut()
        {
            if let Ok(mut inventory) = self.inventory.lock() {
                inventory.record(&removed, &changes);
            }
            queue.extend(changes);
            return;
        }
        // A cache error must never make the caller retry a committed provider write.
        if let Err(error) = self.apply(removed, changes, None) {
            self.update_failed(&error);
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
        if self.cancelled.load(Ordering::Acquire) || self.retry_queued.swap(true, Ordering::AcqRel)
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
        if let Ok(pending) = self.pending.lock()
            && let Some(changes) = pending.as_ref()
        {
            hits.retain(|hit| {
                hit.path
                    .strip_prefix(root)
                    .is_ok_and(|path| !changes.contains_key(path))
            });
        }
    }

    fn check_active(&self) -> Result<(), VaultError> {
        if self.cancelled.load(Ordering::Acquire) {
            return Err(VaultError::Unavailable);
        }
        Ok(())
    }

    fn reconcile(&self) -> Result<(), VaultError> {
        let root = self.index.root();
        let _lock = cache_lock(&root, Duration::from_secs(3))?;
        self.check_active()?;
        let checkpoint = root.join("versions.json");
        let previous = self.resume_scan(&checkpoint)?;
        let mut reset = previous.is_none();
        if reset
            && checkpoint
                .try_exists()
                .map_err(|_| VaultError::Unavailable)?
        {
            fs::remove_file(&checkpoint).map_err(|_| VaultError::Unavailable)?;
        }
        let versions = previous.unwrap_or_default();
        let mut committed = versions.clone();
        if !reset {
            self.revision.fetch_add(1, Ordering::Release);
        }
        let session = self.session.as_ref().ok_or(VaultError::Unavailable)?;
        session.snapshot(self, &versions, |batch, seen| {
            self.check_active()?;
            let removed: Vec<_> = committed
                .keys()
                .filter(|p| !seen.contains_key(*p))
                .cloned()
                .collect();
            if !reset && batch.is_empty() && removed.is_empty() {
                return Ok(());
            }
            if !reset {
                self.before_batch(&checkpoint, removed.iter().chain(batch.keys()))?;
            }
            for path in &removed {
                committed.remove(path);
            }
            for key in batch.keys() {
                committed.insert(key.clone(), seen.get(key).cloned().flatten());
            }
            if reset {
                self.inventory
                    .lock()
                    .map_err(|_| VaultError::Unavailable)?
                    .initial_batch = Some(batch);
                self.index.rescan().map_err(|_| VaultError::Unavailable)?;
                reset = false;
            } else {
                self.index
                    .update_provider(removed, batch)
                    .map_err(|_| VaultError::Unavailable)?;
            }
            self.checkpoint(&checkpoint, &committed)?;
            self.revision.fetch_add(1, Ordering::Release);
            Ok(())
        })?;
        Ok(())
    }

    fn scan(&self) -> Result<(), VaultError> {
        // Preserve unresolved work for retry without disabling the whole vault.
        let _ = self.clean_restore_stages();
        let _ = self.recover_move();
        let mut result = self.reconcile().and_then(|()| self.check_active());
        loop {
            let mut pending = self.pending.lock().map_err(|_| VaultError::Unavailable)?;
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
            result = self.apply(Vec::new(), writes, None);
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
        self.revision.load(Ordering::Acquire)
    }

    /// Slow the producer while the user is interacting. The synchronous
    /// channel bounds outstanding provider reads even during a long gesture.
    pub fn user_activity(&self) {
        self.defer_verification();
        if let Ok(mut priority) = self.priority.lock() {
            priority.interaction = Some(Instant::now());
        }
    }

    pub fn prioritize(&self, path: String) {
        if self.state() == IndexState::Loading
            && let Ok(mut paths) = self.priority.lock()
        {
            paths.paths.push(PathBuf::from(path));
        }
    }

    /// Called only when the owning window leaves this grant.
    pub fn cancel_scan(&self) {
        self.cancelled.store(true, Ordering::Release);
        let _ = self.cancel_verification();
    }

    /// Link resolution needs the complete list of names, not the text index.
    #[must_use]
    pub fn awaiting_listing(&self) -> bool {
        self.state() == IndexState::Loading && self.inventory.lock().is_ok_and(|i| i.tree.is_none())
    }

    #[must_use]
    /// The most recent scan listing, visible before any text reads. Use session.entries
    /// for the live tree after structural changes.
    pub fn scan_tree(&self) -> Option<Vec<Entry>> {
        self.inventory.lock().ok()?.tree.clone()
    }

    #[must_use]
    pub fn skipped_files(&self) -> Vec<String> {
        self.inventory
            .lock()
            .map_or_default(|inventory| inventory.skipped.iter().cloned().collect())
    }

    #[must_use]
    pub fn cache_busy(&self) -> bool {
        self.state() == IndexState::Error && self.cache_busy.load(Ordering::Acquire)
    }

    #[must_use]
    pub fn state(&self) -> IndexState {
        if self.cancelled.load(Ordering::Acquire) {
            return IndexState::Error;
        }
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
        self.check_active()?;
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
            self.cancel_verification()?;
            *pending = Some(Snapshot::new());
        }
        self.scan()
    }
}

fn cache_lock(root: &Path, timeout: Duration) -> Result<fs::File, VaultError> {
    let file = fs::File::create(root.join("scan.lock")).map_err(|_| VaultError::Unavailable)?;
    let start = std::time::Instant::now();
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(fs::TryLockError::WouldBlock) => {
                let remaining = timeout.saturating_sub(start.elapsed());
                if remaining.is_zero() {
                    return Err(VaultError::CacheBusy);
                }
                std::thread::sleep(remaining.min(Duration::from_millis(25)));
            }
            Err(fs::TryLockError::Error(_)) => return Err(VaultError::Unavailable),
        }
    }
}

fn take_versions(path: &Path) -> Result<Option<(u64, Versions)>, VaultError> {
    let bytes = fs::read(path);
    match fs::remove_file(path) {
        Ok(()) => Ok(bytes.ok().and_then(|b| {
            let (version, stamp, versions): (u8, u64, Versions) =
                serde_json::from_slice(&b).ok()?;
            (version == CACHE_VERSION).then_some((stamp, versions))
        })),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(VaultError::Unavailable),
    }
}
