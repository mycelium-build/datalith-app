//! The per-vault overrides file, inside the vault's state folder.
//!
//! Vaults travel between machines so this layer may only repoint the feature's model and override behavior.
//! A provider or model definition here is an error, not an override: the registry is machine-local.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use serde::{Deserialize, Serialize};

use datalith_core::channel::Channel;

use super::SortingTable;

/// File name of the per-vault overrides inside the vault's state folder.
pub(super) const VAULT_FILE: &str = "sorting.toml";

/// The overrides file of the vault rooted at `vault_root`,
/// in the channel's part of the state folder, like the app's other vault state.
pub(super) fn file(vault_root: &Path) -> PathBuf {
    let state = vault_root.join(datalith_vault::DATALITH_DIR_NAME);
    Channel::current()
        .vault_directory()
        .map_or_else(|| state.clone(), |channel| state.join(channel))
        .join(VAULT_FILE)
}

/// Vault-level sorting overrides stored in `<vault>/.datalith/[<channel>/]sorting.toml`.
///
/// Mirrors [`SortingTable`] plus vault-only `extra_instructions`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct VaultSortingConfig {
    /// Overrides the sorting model alias for this vault.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Overrides the maximum walk depth for this vault.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_depth: Option<usize>,
    /// Overrides split depth `n` (`0..=3`, exploring at most `2^n` paths) for this vault.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch_depth: Option<usize>,
    /// Overrides the relative margin below which a step branches for this vault.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch_margin: Option<f64>,
    /// Vault-specific guidance appended to the sorting instructions.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extra_instructions: Option<String>,
}

/// The vault file's whole content.
/// Unknown tables, providers and models are rejected, so a vault cannot carry registry definitions.
#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct VaultFile {
    #[serde(default)]
    sorting: VaultSortingConfig,
}

impl VaultSortingConfig {
    /// The per-vault sorting file path for `vault_root`.
    #[must_use]
    pub fn file(vault_root: &Path) -> PathBuf {
        file(vault_root)
    }

    /// Load the vault's sorting overrides from `sorting.toml` (missing file returns defaults).
    ///
    /// # Errors
    ///
    /// Returns an error when the file exists but cannot be read or parsed,
    /// or defines anything beyond the `[sorting]` table.
    pub fn load(vault_root: &Path) -> Result<Self> {
        Self::load_from(&file(vault_root))
    }

    /// [`Self::load`] with an explicit file path.
    ///
    /// # Errors
    ///
    /// Returns an error when the file exists but cannot be read or parsed.
    pub fn load_from(path: &Path) -> Result<Self> {
        if !datalith_vault::source::is_file(path) {
            return Ok(Self::default());
        }
        let content = datalith_vault::source::read_to_string(path)
            .with_context(|| format!("Failed to read {}", path.display()))?;
        let parsed: VaultFile = toml::from_str(&content)
            .with_context(|| format!("Failed to parse {}", path.display()))?;
        Ok(parsed.sorting)
    }

    /// Save the vault's sorting overrides back to `sorting.toml`, preserving surrounding comments.
    ///
    /// # Errors
    ///
    /// Returns an error when an existing file cannot be parsed or the file cannot be written.
    pub fn save(&self, vault_root: &Path) -> Result<()> {
        self.save_to(&file(vault_root))
    }

