//! Low-priority verification after a fast provider refresh.
use super::{
    BTreeSet, Duration, MobileCatalog, MobileVault, Ordering, PathBuf, Revision, Sha256, Snapshot,
    VaultError, Weak, racy,
};
use sha2::Digest;
use std::time::Instant;

const QUIET: Duration = Duration::from_millis(300);

#[derive(Debug, PartialEq, Eq, uniffi::Enum)]
pub enum VerificationState {
    NotStarted,
    Running,
    Paused,
    Finished,
    Failed,
}

#[derive(uniffi::Record)]
pub struct VerificationProgress {
    pub state: VerificationState,
    pub remaining: u64,
}

#[derive(Default)]
pub(super) struct Verification {
    pending: BTreeSet<PathBuf>,
    generation: u64,
    paused: bool,
    started: bool,
    resume: Option<Instant>,
}

impl Verification {
    fn current(&self, generation: u64) -> bool {
        self.generation == generation && !self.paused && !self.pending.is_empty()
    }

    fn idle(&self) -> bool {
        self.resume.is_none_or(|at| at <= Instant::now())
    }

    fn schedule(&mut self, owner: &Weak<MobileCatalog>) {
        self.generation = self.generation.wrapping_add(1);
        let generation = self.generation;
        if !self.current(generation) {
            return;
        }
        self.resume = Instant::now().checked_add(QUIET);
        let worker = owner.clone();
        if std::thread::Builder::new()
            .name("catalog-verify".into())
            .spawn(move || verify(&worker, generation))
            .is_err()
            && let Some(catalog) = owner.upgrade()
        {
            catalog.failed.store(true, Ordering::Release);
        }
    }
}

impl MobileVault {
    pub(crate) fn user_activity(&self) {
        for catalog in self.catalogs() {
            catalog.user_activity();
        }
    }
}

impl MobileCatalog {
    pub(crate) fn defer_verification(&self) {
        if let Ok(mut state) = self.verification.lock()
            && !state.pending.is_empty()
        {
            state.resume = Instant::now().checked_add(QUIET);
        }
    }

    pub(super) fn cancel_verification(&self) -> Result<(), VaultError> {
        let mut state = self
            .verification
            .lock()
            .map_err(|_| VaultError::Unavailable)?;
        state.pending.clear();
        state.started = false;
        state.generation = state.generation.wrapping_add(1);
        drop(state);
        Ok(())
    }

    pub(super) fn begin_verification(&self) -> Result<(), VaultError> {
        let mut state = self
            .verification
            .lock()
            .map_err(|_| VaultError::Unavailable)?;
        state.started = false;
        let opened = std::mem::take(
            &mut self
                .priority
                .lock()
                .map_err(|_| VaultError::Unavailable)?
                .opened,
        );
        let mut inventory = self.inventory.lock().map_err(|_| VaultError::Unavailable)?;
        state.pending = std::mem::take(&mut inventory.verify);
        for (path, hash) in opened {
            if let Some(Some(Revision(_, _, None, Some(old), _))) = inventory.tracked.get(&path)
                && hash != *old
            {
                state.pending.insert(path);
            }
        }
        drop(inventory);
        state.schedule(&self.owner);
        drop(state);
        Ok(())
    }

    pub(crate) fn opened_text(&self, path: &std::path::Path, body: &str) {
        let hash: [u8; 32] = Sha256::digest(body).into();
        if self.pending.lock().is_ok_and(|pending| {
            if pending.is_some()
                && let Ok(mut priority) = self.priority.lock()
            {
                priority.opened.insert(path.to_owned(), hash);
                return true;
            }
            false
        }) {
            return;
        }
        if let Err(error) = self.compare_body(path, Some(hash), Some(body.to_owned())) {
            self.update_failed(&error);
        }
    }

    fn compare_body(
        &self,
        path: &std::path::Path,
        hash: Option<[u8; 32]>,
        body: Option<String>,
    ) -> Result<(), VaultError> {
        // Every foreground write invalidates the hint before releasing mutation.
        // Never publish a stale read over a save or a newer refresh.
        let hint = self
            .inventory
            .lock()
            .map_err(|_| VaultError::Unavailable)?
            .tracked
            .get(path)
            .cloned()
            .flatten();
        if let Some(Revision(size, time, None, Some(old), _)) = hint
            && hash != Some(old)
        {
            let verified = body
                .as_ref()
                .filter(|s| usize::try_from(size).ok() == Some(s.len()))
                .map(|_| (path, Revision(size, time, None, hash, racy(time))));
            self.apply(
                Vec::new(),
                Snapshot::from([(
                    path.to_owned(),
                    super::ProviderFile {
                        body,
                        size_bytes: Some(size),
                        modified_ns: Some(time),
                    },
                )]),
                verified,
            )?;
        }
        Ok(())
    }

