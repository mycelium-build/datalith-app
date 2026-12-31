//! Provider mutations use relative names. Only undo copies go through the private filesystem.
use crate::files::{check_destination, invalid_name_text, name_key};
use crate::storage::parent_of;
use crate::{Entry, IndexState, MobileCatalog, MobileVault, VaultError, storage::validate};
pub mod backups;
mod journal;
use datalith_vault::{file_ops, path::unique_path_with, source::Snapshot};
pub use journal::{RecoveryCopy, private_recovery_copies};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, uniffi::Record)]
pub struct Relocation {
    pub path: String,
    pub updated: Vec<String>,
    pub failed: Vec<String>,
}

impl Relocation {
    fn report_unresolved<'a>(&mut self, from: &str, paths: impl Iterator<Item = &'a String>) {
        self.failed
            .extend(paths.map(|path| rebase(path, from, &self.path)));
        self.failed.sort();
        self.failed.dedup();
    }
}

#[derive(uniffi::Record)]
pub struct UndoOption {
    pub id: String,
    pub path: String,
    pub occupied_path: Option<String>,
    pub missing_parent: Option<String>,
}

struct Deleted {
    backup: PathBuf,
    recovery: PathBuf,
    path: String,
    removed: Vec<Entry>,
    attempt: u64,
    publishing: Option<String>,
}

impl Deleted {
    fn payload(&self) -> Result<&Path, VaultError> {
        if self
            .recovery
            .join(&self.path)
            .try_exists()
            .map_err(unavailable)?
        {
            Ok(&self.recovery)
        } else {
            Ok(&self.backup)
        }
    }

    fn id(&self) -> Result<&str, VaultError> {
        self.backup
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or(VaultError::Unavailable)
    }

    fn option(&self, entries: &[Entry]) -> Result<UndoOption, VaultError> {
        let next = self.removed.last().ok_or(VaultError::Unavailable)?;
        let key = name_key(&next.path);
        let occupied_path = entries
            .iter()
            .find(|e| name_key(&e.path) == key)
            .map(|e| e.path.clone());
        let missing_parent = (!next.parent.is_empty()
            && !entries.iter().any(|e| e.folder && e.path == next.parent))
        .then(|| next.parent.clone());
        Ok(UndoOption {
            id: self.id()?.to_owned(),
            path: self.path.clone(),
            occupied_path,
            missing_parent,
        })
    }

    fn stage_name(&self, item: &Entry) -> Result<String, VaultError> {
        let id = self.id()?;
        Ok(Path::new(&item.parent)
            .join(format!("Datalith-restore-{id}-{}", self.attempt))
            .to_string_lossy()
            .into_owned())
    }

    fn clean_stage(&mut self, vault: &MobileVault) -> Result<(), VaultError> {
        let (Some(stage), Some(item)) = (&self.publishing, self.removed.last()) else {
            return Ok(());
        };
        if *stage != self.stage_name(item)? {
            return Err(VaultError::Conflict);
        }
        let (entries, excluded) = vault.listing(None)?;
        let Some(found) = entries.iter().find(|e| e.path == *stage) else {
            // A vanished stage can mean a successful publish with a lost reply.
            return Ok(());
        };
        if item.folder && found.folder {
            if !entries
                .iter()
                .any(|e| e.path != *stage && Path::new(&e.path).starts_with(stage))
                && !excluded.iter().any(|p| Path::new(p).starts_with(stage))
            {
                vault.provider.delete(stage.clone(), None)?;
            }
        } else if !item.folder && !found.folder {
            let bytes = vault.provider.read(stage.clone())?;
            if fs::read(self.payload()?.join(&item.path))
                .map_err(unavailable)?
                .starts_with(&bytes)
            {
                vault.provider.delete(stage.clone(), Some(bytes))?;
            }
        }
        // A changed file or a nonempty directory is no longer ours to clean.
        self.publishing = None;
        self.checkpoint(false)
    }

