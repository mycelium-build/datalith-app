//! The per-vault overrides file, inside the vault's state folder.
//!
//! Vaults travel between machines so this layer may only repoint the feature's model and override behavior.
//! A provider or model definition here is an error, not an override: the registry is machine-local.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use serde::Deserialize;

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

/// The vault file's whole content.
/// Unknown tables, providers and models are rejected, so a vault cannot carry registry definitions.
#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct VaultFile {
    #[serde(default)]
    sorting: SortingTable,
}

/// Merge the vault's overrides into the feature's table,
/// a missing file changes nothing.
///
/// # Errors
///
/// Returns an error when the file exists but cannot be read or parsed,
/// or it defines anything beyond the sorting table.
pub(super) fn merge(sorting: &mut SortingTable, path: &Path) -> Result<()> {
    if !path.is_file() {
        return Ok(());
    }
    let content = std::fs::read_to_string(path)
        .with_context(|| format!("Failed to read {}", path.display()))?;
    let parsed: VaultFile =
        toml::from_str(&content).with_context(|| format!("Failed to parse {}", path.display()))?;
    let vault = parsed.sorting;
    if let Some(model) = vault.model {
        sorting.model = Some(model);
    }
    if let Some(min_confidence) = vault.min_confidence {
        sorting.min_confidence = Some(min_confidence);
    }
    if let Some(max_depth) = vault.max_depth {
        sorting.max_depth = Some(max_depth);
    }
    if let Some(sample_current) = vault.sample_current {
        sorting.sample_current = Some(sample_current);
    }
    if let Some(sample_child) = vault.sample_child {
        sorting.sample_child = Some(sample_child);
    }
    Ok(())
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
            "[sorting]\nmodel = \"other\"\nmax_depth = 2\nmin_confidence = 0.9\nsample_child = 1\n",
        );

        let mut sorting = SortingTable {
            model: Some("d1".to_string()),
            ..SortingTable::default()
        };
        merge(&mut sorting, &path).unwrap();

        assert_eq!(sorting.model.as_deref(), Some("other"));
        assert_eq!(sorting.max_depth, Some(2));
        assert_eq!(sorting.min_confidence, Some(0.9));
        assert_eq!(sorting.sample_child, Some(1));
        fs::remove_dir_all(path.parent().unwrap().parent().unwrap()).unwrap();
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

        merge(&mut sorting, &root.join("nowhere").join(VAULT_FILE)).unwrap();

        assert_eq!(sorting, SortingTable::default());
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
