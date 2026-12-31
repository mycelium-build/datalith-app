//! Folder rules for the sorter:
//! per-folder purposes, destination exclusions, and inbox markers stored in `<vault>/.datalith/[<channel>/]folders.toml`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use datalith_core::channel::Channel;

/// File name of the purposes store inside the vault's state folder.
pub const PURPOSES_FILE: &str = "folders.toml";

#[allow(clippy::trivially_copy_pass_by_ref)]
const fn is_false(value: &bool) -> bool {
    !*value
}

/// One folder's sorting configuration, as authored by the user in `folders.toml`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct PurposeEntry {
    /// The folder, relative to the vault root, with `/` separators.
    pub path: String,
    /// What belongs in the folder. Empty when the entry only configures flags.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
    /// Skip this folder and its subtree as a sort destination.
    #[serde(default, skip_serializing_if = "is_false")]
    pub exclude: bool,
    /// Mark this folder as an inbox: notes inside are sorted out, never into it.
    #[serde(default, skip_serializing_if = "is_false")]
    pub inbox: bool,
}

impl PurposeEntry {
    /// Whether this entry carries no text and no flags, so it can be pruned from the store.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.text.trim().is_empty() && !self.exclude && !self.inbox
    }
}

/// The parsed folder rules store of one vault.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Purposes {
    entries: BTreeMap<String, PurposeEntry>,
}

#[derive(Default, Deserialize, Serialize)]
struct PurposesFile {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    purpose: Vec<PurposeEntry>,
}

impl Purposes {
    /// Load the folder rules of the vault rooted at `vault_root`,
    /// from `<root>/.datalith/[<channel>/]folders.toml`.
    /// A missing file is an empty store.
    ///
    /// # Errors
    ///
    /// Returns an error when the store exists but cannot be read or parsed.
    pub fn load(vault_root: &Path) -> Result<Self> {
        let path = Self::file(vault_root);
        if !datalith_vault::source::is_file(&path) {
            return Ok(Self::default());
        }
        let content = datalith_vault::source::read_to_string(&path)
            .with_context(|| format!("Failed to read {}", path.display()))?;
        let parsed: PurposesFile = toml::from_str(&content)
            .with_context(|| format!("Failed to parse {}", path.display()))?;
        let mut entries = BTreeMap::new();
        for mut entry in parsed.purpose {
            entry.path = datalith_vault::path::path_to_vault_relative(&entry.path, vault_root)
                .with_context(|| format!("Failed to parse {}", path.display()))?
                .unwrap_or_else(|| ".".to_string());
            entry.text = entry.text.trim().to_string();
            if !entry.is_empty() {
                entries.insert(entry.path.clone(), entry);
            }
        }
        Ok(Self { entries })
    }

    /// The full rule entry for one folder, by its vault-relative key.
    #[must_use]
    pub fn entry(&self, folder: &str) -> Option<&PurposeEntry> {
        self.entries.get(folder)
    }

    /// Configured visible folders, sorted by vault-relative path.
    pub fn entries(&self) -> impl Iterator<Item = &PurposeEntry> {
        self.entries.values().filter(|entry| {
            datalith_vault::path::visible_relative_path(Path::new(""), Path::new(&entry.path))
                .is_ok()
        })
    }

    /// The purpose text of one folder, by its vault-relative key.
    /// Returns `None` when the entry exists only for `exclude` or `inbox` flags.
    #[must_use]
    pub fn text(&self, folder: &str) -> Option<&str> {
        self.entries
            .get(folder)
            .map(|entry| entry.text.as_str())
            .filter(|text| !text.is_empty())
    }

    /// Whether `folder` (or any of its ancestor folders) is excluded from sort destinations.
    #[must_use]
    pub fn is_excluded(&self, folder: &str) -> bool {
        if self.entries.get(folder).is_some_and(|entry| entry.exclude) {
            return true;
        }
        let mut current = folder;
        while let Some((parent, _)) = current.rsplit_once('/') {
            if self.entries.get(parent).is_some_and(|entry| entry.exclude) {
                return true;
            }
            current = parent;
        }
        false
    }

