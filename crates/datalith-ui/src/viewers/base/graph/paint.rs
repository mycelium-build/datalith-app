use gpui_kit::{
    App, BorderStyle, Bounds, Corners, Edges, Font, Hsla, PathBuilder, Pixels, Point, Rgba,
    SharedString, TextAlign, TextRun, Window, point, px, quad, size,
};

use datalith_core::base::GraphColor;

use super::camera::Camera;
use super::model::{GraphFocus, GraphSnapshot, IncidentDirection, visible_labels};

pub(super) const HOVER_DIM_OPACITY: f32 = 0.16;
/// A name longer than this many characters is cut short.
const LABEL_CHARACTERS: usize = 28;
/// How many of the largest nodes on screen a phone names at any zoom.
const LANDMARKS: usize = 8;
/// A crisp name is drawn once it would be this opaque faded.
const CRISP_LABEL_FROM: f32 = 0.3;
/// The room left around a name before another may be drawn next to it.
const LABEL_GAP: f32 = 4.0;

/// The theme the graph is drawn in, and the font its names are set in.
#[derive(Clone)]
pub(super) struct GraphStyle {
    pub(super) theme: gpui_kit::component::Theme,
    pub(super) label_font: Font,
    pub(super) label_size: Pixels,
    /// Names are drawn whole or not at all, never faded: on a phone a pale
    /// name is hard to read, and the room it takes keeps a clear one out.
    pub(super) crisp_labels: bool,
}

pub(super) fn graph_color(color: GraphColor) -> Hsla {
    Rgba {
        r: color.red,
        g: color.green,
        b: color.blue,
        a: color.alpha,
    }
    .into()
}

fn screen_point(
    world: Point<f32>,
    camera: Camera,
    viewport: Point<f32>,
    origin: Point<Pixels>,
) -> Point<Pixels> {
    let local = camera.world_to_screen(world, viewport);
    point(
        px(f32::from(origin.x) + local.x),
        px(f32::from(origin.y) + local.y),
    )
}

struct PaintContext<'a> {
    bounds: Bounds<Pixels>,
    viewport: Point<f32>,
    camera: Camera,
    focus: Option<GraphFocus>,
    edge_color: Hsla,
    outgoing_hover_color: Hsla,
    incoming_hover_color: Hsla,
    both_hover_color: Hsla,
    window: &'a mut Window,
    theme: &'a gpui_kit::component::Theme,
}

pub(super) fn paint_graph(
    bounds: Bounds<Pixels>,
    snapshot: &GraphSnapshot,
    camera: Camera,
    hovered_node: Option<usize>,
    style: &GraphStyle,
    window: &mut Window,
    cx: &mut App,
) {
    let theme = &style.theme;
    let viewport = point(f32::from(bounds.size.width), f32::from(bounds.size.height));
    let focus = hovered_node.map(|source| GraphFocus::new(snapshot, source));
    let edge_color = snapshot
        .edge_color
        .map_or_else(|| theme.border.opacity(0.65), graph_color);
    let outgoing_hover_color = snapshot
        .edge_hover_outgoing
        .color
        .map_or(theme.info, graph_color);
    let incoming_hover_color = snapshot
        .edge_hover_incoming
        .color
        .map_or(theme.info, graph_color);
    let both_hover_color = snapshot
        .edge_hover_both
        .color
        .map_or(theme.info, graph_color);
    let mut context = PaintContext {
        bounds,
        viewport,
        camera,
        focus,
        edge_color,
        outgoing_hover_color,
        incoming_hover_color,
        both_hover_color,
        window,
        theme,
    };
    paint_edges(&mut context, snapshot);
    if snapshot.arrow {
        paint_arrows(&mut context, snapshot, hovered_node);
    }
    paint_nodes(&mut context, snapshot, hovered_node);
    paint_labels(&mut context, snapshot, hovered_node, style, cx);
}

