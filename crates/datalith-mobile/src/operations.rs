//! Provider mutations use relative names. Only undo copies go through the private filesystem.
use crate::files::{check_destination, name_key, valid_name};
use crate::{Entry, IndexState, MobileCatalog, MobileVault, VaultError, storage::validate};
use datalith_core::links;
use datalith_vault::{file_ops, path::unique_path_with, source::Snapshot};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, uniffi::Record)]
pub struct Relocation {
    pub path: String,
    pub updated: Vec<String>,
    pub failed: Vec<String>,
}

pub struct Deleted {
    backup: PathBuf,
    path: String,
    removed: Vec<Entry>,
    attempt: u64,
    publishing: Option<String>,
}

impl Deleted {
    // A provider can fail after writing only a prefix. Never use a matching
    // prefix at the destination as evidence that the file belongs to this undo.
    fn restore(&mut self, vault: &MobileVault, files: &mut Snapshot) -> Result<(), VaultError> {
        let entries = vault.entries()?;
        let id = self
            .backup
            .file_name()
            .ok_or(VaultError::Unavailable)?
            .to_string_lossy();
        while let Some(item) = self.removed.last() {
            let data = if item.folder {
                Vec::new()
            } else {
                fs::read(self.backup.join(&item.path)).map_err(unavailable)?
            };
            // A provider can publish successfully and lose the reply. Accept only
            // this pending move, with a vanished stage and the complete contents.
            let published = self.publishing.as_ref().is_some_and(|stage| {
                !entries.iter().any(|e| e.path == *stage)
                    && entries
                        .iter()
                        .any(|e| e.path == item.path && e.folder == item.folder)
            }) && (item.folder
                || vault.provider()?.read(item.path.clone())? == data);
            if !published {
                check_destination(&entries, &item.path)?;
                self.attempt = self.attempt.checked_add(1).ok_or(VaultError::Unavailable)?;
                let stage = Path::new(&item.parent)
                    .join(format!("Datalith-restore-{id}-{}", self.attempt))
                    .to_string_lossy()
                    .into_owned();
                check_destination(&entries, &stage)?;
                vault.restore_item(item, stage, data, &mut self.publishing)?;
            }
            self.publishing = None;
            if !item.folder {
                vault.snapshot_file(&item.path, files);
            }
            self.removed.pop();
        }
        Ok(())
    }
}

impl MobileVault {
    fn restore_item(
        &self,
        item: &Entry,
        stage: String,
        data: Vec<u8>,
        publishing: &mut Option<String>,
    ) -> Result<(), VaultError> {
        let created = self
            .provider()?
            .create(stage.clone(), item.folder, data.clone());
        if let Err(error) = created {
            if !item.folder && !matches!(error, VaultError::Conflict) {
                let partial = self.provider()?.read(stage.clone());
                if let Ok(bytes) = partial
                    && data.starts_with(&bytes)
                {
                    let _ = self.provider()?.delete(stage, Some(bytes));
                }
            }
            return Err(error);
        }
        if !item.folder {
            let read = self.provider()?.read(stage.clone());
            if !matches!(&read, Ok(bytes) if *bytes == data) {
                let _ = self.provider()?.delete(stage, Some(data));
                return Err(VaultError::Unavailable);
            }
        }
        let published = self.provider()?.rename(stage.clone(), item.path.clone());
        if let Err(error) = published {
            if self
                .provider()?
                .delete(stage.clone(), (!item.folder).then_some(data))
                .is_err()
                && !matches!(error, VaultError::Conflict)
            {
                *publishing = Some(stage);
            }
            return Err(error);
        }
        Ok(())
    }
}

fn unavailable<T>(_: T) -> VaultError {
    VaultError::Unavailable
}

pub fn free_name(entries: &[Entry], parent: &str, name: &str) -> String {
    unique_path_with(Path::new(parent), name, |path| {
        entries.iter().any(|e| Path::new(&e.path) == path)
    })
    .to_string_lossy()
    .into_owned()
}

fn subtree(entries: Vec<Entry>, path: &str) -> Result<Vec<Entry>, VaultError> {
    validate(path)?;
    let mut items: Vec<_> = entries
        .into_iter()
        .filter(|e| Path::new(&e.path).starts_with(path))
        .collect();
    items.sort_by(|a, b| a.path.cmp(&b.path));
    if items.first().is_none_or(|e| e.path != path) {
        return Err(VaultError::Unavailable);
    }
    Ok(items)
}

pub fn rebase(path: &str, old: &str, new: &str) -> String {
    if path == old {
        return new.to_owned();
    }
    path.strip_prefix(old)
        .filter(|suffix| suffix.starts_with('/'))
        .map_or_else(|| path.to_owned(), |suffix| format!("{new}{suffix}"))
}

