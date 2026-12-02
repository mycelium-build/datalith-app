//! The graph rendering arm of the Base viewer.

mod camera;
pub(super) mod model;
mod motion;
mod paint;
mod physics;
mod snapshot;
mod touch;

use std::path::PathBuf;

use gpui_kit::component::{ActiveTheme, ElementExt, Theme, WindowExt, h_flex};
use gpui_kit::{
    AnyElement, App, Bounds, Context, FocusHandle, InteractiveElement, IntoElement, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Point, Render,
    ScrollDelta, ScrollEvent, Styled, WeakEntity, Window, div, point, px,
};

use crate::handler::{FileHandler, FileHandlerEvent};
use crate::notifications;
use datalith_core::base::GraphConfig;

use self::camera::Camera;
use self::model::{GraphSnapshot, LegendEntry, hit_test_nodes};
use self::physics::Simulation;

/// Owns camera, simulation, and pointer state for one embedded graph view.
pub(super) struct GraphState {
    /// Theme previews disable link navigation.
    preview: bool,
    handler: WeakEntity<FileHandler>,
    snapshot: Option<GraphSnapshot>,
    focus_handle: FocusHandle,
    camera: Camera,
    camera_fitted: bool,
    /// The camera as the last fit left it: until someone moves it, it keeps
    /// the whole graph in view while the layout spreads out.
    fitted_camera: Option<Camera>,
    canvas_bounds: Option<Bounds<Pixels>>,
    /// Where the touch sheet lies over the graph: a touch there is its own.
    sheet_bounds: Option<Bounds<Pixels>>,
    pointer_position: Option<Point<f32>>,
    hovered_node: Option<usize>,
    /// On touch screens, the note found in the list, lit up with its links.
    selected: Option<PathBuf>,
    /// The touch list that finds a note, when it is open.
    find: Option<touch::Find>,
    /// Whether the touch list was open, so the keyboard goes away with it.
    found: bool,
    interaction: Option<PointerInteraction>,
    /// Where the point between two fingers was, in the canvas.
    pinch_center: Option<Point<f32>>,
    /// How two fingers last moved the graph.
    throw: motion::Throw,
    /// The camera moving on its own.
    motion: Option<motion::Motion>,
    simulation: Simulation,
}

fn update_canvas_bounds(entity: &WeakEntity<GraphState>, bounds: Bounds<Pixels>, cx: &mut App) {
    if let Err(error) = entity.update(cx, |state, cx| state.set_canvas_bounds(bounds, cx)) {
        // Not notification because can be spam
        eprintln!("Failed to update Graph View bounds: {error}");
    }
}

#[derive(Clone, Copy, Debug)]
struct PointerInteraction {
    start: Point<f32>,
    last: Point<f32>,
    node: Option<usize>,
    moved: bool,
}

impl GraphState {
    pub(super) fn new(handler: WeakEntity<FileHandler>, cx: &Context<Self>) -> Self {
        Self {
            preview: false,
            handler,
            snapshot: None,
            focus_handle: cx.focus_handle(),
            camera: Camera::default(),
            camera_fitted: false,
            fitted_camera: None,
            canvas_bounds: None,
            sheet_bounds: None,
            pointer_position: None,
            hovered_node: None,
            selected: None,
            find: None,
            found: false,
            interaction: None,
            pinch_center: None,
            throw: motion::Throw::default(),
            motion: None,
            simulation: Simulation::default(),
        }
    }

    pub(super) const fn set_preview(&mut self) {
        self.preview = true;
    }

    /// Swaps in a freshly built snapshot;
    /// the camera only resets when the underlying definition changed (source edit), not on tab switches.
    /// The simulation always restarts so the new layout settles from scratch.
    pub(super) fn set_snapshot(
        &mut self,
        mut snapshot: Option<GraphSnapshot>,
        reset_view: bool,
        cx: &mut Context<Self>,
    ) {
        if reset_view {
            self.camera = Camera::default();
            self.camera_fitted = false;
            self.motion = None;
        }
        self.pointer_position = None;
        self.hovered_node = None;
        self.interaction = None;
        self.pinch_center = None;
        let mut simulation = Simulation::default();
        if cfg!(any(target_os = "ios", target_os = "android"))
            && !reset_view
            && let (Some(previous), Some(next)) = (&self.snapshot, &mut snapshot)
        {
            let positions: std::collections::HashMap<_, _> = previous
                .nodes
                .iter()
                .map(|n| (&n.relative_path, n.position))
                .collect();
            let mut kept_all = true;
            for node in &mut next.nodes {
                match positions.get(&node.relative_path) {
                    Some(position) => node.position = *position,
                    None => kept_all = false,
                }
            }
            // A layout that keeps its nodes only settles what changed,
            // instead of shaking every node again.
            if kept_all {
                simulation = Simulation::warm();
            }
        }
        self.snapshot = snapshot;
        self.simulation = simulation;
        cx.notify();
    }

