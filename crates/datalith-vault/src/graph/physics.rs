pub mod mobile;

use super::{Point, point};

use conv::{ConvAsUtil, ConvUtil, UnwrapOrInf};

use super::model::{GraphSnapshot, deterministic_position};

const VELOCITY_DAMPING: f32 = 0.64;
const COOLING: f32 = 0.996;
const SLEEP_ALPHA: f32 = 0.002;
const BARNES_HUT_THETA: f32 = 1.0;
const MAX_ACCELERATION: f32 = 4.0;
const MAX_VELOCITY: f32 = 16.0;

pub(super) fn vector_length(vector: Point) -> f32 {
    vector.x.hypot(vector.y)
}

pub(super) fn clamp_magnitude(vector: Point, maximum: f32) -> Point {
    let length = vector_length(vector);
    if !length.is_finite() {
        return Point::default();
    }
    if length <= maximum || length == 0.0 {
        vector
    } else {
        point(vector.x * maximum / length, vector.y * maximum / length)
    }
}

pub(super) fn link_force_scale(degree: usize) -> f32 {
    let degree: f32 = degree.max(1).approx().unwrap_or_inf();
    1.0 / degree
}

#[derive(Debug)]
pub struct Simulation {
    alpha: f32,
    pending: Option<Iteration>,
}

impl Default for Simulation {
    fn default() -> Self {
        Self {
            alpha: 1.0,
            pending: None,
        }
    }
}

impl Simulation {
    pub fn step(&mut self, snapshot: &mut GraphSnapshot, pinned: Option<usize>) {
        self.run(snapshot, pinned, None);
    }

    /// Yield between batches of tree insertions, repulsions and link forces.
    /// Only publish positions after a complete iteration.
    pub fn advance(
        &mut self,
        snapshot: &mut GraphSnapshot,
        pinned: Option<usize>,
        budget: std::time::Duration,
    ) {
        if let Some(deadline) = std::time::Instant::now().checked_add(budget) {
            while !self.is_sleeping()
                && !snapshot.nodes.is_empty()
                && std::time::Instant::now() < deadline
            {
                self.run(snapshot, pinned, Some(deadline));
            }
        }
    }

    fn run(
        &mut self,
        snapshot: &mut GraphSnapshot,
        pinned: Option<usize>,
        deadline: Option<std::time::Instant>,
    ) {
        if self.is_sleeping() || snapshot.nodes.is_empty() {
            return;
        }
        let work = self.pending.get_or_insert_with(|| Iteration::new(snapshot));
        if !work.compute(snapshot, deadline) {
            return;
        }
        let forces = std::mem::take(&mut work.forces);
        self.pending = None;
        let node_count = snapshot.nodes.len();
        for (index, (node, force)) in snapshot.nodes.iter_mut().zip(forces).enumerate() {
            if pinned == Some(index) {
                node.velocity = Point::default();
                continue;
            }
            let acceleration = clamp_magnitude(
                point(force.x * self.alpha, force.y * self.alpha),
                MAX_ACCELERATION,
            );
            node.velocity = clamp_magnitude(
                point(
                    (node.velocity.x + acceleration.x) * VELOCITY_DAMPING,
                    (node.velocity.y + acceleration.y) * VELOCITY_DAMPING,
                ),
                MAX_VELOCITY,
            );
            node.position.x += node.velocity.x;
            node.position.y += node.velocity.y;
            if !node.position.x.is_finite() || !node.position.y.is_finite() {
                node.position =
                    deterministic_position(&node.relative_path.to_string_lossy(), node_count);
                node.velocity = Point::default();
            }
        }

        self.alpha *= COOLING;
    }

    pub fn reheat(&mut self) {
        self.pending = None;
        self.alpha = 1.0;
    }

    #[must_use]
    pub const fn is_sleeping(&self) -> bool {
        self.alpha <= SLEEP_ALPHA
    }
}

#[derive(Debug)]
struct Iteration {
    tree: QuadTree,
    forces: Vec<Point>,
    link_degrees: Vec<usize>,
    inserted: usize,
    repelled: usize,
    linked: usize,
}

impl Iteration {
    fn new(snapshot: &GraphSnapshot) -> Self {
        let positions: Vec<_> = snapshot.nodes.iter().map(|n| n.position).collect();
        let tree = QuadTree::new(&positions);
        let mut link_degrees = vec![0_usize; snapshot.nodes.len()];
        for edge in &snapshot.edges {
            if let Some(degree) = link_degrees.get_mut(edge.source) {
                *degree = degree.saturating_add(1);
            }
            if let Some(degree) = link_degrees.get_mut(edge.target) {
                *degree = degree.saturating_add(1);
            }
        }

        Self {
            tree,
            link_degrees,
            forces: vec![Point::default(); snapshot.nodes.len()],
            inserted: 0,
            repelled: 0,
            linked: 0,
        }
    }

