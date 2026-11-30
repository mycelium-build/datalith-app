//! Render-independent Base graph snapshot and Barnes-Hut force layout.

mod model;
mod physics;
mod snapshot;

pub use model::{GraphSnapshot, LegendEntry, ViewEdge, ViewEdgeStyle, ViewNode};
pub use physics::Simulation;

use super::{BaseSnapshot, summary_entry_text};
use datalith_core::base::GraphConfig;
use std::path::Path;

#[derive(Clone, Copy, Debug, Default)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

const fn point(x: f32, y: f32) -> Point {
    Point { x, y }
}

/// Resolves class membership, styles, links and legends from the evaluated view.
#[must_use]
pub fn build(config: &GraphConfig, root: &Path, snapshot: &BaseSnapshot) -> GraphSnapshot {
    let rows = snapshot
        .rows
        .iter()
        .map(|row| (row.path.clone(), row.links.clone(), row.class_hits.clone()));
    snapshot::build(
        config,
        root,
        rows,
        snapshot.summaries.iter().map(summary_entry_text).collect(),
    )
}
