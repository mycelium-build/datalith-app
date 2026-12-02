//! Native graph geometry and simulation. Coordinates are in world units until fit is applied.
mod camera;
mod focus;
pub use focus::*;
mod model;
mod physics;
mod snapshot;

pub use camera::GraphCamera;
use datalith_core::base::{GraphColor, GraphPhysics};
use model::{BASE_NODE_RADIUS, deterministic_position};
use physics::Simulation;
pub(super) use snapshot::build;
use std::sync::{Arc, Mutex, MutexGuard};

// Source: crates/datalith-ui/src/viewers/base/graph/model.rs
#[derive(Clone, Copy, Default, PartialEq, Debug, uniffi::Record)]
pub struct GraphPoint {
    pub x: f32,
    pub y: f32,
}

const fn point(x: f32, y: f32) -> GraphPoint {
    GraphPoint { x, y }
}

/// Nonlinear sRGB channels in [0, 1]. Core resolves OKLCH while parsing the Base.
// Source: crates/datalith-core/src/base/graph/color.rs
#[derive(Clone, Copy, PartialEq, Debug, uniffi::Record)]
pub struct GraphRgba {
    pub red: f32,
    pub green: f32,
    pub blue: f32,
    pub alpha: f32,
}

impl From<GraphColor> for GraphRgba {
    fn from(c: GraphColor) -> Self {
        Self {
            red: c.red,
            green: c.green,
            blue: c.blue,
            alpha: c.alpha,
        }
    }
}

// Source: crates/datalith-ui/src/viewers/base/graph/model.rs
#[derive(Clone, Debug, uniffi::Record)]
pub struct GraphNode {
    pub path: String,
    pub label: String,
    pub category: Option<String>,
    pub orphan: bool,
    /// Absent colours use the active theme's default (muted for orphan nodes).
    pub color: Option<GraphRgba>,
    pub radius: f32,
    pub border_color: Option<GraphRgba>,
    pub border_width: f32,
    pub hover_color: Option<GraphRgba>,
    pub hover_size: f32,
    pub hover_border_color: Option<GraphRgba>,
    pub hover_border_width: f32,
}

// Source: crates/datalith-ui/src/viewers/base/graph/model.rs
#[derive(Clone, Copy, Debug, uniffi::Record)]
pub struct GraphEdge {
    pub source: u32,
    pub target: u32,
    pub reciprocal: bool,
}

// Source: crates/datalith-ui/src/viewers/base/graph/model.rs
#[derive(Clone, Debug, uniffi::Record)]
pub struct GraphEdgeStyle {
    pub color: Option<GraphRgba>,
    pub width: f32,
}

// Source: crates/datalith-ui/src/viewers/base/graph/model.rs
#[derive(Clone, Debug, uniffi::Record)]
pub struct GraphLegendEntry {
    pub name: String,
    pub color: Option<GraphRgba>,
}

// Source: crates/datalith-ui/src/viewers/base/graph/model.rs
#[derive(Clone, Debug, uniffi::Record)]
pub struct GraphData {
    pub nodes: Vec<GraphNode>,
    pub edges: Vec<GraphEdge>,
    pub edge: GraphEdgeStyle,
    pub outgoing: GraphEdgeStyle,
    pub incoming: GraphEdgeStyle,
    pub both: GraphEdgeStyle,
    pub arrow: bool,
    pub legend: Vec<GraphLegendEntry>,
}

#[derive(Debug, uniffi::Object)]
pub struct GraphSnapshot {
    data: GraphData,
    physics: GraphPhysics,
}

#[uniffi::export]
impl GraphSnapshot {
    #[must_use]
    pub fn data(&self) -> GraphData {
        self.data.clone()
    }

