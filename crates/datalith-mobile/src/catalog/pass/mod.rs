//! Inventory comparison, incremental batches and durable recovery.
use super::{
    BATCH_BYTES, BTreeSet, CACHE_VERSION, Duration, FileKind, Instant, Inventory, MAX_READS,
    MobileCatalog, MobileVault, Ordering, Path, PathBuf, READ_TIMEOUT, Revision, Sha256, Snapshot,
    VaultError, Versions, fs, io,
};
use sha2::Digest;
use std::sync::Arc;

mod checkpoint;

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

    pub(super) fn record(&mut self, removed: &[PathBuf], files: &Snapshot) {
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

impl MobileVault {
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
}

impl MobileCatalog {
    // A provider listing can predate an app write. Publish names and later revisions
    // under the same lock order as update, keeping those newer paths visible throughout.
    pub(super) fn publish_inventory(&self, mut seen: Inventory) -> Result<(), VaultError> {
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

    pub(super) fn apply(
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

    pub(super) fn reconcile(&self) -> Result<(), VaultError> {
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
