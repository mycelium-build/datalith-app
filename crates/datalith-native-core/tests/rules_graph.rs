//! The graph slice's rules (S7C; §11 decision 9 and the graph long press), on a small vault whose
//! graph has no forces, so positions stay where the seed put them: the bar, Find and its sheet,
//! Fit, taps, long presses, drags, pinches, labels and the camera kept with the visit.
#![allow(
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::float_cmp,
    reason = "a test fails by panicking"
)]

use std::path::Path;
use std::sync::Arc;

use datalith_native_core::testing::TestShell;
use datalith_native_core::{
    Action, AppConfig, BaseBody, CommandId, DocumentBody, GraphFrame, GraphSession, LayoutClass,
    PlatformKind, SheetView,
};

const STATIONARY: &str = "views:\n  - type: graph\n    name: Wiki\n    display:\n      node: {size: 3}\n      orphan: {show: true, node: {size: 3}}\n    physics:\n      center: {strength: 0}\n      repulsion: {strength: 0}\n      link: {strength: 0}\n";

/// Atlas links to Birch; Cedar stands alone.
fn vault(dir: &Path) -> TestShell {
    let vault = dir.join("vault");
    std::fs::create_dir_all(&vault).unwrap_or_else(|error| panic!("{error}"));
    std::fs::write(
        vault.join("Overview.base"),
        format!("filters: 'file.ext == \"md\"'\n{STATIONARY}"),
    )
    .unwrap_or_else(|error| panic!("{error}"));
    for (name, body) in [("Atlas", "[[Birch]]"), ("Birch", ""), ("Cedar", "")] {
        std::fs::write(vault.join(format!("{name}.md")), body)
            .unwrap_or_else(|error| panic!("{error}"));
    }
    let vault = vault
        .canonicalize()
        .unwrap_or_else(|error| panic!("{error}"));
    let mut shell = TestShell::new(AppConfig {
        data_dir: dir.join("data").display().to_string(),
        cache_dir: dir.join("cache").display().to_string(),
        platform: PlatformKind::Ios,
        layout: LayoutClass::Compact,
        system_dark: false,
        locale: "en".to_owned(),
    });
    shell.dispatch(Action::AppStarted);
    shell.dispatch(Action::VaultPicked {
        grant: vault.display().to_string(),
        name: "vault".to_owned(),
    });
    shell.dispatch(Action::FileOpened {
        path: "Overview.base".to_owned(),
    });
    shell
}

fn session(shell: &TestShell) -> Arc<GraphSession> {
    let graph = shell.graph().unwrap_or_else(|| panic!("no graph session"));
    graph.set_viewport(400.0, 600.0);
    graph.set_label_sizes(vec![40.0; graph.model().nodes.len()], 14.0);
    graph
}

fn node(graph: &GraphSession, name: &str) -> usize {
    graph
        .model()
        .nodes
        .iter()
        .position(|node| node.path == format!("{name}.md"))
        .unwrap_or_else(|| panic!("no node {name}"))
}

fn centre(frame: &GraphFrame, index: usize) -> (f32, f32) {
    (frame.centers[2 * index], frame.centers[2 * index + 1])
}

fn sheet(shell: &TestShell) -> Option<SheetView> {
    shell.snapshot().shell.and_then(|view| view.sheet)
}

#[test]
fn the_graph_bar_is_back_forward_fit_find_edit_definition() {
    let dir = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let shell = vault(dir.path());
    let Some(DocumentBody::Base { base }) = shell.snapshot().document.map(|d| d.body) else {
        panic!("no Base shown");
    };
    assert!(matches!(base.body, BaseBody::Graph { .. }));
    let bar: Vec<String> = shell
        .snapshot()
        .bars
        .map_or_default(|bars| bars.bar.items.into_iter().map(|item| item.key).collect());
    assert_eq!(
        bar,
        [
            "nav.back",
            "nav.forward",
            "graph.fit",
            "graph.find",
            "base.edit_definition"
        ]
    );
    let model = session(&shell).model();
    assert_eq!(model.labels.canvas, "Graph, 3 notes");
    assert_eq!(model.nodes.len(), 3);
    assert_eq!(model.edges.len(), 1);
}

