use std::path::PathBuf;

use super::{Point, point};

use conv::{ConvAsUtil, UnwrapOrInf};

use datalith_core::base::{
    BorderStyle as GraphBorderStyle, ClassStyle, GraphColor, GraphPhysics,
    NodeStyle as GraphNodeStyle,
};

pub const INITIAL_LAYOUT_RADIUS: f32 = 256.0;
pub const INITIAL_LAYOUT_REFERENCE_NODES: f32 = 512.0;

// Layout placement is a pseudo-random visual projection;
// the lossy float casts below are deliberate and bounded by the hash's width.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::as_conversions
)]
pub fn deterministic_position(path: &str, node_count: usize) -> Point {
    // FNV-1a is stable across processes, unlike Rust's randomized default hasher.
    let hash = path
        .as_bytes()
        .iter()
        .fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
            (hash ^ u64::from(*byte)).wrapping_mul(0x100_0000_01b3)
        });
    let angle = (hash as u32) as f32 / u32::MAX as f32 * std::f32::consts::TAU;
    let population_scale = ((node_count as f32).max(INITIAL_LAYOUT_REFERENCE_NODES)
        / INITIAL_LAYOUT_REFERENCE_NODES)
        .sqrt();
    let radial_hash = ((hash >> 32) as u32) as f32 / u32::MAX as f32;
    let radius = radial_hash.mul_add(INITIAL_LAYOUT_RADIUS - 40.0, 40.0) * population_scale;
    point(angle.cos() * radius, angle.sin() * radius)
}

pub const BASE_NODE_RADIUS: f32 = 4.0;
const LINK_SIZE_LOG_STRENGTH: f32 = 0.8;
const MAX_LINK_SIZE_SCALE: f32 = 4.0;

pub fn incoming_link_scale(incoming: usize) -> f32 {
    let degree: f32 = incoming.approx().unwrap_or_inf();
    degree
        .ln_1p()
        .mul_add(LINK_SIZE_LOG_STRENGTH, 1.0)
        .min(MAX_LINK_SIZE_SCALE)
}

#[derive(Clone, Debug)]
pub struct ViewNode {
    pub path: PathBuf,
    /// The vault-relative path, with `/`: the seed of the start position, so a layout is the
    /// same wherever the vault is.
    pub key: String,
    pub label: String,
    pub orphan: bool,
    pub color: Option<GraphColor>,
    pub border_color: Option<GraphColor>,
    pub border_width: f32,
    pub hover_color: Option<GraphColor>,
    pub hover_size: f32,
    pub hover_border_color: Option<GraphColor>,
    pub hover_border_width: f32,
    pub radius: f32,
    pub center_weight: f32,
    pub position: Point,
    pub velocity: Point,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ViewEdge {
    pub source: usize,
    pub target: usize,
    pub reciprocal: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct ViewEdgeStyle {
    pub color: Option<GraphColor>,
    pub width: f32,
}

#[derive(Clone, Debug)]
pub struct GraphSnapshot {
    pub nodes: Vec<ViewNode>,
    pub edges: Vec<ViewEdge>,
    pub edge_color: Option<GraphColor>,
    pub edge_width: f32,
    pub edge_hover_outgoing: ViewEdgeStyle,
    pub edge_hover_incoming: ViewEdgeStyle,
    pub edge_hover_both: ViewEdgeStyle,
    pub arrow: bool,
    pub physics: GraphPhysics,
    pub legend: Vec<LegendEntry>,
    /// Display-ready summary lines ("Pages Sum: 350") for the summary box.
    pub summaries: Vec<String>,
}

/// One legend row: a class name plus its resolved node color,
/// where `None` renders with the application theme's default node color.
#[derive(Clone, Debug)]
pub struct LegendEntry {
    pub name: String,
    pub color: Option<GraphColor>,
}

pub fn border_width(style: &GraphBorderStyle) -> f32 {
    style
        .width
        .unwrap_or_else(|| if style.color.is_some() { 1.0 } else { 0.0 })
}

pub fn hover_border_width(normal: &GraphBorderStyle, hover: &GraphBorderStyle) -> f32 {
    hover.width.unwrap_or_else(|| {
        if normal.width.is_some() || normal.color.is_some() {
            border_width(normal)
        } else if hover.color.is_some() {
            1.0
        } else {
            0.0
        }
    })
}

pub fn resolve_class_node_style(
    base: &GraphNodeStyle,
    class: Option<&ClassStyle>,
) -> GraphNodeStyle {
    let Some(class) = class else {
        return base.clone();
    };
    let mut resolved = base.clone();
    resolved.color = class.color.or(resolved.color);
    if let Some(size) = class.size {
        resolved.size = Some(resolved.size.unwrap_or(1.0) * size);
    }
    resolved.border.color = class.border.color.or(resolved.border.color);
    resolved.border.width = class.border.width.or(resolved.border.width);
    resolved.hover.color = class.hover.color.or(resolved.hover.color);
    resolved.hover.size = class.hover.size.or(resolved.hover.size);
    resolved.hover.border.color = class.hover.border.color.or(resolved.hover.border.color);
    resolved.hover.border.width = class.hover.border.width.or(resolved.hover.border.width);
    resolved
}
