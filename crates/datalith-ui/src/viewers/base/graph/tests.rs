use std::path::{Path, PathBuf};

use datalith_core::base::{GraphConfig, GraphDisplay, GraphPhysics};
use gpui_kit::point;

use super::camera::Camera;
use super::model::{GraphFocus, GraphSnapshot, visible_labels};
use super::physics::Simulation;

/// A hub linked from `leaves` notes, and one note on its own.
fn star(leaves: usize) -> GraphSnapshot {
    let config = GraphConfig {
        display: GraphDisplay::default(),
        physics: GraphPhysics::default(),
        classes: Vec::new(),
    };
    let rows = [
        (PathBuf::from("hub.md"), Vec::new(), Vec::new()),
        (PathBuf::from("alone.md"), Vec::new(), Vec::new()),
    ]
    .into_iter()
    .chain((0..leaves).map(|ix| {
        (
            PathBuf::from(format!("leaf {ix}.md")),
            vec!["hub.md".to_owned()],
            Vec::new(),
        )
    }));
    super::snapshot::build(&config, Path::new("/vault"), rows, Vec::new())
}

fn index_of(snapshot: &GraphSnapshot, path: &str) -> usize {
    snapshot
        .nodes
        .iter()
        .position(|node| node.relative_path == Path::new(path))
        .expect("the note is a node")
}

const VIEWPORT: gpui_kit::Point<f32> = point(400., 800.);

const fn camera(zoom: f32) -> Camera {
    Camera {
        pan: point(0., 0.),
        zoom,
    }
}

/// Spreads the nodes along a diagonal, 10 pixels apart.
fn spread(snapshot: &mut GraphSnapshot) {
    let mut offset = 0.;
    for node in &mut snapshot.nodes {
        node.position = point(offset, offset);
        offset += 10.;
    }
}

#[test]
fn zooming_in_names_the_hub_first_then_every_note() {
    let mut snapshot = star(6);
    spread(&mut snapshot);
    let hub = index_of(&snapshot, "hub.md");
    let far = visible_labels(&snapshot.nodes, camera(0.3), VIEWPORT, None, 0);
    assert!(far.is_empty(), "no names from afar: {far:?}");

    let middle = visible_labels(&snapshot.nodes, camera(1.25), VIEWPORT, None, 0);
    assert_eq!(middle.first().map(|label| label.0), Some(hub));
    assert!(middle.len() < snapshot.nodes.len());

    let close = visible_labels(&snapshot.nodes, camera(2.5), VIEWPORT, None, 0);
    assert_eq!(close.len(), snapshot.nodes.len());
    assert!(
        close
            .iter()
            .all(|label| (label.1 - 1.).abs() < f32::EPSILON)
    );
}

#[test]
fn a_focused_note_and_its_neighbours_are_named_at_any_zoom() {
    let mut snapshot = star(3);
    spread(&mut snapshot);
    let hub = index_of(&snapshot, "hub.md");
    let alone = index_of(&snapshot, "alone.md");
    let focus = GraphFocus::new(&snapshot, hub);
    let labels = visible_labels(&snapshot.nodes, camera(0.2), VIEWPORT, Some(&focus), 0);
    assert_eq!(labels.first().map(|label| label.0), Some(hub));
    assert_eq!(labels.len(), 4, "the hub and its three leaves: {labels:?}");
    assert!(labels.iter().all(|label| label.0 != alone));
}

#[test]
fn a_layout_settles_and_stops() {
    let mut snapshot = star(40);
    let mut simulation = Simulation::default();
    let mut frames = 0_u32;
    while !simulation.is_sleeping() {
        simulation.step(&mut snapshot, None);
        frames = frames.saturating_add(1);
        assert!(frames < 1_000, "the layout still moves after 1000 frames");
    }
    assert!(
        snapshot
            .nodes
            .iter()
            .all(|node| node.position.x.is_finite() && node.position.y.is_finite())
    );
}

#[test]
fn dragging_warms_the_layout_without_restarting_it() {
    let mut snapshot = star(10);
    let mut simulation = Simulation::default();
    while !simulation.is_sleeping() {
        simulation.step(&mut snapshot, None);
    }
    let before: Vec<_> = snapshot.nodes.iter().map(|node| node.position).collect();
    simulation.reheat();
    simulation.step(&mut snapshot, Some(0));
    let moved = snapshot
        .nodes
        .iter()
        .zip(before)
        .map(|(node, start)| (node.position.x - start.x).hypot(node.position.y - start.y))
        .fold(0., f32::max);
    assert!(moved < 4., "a settled layout jumped by {moved}px");
}

#[test]
fn a_whole_graph_on_a_phone_still_names_its_hubs() {
    let mut snapshot = star(6);
    spread(&mut snapshot);
    let hub = index_of(&snapshot, "hub.md");
    assert_eq!(
        visible_labels(&snapshot.nodes, camera(0.3), VIEWPORT, None, 0),
        []
    );
    let landmarks = visible_labels(&snapshot.nodes, camera(0.3), VIEWPORT, None, 1);
    assert_eq!(landmarks, [(hub, 1.0)]);
}
