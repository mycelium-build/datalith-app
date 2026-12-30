//! Folder rules shared by sorting and clipping.
//! Per-folder purposes, destination exclusions, and inbox markers stored in `<vault>/.datalith/[<channel>/]folders.toml`.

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

#[derive(Default, Deserialize, Serialize)]
pub struct PurposesFile {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub purpose: Vec<PurposeEntry>,
}

/// Location of the folder rules in the current channel.
#[must_use]
pub fn file(vault_root: &Path) -> PathBuf {
    let state = vault_root.join(crate::DATALITH_DIR_NAME);
    Channel::current()
        .vault_directory()
        .map_or_else(|| state.clone(), |channel| state.join(channel))
        .join(PURPOSES_FILE)
}

/// Read the rules for a directory vault. A missing file means no rules.
///
/// # Errors
/// Returns an error when the file cannot be read or parsed.
pub fn load(vault_root: &Path) -> Result<BTreeMap<String, PurposeEntry>> {
    let path = file(vault_root);
    if !crate::source::is_file(&path) {
        return Ok(BTreeMap::new());
    }
    let content = crate::source::read_to_string(&path)
        .with_context(|| format!("Failed to read {}", path.display()))?;
    parse(&content, vault_root)
}

/// Decode and normalize the rules, retaining the last nonempty entry per folder.
///
/// # Errors
/// Returns an error for malformed TOML or a path outside the vault.
pub fn parse(content: &str, vault_root: &Path) -> Result<BTreeMap<String, PurposeEntry>> {
    let path = file(vault_root);
    let parsed: PurposesFile =
        toml::from_str(content).with_context(|| format!("Failed to parse {}", path.display()))?;
    let mut entries = BTreeMap::new();
    for mut entry in parsed.purpose {
        entry.path = crate::path::path_to_vault_relative(&entry.path, vault_root)
            .with_context(|| format!("Failed to parse {}", path.display()))?
            .unwrap_or_else(|| ".".to_string());
        entry.text = entry.text.trim().to_string();
        if !entry.is_empty() {
            entries.insert(entry.path.clone(), entry);
        }
    }
    Ok(entries)
}

/// Inbox keys in vault-relative path order, with "." denoting the root.
#[must_use]
pub fn inbox_folders(entries: &BTreeMap<String, PurposeEntry>) -> Vec<&str> {
    entries
        .values()
        .filter(|entry| entry.inbox)
        .map(|entry| entry.path.as_str())
        .collect()
}
