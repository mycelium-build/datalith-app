//! Base graph parity with the desktop (architecture §7.4): the core's `GraphSession` over the
//! parity vault holds the desktop's model and, stepped deterministically, the desktop's layout.
#![allow(
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "a test fails by panicking; goldens are indexed by key"
)]

mod support;

use std::path::Path;
use std::sync::Arc;

use datalith_native_core::testing::TestShell;
use datalith_native_core::{
    Action, AppConfig, BaseBody, DocumentBody, GraphEdgePaint, GraphSession, GraphTint,
    LayoutClass, PlatformKind,
};
use serde_json::{Value, json};
use support::{LAYOUT, TIGHT, assert_matches, golden, number};

const GRAPH_MODEL: &str = include_str!("../../../fixtures/parity/golden/graph_model.json");
const GRAPH_LAYOUT: &str = include_str!("../../../fixtures/parity/golden/graph_layout.json");

fn tint(tint: Option<GraphTint>) -> Value {
    tint.map_or(Value::Null, |c| {
        json!([
            number(c.red),
            number(c.green),
            number(c.blue),
            number(c.alpha)
        ])
    })
}

fn paint(paint: &GraphEdgePaint) -> Value {
    json!({ "color": tint(paint.color), "width": number(paint.width) })
}

/// The core with the parity vault open, its graph physics stepped by the test.
fn parity(dir: &Path) -> TestShell {
    let vault = dir.join("vault");
    datalith_vault::testing::copy_parity_vault(&vault)
        .unwrap_or_else(|error| panic!("copy the fixture vault: {error}"));
    let vault = vault
        .canonicalize()
        .unwrap_or_else(|error| panic!("{error}"));
    let mut shell = TestShell::new(AppConfig {
        data_dir: dir.join("data").display().to_string(),
        cache_dir: dir.join("cache").display().to_string(),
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
    shell
}

/// The session of the graph view `view` of `base`.
fn graph(shell: &mut TestShell, base: &str, view: &str) -> Arc<GraphSession> {
    shell.dispatch(Action::FileOpened {
        path: base.to_owned(),
    });
    shell.dispatch(Action::BaseViewSelected {
        name: view.to_owned(),
    });
    match shell.snapshot().document.map(|document| document.body) {
        Some(DocumentBody::Base { base }) => {
            assert!(
                matches!(base.body, BaseBody::Graph { .. }),
                "{view}: {:?}",
                base.body
            );
        }
        other => panic!("no Base shown: {other:?}"),
    }
    shell
        .graph()
        .unwrap_or_else(|| panic!("{base} {view}: no graph session"))
}

/// The touch defaults of the core (`graph::touch_config`): border width 1 and pressed scale 1.25,
/// so a pressed border is 1 wide. They apply only where the Base leaves the value unset, which
/// the golden lists per node in `unset`; every other style must match the desktop.
const TOUCH_DEFAULTS: [(&str, f32); 3] = [
    ("border_width", 1.0),
    ("hover_size", 1.25),
    ("hover_border_width", 1.0),
];

/// The desktop model with the touch defaults in place of the unset styles. `center_weight` and
/// the radius, which the core puts in each frame, are not part of the model (the layout test
/// covers them). The pressed scale shows in a frame's radius only.
fn comparable(model: &Value) -> Value {
    let mut model = model.clone();
    for node in model["nodes"].as_array_mut().into_iter().flatten() {
        let unset: Vec<String> = node["unset"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|field| field.as_str().map(str::to_owned))
            .collect();
        for field in &unset {
            let (_, value) = TOUCH_DEFAULTS
                .iter()
                .find(|(name, _)| name == field)
                .unwrap_or_else(|| panic!("no touch default for unset {field}"));
            node[field.as_str()] = number(*value);
        }
        if let Some(node) = node.as_object_mut() {
            for key in ["unset", "center_weight", "radius", "hover_size"] {
                node.remove(key);
            }
        }
    }
    if let Some(model) = model.as_object_mut() {
        model.remove("physics");
    }
    model
}

#[test]
fn graph_model_matches_desktop() {
    let dir = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let mut shell = parity(dir.path());
    let models = golden(GRAPH_MODEL);
    let models = models.as_array().map_or(&[][..], Vec::as_slice);
    assert!(!models.is_empty(), "the golden lists no graph");
    for expected in models {
        let base = expected["base"].as_str().unwrap_or_default();
        let view = expected["view"].as_str().unwrap_or_default();
        let session = graph(&mut shell, base, view);
        let model = session.model();
        let positions = session.world_positions();
        let actual = json!({
            "base": base,
            "view": view,
            "nodes": model
                .nodes
                .iter()
                .enumerate()
                .map(|(i, node)| json!({
                    "path": node.path,
                    "label": node.label,
                    "class": node.class_name,
                    "orphan": node.orphan,
                    "color": tint(node.color),
                    "border_color": tint(node.border),
                    "border_width": number(node.border_width),
                    "hover_color": tint(node.pressed_color),
                    "hover_border_color": tint(node.pressed_border),
                    "hover_border_width": number(node.pressed_border_width),
                    "position": [number(positions[2 * i]), number(positions[2 * i + 1])],
                }))
                .collect::<Vec<_>>(),
            "edges": model
                .edges
                .iter()
                .map(|edge| {
                    let reciprocal = model
                        .edges
                        .iter()
                        .any(|other| other.source == edge.target && other.target == edge.source);
                    json!([edge.source, edge.target, reciprocal])
                })
                .collect::<Vec<_>>(),
            "legend": model
                .legend
                .iter()
                .map(|class| json!({ "name": class.name, "color": tint(class.color) }))
                .collect::<Vec<_>>(),
            "edge": paint(&model.edge),
            "edge_hover_outgoing": paint(&model.outgoing),
            "edge_hover_incoming": paint(&model.incoming),
            "edge_hover_both": paint(&model.both),
            "arrow": model.arrows,
            "summaries": model.summaries,
        });
        assert_matches(
            &format!("graph model {view}"),
            &comparable(expected),
            &actual,
            TIGHT,
        );
        // Radii: a frame at zoom 1 draws each node at the desktop's radius.
        session.set_viewport(400.0, 400.0);
        session.restore(datalith_native_core::ViewPosition {
            encoded: "graph 0 0 1 0".to_owned(),
        });
        let frame = session.frame(0.0);
        for (node, radius) in expected["nodes"]
            .as_array()
            .into_iter()
            .flatten()
            .zip(&frame.radii)
        {
            let desktop = node["radius"].as_f64().unwrap_or_default();
            assert!(
                (desktop - f64::from(*radius)).abs() < 1e-4 || desktop < 1.0,
                "{view} {}: radius {radius}, desktop {desktop}",
                node["path"]
            );
        }
    }
}

/// The core's layout after the golden's steps of an untouched graph, stepped one tick at a time
/// as its physics thread does.
#[test]
fn graph_layout_matches_desktop() {
    let dir = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let mut shell = parity(dir.path());
    let layouts = golden(GRAPH_LAYOUT);
    let layouts = layouts.as_array().map_or(&[][..], Vec::as_slice);
    assert!(!layouts.is_empty(), "the golden lists no graph");
    for expected in layouts {
        let base = expected["base"].as_str().unwrap_or_default();
        let view = expected["view"].as_str().unwrap_or_default();
        let steps = expected["steps"].as_u64().unwrap_or_default();
        let session = graph(&mut shell, base, view);
        for _ in 0..steps {
            session.tick();
        }
        let model = session.model();
        let positions = session.world_positions();
        let actual = json!({
            "base": base,
            "view": view,
            "steps": steps,
            "sleeping": !session.awake(),
            "positions": model
                .nodes
                .iter()
                .enumerate()
                .map(|(i, node)| json!([node.path, number(positions[2 * i]), number(positions[2 * i + 1])]))
                .collect::<Vec<_>>(),
        });
        assert_matches(&format!("graph layout {view}"), expected, &actual, LAYOUT);
    }
}
