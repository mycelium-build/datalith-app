//! The camera moving on its own: flying to a note or back to the whole
//! graph, and gliding on after two fingers let go of a pan.

use std::time::{Duration, Instant};

use gpui_kit::{Point, point};

use super::camera::Camera;

/// How long a flight lasts.
const FLIGHT: Duration = Duration::from_millis(320);
/// How quickly a glide slows down, per second.
const GLIDE_FRICTION: f32 = 5.;
/// A glide stops below this speed, in pixels per second.
const GLIDE_STOP: f32 = 30.;
/// Two fingers that let go slower than this, in pixels per second, do not
/// throw the graph.
const GLIDE_START: f32 = 250.;
/// The fastest throw, in pixels per second.
const GLIDE_MAX: f32 = 4000.;
/// A throw is measured over the last this long of the pan...
const THROW_SPAN: Duration = Duration::from_millis(100);
/// ...and only if the fingers still moved this recently when they lifted.
const THROW_RECENT: Duration = Duration::from_millis(80);

#[derive(Clone, Copy, Debug)]
pub(super) enum Motion {
    /// Flies from one camera to another. A flight that `fits` the graph
    /// keeps the camera following the layout as it spreads, once it lands.
    Flight {
        from: Camera,
        to: Camera,
        start: Instant,
        fits: bool,
    },
    /// Keeps panning at `velocity`, in pixels per second, slowing down.
    Glide { velocity: Point<f32>, last: Instant },
}

impl Motion {
    pub(super) fn flight(from: Camera, to: Camera, fits: bool) -> Self {
        Self::Flight {
            from,
            to,
            start: Instant::now(),
            fits,
        }
    }

    pub(super) fn glide(velocity: Point<f32>) -> Self {
        Self::Glide {
            velocity,
            last: Instant::now(),
        }
    }

    /// Moves `camera` to where the motion is at `now`. Returns whether it
    /// goes on.
    pub(super) fn step(&mut self, camera: &mut Camera, now: Instant) -> bool {
        match self {
            Self::Flight {
                from, to, start, ..
            } => {
                let t = now.saturating_duration_since(*start).as_secs_f32() / FLIGHT.as_secs_f32();
                *camera = from.toward(*to, ease_out(t));
                t < 1.
            }
            Self::Glide { velocity, last } => {
                let dt = now.saturating_duration_since(*last).as_secs_f32().min(0.05);
                *last = now;
                camera.pan.x = velocity.x.mul_add(dt, camera.pan.x);
                camera.pan.y = velocity.y.mul_add(dt, camera.pan.y);
                let keep = (-GLIDE_FRICTION * dt).exp();
                *velocity = point(velocity.x * keep, velocity.y * keep);
                velocity.x.hypot(velocity.y) > GLIDE_STOP
            }
        }
    }

    /// Where a flight lands, and whether it fits the graph.
    pub(super) const fn destination(&self) -> Option<(Camera, bool)> {
        match self {
            Self::Flight { to, fits, .. } => Some((*to, *fits)),
            Self::Glide { .. } => None,
        }
    }
}

/// How two fingers last moved the graph, to throw it when they lift.
#[derive(Debug, Default)]
pub(super) struct Throw {
    travel: Point<f32>,
    /// How far the pan had gone, and when, over the last [`THROW_SPAN`].
    samples: std::collections::VecDeque<(Instant, Point<f32>)>,
}

impl Throw {
    pub(super) fn reset(&mut self) {
        self.travel = Point::default();
        self.samples.clear();
    }

    /// The fingers moved the graph by `x` and `y` at `now`.
    pub(super) fn record(&mut self, x: f32, y: f32, now: Instant) {
        self.travel = point(self.travel.x + x, self.travel.y + y);
        self.samples.push_back((now, self.travel));
        while self.samples.len() > 2
            && self
                .samples
                .get(1)
                .is_some_and(|(at, _)| now.saturating_duration_since(*at) >= THROW_SPAN)
        {
            self.samples.pop_front();
        }
    }

    /// The glide of fingers that lift at `now`, if they were thrown.
    pub(super) fn release(&mut self, now: Instant) -> Option<Motion> {
        let first = self.samples.front().copied();
        let last = self.samples.back().copied();
        self.reset();
        let ((start, from), (end, to)) = first.zip(last)?;
        if now.saturating_duration_since(end) > THROW_RECENT {
            return None;
        }
        // Too short a span says nothing of the speed.
        let dt = end.saturating_duration_since(start).as_secs_f32().max(0.03);
        let velocity = point((to.x - from.x) / dt, (to.y - from.y) / dt);
        let speed = velocity.x.hypot(velocity.y);
        if speed < GLIDE_START {
            return None;
        }
        let scale = (GLIDE_MAX / speed).min(1.);
        Some(Motion::glide(point(velocity.x * scale, velocity.y * scale)))
    }
}

/// Fast at first, settling gently.
fn ease_out(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    1. - (1. - t).powi(3)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_flight_lands_on_its_camera() {
        let from = Camera::default();
        let to = Camera {
            pan: point(-300., 120.),
            zoom: 2.,
        };
        let mut camera = from;
        let mut motion = Motion::flight(from, to, false);
        let Motion::Flight { start, .. } = motion else {
            unreachable!()
        };
        assert!(motion.step(&mut camera, start + FLIGHT / 2));
        assert!(camera.zoom > 1. && camera.zoom < 2.);
        assert!(!motion.step(&mut camera, start + FLIGHT));
        assert!((camera.zoom - 2.).abs() < 1e-4);
        assert!((camera.pan.x + 300.).abs() < 1e-2 && (camera.pan.y - 120.).abs() < 1e-2);
    }

    #[test]
    fn a_quick_pan_is_thrown_and_a_slow_one_is_not() {
        let start = Instant::now();
        let mut throw = Throw::default();
        for step in 1..=10 {
            throw.record(10., 0., start + Duration::from_millis(step * 10));
        }
        let end = start + Duration::from_millis(110);
        let Some(Motion::Glide { velocity, .. }) = throw.release(end) else {
            panic!("a quick pan glides on");
        };
        assert!((velocity.x - 1000.).abs() < 1., "{velocity:?}");

        for step in 1..=10 {
            throw.record(1., 0., start + Duration::from_millis(step * 10));
        }
        assert!(throw.release(end).is_none());
        throw.record(50., 0., start);
        assert!(throw.release(start + Duration::from_millis(500)).is_none());
    }

    #[test]
    fn a_burst_of_steps_is_not_thrown_off_screen() {
        let start = Instant::now();
        let mut throw = Throw::default();
        throw.record(200., 0., start);
        throw.record(200., 0., start + Duration::from_micros(500));
        let Some(Motion::Glide { velocity, .. }) = throw.release(start) else {
            panic!("a pan glides on");
        };
        assert!(velocity.x <= GLIDE_MAX);
    }

    #[test]
    fn a_glide_slows_down_and_stops() {
        let mut camera = Camera::default();
        let mut motion = Motion::glide(point(1000., 0.));
        let Motion::Glide { last, .. } = motion else {
            unreachable!()
        };
        let mut now = last;
        let mut frames = 0;
        while motion.step(&mut camera, now) {
            now += Duration::from_millis(16);
            frames += 1;
            assert!(frames < 1000, "the glide never stops");
        }
        assert!(camera.pan.x > 100. && camera.pan.x < 400.);
        assert!(camera.pan.y.abs() < f32::EPSILON);
    }
}
