pub(super) use datalith_vault::base::graph::{GraphSnapshot, LegendEntry, ViewEdge, ViewNode};
use gpui_kit::Point;

pub(super) struct GraphFocus {
    source: usize,
    included_nodes: Vec<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum IncidentDirection {
    Outgoing,
    Incoming,
    Both,
}

impl GraphFocus {
    pub(super) fn new(snapshot: &GraphSnapshot, source: usize) -> Self {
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

    pub(super) fn includes_node(&self, node: usize) -> bool {
        self.included_nodes.get(node).copied().unwrap_or(false)
    }

    pub(super) const fn direction_of(&self, edge: &ViewEdge) -> Option<IncidentDirection> {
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

pub(super) fn hit_test_nodes(nodes: &[ViewNode], world: Point<f32>) -> Option<usize> {
    nodes.iter().enumerate().rev().find_map(|(index, node)| {
        let dx = world.x - node.position.x;
        let dy = world.y - node.position.y;
        (dx.mul_add(dx, dy * dy) <= node.radius * node.radius).then_some(index)
    })
}

pub(super) const ALL_LABELS_MIN_ZOOM: f32 = 2.5;
pub(super) const NODE_LABEL_WIDTH: f32 = 240.0;

pub(super) fn label_node_indices(
    nodes: &[ViewNode],
    camera: super::camera::Camera,
    viewport: Point<f32>,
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