    /// Zooms around the center of the canvas.
    pub(super) fn zoom_by(&mut self, factor: f32, cx: &mut Context<Self>) {
        let Some(viewport) = self.viewport() else {
            return;
        };
        let center = point(viewport.x / 2.0, viewport.y / 2.0);
        self.camera
            .zoom_at(self.camera.zoom * factor, center, viewport);
        cx.notify();
    }

    /// Moves the view by `x` and `y` pixels.
    pub(super) fn pan_by(&mut self, x: f32, y: f32, cx: &mut Context<Self>) {
        self.camera.pan = point(self.camera.pan.x + x, self.camera.pan.y + y);
        cx.notify();
    }

    /// Flies back to the whole graph, then follows it as it spreads.
    pub(super) fn reset_zoom(&mut self, cx: &mut Context<Self>) {
        match self.viewport().zip(self.snapshot.as_ref()) {
            Some((viewport, snapshot)) => {
                let mut whole = self.camera;
                whole.fit(&snapshot.nodes, viewport);
                self.fly_to(whole, true, cx);
            }
            None => self.camera_fitted = false,
        }
        cx.notify();
    }

    /// Moves the camera to `to`, smoothly unless motion is reduced. A
    /// camera that `fits` the graph then follows the layout as it spreads.
    fn fly_to(&mut self, to: Camera, fits: bool, cx: &App) {
        let flight = motion::Motion::flight(self.camera, to, fits);
        if cx.reduce_motion() {
            self.land(flight);
        } else {
            self.motion = Some(flight);
        }
    }

    /// A finger takes the camera back from any motion of its own.
    const fn hold_camera(&mut self) {
        self.motion = None;
    }

    /// Advances the camera's own motion. Returns whether it goes on.
    fn step_motion(&mut self) -> bool {
        let Some(mut motion) = self.motion else {
            return false;
        };
        let going = motion.step(&mut self.camera, std::time::Instant::now());
        if going {
            self.motion = Some(motion);
        } else {
            self.land(motion);
        }
        going
    }

    /// Ends a motion where it was going.
    const fn land(&mut self, motion: motion::Motion) {
        if let Some((destination, fits)) = motion.destination() {
            self.camera = destination;
            if fits {
                self.fitted_camera = Some(destination);
            }
        }
        self.motion = None;
    }

    fn viewport(&self) -> Option<Point<f32>> {
        self.canvas_bounds
            .map(|bounds| point(f32::from(bounds.size.width), f32::from(bounds.size.height)))
    }

    fn local_position(&self, position: Point<Pixels>) -> Option<Point<f32>> {
        let bounds = self.canvas_bounds?;
        bounds.contains(&position).then(|| {
            point(
                f32::from(position.x) - f32::from(bounds.origin.x),
                f32::from(position.y) - f32::from(bounds.origin.y),
            )
        })
    }

    fn set_canvas_bounds(&mut self, bounds: Bounds<Pixels>, cx: &mut Context<Self>) {
        let changed = self.canvas_bounds != Some(bounds);
        self.canvas_bounds = Some(bounds);
        if !self.camera_fitted
            && bounds.size.width > px(1.0)
            && bounds.size.height > px(1.0)
            && let Some(snapshot) = &self.snapshot
        {
            let viewport = point(f32::from(bounds.size.width), f32::from(bounds.size.height));
            self.camera.fit(&snapshot.nodes, viewport);
            self.fitted_camera = Some(self.camera);
            self.camera_fitted = true;
            cx.notify();
        } else if changed {
            cx.notify();
        }
    }

