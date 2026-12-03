use super::*;
use datalith_vault::environment;
use provider::Adapter;
use std::sync::{OnceLock, mpsc};
use std::time::Duration;

static CACHE: OnceLock<PathBuf> = OnceLock::new();

/// The vault environment the app gets from the core (`datalith_native_core::vault`), for the
/// tests' own catalogs.
fn init(cache_dir: String) {
    CACHE.get_or_init(|| PathBuf::from(cache_dir));
    environment::init(environment::VaultEnvironment {
        embedded_vaults: &[],
        channel_directory: None,
        app_data_dir: || CACHE.get().cloned().unwrap_or_default(),
    });
}

/// Fixture set-up the app now does through the core (S1A deleted these exports): a provider vault
/// opened as the core opens a grant, and files created through it.
impl Vault {
    fn open(
        grant_id: String,
        provider: Box<dyn DocumentProvider>,
        cache_dir: String,
    ) -> Result<Arc<Self>> {
        init(cache_dir);
        let key = datalith_vault::draft::storage_key(grant_id.as_bytes());
        let mount = Mount::new(&key, Arc::new(Adapter(provider))).map_err(FfiError::from_error)?;
        Self::open_root(mount.root().to_owned(), Some(mount))
    }
    fn create_note(&self, path: &str) -> Result<()> {
        let path = self.path(path)?;
        let content = if FileKind::for_path(&path) == Some(FileKind::Base) {
            datalith_vault::file_ops::NEW_BASE_CONTENT
        } else {
            ""
        };
        source::save_version(&path, None, content.as_bytes()).map_err(FfiError::from_error)?;
        self.catalog.refresh_paths(vec![path]);
        Ok(())
    }
    fn create_folder(&self, path: &str) -> Result<()> {
        let path = self.path(path)?;
        source::create_dir(&path).map_err(FfiError::from_error)?;
        self.catalog.refresh_paths(vec![path]);
        Ok(())
    }
}

