use std::path::{Path, PathBuf};
use std::sync::Arc;

use datalith_vault::{file_ops, path};

use crate::{NodeKind, Vault, VaultError, relative};

#[derive(uniffi::Object)]
pub struct DeletedItem {
    vault_root: PathBuf,
    deleted: file_ops::Deleted,
}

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

#[uniffi::export]
impl Vault {
    /// # Errors
    /// The parent must be writable and the requested name available.
    pub fn create(&self, parent: &str, name: &str, kind: NodeKind) -> Result<String, VaultError> {
        let folder = self.folder(parent)?;
        let ext = match kind {
            NodeKind::Note => ".md",
            NodeKind::Todo => ".todotxt",
            NodeKind::Base => ".base",
            NodeKind::Folder => "",
            _ => return Err(VaultError::InvalidPath),
        };
        if name.trim().is_empty() {
            return Err(failure("Enter a name"));
        }
        let filename = format!("{name}{ext}");
        let target = destination(&folder, &filename)?;
        let created = if kind == NodeKind::Folder {
            let created = file_ops::create_folder(&folder).map_err(failure)?;
            if created != target
                && let Err(error) = std::fs::rename(&created, &target)
            {
                let _ = std::fs::remove_dir(&created);
                return Err(error.into());
            }
            target
        } else {
            let content = if kind == NodeKind::Base {
                file_ops::NEW_BASE_CONTENT
            } else {
                ""
            };
            file_ops::create(&folder, &filename, content).map_err(failure)?
        };
        self.record_path(created)
    }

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

    /// # Errors
    /// Returns an error when the sibling cannot be created.
    pub fn duplicate(&self, key: &str) -> Result<String, VaultError> {
        self.record_path(file_ops::duplicate(&self.root, &self.entry(key)?).map_err(failure)?)
    }

    /// # Errors
    /// Returns an error when the item cannot be moved aside.
    pub fn delete(&self, key: &str) -> Result<Arc<DeletedItem>, VaultError> {
        let path = self.entry(key)?;
        let deleted = file_ops::delete(&self.root, &path).map_err(failure)?;
        self.catalog.refresh_paths(vec![path]);
        Ok(Arc::new(DeletedItem {
            vault_root: self.root.clone(),
            deleted,
        }))
    }

    /// # Errors
    /// Fails if the original location is occupied or belongs to a different vault.
    pub fn restore(&self, item: &DeletedItem) -> Result<(), VaultError> {
        self.ensure_writable()?;
        let path = &item.deleted.original;
        if item.vault_root != self.root
            || !path::normalized_path(path.parent().ok_or(VaultError::InvalidPath)?)
                .starts_with(&self.root)
        {
            return Err(VaultError::InvalidPath);
        }
        file_ops::restore(&item.deleted).map_err(failure)?;
        self.catalog.refresh_paths(vec![path.clone()]);
        Ok(())
    }
}