    fn handle_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(local) = self.local_position(event.position) else {
            return;
        };
        let Some(viewport) = self.viewport() else {
            return;
        };
        self.focus_handle.focus(window, cx);
        self.pointer_position = Some(local);
        let world = self.camera.screen_to_world(local, viewport);
        let node = match &mut self.snapshot {
            Some(snapshot) => {
                let node = hit_test_nodes(&snapshot.nodes, world);
                if let Some(index) = node
                    && let Some(node) = snapshot.nodes.get_mut(index)
                {
                    node.velocity = Point::default();
                }
                node
            }
            None => None,
        };
        self.interaction = Some(PointerInteraction {
            start: local,
            last: local,
            node,
            moved: false,
        });
        cx.notify();
    }

    fn handle_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(local) = self.local_position(event.position) else {
            self.pointer_position = None;
            if self.hovered_node.take().is_some() {
                cx.notify();
            }
            return;
        };
        let Some(viewport) = self.viewport() else {
            return;
        };
        self.pointer_position = Some(local);
        if let Some(mut interaction) = self.interaction {
            let drag = point(local.x - interaction.last.x, local.y - interaction.last.y);
            let total_drag = point(local.x - interaction.start.x, local.y - interaction.start.y);
            let was_moved = interaction.moved;
            interaction.moved |= total_drag
                .y
                .mul_add(total_drag.y, total_drag.x * total_drag.x)
                > 16.0;
            if interaction.moved {
                if let Some(index) = interaction.node {
                    let world = self.camera.screen_to_world(local, viewport);
                    if let Some(snapshot) = &mut self.snapshot
                        && let Some(node) = snapshot.nodes.get_mut(index)
                    {
                        node.position = world;
                        node.velocity = Point::default();
                        self.simulation.reheat();
                    }
                } else if was_moved {
                    self.camera.pan.x += drag.x;
                    self.camera.pan.y += drag.y;
                } else {
                    self.camera.pan.x += total_drag.x;
                    self.camera.pan.y += total_drag.y;
                }
            }
            interaction.last = local;
            self.interaction = Some(interaction);
            self.hovered_node = interaction.node;
            cx.notify();
            return;
        }

        let world = self.camera.screen_to_world(local, viewport);
        let hovered = self
            .snapshot
            .as_ref()
            .and_then(|snapshot| hit_test_nodes(&snapshot.nodes, world));
        if hovered != self.hovered_node {
            self.hovered_node = hovered;
            cx.notify();
        }
    }

    fn handle_mouse_up(
        &mut self,
        event: &MouseUpEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(interaction) = self.interaction.take() else {
            return;
        };
        self.pointer_position = self.local_position(event.position);
        let target = if let Some(index) = interaction.node {
            if interaction.moved {
                self.simulation.reheat();
            }
            match &mut self.snapshot {
                Some(snapshot) => snapshot.nodes.get_mut(index).map(|node| {
                    node.velocity = Point::default();
                    node.relative_path.clone()
                }),
                None => None,
            }
        } else {
            None
        };
        if !self.preview
            && !interaction.moved
            && let Some(target) = target
        {
            let new_tab = event.modifiers.secondary(cx);
            if let Err(error) = self.handler.update(cx, |_handler, cx| {
                cx.emit(FileHandlerEvent::VaultFileRequested(target, new_tab));
            }) {
                window.push_notification(notifications::graph_link_open_failed(&error), cx);
            }
        }
        cx.notify();
    }

    fn handle_scroll(&mut self, event: &ScrollEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(local) = self.local_position(event.position) else {
            return;
        };
        let Some(viewport) = self.viewport() else {
            return;
        };
        self.pointer_position = Some(local);
        let delta = match event.delta {
            ScrollDelta::Pixels(delta) => f32::from(delta.y) * 0.002,
            ScrollDelta::Lines(delta) => delta.y * 0.12,
        };
        self.camera
            .zoom_at(self.camera.zoom * delta.exp(), local, viewport);
        cx.notify();
    }

    fn canvas_events(
        root: gpui_kit::Stateful<gpui_kit::Div>,
        touch: bool,
        cx: &Context<Self>,
    ) -> gpui_kit::Stateful<gpui_kit::Div> {
        if touch {
            touch::canvas_events(root, cx)
        } else {
            root.on_mouse_down(MouseButton::Left, cx.listener(Self::handle_mouse_down))
                .on_mouse_move(cx.listener(Self::handle_mouse_move))
                .on_mouse_up(MouseButton::Left, cx.listener(Self::handle_mouse_up))
                .on_scroll(cx.listener(Self::handle_scroll))
        }
    }
    pub(super) fn render_canvas(&mut self, window: &Window, cx: &Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        if self.step_motion() {
            window.request_animation_frame();
        }
        let pinned = self.interaction.and_then(|interaction| interaction.node);
        let hover_query = self
            .interaction
            .is_none()
            .then(|| self.pointer_position.zip(self.viewport()))
            .flatten();
        let viewport = self.viewport();
        let Some(snapshot) = &mut self.snapshot else {
            return div().into_any_element();
        };
        let touch = cfg!(any(target_os = "ios", target_os = "android")) && !self.preview;
        // A note found in the list stays where it was found, unless a finger
        // is moving a node.
        let running = !touch || self.selected.is_none() || self.interaction.is_some();
        if running {
            self.simulation.step(snapshot, pinned);
        }
        if let Some((pointer, viewport)) = hover_query {
            let world = self.camera.screen_to_world(pointer, viewport);
            self.hovered_node = hit_test_nodes(&snapshot.nodes, world);
        }
        if running && !self.simulation.is_sleeping() {
            window.request_animation_frame();
            if let Some(viewport) = viewport
                && self.fitted_camera == Some(self.camera)
            {
                self.camera.fit(&snapshot.nodes, viewport);
                self.fitted_camera = Some(self.camera);
            }
        }

        let active_hover = if touch {
            pinned.or_else(|| touch::selected_index(snapshot, self.selected.as_deref()))
        } else if self.interaction.is_none() {
            self.hovered_node
        } else {
            None
        };
        let snapshot_for_paint = snapshot.clone();
        let camera_for_paint = self.camera;
        let hovered_for_paint = active_hover;
        let style = paint::GraphStyle {
            label_font: gpui_kit::font(theme.font_family.clone()),
            label_size: px(f32::from(window.rem_size()) * 0.875),
            crisp_labels: touch,
            theme: theme.clone(),
        };
        let entity = cx.entity().downgrade();
        let known_bounds = self.canvas_bounds;
        let fitted = self.camera_fitted;
        let mut root = div()
            .id("graph-view")
            .size_full()
            .relative()
            .overflow_hidden()
            .bg(theme.background)
            .track_focus(&self.focus_handle)
            // Deferred: a notification sent while this view is being drawn is
            // lost, which left the labels laid out for the previous bounds.
            .on_prepaint(move |bounds, window, cx| {
                if known_bounds != Some(bounds) || !fitted {
                    window.defer(cx, move |_, cx| update_canvas_bounds(&entity, bounds, cx));
                }
            })
            .child(
                gpui_kit::canvas(
                    move |bounds, _window, _cx| (bounds, snapshot_for_paint, camera_for_paint),
                    move |_bounds, (bounds, snapshot, camera), window, cx| {
                        paint::paint_graph(
                            bounds,
                            &snapshot,
                            camera,
                            hovered_for_paint,
                            &style,
                            window,
                            cx,
                        );
                    },
                )
                .absolute()
                .size_full(),
            );

        root = Self::canvas_events(root, touch, cx);

        if touch {
            root = root.children(touch::legend(&snapshot.legend, &snapshot.summaries, &theme));
        } else if let Some(overlay) = render_overlay(&snapshot.legend, &snapshot.summaries, &theme)
        {
            root = root.child(overlay);
        }

        root.into_any_element()
    }
}

