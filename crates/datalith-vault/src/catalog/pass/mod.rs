//! Progressively publish an inventory and commit changed documents in recoverable batches.
//! The source supplies a tree and a stream of reads. It owns I/O limits and any watcher.
use super::VaultCatalog;
use crate::source::{ProviderFile, Snapshot};
use datalith_core::file_types::{FileKind, registered_file_types};
use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

mod checkpoint;

const BATCH_BYTES: usize = 4 * 1024 * 1024;

#[derive(Debug)]
pub enum PassError {
    CacheBusy,
    Unavailable,
}

impl<T> From<std::sync::PoisonError<T>> for PassError {
    fn from(_: std::sync::PoisonError<T>) -> Self {
        Self::Unavailable
    }
}

impl From<anyhow::Error> for PassError {
    fn from(_: anyhow::Error) -> Self {
        Self::Unavailable
    }
}

const CACHE_VERSION: u8 = 5;
// Retain the risk of a same-tick edit across interruptions, even if a later
// batch commits well after this file was read. Older caches lack the last flag.
#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub(super) struct Revision(
    u64,
    i64,
    Option<String>,
    Option<[u8; 32]>,
    #[serde(default)] bool,
);

#[must_use]
pub fn now_ns() -> Option<i64> {
    std::time::UNIX_EPOCH
        .elapsed()
        .ok()
        .and_then(|d| i64::try_from(d.as_nanos()).ok())
}
fn racy(time: i64) -> bool {
    now_ns().is_none_or(|now| now.saturating_sub(time) <= 2_000_000_000)
}
pub(super) type Versions = HashMap<PathBuf, Option<Revision>>;

#[derive(Default)]
pub struct Inventory<T> {
    files: Snapshot,
    tracked: Versions,
    verify: BTreeSet<PathBuf>,
    pub tree: Option<T>,
    pub skipped: BTreeSet<String>,
}

#[derive(Default)]
pub struct Priority {
    pub paths: Vec<PathBuf>,
    pub interaction: Option<Instant>,
    opened: HashMap<PathBuf, [u8; 32]>,
}

impl Priority {
    pub fn next(&mut self, jobs: &mut Vec<PathBuf>) -> Option<PathBuf> {
        while let Some(next) = self.paths.pop() {
            if let Some(i) = jobs.iter().position(|p| *p == next) {
                return Some(jobs.swap_remove(i));
            }
        }
        jobs.pop()
    }
}

/// A tree is opaque to the index. It can be displayed as soon as listing finishes.
#[derive(Default)]
pub struct Pass<T> {
    pub inventory: Arc<Mutex<Inventory<T>>>,
    pub pending: Mutex<Option<Snapshot>>,
    pub priority: Arc<Mutex<Priority>>,
    pub cancelled: Arc<AtomicBool>,
    pub revision: AtomicU64,
}

impl<T> Inventory<T> {
    pub fn paths(&self) -> impl ExactSizeIterator<Item = &PathBuf> {
        self.tracked.keys()
    }

    /// Returns false for a duplicate tracked path.
    #[must_use]
    pub fn track(
        &mut self,
        path: &str,
        mut file: ProviderFile,
        token: Option<String>,
        weak: bool,
    ) -> bool {
        if FileKind::for_path(Path::new(path)).is_none() {
            return true;
        }
        let revision = match (file.size_bytes, file.modified_ns, token) {
            (size, time, Some(id)) if !id.is_empty() => Some(Revision(
                size.unwrap_or(u64::MAX),
                time.unwrap_or_default(),
                Some(id),
                None,
                false,
            )),
            (Some(size), Some(time), None) if time > 0 && weak => {
                Some(Revision(size, time, None, None, racy(time)))
            }
            _ => None,
        };
        // An explicit listing supersedes the last date, even if it is now missing.
        file.created_ns
            .get_or_insert(super::database::UNKNOWN_CREATION);
        self.files.insert(path.into(), file);
        self.tracked.insert(path.into(), revision).is_none()
    }