    /// Whether `folder` is marked as an inbox (source-only) folder.
    #[must_use]
    pub fn is_inbox(&self, folder: &str) -> bool {
        self.entries.get(folder).is_some_and(|entry| entry.inbox)
    }

    /// Vault-relative paths of all folders marked as inbox folders.
    #[must_use]
    pub fn inbox_folders(&self) -> Vec<&str> {
        self.entries()
            .filter(|entry| entry.inbox)
            .map(|entry| entry.path.as_str())
            .collect()
    }

    /// Vault-relative paths of all folders marked as excluded.
    #[must_use]
    pub fn excluded_folders(&self) -> Vec<&str> {
        self.entries()
            .filter(|entry| entry.exclude)
            .map(|entry| entry.path.as_str())
            .collect()
    }

    /// Write the purpose text of one folder, preserving its `exclude` and `inbox` flags.
    /// Blank text clears the purpose text and prunes the entry when no flags remain.
    ///
    /// # Errors
    ///
    /// Returns an error when the store exists but cannot be parsed, or cannot be written.
    pub fn set(vault_root: &Path, folder: &str, text: &str) -> Result<()> {
        let mut purposes = Self::load(vault_root)?;
        let existing = purposes.entries.get(folder).cloned().unwrap_or_default();
        purposes.upsert(folder, text, existing.exclude, existing.inbox);
        purposes.save(vault_root)
    }

    /// Remove the purpose text of one folder, preserving any `exclude` or `inbox` flags.
    ///
    /// # Errors
    ///
    /// Returns an error when the store exists but cannot be parsed, or cannot be written.
    pub fn remove(vault_root: &Path, folder: &str) -> Result<()> {
        Self::set(vault_root, folder, "")
    }

    /// Set the full rule (`text`, `exclude`, `inbox`) for one folder atomically.
    ///
    /// # Errors
    ///
    /// Returns an error when the store exists but cannot be parsed, or cannot be written.
    pub fn set_entry(
        vault_root: &Path,
        folder: &str,
        text: &str,
        exclude: bool,
        inbox: bool,
    ) -> Result<()> {
        let mut purposes = Self::load(vault_root)?;
        purposes.upsert(folder, text, exclude, inbox);
        purposes.save(vault_root)
    }

    /// Delete the entire entry (text and flags) for one folder.
    ///
    /// # Errors
    ///
    /// Returns an error when the store exists but cannot be parsed, or cannot be written.
    pub fn remove_entry(vault_root: &Path, folder: &str) -> Result<()> {
        let mut purposes = Self::load(vault_root)?;
        purposes.entries.remove(folder);
        purposes.save(vault_root)
    }

    /// Set or clear the `exclude` flag for one folder, preserving its text and `inbox` flag.
    ///
    /// # Errors
    ///
    /// Returns an error when the store exists but cannot be parsed, or cannot be written.
    pub fn set_excluded(vault_root: &Path, folder: &str, exclude: bool) -> Result<()> {
        let mut purposes = Self::load(vault_root)?;
        let existing = purposes.entries.get(folder).cloned().unwrap_or_default();
        purposes.upsert(folder, &existing.text, exclude, existing.inbox);
        purposes.save(vault_root)
    }

    /// Set or clear the `inbox` flag for one folder, preserving its text and `exclude` flag.
    ///
    /// # Errors
    ///
    /// Returns an error when the store exists but cannot be parsed, or cannot be written.
    pub fn set_inbox(vault_root: &Path, folder: &str, inbox: bool) -> Result<()> {
        let mut purposes = Self::load(vault_root)?;
        let existing = purposes.entries.get(folder).cloned().unwrap_or_default();
        purposes.upsert(folder, &existing.text, existing.exclude, inbox);
        purposes.save(vault_root)
    }

