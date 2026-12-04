//! Configuration: the provider and model registry, the feature tables,
//! and the merged [`AiConfig`] a feature runs on.

mod global;
pub mod keys;
mod registry;
mod vault;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use serde::{Deserialize, Serialize};

use crate::sorting::walk::{
    DEFAULT_MAX_DEPTH, DEFAULT_MIN_CONFIDENCE, DEFAULT_SAMPLE_CHILD, DEFAULT_SAMPLE_CURRENT,
    SortSettings,
};

/// Which decision-API serialization a provider speaks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ApiKind {
    /// System One decisions API shape: `state` plus keyed questions with `criteria` maps.
    #[default]
    SystemOne,
    /// `OpenAI` decisions API shape: `input` plus a questions array with `choices`.
    OpenAi,
}

/// What a model can do for a feature.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Capability {
    /// Answer a choice among options.
    Decision,
    /// Turn text into vectors, for semantic search.
    Embedding,
    /// Read and write text, for agents and chat.
    Llm,
}

impl Capability {
    /// Whether a provider of `kind` serves this capability.
    #[must_use]
    pub const fn served_by(self, kind: ApiKind) -> bool {
        match (self, kind) {
            (Self::Decision, _) | (Self::Embedding | Self::Llm, ApiKind::OpenAi) => true,
            (Self::Embedding | Self::Llm, ApiKind::SystemOne) => false,
        }
    }
}

/// One AI service: an API shape, a base URL, and its own key in the keychain.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Provider {
    /// The API serialization the service speaks.
    pub kind: ApiKind,
    pub base_url: String,
}

/// One named model of one provider, with a single capability.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Model {
    /// The provider entry this model runs on.
    pub provider: String,
    /// The id the service knows the model by.
    pub model_id: String,
    /// What the model can do for a feature.
    #[serde(rename = "type")]
    pub capability: Capability,
}

/// One AI feature's table, the same shape in the global and the vault file.
/// The vault may repoint the model and override behavior.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct SortingTable {
    /// The alias of the model the feature uses.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_confidence: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_depth: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sample_current: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sample_child: Option<usize>,
}

/// The whole global config file: the registry plus the feature defaults.
/// This is the editor surface of the settings UI.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GlobalConfig {
    /// The providers, keyed by name.
    pub providers: BTreeMap<String, Provider>,
    /// The models, keyed by alias.
    pub models: BTreeMap<String, Model>,
    /// The sorting feature's defaults.
    pub sorting: SortingTable,
}

/// Per-run overrides, the highest precedence layer.
#[derive(Clone, Debug, Default)]
pub struct Overrides {
    /// Replaces the chosen model alias for this run.
    pub model: Option<String>,
    /// Replaces the configured minimum confidence for this run.
    pub min_confidence: Option<f64>,
    /// Replaces the configured maximum depth for this run.
    pub max_depth: Option<usize>,
}

/// A feature's provider and model, resolved and validated, with the merged behavior settings.
/// What the client and the walk run on.
#[derive(Clone, Debug)]
pub struct AiConfig {
    /// The provider entry's name, the keychain account of its key.
    pub provider_name: String,
    /// The provider the resolved model runs on.
    pub provider: Provider,
    /// The chosen model's alias.
    pub model_alias: String,
    /// The id the service knows the model by.
    pub model_id: String,
    /// The sorting behavior after the merge.
    pub settings: SortSettings,
}

/// The global file's whole content, for parsing.
#[derive(Default, Deserialize)]
struct GlobalFile {
    #[serde(default)]
    providers: BTreeMap<String, Provider>,
    #[serde(default)]
    models: BTreeMap<String, Model>,
    #[serde(default)]
    sorting: SortingTable,
}

/// The wrapper that nests a [`GlobalConfig`] back into the file shape,
/// for saving through `toml_edit` so the rest of the file survives.
#[derive(Serialize)]
struct GlobalFileOut<'a> {
    providers: &'a BTreeMap<String, Provider>,
    models: &'a BTreeMap<String, Model>,
    sorting: &'a SortingTable,
}