/// The cache directory every test gives the FFI. `init` keeps the first one it receives for the
/// whole process (`CACHE`), with every provider index and database under it, so a per-test
/// directory would be deleted under the other tests when the first test to open a vault ends: their
/// searches then read a deleted tantivy index. Like the vault's own test environment, it is named
/// after the process and left in the temporary directory.
fn cache_dir() -> String {
    static DIR: LazyLock<PathBuf> = LazyLock::new(|| {
        let dir =
            std::env::temp_dir().join(format!("datalith-android-ffi-cache-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    });
    name(&DIR)
}

/// An opaque grant served by host callbacks, using ordinary files only on the provider side.
struct Folder(PathBuf);
impl DocumentProvider for Folder {
    fn list(&self, directory: String) -> Result<Vec<String>> {
        std::fs::read_dir(self.0.join(directory))
            .map_err(FfiError::from_error)?
            .map(|entry| {
                entry
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .map_err(FfiError::from_error)
            })
            .collect()
    }
    fn is_directory(&self, path: String) -> Result<bool> {
        std::fs::metadata(self.0.join(path))
            .map(|m| m.is_dir())
            .map_err(FfiError::from_error)
    }
    fn read(&self, path: String) -> Result<Vec<u8>> {
        std::fs::read(self.0.join(path)).map_err(FfiError::from_error)
    }
    fn attributes(&self, path: String) -> Result<Metadata> {
        let attr = source::attributes(&self.0.join(path)).map_err(FfiError::from_error)?;
        Ok(Metadata {
            size: attr.size,
            modified_ns: attr.modified_ns,
        })
    }
    fn save(&self, path: String, expected: Option<Vec<u8>>, content: Vec<u8>) -> Result<()> {
        source::save_version(&self.0.join(path), expected.as_deref(), &content)
            .map_err(FfiError::from_error)
    }
    fn mkdir(&self, path: String) -> Result<()> {
        source::create_dir(&self.0.join(path)).map_err(FfiError::from_error)
    }
    fn rename(&self, from: String, to: String) -> Result<()> {
        source::rename(&self.0.join(from), &self.0.join(to)).map_err(FfiError::from_error)
    }
}
/// A search hit, as the core lists it (search moved to the core in S4C).
struct Hit {
    path: String,
    score: f32,
    excerpt: String,
    highlights: Vec<std::ops::Range<usize>>,
}

/// The catalog's ranked hits for `query`, vault-relative, nothing under 3 bytes.
fn search(vault: &Vault, query: &str) -> Result<Vec<Hit>> {
    vault.await_index()?;
    let Some(query) = datalith_vault::search::presentation::searchable(query) else {
        return Ok(Vec::new());
    };
    Ok(vault
        .catalog
        .search(query)
        .into_iter()
        .map(|hit| Hit {
            path: vault.relative(&hit.path),
            score: hit.score,
            excerpt: hit.snippet,
            highlights: hit.highlights,
        })
        .collect())
}

struct Changes(mpsc::Sender<Vec<String>>);
impl ChangeListener for Changes {
    fn changed(&self, paths: Vec<String>, _: bool) {
        let _ = self.0.send(paths);
    }
}

#[test]
fn search_and_edit_sample_vault_over_host_callbacks() {
    let dir = tempfile::tempdir().unwrap();
    let sample = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../docs/vault");
    for entry in std::fs::read_dir(sample).unwrap().flatten() {
        if entry.path().is_file() {
            std::fs::copy(entry.path(), dir.path().join(entry.file_name())).unwrap();
        }
    }
    let vault = Vault::open(
        "content://documents/tree/sample".into(),
        Box::new(Folder(dir.path().into())),
        cache_dir(),
    )
    .unwrap();
    vault.catalog.wait_until_ready(Duration::from_secs(30));
    let found = search(&vault, "search").unwrap();
    assert!(found.windows(2).all(|p| p[0].score >= p[1].score));
    assert!(
        found
            .iter()
            .any(|h| h.path == "Search.md" && !h.excerpt.is_empty() && !h.highlights.is_empty())
    );
    assert!(search(&vault, " ab ").unwrap().is_empty());
    assert_eq!(vault.resolve("Search").as_deref(), Some("Search.md"));
    let welcome = vault.read("Welcome.md").unwrap();
    assert!(
        vault
            .render_markdown(&welcome)
            .iter()
            .flat_map(|b| &b.spans)
            .any(|s| s.wiki_target.as_deref() == Some("Search") && s.resolved)
    );
    // Restoring a note must also restore its rank, even with an existing SAF index.
    let modified = format!("{welcome}\nsearch search search");
    vault.write("Welcome.md", &welcome, &modified).unwrap();
    vault.write("Welcome.md", &modified, &welcome).unwrap();
    let scores = |hits: Vec<Hit>| {
        hits.into_iter()
            .map(|h| (h.path, h.score))
            .collect::<Vec<_>>()
    };
    assert_eq!(scores(search(&vault, "search").unwrap()), scores(found));
    let (tx, rx) = mpsc::channel();
    vault.events(Box::new(Changes(tx))).unwrap();
    vault.create_folder("Notes").unwrap();
    vault.create_note("Notes/New.md").unwrap();
    vault.write("Notes/New.md", "", "observatory").unwrap();
    assert_eq!(vault.read("Notes/New.md").unwrap(), "observatory");
    assert!(vault.write("Notes/New.md", "", "stale edit").is_err());
    vault.create_note("Notes/A # B.md").unwrap();
    assert_eq!(
        vault
            .resolve_href("Notes/New.md", "./A%20%23%20B.md#heading")
            .unwrap()
            .as_deref(),
        Some("Notes/A # B.md")
    );
    assert!(
        vault
            .resolve_href("Notes/New.md", "../../outside.md")
            .is_err()
    );
    assert_eq!(
        vault
            .resolve_href("Notes/New.md", "https://example.org/a%20b")
            .unwrap(),
        None
    );
    assert!(source::is_file(&vault.path("Notes/New.md").unwrap()));
    assert!(
        search(&vault, "observatory")
            .unwrap()
            .iter()
            .any(|h| h.path == "Notes/New.md")
    );
    assert!(
        rx.recv_timeout(Duration::from_secs(5))
            .unwrap()
            .contains(&"Notes/New.md".to_string())
    );
    let tour = vault.read("Tour.todotxt").unwrap();
    let added = todo::edit_todo(
        &tour,
        None,
        todo::TodoEdit::Add {
            text: "androidtourfixture".into(),
        },
    )
    .unwrap();
    vault.write("Tour.todotxt", &tour, &added.text).unwrap();
    assert_eq!(
        std::fs::read_to_string(dir.path().join("Tour.todotxt")).unwrap(),
        added.text
    );
    assert!(
        search(&vault, "androidtourfixture")
            .unwrap()
            .iter()
            .any(|h| h.path == "Tour.todotxt")
    );
}

#[test]
fn first_query_reconciles_provider_content_after_open_and_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let open = || {
        Vault::open(
            name(dir.path()),
            Box::new(Folder(dir.path().into())),
            cache_dir(),
        )
        .unwrap()
    };
    let path = dir.path().join("Neutral.md");
    std::fs::write(&path, "violet").unwrap();
    {
        let vault = open();
        assert_eq!(search(&vault, "violet").unwrap()[0].path, "Neutral.md");
    }
    std::fs::write(&path, "orange").unwrap();
    std::fs::write(dir.path().join("Another.md"), "orange").unwrap();
    let reopened = open();
    assert_eq!(search(&reopened, "orange").unwrap().len(), 2);
    assert!(search(&reopened, "violet").unwrap().is_empty());
}

#[test]
fn image_embeds_resolve_sibling_root_and_wiki_paths() {
    let dir = tempfile::tempdir().unwrap();
    let folders = ["notes", "covers"];
    for folder in folders {
        std::fs::create_dir(dir.path().join(folder)).unwrap();
    }
    for path in ["notes/A.md", "notes/My Cover.png", "covers/Root Cover.png"] {
        std::fs::write(dir.path().join(path), "").unwrap();
    }
    let vault = Vault::open(
        name(dir.path()),
        Box::new(Folder(dir.path().into())),
        cache_dir(),
    )
    .unwrap();
    for (markup, expected) in [
        ("![sibling](My%20Cover.png)", "notes/My Cover.png"),
        ("![sibling](<My Cover.png>)", "notes/My Cover.png"),
        ("![root](covers/Root%20Cover.png)", "covers/Root Cover.png"),
        ("![[Root Cover.png|cover]]", "covers/Root Cover.png"),
    ] {
        let blocks = markdown::render(markup);
        let target = blocks[0].image_path.as_deref().unwrap();
        assert_eq!(
            vault
                .resolve_image("notes/A.md", target)
                .unwrap()
                .as_deref(),
            Some(expected)
        );
    }
    assert!(
        vault
            .resolve_image("notes/A.md", "../../escape.png")
            .unwrap()
            .is_none()
    );
}

fn copy_tree(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

#[test]
fn library_groups_match_shipped_and_capture_vaults() {
    let dir = tempfile::tempdir().unwrap();
    let sample = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../docs/vault/examples/bases");
    let base = dir.path().join("examples/bases");
    copy_tree(&sample, &base);
    let vault = Vault::open_root(dir.path().into(), None).unwrap();
    vault.catalog.wait_until_ready(Duration::from_secs(30));
    let path = "examples/bases/Library.base";
    let query = || pollster::block_on(vault.query_view(path, "Library by status")).unwrap();
    let average = |s: &[BaseAggregate]| {
        s.iter()
            .find(|a| a.operation == "roundedAverage")
            .unwrap()
            .value
            .clone()
    };
    let groups = |p: &BasePage| {
        p.groups
            .iter()
            .map(|g| (g.heading.clone().unwrap(), g.count, average(&g.aggregates)))
            .collect::<Vec<_>>()
    };
    let page = query();
    assert_eq!(
        groups(&page),
        vec![
            ("backlog".into(), 1, "0".into()),
            ("done".into(), 3, "4".into()),
            ("reading".into(), 2, "4.5".into())
        ]
    );
    assert_eq!(average(&page.footer), "3.5");
    let gallery = pollster::block_on(vault.query_view(path, "Covers")).unwrap();
    assert_eq!(
        gallery.groups[0]
            .rows
            .iter()
            .filter(|r| r.cover.is_some())
            .count(),
        5
    );
    let board = || pollster::block_on(vault.query_view(path, "Reading board")).unwrap();
    let counts = || {
        board()
            .groups
            .into_iter()
            .map(|g| g.count)
            .collect::<Vec<_>>()
    };
    assert_eq!(counts(), [1, 3, 2]);
    let deep_work = "examples/bases/notes/projects/Deep Work.md";
    for (status, expected) in [("backlog", [2, 2, 2]), ("done", [1, 3, 2])] {
        let group = board()
            .groups
            .into_iter()
            .find(|g| g.heading.as_deref() == Some(status))
            .unwrap();
        vault
            .set_cell(
                deep_work,
                "status",
                CellType::GroupValue,
                &group.value_json,
                vec![],
            )
            .unwrap();
        assert_eq!(counts(), expected);
    }
    let field = "examples/bases/notes/projects/Field Examples.md";
    vault.create_note(field).unwrap();
    vault
        .write(
            field,
            "",
            "---\ntitle: Field Examples\nstatus: reading\nrating: 9\n---\n",
        )
        .unwrap();
    let capture = query();
    assert_eq!(groups(&capture)[2], ("reading".into(), 3, "6".into()));
    assert_eq!(average(&capture.footer), "4.29");
    let created = vault
        .create_card(path, "Reading board", "status", r#""reading""#, "New book")
        .unwrap();
    assert_eq!(created, "examples/bases/notes/New book.md");
    assert_eq!(counts(), [1, 3, 4]);
}

#[test]
fn base_cells_round_trip_and_invalid_yaml_keeps_its_location() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::open(
        "content://documents/tree/base-cells".into(),
        Box::new(Folder(dir.path().into())),
        cache_dir(),
    )
    .unwrap();
    let path = "Types.base";
    vault.create_note(path).unwrap();
    let original = vault.read(path).unwrap();
    let definition = "filters: 'file.name == \"Sample\"'\nformulas:\n  score: rating * 2\nviews:\n  - type: table\n    name: Fields\n    order: [file.name, title, rating, date, checked, genres, link, formula.score]\n";
    vault.write(path, &original, definition).unwrap();
    vault.create_note("Sample.md").unwrap();
    vault.write("Sample.md","","---\ntitle: A\nrating: 0\ndate: 2026-02-01\nchecked: false\ngenres: [a]\nlink: '[[A]]'\n---\nBody").unwrap();
    for (key, kind, input, items) in [
        ("title", CellType::Text, "B", vec![]),
        ("rating", CellType::Number, "3.75", vec![]),
        ("date", CellType::Date, "2026-02-28", vec![]),
        ("checked", CellType::Boolean, "true", vec![]),
        (
            "genres",
            CellType::List,
            "",
            vec![
                BaseListItem {
                    text: "a".into(),
                    json: false,
                },
                BaseListItem {
                    text: "new".into(),
                    json: false,
                },
                BaseListItem {
                    text: "7".into(),
                    json: true,
                },
            ],
        ),
        ("link", CellType::Link, "[[B]]", vec![]),
    ] {
        vault
            .set_cell("Sample.md", key, kind, input, items)
            .unwrap();
    }
    let page = pollster::block_on(vault.query_view(path, "Fields")).unwrap();
    let row = &page.groups[0].rows[0];
    assert_eq!(
        row.cells
            .iter()
            .skip(1)
            .map(|c| (c.kind, c.text.as_str()))
            .collect::<Vec<_>>(),
        vec![
            (CellType::Text, "B"),
            (CellType::Number, "3.75"),
            (CellType::Date, "2026-02-28"),
            (CellType::Boolean, "true"),
            (CellType::List, "a, new, 7"),
            (CellType::Link, "[[B]]"),
            (CellType::Computed, "7.5")
        ]
    );
    assert!(!row.cells[7].editable);
    let before = vault.read("Sample.md").unwrap();
    assert!(before.ends_with("\n---\nBody"));
    for (key, kind, input) in [
        ("rating", CellType::Number, "NaN"),
        ("date", CellType::Date, "2026-02-30"),
        ("checked", CellType::Boolean, "yes"),
        ("formula.score", CellType::Number, "10"),
    ] {
        assert!(
            vault
                .set_cell("Sample.md", key, kind, input, vec![])
                .is_err()
        );
    }
    assert_eq!(vault.read("Sample.md").unwrap(), before);
    vault.write(path, definition, "views: [\n").unwrap();
    let err = vault.open_base(path).err().unwrap().to_string();
    assert!(err.contains("line ") && err.contains("column "), "{err}");
    assert_eq!(vault.read(path).unwrap(), "views: [\n");
}

#[test]
fn kanban_moves_and_creates_typed_cards_in_the_filtered_folder() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::open(
        "content://documents/tree/kanban".into(),
        Box::new(Folder(dir.path().into())),
        cache_dir(),
    )
    .unwrap();
    vault.create_folder("Boards").unwrap();
    vault.create_folder("Notes").unwrap();
    let base = "Boards/Work.base";
    vault.create_note(base).unwrap();
    let yaml = r#"filters: 'file.inFolder("Notes")'
views:
  - type: kanban
    name: Board
    groupBy: {property: note.ready}
    order: [file.name]
    summaries: {rating: Sum}
"#;
    vault.write(base, &vault.read(base).unwrap(), yaml).unwrap();
    for (name, value) in [("First", "false"), ("Second", "true"), ("Empty", "null")] {
        let path = format!("Notes/{name}.md");
        vault.create_note(&path).unwrap();
        vault
            .write(
                &path,
                "",
                &format!("---\nready: {value}\nrating: 2\n---\nBody"),
            )
            .unwrap();
    }
    let board = || pollster::block_on(vault.query_view(base, "Board")).unwrap();
    let page = board();
    assert_eq!(page.footer[0].value, "6");
    assert_eq!(page.group_property.as_deref(), Some("note.ready"));
    let target = page
        .groups
        .iter()
        .find(|g| g.rows[0].path.ends_with("/Second.md"))
        .unwrap();
    assert_eq!(target.value_json, "true");
    let row = "Notes/First.md";
    vault
        .set_cell(
            row,
            "note.ready",
            CellType::GroupValue,
            &target.value_json,
            vec![],
        )
        .unwrap();
    let source = vault.read(row).unwrap();
    assert!(source.contains("ready: true") && source.ends_with("---\nBody"));
    assert_eq!(
        board()
            .groups
            .iter()
            .find(|g| g.value_json == "true")
            .unwrap()
            .count,
        2
    );
    vault
        .set_cell(row, "note.ready", CellType::GroupValue, "null", vec![])
        .unwrap();
    assert!(!vault.read(row).unwrap().contains("ready:"));

    let title = "Book: \"A\"";
    let created = vault
        .create_card(base, "Board", "note.ready", "true", title)
        .unwrap();
    assert_eq!(created, format!("Notes/{title}.md"));
    let source = vault.read(&created).unwrap();
    let props: serde_json::Value = yaml_serde::from_str(
        source
            .strip_prefix("---\n")
            .unwrap()
            .strip_suffix("---\n")
            .unwrap(),
    )
    .unwrap();
    assert_eq!(props, serde_json::json!({"ready": true, "title": title}));
    assert_eq!(
        board()
            .groups
            .iter()
            .find(|g| g.value_json == "true")
            .unwrap()
            .count,
        2
    );
    assert!(
        vault
            .create_card(base, "Board", "note.ready", "false", title)
            .is_err()
    );
    assert_eq!(vault.read(&created).unwrap(), source);
    assert!(
        vault
            .create_card(base, "Board", "note.ready", "true", "../outside")
            .is_err()
    );
    let local = yaml.replace("filters: 'file.inFolder(\"Notes\")'", "");
    vault.write(base, yaml, &local).unwrap();
    assert_eq!(
        vault
            .create_card(base, "Board", "note.ready", "null", "Local")
            .unwrap(),
        "Boards/Local.md"
    );
}

#[test]
fn overview_wiki_graph() {
    let dir = tempfile::tempdir().unwrap();
    let sample = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../docs/vault");
    copy_tree(&sample, dir.path());
    let vault = Vault::open_root(dir.path().into(), None).unwrap();
    vault.catalog.wait_until_ready(Duration::from_secs(30));
    let page = pollster::block_on(vault.graph("Overview.base", "Wiki")).unwrap();
    let graph = page.model;
    assert_eq!(graph.physics.link_distance, 128.0);
    let at = GraphPoint { x: 100.0, y: -75.0 };
    let pinned = page.layout.advance(Some(0), Some(at));
    assert_eq!((pinned.positions[0].x, pinned.positions[0].y), (at.x, at.y));
    let released = page.layout.advance(None, None);
    assert!(!released.settled);
    assert_ne!(
        (released.positions[0].x, released.positions[0].y),
        (at.x, at.y)
    );
    assert_eq!((graph.nodes.len(), graph.edges.len()), (31, 50));
    let node = |path| graph.nodes.iter().find(|n| n.path == path).unwrap();
    let welcome = node("Welcome.md");
    assert!(vault.read(&welcome.path).unwrap().contains("[[Search]]"));
    for (path, class) in [
        ("Welcome.md", "Welcome"),
        ("Search.md", "Guides"),
        ("Shortcuts.md", "References"),
        ("formats/Properties.md", "Formats"),
    ] {
        let color = graph
            .legend
            .iter()
            .find(|entry| entry.name == class)
            .unwrap()
            .color;
        assert!(color.is_some());
        assert_eq!(node(path).color, color);
    }
    assert!(node("examples/bases/Library.base").orphan);
    assert!(node("formats/bases/Overview.md").radius > node("formats/Properties.md").radius);
    assert!(node("formats/Properties.md").radius > node("formats/Markdown.md").radius);
    assert!(node("formats/Markdown.md").radius > node("formats/bases/Table.md").radius);
    assert!(
        graph
            .edges
            .iter()
            .any(|e| graph.nodes[e.source as usize].path == welcome.path
                && graph.nodes[e.target as usize].path == "Search.md")
    );
    assert_eq!(
        graph
            .legend
            .iter()
            .map(|l| l.name.as_str())
            .collect::<Vec<_>>(),
        ["Welcome", "Guides", "References", "Formats"]
    );
}

#[test]
fn clip_creates_nested_folder_and_numbers_duplicate_titles() {
    let dir = tempfile::tempdir().unwrap();
    let save = |text| {
        save_clip(
            Box::new(Folder(dir.path().into())),
            "Clips/Web",
            "Page",
            text,
        )
        .unwrap()
    };
    assert_eq!(save("first"), "Clips/Web/Page.md");
    assert_eq!(save("second"), "Clips/Web/Page 1.md");
    assert_eq!(
        std::fs::read_to_string(dir.path().join("Clips/Web/Page.md")).unwrap(),
        "first"
    );
}