impl MobileCatalog {
    fn vault(&self) -> Result<&MobileVault, VaultError> {
        self.session.as_deref().ok_or(VaultError::ReadOnly)
    }

    fn ensure_ready(&self) -> Result<(), VaultError> {
        if self
            .vault()?
            .catalogs()
            .iter()
            .any(|c| c.state() == IndexState::Loading)
        {
            return Err(VaultError::Indexing);
        }
        if self.state() == IndexState::Error {
            return Err(VaultError::Unavailable);
        }
        Ok(())
    }

    fn relocated(vault: &MobileVault, entries: &[Entry], old: &str, result: &Relocation) {
        let mut removed = Vec::new();
        let mut files = Snapshot::new();
        for entry in entries
            .iter()
            .filter(|e| !e.folder && Path::new(&e.path).starts_with(old))
        {
            removed.push(PathBuf::from(&entry.path));
            vault.snapshot_file(&rebase(&entry.path, old, &result.path), &mut files);
        }
        for path in &result.updated {
            if !files.contains_key(Path::new(path)) {
                vault.snapshot_file(path, &mut files);
            }
        }
        for catalog in vault.catalogs() {
            catalog.rebase_skipped(old, &result.path);
        }
        vault.changed(removed, files);
    }

    fn relocate(
        &self,
        path: &str,
        name: Option<&str>,
        destination: Option<&str>,
    ) -> Result<Relocation, VaultError> {
        validate(path)?;
        let vault = self.vault()?;
        let _guard = vault.writable()?;
        self.ensure_ready()?;
        let entries = vault.entries()?;
        let item = entries
            .iter()
            .find(|e| e.path == path)
            .ok_or(VaultError::Unavailable)?;
        let parent = destination.unwrap_or(&item.parent);
        if !parent.is_empty() {
            validate(parent)?;
            if Path::new(parent).starts_with(path)
                || !entries.iter().any(|e| e.path == parent && e.folder)
            {
                return Err(VaultError::Unavailable);
            }
        }
        let old = Path::new(path);
        let mut leaf = name.map_or_else(
            || {
                old.file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned()
            },
            |s| s.trim().to_owned(),
        );
        if !valid_name(&leaf) || name.is_some_and(|s| s.contains(char::is_control)) {
            return Err(VaultError::Unavailable);
        }
        if name.is_some()
            && !item.folder
            && datalith_core::file_types::FileKind::for_path(Path::new(&leaf)).is_none()
            && let Some(ext) = old.extension()
        {
            leaf.push('.');
            leaf.push_str(&ext.to_string_lossy());
        }
        let mut result = Relocation {
            path: path.to_owned(),
            updated: Vec::new(),
            failed: Vec::new(),
        };
        if Path::new(parent).join(&leaf) == old {
            return Ok(result);
        }
        let new = free_name(&entries, parent, &leaf);
        if destination.is_some() && Path::new(&new).file_name() != old.file_name() {
            return Err(VaultError::Conflict);
        }
        check_destination(&entries, &new)?;
        let root = self.index.root();
        let edits = file_ops::rename_edits(&self.index, &root.join(old), &root.join(&new))
            .map_err(unavailable)?;
        vault.provider()?.rename(path.to_owned(), new.clone())?;
        let after = vault.provider()?.list()?;
        if after.iter().any(|e| e.path == path)
            || !after
                .iter()
                .any(|e| e.path == new && e.folder == item.folder)
        {
            return Err(VaultError::Conflict);
        }
        for (source, edits) in edits {
            let source = source.strip_prefix(&root).map_err(unavailable)?;
            let target = rebase(&source.to_string_lossy(), path, &new);
            let update = || {
                let content = vault.read_text(target.clone())?;
                let occurrences = links::occurrences(&content);
                if edits.targets.iter().any(|(ordinal, expected)| {
                    occurrences
                        .get(*ordinal)
                        .is_none_or(|link| link.target != *expected)
                }) {
                    return Err(VaultError::Conflict);
                }
                let rewritten = links::rewrite(&content, &edits.replacements);
                if rewritten != content {
                    vault.replace(target.clone(), content, &rewritten)?;
                }
                Ok(())
            };
            if update().is_ok() {
                result.updated.push(target);
            } else {
                result.failed.push(target);
            }
        }
        result
            .failed
            .extend(self.skipped_files().iter().map(|p| rebase(p, path, &new)));
        result.failed.sort();
        result.failed.dedup();
        result.path = new;
        Self::relocated(vault, &entries, path, &result);
        Ok(result)
    }
}

