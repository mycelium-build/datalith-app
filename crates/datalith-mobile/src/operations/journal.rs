//! Write intents before changing provider files. A scan can be rebuilt from the
//! provider, but undo bytes and the original backlink targets cannot.
use super::backups::{self, Copies};
use super::{Deleted, Relocation, unavailable};
use crate::{Entry, MobileCatalog, MobileVault, VaultError, files::entry, storage::validate};
use datalith_core::links;
use datalith_vault::file_ops;
use std::fs;
use std::path::Path;

pub(super) type Manifest = (u64, String, Vec<(String, bool)>);
pub(super) type Cursor = (usize, bool, u64, Option<String>);

#[derive(uniffi::Record)]
pub struct RecoveryCopy {
    pub original_path: String,
    pub backup_path: String,
    pub in_recovery: bool,
}

impl Deleted {
    pub(super) fn protect(&mut self) -> Result<(), VaultError> {
        let directory = self.backup.parent().ok_or(VaultError::Unavailable)?;
        let recovery = directory.with_file_name("recovery");
        if directory == recovery {
            return Ok(());
        }
        fs::create_dir_all(&recovery).map_err(unavailable)?;
        let destination = recovery.join(self.backup.file_name().ok_or(VaultError::Unavailable)?);
        if destination.try_exists().map_err(unavailable)? {
            return Err(VaultError::Conflict);
        }
        fs::rename(&self.backup, &destination).map_err(unavailable)?;
        self.backup = destination;
        Ok(())
    }

    pub(super) fn prepare(&self, items: &[Entry]) -> Result<(), VaultError> {
        let created = u64::try_from(
            std::time::UNIX_EPOCH
                .elapsed()
                .map_err(unavailable)?
                .as_nanos(),
        )
        .map_err(unavailable)?;
        let paths: Vec<_> = items
            .iter()
            .rev()
            .map(|item| (&item.path, item.folder))
            .collect();
        let data = serde_json::to_vec(&(created, &self.path, paths)).map_err(unavailable)?;
        file_ops::write_atomic(&self.backup.join(".manifest"), &data).map_err(unavailable)
    }

    pub(super) fn checkpoint(&self, deleting: bool) -> Result<(), VaultError> {
        let data =
            serde_json::to_vec(&(self.removed.len(), deleting, self.attempt, &self.publishing))
                .map_err(unavailable)?;
        file_ops::write_atomic(&self.backup.join(".cursor"), &data).map_err(unavailable)
    }

    pub(super) fn load(
        backup: &Path,
        vault: &MobileVault,
        copies: &Copies,
    ) -> Result<(u64, Self), VaultError> {
        let (created, path, items): Manifest =
            serde_json::from_slice(&fs::read(backup.join(".manifest")).map_err(unavailable)?)
                .map_err(unavailable)?;
        let (count, deleting, attempt, publishing): Cursor =
            serde_json::from_slice(&fs::read(backup.join(".cursor")).map_err(unavailable)?)
                .map_err(unavailable)?;
        validate(&path)?;
        if let Some(stage) = &publishing {
            validate(stage)?;
        }
        let mut removed = Vec::new();
        for (name, folder) in items.get(..count).ok_or(VaultError::Unavailable)? {
            validate(name)?;
            if !Path::new(name).starts_with(&path) {
                return Err(VaultError::Unavailable);
            }
            removed.push(entry(name.clone(), *folder));
        }
        let mut deleted = Self {
            backup: backup.to_owned(),
            recovery: backups::record(&copies.recovery, backup)?,
            path,
            removed,
            attempt,
            publishing,
        };
        // The last delete may have succeeded without a reply, or may not have
        // run. Never resume deleting. Offer to undo exactly the missing items.
        if deleting && let Some(last) = deleted.removed.last() {
            if vault
                .entries()?
                .iter()
                .any(|e| e.path == last.path && e.folder == last.folder)
                && (last.folder
                    || vault.provider.read(last.path.clone())?
                        == fs::read(backup.join(&last.path)).map_err(unavailable)?)
            {
                deleted.removed.pop();
            }
            deleted.checkpoint(false)?;
        }
        Ok((created, deleted))
    }
}

