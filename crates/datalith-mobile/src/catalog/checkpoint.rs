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
        if version != CACHE_VERSION || current < stamp {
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
        if current != stamp {
            self.checkpoint(path, &stored)?;
        }
        Ok(Some(stored))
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
