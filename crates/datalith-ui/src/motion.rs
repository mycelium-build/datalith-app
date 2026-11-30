//! The motion tokens of the touch apps: every animation picks its curve and
//! its duration here, so they all move alike.
//!
//! - What follows a finger (the drawer, search pulled down, a pager) settles
//!   with a critically damped [`Spring`] that starts at the speed the finger
//!   left it, in about [`SPRING_RESPONSE`].
//! - What appears eases out over [`APPEAR`]; what goes eases in over
//!   [`DISAPPEAR`]; a folder opens or closes over [`EXPAND`].
//! - With Reduce Motion each of them is a cross-fade instead: nothing slides
//!   or grows, it only fades, and a spring jumps to rest.
use std::time::Duration;

use gpui_kit::Animation;

/// How long something takes to appear.
pub const APPEAR: Duration = Duration::from_millis(180);
/// How long something takes to go.
pub const DISAPPEAR: Duration = Duration::from_millis(120);
/// How long a folder takes to open or close.
pub const EXPAND: Duration = Duration::from_millis(160);
/// How long a pressed row's highlight takes to fade once the finger lifts.
pub const PRESS_FADE: Duration = DISAPPEAR;
/// How long a new row flashes the selection tint.
pub const FLASH: Duration = Duration::from_millis(300);
/// The perceived duration of a [`Spring`] settling.
pub const SPRING_RESPONSE: Duration = Duration::from_millis(350);
/// Past this, a spring is at rest whatever is left.
const SPRING_LONGEST: Duration = Duration::from_millis(700);

/// Ease out, cubic: quick to answer, gentle to land.
#[must_use]
pub fn ease_out(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    1. - (1. - t).powi(3)
}

/// Ease in, cubic: slow to leave, quick to be gone.
#[must_use]
pub fn ease_in(t: f32) -> f32 {
    t.clamp(0., 1.).powi(3)
}

/// The animation of something appearing.
#[must_use]
pub fn appear() -> Animation {
    Animation::new(APPEAR).with_easing(ease_out)
}

/// The animation of something going away.
#[must_use]
pub fn disappear() -> Animation {
    Animation::new(DISAPPEAR).with_easing(ease_in)
}

/// The animation of a folder opening or closing.
#[must_use]
pub fn expand() -> Animation {
    Animation::new(EXPAND).with_easing(ease_out)
}

/// The progress of an animation of `duration` that began `elapsed` ago,
/// from 0 to 1. Reduce Motion skips straight to the end.
#[must_use]
pub fn progress(elapsed: Duration, duration: Duration, reduce: bool) -> f32 {
    if reduce || duration.is_zero() {
        return 1.;
    }
    (elapsed.as_secs_f32() / duration.as_secs_f32()).clamp(0., 1.)
}

/// A critically damped spring from `from` to `to`, launched at `velocity`.
///
/// The velocity is in units per second, positive toward larger values. It
/// never oscillates: a release toward the target arrives sooner, one away
/// from it travels on a little before it turns back, as a thrown sheet does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spring {
    from: f32,
    to: f32,
    velocity: f32,
}

impl Spring {
    /// The stiffness that settles in about [`SPRING_RESPONSE`].
    fn omega() -> f32 {
        std::f32::consts::TAU / SPRING_RESPONSE.as_secs_f32()
    }

    #[must_use]
    pub const fn new(from: f32, to: f32, velocity: f32) -> Self {
        Self { from, to, velocity }
    }

    /// Where it heads.
    #[must_use]
    pub const fn target(&self) -> f32 {
        self.to
    }

    /// Where it is `t` into its motion.
    #[must_use]
    pub fn position(&self, t: Duration) -> f32 {
        if t >= SPRING_LONGEST {
            return self.to;
        }
        let w = Self::omega();
        let t = t.as_secs_f32();
        let start = self.from - self.to;
        let lead = start.mul_add(w, self.velocity);
        lead.mul_add(t, start).mul_add((-w * t).exp(), self.to)
    }

    /// How fast it moves `t` into its motion, in units per second.
    #[must_use]
    pub fn velocity(&self, t: Duration) -> f32 {
        if t >= SPRING_LONGEST {
            return 0.;
        }
        let w = Self::omega();
        let t = t.as_secs_f32();
        let start = self.from - self.to;
        let lead = start.mul_add(w, self.velocity);
        (lead * w).mul_add(-t, self.velocity) * (-w * t).exp()
    }

    /// Whether it has come to rest `t` into its motion: within half a point
    /// of its target, barely moving.
    #[must_use]
    pub fn settled(&self, t: Duration) -> bool {
        t >= SPRING_LONGEST
            || ((self.position(t) - self.to).abs() < 0.5 && self.velocity(t).abs() < 8.)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_spring_settles_without_overshoot_from_rest() {
        let spring = Spring::new(0., 300., 0.);
        let mut last = 0.;
        for ms in (0..700).step_by(16) {
            let at = spring.position(Duration::from_millis(ms));
            assert!(at >= last - 0.001 && at <= 300.001, "{ms} ms: {at}");
            last = at;
        }
        assert!(spring.settled(Duration::from_millis(600)));
        assert!(!spring.settled(Duration::from_millis(100)));
        assert!((spring.position(Duration::from_millis(350)) - 300.).abs() < 6.);
    }

    #[test]
    fn a_spring_carries_the_release_velocity() {
        let thrown = Spring::new(100., 300., 2000.);
        let dropped = Spring::new(100., 300., 0.);
        let t = Duration::from_millis(50);
        assert!(thrown.position(t) > dropped.position(t));
        assert!((thrown.velocity(Duration::ZERO) - 2000.).abs() < 0.01);
        assert!((thrown.position(Duration::ZERO) - 100.).abs() < 0.01);
    }

    #[test]
    fn reduce_motion_ends_at_once() {
        assert!((progress(Duration::ZERO, EXPAND, true) - 1.).abs() < f32::EPSILON);
        assert!(progress(Duration::from_millis(80), EXPAND, false) < 0.6);
        assert!(ease_out(0.5) > 0.5 && ease_in(0.5) < 0.5);
    }
}