    fn compute(&mut self, snapshot: &GraphSnapshot, deadline: Option<std::time::Instant>) -> bool {
        let expired = |index: usize| {
            index.is_multiple_of(32) && deadline.is_some_and(|end| std::time::Instant::now() >= end)
        };
        while self.inserted < snapshot.nodes.len() {
            if expired(self.inserted) {
                return false;
            }
            self.tree.insert(0, self.inserted, 0);
            self.inserted = self.inserted.saturating_add(1);
        }
        let physics = snapshot.physics;
        let forces = &mut self.forces;
        let tree = &self.tree;
        let link_degrees = &self.link_degrees;
        for (index, node) in snapshot.nodes.iter().enumerate().skip(self.repelled) {
            if expired(index) {
                return false;
            }
            self.repelled = index.saturating_add(1);
            let repel = tree.repulsion(index, node.position, physics.repulsion.strength);
            let Some(force) = forces.get_mut(index) else {
                continue;
            };
            force.x += repel.x;
            force.y += repel.y;
            force.x =
                (node.position.x * physics.center.strength).mul_add(-node.center_weight, force.x);
            force.y =
                (node.position.y * physics.center.strength).mul_add(-node.center_weight, force.y);
        }

        for (i, edge) in snapshot.edges.iter().enumerate().skip(self.linked) {
            if expired(i) {
                return false;
            }
            self.linked = i.saturating_add(1);
            let Some(source) = snapshot.nodes.get(edge.source).map(|node| node.position) else {
                continue;
            };
            let Some(target) = snapshot.nodes.get(edge.target).map(|node| node.position) else {
                continue;
            };
            let delta = point(target.x - source.x, target.y - source.y);
            let distance = delta.x.hypot(delta.y).max(0.001);
            let magnitude = (distance - physics.link.distance) * physics.link.strength;
            let force = point(
                delta.x / distance * magnitude,
                delta.y / distance * magnitude,
            );
            let source_scale =
                link_force_scale(link_degrees.get(edge.source).copied().unwrap_or_default());
            let target_scale =
                link_force_scale(link_degrees.get(edge.target).copied().unwrap_or_default());
            let Some(source_force) = forces.get_mut(edge.source) else {
                continue;
            };
            source_force.x = force.x.mul_add(source_scale, source_force.x);
            source_force.y = force.y.mul_add(source_scale, source_force.y);
            let Some(target_force) = forces.get_mut(edge.target) else {
                continue;
            };
            target_force.x = force.x.mul_add(-target_scale, target_force.x);
            target_force.y = force.y.mul_add(-target_scale, target_force.y);
        }

        true
    }
}

#[derive(Clone, Debug)]
struct QuadNode {
    center: Point,
    half_size: f32,
    mass: f32,
    mass_center: Point,
    body: Option<usize>,
    children: [Option<usize>; 4],
}

impl QuadNode {
    fn new(center: Point, half_size: f32) -> Self {
        Self {
            center,
            half_size,
            mass: 0.0,
            mass_center: Point::default(),
            body: None,
            children: [None; 4],
        }
    }

    fn contains(&self, point: Point) -> bool {
        point.x >= self.center.x - self.half_size
            && point.x <= self.center.x + self.half_size
            && point.y >= self.center.y - self.half_size
            && point.y <= self.center.y + self.half_size
    }
}

#[derive(Clone, Debug)]
struct QuadTree {
    nodes: Vec<QuadNode>,
    positions: Vec<Point>,
}

impl QuadTree {
    fn new(positions: &[Point]) -> Self {
        let Some(first) = positions.first() else {
            return Self {
                nodes: Vec::new(),
                positions: Vec::new(),
            };
        };
        let (mut min_x, mut max_x, mut min_y, mut max_y) = (first.x, first.x, first.y, first.y);
        for position in positions.iter().skip(1) {
            min_x = min_x.min(position.x);
            max_x = max_x.max(position.x);
            min_y = min_y.min(position.y);
            max_y = max_y.max(position.y);
        }
        let center = point(min_x.midpoint(max_x), min_y.midpoint(max_y));
        let half_size = ((max_x - min_x).max(max_y - min_y) / 2.0 + 1.0).max(1.0);
        let mut tree = Self {
            nodes: Vec::with_capacity(positions.len().saturating_mul(2).max(1)),
            positions: positions.to_vec(),
        };
        tree.nodes.push(QuadNode::new(center, half_size));
        tree
    }

