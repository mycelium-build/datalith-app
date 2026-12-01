//! Hit testing and selection styling over the current simulation positions.
use super::{GraphCamera, GraphPoint, GraphSimulation, Layout};

// Source: crates/datalith-ui/src/viewers/base/graph/model.rs (IncidentDirection).
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum GraphDirection {
    Outgoing,
    Incoming,
    Both,
}

#[derive(Clone, Copy, Debug, uniffi::Record)]
pub struct GraphIncident {
    pub edge: u32,
    pub direction: GraphDirection,
}

// Source: crates/datalith-ui/src/viewers/base/graph/model.rs (GraphFocus).
#[derive(Debug, uniffi::Record)]
pub struct GraphFocus {
    pub included_nodes: Vec<bool>,
    pub incident_edges: Vec<GraphIncident>,
}

impl Layout {
    // Source: crates/datalith-ui/src/viewers/base/graph/model.rs (GraphFocus::new, direction_of).
    fn focus(&self, source: u32) -> GraphFocus {
        let mut focus = GraphFocus {
            included_nodes: vec![false; self.nodes.len()],
            incident_edges: Vec::new(),
        };
        let Ok(source) = usize::try_from(source) else {
            return focus;
        };
        let Some(selected) = focus.included_nodes.get_mut(source) else {
            return focus;
        };
        *selected = true;
        for (index, edge) in self.edges.iter().enumerate() {
            let (sibling, direction) = if edge.source == source {
                (edge.target, GraphDirection::Outgoing)
            } else if edge.target == source {
                (edge.source, GraphDirection::Incoming)
            } else {
                continue;
            };
            if let Some(included) = focus.included_nodes.get_mut(sibling) {
                *included = true;
            }
            focus.incident_edges.push(GraphIncident {
                edge: u32::try_from(index).unwrap_or(u32::MAX),
                direction: if edge.reciprocal {
                    GraphDirection::Both
                } else {
                    direction
                },
            });
        }
        focus
    }
}

#[uniffi::export]
impl GraphSimulation {
    // Source: crates/datalith-ui/src/viewers/base/graph/model.rs (hit_test_nodes).
    #[must_use]
    pub fn hit_test(&self, world: GraphPoint) -> Option<u32> {
        self.state()
            .layout
            .nodes
            .iter()
            .enumerate()
            .rev()
            .find_map(|(i, node)| {
                let dx = world.x - node.position.x;
                let dy = world.y - node.position.y;
                (dx.mul_add(dx, dy * dy) <= node.radius * node.radius)
                    .then(|| u32::try_from(i).ok())
                    .flatten()
            })
    }

    #[must_use]
    pub fn focus(&self, selected: u32) -> GraphFocus {
        self.state().layout.focus(selected)
    }

    /// The selection and its neighbors have labels at any zoom. At 2.5× all
    /// nodes intersecting the viewport gain labels, as on desktop.
    // Source: crates/datalith-ui/src/viewers/base/graph/model.rs (label_node_indices).
    #[must_use]
    pub fn label_nodes(
        &self,
        camera: GraphCamera,
        viewport: GraphPoint,
        selected: Option<u32>,
    ) -> Vec<u32> {
        let state = self.state();
        let focus = selected.map(|i| state.layout.focus(i));
        state
            .layout
            .nodes
            .iter()
            .enumerate()
            .filter_map(|(i, node)| {
                let index = u32::try_from(i).ok()?;
                if focus.as_ref().and_then(|f| f.included_nodes.get(i)) == Some(&true) {
                    return Some(index);
                }
                if camera.zoom < 2.5 {
                    return None;
                }
                let x = node
                    .position
                    .x
                    .mul_add(camera.zoom, viewport.x / 2.0 + camera.pan.x);
                let y = node
                    .position
                    .y
                    .mul_add(camera.zoom, viewport.y / 2.0 + camera.pan.y);
                let r = node.radius * camera.zoom;
                (x + r >= 0.0 && x - r <= viewport.x && y + r >= 0.0 && y - r <= viewport.y)
                    .then_some(index)
            })
            .collect()
    }
}
