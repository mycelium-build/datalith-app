//! Things that follow a finger along one axis and settle when it lifts: the
//! sidebar drawer, the search pulled down from the top, and a page swiped
//! back from the screen's edge.
//!
//! They settle on the shared spring (`datalith_ui::motion::Spring`), which
//! starts at the speed the finger left them: a flick carries on, however
//! short. A finger takes hold of one anywhere along its way.
use std::collections::VecDeque;
use std::time::{Duration, Instant};

use datalith_ui::motion::Spring;

/// A release faster than this, in points per second, settles the way the
/// finger was going, however far it went.
const FLING: f32 = 350.;
/// How far back the release speed is measured.
const VELOCITY_WINDOW: Duration = Duration::from_millis(90);
/// The fastest launch a release gives the spring: a flick moves on without
/// the drawer flying past its rest in a blur.
const MAX_LAUNCH: f32 = 4000.;

/// Whether a release at `position` (0 to `extent`) moving at `velocity`
/// (points per second, positive toward `extent`) settles open.
pub fn settles_open(position: f32, velocity: f32, extent: f32) -> bool {
    if velocity.abs() >= FLING {
        velocity > 0.
    } else {
        position >= extent * 0.5
    }
}

/// How close to its rest, in points, and how slow, in points per second, a
/// settling slide may be to stop there: see [`rested`].
const REST: f32 = 1.;
const REST_SPEED: f32 = 40.;

/// Whether a slide settling on `spring` has come to rest `t` into it.
///
/// The last point of a spring's approach takes long and moves less than a
/// pixel a frame: the drawer would crawl the rest of the way, then finish on
/// a frame after a pause. Within a point and slow, it is at rest, and the
/// frame that stops the motion shows it where it rests.
fn rested(spring: &Spring, t: Duration) -> bool {
    spring.settled(t)
        || ((spring.position(t) - spring.target()).abs() < REST
            && spring.velocity(t).abs() < REST_SPEED)
}

/// A position from 0 to an extent that the finger moves and that springs to
/// rest when the finger lifts.
#[derive(Default)]
pub struct Slide {
    position: f32,
    /// The spring it settles on, since when, and the extent that bounds it.
    settle: Option<(Spring, Instant, f32)>,
    dragging: bool,
    samples: VecDeque<(Instant, f32)>,
}

impl Slide {
    /// Where it is now.
    pub fn position(&self) -> f32 {
        self.at(Instant::now())
    }

    fn at(&self, now: Instant) -> f32 {
        let Some((spring, start, extent)) = self.settle else {
            return self.position;
        };
        let t = now.saturating_duration_since(start);
        if rested(&spring, t) {
            return spring.target().clamp(0., extent.max(0.));
        }
        spring.position(t).clamp(0., extent.max(0.))
    }

    /// How fast it moves without a finger, in points per second.
    fn settle_velocity(&self, now: Instant) -> f32 {
        self.settle.map_or(0., |(spring, start, _)| {
            spring.velocity(now.saturating_duration_since(start))
        })
    }

    /// Whether it moves without a finger, so frames must keep coming.
    pub fn animating(&self) -> bool {
        self.settle
            .is_some_and(|(spring, start, _)| !rested(&spring, start.elapsed()))
    }

    /// Whether anything of it is on screen.
    pub fn shown(&self) -> bool {
        self.dragging || self.animating() || self.position() > 0.5
    }

    /// Whether it rests at `extent` or is heading there.
    pub fn open(&self) -> bool {
        match self.settle {
            Some((spring, _, _)) if !self.dragging => spring.target() > 0.,
            _ => self.position > 0.5,
        }
    }

    /// A finger takes hold where it is, even midway through settling.
    pub fn grab(&mut self) {
        let now = Instant::now();
        self.position = self.at(now);
        self.settle = None;
        self.dragging = true;
        self.samples.clear();
        self.samples.push_back((now, 0.));
    }

    /// The finger moved by `delta` (positive toward `extent`).
    pub fn drag(&mut self, delta: f32, extent: f32) {
        self.position = (self.position + delta).clamp(0., extent.max(0.));
        self.sample(delta);
    }

    /// The finger is at `position`, as an edge swipe reports it.
    pub fn drag_to(&mut self, position: f32, extent: f32) {
        let position = position.clamp(0., extent.max(0.));
        let delta = position - self.position;
        self.position = position;
        self.sample(delta);
    }

    fn sample(&mut self, delta: f32) {
        let now = Instant::now();
        self.samples.push_back((now, delta));
        while self
            .samples
            .front()
            .is_some_and(|(at, _)| now.duration_since(*at) > VELOCITY_WINDOW)
        {
            self.samples.pop_front();
        }
    }

    /// Points per second over the last moments of the drag.
    pub fn velocity(&self) -> f32 {
        let (Some((first, _)), Some((last, _))) = (self.samples.front(), self.samples.back())
        else {
            return 0.;
        };
        let span = last.duration_since(*first).as_secs_f32();
        if span < 0.008 || Instant::now().duration_since(*last) > Duration::from_millis(60) {
            return 0.;
        }
        let distance: f32 = self.samples.iter().skip(1).map(|(_, d)| d).sum();
        distance / span
    }

    /// The finger lifted: settles open or closed by speed and position.
    /// Returns whether it settles open.
    pub fn release(&mut self, extent: f32, sampled: Option<f32>, reduce_motion: bool) -> bool {
        let velocity = sampled.unwrap_or_else(|| self.velocity());
        let open = settles_open(self.position, velocity, extent);
        self.spring_to(
            if open { extent } else { 0. },
            velocity,
            extent,
            reduce_motion,
        );
        open
    }