impl GlobalConfig {
    /// Read the global config file. A missing file is an empty registry.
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
    /// The rest of the file is kept.
    ///
    /// # Errors
    ///
    /// Returns an error when the file exists but cannot be parsed, or cannot
    /// be written, or no config directory exists on this platform.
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
        if !path.is_file() {
            return Ok(Self::default());
        }
        let content = std::fs::read_to_string(path)
            .with_context(|| format!("Failed to read {}", path.display()))?;
        let parsed: GlobalFile = toml::from_str(&content)
            .with_context(|| format!("Failed to parse {}", path.display()))?;
        Ok(Self {
            providers: parsed.providers,
            models: parsed.models,
            sorting: parsed.sorting,
        })
    }

    /// [`Self::save`] with an explicit file, for tests and embedders.
    ///
    /// # Errors
    ///
    /// Returns an error when the file exists but cannot be parsed,
    /// or cannot be written.
    pub fn save_to(&self, path: &Path) -> Result<()> {
        let rendered = toml_edit::ser::to_document(&GlobalFileOut {
            providers: &self.providers,
            models: &self.models,
            sorting: &self.sorting,
        })
        .with_context(|| format!("Failed to render {}", path.display()))?;
        let mut document = match std::fs::read_to_string(path) {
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
        for key in ["providers", "models", "sorting"] {
            if let Some(table) = rendered.as_table().get(key).cloned() {
                document.as_table_mut().insert(key, as_sections(key, table));
            }
        }
        datalith_vault::file_ops::write_atomic(path, document.to_string().as_bytes())?;
        Ok(())
    }

    /// Check the registry: every model names a defined provider its kind can serve,
    /// and every provider names a base URL.
    ///
    /// # Errors
    ///
    /// Returns an error naming the file when an entry is invalid.
    pub fn validate(&self, path: &Path) -> Result<()> {
        for (name, provider) in &self.providers {
            if provider.base_url.trim().is_empty() {
                bail!("{}: provider {name} has no base_url", path.display());
            }
        }
        for (alias, model) in &self.models {
            let Some(provider) = self.providers.get(&model.provider) else {
                bail!(
                    "{}: model {alias} names provider {}, which is not defined",
                    path.display(),
                    model.provider
                );
            };
            if !model.capability.served_by(provider.kind) {
                bail!(
                    "{}: provider {} cannot serve {} models",
                    path.display(),
                    model.provider,
                    capability_name(model.capability)
                );
            }
        }
        SortSettings::new(
            self.sorting
                .min_confidence
                .unwrap_or(DEFAULT_MIN_CONFIDENCE),
            self.sorting.max_depth.unwrap_or(DEFAULT_MAX_DEPTH),
            self.sorting
                .sample_current
                .unwrap_or(DEFAULT_SAMPLE_CURRENT),
            self.sorting.sample_child.unwrap_or(DEFAULT_SAMPLE_CHILD),
        )
        .with_context(|| format!("{}: invalid sorting settings", path.display()))?;
        Ok(())
    }
}

/// `[providers.<name>]`, `[models.<alias>]` and `[sorting]` sections,
/// the way people write the file, instead of the serializer's inline tables.
fn as_sections(key: &str, item: toml_edit::Item) -> toml_edit::Item {
    match item.into_table() {
        Ok(mut table) => {
            if key != "sorting" {
                table.set_implicit(true);
                for (_, entry) in table.iter_mut() {
                    let inline = std::mem::take(entry);
                    *entry = inline
                        .into_table()
                        .map_or_else(|item| item, toml_edit::Item::Table);
                }
            }
            toml_edit::Item::Table(table)
        }
        Err(item) => item,
    }
}

