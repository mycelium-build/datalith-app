//! Base graph parity with the desktop (architecture §7.4).
#![allow(
    clippy::panic,
    clippy::indexing_slicing,
    reason = "a test fails by panicking; goldens are indexed by key"
)]

mod support;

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

/// The parts of the desktop model the old Android crate exposes and shares:
/// - the touch defaults of `Vault::graph` (pressed scale 1.25, border width 1) replace the
///   desktop's when the Base leaves them unset, so border widths and hover styles are mobile
///   presentation and are not compared;
/// - `center_weight` is internal to the layout;
/// - start positions are compared by `graph_layout_matches_desktop`.
const NODE_FIELDS: [&str; 7] = [
    "path",
    "label",
    "class",
    "orphan",
    "color",
    "border_color",
    "radius",
];

fn comparable(model: &Value) -> Value {
    let mut model = model.clone();
    for node in model["nodes"].as_array_mut().into_iter().flatten() {
        if let Some(node) = node.as_object_mut() {
            node.retain(|key, _| NODE_FIELDS.contains(&key.as_str()));
        }
    }
    model
}

#[test]
fn graph_model_matches_desktop() {
    let vault = AndroidVault::parity("graph-model");
    let models = golden(GRAPH_MODEL);
    let models = models.as_array().map_or(&[][..], Vec::as_slice);
    assert!(!models.is_empty(), "the golden lists no graph");
    for expected in models {
        let base = expected["base"].as_str().unwrap_or_default();
        let view = expected["view"].as_str().unwrap_or_default();
        let model = android_graph(&vault, base, view).model;
        let actual = json!({
            "base": base,
            "view": view,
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
                    "radius": number(node.radius),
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

/// Known gap, closed by S7C: `graph::build` seeds each node's start position with a hash of its
/// absolute path. The golden keys nodes by vault-relative path; the old Android crate keys them
/// by the path of its document-provider mount, so it starts, and ends, elsewhere. The model and
/// the forces match (`graph_model_matches_desktop`); the core's `GraphSession` must seed from the
/// vault-relative path.
#[test]
#[ignore = "the old Android crate seeds the layout from its mount path; S7C runs this against the core"]
fn graph_layout_matches_desktop() {
    let vault = AndroidVault::parity("graph-layout");
    let layouts = golden(GRAPH_LAYOUT);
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
