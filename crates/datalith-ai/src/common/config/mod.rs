//! Configuration: the provider and model registry, the feature tables,
//! shared [`ResolvedModel`] lookup, and per-feature resolved configs such as [`SortConfig`].

mod global;
pub mod keys;
mod registry;
#[cfg(test)]
mod tests;
mod vault;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use crate::sorting::walk::{
    DEFAULT_BRANCH_DEPTH, DEFAULT_BRANCH_MARGIN, DEFAULT_MAX_DEPTH, SortSettings,
};

pub use vault::VaultSortingConfig;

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

/// One AI feature's table in the global config file.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct SortingTable {
    /// The alias of the model the feature uses.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_depth: Option<usize>,
    /// Split depth `n` (`0..=3`): explores at most `2^n` paths (`0` = 1 / off, `1` = 2, `2` = 4, `3` = 8).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch_depth: Option<usize>,
    /// Relative margin `(p1 - p2) / (p1 + p2)` below which a step branches.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch_margin: Option<f64>,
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
    /// Replaces the configured maximum depth for this run.
    pub max_depth: Option<usize>,
    /// Replaces the configured branch split depth (`0..=3`) for this run.
    pub branch_depth: Option<usize>,
    /// Replaces the configured branch margin (`0.0..=0.5`) for this run.
    pub branch_margin: Option<f64>,
}

/// A resolved model + provider pair, ready to build an [`crate::common::client::AiClient`].
#[derive(Clone, Debug)]
pub struct ResolvedModel {
    /// The provider entry's name, also the keychain account of its key.
    pub provider_name: String,
    /// The provider the resolved model runs on.
    pub provider: Provider,
    /// The chosen model's alias.
    pub model_alias: String,
    /// The id the service knows the model by.
    pub model_id: String,
    /// The model's capability.
    pub capability: Capability,
}

impl ResolvedModel {
    /// The provider's API key from the OS keychain, absent means none.
    ///
    /// # Errors
    ///
    /// Returns an error when the keychain itself fails, not when the key is absent.
    pub fn provider_key(&self) -> Result<Option<String>> {
        keys::get(&self.provider_name)
    }
}

/// Resolved provider, decision model, and merged behavior settings for note sorting.
#[derive(Clone, Debug)]
pub struct SortConfig {
    /// The resolved decision model and provider.
    pub model: ResolvedModel,
    /// The sorting behavior after the merge.
    pub settings: SortSettings,
}

/// The lowercase name of a capability, for messages.
const fn capability_name(capability: Capability) -> &'static str {
    match capability {
        Capability::Decision => "decision",
        Capability::Embedding => "embedding",
        Capability::Llm => "llm",
    }
}

impl SortConfig {
    /// The per-vault overrides file of the vault rooted at `vault_root`.
    #[must_use]
    pub fn vault_file(vault_root: &Path) -> PathBuf {
        vault::file(vault_root)
    }

    /// Load the sorting configuration:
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
        let extra_instructions = if let Some(vault_root) = vault_root {
            vault::merge(&mut sorting, &vault::file(vault_root))?
        } else {
            None
        };
        if let Some(model) = &overrides.model {
            sorting.model = Some(model.clone());
        }
        if let Some(max_depth) = overrides.max_depth {
            sorting.max_depth = Some(max_depth);
        }
        if let Some(branch_depth) = overrides.branch_depth {
            sorting.branch_depth = Some(branch_depth);
        }
        if let Some(branch_margin) = overrides.branch_margin {
            sorting.branch_margin = Some(branch_margin);
        }

        let Some(model_alias) = sorting.model.as_deref() else {
            bail!(
                "No model chosen for sorting. Pick one in the AI settings or set model in [sorting] of {global_path}"
            );
        };
        let model =
            config.resolve_model(model_alias, Capability::Decision, "Sorting", &global_path)?;
        let settings = SortSettings::new(
            sorting.max_depth.unwrap_or(DEFAULT_MAX_DEPTH),
            sorting.branch_depth.unwrap_or(DEFAULT_BRANCH_DEPTH),
            sorting.branch_margin.unwrap_or(DEFAULT_BRANCH_MARGIN),
            extra_instructions,
        )
        .with_context(|| {
            format!("Invalid sorting settings in {global_path} (the vault file may also set them)")
        })?;
        Ok(Self { model, settings })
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
