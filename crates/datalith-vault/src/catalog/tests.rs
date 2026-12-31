use std::path::PathBuf;

use super::sync::reconcile_paths;
use super::*;
use datalith_core::file_types::{FileTypeCapabilities, RegisteredFileTypes};

fn searched_paths(hits: Vec<SearchHit>) -> Vec<PathBuf> {
    hits.into_iter().map(|hit| hit.path).collect()
}

#[test]
fn changed_paths_reconcile_catalog_and_search_index() {
    let root = std::env::temp_dir().join(format!("datalith-catalog-notify-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let file_types = RegisteredFileTypes::new([(
        "md".into(),
        FileTypeCapabilities {
            text_search: true,
            wiki_links: true,
            yaml_frontmatter: true,
        },
    )]);
    let catalog = VaultCatalog::open(&root, file_types).unwrap();
    let events = catalog.events();
    catalog.wait_until_ready(std::time::Duration::from_secs(5));
    while events.try_recv().is_ok() {}
    let path = root.join("Observed.md");

    std::fs::write(&path, "distinctive watcher content").unwrap();
    reconcile_paths(&catalog.inner, vec![path.clone()]);

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    let event = loop {
        if let Ok(event) = events.recv_timeout(std::time::Duration::from_millis(50)) {
            break event;
        }
        assert!(
            std::time::Instant::now() <= deadline,
            "catalog did not publish a reconcile event within 5s"
        );
    };
    assert!(event.structure_changed);
    assert!(catalog.paths().contains(&path));
    assert_eq!(catalog.resolve("Observed"), Some(path.clone()));
    let hits = catalog.search("distinctive watcher");
    assert!(
        hits.iter().any(|hit| {
            hit.snippet.contains("distinctive watcher") && !hit.highlights.is_empty()
        })
    );
    assert_eq!(searched_paths(hits), vec![path]);
    drop(catalog);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn directory_observation_publishes_only_tracked_files() {
    let root = std::env::temp_dir().join(format!(
        "datalith-catalog-observed-paths-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&root);
    let folder = root.join("folder");
    std::fs::create_dir_all(&folder).unwrap();
    let tracked = folder.join("Tracked.md");
    let hidden_tracked = folder.join(".Hidden.md");
    std::fs::write(&tracked, "tracked").unwrap();
    std::fs::write(&hidden_tracked, "hidden but tracked").unwrap();
    std::fs::write(folder.join("Ignored.txt"), "ignored").unwrap();
    let file_types = RegisteredFileTypes::new([(
        "md".into(),
        FileTypeCapabilities {
            text_search: true,
            wiki_links: true,
            yaml_frontmatter: true,
        },
    )]);
    let catalog = VaultCatalog::open(&root, file_types).unwrap();
    let events = catalog.events();
    catalog.wait_until_ready(std::time::Duration::from_secs(5));
    while events.try_recv().is_ok() {}
    assert!(catalog.search("hidden").is_empty());
    assert_eq!(catalog.paths(), vec![tracked]);
    reconcile_paths(&catalog.inner, vec![hidden_tracked]);
    assert!(catalog.search("hidden").is_empty());

    let added = folder.join("New.md");
    std::fs::write(&added, "new tracked content").unwrap();
    reconcile_paths(&catalog.inner, vec![folder]);

    let event = events
        .recv_timeout(std::time::Duration::from_secs(1))
        .unwrap();
    assert_eq!(event.paths, vec![added]);
    assert!(event.structure_changed);
    drop(catalog);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn cached_documents_are_visible_without_exposing_old_hidden_entries_before_the_scan() {
    let root = std::env::temp_dir().join(format!(".cached-{:032x}", rand::random::<u128>()));
    let hidden = root.join(".private/Secret.md");
    let orphan = root.join(".orphan.md");
    let visible = root.join("Visible.md");
    let source = root.join("Source.md");
    std::fs::create_dir_all(hidden.parent().unwrap()).unwrap();
    std::fs::write(&hidden, "privateword [[Visible]]").unwrap();
    std::fs::write(&orphan, "privateword").unwrap();
    std::fs::write(&visible, "publicword").unwrap();
    std::fs::write(&source, "[[Visible]] [[Secret]]").unwrap();

    let types = datalith_core::file_types::registered_file_types();
    let paths = [visible.clone(), source.clone(), hidden];
    let db = pollster::block_on(CatalogDatabase::open(&root)).unwrap();
    pollster::block_on(db.synchronize(&[], &paths, &types)).unwrap();
    drop(db);
    let search = SearchEngine::open_existing(&root, types.clone()).unwrap();
    search
        .indexer
        .apply(&[], &[paths.as_slice(), &[orphan]].concat())
        .unwrap();

    let (catalog, _) = VaultCatalog::open_cached(&root, types).unwrap();
    assert_eq!(catalog.state(), CatalogState::Syncing);
    assert_eq!(search.search("privateword", 10).len(), 2);
    assert_eq!(catalog.paths(), vec![source.clone(), visible.clone()]);
    assert_eq!(
        searched_paths(catalog.search("publicword")),
        vec![visible.clone()]
    );
    assert!(catalog.search("privateword").is_empty());
    assert_eq!(catalog.resolve("Visible"), Some(visible.clone()));
    assert_eq!(catalog.resolve("Secret"), None);
    assert_eq!(catalog.suggest_wiki_links("Vis", None, 10).len(), 1);
    assert_eq!(catalog.suggest_wiki_links("Secret", None, 10), []);
    let links = catalog.backlinks_under(&visible).unwrap();
    assert_eq!(links.len(), 1);
    assert_eq!(links[0].source, source);
    assert!(catalog.document_stats().is_err());
    *catalog.inner.state.lock().unwrap() = CatalogState::Failed;
    assert!(catalog.document_stats().is_err());
    drop(catalog);

    let catalog =
        VaultCatalog::open(&root, datalith_core::file_types::registered_file_types()).unwrap();
    catalog.wait_until_ready(std::time::Duration::from_secs(5));
    assert_eq!(catalog.state(), CatalogState::Ready);
    assert!(search.search("privateword", 10).is_empty());
    assert_eq!(searched_paths(catalog.search("publicword")), vec![visible]);
    drop(search);
    drop(catalog);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn hidden_directories_stay_out_of_catalog_queries_and_folder_events() {
    let root = std::env::temp_dir().join(format!(".vault-{:032x}", rand::random::<u128>()));
    let hidden = root.join("Folder/.private");
    let secret = hidden.join("Secret.md");
    let visible = root.join("A.B.md");
    std::fs::create_dir_all(&hidden).unwrap();
    std::fs::write(&secret, "privateword").unwrap();
    std::fs::write(&visible, "[[Secret]]").unwrap();
    let catalog =
        VaultCatalog::open(&root, datalith_core::file_types::registered_file_types()).unwrap();
    catalog.wait_until_ready(std::time::Duration::from_secs(5));
    reconcile_paths(&catalog.inner, vec![hidden.clone(), secret]);
    assert_eq!(catalog.paths(), vec![visible.clone()]);
    assert_eq!(catalog.suggest_wiki_links("Secret", None, 10), []);
    assert!(catalog.resolve("Secret").is_none());
    assert!(catalog.searchable_files(&hidden, None).is_err());
    let public = root.join("Folder/Public");
    std::fs::rename(&hidden, &public).unwrap();
    reconcile_paths(&catalog.inner, vec![hidden.clone(), public.clone()]);
    assert_eq!(catalog.resolve("Secret"), Some(public.join("Secret.md")));
    std::fs::rename(&public, &hidden).unwrap();
    reconcile_paths(&catalog.inner, vec![public, hidden]);
    assert!(catalog.search("privateword").is_empty());
    assert_eq!(catalog.paths(), vec![visible]);
    drop(catalog);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn embedded_vault_is_catalogued_and_searchable_without_materialization() {
    let root = crate::testing::DOCUMENTATION.root();
    let file_types = RegisteredFileTypes::new([(
        "md".into(),
        FileTypeCapabilities {
            text_search: true,
            wiki_links: true,
            yaml_frontmatter: true,
        },
    )]);
    let catalog = VaultCatalog::open(&root, file_types).unwrap();
    catalog.wait_until_ready(std::time::Duration::from_secs(5));

    let welcome = root.join("Welcome.md");
    assert_eq!(catalog.state(), CatalogState::Ready);
    assert!(catalog.paths().contains(&welcome));
    assert!(searched_paths(catalog.search("Datalith")).contains(&welcome));
    assert_eq!(catalog.resolve("Basics"), Some(root.join("Basics.md")));
    let base = pollster::block_on(catalog.query_base(BaseQuery {
        filters: datalith_core::filter::Filter::MatchAll,
        formulas: std::collections::BTreeMap::default(),
        projections: vec!["category".into()],
        sort: Vec::new(),
        group_by: None,
        summaries: Vec::new(),
        classes: Vec::new(),
        limit: Some(100),
    }))
    .unwrap();
    let welcome_row = base
        .documents
        .iter()
        .find(|document| document.path == welcome)
        .expect("Base query includes embedded Welcome metadata");
    assert_eq!(welcome_row.values, vec![serde_json::json!("welcome")]);
    assert!(!root.exists());

    drop(catalog);
    let cache = crate::environment::vault_dir(&root).unwrap();
    let test_cache_root = cache.parent().unwrap().parent().unwrap();
    let _ = std::fs::remove_dir_all(test_cache_root);
}

#[test]
fn document_stats_fail_until_the_catalog_is_ready() {
    let root = std::env::temp_dir().join(format!(
        "datalith-catalog-stats-{:032x}",
        rand::random::<u128>()
    ));
    std::fs::create_dir(&root).unwrap();
    std::fs::write(root.join("Note.md"), "text").unwrap();
    let catalog =
        VaultCatalog::open(&root, datalith_core::file_types::registered_file_types()).unwrap();
    catalog.wait_until_ready(std::time::Duration::from_secs(5));
    assert_eq!(catalog.document_stats().unwrap().len(), 1);

    *catalog.inner.state.lock().unwrap() = CatalogState::Failed;
    assert_eq!(catalog.document_stats().unwrap().len(), 1);
    *catalog.inner.state.lock().unwrap() = CatalogState::Syncing;
    assert!(catalog.document_stats().is_err());

    drop(catalog);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn has_searchable_files_or_is_empty_errors_on_missing_folder() {
    let root = std::env::temp_dir().join(format!(
        "datalith-catalog-missing-{:032x}",
        rand::random::<u128>()
    ));
    std::fs::create_dir_all(&root).unwrap();
    let catalog = VaultCatalog::open(&root, RegisteredFileTypes::new([])).unwrap();
    catalog.wait_until_ready(std::time::Duration::from_secs(5));

    let missing = root.join("DoesNotExist");
    assert!(
        catalog
            .has_searchable_files_or_is_empty(&missing, Some(4))
            .is_err()
    );

    drop(catalog);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn searchable_files_and_child_dirs_keep_prefix_and_guard_symlinks() {
    let root = std::env::temp_dir().join(format!(
        "datalith-catalog-symlinks-{:032x}",
        rand::random::<u128>()
    ));
    let outside = std::env::temp_dir().join(format!(
        "datalith-catalog-outside-{:032x}",
        rand::random::<u128>()
    ));
    std::fs::create_dir_all(root.join("sub")).unwrap();
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(root.join("sub/Note.md"), "inside").unwrap();
    std::fs::write(outside.join("Secret.md"), "outside").unwrap();

    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        // Cycle inside the vault: sub/loop -> root
        symlink(&root, root.join("sub/loop")).unwrap();
        // Symlinked dir and file escaping the vault
        symlink(&outside, root.join("escape_dir")).unwrap();
        symlink(outside.join("Secret.md"), root.join("escape.md")).unwrap();
    }

    let file_types = RegisteredFileTypes::new([(
        "md".into(),
        FileTypeCapabilities {
            text_search: true,
            wiki_links: true,
            yaml_frontmatter: true,
        },
    )]);
    let catalog = VaultCatalog::open(&root, file_types).unwrap();
    catalog.wait_until_ready(std::time::Duration::from_secs(5));

    let dirs = catalog.child_dirs(&root).unwrap();
    assert_eq!(dirs, vec![root.join("sub")]);

    // Unbounded recursion must terminate despite the symlink loop and exclude escapes.
    let files = catalog.searchable_files(&root, None).unwrap();
    assert_eq!(files, vec![root.join("sub/Note.md")]);
    assert!(
        catalog
            .has_searchable_files_or_is_empty(&root, None)
            .unwrap()
    );

    drop(catalog);
    let _ = std::fs::remove_dir_all(root);
    let _ = std::fs::remove_dir_all(outside);
}