/// The lowercase name of a capability, for messages.
const fn capability_name(capability: Capability) -> &'static str {
    match capability {
        Capability::Decision => "decision",
        Capability::Embedding => "embedding",
        Capability::Llm => "llm",
    }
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
    /// the global registry, then the vault's behavioral overrides, then the command line.
    ///
    /// A missing file at any layer is fine, defaults apply.
    /// A present file that cannot be parsed is an error.
    ///
    /// # Errors
    ///
    /// Returns an error when an existing config file cannot be read or parsed,
    /// the vault file defines providers or models,
    /// or the merged choice does not resolve to a decision model.
    pub fn load(vault_root: Option<&Path>, overrides: &Overrides) -> Result<Self> {
        Self::load_with_global(global::file().as_deref(), vault_root, overrides)
    }

    /// [`Self::load`] with an explicit global file,
    /// so tests and embedders never touch the real user settings.
    ///
    /// # Errors
    ///
    /// Returns an error when an existing config file cannot be read or parsed,
    /// the vault file defines providers or models,
    /// or the merged choice does not resolve to a decision model.
    pub fn load_with_global(
        global: Option<&Path>,
        vault_root: Option<&Path>,
        overrides: &Overrides,
    ) -> Result<Self> {
        let global_path = global.map_or_else(
            || global::GLOBAL_FILE.to_string(),
            |path| path.display().to_string(),
        );
        let mut config = GlobalConfig::default();
        if let Some(global) = global {
            config = GlobalConfig::load_from(global)?;
            config.validate(global)?;
        }
        let mut sorting = config.sorting.clone();
        if let Some(vault_root) = vault_root {
            vault::merge(&mut sorting, &vault::file(vault_root))?;
        }
        if let Some(model) = &overrides.model {
            sorting.model = Some(model.clone());
        }
        if let Some(min_confidence) = overrides.min_confidence {
            sorting.min_confidence = Some(min_confidence);
        }
        if let Some(max_depth) = overrides.max_depth {
            sorting.max_depth = Some(max_depth);
        }

        let Some(model_alias) = sorting.model.clone() else {
            bail!(
                "No model chosen for sorting. Pick one in the AI settings or set model in [sorting] of {global_path}"
            );
        };
        let Some(model) = config.models.get(&model_alias).cloned() else {
            bail!("Sorting names model {model_alias}, which {global_path} does not define");
        };
        if model.capability != Capability::Decision {
            bail!(
                "Sorting needs a decision model, but {model_alias} is a {} model",
                capability_name(model.capability)
            );
        }
        let Some(provider) = config.providers.get(&model.provider).cloned() else {
            bail!(
                "Model {model_alias} names provider {}, which {global_path} does not define",
                model.provider
            );
        };
        let settings = SortSettings::new(
            sorting.min_confidence.unwrap_or(DEFAULT_MIN_CONFIDENCE),
            sorting.max_depth.unwrap_or(DEFAULT_MAX_DEPTH),
            sorting.sample_current.unwrap_or(DEFAULT_SAMPLE_CURRENT),
            sorting.sample_child.unwrap_or(DEFAULT_SAMPLE_CHILD),
        )
        .with_context(|| {
            format!("Invalid sorting settings in {global_path} (the vault file may also set them)")
        })?;
        Ok(Self {
            provider_name: model.provider.clone(),
            provider,
            model_alias,
            model_id: model.model_id,
            settings,
        })
    }

    /// The provider's API key from the OS keychain, absent means none.
    ///
    /// # Errors
    ///
    /// Returns an error when the keychain itself fails, not when the key is absent.
    pub fn provider_key(&self) -> Result<Option<String>> {
        keys::get(&self.provider_name)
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
        if inside_vault {
            let path = vault::file(&dir);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, content).unwrap();
        } else {
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join(global::GLOBAL_FILE), content).unwrap();
        }
        dir
    }

    fn global_path(root: &Path) -> PathBuf {
        root.join(global::GLOBAL_FILE)
    }

    #[test]
    fn without_files_no_model_is_chosen() {
        let global = config_file("no-file", "", false);
        let vault_root = config_file("no-vault-file", "", true);

        let error = AiConfig::load_with_global(
            Some(&global_path(&global)),
            Some(&vault_root),
            &Overrides::default(),
        );

        let message = error.unwrap_err().to_string();
        assert!(message.contains("No model chosen"), "{message}");
        let _ = fs::remove_dir_all(global);
        let _ = fs::remove_dir_all(vault_root);
    }

    #[test]
    fn a_resolving_config_loads_provider_model_and_behavior() {
        let global = config_file(
            "resolve",
            "[providers.lmstudio]\nkind = \"systemone\"\n\
             base_url = \"http://localhost:1234/v1\"\n\n\
             [models.d1]\nprovider = \"lmstudio\"\nmodel_id = \"d1-2b\"\ntype = \"decision\"\n\n\
             [sorting]\nmodel = \"d1\"\nmin_confidence = 0.25\nmax_depth = 3\n",
            false,
        );

        let config =
            AiConfig::load_with_global(Some(&global_path(&global)), None, &Overrides::default())
                .unwrap();

        assert_eq!(config.provider_name, "lmstudio");
        assert_eq!(config.provider.kind, ApiKind::SystemOne);
        assert_eq!(config.provider.base_url, "http://localhost:1234/v1");
        assert_eq!(config.model_alias, "d1");
        assert_eq!(config.model_id, "d1-2b");
        assert_eq!(config.settings.min_confidence, 0.25);
        assert_eq!(config.settings.max_depth, 3);
        let _ = fs::remove_dir_all(global);
    }

    #[test]
    fn the_vault_file_repoints_the_model_and_overrides_behavior() {
        let global = config_file(
            "vault-repoint",
            "[providers.lmstudio]\nkind = \"systemone\"\n\
             base_url = \"http://localhost:1234/v1\"\n\n\
             [models.d1]\nprovider = \"lmstudio\"\nmodel_id = \"d1-2b\"\ntype = \"decision\"\n\n\
             [models.other]\nprovider = \"lmstudio\"\nmodel_id = \"other\"\ntype = \"decision\"\n\n\
             [sorting]\nmodel = \"d1\"\nmax_depth = 6\n",
            false,
        );
        let vault_root = config_file(
            "vault-repoint-vault",
            "[sorting]\nmodel = \"other\"\nmax_depth = 2\n",
            true,
        );

        let config = AiConfig::load_with_global(
            Some(&global_path(&global)),
            Some(&vault_root),
            &Overrides::default(),
        )
        .unwrap();

        assert_eq!(config.model_alias, "other");
        assert_eq!(config.model_id, "other");
        assert_eq!(config.settings.max_depth, 2);
        let _ = fs::remove_dir_all(global);
        let _ = fs::remove_dir_all(vault_root);
    }

    #[test]
    fn the_command_line_wins_over_both_files() {
        let global = config_file(
            "cli-wins",
            "[providers.lmstudio]\nkind = \"systemone\"\n\
             base_url = \"http://localhost:1234/v1\"\n\n\
             [models.d1]\nprovider = \"lmstudio\"\nmodel_id = \"d1-2b\"\ntype = \"decision\"\n\n\
             [models.cli]\nprovider = \"lmstudio\"\nmodel_id = \"cli-model\"\ntype = \"decision\"\n\n\
             [sorting]\nmodel = \"d1\"\nmin_confidence = 0.5\n",
            false,
        );
        let vault_root = config_file("cli-wins-vault", "[sorting]\nmax_depth = 2\n", true);

        let config = AiConfig::load_with_global(
            Some(&global_path(&global)),
            Some(&vault_root),
            &Overrides {
                model: Some("cli".to_string()),
                min_confidence: Some(0.4),
                max_depth: Some(4),
            },
        )
        .unwrap();

        assert_eq!(config.model_alias, "cli");
        assert_eq!(config.model_id, "cli-model");
        assert_eq!(config.settings.min_confidence, 0.4);
        assert_eq!(config.settings.max_depth, 4);
        let _ = fs::remove_dir_all(global);
        let _ = fs::remove_dir_all(vault_root);
    }

    #[test]
    fn a_feature_naming_a_missing_model_is_an_error() {
        let global = config_file("missing-model", "[sorting]\nmodel = \"ghost\"\n", false);

        let error =
            AiConfig::load_with_global(Some(&global_path(&global)), None, &Overrides::default());

        let message = error.unwrap_err().to_string();
        assert!(message.contains("ghost"), "{message}");
        let _ = fs::remove_dir_all(global);
    }

    #[test]
    fn a_model_naming_a_missing_provider_is_an_error() {
        let global = config_file(
            "missing-provider",
            "[models.d1]\nprovider = \"ghost\"\nmodel_id = \"d1-2b\"\ntype = \"decision\"\n\n\
             [sorting]\nmodel = \"d1\"\n",
            false,
        );

        let error =
            AiConfig::load_with_global(Some(&global_path(&global)), None, &Overrides::default());

        let message = error.unwrap_err().to_string();
        assert!(message.contains("ghost"), "{message}");
        let _ = fs::remove_dir_all(global);
    }

    #[test]
    fn a_wrongly_capable_model_is_an_error() {
        let global = config_file(
            "wrong-capability",
            "[providers.lmstudio]\nkind = \"openai\"\nbase_url = \"http://localhost:1234/v1\"\n\n\
             [models.embed]\nprovider = \"lmstudio\"\nmodel_id = \"e\"\ntype = \"embedding\"\n\n\
             [sorting]\nmodel = \"embed\"\n",
            false,
        );

        let error =
            AiConfig::load_with_global(Some(&global_path(&global)), None, &Overrides::default());

        let message = error.unwrap_err().to_string();
        assert!(message.contains("decision model"), "{message}");
        let _ = fs::remove_dir_all(global);
    }

    #[test]
    fn an_unsupported_kind_capability_pair_is_an_error() {
        let global = config_file(
            "unsupported-pair",
            "[providers.local]\nkind = \"systemone\"\nbase_url = \"http://localhost:1234/v1\"\n\n\
             [models.embed]\nprovider = \"local\"\nmodel_id = \"e\"\ntype = \"embedding\"\n\n\
             [models.d1]\nprovider = \"local\"\nmodel_id = \"d1-2b\"\ntype = \"decision\"\n\n\
             [sorting]\nmodel = \"d1\"\n",
            false,
        );

        let error =
            AiConfig::load_with_global(Some(&global_path(&global)), None, &Overrides::default());

        let message = error.unwrap_err().to_string();
        assert!(message.contains("cannot serve"), "{message}");
        let _ = fs::remove_dir_all(global);
    }

    #[test]
    fn a_vault_file_defining_providers_is_an_error() {
        let global = config_file(
            "vault-defines",
            "[providers.lmstudio]\nkind = \"systemone\"\n\
             base_url = \"http://localhost:1234/v1\"\n\n\
             [models.d1]\nprovider = \"lmstudio\"\nmodel_id = \"d1-2b\"\ntype = \"decision\"\n\n\
             [sorting]\nmodel = \"d1\"\n",
            false,
        );
        let vault_root = config_file(
            "vault-defines-vault",
            "[providers.rogue]\nkind = \"openai\"\nbase_url = \"http://localhost/v1\"\n",
            true,
        );

        let error = AiConfig::load_with_global(
            Some(&global_path(&global)),
            Some(&vault_root),
            &Overrides::default(),
        );

        assert!(error.is_err());
        let _ = fs::remove_dir_all(global);
        let _ = fs::remove_dir_all(vault_root);
    }

    #[test]
    fn an_old_flat_config_file_fails_to_parse() {
        let global = config_file(
            "old-format",
            "[sorting]\nkind = \"systemone\"\nendpoint = \"http://localhost:1234/v1/systemone\"\n\
             model = \"d1-2b\"\napi_key_env = \"DATALITH_AI_API_KEY\"\n",
            false,
        );

        let error =
            AiConfig::load_with_global(Some(&global_path(&global)), None, &Overrides::default());

        assert!(error.is_err());
        let _ = fs::remove_dir_all(global);
    }

    #[test]
    fn the_global_registry_round_trips_through_save_and_load() {
        let dir = temp_config_dir("round-trip");
        let path = dir.join(global::GLOBAL_FILE);

        let saved = GlobalConfig {
            providers: BTreeMap::from([(
                "lmstudio".to_string(),
                Provider {
                    kind: ApiKind::SystemOne,
                    base_url: "http://localhost:1234/v1".to_string(),
                },
            )]),
            models: BTreeMap::from([(
                "d1".to_string(),
                Model {
                    provider: "lmstudio".to_string(),
                    model_id: "d1-2b".to_string(),
                    capability: Capability::Decision,
                },
            )]),
            sorting: SortingTable {
                model: Some("d1".to_string()),
                min_confidence: Some(0.25),
                ..SortingTable::default()
            },
        };
        saved.save_to(&path).unwrap();
        assert_eq!(GlobalConfig::load_from(&path).unwrap(), saved);
        let content = fs::read_to_string(&path).unwrap();
        for section in ["[providers.lmstudio]", "[models.d1]", "[sorting]"] {
            assert!(content.contains(section), "{content}");
        }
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

        GlobalConfig {
            sorting: SortingTable {
                model: Some("new".to_string()),
                ..SortingTable::default()
            },
            ..GlobalConfig::default()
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
    fn a_nan_min_confidence_is_rejected() {
        let global = config_file(
            "nan-confidence",
            "[providers.lmstudio]\nkind = \"systemone\"\nbase_url = \"http://localhost:1234/v1\"\n\n\
             [models.d1]\nprovider = \"lmstudio\"\nmodel_id = \"d1-2b\"\ntype = \"decision\"\n\n\
             [sorting]\nmodel = \"d1\"\nmin_confidence = nan\n",
            false,
        );

        let error =
            AiConfig::load_with_global(Some(&global_path(&global)), None, &Overrides::default());

        assert!(error.is_err());
        let _ = fs::remove_dir_all(global);
    }

    #[test]
    fn an_unbounded_depth_or_sample_count_is_rejected() {
        let global = config_file(
            "unbounded",
            "[providers.lmstudio]\nkind = \"systemone\"\nbase_url = \"http://localhost:1234/v1\"\n\n\
             [models.d1]\nprovider = \"lmstudio\"\nmodel_id = \"d1-2b\"\ntype = \"decision\"\n\n\
             [sorting]\nmodel = \"d1\"\nmax_depth = 9999\n",
            false,
        );

        let error =
            AiConfig::load_with_global(Some(&global_path(&global)), None, &Overrides::default());

        assert!(error.is_err());
        let _ = fs::remove_dir_all(global);
    }

    #[test]
    fn a_vault_file_with_nan_confidence_is_rejected() {
        let global = config_file(
            "vault-nan",
            "[providers.lmstudio]\nkind = \"systemone\"\nbase_url = \"http://localhost:1234/v1\"\n\n\
             [models.d1]\nprovider = \"lmstudio\"\nmodel_id = \"d1-2b\"\ntype = \"decision\"\n\n\
             [sorting]\nmodel = \"d1\"\n",
            false,
        );
        let vault_root = config_file("vault-nan-vault", "[sorting]\nmin_confidence = nan\n", true);

        let error = AiConfig::load_with_global(
            Some(&global_path(&global)),
            Some(&vault_root),
            &Overrides::default(),
        );

        assert!(error.is_err());
        let _ = fs::remove_dir_all(global);
        let _ = fs::remove_dir_all(vault_root);
    }

    #[test]
    fn a_missing_file_loads_as_an_empty_registry_and_save_creates_it() {
        let dir = temp_config_dir("missing");
        let path = dir.join("nested").join(global::GLOBAL_FILE);

        assert_eq!(
            GlobalConfig::load_from(&path).unwrap(),
            GlobalConfig::default()
        );

        GlobalConfig::default().save_to(&path).unwrap();
        assert!(path.is_file());
        let _ = fs::remove_dir_all(dir);
    }
}
