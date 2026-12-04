//! Focus, hit-testing and labels of the graph.
//!
//! What a pointed or selected node brings forward: its neighbours, its edges' directions, the
//! labels shown, and which node is under a point. Moved from
//! `crates/datalith-ui/src/viewers/base/graph/model.rs`; mobile's `GraphSession` uses the same.

use super::Point;
use super::camera::GraphCamera;
use super::model::{GraphSnapshot, ViewEdge, ViewNode};

/// From this zoom on, every node in the viewport has its label; below it, only the focus does.
pub const ALL_LABELS_MIN_ZOOM: f32 = 2.5;

/// A node and its neighbours.
pub struct GraphFocus {
    source: usize,
    included_nodes: Vec<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IncidentDirection {
    Outgoing,
    Incoming,
    Both,
}

impl GraphFocus {
    #[must_use]
    pub fn new(snapshot: &GraphSnapshot, source: usize) -> Self {
        let mut included_nodes = vec![false; snapshot.nodes.len()];
        if let Some(included) = included_nodes.get_mut(source) {
            *included = true;
        }
        for edge in &snapshot.edges {
            let sibling = match (edge.source == source, edge.target == source) {
                (true, _) => edge.target,
                (_, true) => edge.source,
                _ => continue,
            };
            if let Some(included) = included_nodes.get_mut(sibling) {
                *included = true;
            }
        }
        Self {
            source,
            included_nodes,
        }
    }

    #[must_use]
    pub const fn source(&self) -> usize {
        self.source
    }

    #[must_use]
    pub fn includes_node(&self, node: usize) -> bool {
        self.included_nodes.get(node).copied().unwrap_or(false)
    }

    #[must_use]
    pub const fn direction_of(&self, edge: &ViewEdge) -> Option<IncidentDirection> {
        match (
            edge.reciprocal,
            edge.source == self.source,
            edge.target == self.source,
        ) {
            (true, source_adjacent, target_adjacent) if source_adjacent || target_adjacent => {
                Some(IncidentDirection::Both)
            }
            (false, true, _) => Some(IncidentDirection::Outgoing),
            (false, false, true) => Some(IncidentDirection::Incoming),
            _ => None,
        }
    }
}

/// The topmost node (the last drawn) whose circle holds `world`.
#[must_use]
pub fn hit_test_nodes(nodes: &[ViewNode], world: Point) -> Option<usize> {
    nodes.iter().enumerate().rev().find_map(|(index, node)| {
        let dx = world.x - node.position.x;
        let dy = world.y - node.position.y;
        (dx.mul_add(dx, dy * dy) <= node.radius * node.radius).then_some(index)
    })
}

/// The nodes that show a label: under [`ALL_LABELS_MIN_ZOOM`], the hovered one only; from it on,
/// every node whose circle meets the viewport.
#[must_use]
pub fn label_node_indices(
    nodes: &[ViewNode],
    camera: GraphCamera,
    viewport: Point,
    hovered_node: Option<usize>,
) -> Vec<usize> {
    if camera.zoom < ALL_LABELS_MIN_ZOOM {
        return hovered_node
            .filter(|index| *index < nodes.len())
            .into_iter()
            .collect();
    }

    nodes
        .iter()
        .enumerate()
        .filter_map(|(index, node)| {
            let center = camera.world_to_screen(node.position, viewport);
            let radius = node.radius
                * if hovered_node == Some(index) {
                    node.hover_size
                } else {
                    1.0
                }
                * camera.zoom;
            (center.x + radius >= 0.0
                && center.x - radius <= viewport.x
                && center.y + radius >= 0.0
                && center.y - radius <= viewport.y)
                .then_some(index)
        })
        .collect()
}
