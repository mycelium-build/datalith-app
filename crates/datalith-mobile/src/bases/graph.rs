//! Static styles cross the boundary once. Frames contain only little-endian f32 pairs.
use super::{BaseSnapshot, base, number};
use datalith_core::base::{GraphColor, GraphConfig};
use datalith_vault::graph::{
    Point,
    camera::Camera,
    model::{self, GraphSnapshot, ViewEdgeStyle},
    physics::mobile::Simulation,
    point, snapshot,
};
use std::{
    path::Path,
    sync::{Arc, Mutex, MutexGuard},
    time::Duration,
};

#[derive(uniffi::Record)]
pub struct GraphNode {
    pub path: String,
    pub label: String,
    pub class_index: Option<u32>,
    pub orphan: bool,
    pub radius: f32,
    pub color: Option<u32>,
    pub border: GraphStroke,
    pub hover_size: f32,
    pub hover_color: Option<u32>,
    pub hover_border: GraphStroke,
    /// Radius at unit zoom. Draw at `max(0.75, display_radius * sqrt(zoom))`.
    #[uniffi(default = 4.95)]
    pub display_radius: f32,
}
#[derive(uniffi::Record)]
pub struct GraphEdge {
    pub source: u32,
    pub target: u32,
    pub reciprocal: bool,
}
#[derive(uniffi::Record)]
pub struct GraphStroke {
    pub width: f32,
    pub color: Option<u32>,
}
#[derive(uniffi::Record)]
pub struct GraphLegend {
    pub name: String,
    pub color: Option<u32>,
}
#[derive(uniffi::Record)]
pub struct GraphModel {
    pub nodes: Vec<GraphNode>,
    pub edges: Vec<GraphEdge>,
    pub arrow: bool,
    pub stroke: GraphStroke,
    pub outgoing: GraphStroke,
    pub incoming: GraphStroke,
    pub both: GraphStroke,
    pub legend: Vec<GraphLegend>,
    pub summaries: Vec<String>,
    /// None selects the platform hairline, including when stroke.width defaults to 1.
    #[uniffi(default = None)]
    pub edge_width: Option<f32>,
}

#[derive(uniffi::Record)]
pub struct GraphFrame {
    pub positions: Vec<u8>,
    pub settled: bool,
}
#[derive(uniffi::Record, Clone, Copy)]
pub struct GraphCamera {
    pub zoom: f32,
    pub pan_x: f32,
    pub pan_y: f32,
}

struct State {
    layout: GraphSnapshot,
    simulation: Simulation,
}

#[derive(uniffi::Object)]
pub struct MobileGraph {
    state: Mutex<State>,
    pub(super) empty: bool,
    radii: Vec<f32>,
    edge_width: Option<f32>,
}

fn display_radii(layout: &GraphSnapshot, config: &GraphConfig) -> Vec<f32> {
    let mut degrees = vec![0.0_f32; layout.nodes.len()];
    for edge in &layout.edges {
        for index in [edge.source, edge.target] {
            if let Some(degree) = degrees.get_mut(index) {
                *degree += 1.0;
            }
        }
    }
    layout
        .nodes
        .iter()
        .zip(degrees)
        .map(|(node, degree)| {
            let base = &config.display.node;
            if node.orphan {
                return 4.95 * config.display.orphan.node.size.unwrap_or(1.0);
            }
            let class_size = node
                .class_index
                .and_then(|i| config.classes.get(i))
                .and_then(|class| class.node.size)
                .unwrap_or(1.0);
            let weight = if base.proportional {
                (0.375 * (degree + 1.0).sqrt()).clamp(1.0, 3.75)
            } else {
                1.0
            };
            4.95 * weight * base.size.unwrap_or(1.0) * class_size
        })
        .collect()
}