#[uniffi::export]
impl MobileCatalog {
    /// # Errors
    /// Requires a writable folder and a ready catalog. Inspect failed for partial backlink updates.
    pub fn rename_item(&self, path: &str, name: &str) -> Result<Relocation, VaultError> {
        self.relocate(path, Some(name), None)
    }

    /// # Errors
    /// Rejects cycles and occupied destinations.
    pub fn move_item(&self, path: &str, parent: &str) -> Result<Relocation, VaultError> {
        self.relocate(path, None, Some(parent))
    }

    /// # Errors
    /// Exclusive creation preserves any competing copy, including on partial failure.
    pub fn duplicate(&self, path: &str) -> Result<String, VaultError> {
        let vault = self.vault()?;
        let _guard = vault.writable()?;
        self.ensure_ready()?;
        let entries = vault.entries()?;
        let item = entries
            .iter()
            .find(|e| e.path == path)
            .ok_or(VaultError::Unavailable)?;
        let name = path.rsplit('/').next().ok_or(VaultError::Unavailable)?;
        let new = free_name(&entries, &item.parent, name);
        check_destination(&entries, &new)?;
        let items = subtree(entries, path)?;
        let mut names = std::collections::BTreeSet::new();
        for item in &items {
            if !valid_name(item.path.rsplit('/').next().unwrap_or_default()) {
                return Err(VaultError::Unavailable);
            }
            if !names.insert(name_key(&item.path)) {
                return Err(VaultError::Conflict);
            }
        }
        let mut created = Snapshot::new();
        let result = items.into_iter().try_for_each(|item| {
            let target = rebase(&item.path, path, &new);
            let data = if item.folder {
                Vec::new()
            } else {
                vault.provider()?.read(item.path)?
            };
            vault
                .provider()?
                .create(target.clone(), item.folder, data)?;
            if !item.folder {
                vault.snapshot_file(&target, &mut created);
            }
            Ok(())
        });
        vault.changed(Vec::new(), created);
        result.map(|()| new)
    }

    /// # Errors
    /// Complete a private backup before removing any document. A partial failure remains undoable.
    pub fn delete_item(&self, path: &str) -> Result<(), VaultError> {
        let vault = self.vault()?;
        let _guard = vault.writable()?;
        self.ensure_ready()?;
        let (entries, excluded) = vault.listing()?;
        let items = subtree(entries, path)?;
        if excluded
            .iter()
            .any(|child| Path::new(child).starts_with(path))
        {
            return Err(VaultError::UnlistedChildren);
        }
        let mut history = self.undo.lock().map_err(unavailable)?;
        let backup = file_ops::deletion_destination(&self.index.root()).map_err(unavailable)?;
        fs::create_dir(&backup).map_err(unavailable)?;
        for item in &items {
            let copy = backup.join(&item.path);
            if item.folder {
                fs::create_dir_all(copy).map_err(unavailable)?;
            } else {
                let data = vault.provider()?.read(item.path.clone())?;
                file_ops::write_atomic(&copy, &data).map_err(unavailable)?;
            }
        }
        history.retain(|d| d.backup.exists());
        let mut deleted = Deleted {
            backup,
            path: path.to_owned(),
            removed: Vec::new(),
            attempt: 0,
            publishing: None,
        };
        let result = items.into_iter().rev().try_for_each(|item| {
            let expected = if item.folder {
                None
            } else {
                Some(fs::read(deleted.backup.join(&item.path)).map_err(unavailable)?)
            };
            vault.provider()?.delete(item.path.clone(), expected)?;
            deleted.removed.push(item);
            Ok(())
        });
        if !deleted.removed.is_empty() {
            if history.len() >= 20 {
                history.remove(0);
            }
            vault.changed(
                deleted
                    .removed
                    .iter()
                    .filter(|e| !e.folder)
                    .map(|e| PathBuf::from(&e.path))
                    .collect(),
                Snapshot::new(),
            );
            history.push(deleted);
        }
        result
    }

    /// # Errors
    /// Fails without replacing an occupied name. A retry resumes at that name.
    pub fn undo_delete(&self) -> Result<String, VaultError> {
        let vault = self.vault()?;
        let _guard = vault.writable()?;
        self.ensure_ready()?;
        let mut history = self.undo.lock().map_err(unavailable)?;
        let deleted = history.last_mut().ok_or(VaultError::Unavailable)?;
        let mut restored = Snapshot::new();
        let result = deleted.restore(vault, &mut restored);
        vault.changed(Vec::new(), restored);
        result?;
        let path = deleted.path.clone();
        let _ = fs::remove_dir_all(&deleted.backup);
        history.pop();
        drop(history);
        Ok(path)
    }
}