#[test]
fn a_tap_opens_a_node_and_a_long_press_selects_it() {
    let dir = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let shell = vault(dir.path());
    let graph = session(&shell);
    let (atlas, birch, cedar) = (
        node(&graph, "Atlas"),
        node(&graph, "Birch"),
        node(&graph, "Cedar"),
    );
    let frame = graph.frame(0.0);
    // Fitted at first: every node in view, at most 1.5×.
    assert!(frame.zoom <= 1.5);
    for i in 0..3 {
        let (x, y) = centre(&frame, i);
        assert!((0.0..=400.0).contains(&x) && (0.0..=600.0).contains(&y));
    }
    let (x, y) = centre(&frame, atlas);
    assert_eq!(graph.tap(x, y).as_deref(), Some("Atlas.md"));
    // Below 2.5× no label shows without a selection.
    assert_eq!(frame.labels, []);
    assert_eq!(graph.long_press(x, y), u32::try_from(atlas).ok());
    let frame = graph.frame(0.0);
    assert_eq!(frame.selected, u32::try_from(atlas).ok());
    // The selected node grows by its pressed size; it and its neighbour keep their labels.
    assert!(
        1.25f32
            .mul_add(-frame.radii[cedar], frame.radii[atlas])
            .abs()
            < 1e-3
    );
    let mut labelled: Vec<u32> = frame.labels.iter().map(|label| label.node).collect();
    labelled.sort_unstable();
    let mut expected = vec![
        u32::try_from(atlas).unwrap_or_default(),
        u32::try_from(birch).unwrap_or_default(),
    ];
    expected.sort_unstable();
    assert_eq!(labelled, expected);
    assert_eq!(frame.dimmed, (0..3).map(|i| i == cedar).collect::<Vec<_>>());
    assert_eq!(
        frame.outgoing.len() + frame.incoming.len() + frame.both.len(),
        1
    );
    // A tap on empty space ends the selection.
    assert_eq!(graph.tap(1.0, 1.0), None);
    assert_eq!(graph.frame(0.0).selected, None);
}

#[test]
fn find_selects_flies_to_and_follows_a_node() {
    let dir = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let mut shell = vault(dir.path());
    let graph = session(&shell);
    shell.dispatch(Action::Command {
        id: CommandId::GraphFind,
    });
    shell.dispatch(Action::GraphFindQueryChanged {
        query: "tla".to_owned(),
    });
    let Some(SheetView::GraphFind { rows, empty, .. }) = sheet(&shell) else {
        panic!("no Find sheet");
    };
    assert_eq!(
        rows.iter().map(|row| row.path.as_str()).collect::<Vec<_>>(),
        ["Atlas.md"]
    );
    assert_eq!(empty, None);
    shell.dispatch(Action::GraphFindQueryChanged {
        query: "zz".to_owned(),
    });
    let Some(SheetView::GraphFind { rows, empty, .. }) = sheet(&shell) else {
        panic!("no Find sheet");
    };
    assert_eq!(rows, []);
    assert_eq!(empty.as_deref(), Some("No matching files"));
    shell.dispatch(Action::GraphFindChosen {
        path: "Atlas.md".to_owned(),
    });
    assert_eq!(sheet(&shell), None);
    let atlas = node(&graph, "Atlas");
    // Mid-flight, then there: centred at 2.5×.
    assert!(graph.frame(0.1).active);
    let frame = graph.frame(0.3);
    assert!((frame.zoom - 2.5).abs() < 1e-4);
    let (x, y) = centre(&frame, atlas);
    assert!((x - 200.0).abs() < 1e-3 && (y - 300.0).abs() < 1e-3);
    assert_eq!(frame.selected, u32::try_from(atlas).ok());
    assert!(
        frame
            .labels
            .iter()
            .any(|label| label.node == u32::try_from(atlas).unwrap_or_default())
    );
}

#[test]
fn fit_comes_back_after_a_pinch() {
    let dir = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let mut shell = vault(dir.path());
    let graph = session(&shell);
    let fitted = graph.frame(0.0);
    // Two fingers moving together pan.
    graph.pinch(200.0, 300.0, 250.0, 280.0, 1.0);
    let (x0, y0) = centre(&fitted, 0);
    let (x1, y1) = centre(&graph.frame(0.0), 0);
    assert!((x1 - x0 - 50.0).abs() < 1e-3 && (y1 - y0 + 20.0).abs() < 1e-3);
    // A pinch keeps the world point under the midpoint, within 0.1–8.
    graph.pinch(200.0, 300.0, 200.0, 300.0, 100.0);
    assert_eq!(graph.frame(0.0).zoom, 8.0);
    shell.dispatch(Action::Command {
        id: CommandId::GraphFit,
    });
    let back = graph.frame(0.0);
    assert!((back.zoom - fitted.zoom).abs() < 1e-4);
    assert!((centre(&back, 0).0 - x0).abs() < 1e-3);
}

#[test]
fn a_dragged_node_follows_the_finger_and_the_camera_stays() {
    let dir = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let shell = vault(dir.path());
    let graph = session(&shell);
    let atlas = node(&graph, "Atlas");
    let birch = node(&graph, "Birch");
    let before = graph.frame(0.0);
    let (x, y) = centre(&before, atlas);
    assert_eq!(graph.press(x, y), u32::try_from(atlas).ok());
    graph.drag(x + 30.0, y + 12.0);
    graph.release();
    for _ in 0..10 {
        graph.tick();
    }
    let after = graph.frame(0.0);
    let (ax, ay) = centre(&after, atlas);
    assert!((ax - x - 30.0).abs() < 1e-3 && (ay - y - 12.0).abs() < 1e-3);
    assert_eq!(centre(&after, birch), centre(&before, birch));
    assert_eq!(after.zoom, before.zoom);
}

