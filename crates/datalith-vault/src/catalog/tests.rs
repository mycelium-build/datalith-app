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
fn files_created_between_the_initial_inventory_and_search_commit_are_observed() {
    use std::time::{Duration, Instant};

    let root =
        std::env::temp_dir().join(format!("datalith-initial-watch-{}", rand::random::<u64>()));
    std::fs::create_dir(&root).unwrap();
    let first = root.join("First.md");
    std::fs::write(&first, "initial content").unwrap();
    let catalog =
        VaultCatalog::open(&root, datalith_core::file_types::registered_file_types()).unwrap();
    let events = catalog.events();
    // Hold the search commit while the initial inventory is written to SQL.
    let search = catalog.inner.search.lock().unwrap();
    let limit = Duration::from_secs(5);
    let start = Instant::now();
    while !catalog.paths().contains(&first) {
        assert!(start.elapsed() < limit, "initial inventory was not stored");
        std::thread::sleep(Duration::from_millis(10));
    }
    let arrival = root.join("Arrival.md");
    std::fs::write(&arrival, "watercolour").unwrap();
    drop(search);

    let start = Instant::now();
    loop {
        let event = events
            .recv_timeout(limit.saturating_sub(start.elapsed()))
            .expect("missing change after the initial inventory");
        if event.paths.contains(&arrival) {
            break;
        }
    }
    assert!(catalog.paths().contains(&arrival));
    assert_eq!(searched_paths(catalog.search("watercolour")), vec![arrival]);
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
    assert_eq!(
        searched_paths(catalog.search("hidden")),
        vec![hidden_tracked]
    );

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
