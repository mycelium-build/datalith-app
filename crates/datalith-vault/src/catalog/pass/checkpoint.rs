//! A provider update commits SQL before Tantivy. Keep the affected paths until
//! both have committed and versions.json names that exact search commit.
use super::{CACHE_VERSION, Path, PathBuf, Snapshot, VaultCatalog, Versions, fs};
use crate::file_ops::write_atomic;
use anyhow::Result;

pub(super) fn load(path: &Path) -> Option<(u8, u64, Versions)> {
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

impl VaultCatalog {
    pub(super) fn before_batch<'a>(
        &self,
        path: &Path,
        changes: impl Iterator<Item = &'a PathBuf>,
    ) -> Result<()> {
        let stamp = self.provider_stamp()?;
        let bytes = serde_json::to_vec(&(stamp, changes.collect::<Vec<_>>()))?;
        write_atomic(&path.with_extension("pending"), &bytes)
    }

    pub(super) fn resume_scan(&self, path: &Path) -> Result<Option<Versions>> {
        let marker = path.with_extension("pending");
        let Some((version, stamp, mut stored)) = load(path) else {
            return Ok(None);
        };
        let mut current = self.provider_stamp()?;
        if !matches!(version, 4 | CACHE_VERSION) || current < stamp {
            return Ok(None);
        }
        if marker.try_exists()? {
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
                self.update_provider(dirty, Snapshot::new())?;
                current = self.provider_stamp()?;
            } else if current != stamp {
                return Ok(None);
            }
        } else if current != stamp {
            return Ok(None);
        }
        let root = self.root();
        let paths = stored.keys().map(|p| root.join(p)).collect();
        if !self.resume_provider(current, &paths).unwrap_or(false) {
            return Ok(None);
        }
        if version == 4 {
            for (path, revision) in &mut stored {
                if !self.is_searchable(path) {
                    *revision = None;
                }
            }
        }
        if current != stamp || version != CACHE_VERSION {
            self.checkpoint(path, &stored)?;
        }
        Ok(Some(stored))
    }

    pub(super) fn checkpoint(&self, path: &Path, versions: &Versions) -> Result<()> {
        let stamp = self.provider_stamp()?;
        let bytes = serde_json::to_vec(&(CACHE_VERSION, stamp, versions))?;
        write_atomic(path, &bytes)?;
        remove(&path.with_extension("pending"))
    }
}

pub(super) fn remove(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
    }
}

impl<T> super::Pass<T> {
    // Only clear a same-tick risk after the bytes were checked outside the
    // timestamp window. Losing this optimization just repeats that check.
    pub fn finish_verification(&self, index: &VaultCatalog) {
        let root = index.root();
        let Ok(_lock) = super::cache_lock(&root, super::Duration::ZERO) else {
            return;
        };
        let path = root.join("versions.json");
        if path.with_extension("pending").exists() {
            return;
        }
        let Some((CACHE_VERSION, stamp, mut stored)) = load(&path) else {
            return;
        };
        if index.provider_stamp().ok() != Some(stamp) {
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
            let _ = index.checkpoint(&path, &stored);
        }
    }
}
