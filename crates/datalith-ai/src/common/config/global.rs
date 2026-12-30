//! Global config file: the machine-level registry, in the OS config dir.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use datalith_core::channel::Channel;

use super::{
    Capability, DEFAULT_CHUNK_SIZE, DEFAULT_DEBOUNCE_SECS, DEFAULT_HYBRID_WEIGHT,
    DEFAULT_SEARCH_LIMIT, GlobalConfig, Model, Provider, ResolvedModel, SearchSettings,
    SearchTable, SortingTable, capability_name,
};
use crate::sorting::walk::{
    DEFAULT_BRANCH_DEPTH, DEFAULT_BRANCH_MARGIN, DEFAULT_MAX_DEPTH, SortSettings,
};

/// File name of the global config, next to the other Datalith settings.
pub(super) const GLOBAL_FILE: &str = "ai.toml";

/// Where the global config lives, or `None` outside a desktop profile:
/// the channel's application-data folder, next to the app's settings.
pub(super) fn file() -> Option<PathBuf> {
    dirs::data_dir().map(|data| data.join(Channel::current().stem()).join(GLOBAL_FILE))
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
    #[serde(default)]
    search: SearchTable,
}

/// The wrapper that nests a [`GlobalConfig`] back into the file shape,
/// for saving through `toml_edit` so the rest of the file survives.
#[derive(Serialize)]
struct GlobalFileOut<'a> {
    providers: &'a BTreeMap<String, Provider>,
    models: &'a BTreeMap<String, Model>,
    sorting: &'a SortingTable,
    search: &'a SearchTable,
}

impl GlobalConfig {
    /// Where the global config lives, or `None` outside a desktop profile.
    #[must_use]
    pub fn file() -> Option<PathBuf> {
        file()
    }

    /// Read the global config file. A missing file is an empty registry.
    ///
    /// # Errors
    ///
    /// Returns an error when the file exists but cannot be read or parsed,
    /// or no config directory exists on this platform.
    pub fn load() -> Result<Self> {
        let path = file().context("No config directory on this platform")?;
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
        let path = file().context("No config directory on this platform")?;
        self.save_to(&path)
    }

    /// [`Self::load`] with an explicit file, for tests and embedders.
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
        let parsed: GlobalFile = toml::from_str(&content)
            .with_context(|| format!("Failed to parse {}", path.display()))?;
        Ok(Self {
            providers: parsed.providers,
            models: parsed.models,
            sorting: parsed.sorting,
            search: parsed.search,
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
            search: &self.search,
        })
        .with_context(|| format!("Failed to render {}", path.display()))?;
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
        for key in ["providers", "models", "sorting", "search"] {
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
            self.sorting.max_depth.unwrap_or(DEFAULT_MAX_DEPTH),
            self.sorting.branch_depth.unwrap_or(DEFAULT_BRANCH_DEPTH),
            self.sorting.branch_margin.unwrap_or(DEFAULT_BRANCH_MARGIN),
            None,
        )
        .with_context(|| format!("{}: invalid sorting settings", path.display()))?;
        SearchSettings::new(
            self.search.limit.unwrap_or(DEFAULT_SEARCH_LIMIT),
            self.search.hybrid_weight.unwrap_or(DEFAULT_HYBRID_WEIGHT),
            self.search.auto_update.unwrap_or_default(),
            self.search.debounce_secs.unwrap_or(DEFAULT_DEBOUNCE_SECS),
            self.search.default_chunk_size.unwrap_or(DEFAULT_CHUNK_SIZE),
            self.search.default_dimensions,
        )
        .with_context(|| format!("{}: invalid search settings", path.display()))?;
        Ok(())
    }

    /// Resolve a named model and verify it matches `expected` capability.
    ///
    /// # Errors
    ///
    /// Returns an error when the model or its provider is missing, or the capability mismatches.
    pub fn resolve_model(
        &self,
        alias: &str,
        expected: Capability,
        feature: &str,
        source_label: &str,
    ) -> Result<ResolvedModel> {
        let Some(model) = self.models.get(alias).cloned() else {
            bail!("{feature} names model {alias}, which {source_label} does not define");
        };
        if model.capability != expected {
            bail!(
                "{feature} needs a {} model, but {alias} is a {} model",
                capability_name(expected),
                capability_name(model.capability)
            );
        }
        let Some(provider) = self.providers.get(&model.provider).cloned() else {
            bail!(
                "Model {alias} names provider {}, which {source_label} does not define",
                model.provider
            );
        };
        Ok(ResolvedModel {
            provider_name: model.provider,
            provider,
            model_alias: alias.to_string(),
            model_id: model.model_id,
            capability: model.capability,
        })
    }
}

/// `[providers.<name>]`, `[models.<alias>]`, `[sorting]` and `[search]` sections,
/// the way people write the file, instead of the serializer's inline tables.
fn as_sections(key: &str, item: toml_edit::Item) -> toml_edit::Item {
    match item.into_table() {
        Ok(mut table) => {
            if !matches!(key, "sorting" | "search") {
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
