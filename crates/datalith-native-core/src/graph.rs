//! The graph slice (S7C): a Base's graph view as both apps draw it (architecture §2.1, §6).
//!
//! The model (nodes, radii, classes, colours, edges, legend) and the physics are the desktop's:
//! `datalith_vault::base::graph::{build, Simulation}`; the camera, hit-testing, focus and label
//! threshold are its `camera` and `focus` (S7M). What the core adds is the touch shape of it:
//!
//! - One physics thread per open graph steps the simulation at 60 Hz and parks while it sleeps.
//!   It ends once nobody holds the session (the visit was left).
//! - The shell pulls a [`GraphFrame`] from its render loop: screen positions and radii, the focus
//!   set, the incident edges and the labels to draw, culled and placed. It draws them natively.
//! - Gestures go to the session from the UI thread: press, drag a node, pan, pinch, tap, long
//!   press. A long press selects a node and keeps its labels until a tap on empty space (§11).
//! - Fit and Find are the bar's (decision 9): Fit flies back to every node and keeps the graph
//!   fitted while it settles; Find selects a node, flies to it and follows it.
//! - The camera is the visit's `ViewPosition` (decision 3): [`GraphSession::position`] and
//!   [`GraphSession::restore`].

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Duration;

use datalith_core::base::{GraphColor, GraphConfig};
use datalith_vault::base::graph::camera::{MAX_ZOOM, MIN_ZOOM};
use datalith_vault::base::graph::{
    self as vault_graph, GraphCamera, GraphFocus, GraphSnapshot, IncidentDirection, Point,
    Simulation, hit_test_nodes, label_node_indices, point,
};
use datalith_vault::base::{self as vault_base, BaseSnapshot};

use crate::strings::{self, TextId};
use crate::view::ViewPosition;

/// A colour of the Base's styles, as nonlinear sRGB in [0, 1]. `None` where one is expected: the
/// theme's default.
#[derive(Clone, Copy, Debug, PartialEq, uniffi::Record)]
pub struct GraphTint {
    pub red: f32,
    pub green: f32,
    pub blue: f32,
    pub alpha: f32,
}

impl From<GraphColor> for GraphTint {
    fn from(color: GraphColor) -> Self {
        Self {
            red: color.red,
            green: color.green,
            blue: color.blue,
            alpha: color.alpha,
        }
    }
}

/// A node: its file, its styles. Positions come with each frame.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct GraphNodeView {
    /// Vault-relative: a tap opens it (`BaseRowOpened`).
    pub path: String,
    pub label: String,
    /// The first class whose filter it matches.
    pub class_name: Option<String>,
    pub orphan: bool,
    /// `None`: the theme's accent, muted for an orphan.
    pub color: Option<GraphTint>,
    pub border: Option<GraphTint>,
    pub border_width: f32,
    /// The selected node's styles.
    pub pressed_color: Option<GraphTint>,
    pub pressed_border: Option<GraphTint>,
    pub pressed_border_width: f32,
    /// What a screen reader reads: the file's name, and its class.
    pub description: String,
}

/// An edge, between two nodes by index.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Record)]
pub struct GraphEdgeView {
    pub source: u32,
    pub target: u32,
}

/// How an edge is stroked.
#[derive(Clone, Copy, Debug, PartialEq, uniffi::Record)]
pub struct GraphEdgePaint {
    /// `None`: the theme's (the border colour for an edge, the info colour for a focused one).
    pub color: Option<GraphTint>,
    pub width: f32,
}

/// A row of the legend.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct GraphLegendRow {
    pub name: String,
    pub color: Option<GraphTint>,
}

/// The words of the graph's own controls.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct GraphLabels {
    /// The canvas, for a screen reader: "Graph, 30 notes".
    pub canvas: String,
    /// A node's accessibility action that opens it.
    pub open: String,
    /// A node's accessibility action that lists its neighbours (`GraphNeighboursShown`).
    pub neighbours: String,
    pub legend: String,
    pub legend_expand: String,
    pub legend_collapse: String,
}