    // A provider can fail after writing only a prefix. Never use a matching
    // prefix at the destination as evidence that the file belongs to this undo.
    fn restore(&mut self, vault: &MobileVault, files: &mut Snapshot) -> Result<(), VaultError> {
        self.clean_stage(vault)?;
        while let Some(item) = self.removed.last().cloned() {
            let entries = vault.siblings(&item.path)?;
            let data = if item.folder {
                Vec::new()
            } else {
                fs::read(self.payload()?.join(&item.path)).map_err(unavailable)?
            };
            // A provider can publish successfully and lose the reply. Accept only
            // this pending move, with a vanished stage and the complete contents.
            let published = self.publishing.as_ref().is_some_and(|stage| {
                !entries.iter().any(|e| e.path == *stage)
                    && entries
                        .iter()
                        .any(|e| e.path == item.path && e.folder == item.folder)
            }) && (item.folder || vault.provider.read(item.path.clone())? == data);
            let size = data.len();
            if !published {
                check_destination(&entries, &item.path)?;
                self.attempt = self.attempt.checked_add(1).ok_or(VaultError::Unavailable)?;
                let stage = self.stage_name(&item)?;
                check_destination(&entries, &stage)?;
                self.publishing = Some(stage.clone());
                self.checkpoint(false)?;
                vault.restore_item(&item, stage, data)?;
            }
            self.publishing = None;
            if !item.folder {
                vault.snapshot_file(&item.path, files, Some(size));
            }
            self.removed.pop();
            self.checkpoint(false)?;
        }
        Ok(())
    }
}

// A provider may change Unicode composition, but never accept a different
// case or pick arbitrarily between two distinct directory entries.
fn listed_path(
    entries: &[Entry],
    requested: &str,
    folder: bool,
) -> Result<Option<String>, VaultError> {
    let nfc = icu_normalizer::ComposingNormalizerBorrowed::new_nfc();
    let key = nfc.normalize(requested);
    let mut matches = entries.iter().filter(|e| nfc.normalize(&e.path) == key);
    let found = matches.next();
    if matches.next().is_some() {
        return Err(VaultError::Conflict);
    }
    Ok(found.filter(|e| e.folder == folder).map(|e| e.path.clone()))
}

impl MobileVault {
    fn case_stage(
        &self,
        entries: &[Entry],
        from: &str,
        to: &str,
        parent: &str,
    ) -> Result<String, VaultError> {
        let nfc = icu_normalizer::ComposingNormalizerBorrowed::new_nfc();
        let key = name_key(to);
        if nfc.normalize(from) == nfc.normalize(to)
            || entries
                .iter()
                .any(|e| e.path != from && name_key(&e.path) == key)
            || !self
                .children_of(parent)?
                .iter()
                .any(|e| e.path == from && e.can_rename_case)
        {
            return Err(VaultError::Conflict);
        }
        let nonce = std::time::UNIX_EPOCH
            .elapsed()
            .map_err(unavailable)?
            .as_nanos();
        let mut stage = Path::new(parent).join(format!("Datalith-rename-{nonce}"));
        if let Some(ext) = Path::new(from).extension() {
            stage.set_extension(ext);
        }
        let stage = stage.to_string_lossy().into_owned();
        check_destination(entries, &stage)?;
        Ok(stage)
    }

    fn rename_case(
        &self,
        from: &str,
        stage: &str,
        to: &str,
        folder: bool,
    ) -> Result<(), VaultError> {
        let first = self.provider.rename(from.to_owned(), stage.to_owned());
        let list = self.siblings(from)?;
        if list.iter().any(|e| e.path == from)
            || !list.iter().any(|e| e.path == stage && e.folder == folder)
        {
            return Err(first.err().unwrap_or(VaultError::Conflict));
        }
        // A provider can publish a move and then lose the reply. Reconcile
        // exact directory entries before attempting rollback or editing links.
        let second = check_destination(&list, to)
            .and_then(|()| self.provider.rename(stage.to_owned(), to.to_owned()));
        let list = self.siblings(from)?;
        if !list.iter().any(|e| e.path == stage) && listed_path(&list, to, folder)?.is_some() {
            return Ok(());
        }
        if list.iter().any(|e| e.path == stage && e.folder == folder)
            && check_destination(&list, from).is_ok()
        {
            let _ = self.provider.rename(stage.to_owned(), from.to_owned());
        }
        Err(second.err().unwrap_or(VaultError::Conflict))
    }

