//! The per-vault search overrides file, inside the vault's state folder.
//!
//! Vaults travel between machines so this layer may only repoint the search model and override behavior.
//! A provider or model definition here is an error, not an override: the registry is machine-local.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use datalith_core::channel::Channel;

use super::{AutoUpdateMode, SearchTable};

/// File name of the per-vault search overrides inside the vault's state folder.
pub(super) const VAULT_SEARCH_FILE: &str = "search.toml";

/// The search overrides file of the vault rooted at `vault_root`,
/// in the channel's part of the state folder, like the app's other vault state.
pub(super) fn file(vault_root: &Path) -> PathBuf {
    let state = vault_root.join(datalith_vault::DATALITH_DIR_NAME);
    Channel::current()
        .vault_directory()
        .map_or_else(|| state.clone(), |channel| state.join(channel))
        .join(VAULT_SEARCH_FILE)
}

/// Vault-level search overrides stored in `<vault>/.datalith/[<channel>/]search.toml`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct VaultSearchConfig {
    /// Overrides the embedding model alias for this vault.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Overrides the maximum result limit for this vault.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<usize>,
    /// Overrides the hybrid search weight (`0.0` = text, `1.0` = semantic) for this vault.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hybrid_weight: Option<f64>,
    /// Overrides the vector DB auto-update mode for this vault.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auto_update: Option<AutoUpdateMode>,
    /// Overrides the debounced auto-update delay in seconds for this vault.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub debounce_secs: Option<u64>,
}

/// The vault search file's whole content.
/// Unknown tables, providers and models are rejected, so a vault cannot carry registry definitions.
#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct VaultSearchFile {
    #[serde(default)]
    search: VaultSearchConfig,
}

impl VaultSearchConfig {
    /// The per-vault search file path for `vault_root`.
    #[must_use]
    pub fn file(vault_root: &Path) -> PathBuf {
        file(vault_root)
    }

    /// Load the vault's search overrides from `search.toml` (missing file returns defaults).
    ///
    /// # Errors
    ///
    /// Returns an error when the file exists but cannot be read or parsed,
    /// or defines anything beyond the `[search]` table.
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
        let parsed: VaultSearchFile = toml::from_str(&content)
            .with_context(|| format!("Failed to parse {}", path.display()))?;
        Ok(parsed.search)
    }

    /// Save the vault's search overrides back to `search.toml`, preserving surrounding comments.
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

        let rendered = toml_edit::ser::to_document(&VaultSearchFile {
            search: self.clone(),
        })
        .with_context(|| format!("Failed to render {}", path.display()))?;

        if let Some(item) = rendered.as_table().get("search").cloned() {
            document.as_table_mut().insert("search", item);
        }

        datalith_vault::file_ops::write_atomic(path, document.to_string().as_bytes())?;
        Ok(())
    }
}

/// Merge the vault's search overrides into the feature's table. A missing file changes nothing.
///
/// # Errors
///
/// Returns an error when the file exists but cannot be read or parsed,
/// or defines anything beyond the `[search]` table.
pub(super) fn merge(search: &mut SearchTable, path: &Path) -> Result<()> {
    let vault = VaultSearchConfig::load_from(path)?;
    if let Some(model) = vault.model {
        search.model = Some(model);
    }
    if let Some(limit) = vault.limit {
        search.limit = Some(limit);
    }
    if let Some(hybrid_weight) = vault.hybrid_weight {
        search.hybrid_weight = Some(hybrid_weight);
    }
    if let Some(auto_update) = vault.auto_update {
        search.auto_update = Some(auto_update);
    }
    if let Some(debounce_secs) = vault.debounce_secs {
        search.debounce_secs = Some(debounce_secs);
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
    fn vault_search_merge_repoints_and_overrides() {
        let path = vault_file(
            "search-merge",
            "[search]\nmodel = \"bge\"\nlimit = 40\nhybrid_weight = 0.7\nauto_update = \"manual\"\ndebounce_secs = 120\n",
        );

        let mut search = SearchTable {
            model: Some("nomic".to_string()),
            ..SearchTable::default()
        };
        merge(&mut search, &path).unwrap();

        assert_eq!(search.model.as_deref(), Some("bge"));
        assert_eq!(search.limit, Some(40));
        assert_eq!(search.hybrid_weight, Some(0.7));
        assert_eq!(search.auto_update, Some(AutoUpdateMode::Manual));
        assert_eq!(search.debounce_secs, Some(120));
        let _ = fs::remove_dir_all(path.parent().unwrap().parent().unwrap());
    }

    #[test]
    fn vault_search_rejects_providers() {
        let path = vault_file(
            "search-rogue",
            "[providers.rogue]\nkind = \"openai\"\nbase_url = \"http://localhost/v1\"\n",
        );

        let mut search = SearchTable::default();
        assert!(merge(&mut search, &path).is_err());
        let _ = fs::remove_dir_all(path.parent().unwrap().parent().unwrap());
    }
}