/// What does not change while the session lives.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct GraphModel {
    pub nodes: Vec<GraphNodeView>,
    pub edges: Vec<GraphEdgeView>,
    pub edge: GraphEdgePaint,
    /// The edges of the selected node, by direction.
    pub outgoing: GraphEdgePaint,
    pub incoming: GraphEdgePaint,
    pub both: GraphEdgePaint,
    pub arrows: bool,
    pub legend: Vec<GraphLegendRow>,
    /// "Pages Sum: 350".
    pub summaries: Vec<String>,
    pub labels: GraphLabels,
}

/// A label to draw: its node's label, its top-left corner on screen.
#[derive(Clone, Copy, Debug, PartialEq, uniffi::Record)]
pub struct GraphLabelPlace {
    pub node: u32,
    pub x: f32,
    pub y: f32,
}

/// One frame, in the shell's points (dp on Android), with the origin at the canvas's top left.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct GraphFrame {
    /// Each node's centre: x0, y0, x1, y1…
    pub centers: Vec<f32>,
    /// Each node's radius on screen (the selected node's grown by its pressed size).
    pub radii: Vec<f32>,
    pub zoom: f32,
    pub selected: Option<u32>,
    /// With a selection, the nodes outside it and its neighbours, drawn faint. Empty without.
    pub dimmed: Vec<bool>,
    /// The selected node's edges, by direction (indices into `GraphModel::edges`); the others use
    /// `GraphModel::edge`, faint while a node is selected.
    pub outgoing: Vec<u32>,
    pub incoming: Vec<u32>,
    pub both: Vec<u32>,
    /// Labels to draw, already culled: none overlaps another, the viewport's edge or the legend.
    pub labels: Vec<GraphLabelPlace>,
    /// Ask for the next frame: the layout moves or the camera flies.
    pub active: bool,
}

/// The core's gate for the shell: a new session shows a new graph.
#[derive(Clone)]
pub struct GraphHandle(pub Arc<GraphSession>);

impl PartialEq for GraphHandle {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for GraphHandle {}

impl std::fmt::Debug for GraphHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "GraphHandle({})", self.0.id)
    }
}

/// How long a camera flight takes (Fit, Find), in seconds.
const FLIGHT: f32 = 0.3;
/// One physics step: the desktop steps once per 60 Hz frame.
const TICK: Duration = Duration::from_micros(16_667);
/// How long the physics thread waits before looking again while the layout sleeps.
const PARKED: Duration = Duration::from_millis(250);
/// Below a label, between the circle and the text.
const LABEL_GAP: f32 = 6.0;
/// A finger's target: at least this radius around a node.
const FINGER: f32 = 22.0;
/// Find zooms in to at least this.
const FIND_ZOOM: f32 = 2.5;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Rect {
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
}

