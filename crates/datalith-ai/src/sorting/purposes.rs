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

#[derive(Default, Deserialize)]
struct PurposesFile {
    #[serde(default)]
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
        let entries = parsed
            .purpose
            .into_iter()
            .map(|mut entry| {
                entry.path = normalize(&entry.path);
                (entry.path.clone(), entry)
            })
            .collect();
        Ok(Self { entries })
    }

    /// The purpose of one folder, given relative to the vault root.
    #[must_use]
    pub fn text(&self, folder: &str) -> Option<&str> {
        self.entries
            .get(&normalize(folder))
            .map(|entry| entry.text.as_str())
    }

    /// Whether the vault declares any purposes at all.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// Folder keys are stored and looked up with `/` separators on every platform.
fn normalize(path: &str) -> String {
    path.replace('\\', "/")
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
    fn a_malformed_store_is_an_error() {
        let root = vault("malformed");
        fs::write(root.join(DATALITH_DIR).join(PURPOSES_FILE), "purpose = (").unwrap();

        assert!(Purposes::load(&root).is_err());
        fs::remove_dir_all(root).unwrap();
    }
}