impl MobileCatalog {
    pub(super) fn operation_lock(&self) -> Result<fs::File, VaultError> {
        let lock =
            fs::File::create(self.index.root().join("operations.lock")).map_err(unavailable)?;
        lock.try_lock().map_err(unavailable)?;
        Copies::new(&self.index.root())?.finish_failed()?;
        Ok(lock)
    }

    pub(crate) fn clean_restore_stages(&self) -> Result<(), VaultError> {
        let copies = Copies::new(&self.index.root())?;
        let dir = datalith_vault::environment::vault_dir(&copies.undo)
            .map_err(unavailable)?
            .join("recovery");
        if !dir.try_exists().map_err(unavailable)? {
            return Ok(());
        }
        let vault = self.vault()?;
        let _guard = vault.writable()?;
        let _lock = self.operation_lock()?;
        for entry in fs::read_dir(dir).map_err(unavailable)? {
            let entry = entry.map_err(unavailable)?;
            let backup = entry.path();
            if entry.file_type().map_err(unavailable)?.is_dir()
                && backup.join(".cursor").try_exists().map_err(unavailable)?
            {
                let (_, mut deleted) = Deleted::load(&backup, vault, &copies)?;
                // One offline item must not prevent cleanup of other attempts.
                let _ = deleted.clean_stage(vault);
            }
        }
        Ok(())
    }

    pub(super) fn history(&self, expire: bool) -> Result<Vec<Deleted>, VaultError> {
        let vault = self.vault()?;
        let copies = Copies::new(&self.index.root())?;
        let root = datalith_vault::environment::vault_dir(&copies.undo).map_err(unavailable)?;
        let mut records = Vec::new();
        let now = std::time::UNIX_EPOCH.elapsed().map_err(unavailable)?;
        for dir in [root.join("deleted"), root.join("recovery")] {
            if !dir.try_exists().map_err(unavailable)? {
                continue;
            }
            for item in fs::read_dir(dir).map_err(unavailable)? {
                let item = item.map_err(unavailable)?;
                let backup = item.path();
                if item.file_type().map_err(unavailable)?.is_dir()
                    && backup.join(".cursor").try_exists().map_err(unavailable)?
                {
                    let record = Deleted::load(&backup, vault, &copies)?;
                    if expire
                        && now.saturating_sub(std::time::Duration::from_nanos(record.0))
                            >= std::time::Duration::from_hours(1)
                    {
                        fs::remove_file(backup.join(".cursor")).map_err(unavailable)?;
                    } else if !record.1.removed.is_empty() {
                        records.push(record);
                    }
                }
            }
        }
        records.sort_by_key(|(created, _)| *created);
        let discard = records.len().saturating_sub(20);
        for (_, old) in records.drain(..discard) {
            fs::remove_file(old.backup.join(".cursor")).map_err(unavailable)?;
        }
        Ok(records.into_iter().map(|(_, deleted)| deleted).collect())
    }
}

type Targets = Vec<(usize, String)>;
type Change = (String, Targets, Targets);
type MovePlan = (String, String, bool, Vec<Change>, Option<String>);

fn read_plan(path: &Path) -> Result<MovePlan, VaultError> {
    let bytes = fs::read(path).map_err(unavailable)?;
    serde_json::from_slice(&bytes).or_else(|_| {
        let (from, to, folder, changes) = serde_json::from_slice(&bytes).map_err(unavailable)?;
        Ok((from, to, folder, changes, None))
    })
}

fn matches_links(occurrences: &[links::LinkOccurrence], targets: &Targets) -> bool {
    targets.iter().all(|(ordinal, value)| {
        occurrences
            .get(*ordinal)
            .is_some_and(|link| link.target == *value)
    })
}

