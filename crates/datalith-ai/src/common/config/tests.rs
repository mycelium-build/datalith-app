use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use super::*;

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

    let error = SortConfig::load_with_global(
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
         [sorting]\nmodel = \"d1\"\nmax_depth = 3\n",
        false,
    );

    let config =
        SortConfig::load_with_global(Some(&global_path(&global)), None, &Overrides::default())
            .unwrap();

    assert_eq!(config.model.provider_name, "lmstudio");
    assert_eq!(config.model.provider.kind, ApiKind::SystemOne);
    assert_eq!(config.model.provider.base_url, "http://localhost:1234/v1");
    assert_eq!(config.model.model_alias, "d1");
    assert_eq!(config.model.model_id, "d1-2b");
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

    let config = SortConfig::load_with_global(
        Some(&global_path(&global)),
        Some(&vault_root),
        &Overrides::default(),
    )
    .unwrap();

    assert_eq!(config.model.model_alias, "other");
    assert_eq!(config.model.model_id, "other");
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
         [sorting]\nmodel = \"d1\"\nmax_depth = 6\n",
        false,
    );
    let vault_root = config_file("cli-wins-vault", "[sorting]\nmax_depth = 2\n", true);

    let config = SortConfig::load_with_global(
        Some(&global_path(&global)),
        Some(&vault_root),
        &Overrides {
            model: Some("cli".to_string()),
            max_depth: Some(4),
            branch_depth: Some(2),
            branch_margin: Some(0.15),
        },
    )
    .unwrap();

    assert_eq!(config.model.model_alias, "cli");
    assert_eq!(config.model.model_id, "cli-model");
    assert_eq!(config.settings.max_depth, 4);
    assert_eq!(config.settings.branch_depth, 2);
    assert!((config.settings.branch_margin - 0.15).abs() < f64::EPSILON);
    let _ = fs::remove_dir_all(global);
    let _ = fs::remove_dir_all(vault_root);
}

#[test]
fn a_feature_naming_a_missing_model_is_an_error() {
    let global = config_file("missing-model", "[sorting]\nmodel = \"ghost\"\n", false);

    let error =
        SortConfig::load_with_global(Some(&global_path(&global)), None, &Overrides::default());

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
        SortConfig::load_with_global(Some(&global_path(&global)), None, &Overrides::default());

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
        SortConfig::load_with_global(Some(&global_path(&global)), None, &Overrides::default());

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
        SortConfig::load_with_global(Some(&global_path(&global)), None, &Overrides::default());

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

    let error = SortConfig::load_with_global(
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
        SortConfig::load_with_global(Some(&global_path(&global)), None, &Overrides::default());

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
            max_depth: Some(4),
            branch_depth: Some(2),
            branch_margin: Some(0.25),
        },
        search: SearchTable {
            model: None,
            limit: Some(30),
            hybrid_weight: Some(0.6),
            auto_update: Some(AutoUpdateMode::Debounced),
            debounce_secs: Some(45),
            default_chunk_size: Some(1500),
            default_dimensions: Some(512),
        },
    };
    saved.save_to(&path).unwrap();
    assert_eq!(GlobalConfig::load_from(&path).unwrap(), saved);
    let content = fs::read_to_string(&path).unwrap();
    for section in [
        "[providers.lmstudio]",
        "[models.d1]",
        "[sorting]",
        "branch_depth = 2",
        "[search]",
        "limit = 30",
    ] {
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
fn an_unbounded_depth_or_sample_count_is_rejected() {
    let global = config_file(
        "unbounded",
        "[providers.lmstudio]\nkind = \"systemone\"\nbase_url = \"http://localhost:1234/v1\"\n\n\
         [models.d1]\nprovider = \"lmstudio\"\nmodel_id = \"d1-2b\"\ntype = \"decision\"\n\n\
         [sorting]\nmodel = \"d1\"\nmax_depth = 9999\n",
        false,
    );

    let error =
        SortConfig::load_with_global(Some(&global_path(&global)), None, &Overrides::default());

    assert!(error.is_err());
    let _ = fs::remove_dir_all(global);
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

#[test]
fn search_config_loads_without_model_and_resolves_when_set() {
    let global = config_file(
        "search-resolve",
        "[providers.local]\nkind = \"openai\"\nbase_url = \"http://localhost:1234/v1\"\n\n\
         [models.nomic]\nprovider = \"local\"\nmodel_id = \"nomic-embed-text\"\ntype = \"embedding\"\n\n\
         [search]\nmodel = \"nomic\"\nlimit = 40\nhybrid_weight = 0.75\n",
        false,
    );

    let config = SearchConfig::load_with_global(
        Some(&global_path(&global)),
        None,
        &SearchOverrides::default(),
    )
    .unwrap();
    assert_eq!(config.require_model().unwrap().model_id, "nomic-embed-text");
    assert_eq!(config.settings.limit, 40);
    assert!((config.settings.hybrid_weight - 0.75).abs() < f64::EPSILON);

    let empty = config_file("search-empty", "", false);
    let no_model = SearchConfig::load_with_global(
        Some(&global_path(&empty)),
        None,
        &SearchOverrides::default(),
    )
    .unwrap();
    assert!(no_model.model.is_none());
    assert!(no_model.require_model().is_err());
    assert_eq!(no_model.settings.limit, DEFAULT_SEARCH_LIMIT);

    let _ = fs::remove_dir_all(global);
    let _ = fs::remove_dir_all(empty);
}

#[test]
fn renaming_and_removing_search_model_is_tracked_by_registry() {
    let mut config = GlobalConfig::default();
    config
        .put_provider(
            None,
            "local",
            Provider {
                kind: ApiKind::OpenAi,
                base_url: "http://localhost:1234/v1".to_string(),
            },
        )
        .unwrap();
    config
        .put_model(
            None,
            "embed",
            Model {
                provider: "local".to_string(),
                model_id: "nomic".to_string(),
                capability: Capability::Embedding,
            },
        )
        .unwrap();
    config.set_search_model(Some("embed")).unwrap();
    assert!(config.remove_model("embed").is_err());

    config
        .put_model(
            Some("embed"),
            "nomic-local",
            Model {
                provider: "local".to_string(),
                model_id: "nomic".to_string(),
                capability: Capability::Embedding,
            },
        )
        .unwrap();
    assert_eq!(config.search.model.as_deref(), Some("nomic-local"));

    config.set_search_model(None).unwrap();
    config.remove_model("nomic-local").unwrap();
}