    /// Zero uses the desktop FNV offset. Relative paths keep placement stable across vault copies.
    #[must_use]
    pub fn simulation(&self, seed: u64) -> Arc<GraphSimulation> {
        let count = self.data.nodes.len();
        let nodes = self
            .data
            .nodes
            .iter()
            .map(|n| Body {
                path: n.path.clone(),
                position: deterministic_position(&n.path, count, seed),
                velocity: GraphPoint::default(),
                radius: n.radius,
                center_weight: n.radius / BASE_NODE_RADIUS,
            })
            .collect();
        let edges = self
            .data
            .edges
            .iter()
            .map(|e| Link {
                reciprocal: e.reciprocal,
                source: usize::try_from(e.source).unwrap_or(usize::MAX),
                target: usize::try_from(e.target).unwrap_or(usize::MAX),
            })
            .collect();
        Arc::new(GraphSimulation {
            state: Mutex::new(SimState {
                layout: Layout {
                    nodes,
                    edges,
                    physics: self.physics,
                    seed,
                },
                simulation: Simulation::default(),
                pinned: None,
                ticks: 0.0,
            }),
        })
    }
}

// Source: crates/datalith-ui/src/viewers/base/graph/model.rs
struct Body {
    path: String,
    position: GraphPoint,
    velocity: GraphPoint,
    center_weight: f32,
    radius: f32,
}

struct Link {
    reciprocal: bool,
    source: usize,
    target: usize,
}
struct Layout {
    nodes: Vec<Body>,
    edges: Vec<Link>,
    physics: GraphPhysics,
    seed: u64,
}

struct SimState {
    layout: Layout,
    simulation: Simulation,
    pinned: Option<usize>,
    ticks: f64,
}

impl SimState {
    fn step(&mut self, dt: f64) -> bool {
        let Self {
            layout,
            simulation,
            pinned,
            ticks,
        } = self;
        if dt.is_finite() && dt > 0.0 {
            *ticks = dt.min(0.25).mul_add(60.0, *ticks);
            // dt is capped at fifteen ticks, plus the previous fractional tick.
            for _ in 0..15 {
                if *ticks < 1.0 {
                    break;
                }
                simulation.step(layout, *pinned);
                *ticks -= 1.0;
            }
        }
        !layout.nodes.is_empty() && !simulation.is_sleeping()
    }
}

#[derive(uniffi::Object)]
pub struct GraphSimulation {
    state: Mutex<SimState>,
}

impl GraphSimulation {
    fn state(&self) -> MutexGuard<'_, SimState> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

#[uniffi::export]
impl GraphSimulation {
    /// Advance by elapsed seconds at 60 desktop ticks/second. Catch up at most 250ms
    /// after a suspended frame. Returns true while more frames are needed.
    pub fn step(&self, dt: f64) -> bool {
        self.state().step(dt)
    }

    /// World coordinates in GraphData.nodes order.
    #[must_use]
    pub fn positions(&self) -> Vec<GraphPoint> {
        self.state()
            .layout
            .nodes
            .iter()
            .map(|node| node.position)
            .collect()
    }

    /// Pass None to release the dragged node.
    pub fn pin(&self, node: Option<u32>) {
        let mut state = self.state();
        state.pinned = node
            .and_then(|n| usize::try_from(n).ok())
            .filter(|n| *n < state.layout.nodes.len());
    }

    pub fn drag(&self, position: GraphPoint) {
        let mut state = self.state();
        let Some(index) = state.pinned else { return };
        if position.x.is_finite()
            && position.y.is_finite()
            && let Some(node) = state.layout.nodes.get_mut(index)
        {
            node.position = position;
            node.velocity = GraphPoint::default();
            state.simulation.reheat();
        }
    }

    pub fn reheat(&self) {
        self.state().simulation.reheat();
    }

    /// screen = viewport / 2 + pan + world * zoom.
    #[must_use]
    pub fn fit(&self, viewport: GraphPoint) -> GraphCamera {
        let mut camera = GraphCamera::default();
        camera.fit(&self.state().layout.nodes, viewport);
        camera
    }
}
