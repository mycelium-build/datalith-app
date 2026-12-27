//! A touch-driven layout. Links and collisions use predicted positions so that
//! neighbours follow a dragged note before the next visible frame.
use super::{GraphSnapshot, Point, QuadTree, point};
use std::time::{Duration, Instant};

const COOLING: f32 = 0.977_237_2; // 1 to 0.001 in 300 ticks.
const DRAG_HEAT: f32 = 0.3;
const DIAMETER: f32 = 120.0;

pub struct Simulation {
    heat: f32,
    degrees: Vec<f32>,
    velocities: Vec<Point>,
    pending: Option<Charge>,
}

struct Charge {
    tree: QuadTree,
    inserted: usize,
    repelled: usize,
}

impl Simulation {
    #[must_use]
    pub fn new(layout: &GraphSnapshot) -> Self {
        let mut degrees = vec![0.0; layout.nodes.len()];
        for edge in &layout.edges {
            for i in [edge.source, edge.target] {
                if let Some(degree) = degrees.get_mut(i) {
                    *degree += 1.0;
                }
            }
        }
        Self {
            heat: 1.0,
            degrees,
            velocities: Vec::with_capacity(layout.nodes.len()),
            pending: None,
        }
    }

    pub fn reheat(&mut self) {
        self.heat = DRAG_HEAT;
        self.pending = None;
    }

    #[must_use]
    pub const fn is_sleeping(&self) -> bool {
        self.heat <= 0.001
    }

    pub fn advance(&mut self, layout: &mut GraphSnapshot, pinned: Option<usize>, budget: Duration) {
        let Some(deadline) = Instant::now().checked_add(budget) else {
            return;
        };
        for _ in 0..budget.as_micros().div_ceil(1000) {
            if self.is_sleeping() || Instant::now() >= deadline {
                break;
            }
            if self.pending.is_none() {
                let target = if pinned.is_some() { DRAG_HEAT } else { 0.0 };
                self.heat = (self.heat - target).mul_add(COOLING, target);
                self.start(layout);
            }
            if let Some(charge) = &mut self.pending
                && !charge.apply(&mut self.velocities, self.heat, deadline)
            {
                return;
            }
            self.pending = None;
            self.collide(layout);
            for (i, (node, v)) in layout.nodes.iter_mut().zip(&self.velocities).enumerate() {
                if Some(i) == pinned {
                    node.velocity = Point::default();
                } else {
                    node.velocity = point(v.x * 0.6, v.y * 0.6);
                    node.position.x += node.velocity.x;
                    node.position.y += node.velocity.y;
                }
            }
        }
    }

    fn start(&mut self, layout: &GraphSnapshot) {
        self.velocities.clear();
        let positions: Vec<_> = layout
            .nodes
            .iter()
            .map(|n| {
                self.velocities.push(point(
                    (-0.1 * self.heat).mul_add(n.position.x, n.velocity.x),
                    (-0.1 * self.heat).mul_add(n.position.y, n.velocity.y),
                ));
                n.position
            })
            .collect();
        for edge in &layout.edges {
            let (source, target) = (edge.source, edge.target);
            let Ok([from_velocity, to_velocity]) =
                self.velocities.get_disjoint_mut([source, target])
            else {
                continue;
            };
            let (Some(start), Some(end)) = (positions.get(source), positions.get(target)) else {
                continue;
            };
            let (Some(&source_degree), Some(&target_degree)) =
                (self.degrees.get(source), self.degrees.get(target))
            else {
                continue;
            };
            let delta = predicted_delta(*start, *from_velocity, *end, *to_velocity);
            let distance = delta.x.hypot(delta.y);
            let strength =
                (distance - 250.0) / distance * self.heat / source_degree.min(target_degree);
            shift(
                from_velocity,
                delta,
                strength * target_degree / (source_degree + target_degree),
            );
            shift(
                to_velocity,
                delta,
                -strength * source_degree / (source_degree + target_degree),
            );
        }
        self.pending = Some(Charge {
            tree: QuadTree::new(&positions),
            inserted: 0,
            repelled: 0,
        });
    }

    fn collide(&mut self, layout: &GraphSnapshot) {
        let mut order: Vec<_> = layout
            .nodes
            .iter()
            .zip(&self.velocities)
            .enumerate()
            .map(|(i, (node, v))| (node.position.x + v.x, i, node.position))
            .collect();
        order.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        while let Some((x, i, p)) = order.pop() {
            for &(other, j, q) in order.iter().rev() {
                if x - other >= DIAMETER {
                    break;
                }
                let Ok([a, b]) = self.velocities.get_disjoint_mut([i, j]) else {
                    continue;
                };
                let delta = predicted_delta(p, *a, q, *b);
                if delta.y.abs() >= DIAMETER {
                    continue;
                }
                let distance = delta.x.hypot(delta.y);
                if distance < DIAMETER {
                    let k = (DIAMETER - distance) * 0.25 / distance;
                    shift(a, delta, -k);
                    shift(b, delta, k);
                }
            }
        }
    }
}

fn predicted_delta(p: Point, a: Point, q: Point, b: Point) -> Point {
    let delta = point((q.x + b.x) - (p.x + a.x), (q.y + b.y) - (p.y + a.y));
    if delta == Point::default() {
        point(0.000_001, 0.000_001)
    } else {
        delta
    }
}

const fn shift(v: &mut Point, delta: Point, k: f32) {
    v.x = delta.x.mul_add(k, v.x);
    v.y = delta.y.mul_add(k, v.y);
}

impl Charge {
    fn apply(&mut self, velocities: &mut [Point], heat: f32, deadline: Instant) -> bool {
        while self.inserted < velocities.len() {
            if self.inserted.is_multiple_of(32) && Instant::now() >= deadline {
                return false;
            }
            self.tree.insert(0, self.inserted, 0);
            self.inserted = self.inserted.saturating_add(1);
        }
        for (i, (&p, v)) in self
            .tree
            .positions
            .iter()
            .zip(velocities)
            .enumerate()
            .skip(self.repelled)
        {
            if i.is_multiple_of(32) && Instant::now() >= deadline {
                return false;
            }
            let force = self.tree.repulsion_from::<true>(0, i, p, 1000.0 * heat);
            v.x += force.x;
            v.y += force.y;
            self.repelled = i.saturating_add(1);
        }
        true
    }
}