impl MobileGraph {
    pub(super) fn from_base(base: &BaseSnapshot) -> Option<Arc<Self>> {
        let config = base.definition.views.get(base.view_index)?.as_graph()?;
        let rows = base
            .rows
            .iter()
            .map(|r| (r.path.clone(), r.links.clone(), r.class_hits.clone()));
        let summaries = base
            .summaries
            .iter()
            .map(base::summary_entry_text)
            .collect();
        Some(Arc::new(Self::new(
            config,
            snapshot::build(config, Path::new(""), rows, summaries),
        )))
    }
    fn new(config: &GraphConfig, layout: GraphSnapshot) -> Self {
        Self {
            radii: display_radii(&layout, config),
            edge_width: config.display.edge.width,
            empty: layout.nodes.is_empty(),
            state: Mutex::new(State {
                simulation: Simulation::new(&layout),
                layout,
            }),
        }
    }
    fn state(&self) -> MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

// Graph components are normalized. The conversion rounds and saturates to one byte.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::as_conversions
)]
fn rgba(c: GraphColor) -> u32 {
    u32::from_be_bytes([c.red, c.green, c.blue, c.alpha].map(|x| (x * 255.).round() as u8))
}
fn stroke(style: ViewEdgeStyle) -> GraphStroke {
    GraphStroke {
        width: style.width,
        color: style.color.map(rgba),
    }
}
fn index(i: u32) -> usize {
    usize::try_from(i).unwrap_or(usize::MAX)
}

#[uniffi::export]
impl MobileGraph {
    #[must_use]
    pub fn model(&self) -> GraphModel {
        let g = &self.state().layout;
        GraphModel {
            nodes: g
                .nodes
                .iter()
                .zip(&self.radii)
                .map(|(n, &display_radius)| GraphNode {
                    display_radius,
                    path: base::path_text(&n.relative_path),
                    label: n.label.clone(),
                    class_index: n.class_index.map(number),
                    orphan: n.orphan,
                    radius: n.radius,
                    color: n.color.map(rgba),
                    border: GraphStroke {
                        color: n.border_color.map(rgba),
                        width: n.border_width,
                    },
                    hover_size: n.hover_size,
                    hover_color: n.hover_color.map(rgba),
                    hover_border: GraphStroke {
                        color: n.hover_border_color.map(rgba),
                        width: n.hover_border_width,
                    },
                })
                .collect(),
            edges: g
                .edges
                .iter()
                .map(|e| GraphEdge {
                    source: number(e.source),
                    target: number(e.target),
                    reciprocal: e.reciprocal,
                })
                .collect(),
            arrow: g.arrow,
            stroke: GraphStroke {
                color: g.edge_color.map(rgba),
                width: g.edge_width,
            },
            outgoing: stroke(g.edge_hover_outgoing),
            incoming: stroke(g.edge_hover_incoming),
            both: stroke(g.edge_hover_both),
            legend: g
                .legend
                .iter()
                .map(|l| GraphLegend {
                    name: l.name.clone(),
                    color: l.color.map(rgba),
                })
                .collect(),
            summaries: g.summaries.clone(),
            edge_width: self.edge_width,
        }
    }

    /// Call on the app's serial worker, at most once per display frame. Zero reads without stepping. Allow one millisecond per requested simulation step.
    #[must_use]
    pub fn advance(&self, budget_micros: u32, pinned: Option<u32>) -> GraphFrame {
        let State { simulation, layout } = &mut *self.state();
        simulation.advance(
            layout,
            pinned.map(index),
            Duration::from_micros(u64::from(budget_micros.min(16_000))),
        );
        let mut positions = Vec::with_capacity(layout.nodes.len().saturating_mul(8));
        for n in &layout.nodes {
            positions.extend(n.position.x.to_le_bytes());
            positions.extend(n.position.y.to_le_bytes());
        }
        GraphFrame {
            positions,
            settled: self.empty || simulation.is_sleeping(),
        }
    }

    pub fn move_node(&self, node: u32, x: f32, y: f32) -> bool {
        if !x.is_finite() || !y.is_finite() {
            return false;
        }
        let mut state = self.state();
        let Some(n) = state.layout.nodes.get_mut(index(node)) else {
            return false;
        };
        n.position = point(x, y);
        n.velocity = Point::default();
        state.simulation.reheat();
        true
    }

