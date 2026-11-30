//! Folder purposes:
//! one-line descriptions of what belongs in each folder, written by the user and read by the sorter.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

/// File name of the purposes store inside the vault's state folder.
pub const PURPOSES_FILE: &str = "folders.toml";

/// One folder's purpose, as authored by the user in the store.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct PurposeEntry {
    /// The folder, relative to the vault root, with `/` separators.
    pub path: String,
    /// What belongs in the folder.
    pub text: String,
}

/// The parsed purposes store of one vault.
#[derive(Clone, Debug, Default)]
pub struct Purposes {
    entries: BTreeMap<String, PurposeEntry>,
}

#[derive(Default, Deserialize, Serialize)]
struct PurposesFile {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    purpose: Vec<PurposeEntry>,
}

impl Purposes {
    /// Load the purposes of the vault rooted at `vault_root`,
    /// from `<root>/.datalith/folders.toml`.
    /// A missing file is an empty store.
    ///
    /// # Errors
    ///
    /// Returns an error when the store exists but cannot be read or parsed.
    pub fn load(vault_root: &Path) -> Result<Self> {
        let path = vault_root
            .join(datalith_vault::DATALITH_DIR_NAME)
            .join(PURPOSES_FILE);
        if !path.is_file() {
            return Ok(Self::default());
        }
        let content = fs::read_to_string(&path)
            .with_context(|| format!("Failed to read {}", path.display()))?;
        let parsed: PurposesFile = toml::from_str(&content)
            .with_context(|| format!("Failed to parse {}", path.display()))?;
        let mut entries = BTreeMap::new();
        for mut entry in parsed.purpose {
            entry.path = datalith_vault::path::path_to_vault_relative(&entry.path, vault_root)
                .with_context(|| format!("Failed to parse {}", path.display()))?
                .unwrap_or_else(|| ".".to_string());
            entries.insert(entry.path.clone(), entry);
        }
        Ok(Self { entries })
    }

    /// The purpose of one folder, by its vault-relative key.
    #[must_use]
    pub fn text(&self, folder: &str) -> Option<&str> {
        self.entries.get(folder).map(|entry| entry.text.as_str())
    }

    /// Whether the vault declares any purposes at all.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Write the purpose of one folder, by its vault-relative key.
    /// Blank text removes the entry instead of storing an empty purpose.
    ///
    /// # Errors
    ///
    /// Returns an error when the store exists but cannot be parsed,
    /// or cannot be written.
    pub fn set(vault_root: &Path, folder: &str, text: &str) -> Result<()> {
        let mut purposes = Self::load(vault_root)?;
        let key = folder.to_string();
        let text = text.trim();
        if text.is_empty() {
            purposes.entries.remove(&key);
        } else {
            purposes.entries.insert(
                key.clone(),
                PurposeEntry {
                    path: key,
                    text: text.to_string(),
                },
            );
        }
        purposes.save(vault_root)
    }

    /// Remove the purpose of one folder, by its vault-relative key.
    ///
    /// # Errors
    ///
    /// Returns an error when the store exists but cannot be parsed,
    /// or cannot be written.
    pub fn remove(vault_root: &Path, folder: &str) -> Result<()> {
        let mut purposes = Self::load(vault_root)?;
        purposes.entries.remove(folder);
        purposes.save(vault_root)
    }

    /// Write the store to `<root>/.datalith/folders.toml`, preserving the
    /// parts of the file the entries do not cover.
    ///
    /// # Errors
    ///
    /// Returns an error when the file cannot be written.
    fn save(&self, vault_root: &Path) -> Result<()> {
        let path = Self::store_path(vault_root);
        let mut document = match fs::read_to_string(&path) {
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

    /// The store file of the vault rooted at `vault_root`.
    fn store_path(vault_root: &Path) -> std::path::PathBuf {
        vault_root
            .join(datalith_vault::DATALITH_DIR_NAME)
            .join(PURPOSES_FILE)
    }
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
        fs::create_dir_all(root.join(DATALITH_DIR)).unwrap();
        root
    }

    const DATALITH_DIR: &str = datalith_vault::DATALITH_DIR_NAME;

    #[test]
    fn a_missing_store_is_an_empty_purposes_set() {
        let root = vault("missing");
        let store = Purposes::load(&root).unwrap();

        assert!(store.is_empty());
        assert_eq!(store.text("projects"), None);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn entries_are_found_by_normalized_folder_path() {
        let root = vault("lookup");
        fs::write(
            root.join(DATALITH_DIR).join(PURPOSES_FILE),
            "[[purpose]]\npath = \"projects\"\ntext = \"Sharpening files\"\n\n\
             [[purpose]]\npath = \"projects\\\\deep\"\ntext = \"Deep work\"\n",
        )
        .unwrap();
        let store = Purposes::load(&root).unwrap();

        assert_eq!(store.text("projects"), Some("Sharpening files"));
        assert_eq!(store.text("projects/deep"), Some("Deep work"));
        assert_eq!(store.text("journal"), None);
        assert!(!store.is_empty());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn an_escaping_entry_path_is_an_error() {
        let root = vault("escaping");
        fs::write(
            root.join(DATALITH_DIR).join(PURPOSES_FILE),
            "[[purpose]]\npath = \"../outside\"\ntext = \"Nope\"\n",
        )
        .unwrap();

        assert!(Purposes::load(&root).is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_malformed_store_is_an_error() {
        let root = vault("malformed");
        fs::write(root.join(DATALITH_DIR).join(PURPOSES_FILE), "purpose = (").unwrap();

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
        let file = root.join(DATALITH_DIR).join(PURPOSES_FILE);
        fs::write(&file, "# what belongs where\n").unwrap();

        Purposes::set(&root, "projects", "Sharpening files").unwrap();

        let content = fs::read_to_string(&file).unwrap();
        assert!(content.contains("# what belongs where"));
        assert!(content.contains("Sharpening files"));
        fs::remove_dir_all(root).unwrap();
    }
}