    fn restore_item(&self, item: &Entry, stage: String, data: Vec<u8>) -> Result<(), VaultError> {
        let created = self
            .provider
            .create(stage.clone(), item.folder, data.clone());
        if let Err(error) = created {
            if !item.folder && !matches!(error, VaultError::Conflict) {
                let partial = self.provider.read(stage.clone());
                if let Ok(bytes) = partial
                    && data.starts_with(&bytes)
                {
                    let _ = self.provider.delete(stage, Some(bytes));
                }
            }
            return Err(error);
        }
        if !item.folder {
            let read = self.provider.read(stage.clone());
            if !matches!(&read, Ok(bytes) if *bytes == data) {
                let _ = self.provider.delete(stage, Some(data));
                return Err(VaultError::Unavailable);
            }
        }
        let published = self.provider.rename(stage.clone(), item.path.clone());
        if let Err(error) = published {
            let _ = self.provider.delete(stage, (!item.folder).then_some(data));
            return Err(error);
        }
        if !item.folder && self.provider.read(item.path.clone())? != data {
            return Err(VaultError::Unavailable);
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
        if self.cache_busy() {
            return Err(VaultError::CacheBusy);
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
            vault.snapshot_file(&rebase(&entry.path, old, &result.path), &mut files, None);
        }
        for path in &result.updated {
            if !files.contains_key(Path::new(path)) {
                vault.snapshot_file(path, &mut files, None);
            }
        }
        for catalog in vault.catalogs() {
            catalog.rebase_skipped(old, &result.path);
        }
        vault.changed(removed, files);
    }

    fn relocation_leaf(old: &Path, name: Option<&str>, folder: bool) -> Result<String, VaultError> {
        if name.and_then(invalid_name_text).is_some() {
            return Err(VaultError::Unavailable);
        }
        let mut leaf = name.map_or_else(
            || {
                old.file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned()
            },
            |s| s.trim().to_owned(),
        );
        if name.is_some()
            && !folder
            && datalith_core::file_types::FileKind::for_path(Path::new(&leaf)).is_none()
            && let Some(ext) = old.extension()
        {
            leaf.push('.');
            leaf.push_str(&ext.to_string_lossy());
        }
        Ok(leaf)
    }
    pub(crate) fn relocate(
        &self,
        path: &str,
        name: Option<&str>,
        destination: Option<&str>,
        expected: Option<&mut String>,
    ) -> Result<Relocation, VaultError> {
        validate(path)?;
        let vault = self.vault()?;
        let _guard = vault.writable()?;
        self.ensure_ready()?;
        if self.verification_remaining().remaining != 0 {
            return Err(VaultError::Indexing);
        }
        let (entries, _) = vault.operation_listing(path, destination, false)?;
        let item = entries
            .iter()
            .find(|e| e.path == path)
            .ok_or(VaultError::Unavailable)?;
        if let Some(expected) = expected.as_ref()
            && (item.folder || vault.provider.read(path.to_owned())? != expected.as_bytes())
        {
            return Err(VaultError::Conflict);
        }
        let parent = destination.unwrap_or(&item.parent);
        if !parent.is_empty() {
            validate(parent)?;
            let is_parent = |e: &Entry| e.path == parent && e.folder;
            if Path::new(parent).starts_with(path)
                || (!entries.iter().any(is_parent)
                    && !vault.siblings(parent)?.iter().any(is_parent))
            {
                return Err(VaultError::Unavailable);
            }
        }
        let old = Path::new(path);
        let leaf = Self::relocation_leaf(old, name, item.folder)?;
        let mut result = Relocation {
            path: path.to_owned(),
            updated: Vec::new(),
            failed: Vec::new(),
        };
        if Path::new(parent).join(&leaf) == old {
            return Ok(result);
        }
        let requested = Path::new(parent).join(&leaf).to_string_lossy().into_owned();
        let stage = if name.is_some() && name_key(path) == name_key(&requested) {
            Some(vault.case_stage(&entries, path, &requested, parent)?)
        } else {
            None
        };
        let new = if stage.is_some() {
            requested
        } else {
            let new = free_name(&entries, parent, &leaf);
            if destination.is_some() && Path::new(&new).file_name() != old.file_name() {
                return Err(VaultError::Conflict);
            }
            check_destination(&entries, &new)?;
            new
        };
        let _lock = self.operation_lock()?;
        let (changes, ambiguous) =
            self.prepare_move(path, &new, item.folder, stage.as_deref(), &entries)?;
        let moved = stage.as_deref().map_or_else(
            || vault.provider.rename(path.to_owned(), new.clone()),
            |stage| vault.rename_case(path, stage, &new, item.folder),
        );
        if let Err(error) = moved {
            if vault.siblings(path).is_ok_and(|list| {
                list.iter().any(|e| e.path == path)
                    && !list.iter().any(|e| stage.as_ref() == Some(&e.path))
            }) {
                self.finish_move()?;
            }
            return Err(error);
        }
        let mut after = vault.siblings(path)?;
        if parent != parent_of(path) {
            after.extend(vault.siblings(&new)?);
        }
        // An existing sibling in another composition is a distinct file.
        let nfc = icu_normalizer::ComposingNormalizerBorrowed::new_nfc();
        let original = nfc.normalize(path);
        if after.iter().any(|e| {
            e.path == path
                || (nfc.normalize(&e.path) == original
                    && !entries.iter().any(|old| old.path == e.path))
        }) {
            return Err(VaultError::Conflict);
        }
        result.path = listed_path(&after, &new, item.folder)?.ok_or(VaultError::Conflict)?;
        journal::apply_links(vault, &changes, &new, &mut result);
        if let Some(expected) = expected
            && result.updated.contains(&result.path)
            && let Some((_, _, replacements)) = changes.iter().find(|(target, _, _)| target == &new)
        {
            *expected = datalith_core::links::rewrite(expected, replacements);
        }
        self.finish_move()?;
        let skipped = self.skipped_files();
        result.report_unresolved(path, ambiguous.iter().chain(&skipped));
        Self::relocated(vault, &entries, path, &result);
        Ok(result)
    }
}

#[uniffi::export]
impl MobileCatalog {
    /// # Errors
    /// Requires a writable folder and a ready catalog. Inspect failed for partial backlink updates.
    pub fn rename_item(&self, path: &str, name: &str) -> Result<Relocation, VaultError> {
        self.relocate(path, Some(name), None, None)
    }