    /// Remap any folder rules under `old_folder` (the folder itself and its descendants)
    /// to `new_folder` after a folder rename or move.
    ///
    /// Returns `Ok(true)` when `folders.toml` was updated,
    /// or `Ok(false)` when the store does not exist or had no matching entries.
    ///
    /// # Errors
    ///
    /// Returns an error when `folders.toml` exists but cannot be parsed or written, or when
    /// either folder path cannot be mapped into `vault_root`.
    pub fn rename_folder(vault_root: &Path, old_folder: &Path, new_folder: &Path) -> Result<bool> {
        if !datalith_vault::source::is_file(&Self::file(vault_root)) {
            return Ok(false);
        }
        let Some(old_key) = folder_key_for_path(old_folder, vault_root)? else {
            return Ok(false);
        };
        let Some(new_key) = folder_key_for_path(new_folder, vault_root)? else {
            return Ok(false);
        };
        if old_key == new_key {
            return Ok(false);
        }

        let mut purposes = Self::load(vault_root)?;
        let old_prefix = format!("{old_key}/");
        let matching: Vec<(String, String)> = purposes
            .entries
            .keys()
            .filter_map(|key| {
                if key == &old_key {
                    Some((key.clone(), new_key.clone()))
                } else {
                    key.strip_prefix(&old_prefix)
                        .map(|suffix| (key.clone(), format!("{new_key}/{suffix}")))
                }
            })
            .collect();
        if matching.is_empty() {
            return Ok(false);
        }

        let mut remapped = Vec::with_capacity(matching.len());
        for (old, new) in matching {
            if let Some(mut entry) = purposes.entries.remove(&old) {
                entry.path.clone_from(&new);
                remapped.push((new, entry));
            }
        }
        for (new, entry) in remapped {
            purposes.entries.insert(new, entry);
        }
        purposes.save(vault_root)?;
        Ok(true)
    }

    /// Remove all folder rules for `folder` and its descendants from `folders.toml`,
    /// returning the removed entries so an undo can restore them.
    ///
    /// Returns an empty `Vec` without touching disk when `folders.toml` does not exist
    /// or has no matching entries.
    ///
    /// # Errors
    ///
    /// Returns an error when `folders.toml` exists
    /// but cannot be parsed or written, or when `folder` cannot be mapped into `vault_root`.
    pub fn remove_folder(vault_root: &Path, folder: &Path) -> Result<Vec<PurposeEntry>> {
        if !datalith_vault::source::is_file(&Self::file(vault_root)) {
            return Ok(Vec::new());
        }
        let Some(key) = folder_key_for_path(folder, vault_root)? else {
            return Ok(Vec::new());
        };

        let mut purposes = Self::load(vault_root)?;
        let prefix = format!("{key}/");
        let matching: Vec<String> = purposes
            .entries
            .keys()
            .filter(|candidate| *candidate == &key || candidate.starts_with(&prefix))
            .cloned()
            .collect();
        if matching.is_empty() {
            return Ok(Vec::new());
        }

        let mut removed = Vec::with_capacity(matching.len());
        for path in matching {
            if let Some(entry) = purposes.entries.remove(&path) {
                removed.push(entry);
            }
        }
        purposes.save(vault_root)?;
        Ok(removed)
    }

    /// Re-insert previously removed entries into `folders.toml`
    /// (for example after undoing a folder deletion),
    /// leaving any unrelated entries untouched.
    ///
    /// Returns `Ok(true)` when `folders.toml` was updated,
    /// or `Ok(false)` when `entries` had nothing non-empty to restore.
    ///
    /// # Errors
    ///
    /// Returns an error when `folders.toml` exists but cannot be parsed or written.
    pub fn restore_entries(vault_root: &Path, entries: &[PurposeEntry]) -> Result<bool> {
        let non_empty: Vec<&PurposeEntry> =
            entries.iter().filter(|entry| !entry.is_empty()).collect();
        if non_empty.is_empty() {
            return Ok(false);
        }
        let mut purposes = Self::load(vault_root)?;
        for entry in non_empty {
            purposes.upsert(&entry.path, &entry.text, entry.exclude, entry.inbox);
        }
        purposes.save(vault_root)?;
        Ok(true)
    }

    fn upsert(&mut self, folder: &str, text: &str, exclude: bool, inbox: bool) {
        let entry = PurposeEntry {
            path: folder.to_string(),
            text: text.trim().to_string(),
            exclude,
            inbox,
        };
        if entry.is_empty() {
            self.entries.remove(folder);
        } else {
            self.entries.insert(folder.to_string(), entry);
        }
    }

