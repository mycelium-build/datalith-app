//! Things that follow a finger along one axis and settle when it lifts: the
//! sidebar drawer, the search pulled down from the top, and a page swiped
//! back from the screen's edge.
use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// A release faster than this, in points per second, settles the way the
/// finger was going, however far it went.
const FLING: f32 = 350.;
/// How far back the release speed is measured.
const VELOCITY_WINDOW: Duration = Duration::from_millis(90);
/// The longest settle, for a whole extent; shorter distances take less.
const SETTLE: Duration = Duration::from_millis(260);

/// Whether a release at `position` (0 to `extent`) moving at `velocity`
/// (points per second, positive toward `extent`) settles open.
pub fn settles_open(position: f32, velocity: f32, extent: f32) -> bool {
    if velocity.abs() >= FLING {
        velocity > 0.
    } else {
        position >= extent * 0.5
    }
}

/// A position from 0 to an extent that the finger moves and that animates
/// to rest when the finger lifts.
#[derive(Default)]
pub struct Slide {
    position: f32,
    /// From, to, when the settle began, how long it lasts.
    settle: Option<(f32, f32, Instant, Duration)>,
    dragging: bool,
    samples: VecDeque<(Instant, f32)>,
}

impl Slide {
    /// Where it is now.
    pub fn position(&self) -> f32 {
        self.at(Instant::now())
    }

    fn at(&self, now: Instant) -> f32 {
        let Some((from, to, start, duration)) = self.settle else {
            return self.position;
        };
        let t = if duration.is_zero() {
            1.
        } else {
            (now.duration_since(start).as_secs_f32() / duration.as_secs_f32()).min(1.)
        };
        // Ease out: quick to answer, gentle to land.
        let eased = 1. - (1. - t).powi(3);
        (to - from).mul_add(eased, from)
    }

    /// Whether it moves without a finger, so frames must keep coming.
    pub fn animating(&self) -> bool {
        self.settle
            .is_some_and(|(_, _, start, duration)| start.elapsed() < duration)
    }

    /// Whether anything of it is on screen.
    pub fn shown(&self) -> bool {
        self.dragging || self.animating() || self.position() > 0.5
    }

    /// Whether it rests at `extent` or is heading there.
    pub fn open(&self) -> bool {
        match self.settle {
            Some((_, to, _, _)) if !self.dragging => to > 0.,
            _ => self.position > 0.5,
        }
    }

    /// A finger takes hold where it is, even midway through settling.
    pub fn grab(&mut self) {
        self.position = self.position();
        self.settle = None;
        self.dragging = true;
        self.samples.clear();
        self.samples.push_back((Instant::now(), 0.));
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
    pub fn release(&mut self, extent: f32, reduce_motion: bool) -> bool {
        let open = settles_open(self.position, self.velocity(), extent);
        self.settle_to(if open { extent } else { 0. }, extent, reduce_motion);
        open
    }

    /// Animates to `to` from wherever it is.
    pub fn settle_to(&mut self, to: f32, extent: f32, reduce_motion: bool) {
        let from = self.position();
        self.dragging = false;
        self.samples.clear();
        self.position = to;
        let share = if extent > 0. {
            ((to - from).abs() / extent).clamp(0., 1.)
        } else {
            1.
        };
        let duration = if reduce_motion {
            Duration::ZERO
        } else {
            SETTLE.mul_f32(share.sqrt())
        };
        self.settle = (!duration.is_zero()).then(|| (from, to, Instant::now(), duration));
    }

    /// Puts it at rest at `to` at once.
    pub fn reset(&mut self, to: f32) {
        self.position = to;
        self.settle = None;
        self.dragging = false;
        self.samples.clear();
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
}
