//! Configuration: the provider and model registry, the feature tables,
//! shared [`ResolvedModel`] lookup, and per-feature resolved configs such as [`SortConfig`] and [`SearchConfig`].

mod global;
pub mod keys;
mod registry;
#[cfg(test)]
mod tests;
mod vault;
mod vault_search;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};

use crate::sorting::walk::{
    DEFAULT_BRANCH_DEPTH, DEFAULT_BRANCH_MARGIN, DEFAULT_MAX_DEPTH, SortSettings,
};

pub use vault::VaultSortingConfig;
pub use vault_search::VaultSearchConfig;

/// Default maximum search hits returned when not configured.
pub const DEFAULT_SEARCH_LIMIT: usize = 25;
/// Minimum allowed search result limit.
pub const MIN_SEARCH_LIMIT: usize = 1;
/// Maximum allowed search result limit.
pub const MAX_SEARCH_LIMIT: usize = 500;

/// Default hybrid search weight (`0.0` = full text, `1.0` = full semantic).
pub const DEFAULT_HYBRID_WEIGHT: f64 = 0.5;
/// Minimum hybrid search weight (full text).
pub const MIN_HYBRID_WEIGHT: f64 = 0.0;
/// Maximum hybrid search weight (full semantic).
pub const MAX_HYBRID_WEIGHT: f64 = 1.0;

/// Default debounced vector DB auto-update delay in seconds.
pub const DEFAULT_DEBOUNCE_SECS: u64 = 60;
/// Minimum allowed debounced auto-update delay in seconds.
pub const MIN_DEBOUNCE_SECS: u64 = 5;
/// Maximum allowed debounced auto-update delay in seconds.
pub const MAX_DEBOUNCE_SECS: u64 = 3600;

/// Default chunk size (characters) for newly created vector databases.
pub const DEFAULT_CHUNK_SIZE: usize = 2000;
/// Minimum allowed chunk size (characters).
pub const MIN_CHUNK_SIZE: usize = 200;
/// Maximum allowed chunk size (characters).
pub const MAX_CHUNK_SIZE: usize = 32_000;

/// Minimum allowed explicit vector dimension count.
pub const MIN_VECTOR_DIMS: usize = 1;
/// Maximum allowed explicit vector dimension count.
pub const MAX_VECTOR_DIMS: usize = 16_384;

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

/// How the active vector database stays in sync with vault edits.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum AutoUpdateMode {
    /// Diff on startup and re-embed changed notes after a debounce delay.
    #[default]
    Debounced,
    /// Only update or regenerate vector databases when explicitly triggered.
    Manual,
}

