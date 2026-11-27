//! Configuration: the merged [`AiConfig`] and the layers feeding it.

mod global;
mod vault;

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use serde::{Deserialize, Serialize};

use crate::sorting::walk::SortSettings;

/// Which decision-API serialization the endpoint speaks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ApiKind {
    /// System One decisions API shape: `state` plus keyed questions with `criteria` maps.
    #[default]
    SystemOne,
    /// `OpenAI` decisions API shape: `input` plus a questions array with `choices`.
    OpenAi,
}

/// Per-run overrides from the command line; the highest precedence layer.
#[derive(Clone, Debug, Default)]
pub struct Overrides {
    /// Replaces the configured model for this run.
    pub model: Option<String>,
    /// Replaces the configured minimum confidence for this run.
    pub min_confidence: Option<f64>,
}

/// Everything needed to reach a decision model and honor the user's sorting
/// preferences, merged from all layers.
#[derive(Clone, Debug)]
pub struct AiConfig {
    /// The API serialization of [`Self::endpoint`].
    pub kind: ApiKind,
    /// The full URL of the decisions endpoint.
    pub endpoint: String,
    /// The provider's model id.
    pub model: String,
    /// Name of the environment variable holding the API key; unset means the
    /// request carries no `Authorization` header.
    pub api_key_env: String,
    /// The sorting behavior after the merge.
    pub settings: SortSettings,
}

/// One config file's `[sorting]` table, every field is optional.
/// Both layers parse this same shape, what differs is what each layer may apply.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GlobalSorting {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<ApiKind>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub endpoint: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub api_key_env: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_confidence: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_depth: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sample_current: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sample_child: Option<usize>,
}

#[derive(Default, Deserialize)]
struct ConfigFile {
    sorting: Option<GlobalSorting>,
}

/// Read and parse one config file's `[sorting]` table.
///
/// # Errors
///
/// Returns an error when the file exists but cannot be read or parsed.
fn read_sorting_table(path: &Path) -> Result<Option<GlobalSorting>> {
    if !path.is_file() {
        return Ok(None);
    }
    let content = std::fs::read_to_string(path)
        .with_context(|| format!("Failed to read {}", path.display()))?;
    let parsed: ConfigFile =
        toml::from_str(&content).with_context(|| format!("Failed to parse {}", path.display()))?;
    Ok(parsed.sorting)
}

impl AiConfig {
    /// Where the global config lives, or `None` outside a desktop profile.
    #[must_use]
    pub fn global_file() -> Option<PathBuf> {
        global::file()
    }

    /// The per-vault overrides file of the vault rooted at `vault_root`.
    #[must_use]
    pub fn vault_file(vault_root: &Path) -> PathBuf {
        vault::file(vault_root)
    }

    /// Load the configuration:
    /// defaults, then the global file, then the vault's behavioral overrides, then the command line.
    ///
    /// A missing file at any layer is fine, defaults apply.
    /// A present file that cannot be parsed is an error.
    ///
    /// # Errors
    ///
    /// Returns an error when an existing config file cannot be read or parsed, or the vault file names provider fields.
    pub fn load(vault_root: Option<&Path>, overrides: &Overrides) -> Result<Self> {
        Self::load_with_global(global::file().as_deref(), vault_root, overrides)
    }

    /// [`Self::load`] with an explicit global file,
    /// so tests and embedders never touch the real user settings.
    ///
    /// # Errors
    ///
    /// Returns an error when an existing config file cannot be read or parsed, or the vault file names provider fields.
    pub fn load_with_global(
        global: Option<&Path>,
        vault_root: Option<&Path>,
        overrides: &Overrides,
    ) -> Result<Self> {
        let mut config = Self::default();
        if let Some(global) = global {
            global::merge(&mut config, global)?;
        }
        if let Some(vault_root) = vault_root {
            vault::merge(&mut config, &vault::file(vault_root))?;
        }
        if let Some(model) = &overrides.model {
            config.model.clone_from(model);
        }
        if let Some(min_confidence) = overrides.min_confidence {
            config.settings.min_confidence = min_confidence;
        }
        Ok(config)
    }

    /// The API key, read from the environment variable named by [`Self::api_key_env`],
    /// absent or empty means none.
    #[must_use]
    pub fn api_key(&self) -> Option<String> {
        std::env::var(&self.api_key_env)
            .ok()
            .filter(|key| !key.is_empty())
    }

    /// Check that the config names a reachable endpoint and model.
    ///
    /// # Errors
    ///
    /// Returns an error when the endpoint or model is empty.
    pub fn ensure_provider(&self) -> Result<()> {
        if self.endpoint.is_empty() {
            let global = global::file().map_or_else(
                || global::GLOBAL_FILE.to_string(),
                |path| path.display().to_string(),
            );
            bail!("No decision model configured. Add kind, endpoint and model to {global}");
        }
        if self.model.is_empty() {
            bail!("No model configured. Add model to the [sorting] table of the config");
        }
        Ok(())
    }
}