pub(super) fn apply_links(
    vault: &MobileVault,
    changes: &[Change],
    requested: &str,
    result: &mut Relocation,
) {
    for (target, expected, replacements) in changes {
        let target = super::rebase(target, requested, &result.path);
        let update = || {
            let content = vault.read_text(target.clone())?;
            let occurrences = links::occurrences(&content);
            if matches_links(&occurrences, replacements) {
                return Ok(());
            }
            if !matches_links(&occurrences, expected) {
                return Err(VaultError::Conflict);
            }
            let rewritten = links::rewrite(&content, replacements);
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
}

// Keep the availability information until we know that this listing can
// distinguish a deleted document from an omitted or undownloaded one.
fn move_entries(vault: &MobileVault, plan: &MovePlan) -> Result<Option<Vec<Entry>>, VaultError> {
    let (from, to, _, changes, stage) = plan;
    let listing = vault.provider.list()?;
    let mut uncertain = std::collections::HashSet::new();
    for item in &listing {
        let path = Path::new(&item.path);
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or_default();
        let missing = if name == ".unlisted" {
            path.parent().unwrap_or(path).to_path_buf()
        } else if let Some(file) = name
            .strip_prefix('.')
            .and_then(|s| s.strip_suffix(".icloud"))
        {
            path.with_file_name(file)
        } else if !item.available {
            path.to_path_buf()
        } else {
            continue;
        };
        uncertain.insert(std::path::PathBuf::from(super::name_key(
            &missing.to_string_lossy(),
        )));
    }
    let mut affected = [from, to]
        .into_iter()
        .chain(stage)
        .chain(changes.iter().map(|c| &c.0));
    if !uncertain.is_empty()
        && affected.any(|p| {
            Path::new(&super::name_key(p))
                .ancestors()
                .any(|a| uncertain.contains(a))
        })
    {
        return Ok(None);
    }
    Ok(Some(MobileVault::listed_entries(listing, None)?.0))
}

fn reported_paths(path: &Path) -> Result<Vec<String>, VaultError> {
    let (from, to, _, changes, stage) = read_plan(path)?;
    let mut paths = vec![from, to];
    paths.extend(stage);
    paths.extend(changes.into_iter().map(|(target, ..)| target));
    Ok(paths)
}

impl MobileCatalog {
    fn oldest_notice(&self) -> Result<Option<std::path::PathBuf>, VaultError> {
        let dir = self.index.root().join("relocation-notices");
        if !dir.try_exists().map_err(unavailable)? {
            return Ok(None);
        }
        let mut paths = Vec::new();
        for entry in fs::read_dir(dir).map_err(unavailable)? {
            let path = entry.map_err(unavailable)?.path();
            if path.extension().is_some_and(|s| s == "json") {
                paths.push(path);
            }
        }
        Ok(paths.into_iter().min())
    }

    fn archive_move(&self, journal: &Path) -> Result<(), VaultError> {
        if !journal.try_exists().map_err(unavailable)? {
            return Ok(());
        }
        let dir = self.index.root().join("relocation-notices");
        fs::create_dir_all(&dir).map_err(unavailable)?;
        let time = std::time::UNIX_EPOCH
            .elapsed()
            .map_err(unavailable)?
            .as_nanos();
        let notice = dir.join(format!("{time:039}.json"));
        if notice.try_exists().map_err(unavailable)? {
            return Err(VaultError::Conflict);
        }
        // Never replay an obsolete plan over a later move. Keep its exact
        // report across restarts until the app acknowledges what it showed.
        fs::rename(journal, notice).map_err(unavailable)
    }

    pub(super) fn prepare_move(
        &self,
        from: &str,
        to: &str,
        folder: bool,
        stage: Option<&str>,
        entries: &[Entry],
    ) -> Result<(Vec<Change>, Vec<String>), VaultError> {
        let root = self.index.root();
        let journal = root.join("relocation.json");
        let links = self.index.authored_links().map_err(unavailable)?;
        let paths_for = |entries: &[Entry]| {
            crate::files::LinkPaths::new(
                entries
                    .iter()
                    .filter(|e| !e.folder)
                    .map(|e| e.path.as_str()),
            )
        };
        let mut paths = paths_for(entries);
        // A suffix match may have acquired a namesake outside the touched folders.
        if links.iter().any(|(source, _, target)| {
            let (matches, suffix) = paths.candidates(source, target);
            suffix && matches.iter().any(|p| Path::new(p).starts_with(from))
        }) {
            paths = paths_for(&self.vault()?.entries()?);
        }
        let mut edits = std::collections::BTreeMap::<String, file_ops::LinkEdits>::new();
        let mut ambiguous = Vec::new();
        for (source, ordinal, target) in links {
            let matches = paths.matches(&source, &target);
            let [path] = matches.as_slice() else {
                if matches.iter().any(|path| Path::new(path).starts_with(from)) {
                    ambiguous.push(source);
                }
                continue;
            };
            if !Path::new(path).starts_with(from) {
                continue;
            }
            let renamed = super::rebase(path, from, to);
            let replacement =
                links::replacement_target(&target, Path::new(&renamed), Path::new(""));
            let edit = edits.entry(super::rebase(&source, from, to)).or_default();
            edit.targets.push((ordinal, target));
            edit.replacements.push((ordinal, replacement));
        }
        let changes: Vec<_> = edits
            .into_iter()
            .map(|(path, e)| (path, e.targets, e.replacements))
            .collect();
        let data = serde_json::to_vec(&(from, to, folder, &changes, stage)).map_err(unavailable)?;
        self.archive_move(&journal)?;
        file_ops::write_atomic(&journal, &data).map_err(unavailable)?;
        Ok((changes, ambiguous))
    }

    pub(super) fn finish_move(&self) -> Result<(), VaultError> {
        fs::remove_file(self.index.root().join("relocation.json")).map_err(unavailable)
    }

    pub(crate) fn recover_move(&self) -> Result<(), VaultError> {
        let path = self.index.root().join("relocation.json");
        if !path.try_exists().map_err(unavailable)? {
            return Ok(());
        }
        let vault = self.vault()?;
        let _guard = vault.writable()?;
        let _lock = self.operation_lock()?;
        let plan = read_plan(&path)?;
        let entries = move_entries(vault, &plan)?.ok_or(VaultError::Unavailable)?;
        let (from, to, folder, changes, stage) = plan;
        validate(&from)?;
        validate(&to)?;
        let before = super::listed_path(&entries, &from, folder)?.is_some();
        let after = super::listed_path(&entries, &to, folder)?;
        if let Some(stage) = stage
            && entries
                .iter()
                .any(|e| e.path == stage && e.folder == folder)
        {
            validate(&stage)?;
            super::check_destination(&entries, &from)?;
            vault.provider.rename(stage.clone(), from.clone())?;
            let list = vault.entries()?;
            if super::listed_path(&list, &from, folder)?.is_none()
                || list.iter().any(|e| e.path == stage)
            {
                return Err(VaultError::Conflict);
            }
            return self.finish_move();
        }
        if before && after.is_none() {
            return self.finish_move();
        }
        if before {
            return Err(VaultError::Conflict);
        }
        let mut result = Relocation {
            path: after.ok_or(VaultError::Conflict)?,
            updated: Vec::new(),
            failed: Vec::new(),
        };
        apply_links(vault, &changes, &to, &mut result);
        if !result.failed.is_empty() {
            return Err(VaultError::Conflict);
        }
        self.finish_move()
    }
}

#[uniffi::export]
impl MobileCatalog {
    /// Absolute, app-private locations for exporting copies left by failed restores.
    /// # Errors
    /// Requires a provider catalog and readable private storage.
    pub fn recovery_copies(&self) -> Result<Vec<RecoveryCopy>, VaultError> {
        self.vault()?;
        let _lock = self.operation_lock()?;
        Copies::new(&self.index.root())?.list(false)
    }

    /// The oldest archived notice, or the move still being retried on refresh.
    /// The old and new names precede any temporary path and backlink sources.
    /// # Errors
    /// Returns an error if the private journal is unreadable.
    pub fn pending_relocation(&self) -> Result<Vec<String>, VaultError> {
        if self.session.is_none() {
            return Ok(Vec::new());
        }
        let _lock = self.operation_lock()?;
        if let Some(notice) = self.oldest_notice()? {
            return reported_paths(&notice);
        }
        let path = self.index.root().join("relocation.json");
        if !path.try_exists().map_err(unavailable)? {
            return Ok(Vec::new());
        }
        reported_paths(&path)
    }

    /// Pass the exact list shown to the user. False means it changed or is
    /// still active. On true, check again for another notice.
    /// # Errors
    /// Requires a writable provider and access to the private journal.
    pub fn acknowledge_relocation(&self, paths: &[String]) -> Result<bool, VaultError> {
        let vault = self.vault()?;
        let _guard = vault.writable()?;
        let _lock = self.operation_lock()?;
        if let Some(notice) = self.oldest_notice()? {
            if reported_paths(&notice)? != paths {
                return Ok(false);
            }
            fs::remove_file(notice).map_err(unavailable)?;
            return Ok(true);
        }
        let journal = self.index.root().join("relocation.json");
        if !journal.try_exists().map_err(unavailable)? || reported_paths(&journal)? != paths {
            return Ok(false);
        }
        // Never retire a temporary rename or a backlink that can still be replayed.
        let plan = read_plan(&journal)?;
        let Some(entries) = move_entries(vault, &plan)? else {
            return Ok(false);
        };
        let (from, to, folder, changes, stage) = plan;
        let after = super::listed_path(&entries, &to, folder)?;
        if super::listed_path(&entries, &from, folder)?.is_some()
            || entries.iter().any(|e| stage.as_ref() == Some(&e.path))
        {
            return Ok(false);
        }
        for (target, expected, replacements) in changes {
            let path = super::rebase(&target, &to, after.as_deref().unwrap_or(&to));
            let Some(listed) = super::listed_path(&entries, &path, false)? else {
                continue;
            };
            let Ok(content) = vault.read_text(listed) else {
                return Ok(false);
            };
            // With both names gone there is no destination to repair links to.
            // Retire the plan only here, after the exact report was acknowledged.
            if after.is_none() {
                continue;
            }
            let occurrences = links::occurrences(&content);
            if matches_links(&occurrences, &expected) && !matches_links(&occurrences, &replacements)
            {
                return Ok(false);
            }
        }
        self.finish_move()?;
        Ok(true)
    }
}

/// List protected and undoable copies even without the original folder grant.
/// # Errors
/// Returns an error for unreadable backups or a concurrent operation. Retry once idle.
#[uniffi::export]
pub fn private_recovery_copies(identity: &str) -> Result<Vec<RecoveryCopy>, VaultError> {
    if identity.is_empty() {
        return Ok(Vec::new());
    }
    let root = crate::catalog::private_root(identity)?;
    let copies = Copies::new(&root)?;
    if !root.try_exists().map_err(unavailable)?
        && !copies.undo.try_exists().map_err(unavailable)?
        && !copies.recovery.try_exists().map_err(unavailable)?
    {
        return Ok(Vec::new());
    }
    fs::create_dir_all(&root).map_err(unavailable)?;
    let lock = fs::File::create(root.join("operations.lock")).map_err(unavailable)?;
    lock.try_lock_shared().map_err(unavailable)?;
    copies.list(true)
}
