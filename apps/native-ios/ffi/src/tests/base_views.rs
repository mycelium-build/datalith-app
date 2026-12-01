use super::{copy_dir, *};
use std::collections::BTreeSet;

const LIBRARY: &str = "examples/bases/Library.base";
const SLOW: &str = "examples/bases/notes/reading/Slow Productivity.md";
const TABLE: &str = "Library by status";
const BOARD: &str = "Reading board";

struct Metrics;
impl BaseTextMetrics for Metrics {
    fn widest_line(&self, lines: Vec<String>) -> f32 {
        // A reproducible 8pt glyph advance, independent of the test host's fonts.
        lines
            .iter()
            .map(|s| f32::from(u16::try_from(s.chars().count()).unwrap_or(u16::MAX)) * 8.0)
            .fold(0.0, f32::max)
    }
}

fn open(root: &Path) -> Result<Arc<Vault>> {
    let path = root.to_str().context("temp path")?;
    let vault = Vault::open(path, path)?;
    let start = Instant::now();
    while vault.is_indexing() {
        ensure!(
            start.elapsed() < Duration::from_secs(60),
            "catalog timed out"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    Ok(vault)
}

fn docs() -> Result<(tempfile::TempDir, Arc<Vault>)> {
    let temp = tempfile::tempdir()?;
    copy_dir(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../docs/vault"),
        temp.path(),
    )?;
    // The Recently touched fixture depends on now(). Keep all six notes recent on every checkout.
    for path in [
        "projects/Atomic Habits.md",
        "projects/Deep Work.md",
        "projects/Reading Queue.md",
        "reading/Slow Productivity.md",
        "reading/The Pragmatic Programmer.md",
        "reading/Thinking in Systems.md",
    ] {
        std::fs::File::open(temp.path().join("examples/bases/notes").join(path))?
            .set_modified(std::time::SystemTime::now())?;
    }
    let vault = open(temp.path())?;
    Ok((temp, vault))
}

fn snapshot(base: &NativeBase, name: &str) -> Result<BaseViewSnapshot> {
    match base.evaluate(name, Box::new(Metrics)) {
        BaseState::Ready { snapshot } => Ok(snapshot),
        other => anyhow::bail!("{name}: {other:?}"),
    }
}

fn column_names(snapshot: &BaseViewSnapshot) -> Vec<&str> {
    snapshot.columns.iter().map(|c| c.label.as_str()).collect()
}
fn row_names(snapshot: &BaseViewSnapshot) -> Vec<&str> {
    snapshot.rows.iter().map(|r| r.name.as_str()).collect()
}
fn group_counts(snapshot: &BaseViewSnapshot) -> Vec<(&str, u32)> {
    snapshot
        .groups
        .iter()
        .map(|g| (g.label.as_str(), g.count))
        .collect()
}

#[test]
fn overview_table_and_graph_golden() -> Result<()> {
    let (_temp, vault) = docs()?;
    let base = vault.open_base("Overview.base".into())?;
    let views = base.views()?;
    ensure!(
        views
            .iter()
            .map(|v| (v.name.as_str(), v.kind))
            .collect::<Vec<_>>()
            == [
                ("Wiki", BaseViewKind::Graph),
                ("Notes", BaseViewKind::Table)
            ]
    );
    let notes = snapshot(&base, "Notes")?;
    ensure!(notes.total == 31);
    ensure!(column_names(&notes) == ["name", "category"]);
    ensure!(notes.columns.first().context("name")?.width.to_bits() == 224.0_f32.to_bits());
    ensure!(notes.columns.last().context("category")?.width.to_bits() == 128.0_f32.to_bits());
    ensure!(notes.groups.is_empty() && notes.summaries.is_empty() && notes.omitted == 0);
    let basics = notes
        .rows
        .iter()
        .find(|r| r.name == "Basics")
        .context("Basics")?;
    ensure!(basics.cells.last().context("category")?.display == "guide");
    ensure!(
        basics
            .cells
            .first()
            .and_then(|c| c.links.first())
            .context("link")?
            .target
            == "Basics.md"
    );
    let wiki = snapshot(&base, "Wiki")?;
    ensure!(
        wiki.rows.len() == 31
            && wiki.columns.first().context("fallback column")?.source == "file.name"
    );
    let BaseLayout::Graph { graph } = wiki.layout else {
        anyhow::bail!("missing graph")
    };
    let data = graph.data();
    ensure!(data.nodes.len() == 31);
    ensure!(data.edges.len() == 50);
    ensure!(data.nodes.iter().filter(|n| n.orphan).count() == 1);
    ensure!(
        data.legend
            .iter()
            .map(|c| c.name.as_str())
            .collect::<Vec<_>>()
            == ["Welcome", "Guides", "References", "Formats"]
    );
    let welcome = data
        .nodes
        .iter()
        .find(|n| n.path == "Welcome.md")
        .context("Welcome node")?;
    ensure!(welcome.category.as_deref() == Some("Welcome"));
    ensure!(welcome.color == data.legend.first().context("Welcome class")?.color);
    let orange = welcome.color.context("Welcome color")?;
    ensure!(
        (orange.red - 0.924).abs() < 0.02
            && (orange.green - 0.54).abs() < 0.03
            && (orange.blue - 0.24).abs() < 0.04,
        "{orange:?}"
    );
    ensure!(welcome.hover_size.to_bits() == 1.25_f32.to_bits());
    ensure!(welcome.border_width.to_bits() == 1.0_f32.to_bits());
    ensure!(welcome.border_color.context("border")?.alpha.to_bits() == 0.4_f32.to_bits());
    ensure!(data.edge.color.context("edge")?.alpha.to_bits() == 0.45_f32.to_bits());
    let edges: BTreeSet<_> = data
        .edges
        .iter()
        .map(|edge| (edge.source, edge.target))
        .collect();
    ensure!(edges.len() == data.edges.len() && edges.iter().all(|(a, b)| a != b));
    let index = |path: &str| -> Result<u32> {
        Ok(u32::try_from(
            data.nodes
                .iter()
                .position(|n| n.path == path)
                .context("node")?,
        )?)
    };
    ensure!(edges.contains(&(index("Welcome.md")?, index("Basics.md")?)));
    let incoming = u16::try_from(
        edges
            .iter()
            .filter(|(_, target)| Some(*target) == index("Welcome.md").ok())
            .count(),
    )?;
    let expected_radius = 4.0 * 1.15 * f32::from(incoming).ln_1p().mul_add(0.8, 1.0).min(4.0);
    ensure!((welcome.radius - expected_radius).abs() < 0.0001);
    Ok(())
}

#[test]
fn library_table_groups_summaries_and_widths_golden() -> Result<()> {
    let (_temp, vault) = docs()?;
    let base = vault.open_base(LIBRARY.into())?;
    ensure!(
        base.views()?
            .iter()
            .map(|v| (v.name.as_str(), v.kind))
            .collect::<Vec<_>>()
            == [
                (TABLE, BaseViewKind::Table),
                ("Recently touched", BaseViewKind::List),
                ("Covers", BaseViewKind::Cards),
                (BOARD, BaseViewKind::Kanban),
                ("Cross references", BaseViewKind::Table)
            ]
    );
    let table = snapshot(&base, TABLE)?;
    ensure!(table.total == 6);
    ensure!(
        column_names(&table)
            == [
                "Title", "Author", "Status", "Rating", "Read %", "tags", "links", "Updated"
            ]
    );
    ensure!(
        row_names(&table)
            == [
                "Slow Productivity",
                "Deep Work",
                "Atomic Habits",
                "Reading Queue",
                "The Pragmatic Programmer",
                "Thinking in Systems"
            ]
    );
    ensure!(group_counts(&table) == [("backlog", 1), ("done", 3), ("reading", 2)]);
    let latest = table
        .rows
        .iter()
        .filter_map(|row| row.cells.last())
        .map(|cell| cell.display.as_str())
        .max()
        .context("mtime")?;
    let entries = |summaries: &[BaseSummary]| {
        summaries
            .iter()
            .map(|s| (s.source.clone(), s.title.clone(), s.text.clone()))
            .collect::<Vec<_>>()
    };
    let expected = |count: &str, score: &str, pages: &str, average: &str, latest: &str| {
        [
            ("file.mtime", "Latest", latest),
            ("file.size", "Filled", count),
            ("formula.score", "Max", score),
            ("pages", "Sum", pages),
            ("rating", "roundedAverage", average),
        ]
        .map(|(s, t, v)| (s.to_string(), t.to_string(), v.to_string()))
    };
    ensure!(entries(&table.summaries) == expected("6", "97", "1473", "3.5", latest));
    for (group, (count, score, pages, average)) in table.groups.iter().zip([
        ("1", "-2.6", "256", "0"),
        ("3", "97", "625", "4"),
        ("2", "96.5", "592", "4.5"),
    ]) {
        let latest = table
            .rows
            .iter()
            .skip(usize::try_from(group.start)?)
            .take(usize::try_from(group.count)?)
            .filter_map(|r| r.cells.last())
            .map(|c| c.display.as_str())
            .max()
            .context("mtime")?;
        ensure!(entries(&group.summaries) == expected(count, score, pages, average, latest));
    }
    ensure!(
        table.columns.iter().map(|c| c.width).collect::<Vec<_>>()
            == [224.0, 152.0, 128.0, 128.0, 128.0, 176.0, 512.0, 184.0]
    );
    Ok(())
}

#[test]
fn library_list_and_gallery_golden() -> Result<()> {
    let (_temp, vault) = docs()?;
    let base = vault.open_base(LIBRARY.into())?;
    let list = snapshot(&base, "Recently touched")?;
    let BaseLayout::List {
        markers,
        indent_properties,
        ref separator,
        ..
    } = list.layout
    else {
        anyhow::bail!("expected list")
    };
    ensure!(markers == BaseMarkers::Numbers && indent_properties && separator == " · ");
    ensure!(column_names(&list) == ["Title", "Author", "Read %", "score"]);
    ensure!(list.total == 6);
    let expected = [
        (
            "Atomic Habits",
            "James Clear",
            "100",
            "76.8",
            Some("atomic-habits"),
        ),
        ("Deep Work", "Cal Newport", "100", "97", Some("deep-work")),
        ("Reading Queue", "", "100", "60", None),
        (
            "Slow Productivity",
            "Cal Newport",
            "0",
            "-2.6",
            Some("slow-productivity"),
        ),
        (
            "The Pragmatic Programmer",
            "Hunt & Thomas",
            "60",
            "96.5",
            Some("pragmatic-programmer"),
        ),
        (
            "Thinking in Systems",
            "Donella Meadows",
            "63",
            "77.6",
            Some("thinking-in-systems"),
        ),
    ];
    let cards = snapshot(&base, "Covers")?;
    ensure!(cards.rows.len() == 6);
    ensure!(column_names(&cards) == ["Title", "Author", "Status", "Rating"]);
    for ((row, card_row), (name, author, completion, score, cover)) in
        list.rows.iter().zip(&cards.rows).zip(expected)
    {
        ensure!(
            row.cells
                .iter()
                .map(|c| c.display.as_str())
                .collect::<Vec<_>>()
                == [name, author, completion, score]
        );
        let card = card_row.card.as_ref().context("card")?;
        ensure!(card.name == name);
        ensure!(card.fields == [1, 2, 3]);
        ensure!(card_row.cells.get(1).context("first field")?.display == author);
        ensure!(card.cover == cover.map(|stem| format!("examples/bases/notes/covers/{stem}.png")));
    }
    Ok(())
}

#[test]
fn library_board_and_references_golden() -> Result<()> {
    let (_temp, vault) = docs()?;
    let base = vault.open_base(LIBRARY.into())?;
    let board = snapshot(&base, BOARD)?;
    ensure!(group_counts(&board) == [("backlog", 1), ("done", 3), ("reading", 2)]);
    ensure!(
        row_names(&board)
            == [
                "Slow Productivity",
                "Deep Work",
                "Atomic Habits",
                "Reading Queue",
                "The Pragmatic Programmer",
                "Thinking in Systems"
            ]
    );
    for row in &board.rows {
        let card = row.card.as_ref().context("board card")?;
        ensure!(card.movable);
        ensure!(card.fields == [1, 2, 3]);
        ensure!(card.name == row.name);
    }
    let refs = snapshot(&base, "Cross references")?;
    ensure!(column_names(&refs) == ["Book", "backlinks", "embeds", "created"]);
    ensure!(refs.total == 2);
    ensure!(
        row_names(&refs).into_iter().collect::<BTreeSet<_>>()
            == BTreeSet::from(["Atomic Habits", "Deep Work"])
    );
    ensure!(!row_names(&refs).contains(&"Slow Productivity"));
    ensure!(
        refs.rows
            .iter()
            .all(|row| row.cells.iter().all(|c| !c.editable))
    );
    Ok(())
}

#[test]
fn kanban_moves_and_creates_using_desktop_rules() -> Result<()> {
    let (_temp, vault) = docs()?;
    let base = Arc::clone(&vault).open_base(LIBRARY.into())?;
    base.move_card(BOARD, SLOW, r#""reading""#)?;
    ensure!(vault.read(SLOW)?.contains("\nstatus: reading\n"));
    ensure!(group_counts(&snapshot(&base, BOARD)?) == [("done", 3), ("reading", 3)]);
    let root_note = base.create_card(BOARD, r#""reading""#, "")?;
    ensure!(root_note == "New Note.md");
    ensure!(vault.read(&root_note)? == "---\nstatus: reading\n---\n");
    ensure!(base.create_card(BOARD, r#""reading""#, "New Note")? == "New Note 1.md");
    ensure!(snapshot(&base, BOARD)?.total == 6);
    ensure!(
        base.create_card(BOARD, r#""reading""#, "../outside")
            .is_err()
    );
    Ok(())
}

#[test]
fn graph_simulation_is_deterministic_cools_and_fits() -> Result<()> {
    let (_temp, vault) = docs()?;
    let base = vault.open_base("Overview.base".into())?;
    let BaseLayout::Graph { graph } = snapshot(&base, "Wiki")?.layout else {
        anyhow::bail!("expected graph")
    };
    let sim = graph.simulation(42);
    let other = graph.simulation(42);
    ensure!(sim.positions() != graph.simulation(43).positions());
    for _ in 0..60 {
        sim.step(1.0 / 60.0);
        other.step(1.0 / 120.0);
        other.step(1.0 / 120.0);
    }
    ensure!(sim.positions() == other.positions());
    let first = *sim.positions().first().context("first point")?;
    ensure!(sim.hit_test(first) == Some(0));
    let focus = sim.focus(0);
    ensure!(!focus.incident_edges.is_empty());
    let viewport = GraphPoint { x: 520.0, y: 380.0 };
    let labels = sim.label_nodes(GraphCamera::default(), viewport, Some(0));
    ensure!(
        labels.contains(&0)
            && labels.len()
                == focus
                    .included_nodes
                    .iter()
                    .filter(|included| **included)
                    .count()
    );
    ensure!(
        sim.label_nodes(GraphCamera::default(), viewport, None)
            .is_empty()
    );
    let pinned = GraphPoint { x: 200.0, y: -70.0 };
    sim.pin(Some(0));
    sim.drag(pinned);
    for _ in 0..120 {
        sim.step(0.25);
    }
    ensure!(sim.positions().first() == Some(&pinned));
    ensure!(!sim.step(0.25));
    let settled = sim.positions();
    sim.step(0.25);
    ensure!(sim.positions() == settled);
    sim.pin(None);
    sim.reheat();
    ensure!(sim.step(1.0 / 60.0));
    ensure!(sim.positions().first() != Some(&pinned));
    let viewport = GraphPoint { x: 520.0, y: 380.0 };
    let camera = sim.fit(viewport);
    ensure!((0.1..=1.5).contains(&camera.zoom));
    for (point, node) in sim.positions().iter().zip(graph.data().nodes) {
        let x = point
            .x
            .mul_add(camera.zoom, viewport.x / 2.0 + camera.pan.x);
        let y = point
            .y
            .mul_add(camera.zoom, viewport.y / 2.0 + camera.pan.y);
        let radius = node.radius * camera.zoom;
        ensure!(x - radius >= 31.99 && x + radius <= viewport.x - 31.99);
        ensure!(y - radius >= 31.99 && y + radius <= viewport.y - 31.99);
    }
    Ok(())
}

#[test]
fn cell_edits_preserve_yaml_types_bytes_and_desktop_validation() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let original = "---\r\ncount: 2\r\nenabled: true\r\ntitle: Before\r\n---\r\n\r\nBody 📝\r\n";
    std::fs::write(root.join("Note.md"), original)?;
    std::fs::write(
        root.join("View.base"),
        "views:\n  - type: table\n    name: Edit\n    order: [file.name, count, enabled, title, absent]\n",
    )?;
    let vault = open(root)?;
    let base = Arc::clone(&vault).open_base("View.base".into())?;
    let table = snapshot(&base, "Edit")?;
    let note = table
        .rows
        .iter()
        .find(|row| row.path == "Note.md")
        .context("Note")?;
    ensure!(
        note.cells
            .iter()
            .map(|c| (c.kind, c.editable))
            .collect::<Vec<_>>()
            == [
                (BaseCellKind::Text, false),
                (BaseCellKind::Number, true),
                (BaseCellKind::Boolean, true),
                (BaseCellKind::Text, true),
                (BaseCellKind::Null, true)
            ]
    );
    ensure!(note.cells.get(2).context("boolean")?.raw_json == "true");
    for (property, invalid, message) in [
        ("count", "NaN", "Enter a valid number"),
        ("enabled", "yes", "Enter true or false"),
    ] {
        ensure!(
            base.edit_cell("Edit", "Note.md", property, invalid)
                .err()
                .context("missing validation error")?
                .to_string()
                == message
        );
    }
    base.edit_cell("Edit", "Note.md", "title", "Before")?;
    ensure!(vault.read("Note.md")? == original);
    // Compare each byte with the actual writer invoked by the desktop handler.
    let reference = root.join("reference.txt");
    std::fs::write(&reference, original)?;
    for (property, text, value) in [
        ("count", " 2.5 ", Some(serde_json::json!(2.5))),
        ("enabled", "false", Some(serde_json::json!(false))),
        ("absent", "001", Some(serde_json::json!("001"))),
        ("title", "", None),
    ] {
        datalith_vault::file_ops::update_frontmatter(&reference, property, value.as_ref())?;
        base.edit_cell("Edit", "Note.md", property, text)?;
        ensure!(vault.read_bytes("Note.md")? == std::fs::read(&reference)?);
    }
    ensure!(vault.read("Note.md")?.ends_with("\r\nBody 📝\r\n"));
    Ok(())
}

#[test]
fn edit_eligibility_excludes_non_yaml_structured_computed_and_read_only() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    std::fs::write(
        root.join("Types.base"),
        "formulas:\n  test: 2 + 2\nviews:\n  - type: list\n    name: Types\n    order: [file.name, formula.test, array, object, value]\n",
    )?;
    std::fs::write(
        root.join("Note.md"),
        "---\narray: [1, 2]\nobject: { a: 2 }\nvalue: editable\n---\n",
    )?;
    std::fs::write(root.join("Locked.md"), "---\nvalue: locked\n---\n")?;
    let mut permissions = root.join("Locked.md").metadata()?.permissions();
    permissions.set_readonly(true);
    std::fs::set_permissions(root.join("Locked.md"), permissions)?;
    std::fs::write(root.join("Tasks.todotxt"), "a task\n")?;
    let vault = open(root)?;
    let base = Arc::clone(&vault).open_base("Types.base".into())?;
    let list = snapshot(&base, "Types")?;
    for row in &list.rows {
        if row.path == "Note.md" {
            ensure!(
                row.cells.iter().map(|c| c.editable).collect::<Vec<_>>()
                    == [false, false, false, false, true]
            );
            ensure!(row.cells.get(2).context("array")?.display == "1, 2");
            ensure!(row.cells.get(3).context("object")?.display == "a: 2");
        } else {
            ensure!(row.cells.iter().all(|c| !c.editable));
        }
    }
    for (path, source) in [
        ("Note.md", "file.name"),
        ("Note.md", "formula.test"),
        ("Note.md", "array"),
        ("Note.md", "object"),
        ("Note.md", "hidden"),
        ("Tasks.todotxt", "value"),
        ("Locked.md", "value"),
    ] {
        ensure!(base.edit_cell("Types", path, source, "new").is_err());
    }
    Ok(())
}

pub(super) fn check_read_only_base(embedded: &Arc<Vault>) -> Result<()> {
    let base = Arc::clone(embedded).open_base(LIBRARY.into())?;
    let start = Instant::now();
    while embedded.is_indexing() {
        ensure!(start.elapsed() < Duration::from_secs(60));
        std::thread::sleep(Duration::from_millis(20));
    }
    ensure!(
        snapshot(&base, TABLE)?
            .rows
            .iter()
            .flat_map(|r| &r.cells)
            .all(|c| !c.editable)
    );
    ensure!(base.edit_cell(TABLE, SLOW, "status", "done").is_err());
    ensure!(base.move_card(BOARD, SLOW, r#""done""#).is_err());
    ensure!(base.create_card(BOARD, r#""done""#, "Blocked").is_err());
    Ok(())
}

#[test]
fn kanban_folder_collision_and_null_property_column() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    std::fs::create_dir(root.join("a"))?;
    std::fs::create_dir(root.join("b"))?;
    std::fs::write(root.join("a/Note.md"), "---\nstatus: done\n---\nBody\n")?;
    std::fs::write(root.join("b/Note.md"), "Other\n")?;
    std::fs::write(
        root.join("Board.base"),
        "filters: 'file.ext == \"md\"'\nviews:\n  - type: kanban\n    name: Folders\n    groupBy: {property: file.folder}\n  - type: kanban\n    name: Status\n    groupBy: {property: status}\n",
    )?;
    let vault = open(root)?;
    let base = Arc::clone(&vault).open_base("Board.base".into())?;
    ensure!(group_counts(&snapshot(&base, "Status")?) == [("done", 1), ("Empty", 1)]);
    ensure!(base.create_card("Status", "null", "Empty note")? == "Empty note.md");
    base.move_card("Status", "a/Note.md", "null")?;
    ensure!(vault.read("a/Note.md")? == "Body\n");
    ensure!(group_counts(&snapshot(&base, "Status")?) == [("Empty", 3)]);
    ensure!(base.move_card("Folders", "a/Note.md", r#""a""#)? == "a/Note.md");
    ensure!(base.move_card("Folders", "a/Note.md", r#""b""#)? == "b/Note 1.md");
    ensure!(!root.join("a/Note.md").exists());
    ensure!(vault.read("b/Note.md")? == "Other\n");
    ensure!(vault.read("b/Note 1.md")? == "Body\n");
    ensure!(base.create_card("Folders", r#""b""#, "Third")? == "b/Third.md");
    ensure!(vault.read("b/Third.md")? == "");
    Ok(())
}

#[test]
fn definition_query_empty_and_repaired_states() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    ensure!(
        matches!(base_loading_state(), BaseState::Loading {message} if message == "Loading Base...")
    );
    let broken = "views: [";
    std::fs::write(root.join("State.base"), broken)?;
    let vault = open(root)?;
    let base = Arc::clone(&vault).open_base("State.base".into())?;
    let BaseState::DefinitionError { message } = base.evaluate("Test", Box::new(Metrics)) else {
        anyhow::bail!("expected definition error")
    };
    ensure!(
        message
            == datalith_core::base::BaseDefinition::parse(broken)
                .err()
                .context("parse error")?
                .to_string()
    );
    vault.write(
        "State.base",
        "views:\n  - type: table\n    name: Test\n    filters: 'file.inFolder(\"missing\")'\n",
    )?;
    ensure!(
        matches!(base.evaluate("Test",Box::new(Metrics)),BaseState::Empty {message} if message == "No matching files")
    );
    vault.write(
        "State.base",
        "views:\n  - type: table\n    name: Test\n    filters: 'rating.round(31) > 0'\n",
    )?;
    ensure!(
        matches!(base.evaluate("Test",Box::new(Metrics)),BaseState::QueryError {message} if message == ".round requires a whole number between 0 and 30")
    );
    vault.write("State.base", "views:\n  - type: table\n    name: Test\n")?;
    ensure!(snapshot(&base, "Test")?.total == 1);
    Ok(())
}

#[test]
fn list_summary_rows_and_limits_use_the_full_query_aggregates() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    std::fs::write(root.join("A.md"), "---\nactive: true\npoints: 3\n---\n")?;
    std::fs::write(root.join("B.md"), "---\nactive: true\npoints: 5\n---\n")?;
    std::fs::write(
        root.join("Grouped.base"),
        "filters: 'file.ext == \"md\"'\nviews:\n  - type: list\n    name: Grouped\n    groupBy: {property: active}\n    summaries: {points: Sum}\n    limit: 1\n  - type: list\n    name: All\n    summaries: {points: Sum}\n",
    )?;
    let base = open(root)?.open_base("Grouped.base".into())?;
    let grouped = snapshot(&base, "Grouped")?;
    ensure!(grouped.total == 2 && grouped.omitted == 1);
    let group = grouped.groups.first().context("group")?;
    ensure!(group.raw_json == "true" && group.count == 1);
    ensure!(group.summaries.first().context("group sum")?.text == "8");
    let BaseLayout::List { items, .. } = grouped.layout else {
        anyhow::bail!("expected list")
    };
    ensure!(
        items
            == [
                BaseListItem::Header { group: 0 },
                BaseListItem::Summary { group: Some(0) },
                BaseListItem::Row { row: 0, ordinal: 0 }
            ]
    );
    let all = snapshot(&base, "All")?;
    let BaseLayout::List { items, .. } = all.layout else {
        anyhow::bail!("expected list")
    };
    ensure!(items.first() == Some(&BaseListItem::Summary { group: None }));
    ensure!(all.summaries.first().context("global sum")?.text == "8");
    Ok(())
}
