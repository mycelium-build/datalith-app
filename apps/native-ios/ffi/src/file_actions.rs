use std::path::{Path, PathBuf};

use datalith_vault::{file_ops, path};

use crate::{Vault, VaultError, relative};

pub fn failure(error: impl std::fmt::Display) -> VaultError {
    VaultError::File {
        message: error.to_string(),
    }
}

impl Vault {
    pub(crate) fn ensure_writable(&self) -> Result<(), VaultError> {
        if self.writable() {
            Ok(())
        } else {
            Err(failure("This vault is read-only"))
        }
    }

    fn entry(&self, key: &str) -> Result<PathBuf, VaultError> {
        self.ensure_writable()?;
        let path = path::path_from_vault_relative(key, &self.root)
            .map_err(failure)?
            .ok_or(VaultError::InvalidPath)?;
        if key
            .split('/')
            .any(|part| part.starts_with('.') || part.is_empty())
            || path.canonicalize()? != path
        {
            return Err(VaultError::InvalidPath);
        }
        Ok(path)
    }

    pub(crate) fn folder(&self, key: &str) -> Result<PathBuf, VaultError> {
        self.ensure_writable()?;
        if key.is_empty() {
            return Ok(self.root.clone());
        }
        let path = self.entry(key)?;
        if !path.is_dir() {
            return Err(VaultError::InvalidPath);
        }
        Ok(path)
    }

    pub(crate) fn record_path(&self, path: PathBuf) -> Result<String, VaultError> {
        let key = relative(&self.root, &path).ok_or(VaultError::InvalidPath)?;
        self.catalog.refresh_paths(vec![path]);
        Ok(key)
    }
}

pub fn validate_name(name: &str) -> Result<(), VaultError> {
    if name.trim().is_empty()
        || name.starts_with('.')
        || name.contains(['/', '\\', ':'])
        || name.chars().any(char::is_control)
    {
        return Err(failure("Enter a valid name"));
    }
    Ok(())
}

fn destination(folder: &Path, name: &str) -> Result<PathBuf, VaultError> {
    validate_name(name)?;
    let path = folder.join(name);
    if path.symlink_metadata().is_ok() {
        return Err(failure("That name is already in use"));
    }
    Ok(path)
}

impl Vault {
    /// Moves or renames an item and rewrites the links to it (a Kanban card's move).
    /// # Errors
    /// Fails for a missing item, a conflicting name, or an inaccessible destination.
    pub fn relocate(&self, key: &str, parent: &str, filename: &str) -> Result<String, VaultError> {
        let old = self.entry(key)?;
        let folder = self.folder(parent)?;
        if folder.starts_with(&old) {
            return Err(VaultError::InvalidPath);
        }
        if old.parent() == Some(folder.as_path()) && old.file_name() == Some(filename.as_ref()) {
            return Ok(key.into());
        }
        let target = destination(&folder, filename)?;
        let start = std::time::Instant::now();
        while self.catalog.state() == datalith_vault::CatalogState::Syncing {
            if start.elapsed() >= std::time::Duration::from_secs(30) {
                return Err(failure("Vault is still indexing"));
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        if self.catalog.state() != datalith_vault::CatalogState::Ready {
            return Err(failure(
                "Cannot rewrite links while the index is unavailable",
            ));
        }
        file_ops::rename(&self.catalog, &old, &target).map_err(failure)?;
        self.catalog.refresh_paths(vec![old]);
        self.record_path(target)
    }
}