    fn insert(&mut self, node_index: usize, body: usize, depth: usize) {
        let Some(position) = self.positions.get(body).copied() else {
            return;
        };
        let (has_children, existing, center, half_size) = {
            let Some(node) = self.nodes.get_mut(node_index) else {
                return;
            };
            let new_mass = node.mass + 1.0;
            node.mass_center = point(
                node.mass_center.x.mul_add(node.mass, position.x) / new_mass,
                node.mass_center.y.mul_add(node.mass, position.y) / new_mass,
            );
            node.mass = new_mass;
            if !node.children.iter().any(Option::is_some) && node.body.is_none() {
                node.body = Some(body);
                return;
            }
            if depth >= 20 || node.half_size <= 0.001 {
                node.body = None;
                return;
            }
            let has_children = node.children.iter().any(Option::is_some);
            let existing = node.body;
            let center = node.center;
            let half_size = node.half_size;
            node.body = None;
            (has_children, existing, center, half_size)
        };
        if !has_children && let Some(existing) = existing {
            self.insert_into_child(
                node_index,
                existing,
                depth.saturating_add(1),
                center,
                half_size,
            );
        }
        self.insert_into_child(node_index, body, depth.saturating_add(1), center, half_size);
    }

    fn insert_into_child(
        &mut self,
        parent: usize,
        body: usize,
        depth: usize,
        center: Point,
        half_size: f32,
    ) {
        let Some(position) = self.positions.get(body).copied() else {
            return;
        };
        let right = usize::from(position.x >= center.x);
        let bottom = usize::from(position.y >= center.y);
        let quadrant = (bottom << 1) | right;
        let existing = self
            .nodes
            .get(parent)
            .and_then(|node| node.children.get(quadrant).copied())
            .flatten();
        let child = if let Some(child) = existing {
            child
        } else {
            let child_half = half_size / 2.0;
            let child_center = point(
                center.x + if right == 1 { child_half } else { -child_half },
                center.y + if bottom == 1 { child_half } else { -child_half },
            );
            let child = self.nodes.len();
            self.nodes.push(QuadNode::new(child_center, child_half));
            if let Some(node) = self.nodes.get_mut(parent)
                && let Some(slot) = node.children.get_mut(quadrant)
            {
                *slot = Some(child);
            }
            child
        };
        self.insert(child, body, depth);
    }

    fn repulsion(&self, body: usize, position: Point, strength: f32) -> Point {
        if self.nodes.is_empty() {
            Point::default()
        } else {
            self.repulsion_from::<false>(0, body, position, strength)
        }
    }

    fn repulsion_from<const MOBILE: bool>(
        &self,
        node_index: usize,
        body: usize,
        position: Point,
        strength: f32,
    ) -> Point {
        let Some(node) = self.nodes.get(node_index) else {
            return Point::default();
        };
        if node.mass == 0.0 || node.body == Some(body) {
            return Point::default();
        }
        let mut delta = point(
            position.x - node.mass_center.x,
            position.y - node.mass_center.y,
        );
        if delta.y.mul_add(delta.y, delta.x * delta.x) < 0.000_001 {
            let angle = body
                .approx_as::<f32>()
                .unwrap_or_inf()
                .mul_add(2.399_963_1, node_index.approx_as::<f32>().unwrap_or_inf())
                .rem_euclid(std::f32::consts::TAU);
            delta = point(angle.cos() * 0.01, angle.sin() * 0.01);
        }
        let softening = if MOBILE { 0.0 } else { 16.0 };
        let distance_squared = delta.y.mul_add(delta.y, delta.x * delta.x) + softening;
        let distance = distance_squared.sqrt();
        let is_leaf = node.children.iter().all(Option::is_none);
        if is_leaf
            || (!node.contains(position) && node.half_size * 2.0 / distance < BARNES_HUT_THETA)
        {
            let magnitude = if MOBILE {
                strength * node.mass / distance.max(30.0)
            } else {
                strength * node.mass / distance_squared
            };
            return point(
                delta.x / distance * magnitude,
                delta.y / distance * magnitude,
            );
        }

        node.children
            .iter()
            .flatten()
            .fold(Point::default(), |mut force, child| {
                let child_force = self.repulsion_from::<MOBILE>(*child, body, position, strength);
                force.x += child_force.x;
                force.y += child_force.y;
                force
            })
    }
}
