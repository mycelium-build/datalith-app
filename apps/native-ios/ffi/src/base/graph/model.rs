//! Ported from `crates/datalith-ui/src/viewers/base/graph/model.rs`.
use super::{GraphPoint, point};
use conv::{ConvAsUtil, UnwrapOrInf};
use datalith_core::base::{
    BorderStyle as GraphBorderStyle, ClassStyle, NodeStyle as GraphNodeStyle,
};
// Source: crates/datalith-ui/src/viewers/base/graph/model.rs
pub(super) const INITIAL_LAYOUT_RADIUS: f32 = 256.0;
// Source: crates/datalith-ui/src/viewers/base/graph/model.rs
pub(super) const INITIAL_LAYOUT_REFERENCE_NODES: f32 = 512.0;

// Layout placement is a pseudo-random visual projection;
// the lossy float casts below are deliberate and bounded by the hash's width.
// Source: crates/datalith-ui/src/viewers/base/graph/model.rs
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::as_conversions
)]
pub(super) fn deterministic_position(path: &str, node_count: usize, seed: u64) -> GraphPoint {
    // FNV-1a is stable across processes, unlike Rust's randomized default hasher.
    let hash = path
        .as_bytes()
        .iter()
        .fold(0xcbf2_9ce4_8422_2325_u64 ^ seed, |hash, byte| {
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

// Source: crates/datalith-ui/src/viewers/base/graph/model.rs
pub(super) const BASE_NODE_RADIUS: f32 = 4.0;
// Source: crates/datalith-ui/src/viewers/base/graph/model.rs
const LINK_SIZE_LOG_STRENGTH: f32 = 0.8;
// Source: crates/datalith-ui/src/viewers/base/graph/model.rs
const MAX_LINK_SIZE_SCALE: f32 = 4.0;

// Source: crates/datalith-ui/src/viewers/base/graph/model.rs
pub(super) fn incoming_link_scale(incoming: usize) -> f32 {
    let degree: f32 = incoming.approx().unwrap_or_inf();
    degree
        .ln_1p()
        .mul_add(LINK_SIZE_LOG_STRENGTH, 1.0)
        .min(MAX_LINK_SIZE_SCALE)
}

// Source: crates/datalith-ui/src/viewers/base/graph/model.rs
pub(super) fn border_width(style: &GraphBorderStyle) -> f32 {
    style
        .width
        .unwrap_or_else(|| if style.color.is_some() { 1.0 } else { 0.0 })
}

// Source: crates/datalith-ui/src/viewers/base/graph/model.rs
pub(super) fn hover_border_width(normal: &GraphBorderStyle, hover: &GraphBorderStyle) -> f32 {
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

// Source: crates/datalith-ui/src/viewers/base/graph/model.rs
pub(super) fn resolve_class_node_style(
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