#[test]
fn the_camera_comes_back_with_the_visit() {
    let dir = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let mut shell = vault(dir.path());
    let graph = session(&shell);
    graph.pinch(200.0, 300.0, 180.0, 320.0, 2.0);
    let left = graph.frame(0.0);
    let position = graph.position();
    let visit = shell
        .snapshot()
        .document
        .map_or(0, |document| document.visit);
    shell.send(datalith_native_core::update::Event::Viewport { visit, position });
    shell.dispatch(Action::BaseRowOpened {
        path: "Atlas.md".to_owned(),
    });
    shell.dispatch(Action::Command {
        id: CommandId::NavBack,
    });
    let back = session(&shell);
    assert!(!Arc::ptr_eq(&graph, &back), "a new visit has a new session");
    let frame = back.frame(0.0);
    assert!((frame.zoom - left.zoom).abs() < 1e-4);
    assert_eq!(frame.centers, left.centers);
}

#[test]
fn neighbours_list_a_nodes_links_and_open_them() {
    let dir = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let mut shell = vault(dir.path());
    shell.dispatch(Action::GraphNeighboursShown {
        path: "Birch.md".to_owned(),
    });
    let Some(SheetView::GraphFind { rows, .. }) = sheet(&shell) else {
        panic!("no neighbours sheet");
    };
    assert_eq!(
        rows.iter().map(|row| row.path.as_str()).collect::<Vec<_>>(),
        ["Atlas.md"]
    );
    shell.dispatch(Action::GraphFindChosen {
        path: "Atlas.md".to_owned(),
    });
    assert_eq!(
        shell
            .snapshot()
            .document
            .and_then(|document| document.path)
            .as_deref(),
        Some("Atlas.md")
    );
}

/// The sample vault's wiki graph, as the old Android crate's `overview_wiki_graph` checked it:
/// classes and their legend colours, orphans, radii by incoming links, edges, and a drag that
/// pins a node until it is let go.
#[test]
fn the_sample_wiki_graph_has_its_classes_and_links() {
    let dir = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let vault = dir.path().join("docs");
    datalith_vault::testing::copy_docs_vault(&vault).unwrap_or_else(|error| panic!("{error}"));
    let vault = vault
        .canonicalize()
        .unwrap_or_else(|error| panic!("{error}"));
    let mut shell = TestShell::new(AppConfig {
        data_dir: dir.path().join("data").display().to_string(),
        cache_dir: dir.path().join("cache").display().to_string(),
        platform: PlatformKind::Android,
        layout: LayoutClass::Compact,
        system_dark: false,
        locale: "en".to_owned(),
    });
    shell.dispatch(Action::AppStarted);
    shell.dispatch(Action::VaultPicked {
        grant: vault.display().to_string(),
        name: "vault".to_owned(),
    });
    shell.dispatch(Action::FileOpened {
        path: "Overview.base".to_owned(),
    });
    let graph = session(&shell);
    let model = graph.model();
    assert_eq!((model.nodes.len(), model.edges.len()), (31, 50));
    let index = |path: &str| {
        model
            .nodes
            .iter()
            .position(|node| node.path == path)
            .unwrap_or_else(|| panic!("no node {path}"))
    };
    let welcome = &model.nodes[index("Welcome.md")];
    assert_eq!(welcome.description, "Welcome.md, Welcome");
    for (path, class) in [
        ("Welcome.md", "Welcome"),
        ("Search.md", "Guides"),
        ("Shortcuts.md", "References"),
        ("formats/Properties.md", "Formats"),
    ] {
        let color = model
            .legend
            .iter()
            .find(|entry| entry.name == class)
            .unwrap_or_else(|| panic!("no class {class}"))
            .color;
        assert!(color.is_some());
        assert_eq!(model.nodes[index(path)].color, color);
    }
    assert_eq!(
        model
            .legend
            .iter()
            .map(|l| l.name.as_str())
            .collect::<Vec<_>>(),
        ["Welcome", "Guides", "References", "Formats"]
    );
    assert!(model.nodes[index("examples/bases/Library.base")].orphan);
    graph.restore(datalith_native_core::ViewPosition {
        encoded: "graph 0 0 1 0".to_owned(),
    });
    let radii = graph.frame(0.0).radii;
    assert!(radii[index("formats/bases/Overview.md")] > radii[index("formats/Properties.md")]);
    assert!(radii[index("formats/Properties.md")] > radii[index("formats/Markdown.md")]);
    assert!(radii[index("formats/Markdown.md")] > radii[index("formats/bases/Table.md")]);
    let (welcome, search) = (index("Welcome.md"), index("Search.md"));
    assert!(model.edges.iter().any(|edge| {
        usize::try_from(edge.source).ok() == Some(welcome)
            && usize::try_from(edge.target).ok() == Some(search)
    }));
    // Dragged, a node stays under the finger while the layout moves around it.
    let frame = graph.frame(0.0);
    let (x, y) = centre(&frame, welcome);
    assert_eq!(graph.press(x, y), u32::try_from(welcome).ok());
    graph.drag(300.0, 100.0);
    for _ in 0..5 {
        graph.tick();
    }
    assert_eq!(centre(&graph.frame(0.0), welcome), (300.0, 100.0));
    graph.release();
    assert!(graph.awake());
}
