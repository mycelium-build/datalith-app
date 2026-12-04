pub(super) use datalith_vault::base::graph::{
    GraphCamera as Camera, GraphFocus, GraphSnapshot, IncidentDirection, LegendEntry,
    hit_test_nodes, label_node_indices,
};
use gpui_kit::{Point, point};

pub(super) const NODE_LABEL_WIDTH: f32 = 240.0;

/// A GPUI point in the graph's own point type.
pub(super) const fn graph_point(p: Point<f32>) -> datalith_vault::base::graph::Point {
    datalith_vault::base::graph::point(p.x, p.y)
}

/// A graph point as a GPUI point.
pub(super) const fn ui_point(p: datalith_vault::base::graph::Point) -> Point<f32> {
    point(p.x, p.y)
}