/// Top-right column stacking the legend and the summary box.
fn render_overlay(
    legend: &[LegendEntry],
    summaries: &[String],
    theme: &Theme,
) -> Option<AnyElement> {
    if legend.is_empty() && summaries.is_empty() {
        return None;
    }
    Some(
        gpui_kit::component::v_flex()
            .absolute()
            .top_2()
            .right_2()
            .items_end()
            .gap_2()
            .children((!legend.is_empty()).then(|| render_legend(legend, theme)))
            .children((!summaries.is_empty()).then(|| render_summary_box(summaries, theme)))
            .into_any_element(),
    )
}

/// One "Pages Sum: 350" line per entry, boxed like the legend.
fn render_summary_box(summaries: &[String], theme: &Theme) -> AnyElement {
    let lines = summaries.iter().map(|line| {
        div()
            .text_sm()
            .text_color(theme.muted_foreground)
            .child(line.clone())
            .into_any_element()
    });
    gpui_kit::component::v_flex()
        .gap_1()
        .p_2()
        .rounded_md()
        .border_1()
        .border_color(theme.border)
        .bg(theme.background)
        .children(lines)
        .into_any_element()
}

fn render_legend(legend: &[LegendEntry], theme: &Theme) -> AnyElement {
    let rows = legend.iter().map(|entry| {
        let color = entry.color.map_or(theme.info, paint::graph_color);
        h_flex()
            .items_center()
            .gap_2()
            .child(div().size_2().rounded_full().bg(color))
            .child(
                div()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child(entry.name.clone()),
            )
            .into_any_element()
    });
    gpui_kit::component::v_flex()
        .gap_1()
        .p_2()
        .rounded_md()
        .border_1()
        .border_color(theme.border)
        .bg(theme.background)
        .children(rows)
        .into_any_element()
}

/// Builds a `GraphSnapshot` from query rows for the given view configuration.
///
/// `rows` are `(relative_path, links, class_hits)` triples already stripped of the vault root;
/// class membership comes straight from SQL boolean columns. `summary_lines` feed the summary box.
pub(super) fn build_graph_snapshot(
    config: &GraphConfig,
    root: &std::path::Path,
    rows: impl IntoIterator<Item = (PathBuf, Vec<String>, Vec<bool>)>,
    summary_lines: Vec<String>,
) -> GraphSnapshot {
    snapshot::build(config, root, rows, summary_lines)
}

impl Render for GraphState {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.snapshot.is_some() {
            let canvas = self.render_canvas(window, cx);
            if cfg!(any(target_os = "ios", target_os = "android")) && !self.preview {
                self.prepare_find(window, cx);
                self.touch_layout(canvas, window.rem_size(), cx)
            } else {
                canvas
            }
        } else {
            div().into_any_element()
        }
    }
}

#[cfg(test)]
mod tests;