    fn accept(
        &self,
        generation: u64,
        path: &std::path::Path,
        body: Option<String>,
    ) -> Result<bool, VaultError> {
        let hash = body
            .as_ref()
            .map(|text| <[u8; 32]>::from(Sha256::digest(text)));
        let session = self.session.as_ref().ok_or(VaultError::Unavailable)?;
        // Other readers briefly take this lock before dispatch. Contention
        // alone must not restart the queue over their in-flight reads. Wait
        // behind any writer, then check whether this result still applies.
        let guard = session
            .mutation
            .lock()
            .map_err(|_| VaultError::Unavailable)?;
        {
            let state = self
                .verification
                .lock()
                .map_err(|_| VaultError::Unavailable)?;
            if !state.current(generation) || !state.idle() {
                return Ok(false);
            }
        }
        self.compare_body(path, hash, body)?;
        if let Ok(mut inventory) = self.inventory.lock()
            && let Some(Some(Revision(_, time, None, Some(old), recent))) =
                inventory.tracked.get_mut(path)
            && hash == Some(*old)
            && !racy(*time)
        {
            *recent = false;
        }
        let mut state = self
            .verification
            .lock()
            .map_err(|_| VaultError::Unavailable)?;
        if state.current(generation) {
            state.pending.remove(path);
            // This cursor sets only the order of the next pass. A missing or
            // truncated cursor cannot exempt a file from verification.
            let cursor = self.index.root().join("verification.cursor");
            if state.pending.is_empty() {
                let _ = std::fs::remove_file(cursor);
                drop(state);
                self.finish_verification();
            } else {
                let _ = std::fs::write(cursor, path.as_os_str().as_encoded_bytes());
            }
        }
        drop(guard);
        Ok(true)
    }
}

#[uniffi::export]
impl MobileCatalog {
    /// Pause on backgrounding or interaction. Resume when foreground and idle.
    /// Already dispatched provider calls may finish. Their late results are discarded.
    pub fn set_verification_paused(&self, paused: bool) {
        if let Ok(mut state) = self.verification.lock()
            && state.paused != paused
        {
            state.paused = paused;
            state.schedule(&self.owner);
        }
    }

    /// Includes deferred reads in flight. Search may lag until this reaches zero.
    #[must_use]
    pub fn verification_remaining(&self) -> VerificationProgress {
        use VerificationState::{Failed, Finished, NotStarted, Paused, Running};
        let loading = self.pending.lock().is_ok_and(|p| p.is_some());
        let Ok(state) = self.verification.lock() else {
            return VerificationProgress {
                state: Failed,
                remaining: 0,
            };
        };
        let status = if loading {
            NotStarted
        } else if self.failed.load(Ordering::Acquire) {
            Failed
        } else if state.pending.is_empty() {
            Finished
        } else if state.paused {
            Paused
        } else if !state.started {
            NotStarted
        } else if !state.idle() {
            Paused
        } else {
            Running
        };
        VerificationProgress {
            state: status,
            remaining: u64::try_from(state.pending.len()).unwrap_or(u64::MAX),
        }
    }
}

fn verify(owner: &Weak<MobileCatalog>, generation: u64) {
    while let Some(catalog) = owner.upgrade() {
        let Ok(mut state) = catalog.verification.lock() else {
            return;
        };
        if !state.current(generation) {
            return;
        }
        if !state.idle() {
            drop(state);
            drop(catalog);
            std::thread::sleep(QUIET);
            continue;
        }
        state.started = true;
        let mut paths = state.pending.clone();
        let cursor = std::fs::read_to_string(catalog.index.root().join("verification.cursor"))
            .ok()
            .map(PathBuf::from);
        drop(state);
        let Some(session) = catalog.session.clone() else {
            return;
        };
        drop(catalog);
        let weak = owner.clone();
        let ready = move || {
            weak.upgrade().is_some_and(|c| {
                c.verification
                    .lock()
                    .is_ok_and(|s| s.current(generation) && s.idle())
            })
        };
        let Ok(receiver) = session.read_batch(&paths, 2, cursor.as_deref(), None, ready.clone())
        else {
            if let Some(c) = owner.upgrade() {
                c.failed.store(true, Ordering::Release);
            }
            return;
        };
        while !paths.is_empty() && ready() {
            let result = receiver.recv_timeout(super::READ_TIMEOUT);
            if !ready() {
                break;
            }
            let Some(c) = owner.upgrade() else {
                return;
            };
            let (path, body) = if let Ok(pair) = result {
                pair
            } else {
                // A suspended worker can disconnect with jobs still in the queue.
                // Only abandon a callback actually stuck in the provider.
                let Ok(active) = session.reading.lock() else {
                    return;
                };
                let Some(stalled) = paths.intersection(&active).next().cloned() else {
                    drop(active);
                    std::thread::sleep(QUIET);
                    break;
                };
                (stalled, None)
            };
            paths.remove(&path);
            match c.accept(generation, &path, body) {
                Ok(true) => {}
                Ok(false) => break,
                Err(error) => {
                    c.update_failed(&error);
                    return;
                }
            }
        }
    }
}