impl Default for AiConfig {
    fn default() -> Self {
        Self {
            kind: ApiKind::default(),
            endpoint: String::new(),
            model: String::new(),
            api_key_env: "DATALITH_AI_API_KEY".to_string(),
            settings: SortSettings::default(),
        }
    }
}

/// The wrapper that nests a [`GlobalSorting`] under the `[sorting]` key.
#[derive(Serialize)]
struct SortingFile<'a> {
    sorting: &'a GlobalSorting,
}

impl GlobalSorting {
    /// Read the global config file. A missing file is an empty table.
    ///
    /// # Errors
    ///
    /// Returns an error when the file exists but cannot be read or parsed,
    /// or no config directory exists on this platform.
    pub fn load() -> Result<Self> {
        let path = global::file().context("No config directory on this platform")?;
        Self::load_from(&path)
    }

    /// Write the global config file, creating it when absent.
    ///
    /// # Errors
    ///
    /// Returns an error when the file exists but cannot be parsed,
    /// or cannot be written, or no config directory exists on this platform.
    pub fn save(&self) -> Result<()> {
        let path = global::file().context("No config directory on this platform")?;
        self.save_to(&path)
    }

    /// [`Self::load`] with an explicit file, for tests and embedders.
    ///
    /// # Errors
    ///
    /// Returns an error when the file exists but cannot be read or parsed.
    pub fn load_from(path: &Path) -> Result<Self> {
        Ok(read_sorting_table(path)?.unwrap_or_default())
    }

    /// [`Self::save`] with an explicit file, for tests and embedders.
    ///
    /// # Errors
    ///
    /// Returns an error when the file exists but cannot be parsed, or cannot be written.
    pub fn save_to(&self, path: &Path) -> Result<()> {
        let rendered = toml_edit::ser::to_document(&SortingFile { sorting: self })
            .with_context(|| format!("Failed to render {}", path.display()))?;
        let Some(sorting) = rendered.as_table().get("sorting").cloned() else {
            bail!("The rendered [sorting] table is missing");
        };
        let mut document = match fs::read_to_string(path) {
            Ok(content) => content
                .parse::<toml_edit::DocumentMut>()
                .with_context(|| format!("Failed to parse {}", path.display()))?,
            Err(_) => toml_edit::DocumentMut::new(),
        };
        document.as_table_mut().insert("sorting", sorting);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .with_context(|| format!("Failed to create {}", parent.display()))?;
        }
        fs::write(path, document.to_string())
            .with_context(|| format!("Failed to write {}", path.display()))?;
        Ok(())
    }
}