    /// Write the store to `<root>/.datalith/[<channel>/]folders.toml`, preserving the
    /// parts of the file the entries do not cover.
    fn save(&self, vault_root: &Path) -> Result<()> {
        let path = Self::file(vault_root);
        let mut document = match datalith_vault::source::read_to_string(&path) {
            Ok(content) => content
                .parse::<toml_edit::DocumentMut>()
                .with_context(|| format!("Failed to parse {}", path.display()))?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                toml_edit::DocumentMut::new()
            }
            Err(error) => {
                return Err(error).with_context(|| format!("Failed to read {}", path.display()));
            }
        };
        let table = document.as_table_mut();
        if self.entries.is_empty() {
            table.remove("purpose");
        } else {
            let rendered = toml_edit::ser::to_document(&PurposesFile {
                purpose: self.entries.values().cloned().collect(),
            })
            .with_context(|| format!("Failed to render {}", path.display()))?;
            let Some(purpose) = rendered.as_table().get("purpose").cloned() else {
                anyhow::bail!("The rendered purposes are missing");
            };
            table.insert("purpose", purpose);
        }
        datalith_vault::file_ops::write_atomic(&path, document.to_string().as_bytes())?;
        Ok(())
    }

    /// The store file of the vault rooted at `vault_root`,
    /// inside the channel's part of the state folder.
    #[must_use]
    pub fn file(vault_root: &Path) -> PathBuf {
        let state = vault_root.join(datalith_vault::DATALITH_DIR_NAME);
        Channel::current()
            .vault_directory()
            .map_or_else(|| state.clone(), |channel| state.join(channel))
            .join(PURPOSES_FILE)
    }
}

