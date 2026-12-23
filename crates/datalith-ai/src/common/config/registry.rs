//! Edits of the registry, with the rules every editor applies: the settings UI and the CLI.
//!
//! The keychain stays with the caller, after the file is saved.

use anyhow::{Result, bail, ensure};

use super::{Capability, GlobalConfig, Model, Provider, capability_name};
use crate::sorting::walk::{
    MAX_BRANCH_DEPTH, MAX_BRANCH_MARGIN, MAX_DEPTH, MIN_BRANCH_DEPTH, MIN_BRANCH_MARGIN, MIN_DEPTH,
};

impl GlobalConfig {
    /// Add a provider, or replace `original`; a new name renames it and repoints its models.
    ///
    /// # Errors
    ///
    /// Returns an error when the name or base URL is empty, another provider has the name,
    /// or the kind cannot serve a model already on the provider.
    pub fn put_provider(
        &mut self,
        original: Option<&str>,
        name: &str,
        provider: Provider,
    ) -> Result<()> {
        ensure!(!name.trim().is_empty(), "the provider needs a name");
        ensure!(
            !provider.base_url.trim().is_empty(),
            "the provider needs a base URL"
        );
        ensure!(
            original == Some(name) || !self.providers.contains_key(name),
            "a provider named {name} already exists"
        );
        if let Some(original) = original {
            if let Some((alias, _)) = self.models.iter().find(|(_, model)| {
                model.provider == original && !model.capability.served_by(provider.kind)
            }) {
                bail!("provider {name} cannot serve model {alias}");
            }
            if original != name {
                self.providers.remove(original);
                for model in self.models.values_mut() {
                    if model.provider == original {
                        model.provider = name.to_string();
                    }
                }
            }
        }
        self.providers.insert(name.to_string(), provider);
        Ok(())
    }

    /// Remove a provider no model runs on.
    ///
    /// # Errors
    ///
    /// Returns an error when a model uses it or it does not exist.
    pub fn remove_provider(&mut self, name: &str) -> Result<()> {
        if let Some(alias) = self
            .models
            .iter()
            .find_map(|(alias, model)| (model.provider == name).then_some(alias))
        {
            bail!("provider {name} is used by model {alias}");
        }
        ensure!(
            self.providers.remove(name).is_some(),
            "no provider named {name}"
        );
        Ok(())
    }

    /// Add a model, or replace `original`; a new alias renames it and repoints sorting.
    ///
    /// # Errors
    ///
    /// Returns an error when the alias or model id is empty, another model has the alias,
    /// or its provider is missing or cannot serve its capability.
    pub fn put_model(&mut self, original: Option<&str>, alias: &str, model: Model) -> Result<()> {
        ensure!(!alias.trim().is_empty(), "the model needs an alias");
        ensure!(
            !model.model_id.trim().is_empty(),
            "the model needs a model id"
        );
        ensure!(
            original == Some(alias) || !self.models.contains_key(alias),
            "a model named {alias} already exists"
        );
        let Some(provider) = self.providers.get(&model.provider) else {
            bail!("no provider named {}", model.provider);
        };
        ensure!(
            model.capability.served_by(provider.kind),
            "provider {} cannot serve {} models",
            model.provider,
            capability_name(model.capability)
        );
        if let Some(original) = original
            && original != alias
        {
            self.models.remove(original);
            if self.sorting.model.as_deref() == Some(original) {
                self.sorting.model = Some(alias.to_string());
            }
        }
        self.models.insert(alias.to_string(), model);
        Ok(())
    }

    /// Remove a model no feature uses.
    ///
    /// # Errors
    ///
    /// Returns an error when sorting uses it or it does not exist.
    pub fn remove_model(&mut self, alias: &str) -> Result<()> {
        ensure!(
            self.sorting.model.as_deref() != Some(alias),
            "model {alias} is used by sorting"
        );
        ensure!(
            self.models.remove(alias).is_some(),
            "no model named {alias}"
        );
        Ok(())
    }

    /// Choose the model sorting uses, `None` to clear it.
    ///
    /// # Errors
    ///
    /// Returns an error when the alias names no decision model.
    pub fn set_sorting_model(&mut self, alias: Option<&str>) -> Result<()> {
        if let Some(alias) = alias {
            let Some(model) = self.models.get(alias) else {
                bail!("no model named {alias}");
            };
            ensure!(
                model.capability == Capability::Decision,
                "sorting needs a decision model, but {alias} is a {} model",
                capability_name(model.capability)
            );
        }
        self.sorting.model = alias.map(str::to_string);
        Ok(())
    }

