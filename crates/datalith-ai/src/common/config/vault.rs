//! The per-vault overrides file, inside the vault's state folder.
//!
//! Vaults travel between machines so this layer may only override behavior.
//! A provider field here is an error, not an override:
//! a provider setting that silently rode along would be a setting the user cannot see in their global file.

use std::path::{Path, PathBuf};

use anyhow::{Result, bail};

use super::global::apply_behavior;
use super::{AiConfig, read_sorting_table};

/// File name of the per-vault overrides inside the vault's state folder.
pub(super) const VAULT_FILE: &str = "sorting.toml";

/// The overrides file of the vault rooted at `vault_root`.
pub(super) fn file(vault_root: &Path) -> PathBuf {
    vault_root
        .join(datalith_vault::DATALITH_DIR_NAME)
        .join(VAULT_FILE)
}

/// Merge the vault's overrides into the configuration,
/// a missing file changes nothing.
///
/// # Errors
///
/// Returns an error when the file exists but cannot be read or parsed, or it names any provider field.
pub(super) fn merge(config: &mut AiConfig, path: &Path) -> Result<()> {
    let Some(sorting) = read_sorting_table(path)? else {
        return Ok(());
    };
    if sorting.kind.is_some()
        || sorting.endpoint.is_some()
        || sorting.model.is_some()
        || sorting.api_key_env.is_some()
    {
        bail!(
            "{} may only override sorting behavior (max_depth, min_confidence, sample_current, sample_child)",
            path.display()
        );
    }
    apply_behavior(config, &sorting);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn vault_file(name: &str, content: &str) -> PathBuf {
        let root = super::super::temp_config_dir(name);
        let state = root.join(datalith_vault::DATALITH_DIR_NAME);
        fs::create_dir_all(&state).unwrap();
        let path = state.join(VAULT_FILE);
        fs::write(&path, content).unwrap();
        let _ = root;
        path
    }

    #[test]
    fn the_vault_merge_overrides_behavior() {
        let path = vault_file(
            "vault-merge",
            "[sorting]\nmax_depth = 2\nmin_confidence = 0.9\nsample_child = 1\n",
        );

        let mut config = AiConfig::default();
        merge(&mut config, &path).unwrap();

        assert_eq!(config.settings.max_depth, 2);
        assert_eq!(config.settings.min_confidence, 0.9);
        assert_eq!(config.settings.sample_child, 1);
        fs::remove_dir_all(path.parent().unwrap().parent().unwrap()).unwrap();
    }

    #[test]
    fn a_vault_file_naming_the_provider_is_rejected() {
        let path = vault_file(
            "vault-provider",
            "[sorting]\nmodel = \"other\"\nmax_depth = 1\n",
        );

        let mut config = AiConfig::default();
        let error = merge(&mut config, &path);

        assert!(error.is_err());
        assert_eq!(config.model, "");
        fs::remove_dir_all(path.parent().unwrap().parent().unwrap()).unwrap();
    }

    #[test]
    fn a_missing_vault_file_changes_nothing() {
        let root = super::super::temp_config_dir("vault-missing");
        let mut config = AiConfig::default();

        merge(&mut config, &root.join("nowhere").join(VAULT_FILE)).unwrap();

        assert_eq!(config.settings.max_depth, 6);
        assert_eq!(config.settings.min_confidence, 0.6);
    }

    #[test]
    fn the_vault_file_lives_in_the_state_folder() {
        let root = super::super::temp_config_dir("vault-path");

        let path = file(&root);

        assert!(
            path.ends_with(
                std::path::Path::new(datalith_vault::DATALITH_DIR_NAME).join(VAULT_FILE)
            )
        );
    }
}