    /// Springs to `to` from wherever it is, keeping the speed it has: a
    /// drawer closed by a tap while it still opens turns back smoothly.
    pub fn settle_to(&mut self, to: f32, extent: f32, reduce_motion: bool) {
        let velocity = if self.dragging {
            self.velocity()
        } else {
            self.settle_velocity(Instant::now())
        };
        self.spring_to(to, velocity, extent, reduce_motion);
    }

    fn spring_to(&mut self, to: f32, velocity: f32, extent: f32, reduce_motion: bool) {
        let from = self.position();
        self.dragging = false;
        self.samples.clear();
        self.position = to;
        self.settle = (!reduce_motion && (to - from).abs() > 0.5).then(|| {
            let launch = velocity.clamp(-MAX_LAUNCH, MAX_LAUNCH);
            (Spring::new(from, to, launch), Instant::now(), extent)
        });
    }

    /// Puts it at rest at `to` at once.
    pub fn reset(&mut self, to: f32) {
        self.position = to;
        self.settle = None;
        self.dragging = false;
        self.samples.clear();
    }

    /// Keep a drawer at its chosen edge through a resize. A finger still
    /// holding it keeps the same fraction open in the new geometry.
    pub fn resize(&mut self, old_extent: f32, new_extent: f32) {
        if self.dragging && old_extent > 0. {
            self.position = (self.position / old_extent).clamp(0., 1.) * new_extent;
        } else {
            self.reset(if self.open() { new_extent } else { 0. });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Slide, settles_open};

    #[test]
    fn a_release_settles_by_speed_then_by_position() {
        assert!(settles_open(40., 900., 300.), "a quick flick opens");
        assert!(
            !settles_open(260., -900., 300.),
            "a quick flick back closes"
        );
        assert!(settles_open(200., 0., 300.), "past halfway, slowly");
        assert!(!settles_open(100., 100., 300.), "short of halfway, slowly");
    }

    #[test]
    fn rotation_keeps_the_drawer_at_its_edge_or_under_the_finger() {
        for reduce_motion in [false, true] {
            let mut drawer = Slide::default();
            drawer.settle_to(360., 360., reduce_motion);
            drawer.resize(360., 324.);
            assert!((drawer.position() - 324.).abs() < f32::EPSILON);
            drawer.grab();
            drawer.drag(-162., 324.);
            drawer.resize(324., 360.);
            assert!((drawer.position() - 180.).abs() < f32::EPSILON);
            drawer.settle_to(0., 360., reduce_motion);
            drawer.resize(360., 324.);
            assert!(!drawer.shown());
        }
    }

    #[test]
    fn touch_timestamps_decide_a_short_flick_even_when_dispatch_is_delayed() {
        let mut slide = Slide::default();
        for (speed, open) in [(850., true), (0., false)] {
            slide.reset(0.);
            slide.grab();
            slide.drag(35., 320.);
            assert_eq!(slide.release(320., Some(speed), true), open);
        }
    }

    #[test]
    fn a_drag_stays_within_its_extent_and_a_grab_keeps_the_position() {
        let mut slide = Slide::default();
        assert!(!slide.shown() && !slide.open());
        slide.grab();
        slide.drag(500., 300.);
        assert!((slide.position() - 300.).abs() < f32::EPSILON);
        slide.drag(-400., 300.);
        assert!(slide.position().abs() < f32::EPSILON);
        slide.drag_to(220., 300.);
        assert!(slide.open() && slide.shown());
        slide.settle_to(0., 300., true);
        assert!(!slide.open() && !slide.shown());
        slide.settle_to(300., 300., false);
        assert!(slide.open() && slide.animating());
        slide.grab();
        assert!(slide.shown() && !slide.animating());
    }

    #[test]
    fn a_release_launches_the_spring_at_the_finger_speed_and_stays_grabbable() -> anyhow::Result<()>
    {
        let mut thrown = Slide::default();
        thrown.spring_to(300., 3000., 300., false);
        let mut dropped = Slide::default();
        dropped.spring_to(300., 0., 300., false);
        let (Some((_, a, _)), Some((_, b, _))) = (thrown.settle, dropped.settle) else {
            anyhow::bail!("both settle");
        };
        let step = std::time::Duration::from_millis(40);
        let (Some(a), Some(b)) = (a.checked_add(step), b.checked_add(step)) else {
            anyhow::bail!("time");
        };
        anyhow::ensure!(thrown.at(a) > dropped.at(b));
        // Never past its extent, however hard it is thrown.
        anyhow::ensure!(thrown.at(a) <= 300.);
        // A finger takes it mid-flight, where it is.
        thrown.grab();
        anyhow::ensure!(!thrown.animating() && thrown.shown());
        // The first moment it no longer moves, it is where it rests: no
        // fraction of a point is left for a later frame to finish.
        let mut closing = Slide::default();
        closing.reset(300.);
        closing.spring_to(0., -3000., 300., false);
        let (Some((spring, start, _)), mut t) = (closing.settle, std::time::Duration::ZERO) else {
            anyhow::bail!("settles");
        };
        while !super::rested(&spring, t) {
            t += std::time::Duration::from_millis(1);
        }
        let at = start
            .checked_add(t)
            .ok_or_else(|| anyhow::anyhow!("time"))?;
        anyhow::ensure!(closing.at(at) == 0., "{}", closing.at(at));
        anyhow::ensure!(t < std::time::Duration::from_millis(700), "{t:?}");
        // Reduce Motion: at rest at once.
        let mut still = Slide::default();
        still.spring_to(300., 3000., 300., true);
        anyhow::ensure!(!still.animating() && still.open());
        Ok(())
    }
}
