//! Static Base graph styles cross the bridge once. Animation frames carry coordinates only.
use crate::{FfiError, Result, Vault};
use datalith_core::base::{BaseDefinition, GraphColor};
use datalith_vault::base::{
    graph::{self, GraphSnapshot, Point, Simulation, ViewEdgeStyle},
    load_snapshot,
};
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy, PartialEq, Debug, uniffi::Record)]
pub struct GraphTint {
    pub red: f32,
    pub green: f32,
    pub blue: f32,
    pub alpha: f32,
}
impl From<GraphColor> for GraphTint {
    fn from(c: GraphColor) -> Self {
        Self {
            red: c.red,
            green: c.green,
            blue: c.blue,
            alpha: c.alpha,
        }
    }
}

#[derive(Clone, Copy, uniffi::Record)]
pub struct GraphPoint {
    pub x: f32,
    pub y: f32,
}
impl From<Point> for GraphPoint {
    fn from(p: Point) -> Self {
        Self { x: p.x, y: p.y }
    }
}

#[derive(uniffi::Record)]
pub struct GraphNode {
    pub path: String,
    pub label: String,
    pub class_name: Option<String>,
    pub orphan: bool,
    pub color: Option<GraphTint>,
    pub border: Option<GraphTint>,
    pub border_width: f32,
    pub pressed_color: Option<GraphTint>,
    pub pressed_scale: f32,
    pub pressed_border: Option<GraphTint>,
    pub pressed_border_width: f32,
    pub radius: f32,
    pub position: GraphPoint,
}

#[derive(uniffi::Record)]
pub struct GraphEdge {
    pub source: u32,
    pub target: u32,
    pub reciprocal: bool,
}

#[derive(uniffi::Record)]
pub struct EdgePaint {
    pub color: Option<GraphTint>,
    pub width: f32,
}
impl From<ViewEdgeStyle> for EdgePaint {
    fn from(s: ViewEdgeStyle) -> Self {
        Self {
            color: s.color.map(Into::into),
            width: s.width,
        }
    }
}

#[derive(uniffi::Record)]
pub struct GraphClass {
    pub name: String,
    pub color: Option<GraphTint>,
}

#[derive(uniffi::Record)]
pub struct ForceSettings {
    pub center_strength: f32,
    pub repulsion_strength: f32,
    pub link_strength: f32,
    pub link_distance: f32,
}

#[derive(uniffi::Record)]
pub struct GraphModel {
    pub nodes: Vec<GraphNode>,
    pub edges: Vec<GraphEdge>,
    pub legend: Vec<GraphClass>,
    pub physics: ForceSettings,
    pub edge: EdgePaint,
    pub outgoing: EdgePaint,
    pub incoming: EdgePaint,
    pub both: EdgePaint,
    pub arrows: bool,
    pub summaries: Vec<String>,
}

#[derive(uniffi::Record)]
pub struct GraphPage {
    pub model: GraphModel,
    pub layout: Arc<GraphLayout>,
}

#[uniffi::export]
impl Vault {
    pub async fn graph(&self, path: &str, view: &str) -> Result<GraphPage> {
        let def = BaseDefinition::parse(&self.read(path)?).map_err(FfiError::from_error)?;
        let base = load_snapshot(def, Some(view), self.catalog.clone(), &[])
            .await
            .map_err(FfiError::from_error)?;
        let mut config = base.definition.views[base.view_index]
            .as_graph()
            .ok_or_else(|| FfiError::from_error("This view is not a graph"))?
            .clone();
        // Supply touch defaults before class resolution so explicit YAML overrides still win.
        for style in [&mut config.display.node, &mut config.display.orphan.node] {
            style.hover.size.get_or_insert(1.25);
            style.border.width.get_or_insert(1.0);
        }
        let root = self.catalog.root();
        let snapshot = graph::build(&config, &root, &base);
        let classes: std::collections::HashMap<_, _> = base
            .rows
            .iter()
            .filter_map(|row| {
                let index = row.class_hits.iter().position(|hit| *hit)?;
                Some((
                    root.join(&row.path),
                    config.classes.get(index)?.name.clone(),
                ))
            })
            .collect();
        let model = GraphModel {
            nodes: snapshot
                .nodes
                .iter()
                .map(|n| GraphNode {
                    path: self.relative(&n.path),
                    label: n.label.clone(),
                    class_name: classes.get(&n.path).cloned(),
                    orphan: n.orphan,
                    color: n.color.map(Into::into),
                    border: n.border_color.map(Into::into),
                    border_width: n.border_width,
                    pressed_color: n.hover_color.map(Into::into),
                    pressed_scale: n.hover_size,
                    pressed_border: n.hover_border_color.map(Into::into),
                    pressed_border_width: n.hover_border_width,
                    radius: n.radius,
                    position: n.position.into(),
                })
                .collect(),
            edges: snapshot
                .edges
                .iter()
                .map(|e| GraphEdge {
                    source: e.source as u32,
                    target: e.target as u32,
                    reciprocal: e.reciprocal,
                })
                .collect(),
            legend: snapshot
                .legend
                .iter()
                .map(|l| GraphClass {
                    name: l.name.clone(),
                    color: l.color.map(Into::into),
                })
                .collect(),
            physics: ForceSettings {
                center_strength: snapshot.physics.center.strength,
                repulsion_strength: snapshot.physics.repulsion.strength,
                link_strength: snapshot.physics.link.strength,
                link_distance: snapshot.physics.link.distance,
            },
            edge: EdgePaint {
                color: snapshot.edge_color.map(Into::into),
                width: snapshot.edge_width,
            },
            outgoing: snapshot.edge_hover_outgoing.into(),
            incoming: snapshot.edge_hover_incoming.into(),
            both: snapshot.edge_hover_both.into(),
            arrows: snapshot.arrow,
            summaries: snapshot.summaries.clone(),
        };
        Ok(GraphPage {
            model,
            layout: Arc::new(GraphLayout(Mutex::new(LayoutState {
                snapshot,
                simulation: Simulation::default(),
                dragging: false,
            }))),
        })
    }
}

struct LayoutState {
    snapshot: GraphSnapshot,
    simulation: Simulation,
    dragging: bool,
}

#[derive(uniffi::Object)]
pub struct GraphLayout(Mutex<LayoutState>);

#[derive(uniffi::Record)]
pub struct GraphFrame {
    pub positions: Vec<GraphPoint>,
    pub settled: bool,
}

#[uniffi::export]
impl GraphLayout {
    /// Pin on down, move in world coordinates after slop, then reheat on release.
    pub fn advance(&self, pinned: Option<u32>, moved_to: Option<GraphPoint>) -> GraphFrame {
        let mut state = self.0.lock().unwrap_or_else(|err| err.into_inner());
        let LayoutState {
            snapshot,
            simulation,
            dragging,
        } = &mut *state;
        let index = pinned.map(|i| i as usize);
        if let (Some(node), Some(p)) = (index.and_then(|i| snapshot.nodes.get_mut(i)), moved_to) {
            node.position = Point { x: p.x, y: p.y };
            node.velocity = Point::default();
            *dragging = true;
            simulation.reheat();
        } else if index.is_none() && std::mem::take(dragging) {
            simulation.reheat();
        }
        simulation.step(snapshot, index);
        GraphFrame {
            positions: snapshot.nodes.iter().map(|n| n.position.into()).collect(),
            settled: simulation.is_sleeping(),
        }
    }
}