    /// [`Self::save`] with an explicit file path.
    ///
    /// # Errors
    ///
    /// Returns an error when an existing file cannot be parsed or the file cannot be written.
    pub fn save_to(&self, path: &Path) -> Result<()> {
        let mut normalized = self.clone();
        normalized.extra_instructions = normalized
            .extra_instructions
            .map(|text| text.trim().to_string())
            .filter(|text| !text.is_empty());

        let mut document = match datalith_vault::source::read_to_string(path) {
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

        let rendered = toml_edit::ser::to_document(&VaultFile {
            sorting: normalized,
        })
        .with_context(|| format!("Failed to render {}", path.display()))?;

        if let Some(item) = rendered.as_table().get("sorting").cloned() {
            document.as_table_mut().insert("sorting", item);
        }

        datalith_vault::file_ops::write_atomic(path, document.to_string().as_bytes())?;
        Ok(())
    }

    /// Set or clear the vault's `extra_instructions` in `sorting.toml`.
    ///
    /// # Errors
    ///
    /// Returns an error when `sorting.toml` cannot be read, parsed, or written.
    pub fn set_extra_instructions(vault_root: &Path, text: &str) -> Result<()> {
        let mut config = Self::load(vault_root)?;
        let trimmed = text.trim();
        config.extra_instructions = (!trimmed.is_empty()).then(|| trimmed.to_string());
        config.save(vault_root)
    }
}

/// Merge the vault's overrides into the feature's table, returning any vault-only
/// `extra_instructions`. A missing file changes nothing.
///
/// # Errors
///
/// Returns an error when the file exists but cannot be read or parsed,
/// or it defines anything beyond the sorting table.
pub(super) fn merge(sorting: &mut SortingTable, path: &Path) -> Result<Option<String>> {
    let vault = VaultSortingConfig::load_from(path)?;
    if let Some(model) = vault.model {
        sorting.model = Some(model);
    }
    if let Some(max_depth) = vault.max_depth {
        sorting.max_depth = Some(max_depth);
    }
    if let Some(branch_depth) = vault.branch_depth {
        sorting.branch_depth = Some(branch_depth);
    }
    if let Some(branch_margin) = vault.branch_margin {
        sorting.branch_margin = Some(branch_margin);
    }
    Ok(vault
        .extra_instructions
        .map(|text| text.trim().to_string())
        .filter(|text| !text.is_empty()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::config::temp_config_dir;
    use std::fs;

    fn vault_file(name: &str, content: &str) -> PathBuf {
        let path = file(&temp_config_dir(name));
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, content).unwrap();
        path
    }

    #[test]
    fn the_vault_merge_repoints_and_overrides() {
        let path = vault_file(
            "vault-merge",
            "[sorting]\nmodel = \"other\"\nmax_depth = 2\nbranch_depth = 2\nbranch_margin = 0.15\nextra_instructions = \"Prefer active projects\"\n",
        );

        let mut sorting = SortingTable {
            model: Some("d1".to_string()),
            ..SortingTable::default()
        };
        let extra = merge(&mut sorting, &path).unwrap();

        assert_eq!(sorting.model.as_deref(), Some("other"));
        assert_eq!(sorting.max_depth, Some(2));
        assert_eq!(sorting.branch_depth, Some(2));
        assert_eq!(sorting.branch_margin, Some(0.15));
        assert_eq!(extra.as_deref(), Some("Prefer active projects"));
        fs::remove_dir_all(path.parent().unwrap().parent().unwrap()).unwrap();
    }

    #[test]
    fn extra_instructions_round_trips_through_save_and_load() {
        let root = temp_config_dir("vault-extra");
        VaultSortingConfig::set_extra_instructions(&root, "  Prefer active projects  ").unwrap();
        let loaded = VaultSortingConfig::load(&root).unwrap();
        assert_eq!(
            loaded.extra_instructions.as_deref(),
            Some("Prefer active projects")
        );

        VaultSortingConfig::set_extra_instructions(&root, "   ").unwrap();
        let cleared = VaultSortingConfig::load(&root).unwrap();
        assert_eq!(cleared.extra_instructions, None);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn a_vault_file_defining_providers_is_rejected() {
        let path = vault_file(
            "vault-provider",
            "[providers.rogue]\nkind = \"openai\"\nbase_url = \"http://localhost/v1\"\n",
        );

        let mut sorting = SortingTable::default();
        let error = merge(&mut sorting, &path);

        assert!(error.is_err());
        fs::remove_dir_all(path.parent().unwrap().parent().unwrap()).unwrap();
    }

    #[test]
    fn a_missing_vault_file_changes_nothing() {
        let root = temp_config_dir("vault-missing");
        let mut sorting = SortingTable::default();

        let extra = merge(&mut sorting, &root.join("nowhere").join(VAULT_FILE)).unwrap();

        assert_eq!(sorting, SortingTable::default());
        assert_eq!(extra, None);
    }

    #[test]
    fn the_vault_file_lives_in_the_channel_state_folder() {
        let root = temp_config_dir("vault-path");
        let state = root.join(datalith_vault::DATALITH_DIR_NAME);

        let path = file(&root);

        let expected = Channel::current().vault_directory().map_or_else(
            || state.join(VAULT_FILE),
            |channel| state.join(channel).join(VAULT_FILE),
        );
        assert_eq!(path, expected);
    }
}