    /// Set the default maximum depth of sorting.
    ///
    /// # Errors
    ///
    /// Returns an error outside the allowed range.
    pub fn set_max_depth(&mut self, max_depth: usize) -> Result<()> {
        ensure!(
            (MIN_DEPTH..=MAX_DEPTH).contains(&max_depth),
            "the maximum depth must be between {MIN_DEPTH} and {MAX_DEPTH}"
        );
        self.sorting.max_depth = Some(max_depth);
        Ok(())
    }

    /// Set the default branch split depth `n` (`0..=3`, exploring at most `2^n` paths).
    ///
    /// # Errors
    ///
    /// Returns an error outside `0..=3`.
    pub fn set_branch_depth(&mut self, branch_depth: usize) -> Result<()> {
        ensure!(
            (MIN_BRANCH_DEPTH..=MAX_BRANCH_DEPTH).contains(&branch_depth),
            "branch_depth must be between {MIN_BRANCH_DEPTH} and {MAX_BRANCH_DEPTH}"
        );
        self.sorting.branch_depth = Some(branch_depth);
        Ok(())
    }

    /// Set the default branch margin (`0.0..=0.5`).
    ///
    /// # Errors
    ///
    /// Returns an error when outside `0.0..=0.5` or non-finite.
    pub fn set_branch_margin(&mut self, branch_margin: f64) -> Result<()> {
        ensure!(
            branch_margin.is_finite()
                && (MIN_BRANCH_MARGIN..=MAX_BRANCH_MARGIN).contains(&branch_margin),
            "branch_margin must be between {MIN_BRANCH_MARGIN} and {MAX_BRANCH_MARGIN}"
        );
        self.sorting.branch_margin = Some(branch_margin);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::config::ApiKind;

    fn provider(kind: ApiKind) -> Provider {
        Provider {
            kind,
            base_url: "http://localhost:1234/v1".to_string(),
        }
    }

    fn model(provider: &str, capability: Capability) -> Model {
        Model {
            provider: provider.to_string(),
            model_id: "d1-2b".to_string(),
            capability,
        }
    }

    fn registry() -> GlobalConfig {
        let mut config = GlobalConfig::default();
        config
            .put_provider(None, "local", provider(ApiKind::OpenAi))
            .unwrap();
        config
            .put_model(None, "d1", model("local", Capability::Decision))
            .unwrap();
        config
            .put_model(None, "chat", model("local", Capability::Llm))
            .unwrap();
        config.set_sorting_model(Some("d1")).unwrap();
        config
    }

    #[test]
    fn renaming_a_provider_repoints_its_models_and_rejects_collisions() {
        let mut config = registry();
        config
            .put_provider(None, "other", provider(ApiKind::OpenAi))
            .unwrap();

        assert!(
            config
                .put_provider(Some("local"), "other", provider(ApiKind::OpenAi))
                .is_err()
        );
        config
            .put_provider(Some("local"), "lmstudio", provider(ApiKind::OpenAi))
            .unwrap();

        assert!(!config.providers.contains_key("local"));
        assert!(
            config
                .models
                .values()
                .all(|model| model.provider == "lmstudio")
        );
    }

    #[test]
    fn a_provider_kind_must_serve_its_models_and_a_used_provider_stays() {
        let mut config = registry();

        assert!(
            config
                .put_provider(Some("local"), "local", provider(ApiKind::SystemOne))
                .is_err()
        );
        assert!(config.remove_provider("local").is_err());
    }

    #[test]
    fn renaming_the_sorting_model_follows_and_a_used_model_stays() {
        let mut config = registry();

        assert!(config.remove_model("d1").is_err());
        config
            .put_model(Some("d1"), "d1-local", model("local", Capability::Decision))
            .unwrap();

        assert_eq!(config.sorting.model.as_deref(), Some("d1-local"));
        assert!(config.set_sorting_model(Some("chat")).is_err());
        assert!(config.set_sorting_model(Some("missing")).is_err());
    }

    #[test]
    fn sorting_bounds_are_enforced() {
        let mut config = registry();

        assert!(config.set_max_depth(0).is_err());
        config.set_max_depth(3).unwrap();

        assert_eq!(config.sorting.max_depth, Some(3));
    }
}