/// Draws the names that fit under their nodes, the most important first, and
/// leaves out any that would cover one already drawn.
fn paint_labels(
    context: &mut PaintContext,
    snapshot: &GraphSnapshot,
    hovered_node: Option<usize>,
    style: &GraphStyle,
    cx: &mut App,
) {
    let line_height = px(f32::from(style.label_size) * 1.3);
    let mut placed: Vec<Bounds<Pixels>> = Vec::new();
    let names = visible_labels(
        &snapshot.nodes,
        context.camera,
        context.viewport,
        context.focus.as_ref(),
        if style.crisp_labels { LANDMARKS } else { 0 },
    );
    for (index, opacity) in names {
        let opacity = match style.crisp_labels {
            true if opacity < CRISP_LABEL_FROM => continue,
            true => 1.0,
            false => opacity,
        };
        let Some(node) = snapshot.nodes.get(index) else {
            continue;
        };
        let text = short_label(&node.label);
        let run = TextRun {
            len: text.len(),
            font: style.label_font.clone(),
            color: style.theme.foreground.opacity(opacity),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let line = context
            .window
            .text_system()
            .shape_line(text, style.label_size, &[run], None);
        let center = screen_point(
            node.position,
            context.camera,
            context.viewport,
            context.bounds.origin,
        );
        let scale = if hovered_node == Some(index) {
            node.hover_size
        } else {
            1.0
        };
        let radius = (node.radius * scale * context.camera.zoom).max(1.0);
        let width = line.width();
        let origin = point(
            px(f32::from(center.x) - f32::from(width) / 2.0),
            px(f32::from(center.y) + radius + 3.0),
        );
        let bounds = Bounds::new(origin, size(width, line_height));
        let room = bounds.dilate(px(LABEL_GAP / 2.0));
        if placed.iter().any(|other| other.intersects(&room)) {
            continue;
        }
        placed.push(room);
        // A backdrop keeps the name readable over the links behind it.
        let backdrop = Bounds::new(
            point(px(f32::from(origin.x) - 3.0), origin.y),
            size(px(f32::from(width) + 6.0), line_height),
        );
        context.window.paint_quad(quad(
            backdrop,
            Corners::all(px(4.0)),
            context.theme.background.opacity(0.7 * opacity),
            Edges::default(),
            Hsla::transparent_black(),
            BorderStyle::default(),
        ));
        let _ = line.paint(
            origin,
            line_height,
            TextAlign::Left,
            None,
            context.window,
            cx,
        );
    }
}

fn short_label(label: &str) -> SharedString {
    if label.chars().nth(LABEL_CHARACTERS).is_none() {
        return SharedString::from(label.to_owned());
    }
    let short: String = label.chars().take(LABEL_CHARACTERS).collect();
    format!("{}…", short.trim_end()).into()
}

fn paint_edges(context: &mut PaintContext, snapshot: &GraphSnapshot) {
    let focus = context.focus.as_ref();
    let mut edge_builder =
        PathBuilder::stroke(px((snapshot.edge_width * context.camera.zoom).max(0.35)));
    let mut outgoing_edge_builder = PathBuilder::stroke(px((snapshot.edge_hover_outgoing.width
        * context.camera.zoom)
        .max(0.35)));
    let mut incoming_edge_builder = PathBuilder::stroke(px((snapshot.edge_hover_incoming.width
        * context.camera.zoom)
        .max(0.35)));
    let mut both_edge_builder = PathBuilder::stroke(px((snapshot.edge_hover_both.width
        * context.camera.zoom)
        .max(0.35)));
    for edge in &snapshot.edges {
        let Some(source) = snapshot.nodes.get(edge.source).map(|node| node.position) else {
            continue;
        };
        let Some(target) = snapshot.nodes.get(edge.target).map(|node| node.position) else {
            continue;
        };
        let source = screen_point(
            source,
            context.camera,
            context.viewport,
            context.bounds.origin,
        );
        let target = screen_point(
            target,
            context.camera,
            context.viewport,
            context.bounds.origin,
        );
        let builder = match focus.and_then(|focus| focus.direction_of(edge)) {
            Some(IncidentDirection::Outgoing) => &mut outgoing_edge_builder,
            Some(IncidentDirection::Incoming) => &mut incoming_edge_builder,
            Some(IncidentDirection::Both) => &mut both_edge_builder,
            None => &mut edge_builder,
        };
        builder.move_to(source);
        builder.line_to(target);
    }
    if let Ok(path) = edge_builder.build() {
        context.window.paint_path(
            path,
            if focus.is_some() {
                context.edge_color.opacity(HOVER_DIM_OPACITY)
            } else {
                context.edge_color
            },
        );
    }
    if focus.is_some() {
        if let Ok(path) = outgoing_edge_builder.build() {
            context
                .window
                .paint_path(path, context.outgoing_hover_color);
        }
        if let Ok(path) = incoming_edge_builder.build() {
            context
                .window
                .paint_path(path, context.incoming_hover_color);
        }
        if let Ok(path) = both_edge_builder.build() {
            context.window.paint_path(path, context.both_hover_color);
        }
    }
}

fn paint_arrows(context: &mut PaintContext, snapshot: &GraphSnapshot, hovered_node: Option<usize>) {
    let focus = context.focus.as_ref();
    let mut arrows = PathBuilder::fill();
    let mut outgoing_arrows = PathBuilder::fill();
    let mut incoming_arrows = PathBuilder::fill();
    let mut both_arrows = PathBuilder::fill();
    for edge in &snapshot.edges {
        let Some(source_node) = snapshot.nodes.get(edge.source) else {
            continue;
        };
        let Some(target_node) = snapshot.nodes.get(edge.target) else {
            continue;
        };
        let dx = target_node.position.x - source_node.position.x;
        let dy = target_node.position.y - source_node.position.y;
        let distance = dx.hypot(dy).max(0.001);
        let direction = point(dx / distance, dy / distance);
        let target_radius = target_node.radius
            * if hovered_node == Some(edge.target) {
                target_node.hover_size
            } else {
                1.0
            };
        let tip_world = point(
            direction.x.mul_add(-target_radius, target_node.position.x),
            direction.y.mul_add(-target_radius, target_node.position.y),
        );
        let tip = screen_point(
            tip_world,
            context.camera,
            context.viewport,
            context.bounds.origin,
        );
        let arrow_size = px((6.0 * context.camera.zoom).clamp(3.0, 10.0));
        let perpendicular = point(-direction.y, direction.x);
        let base = point(
            px(direction
                .x
                .mul_add(-f32::from(arrow_size), f32::from(tip.x))),
            px(direction
                .y
                .mul_add(-f32::from(arrow_size), f32::from(tip.y))),
        );
        let arrows = match focus.and_then(|focus| focus.direction_of(edge)) {
            Some(IncidentDirection::Outgoing) => &mut outgoing_arrows,
            Some(IncidentDirection::Incoming) => &mut incoming_arrows,
            Some(IncidentDirection::Both) => &mut both_arrows,
            None => &mut arrows,
        };
        arrows.move_to(tip);
        let half_wing = f32::from(arrow_size) * 0.55;
        arrows.line_to(point(
            px(perpendicular.x.mul_add(half_wing, f32::from(base.x))),
            px(perpendicular.y.mul_add(half_wing, f32::from(base.y))),
        ));
        arrows.line_to(point(
            px(perpendicular.x.mul_add(-half_wing, f32::from(base.x))),
            px(perpendicular.y.mul_add(-half_wing, f32::from(base.y))),
        ));
        arrows.close();
    }
    if let Ok(path) = arrows.build() {
        context.window.paint_path(
            path,
            if focus.is_some() {
                context.edge_color.opacity(HOVER_DIM_OPACITY)
            } else {
                context.edge_color
            },
        );
    }
    if focus.is_some() {
        if let Ok(path) = outgoing_arrows.build() {
            context
                .window
                .paint_path(path, context.outgoing_hover_color);
        }
        if let Ok(path) = incoming_arrows.build() {
            context
                .window
                .paint_path(path, context.incoming_hover_color);
        }
        if let Ok(path) = both_arrows.build() {
            context.window.paint_path(path, context.both_hover_color);
        }
    }
}

fn paint_nodes(context: &mut PaintContext, snapshot: &GraphSnapshot, hovered_node: Option<usize>) {
    let focus = context.focus.as_ref();
    for (index, node) in snapshot.nodes.iter().enumerate() {
        let hovered = hovered_node == Some(index);
        let center = screen_point(
            node.position,
            context.camera,
            context.viewport,
            context.bounds.origin,
        );
        let radius = px((node.radius
            * if hovered { node.hover_size } else { 1.0 }
            * context.camera.zoom)
            .max(1.0));
        let node_bounds = Bounds::new(
            point(
                px(f32::from(center.x) - f32::from(radius)),
                px(f32::from(center.y) - f32::from(radius)),
            ),
            size(px(f32::from(radius) * 2.0), px(f32::from(radius) * 2.0)),
        );
        let base_color = node.color.map_or_else(
            || {
                if node.orphan {
                    context.theme.muted_foreground
                } else {
                    context.theme.primary
                }
            },
            graph_color,
        );
        let color = if hovered {
            node.hover_color.map_or(context.theme.info, graph_color)
        } else {
            base_color
        };
        let (border_color, border_width) = if hovered {
            (node.hover_border_color, node.hover_border_width)
        } else {
            (node.border_color, node.border_width)
        };
        let mut border_color = border_color.map_or(color, graph_color);
        let mut color = color;
        if focus.is_some_and(|focus| !focus.includes_node(index)) {
            color = color.opacity(HOVER_DIM_OPACITY);
            border_color = border_color.opacity(HOVER_DIM_OPACITY);
        }
        let border_width = if border_width > 0.0 {
            (border_width * context.camera.zoom).max(0.35)
        } else {
            0.0
        };
        context.window.paint_quad(quad(
            node_bounds,
            Corners::all(radius),
            color,
            Edges::all(px(border_width)),
            border_color,
            BorderStyle::default(),
        ));
    }
}