    #[must_use]
    pub fn fit(&self, width: f32, height: f32) -> GraphCamera {
        let mut c = Camera::default();
        c.fit_with_minimum(&self.state().layout.nodes, point(width, height), 0.0);
        GraphCamera {
            zoom: c.zoom,
            pan_x: c.pan.x,
            pan_y: c.pan.y,
        }
    }
    #[must_use]
    pub fn hit_test(&self, x: f32, y: f32) -> Option<u32> {
        model::hit_test_nodes(&self.state().layout.nodes, point(x, y)).map(number)
    }
    #[must_use]
    pub fn neighbours(&self, node: u32) -> Vec<u32> {
        let g = &self.state().layout;
        let source = index(node);
        let focus = model::GraphFocus::new(g, source);
        (0..g.nodes.len())
            .filter(|&i| i != source && focus.includes_node(i))
            .map(number)
            .collect()
    }
    #[must_use]
    pub fn labels(
        &self,
        camera: GraphCamera,
        width: f32,
        height: f32,
        focused: Option<u32>,
    ) -> Vec<u32> {
        let c = Camera {
            zoom: camera.zoom,
            pan: point(camera.pan_x, camera.pan_y),
        };
        let mut labels = model::label_node_indices(
            &self.state().layout.nodes,
            c,
            point(width, height),
            focused.map(index),
        );
        if let Some(node) = focused {
            labels.extend(self.neighbours(node).into_iter().map(index));
            labels.sort_unstable();
            labels.dedup();
        }
        labels.into_iter().map(number).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    #[allow(clippy::unwrap_used)]
    fn graph_display_radius_and_explicit_width() {
        let definition = datalith_vault::VaultCatalog::parse_base(
            "views: [{type: graph, name: Graph, classes: [{name: Focus, filters: 'priority == 1', node: {size: 1.5}}]}]",
        ).unwrap();
        let mut config = definition
            .views
            .first()
            .unwrap()
            .as_graph()
            .unwrap()
            .clone();
        let build = |config: &GraphConfig, count: usize| {
            let rows = (0..=count).map(|i| {
                let links = if i == 0 { vec![] } else { vec!["0.md".into()] };
                (format!("{i}.md").into(), links, vec![i == 0])
            });
            let layout = snapshot::build(config, Path::new(""), rows, vec![]);
            let graph = MobileGraph::new(config, layout);
            let model = graph.model();
            (
                model.nodes.first().unwrap().display_radius,
                model.edge_width,
            )
        };
        for (links, weight) in [
            (0, 1.0),
            (7, 1.060_660_1),
            (16, 1.546_164_6),
            (64, 3.023_346_7),
            (150, 3.75),
        ] {
            let (radius, width) = build(&config, links);
            let scale = if links == 0 { 1.0 } else { 1.5 };
            assert!(f32::mul_add(4.95 * weight, -scale, radius).abs() < 0.0001);
            assert_eq!(width, None);
        }
        config.display.node.proportional = false;
        config.display.node.size = Some(2.0);
        config.display.edge.width = Some(1.0);
        let (radius, width) = build(&config, 64);
        assert!((radius - 14.85).abs() < 0.0001);
        assert_eq!(width, Some(1.0));
    }

    #[test]
    #[allow(clippy::unwrap_used, clippy::print_stderr)]
    fn graph_frame_cost() {
        let definition =
            datalith_vault::VaultCatalog::parse_base("views: [{type: graph, name: Network}]")
                .unwrap();
        let config = definition.views.first().unwrap().as_graph().unwrap();
        for count in [100_usize, 1000, 5000] {
            let rows = (0..count).map(|i| {
                let j = i.saturating_add(1) % count;
                (format!("{i}.md").into(), vec![format!("{j}.md")], vec![])
            });
            let start = Instant::now();
            let graph =
                MobileGraph::new(config, snapshot::build(config, Path::new(""), rows, vec![]));
            let model = graph.model();
            let build = start.elapsed();
            assert_eq!(model.nodes.len(), count);
            assert_eq!(model.edges.len(), count);
            assert_eq!(graph.neighbours(0), [1, number(count.saturating_sub(1))]);
            let first = graph.advance(0, None);
            let mut times = vec![];
            for _ in 0..30 {
                let before = Instant::now();
                let frame = graph.advance(4000, None);
                times.push(before.elapsed());
                assert_eq!(frame.positions.len(), count.saturating_mul(8));
            }
            times.sort_unstable();
            let now = Instant::now();
            let last = graph.advance(0, None);
            let pack = now.elapsed();
            assert_ne!(first.positions, last.positions);
            eprintln!(
                "{count} nodes: build {build:?}, median {:?}, p95 {:?}, max {:?}, pack {pack:?}, {} B",
                times.get(15),
                times.get(28),
                times.last(),
                last.positions.len()
            );
        }
    }
}
