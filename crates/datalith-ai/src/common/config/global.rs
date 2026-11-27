//! Global config file: the machine-level settings, in the OS config dir.

use std::path::{Path, PathBuf};

use anyhow::Result;

use super::{AiConfig, read_sorting_table};

/// File name of the global config, next to the other Datalith settings.
pub(super) const GLOBAL_FILE: &str = "ai.toml";

/// Where the global config lives, or `None` outside a desktop profile.
pub(super) fn file() -> Option<PathBuf> {
    dirs::config_dir().map(|config| config.join("datalith").join(GLOBAL_FILE))
}

/// Merge the global file into the configuration,
/// a missing file changes nothing, a present file sets whatever it names.
///
/// # Errors
///
/// Returns an error when the file exists but cannot be read or parsed.
pub(super) fn merge(config: &mut AiConfig, path: &Path) -> Result<()> {
    let Some(sorting) = read_sorting_table(path)? else {
        return Ok(());
    };
    if let Some(kind) = sorting.kind {
        config.kind = kind;
    }
    if let Some(endpoint) = &sorting.endpoint {
        config.endpoint.clone_from(endpoint);
    }
    if let Some(model) = &sorting.model {
        config.model.clone_from(model);
    }
    if let Some(api_key_env) = &sorting.api_key_env {
        config.api_key_env.clone_from(api_key_env);
    }
    apply_behavior(config, &sorting);
    Ok(())
}

/// Apply the behavior fields of the `[sorting]` table,
/// shared with the vault layer, which may set these and nothing else.
pub(super) const fn apply_behavior(config: &mut AiConfig, sorting: &super::GlobalSorting) {
    if let Some(min_confidence) = sorting.min_confidence {
        config.settings.min_confidence = min_confidence;
    }
    if let Some(max_depth) = sorting.max_depth {
        config.settings.max_depth = max_depth;
    }
    if let Some(sample_current) = sorting.sample_current {
        config.settings.sample_current = sample_current;
    }
    if let Some(sample_child) = sorting.sample_child {
        config.settings.sample_child = sample_child;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn the_global_merge_sets_provider_and_behavior() {
        let dir = super::super::temp_config_dir("global-merge");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join(GLOBAL_FILE);
        fs::write(
            &path,
            "[sorting]\nkind = \"openai\"\nendpoint = \"http://localhost/v1/decisions\"\n\
             model = \"m\"\napi_key_env = \"OTHER_KEY\"\nmax_depth = 3\nmin_confidence = 0.5\n\
             sample_current = 4\nsample_child = 2\n",
        )
        .unwrap();

        let mut config = AiConfig::default();
        merge(&mut config, &path).unwrap();

        assert_eq!(config.kind, super::super::ApiKind::OpenAi);
        assert_eq!(config.endpoint, "http://localhost/v1/decisions");
        assert_eq!(config.model, "m");
        assert_eq!(config.api_key_env, "OTHER_KEY");
        assert_eq!(config.settings.max_depth, 3);
        assert_eq!(config.settings.min_confidence, 0.5);
        assert_eq!(config.settings.sample_current, 4);
        assert_eq!(config.settings.sample_child, 2);
        fs::remove_dir_all(dir).unwrap();
    }
}
