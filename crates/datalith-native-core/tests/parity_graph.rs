//! Base graph parity with the desktop (architecture §7.4).
#![allow(
    clippy::panic,
    clippy::indexing_slicing,
    reason = "a test fails by panicking; goldens are indexed by key"
)]

mod support;

use std::sync::{Mutex, MutexGuard, PoisonError};

use datalith_android_ffi::{EdgePaint, GraphPage, GraphTint};
use serde_json::{Value, json};
use support::{AndroidVault, LAYOUT, TIGHT, assert_matches, golden, number};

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

fn paint(paint: &EdgePaint) -> Value {
    json!({ "color": tint(paint.color), "width": number(paint.width) })
}

fn android_graph(vault: &AndroidVault, base: &str, view: &str) -> GraphPage {
    pollster::block_on(vault.vault.graph(base, view))
        .unwrap_or_else(|error| panic!("{base} {view}: {error}"))
}

/// The graph goldens hold their grant: start positions hash node paths under its mount root.
/// Both tests open that grant, one at a time: one mount and one index cache per grant.
fn graph_vault(golden: &Value) -> (MutexGuard<'static, ()>, AndroidVault) {
    static GRANT: Mutex<()> = Mutex::new(());
    let guard = GRANT.lock().unwrap_or_else(PoisonError::into_inner);
    let grant = golden
        .as_array()
        .and_then(|entries| entries.first())
        .and_then(|entry| entry["grant"].as_str())
        .unwrap_or_else(|| panic!("the graph golden names no grant"));
    (guard, AndroidVault::parity_grant(grant))
}

/// The touch defaults of the old Android crate's `Vault::graph`
/// (`apps/native-android/ffi/src/graph.rs`): border width 1 and pressed scale 1.25, so a pressed
/// border is 1 wide. They apply only where the Base leaves the value unset, which the golden
/// lists per node in `unset`; every other style must match the desktop.
const TOUCH_DEFAULTS: [(&str, f32); 3] = [
    ("border_width", 1.0),
    ("hover_size", 1.25),
    ("hover_border_width", 1.0),
];

/// The desktop model with the touch defaults in place of the unset styles. `center_weight` is
/// not exposed by the app (the layout test covers it).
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
            node.remove("unset");
            node.remove("center_weight");
        }
    }
    model
}

#[test]
fn graph_model_matches_desktop() {
    let models = golden(GRAPH_MODEL);
    let (_guard, vault) = graph_vault(&models);
    let models = models.as_array().map_or(&[][..], Vec::as_slice);
    assert!(!models.is_empty(), "the golden lists no graph");
    for expected in models {
        let base = expected["base"].as_str().unwrap_or_default();
        let view = expected["view"].as_str().unwrap_or_default();
        let model = android_graph(&vault, base, view).model;
        let actual = json!({
            "base": base,
            "view": view,
            "grant": expected["grant"],
            "nodes": model
                .nodes
                .iter()
                .map(|node| json!({
                    "path": node.path,
                    "label": node.label,
                    "class": node.class_name,
                    "orphan": node.orphan,
                    "color": tint(node.color),
                    "border_color": tint(node.border),
                    "border_width": number(node.border_width),
                    "hover_color": tint(node.pressed_color),
                    "hover_size": number(node.pressed_scale),
                    "hover_border_color": tint(node.pressed_border),
                    "hover_border_width": number(node.pressed_border_width),
                    "radius": number(node.radius),
                    "position": [number(node.position.x), number(node.position.y)],
                }))
                .collect::<Vec<_>>(),
            "edges": model
                .edges
                .iter()
                .map(|edge| json!([edge.source, edge.target, edge.reciprocal]))
                .collect::<Vec<_>>(),
            "legend": model
                .legend
                .iter()
                .map(|class| json!({ "name": class.name, "color": tint(class.color) }))
                .collect::<Vec<_>>(),
            "physics": {
                "center_strength": number(model.physics.center_strength),
                "repulsion_strength": number(model.physics.repulsion_strength),
                "link_strength": number(model.physics.link_strength),
                "link_distance": number(model.physics.link_distance),
            },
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
    }
}

/// The app's layout after the golden's steps of an untouched graph: start positions hashed under
/// the grant's mount root, as the golden's, then one `GraphLayout::advance` per frame.
#[test]
fn graph_layout_matches_desktop() {
    let layouts = golden(GRAPH_LAYOUT);
    let (_guard, vault) = graph_vault(&layouts);
    let layouts = layouts.as_array().map_or(&[][..], Vec::as_slice);
    assert!(!layouts.is_empty(), "the golden lists no graph");
    for expected in layouts {
        let base = expected["base"].as_str().unwrap_or_default();
        let view = expected["view"].as_str().unwrap_or_default();
        let steps = expected["steps"].as_u64().unwrap_or_default();
        let page = android_graph(&vault, base, view);
        let mut frame = None;
        for _ in 0..steps {
            frame = Some(page.layout.advance(None, None));
        }
        let frame = frame.unwrap_or_else(|| panic!("the golden asks for no step"));
        let actual = json!({
            "base": base,
            "view": view,
            "grant": expected["grant"],
            "steps": steps,
            "sleeping": frame.settled,
            "positions": page
                .model
                .nodes
                .iter()
                .zip(&frame.positions)
                .map(|(node, p)| json!([node.path, number(p.x), number(p.y)]))
                .collect::<Vec<_>>(),
        });
        assert_matches(&format!("graph layout {view}"), expected, &actual, LAYOUT);
    }
}