    /// # Errors
    /// Rejects cycles and occupied destinations.
    pub fn move_item(&self, path: &str, parent: &str) -> Result<Relocation, VaultError> {
        self.relocate(path, None, Some(parent), None)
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
                vault.provider.read(item.path)?
            };
            let size = data.len();
            vault.provider.create(target.clone(), item.folder, data)?;
            if !item.folder {
                vault.snapshot_file(&target, &mut created, Some(size));
            }
            Ok(())
        });
        vault.changed(Vec::new(), created);
        result.map(|()| new)
    }

    /// # Errors
    /// Complete a private backup before removing any document. A partial failure remains undoable.
    pub fn delete_item(&self, path: &str) -> Result<String, VaultError> {
        let vault = self.vault()?;
        let _guard = vault.writable()?;
        self.ensure_ready()?;
        let (entries, excluded) = vault.operation_listing(path, None, true)?;
        let items = subtree(entries, path)?;
        if excluded
            .iter()
            .any(|child| Path::new(child).starts_with(path))
        {
            return Err(VaultError::UnlistedChildren);
        }
        let _lock = self.operation_lock()?;
        let copies = backups::Copies::new(&self.index.root())?;
        let backup = file_ops::deletion_destination(&copies.undo).map_err(unavailable)?;
        fs::create_dir(&backup).map_err(unavailable)?;
        for item in &items {
            let copy = backup.join(&item.path);
            if item.folder {
                fs::create_dir_all(copy).map_err(unavailable)?;
            } else {
                if copy.try_exists().map_err(unavailable)? {
                    return Err(VaultError::Conflict);
                }
                let data = vault.provider.read(item.path.clone())?;
                file_ops::write_atomic(&copy, &data).map_err(unavailable)?;
            }
        }

        let mut deleted = Deleted {
            recovery: backups::record(&copies.recovery, &backup)?,
            backup,
            path: path.to_owned(),
            removed: Vec::new(),
            attempt: 0,
            publishing: None,
        };
        deleted.prepare(&items)?;
        let result = items.into_iter().rev().try_for_each(|item| {
            let expected = if item.folder {
                None
            } else {
                Some(fs::read(deleted.backup.join(&item.path)).map_err(unavailable)?)
            };
            let name = item.path.clone();
            deleted.removed.push(item);
            deleted.checkpoint(true)?;
            vault.provider.delete(name, expected)?;
            deleted.checkpoint(false)
        });
        if !deleted.removed.is_empty() {
            if result.is_err() {
                deleted = Deleted::load(&deleted.backup, vault, &copies)?.1;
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
            self.history(true)?;
        }
        result?;
        Ok(deleted.id()?.to_owned())
    }

    /// Newest first, including interrupted operations that still have missing items.
    /// # Errors
    /// Requires a writable provider and readable private backups.
    pub fn undo_paths(&self) -> Result<Vec<String>, VaultError> {
        let _guard = self.vault()?.writable()?;
        let _lock = self.operation_lock()?;
        Ok(self
            .history(false)?
            .into_iter()
            .rev()
            .map(|deleted| deleted.path)
            .collect())
    }

    /// Newest first. The reported blockers are advisory. A retry rechecks the provider.
    /// # Errors
    /// Requires a writable provider, a listing and readable private backups.
    pub fn undo_options(&self) -> Result<Vec<UndoOption>, VaultError> {
        let vault = self.vault()?;
        let _guard = vault.writable()?;
        let _lock = self.operation_lock()?;
        let history = self.history(false)?;
        if history.is_empty() {
            return Ok(Vec::new());
        }
        let entries = vault.entries()?;
        history
            .iter()
            .rev()
            .map(|deleted| deleted.option(&entries))
            .collect()
    }

    /// # Errors
    /// Fails without replacing an occupied name. A retry resumes at that name.
    pub fn undo_delete(&self) -> Result<String, VaultError> {
        self.restore_deleted(None)
    }

    /// Restore the exact record returned by `undo_options`, even for repeated names.
    /// # Errors
    /// Fails for a stale id or if the provider refuses the restoration.
    pub fn undo_delete_by_id(&self, id: &str) -> Result<String, VaultError> {
        self.restore_deleted(Some(id))
    }
}

impl MobileCatalog {
    fn restore_deleted(&self, id: Option<&str>) -> Result<String, VaultError> {
        let vault = self.vault()?;
        let _guard = vault.writable()?;
        self.ensure_ready()?;
        let _lock = self.operation_lock()?;
        let mut history = self.history(false)?;
        let selected = history
            .iter()
            .rposition(|record| id.is_none_or(|id| record.id().is_ok_and(|value| value == id)))
            .ok_or(VaultError::Unavailable)?;
        // A blocked restore must not leave the older copies exposed to expiry.
        for record in &mut history {
            record.protect()?;
        }
        let deleted = history.get_mut(selected).ok_or(VaultError::Unavailable)?;
        let mut restored = Snapshot::new();
        let result = deleted.restore(vault, &mut restored);
        vault.changed(Vec::new(), restored);
        if let Err(error) = result {
            backups::Copies::new(&self.index.root())?.failed(deleted.id()?)?;
            return Err(error);
        }
        let path = deleted.path.clone();
        let _ = fs::remove_dir_all(&deleted.recovery);
        let _ = fs::remove_dir_all(&deleted.backup);

        Ok(path)
    }
}