/// Relativizes a folder path for [`Purposes::rename_folder`] and [`Purposes::remove_folder`],
/// handling paths that were already moved or deleted off disk.
fn folder_key_for_path(path: &Path, vault_root: &Path) -> Result<Option<String>> {
    if let Ok(key) = datalith_vault::path::path_to_vault_relative(path, vault_root) {
        return Ok(key);
    }
    let canonical_root = datalith_vault::path::normalized_path(vault_root);
    let resolved = if path.exists() {
        datalith_vault::path::normalized_path(path)
    } else if let (Some(parent), Some(name)) = (path.parent(), path.file_name()) {
        datalith_vault::path::normalized_path(parent).join(name)
    } else {
        datalith_vault::path::normalized_path(path)
    };
    datalith_vault::path::path_to_vault_relative(resolved, canonical_root)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    fn vault(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "datalith-ai-purposes-{name}-{:032x}",
            rand::random::<u128>()
        ));
        let file = Purposes::file(&root);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        root
    }

    #[test]
    fn a_missing_store_is_an_empty_purposes_set() {
        let root = vault("missing");
        let store = Purposes::load(&root).unwrap();

        assert!(store.entries.is_empty());
        assert_eq!(store.text("projects"), None);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn hidden_inboxes_are_not_listed_but_survive_other_edits() {
        let root = vault("hidden");
        Purposes::set_inbox(&root, "notes/.inbox", true).unwrap();
        Purposes::set(&root, "notes", "Visible").unwrap();
        let store = Purposes::load(&root).unwrap();
        assert_eq!(store.inbox_folders(), Vec::<&str>::new());
        assert_eq!(store.entries().count(), 1);
        assert!(store.entries.contains_key("notes/.inbox"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn entries_are_found_by_normalized_folder_path() {
        let root = vault("lookup");
        fs::write(
            Purposes::file(&root),
            "[[purpose]]\npath = \"projects\"\ntext = \"Sharpening files\"\n\n\
             [[purpose]]\npath = \"projects\\\\deep\"\ntext = \"Deep work\"\n",
        )
        .unwrap();
        let store = Purposes::load(&root).unwrap();

        assert_eq!(store.text("projects"), Some("Sharpening files"));
        assert_eq!(store.text("projects/deep"), Some("Deep work"));
        assert_eq!(store.text("journal"), None);
        assert!(!store.entries.is_empty());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn an_escaping_entry_path_is_an_error() {
        let root = vault("escaping");
        fs::write(
            Purposes::file(&root),
            "[[purpose]]\npath = \"../outside\"\ntext = \"Nope\"\n",
        )
        .unwrap();

        assert!(Purposes::load(&root).is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_malformed_store_is_an_error() {
        let root = vault("malformed");
        fs::write(Purposes::file(&root), "purpose = (").unwrap();

        assert!(Purposes::load(&root).is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn set_writes_trims_and_round_trips() {
        let root = vault("set");

        Purposes::set(&root, "projects", "  Sharpening files  ").unwrap();
        Purposes::set(&root, "projects/deep", "Deep work").unwrap();

        let store = Purposes::load(&root).unwrap();
        assert_eq!(store.text("projects"), Some("Sharpening files"));
        assert_eq!(store.text("projects/deep"), Some("Deep work"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn set_replaces_an_existing_purpose_and_blank_text_removes_it() {
        let root = vault("replace");

        Purposes::set(&root, "projects", "first").unwrap();
        Purposes::set(&root, "projects", "second").unwrap();
        assert_eq!(
            Purposes::load(&root).unwrap().text("projects"),
            Some("second")
        );

        Purposes::set(&root, "projects", "   ").unwrap();
        assert_eq!(Purposes::load(&root).unwrap().text("projects"), None);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn exclude_and_inbox_flags_round_trip_independently_of_text() {
        let root = vault("flags");

        Purposes::set_excluded(&root, "99 - Tools", true).unwrap();
        Purposes::set_inbox(&root, "Inbox", true).unwrap();
        Purposes::set(&root, "99 - Tools", "Utility files").unwrap();

        let store = Purposes::load(&root).unwrap();
        assert!(store.is_excluded("99 - Tools"));
        assert!(store.is_excluded("99 - Tools/Templates"));
        assert_eq!(store.text("99 - Tools"), Some("Utility files"));
        assert!(store.is_inbox("Inbox"));
        assert_eq!(store.text("Inbox"), None);
        assert_eq!(store.inbox_folders(), vec!["Inbox"]);
        assert_eq!(store.excluded_folders(), vec!["99 - Tools"]);

        Purposes::remove(&root, "99 - Tools").unwrap();
        let store = Purposes::load(&root).unwrap();
        assert_eq!(store.text("99 - Tools"), None);
        assert!(store.is_excluded("99 - Tools"));

        Purposes::set_excluded(&root, "99 - Tools", false).unwrap();
        let store = Purposes::load(&root).unwrap();
        assert!(store.entry("99 - Tools").is_none());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn remove_deletes_one_entry_and_keeps_the_rest() {
        let root = vault("remove");
        Purposes::set(&root, "projects", "Sharpening files").unwrap();
        Purposes::set(&root, "journal", "Daily logs").unwrap();

        Purposes::remove(&root, "projects").unwrap();

        let store = Purposes::load(&root).unwrap();
        assert_eq!(store.text("projects"), None);
        assert_eq!(store.text("journal"), Some("Daily logs"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn saving_preserves_comments_outside_the_entries() {
        let root = vault("preserve");
        let file = Purposes::file(&root);
        fs::write(&file, "# what belongs where\n").unwrap();

        Purposes::set(&root, "projects", "Sharpening files").unwrap();

        let content = fs::read_to_string(&file).unwrap();
        assert!(content.contains("# what belongs where"));
        assert!(content.contains("Sharpening files"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn the_store_lives_in_the_channel_state_folder() {
        let path = Purposes::file(Path::new("/vault"));
        let state = Path::new("/vault").join(datalith_vault::DATALITH_DIR_NAME);
        let expected = Channel::current()
            .vault_directory()
            .map_or_else(|| state.clone(), |channel| state.join(channel))
            .join(PURPOSES_FILE);
        assert_eq!(path, expected);
    }

    #[test]
    fn rename_folder_remaps_folder_and_descendants_without_touching_siblings() {
        let root = vault("rename");
        Purposes::set_entry(&root, "Projects", "Active projects", false, false).unwrap();
        Purposes::set_entry(&root, "Projects/Sub", "Sub project", true, false).unwrap();
        Purposes::set_entry(&root, "Projects/Sub/Inbox", "", false, true).unwrap();
        Purposes::set_entry(&root, "ProjectsArchive", "Keep untouched", true, false).unwrap();

        let updated =
            Purposes::rename_folder(&root, &root.join("Projects"), &root.join("Work")).unwrap();
        assert!(updated);

        let store = Purposes::load(&root).unwrap();
        assert!(store.entry("Projects").is_none());
        assert!(store.entry("Projects/Sub").is_none());
        assert!(store.entry("Projects/Sub/Inbox").is_none());

        assert_eq!(store.text("Work"), Some("Active projects"));
        let sub = store.entry("Work/Sub").unwrap();
        assert_eq!(sub.text, "Sub project");
        assert!(sub.exclude);
        assert!(store.is_inbox("Work/Sub/Inbox"));
        assert_eq!(store.text("ProjectsArchive"), Some("Keep untouched"));
        assert!(store.is_excluded("ProjectsArchive"));

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn rename_folder_is_noop_when_store_is_missing_or_unrelated() {
        let root = std::env::temp_dir().join(format!(
            "datalith-ai-purposes-rename-noop-{:032x}",
            rand::random::<u128>()
        ));
        fs::create_dir_all(&root).unwrap();

        assert!(!Purposes::rename_folder(&root, &root.join("A"), &root.join("B")).unwrap());
        assert!(!Purposes::file(&root).exists());

        Purposes::set(&root, "Other", "Keep").unwrap();
        assert!(!Purposes::rename_folder(&root, &root.join("A"), &root.join("B")).unwrap());
        assert_eq!(Purposes::load(&root).unwrap().text("Other"), Some("Keep"));

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn remove_folder_and_restore_entries_round_trip_without_touching_siblings() {
        let root = vault("delete-restore");
        Purposes::set_entry(&root, "Projects", "Active projects", false, false).unwrap();
        Purposes::set_entry(&root, "Projects/Sub", "Sub project", true, false).unwrap();
        Purposes::set_entry(&root, "Projects/Sub/Inbox", "", false, true).unwrap();
        Purposes::set_entry(&root, "ProjectsArchive", "Keep untouched", true, false).unwrap();

        let removed = Purposes::remove_folder(&root, &root.join("Projects")).unwrap();
        assert_eq!(removed.len(), 3);

        let after_delete = Purposes::load(&root).unwrap();
        assert!(after_delete.entry("Projects").is_none());
        assert!(after_delete.entry("Projects/Sub").is_none());
        assert!(after_delete.entry("Projects/Sub/Inbox").is_none());
        assert_eq!(after_delete.text("ProjectsArchive"), Some("Keep untouched"));

        // An unrelated edit between delete and undo is preserved when restoring.
        Purposes::set(&root, "Notes", "General notes").unwrap();

        assert!(Purposes::restore_entries(&root, &removed).unwrap());
        let after_restore = Purposes::load(&root).unwrap();
        assert_eq!(after_restore.text("Projects"), Some("Active projects"));
        let sub = after_restore.entry("Projects/Sub").unwrap();
        assert_eq!(sub.text, "Sub project");
        assert!(sub.exclude);
        assert!(after_restore.is_inbox("Projects/Sub/Inbox"));
        assert_eq!(
            after_restore.text("ProjectsArchive"),
            Some("Keep untouched")
        );
        assert_eq!(after_restore.text("Notes"), Some("General notes"));

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn remove_folder_is_noop_when_store_is_missing() {
        let root = std::env::temp_dir().join(format!(
            "datalith-ai-purposes-delete-noop-{:032x}",
            rand::random::<u128>()
        ));
        fs::create_dir_all(&root).unwrap();

        assert_eq!(
            Purposes::remove_folder(&root, &root.join("Projects")).unwrap(),
            Vec::new()
        );
        assert!(!Purposes::file(&root).exists());
        assert!(!Purposes::restore_entries(&root, &[]).unwrap());
        assert!(!Purposes::file(&root).exists());

        fs::remove_dir_all(root).unwrap();
    }
}