/// A fresh temporary directory for a test config layout.
#[cfg(test)]
fn temp_config_dir(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "datalith-ai-config-{name}-{:032x}",
        rand::random::<u128>()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    /// A config file written under a fresh temporary directory,
    /// the vault variant places the file in the vault's state directory.
    fn config_file(name: &str, content: &str, inside_vault: bool) -> PathBuf {
        let dir = temp_config_dir(name);
        let state = dir.join(datalith_vault::DATALITH_DIR_NAME);
        fs::create_dir_all(if inside_vault { &state } else { &dir }).unwrap();
        if inside_vault {
            fs::write(state.join(vault::VAULT_FILE), content).unwrap();
        } else {
            fs::write(dir.join(global::GLOBAL_FILE), content).unwrap();
        }
        dir
    }

    #[test]
    fn without_files_the_defaults_apply() {
        let global = config_file("no-file", "", false);
        let vault_root = config_file("no-vault-file", "", true);

        let config = AiConfig::load_with_global(
            Some(&global.join(global::GLOBAL_FILE)),
            Some(&vault_root),
            &Overrides::default(),
        )
        .unwrap();

        assert_eq!(config.kind, ApiKind::SystemOne);
        assert_eq!(config.endpoint, "");
        assert_eq!(config.settings.min_confidence, 0.6);
        assert_eq!(config.settings.max_depth, 6);
        assert_eq!(config.settings.sample_current, 5);
        assert_eq!(config.settings.sample_child, 3);
        let _ = fs::remove_dir_all(global);
        let _ = fs::remove_dir_all(vault_root);
    }

    #[test]
    fn the_global_file_sets_the_provider_and_the_behavior() {
        let global = config_file(
            "global",
            "[sorting]\nkind = \"openai\"\nendpoint = \"http://localhost/v1/decisions\"\n\
             model = \"m\"\nmax_depth = 3\nmin_confidence = 0.5\n",
            false,
        );

        let config = AiConfig::load_with_global(
            Some(&global.join(global::GLOBAL_FILE)),
            None,
            &Overrides::default(),
        )
        .unwrap();

        assert_eq!(config.kind, ApiKind::OpenAi);
        assert_eq!(config.endpoint, "http://localhost/v1/decisions");
        assert_eq!(config.model, "m");
        assert_eq!(config.settings.max_depth, 3);
        assert_eq!(config.settings.min_confidence, 0.5);
        fs::remove_dir_all(global).unwrap();
    }

    #[test]
    fn the_vault_file_overrides_behavior_but_never_the_provider() {
        let global = config_file(
            "vault-global",
            "[sorting]\nendpoint = \"http://localhost/v1/decisions\"\nmodel = \"m\"\nmax_depth = 3\n",
            false,
        );
        let vault_root = config_file(
            "vault",
            "[sorting]\nmax_depth = 2\nsample_child = 1\n",
            true,
        );

        let config = AiConfig::load_with_global(
            Some(&global.join(global::GLOBAL_FILE)),
            Some(&vault_root),
            &Overrides::default(),
        )
        .unwrap();
        assert_eq!(config.settings.max_depth, 2);
        assert_eq!(config.settings.sample_child, 1);
        assert_eq!(config.endpoint, "http://localhost/v1/decisions");

        fs::write(
            AiConfig::vault_file(&vault_root),
            "[sorting]\nmodel = \"other\"\nmax_depth = 1\n",
        )
        .unwrap();
        let rejected = AiConfig::load_with_global(
            Some(&global.join(global::GLOBAL_FILE)),
            Some(&vault_root),
            &Overrides::default(),
        );
        assert!(rejected.is_err());
        fs::remove_dir_all(global).unwrap();
        fs::remove_dir_all(vault_root).unwrap();
    }

    #[test]
    fn the_command_line_wins_over_both_files() {
        let global = config_file(
            "cli-global",
            "[sorting]\nmodel = \"m\"\nmin_confidence = 0.5\n",
            false,
        );
        let vault_root = config_file("cli-vault", "[sorting]\nmax_depth = 2\n", true);

        let config = AiConfig::load_with_global(
            Some(&global.join(global::GLOBAL_FILE)),
            Some(&vault_root),
            &Overrides {
                model: Some("cli-model".to_string()),
                min_confidence: Some(0.4),
            },
        )
        .unwrap();

        assert_eq!(config.model, "cli-model");
        assert_eq!(config.settings.min_confidence, 0.4);
        assert_eq!(config.settings.max_depth, 2);
        fs::remove_dir_all(global).unwrap();
        fs::remove_dir_all(vault_root).unwrap();
    }

    #[test]
    fn an_unparseable_file_is_an_error() {
        let global = config_file("malformed", "[sorting\n", false);

        let error = AiConfig::load_with_global(
            Some(&global.join(global::GLOBAL_FILE)),
            None,
            &Overrides::default(),
        );

        assert!(error.is_err());
        fs::remove_dir_all(global).unwrap();
    }

    #[test]
    fn a_missing_endpoint_fails_the_provider_check() {
        let config = AiConfig::default();

        assert!(config.ensure_provider().is_err());
    }

    #[test]
    fn an_unset_environment_variable_means_no_api_key() {
        let config = AiConfig {
            api_key_env: "DATALITH_AI_TEST_KEY_UNSET_FOR_SURE".to_string(),
            ..AiConfig::default()
        };

        assert_eq!(config.api_key(), None);
    }

    #[test]
    fn the_global_table_round_trips_through_save_and_load() {
        let dir = temp_config_dir("round-trip");
        let path = dir.join(global::GLOBAL_FILE);

        let saved = GlobalSorting {
            kind: Some(ApiKind::OpenAi),
            endpoint: Some("http://localhost/v1/decisions".to_string()),
            model: Some("m".to_string()),
            api_key_env: None,
            min_confidence: Some(0.5),
            max_depth: Some(3),
            sample_current: None,
            sample_child: None,
        };
        saved.save_to(&path).unwrap();
        assert_eq!(GlobalSorting::load_from(&path).unwrap(), saved);

        // A cleared field leaves the file, it does not write an empty value.
        let cleared = GlobalSorting {
            kind: None,
            endpoint: None,
            model: None,
            ..saved
        };
        cleared.save_to(&path).unwrap();
        assert_eq!(GlobalSorting::load_from(&path).unwrap(), cleared);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn saving_preserves_the_rest_of_the_file() {
        let dir = temp_config_dir("preserve");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join(global::GLOBAL_FILE);
        fs::write(
            &path,
            "# provider setup\n[other]\nvalue = 1\n\n[sorting]\nmodel = \"old\"\n",
        )
        .unwrap();

        GlobalSorting {
            model: Some("new".to_string()),
            ..GlobalSorting::default()
        }
        .save_to(&path)
        .unwrap();

        let content = fs::read_to_string(&path).unwrap();
        assert!(content.contains("# provider setup"));
        assert!(content.contains("value = 1"));
        assert!(content.contains("model = \"new\""));
        assert!(!content.contains("old"));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_missing_file_loads_as_an_empty_table_and_save_creates_it() {
        let dir = temp_config_dir("missing");
        let path = dir.join("nested").join(global::GLOBAL_FILE);

        assert_eq!(
            GlobalSorting::load_from(&path).unwrap(),
            GlobalSorting::default()
        );

        GlobalSorting {
            endpoint: Some("http://localhost/v1/systemone".to_string()),
            ..GlobalSorting::default()
        }
        .save_to(&path)
        .unwrap();
        assert!(path.is_file());
        let _ = fs::remove_dir_all(dir);
    }
}