impl Rect {
    fn overlaps(self, other: Self) -> bool {
        self.left < other.right
            && other.left < self.right
            && self.top < other.bottom
            && other.top < self.bottom
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Goal {
    Fit,
    Node(usize),
}

#[derive(Clone, Copy, Debug)]
struct Flight {
    from: GraphCamera,
    elapsed: f32,
    goal: Goal,
}

struct Inner {
    snapshot: GraphSnapshot,
    simulation: Simulation,
    /// The node under the finger, and the offset from the finger to its centre in world units.
    pressed: Option<(usize, Point)>,
    dragging: bool,
    camera: GraphCamera,
    viewport: Point,
    /// Fit was asked last (or nothing moved the camera yet): the camera keeps every node in view.
    fitted: bool,
    /// Find was asked last: the camera keeps the selected node centred.
    follows: bool,
    flight: Option<Flight>,
    selected: Option<usize>,
    label_widths: Vec<f32>,
    label_height: f32,
    legend: Option<Rect>,
}

impl Inner {
    fn step(&mut self) {
        let pinned = self.pressed.map(|(node, _)| node);
        self.simulation.step(&mut self.snapshot, pinned);
    }

    const fn awake(&self) -> bool {
        !self.simulation.is_sleeping() && !self.snapshot.nodes.is_empty()
    }

    const fn reheat(&mut self) {
        self.simulation.reheat();
    }

    fn world(&self, x: f32, y: f32) -> Point {
        self.camera.screen_to_world(point(x, y), self.viewport)
    }

    fn screen_radius(&self, index: usize) -> f32 {
        self.snapshot.nodes.get(index).map_or(0.0, |node| {
            let scale = if self.selected == Some(index) {
                node.hover_size
            } else {
                1.0
            };
            (node.radius * scale * self.camera.zoom).max(1.0)
        })
    }

    /// The node under a finger: the circle itself, else the nearest centre within a finger's
    /// reach.
    fn hit(&self, x: f32, y: f32) -> Option<usize> {
        if let Some(exact) = hit_test_nodes(&self.snapshot.nodes, self.world(x, y)) {
            return Some(exact);
        }
        let mut nearest = None;
        let mut best = f32::INFINITY;
        for (index, node) in self.snapshot.nodes.iter().enumerate() {
            let centre = self.camera.world_to_screen(node.position, self.viewport);
            let distance = (centre.x - x).hypot(centre.y - y);
            if distance <= self.screen_radius(index).max(FINGER) && distance < best {
                nearest = Some(index);
                best = distance;
            }
        }
        nearest
    }

    const fn stop_following(&mut self) {
        self.fitted = false;
        self.follows = false;
        self.flight = None;
    }

    /// Every node in view, away from the legend: below it or left of it, whichever is larger.
    fn fit_camera(&self) -> GraphCamera {
        let circles = || {
            self.snapshot
                .nodes
                .iter()
                .map(|node| (node.position, node.radius))
        };
        let fit = |viewport: Point| {
            let mut camera = GraphCamera::default();
            camera.fit_circles(circles(), viewport);
            camera
        };
        let Some(legend) = self.legend else {
            return fit(self.viewport);
        };
        let mut below = fit(point(
            self.viewport.x,
            (self.viewport.y - legend.bottom).max(0.0),
        ));
        below.pan.y += legend.bottom / 2.0;
        let left_width = legend.left.max(0.0);
        let mut left = fit(point(left_width, self.viewport.y));
        left.pan.x -= (self.viewport.x - left_width) / 2.0;
        if left.zoom > below.zoom { left } else { below }
    }

    fn centred_on(&self, index: usize, zoom: f32) -> GraphCamera {
        let position = self
            .snapshot
            .nodes
            .get(index)
            .map_or_else(Point::default, |node| node.position);
        GraphCamera {
            pan: point(-position.x * zoom, -position.y * zoom),
            zoom,
        }
    }

    fn goal(&self, goal: Goal, from: GraphCamera) -> GraphCamera {
        match goal {
            Goal::Fit => self.fit_camera(),
            Goal::Node(index) => self.centred_on(index, from.zoom.clamp(FIND_ZOOM, MAX_ZOOM)),
        }
    }

    /// Moves the camera by `dt` seconds: a flight, else Fit or Find keeping their hold.
    fn advance_camera(&mut self, dt: f32) {
        if let Some(mut flight) = self.flight {
            flight.elapsed += dt.max(0.0);
            let t = (flight.elapsed / FLIGHT).clamp(0.0, 1.0);
            let eased = t * t * 2.0f32.mul_add(-t, 3.0);
            let goal = self.goal(flight.goal, flight.from);
            let ease = |from: f32, to: f32| (to - from).mul_add(eased, from);
            self.camera = GraphCamera {
                pan: point(
                    ease(flight.from.pan.x, goal.pan.x),
                    ease(flight.from.pan.y, goal.pan.y),
                ),
                zoom: ease(flight.from.zoom, goal.zoom),
            };
            self.flight = (t < 1.0).then_some(flight);
        } else if self.fitted {
            self.camera = self.fit_camera();
        } else if self.follows
            && let Some(selected) = self.selected
        {
            self.camera = self.centred_on(selected, self.camera.zoom);
        }
    }

    fn fly(&mut self, goal: Goal) {
        if self.viewport.x <= 0.0 || self.viewport.y <= 0.0 {
            self.camera = self.goal(goal, self.camera);
            return;
        }
        self.flight = Some(Flight {
            from: self.camera,
            elapsed: 0.0,
            goal,
        });
    }

    fn frame(&mut self, dt: f32) -> GraphFrame {
        self.advance_camera(dt);
        let count = self.snapshot.nodes.len();
        let mut centers = Vec::with_capacity(count.saturating_mul(2));
        let mut radii = Vec::with_capacity(count);
        for (index, node) in self.snapshot.nodes.iter().enumerate() {
            let centre = self.camera.world_to_screen(node.position, self.viewport);
            centers.push(centre.x);
            centers.push(centre.y);
            radii.push(self.screen_radius(index));
        }
        let focus = self
            .selected
            .filter(|index| *index < count)
            .map(|index| GraphFocus::new(&self.snapshot, index));
        let dimmed = focus.as_ref().map_or_else(Vec::new, |focus| {
            (0..count)
                .map(|index| !focus.includes_node(index))
                .collect()
        });
        let (mut outgoing, mut incoming, mut both) = (Vec::new(), Vec::new(), Vec::new());
        if let Some(focus) = &focus {
            for (index, edge) in self.snapshot.edges.iter().enumerate() {
                let Ok(index) = u32::try_from(index) else {
                    continue;
                };
                match focus.direction_of(edge) {
                    Some(IncidentDirection::Outgoing) => outgoing.push(index),
                    Some(IncidentDirection::Incoming) => incoming.push(index),
                    Some(IncidentDirection::Both) => both.push(index),
                    None => {}
                }
            }
        }
        let labels = self.labels(&centers, &radii, focus.as_ref());
        GraphFrame {
            centers,
            radii,
            zoom: self.camera.zoom,
            selected: self.selected.and_then(|index| u32::try_from(index).ok()),
            dimmed,
            outgoing,
            incoming,
            both,
            labels,
            active: self.awake() || self.flight.is_some(),
        }
    }

    /// The labels to draw: the selection and its neighbours at any zoom; every node in view from
    /// [`ALL_LABELS_MIN_ZOOM`] on (the desktop's threshold). Below its circle, or above it at the
    /// bottom edge; the selection first, then its neighbours, then larger nodes, so that none
    /// overlaps another.
    fn labels(
        &self,
        centers: &[f32],
        radii: &[f32],
        focus: Option<&GraphFocus>,
    ) -> Vec<GraphLabelPlace> {
        if self.label_widths.len() != self.snapshot.nodes.len() || self.label_height <= 0.0 {
            return Vec::new();
        }
        let viewport = Rect {
            left: 0.0,
            top: 0.0,
            right: self.viewport.x,
            bottom: self.viewport.y,
        };
        let mut candidates: Vec<usize> = label_node_indices(
            &self.snapshot.nodes,
            self.camera,
            self.viewport,
            self.selected,
        );
        if let Some(focus) = focus {
            candidates.extend((0..self.snapshot.nodes.len()).filter(|i| focus.includes_node(*i)));
        }
        candidates.sort_unstable();
        candidates.dedup();
        let rank = |index: usize| -> u8 {
            match focus {
                Some(focus) if focus.source() == index => 0,
                Some(focus) if focus.includes_node(index) => 1,
                _ => 2,
            }
        };
        let mut placed: Vec<(usize, u8, f32, Rect)> = candidates
            .into_iter()
            .filter_map(|index| {
                let x = *centers.get(index.checked_mul(2)?)?;
                let y = *centers.get(index.checked_mul(2)?.checked_add(1)?)?;
                let radius = *radii.get(index)?;
                if x < 0.0 || x > viewport.right || y < 0.0 || y > viewport.bottom {
                    return None;
                }
                let width = self.label_widths.get(index)?.min(viewport.right);
                let height = self.label_height;
                let left = (x - width / 2.0).clamp(0.0, (viewport.right - width).max(0.0));
                let below = y + radius + LABEL_GAP;
                let top = if below + height <= viewport.bottom {
                    below
                } else {
                    (y - radius - LABEL_GAP - height).max(0.0)
                };
                let rect = Rect {
                    left,
                    top,
                    right: left + width,
                    bottom: top + height,
                };
                let inside = rect.left >= 0.0
                    && rect.top >= 0.0
                    && rect.right <= viewport.right
                    && rect.bottom <= viewport.bottom
                    && width > 0.0;
                let clear = self.legend.is_none_or(|legend| !legend.overlaps(rect));
                (inside && clear).then_some((index, rank(index), radius, rect))
            })
            .collect();
        placed.sort_by(|a, b| a.1.cmp(&b.1).then(b.2.total_cmp(&a.2)).then(a.0.cmp(&b.0)));
        let mut drawn: Vec<(usize, Rect)> = Vec::new();
        for (index, _, _, rect) in placed {
            if drawn.iter().all(|(_, other)| !other.overlaps(rect)) {
                drawn.push((index, rect));
            }
        }
        drawn
            .into_iter()
            .filter_map(|(index, rect)| {
                Some(GraphLabelPlace {
                    node: u32::try_from(index).ok()?,
                    x: rect.left,
                    y: rect.top,
                })
            })
            .collect()
    }
}

struct Shared {
    inner: Mutex<Inner>,
    wake: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// An open graph (architecture §2.1, data plane): its physics thread, its camera and its gestures.
///
/// Every call takes a short lock and touches memory only: call them from the UI thread and the
/// render loop. Coordinates are the shell's points, from the canvas's top left.
#[derive(uniffi::Object)]
pub struct GraphSession {
    id: u64,
    model: GraphModel,
    shared: Arc<Shared>,
}

static SESSIONS: AtomicU64 = AtomicU64::new(0);

impl GraphSession {
    /// A session over `snapshot`, its physics on its own thread (`threaded`), or stepped by
    /// [`Self::tick`] (host tests).
    #[must_use]
    pub fn start(model: GraphModel, snapshot: GraphSnapshot, threaded: bool) -> Arc<Self> {
        let shared = Arc::new(Shared {
            inner: Mutex::new(Inner {
                label_widths: Vec::new(),
                label_height: 0.0,
                legend: None,
                snapshot,
                simulation: Simulation::default(),
                pressed: None,
                dragging: false,
                camera: GraphCamera::default(),
                viewport: Point::default(),
                fitted: true,
                follows: false,
                flight: None,
                selected: None,
            }),
            wake: Condvar::new(),
        });
        if threaded {
            let weak = Arc::downgrade(&shared);
            // Without the thread the graph does not move; it still draws, pans and opens nodes.
            let _ = std::thread::Builder::new()
                .name("datalith-graph".into())
                .spawn(move || physics(&weak));
        }
        Arc::new(Self {
            id: SESSIONS.fetch_add(1, Ordering::Relaxed).saturating_add(1),
            model,
            shared,
        })
    }

    /// This session's number: `BaseBody::Graph::session`.
    #[must_use]
    pub const fn id(&self) -> u64 {
        self.id
    }

    /// One physics step, as the thread takes them. Host tests only step this way.
    pub fn tick(&self) {
        let mut inner = self.shared.lock();
        if inner.awake() {
            inner.step();
        }
    }

    /// Each node's world position: x0, y0, x1, y1…
    #[must_use]
    pub fn world_positions(&self) -> Vec<f32> {
        self.shared
            .lock()
            .snapshot
            .nodes
            .iter()
            .flat_map(|node| [node.position.x, node.position.y])
            .collect()
    }

    /// Whether the layout still moves.
    #[must_use]
    pub fn awake(&self) -> bool {
        self.shared.lock().awake()
    }

    /// The index of the node at `path`.
    #[must_use]
    pub fn node(&self, path: &str) -> Option<usize> {
        self.model.nodes.iter().position(|node| node.path == path)
    }

    /// Takes the camera of `other`, the session it replaces for the same view.
    pub fn adopt(&self, other: &Self) {
        let (camera, fitted) = {
            let inner = other.shared.lock();
            (inner.camera, inner.fitted)
        };
        let mut inner = self.shared.lock();
        inner.camera = camera;
        inner.fitted = fitted;
    }

    fn changed(&self, inner: MutexGuard<'_, Inner>) {
        drop(inner);
        self.shared.wake.notify_all();
    }
}

#[uniffi::export]
impl GraphSession {
    /// Nodes, edges, styles, legend and words: read once.
    #[must_use]
    pub fn model(&self) -> GraphModel {
        self.model.clone()
    }

    /// The next frame, `dt` seconds after the last one: advances the camera's flight and copies
    /// the latest positions.
    #[must_use]
    pub fn frame(&self, dt: f32) -> GraphFrame {
        self.shared.lock().frame(dt)
    }

    /// The canvas's size. While the graph is fitted, the camera follows it.
    pub fn set_viewport(&self, width: f32, height: f32) {
        let mut inner = self.shared.lock();
        inner.viewport = point(width.max(0.0), height.max(0.0));
        if inner.fitted && inner.flight.is_none() {
            inner.camera = inner.fit_camera();
        }
    }

    /// Each node's label width and the label height, measured by the shell in its font: again
    /// when the text size changes.
    pub fn set_label_sizes(&self, widths: Vec<f32>, height: f32) {
        let mut inner = self.shared.lock();
        inner.label_widths = widths;
        inner.label_height = height;
    }

    /// A box the shell draws over the canvas (the legend): labels avoid it and Fit keeps nodes
    /// out of it. A zero size removes it.
    pub fn set_legend(&self, x: f32, y: f32, width: f32, height: f32) {
        let mut inner = self.shared.lock();
        inner.legend = (width > 0.0 && height > 0.0).then_some(Rect {
            left: x,
            top: y,
            right: x + width,
            bottom: y + height,
        });
    }

    /// A finger went down: the node under it, if any, which a drag then moves. Stops a flight.
    #[must_use]
    pub fn press(&self, x: f32, y: f32) -> Option<u32> {
        let index = {
            let mut inner = self.shared.lock();
            inner.flight = None;
            let index = inner.hit(x, y)?;
            let world = inner.world(x, y);
            let node = inner.snapshot.nodes.get_mut(index)?;
            node.velocity = Point::default();
            let grip = point(node.position.x - world.x, node.position.y - world.y);
            inner.pressed = Some((index, grip));
            index
        };
        u32::try_from(index).ok()
    }

    /// The finger moved past the slop with the pressed node: it follows the finger, pinned.
    pub fn drag(&self, x: f32, y: f32) {
        let mut inner = self.shared.lock();
        let Some((index, grip)) = inner.pressed else {
            return;
        };
        let world = inner.world(x, y);
        let Some(node) = inner.snapshot.nodes.get_mut(index) else {
            return;
        };
        node.position = point(world.x + grip.x, world.y + grip.y);
        node.velocity = Point::default();
        inner.dragging = true;
        inner.stop_following();
        inner.reheat();
        self.changed(inner);
    }

    /// Every finger is up: the dragged node is let go and the layout settles around it.
    pub fn release(&self) {
        let mut inner = self.shared.lock();
        if std::mem::take(&mut inner.dragging) {
            inner.reheat();
        }
        if let Some((index, _)) = inner.pressed.take()
            && let Some(node) = inner.snapshot.nodes.get_mut(index)
        {
            node.velocity = Point::default();
        }
        self.changed(inner);
    }

    /// One finger on empty space moved the canvas.
    pub fn pan(&self, dx: f32, dy: f32) {
        let mut inner = self.shared.lock();
        inner.stop_following();
        inner.camera.pan.x += dx;
        inner.camera.pan.y += dy;
    }

    /// Two fingers: the world point under the previous midpoint goes under the current one, at
    /// the zoom times `scale` (0.1–8).
    pub fn pinch(&self, from_x: f32, from_y: f32, to_x: f32, to_y: f32, scale: f32) {
        let mut inner = self.shared.lock();
        inner.stop_following();
        let world = inner.world(from_x, from_y);
        let zoom = (inner.camera.zoom * scale).clamp(MIN_ZOOM, MAX_ZOOM);
        let viewport = inner.viewport;
        inner.camera = GraphCamera {
            pan: point(
                world.x.mul_add(-zoom, to_x - viewport.x / 2.0),
                world.y.mul_add(-zoom, to_y - viewport.y / 2.0),
            ),
            zoom,
        };
    }

    /// A double tap on empty space: zooms by `factor` around it.
    pub fn zoom_at(&self, x: f32, y: f32, factor: f32) {
        let mut inner = self.shared.lock();
        inner.stop_following();
        let viewport = inner.viewport;
        let zoom = inner.camera.zoom * factor;
        inner.camera.zoom_at(zoom, point(x, y), viewport);
    }

    /// A tap that did not move: the node's path, which the shell opens (`BaseRowOpened`). On
    /// empty space the selection goes.
    #[must_use]
    pub fn tap(&self, x: f32, y: f32) -> Option<String> {
        let mut inner = self.shared.lock();
        let hit = inner.hit(x, y);
        if hit.is_none() {
            inner.selected = None;
            inner.follows = false;
        }
        drop(inner);
        self.model.nodes.get(hit?).map(|node| node.path.clone())
    }

    /// A long press: selects the node, which keeps its labels until a tap on empty space (§11).
    #[must_use]
    pub fn long_press(&self, x: f32, y: f32) -> Option<u32> {
        let index = {
            let mut inner = self.shared.lock();
            let index = inner.hit(x, y)?;
            inner.selected = Some(index);
            inner.follows = false;
            index
        };
        u32::try_from(index).ok()
    }

    /// Selects `node` and flies to it; `animated` false jumps (a screen reader's focus).
    pub fn find(&self, node: u32, animated: bool) {
        let Ok(index) = usize::try_from(node) else {
            return;
        };
        let mut inner = self.shared.lock();
        if index >= inner.snapshot.nodes.len() {
            return;
        }
        inner.selected = Some(index);
        inner.fitted = false;
        inner.follows = true;
        if animated {
            inner.fly(Goal::Node(index));
        } else {
            inner.flight = None;
            inner.camera = inner.goal(Goal::Node(index), inner.camera);
        }
    }

    /// Fit: flies back to every node, and keeps them in view while the layout settles.
    pub fn fit(&self) {
        let mut inner = self.shared.lock();
        inner.fitted = true;
        inner.follows = false;
        inner.fly(Goal::Fit);
    }

    /// The camera, as the visit's position (`App::set_viewport`).
    #[must_use]
    pub fn position(&self) -> ViewPosition {
        let (camera, fitted) = {
            let inner = self.shared.lock();
            (inner.camera, inner.fitted)
        };
        ViewPosition {
            encoded: format!(
                "graph {} {} {} {}",
                camera.pan.x,
                camera.pan.y,
                camera.zoom,
                u8::from(fitted)
            ),
        }
    }

    /// Puts the camera where [`Self::position`] left it. Another encoding is ignored.
    #[expect(
        clippy::needless_pass_by_value,
        reason = "UniFFI hands records over by value"
    )]
    pub fn restore(&self, position: ViewPosition) {
        let mut parts = position.encoded.split(' ');
        if parts.next() != Some("graph") {
            return;
        }
        let numbers: Vec<f32> = parts.filter_map(|part| part.parse().ok()).collect();
        let [x, y, zoom, fitted] = numbers.as_slice() else {
            return;
        };
        if !(x.is_finite() && y.is_finite() && zoom.is_finite()) {
            return;
        }
        let mut inner = self.shared.lock();
        inner.flight = None;
        inner.follows = false;
        inner.fitted = *fitted > 0.0;
        inner.camera = GraphCamera {
            pan: point(*x, *y),
            zoom: zoom.clamp(MIN_ZOOM, MAX_ZOOM),
        };
    }
}

/// The physics thread: a step per tick while the layout moves; parked while it sleeps; gone once
/// the session is.
fn physics(weak: &Weak<Shared>) {
    loop {
        let Some(shared) = weak.upgrade() else {
            return;
        };
        {
            let mut inner = shared.lock();
            if !inner.awake() {
                let _ = shared.wake.wait_timeout(inner, PARKED);
                continue;
            }
            inner.step();
        }
        drop(shared);
        std::thread::sleep(TICK);
    }
}

/// The touch defaults where the Base leaves them unset: a 1-wide border and a selected node 1.25
/// times larger (the old Android crate's).
fn touch_config(config: &GraphConfig) -> GraphConfig {
    let mut config = config.clone();
    for style in [&mut config.display.node, &mut config.display.orphan.node] {
        style.hover.size.get_or_insert(1.25);
        style.border.width.get_or_insert(1.0);
    }
    config
}

/// The graph of `snapshot`'s view, with its words.
#[must_use]
pub fn build(
    config: &GraphConfig,
    root: &std::path::Path,
    snapshot: &BaseSnapshot,
    locale: &str,
) -> (GraphModel, GraphSnapshot) {
    let config = touch_config(config);
    let graph = vault_graph::build(&config, root, snapshot);
    let class_of = |key: &str| {
        let row = snapshot
            .rows
            .iter()
            .find(|row| vault_base::path_text(&row.path) == key)?;
        let index = row.class_hits.iter().position(|hit| *hit)?;
        config.classes.get(index).map(|class| class.name.clone())
    };
    let tint = |color: Option<GraphColor>| color.map(GraphTint::from);
    let nodes = graph
        .nodes
        .iter()
        .map(|node| {
            let class_name = class_of(&node.key);
            let name = node.key.rsplit('/').next().unwrap_or_default().to_owned();
            let description = class_name.as_ref().map_or_else(
                || name.clone(),
                |class| {
                    strings::format(
                        TextId::GraphNodeDescription,
                        locale,
                        &[("name", &name), ("class", class)],
                    )
                },
            );
            GraphNodeView {
                path: node.key.clone(),
                label: node.label.clone(),
                class_name,
                orphan: node.orphan,
                color: tint(node.color),
                border: tint(node.border_color),
                border_width: node.border_width,
                pressed_color: tint(node.hover_color),
                pressed_border: tint(node.hover_border_color),
                pressed_border_width: node.hover_border_width,
                description,
            }
        })
        .collect::<Vec<_>>();
    let paint = |style: vault_graph::ViewEdgeStyle| GraphEdgePaint {
        color: tint(style.color),
        width: style.width,
    };
    let text = |id: TextId| strings::text(id, locale).to_owned();
    let model = GraphModel {
        labels: GraphLabels {
            canvas: strings::format(
                TextId::GraphCanvas,
                locale,
                &[("count", &nodes.len().to_string())],
            ),
            open: text(TextId::GraphOpen),
            neighbours: text(TextId::GraphNeighbours),
            legend: text(TextId::GraphLegend),
            legend_expand: text(TextId::GraphLegendExpand),
            legend_collapse: text(TextId::GraphLegendCollapse),
        },
        nodes,
        edges: graph
            .edges
            .iter()
            .filter_map(|edge| {
                Some(GraphEdgeView {
                    source: u32::try_from(edge.source).ok()?,
                    target: u32::try_from(edge.target).ok()?,
                })
            })
            .collect(),
        edge: GraphEdgePaint {
            color: tint(graph.edge_color),
            width: graph.edge_width,
        },
        outgoing: paint(graph.edge_hover_outgoing),
        incoming: paint(graph.edge_hover_incoming),
        both: paint(graph.edge_hover_both),
        arrows: graph.arrow,
        legend: graph
            .legend
            .iter()
            .map(|entry| GraphLegendRow {
                name: entry.name.clone(),
                color: tint(entry.color),
            })
            .collect(),
        summaries: graph.summaries.clone(),
    };
    (model, graph)
}

/// The Find sheet's rows, best first.
///
/// The nodes whose label holds `query`, ignoring case: an exact match first, then the labels
/// that start with it, then the others, each by label then path. `among` limits them to some
/// nodes (a node's neighbours).
#[must_use]
pub fn find(model: &GraphModel, query: &str, among: Option<&[usize]>) -> Vec<usize> {
    let term = query.trim().to_lowercase();
    let mut found: Vec<(u8, String, &str, usize)> = model
        .nodes
        .iter()
        .enumerate()
        .filter(|(index, _)| among.is_none_or(|among| among.contains(index)))
        .filter_map(|(index, node)| {
            let label = node.label.to_lowercase();
            let rank = if label == term {
                0
            } else if label.starts_with(&term) {
                1
            } else if label.contains(&term) {
                2
            } else {
                return None;
            };
            Some((rank, label, node.path.as_str(), index))
        })
        .collect();
    found.sort();
    found.into_iter().map(|(_, _, _, index)| index).collect()
}

/// The nodes linked to `index`, either way.
#[must_use]
pub fn neighbours(model: &GraphModel, index: usize) -> Vec<usize> {
    let mut found: Vec<usize> = model
        .edges
        .iter()
        .filter_map(|edge| {
            let source = usize::try_from(edge.source).ok()?;
            let target = usize::try_from(edge.target).ok()?;
            if source == index {
                Some(target)
            } else if target == index {
                Some(source)
            } else {
                None
            }
        })
        .collect();
    found.sort_unstable();
    found.dedup();
    found
}