    /// Whether the last complete pass saw this exact version. Without a source version
    /// there is no proof, since a replacement can keep the size and the date.
    #[must_use]
    pub fn is_current(&self, path: &str, size: u64, modified: i64, token: &str) -> bool {
        matches!(
            self.tracked.get(Path::new(path)),
            Some(Some(Revision(old_size, old_time, Some(old), _, _)))
                if *old_size == size && *old_time == modified && old == token
        )
    }

    fn reads_for(&mut self, previous: &Versions, files: &mut Snapshot) -> BTreeSet<PathBuf> {
        let mut waiting = BTreeSet::new();
        for (path, revision) in &mut self.tracked {
            let name = path.to_string_lossy();
            if self.skipped.contains(name.as_ref()) {
                files.insert(path.clone(), self.files.remove(path).unwrap_or_default());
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
                    files.insert(path.clone(), self.files.remove(path).unwrap_or_default());
                }
            }
        }
        waiting
    }

    pub fn record(&mut self, removed: &[PathBuf], files: &Snapshot) {
        record_versions(&mut self.tracked, removed, files);
        for path in removed {
            self.skipped.remove(path.to_string_lossy().as_ref());
        }
        for (path, file) in files {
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

impl<T: Default + Send + 'static> Pass<T> {
    /// # Errors
    /// Fails if the private database or search index cannot be opened.
    pub fn open(root: PathBuf, paths: Vec<String>) -> Result<(VaultCatalog, Self), PassError> {
        let pass = Self::default();
        *pass.pending.lock()? = Some(Snapshot::new());
        pass.priority.lock()?.paths = paths.into_iter().rev().map(PathBuf::from).collect();
        let index = VaultCatalog::prepare_provider(root, registered_file_types())?;
        Ok((index, pass))
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.inventory.lock().is_ok_and(|i| i.tracked.is_empty())
    }

    /// # Errors
    /// Returns an error after cancellation, checked between reads and commits.
    pub fn check_active(&self) -> Result<(), PassError> {
        if self.cancelled.load(Ordering::Acquire) {
            return Err(PassError::Unavailable);
        }
        Ok(())
    }

    // A provider listing can predate an app write. Publish names and later revisions
    // under the same lock order as update, keeping those newer paths visible throughout.
    fn publish_inventory(&self, mut seen: Inventory<T>) -> Result<(), PassError> {
        let pending = self.pending.lock()?;
        let mut current = self.inventory.lock()?;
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

    /// # Errors
    /// Returns the source error, cancellation or failure to commit a batch.
    pub fn run<E: From<PassError>, I: Iterator<Item = (PathBuf, Option<String>)>>(
        &self,
        index: &VaultCatalog,
        hash: impl Fn(&str) -> [u8; 32],
        list: impl FnOnce(&mut Inventory<T>) -> Result<T, E>,
        read: impl FnOnce(&BTreeSet<PathBuf>, &Arc<Mutex<Priority>>) -> Result<I, E>,
    ) -> Result<(), E> {
        let root = index.root();
        let _lock = cache_lock(&root, Duration::from_secs(3))?;
        self.check_active()?;
        let checkpoint = root.join("versions.json");
        let previous = index.resume_scan(&checkpoint).map_err(PassError::from)?;
        let mut reset = previous.is_none();
        if reset {
            checkpoint::remove(&checkpoint).map_err(PassError::from)?;
        } else {
            self.revision.fetch_add(1, Ordering::Release);
        }
        let (versions, dates) = previous.unwrap_or_default();
        let mut seen = Inventory::default();
        let tree = list(&mut seen)?;
        self.publish_inventory(Inventory {
            tracked: seen.paths().map(|p| (p.clone(), None)).collect(),
            tree: Some(tree),
            ..Inventory::default()
        })?;
        self.check_active()?;
        let mut files = Snapshot::new();
        let waiting = seen.reads_for(&versions, &mut files);
        let receiver = read(&waiting, &self.priority)?;
        let mut committed = versions;
        let mut removed = committed
            .extract_if(|p, _| !seen.tracked.contains_key(p))
            .map(|(p, _)| p)
            .collect::<Vec<_>>();
        self.batches(&mut seen, waiting, files, receiver, hash, |batch, seen| {
            self.check_active()?;
            let removed = std::mem::take(&mut removed);
            if !reset && batch.is_empty() && removed.is_empty() {
                return Ok(());
            }
            if !reset {
                index.before_batch(&checkpoint, removed.iter().chain(batch.keys()))?;
            }
            for key in batch.keys() {
                committed.insert(key.clone(), seen.get(key).cloned().flatten());
            }
            if reset {
                index.rescan(batch)?;
                reset = false;
            } else {
                index.update_provider(removed, batch)?;
            }
            index.checkpoint(&checkpoint, &committed)?;
            self.revision.fetch_add(1, Ordering::Release);
            Ok(())
        })?;
        // Only files reused without a body read remain in the listing.
        index
            .refresh_dates(dates, &seen.files)
            .map_err(PassError::from)?;
        seen.files = Snapshot::new();
        self.publish_inventory(seen)?;
        Ok(())
    }

    fn batches(
        &self,
        seen: &mut Inventory<T>,
        mut waiting: BTreeSet<PathBuf>,
        mut files: Snapshot,
        mut receiver: impl Iterator<Item = (PathBuf, Option<String>)>,
        hash: impl Fn(&str) -> [u8; 32],
        mut commit: impl FnMut(Snapshot, &Versions) -> Result<(), PassError>,
    ) -> Result<(), PassError> {
        let mut threshold = 32;
        let mut interval = Duration::from_secs(1);
        let mut text_count = 0usize;
        let mut started = Instant::now();
        let mut bytes = 0usize;
        while !waiting.is_empty() {
            self.check_active()?;
            if self.priority.lock().is_ok_and(|p| {
                p.interaction
                    .is_some_and(|t| t.elapsed() < Duration::from_millis(250))
            }) {
                std::thread::sleep(Duration::from_millis(2));
            }
            let Some((path, body)) = receiver.next() else {
                // A source can stop early. Retry unread paths on the next scan.
                for path in waiting {
                    seen.skipped.insert(path.to_string_lossy().into_owned());
                    seen.tracked.insert(path.clone(), None);
                    files.insert(path.clone(), seen.files.remove(&path).unwrap_or_default());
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
                    (Some(Revision(_, _, Some(_), _, _)), Some(_)) => {}
                    (Some(Revision(size, _, None, digest, _)), Some(text))
                        if usize::try_from(*size).ok() == Some(text.len()) =>
                    {
                        *digest = Some(hash(text));
                    }
                    _ => *revision = None,
                }
            }
            bytes = bytes.saturating_add(body.as_ref().map_or(0, String::len));
            let mut file = seen.files.remove(&path).unwrap_or_default();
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
        commit(files, &seen.tracked)
    }

    /// # Errors
    /// Fails if incoming writes cannot be applied to the private cache.
    pub fn update(
        &self,
        index: &VaultCatalog,
        removed: Vec<PathBuf>,
        changes: Snapshot,
    ) -> Result<(), PassError> {
        self.apply(index, removed, changes, None)
    }

    fn apply(
        &self,
        index: &VaultCatalog,
        removed: Vec<PathBuf>,
        changes: Snapshot,
        verified: Option<(&Path, Revision)>,
    ) -> Result<(), PassError> {
        if removed.is_empty() && changes.is_empty() {
            return Ok(());
        }
        let mut inventory = self.inventory.lock()?;
        inventory.record(&removed, &changes);
        if let Some((path, revision)) = &verified {
            inventory
                .tracked
                .insert(path.to_path_buf(), Some(revision.clone()));
        }
        drop(inventory);
        let root = index.root();
        let _lock = cache_lock(&root, Duration::ZERO)?;
        let path = root.join("versions.json");
        let previous = checkpoint::load(&path);
        checkpoint::remove(&path)?;
        let next = if let Some((CACHE_VERSION, stamp, mut versions)) = previous
            && index.provider_stamp().ok() == Some(stamp)
        {
            record_versions(&mut versions, &removed, &changes);
            if let Some((path, revision)) = verified {
                versions.insert(path.to_owned(), Some(revision));
            }
            Some(versions)
        } else {
            None
        };
        index.update_provider(removed, changes)?;
        self.revision.fetch_add(1, Ordering::Release);
        if let Some(versions) = next {
            index.checkpoint(&path, &versions)?;
        }
        Ok(())
    }

    /// # Errors
    /// Fails if the current inventory is unavailable.
    pub fn verification_paths(&self) -> Result<BTreeSet<PathBuf>, PassError> {
        let opened = std::mem::take(&mut self.priority.lock()?.opened);
        let mut inventory = self.inventory.lock()?;
        let mut paths = std::mem::take(&mut inventory.verify);
        for (path, hash) in opened {
            if let Some(Some(Revision(_, _, None, Some(old), _))) = inventory.tracked.get(&path)
                && hash != *old
            {
                paths.insert(path);
            }
        }
        drop(inventory);
        Ok(paths)
    }

    /// # Errors
    /// Fails if a document changed outside this pass cannot be committed.
    pub fn verify(
        &self,
        index: &VaultCatalog,
        path: &Path,
        hash: Option<[u8; 32]>,
        body: Option<std::borrow::Cow<'_, str>>,
        opened: bool,
    ) -> Result<(), PassError> {
        if opened
            && let Some(hash) = hash
            && let Ok(pending) = self.pending.lock()
            && pending.is_some()
            && let Ok(mut priority) = self.priority.lock()
        {
            priority.opened.insert(path.to_owned(), hash);
            return Ok(());
        }
        // Every foreground write invalidates the hint before releasing mutation.
        // Never publish a stale read over a save or a newer refresh.
        let hint = self.inventory.lock()?.tracked.get(path).cloned().flatten();
        let Some(Revision(size, time, None, Some(old), _)) = hint else {
            return Ok(());
        };
        if hash != Some(old) {
            let verified = body
                .as_ref()
                .filter(|s| usize::try_from(size).ok() == Some(s.len()))
                .map(|_| (path, Revision(size, time, None, hash, racy(time))));
            let file = ProviderFile {
                body: body.map(std::borrow::Cow::into_owned),
                size_bytes: Some(size),
                modified_ns: Some(time),
                created_ns: None,
            };
            let change = Snapshot::from([(path.to_owned(), file)]);
            self.apply(index, Vec::new(), change, verified)?;
        }
        if !opened
            && let Ok(mut inventory) = self.inventory.lock()
            && let Some(Some(Revision(_, time, None, Some(old), recent))) =
                inventory.tracked.get_mut(path)
            && hash == Some(*old)
            && !racy(*time)
        {
            *recent = false;
        }
        Ok(())
    }
}

fn record_versions(versions: &mut Versions, removed: &[PathBuf], files: &Snapshot) {
    for path in removed {
        versions.remove(path);
    }
    versions.extend(files.keys().cloned().map(|p| (p, None)));
}

fn cache_lock(root: &Path, timeout: Duration) -> Result<fs::File, PassError> {
    let file = fs::File::create(root.join("scan.lock")).map_err(|_| PassError::Unavailable)?;
    let start = Instant::now();
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(fs::TryLockError::WouldBlock) => {
                let remaining = timeout.saturating_sub(start.elapsed());
                if remaining.is_zero() {
                    return Err(PassError::CacheBusy);
                }
                std::thread::sleep(remaining.min(Duration::from_millis(25)));
            }
            Err(fs::TryLockError::Error(_)) => return Err(PassError::Unavailable),
        }
    }
}