/// The search feature's table in the global config file (`[search]`).
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct SearchTable {
    /// The alias of the embedding model used for semantic & hybrid search.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Maximum number of results returned by search (default `25`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<usize>,
    /// Hybrid search weight in `0.0..=1.0` (`0.0` = full text, `1.0` = full semantic).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hybrid_weight: Option<f64>,
    /// How the active vector database updates automatically.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auto_update: Option<AutoUpdateMode>,
    /// Debounce delay in seconds before re-embedding edited notes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub debounce_secs: Option<u64>,
    /// Default chunk size (characters) for newly created vector databases.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_chunk_size: Option<usize>,
    /// Default requested vector dimensions for new databases (`None` = auto).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_dimensions: Option<usize>,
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
    /// The search feature's defaults.
    pub search: SearchTable,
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

/// Validated search behavior settings after merging global, vault, and per-run overrides.
#[derive(Clone, Debug, PartialEq)]
pub struct SearchSettings {
    pub limit: usize,
    pub hybrid_weight: f64,
    pub auto_update: AutoUpdateMode,
    pub debounce_secs: u64,
    pub default_chunk_size: usize,
    pub default_dimensions: Option<usize>,
}

impl Default for SearchSettings {
    fn default() -> Self {
        Self {
            limit: DEFAULT_SEARCH_LIMIT,
            hybrid_weight: DEFAULT_HYBRID_WEIGHT,
            auto_update: AutoUpdateMode::default(),
            debounce_secs: DEFAULT_DEBOUNCE_SECS,
            default_chunk_size: DEFAULT_CHUNK_SIZE,
            default_dimensions: None,
        }
    }
}

impl SearchSettings {
    /// Construct validated search settings.
    ///
    /// # Errors
    ///
    /// Returns an error when any value is outside its allowed bounds.
    pub fn new(
        limit: usize,
        hybrid_weight: f64,
        auto_update: AutoUpdateMode,
        debounce_secs: u64,
        default_chunk_size: usize,
        default_dimensions: Option<usize>,
    ) -> Result<Self> {
        ensure!(
            (MIN_SEARCH_LIMIT..=MAX_SEARCH_LIMIT).contains(&limit),
            "search limit must be between {MIN_SEARCH_LIMIT} and {MAX_SEARCH_LIMIT}"
        );
        ensure!(
            hybrid_weight.is_finite()
                && (MIN_HYBRID_WEIGHT..=MAX_HYBRID_WEIGHT).contains(&hybrid_weight),
            "hybrid_weight must be between {MIN_HYBRID_WEIGHT} and {MAX_HYBRID_WEIGHT}"
        );
        ensure!(
            (MIN_DEBOUNCE_SECS..=MAX_DEBOUNCE_SECS).contains(&debounce_secs),
            "debounce_secs must be between {MIN_DEBOUNCE_SECS} and {MAX_DEBOUNCE_SECS}"
        );
        ensure!(
            (MIN_CHUNK_SIZE..=MAX_CHUNK_SIZE).contains(&default_chunk_size),
            "default_chunk_size must be between {MIN_CHUNK_SIZE} and {MAX_CHUNK_SIZE}"
        );
        if let Some(dims) = default_dimensions {
            ensure!(
                (MIN_VECTOR_DIMS..=MAX_VECTOR_DIMS).contains(&dims),
                "default_dimensions must be between {MIN_VECTOR_DIMS} and {MAX_VECTOR_DIMS}"
            );
        }
        Ok(Self {
            limit,
            hybrid_weight,
            auto_update,
            debounce_secs,
            default_chunk_size,
            default_dimensions,
        })
    }
}

/// Per-run search overrides, the highest precedence layer.
#[derive(Clone, Debug, Default)]
pub struct SearchOverrides {
    /// Replaces the chosen embedding model alias for this run.
    pub model: Option<String>,
    /// Replaces the maximum result count for this run.
    pub limit: Option<usize>,
    /// Replaces the hybrid search weight (`0.0..=1.0`) for this run.
    pub hybrid_weight: Option<f64>,
}

/// Resolved embedding model (optional for text search) and merged search settings.
#[derive(Clone, Debug)]
pub struct SearchConfig {
    /// The resolved embedding model and provider, if one is configured.
    pub model: Option<ResolvedModel>,
    /// The search behavior after merging global, vault, and CLI overrides.
    pub settings: SearchSettings,
}

impl SearchConfig {
    /// The per-vault search overrides file of the vault rooted at `vault_root`.
    #[must_use]
    pub fn vault_file(vault_root: &Path) -> PathBuf {
        vault_search::file(vault_root)
    }

    /// Return the configured embedding model, or an actionable error when none is chosen.
    ///
    /// # Errors
    ///
    /// Returns an error when no embedding model is selected for search.
    pub fn require_model(&self) -> Result<&ResolvedModel> {
        self.model.as_ref().with_context(|| {
            let path = global::file().map_or_else(
                || global::GLOBAL_FILE.to_string(),
                |path| path.display().to_string(),
            );
            format!(
                "No embedding model chosen for search. Pick one in Settings → Search or set model in [search] of {path}"
            )
        })
    }

    /// Load the search configuration:
    /// global registry, then vault overrides (`search.toml`), then per-run overrides.
    ///
    /// # Errors
    ///
    /// Returns an error when an existing config file cannot be read or parsed,
    /// the vault file defines providers or models,
    /// a chosen model does not resolve to an embedding model,
    /// or any setting is out of bounds.
    pub fn load(vault_root: Option<&Path>, overrides: &SearchOverrides) -> Result<Self> {
        Self::load_with_global(global::file().as_deref(), vault_root, overrides)
    }

    /// [`Self::load`] with an explicit global file, for tests and embedders.
    ///
    /// # Errors
    ///
    /// Returns an error when an existing config file cannot be read or parsed,
    /// the vault file defines providers or models,
    /// a chosen model does not resolve to an embedding model,
    /// or any setting is out of bounds.
    pub fn load_with_global(
        global: Option<&Path>,
        vault_root: Option<&Path>,
        overrides: &SearchOverrides,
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
        let mut search = config.search.clone();
        if let Some(vault_root) = vault_root {
            vault_search::merge(&mut search, &vault_search::file(vault_root))?;
        }
        if let Some(model) = &overrides.model {
            search.model = Some(model.clone());
        }
        if let Some(limit) = overrides.limit {
            search.limit = Some(limit);
        }
        if let Some(hybrid_weight) = overrides.hybrid_weight {
            search.hybrid_weight = Some(hybrid_weight);
        }

        let model = search
            .model
            .as_deref()
            .map(|alias| config.resolve_model(alias, Capability::Embedding, "Search", &global_path))
            .transpose()?;
        let settings = SearchSettings::new(
            search.limit.unwrap_or(DEFAULT_SEARCH_LIMIT),
            search.hybrid_weight.unwrap_or(DEFAULT_HYBRID_WEIGHT),
            search.auto_update.unwrap_or_default(),
            search.debounce_secs.unwrap_or(DEFAULT_DEBOUNCE_SECS),
            search.default_chunk_size.unwrap_or(DEFAULT_CHUNK_SIZE),
            search.default_dimensions,
        )
        .with_context(|| {
            format!("Invalid search settings in {global_path} (the vault file may also set them)")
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
