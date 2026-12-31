//! A provider update commits SQL before Tantivy. Keep the affected paths until
//! both have committed and versions.json names that exact search commit.
use super::{CACHE_VERSION, MobileCatalog, Path, PathBuf, Snapshot, VaultError, Versions, fs};
use datalith_vault::file_ops::write_atomic;

impl MobileCatalog {
    pub(super) fn before_batch<'a>(
        &self,
        path: &Path,
        changes: impl Iterator<Item = &'a PathBuf>,
    ) -> Result<(), VaultError> {
        let stamp = self
            .index
            .provider_stamp()
            .map_err(|_| VaultError::Unavailable)?;
        let bytes = serde_json::to_vec(&(stamp, changes.collect::<Vec<_>>()))
            .map_err(|_| VaultError::Unavailable)?;
        write_atomic(&path.with_extension("pending"), &bytes).map_err(|_| VaultError::Unavailable)
    }

    pub(super) fn resume_scan(&self, path: &Path) -> Result<Option<Versions>, VaultError> {
        let marker = path.with_extension("pending");
        let Some((version, stamp, mut stored)) = fs::read(path)
            .ok()
            .and_then(|b| serde_json::from_slice::<(u8, u64, Versions)>(&b).ok())
        else {
            return Ok(None);
        };
        let mut current = self
            .index
            .provider_stamp()
            .map_err(|_| VaultError::Unavailable)?;
        if !matches!(version, 4 | CACHE_VERSION) || current < stamp {
            return Ok(None);
        }
        if marker.try_exists().map_err(|_| VaultError::Unavailable)? {
            let Some((before, dirty)) = fs::read(&marker)
                .ok()
                .and_then(|b| serde_json::from_slice::<(u64, Vec<PathBuf>)>(&b).ok())
            else {
                return Ok(None);
            };
            if before == stamp {
                // SQL may already contain the new body even when the path and
                // the search stamp did not change. Forget both copies together.
                for key in &dirty {
                    stored.remove(key);
                }
                self.index
                    .update_provider(dirty, Snapshot::new())
                    .map_err(|_| VaultError::Unavailable)?;
                current = self
                    .index
                    .provider_stamp()
                    .map_err(|_| VaultError::Unavailable)?;
            } else if current != stamp {
                return Ok(None);
            }
        } else if current != stamp {
            return Ok(None);
        }
        let root = self.index.root();
        let paths = stored.keys().map(|p| root.join(p)).collect();
        if !self.index.resume_provider(current, &paths).unwrap_or(false) {
            return Ok(None);
        }
        if version == 4 {
            for (path, revision) in &mut stored {
                if !self.index.is_searchable(path) {
                    *revision = None;
                }
            }
        }
        if current != stamp || version != CACHE_VERSION {
            self.checkpoint(path, &stored)?;
        }
        Ok(Some(stored))
    }

    // Only clear a same-tick risk after the bytes were checked outside the
    // timestamp window. Losing this optimization just repeats that check.
    pub(in crate::catalog) fn finish_verification(&self) {
        let root = self.index.root();
        let Ok(_lock) = super::cache_lock(&root, super::Duration::ZERO) else {
            return;
        };
        let path = root.join("versions.json");
        if path.with_extension("pending").exists() {
            return;
        }
        let Some((CACHE_VERSION, stamp, mut stored)) = fs::read(&path)
            .ok()
            .and_then(|b| serde_json::from_slice::<(u8, u64, Versions)>(&b).ok())
        else {
            return;
        };
        if self.index.provider_stamp().ok() != Some(stamp) {
            return;
        }
        let Ok(inventory) = self.inventory.lock() else {
            return;
        };
        let mut changed = false;
        for (key, version) in &mut stored {
            if let Some(super::Revision(size, time, None, Some(hash), true)) = version
                && let Some(Some(super::Revision(s, t, None, Some(h), false))) =
                    inventory.tracked.get(key)
                && (*size, *time, *hash) == (*s, *t, *h)
            {
                *version = inventory.tracked.get(key).cloned().flatten();
                changed = true;
            }
        }
        drop(inventory);
        if changed {
            let _ = self.checkpoint(&path, &stored);
        }
    }

    pub(super) fn checkpoint(&self, path: &Path, versions: &Versions) -> Result<(), VaultError> {
        let stamp = self
            .index
            .provider_stamp()
            .map_err(|_| VaultError::Unavailable)?;
        let bytes = serde_json::to_vec(&(CACHE_VERSION, stamp, versions))
            .map_err(|_| VaultError::Unavailable)?;
        write_atomic(path, &bytes).map_err(|_| VaultError::Unavailable)?;
        match fs::remove_file(path.with_extension("pending")) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(_) => Err(VaultError::Unavailable),
        }
    }
}
