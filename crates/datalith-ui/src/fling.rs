//! The coast of a touch pan after the finger lifts.
//!
//! GPUI measures how fast a finger lifted from when its touch events reach
//! the app. On a phone they arrive in bursts, once a frame and late when a
//! frame runs long, so the same flick coasted far, little or not at all. The
//! native hosts report each touch with the time the screen sampled it
//! ([`touch`]); the [`arbiter`](crate::gesture::arbiter) then replaces GPUI's
//! coast with one launched at that velocity, slowing down as the platform's
//! own scroll views do: `UIScrollView`'s deceleration on iOS, the friction
//! spline of `OverScroller` on Android.
//!
//! Without host reports, as on a desktop, GPUI's own coast goes through.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::time::{Duration, Instant};

use gpui_kit::{
    App, Modifiers, Pixels, PlatformInput, Point, ScrollDelta, ScrollEvent, ScrollSource,
    TouchPhase, Window, point, px,
};

/// How far back the release velocity looks, in seconds: Android's
/// `VelocityTracker` horizon.
const HORIZON: f64 = 0.1;
/// A pause between samples longer than this, in seconds, means the finger
/// stopped: what came before was another motion (Android's
/// `ASSUME_POINTER_STOPPED_TIME`).
const STOPPED: f64 = 0.04;
const MAX_SAMPLES: usize = 20;
/// The slowest release that coasts and the fastest, in points (iOS) or
/// density-independent pixels (Android) per second: `ViewConfiguration`'s
/// minimum and maximum fling velocities.
const MIN_SPEED: f32 = 50.;
const MAX_SPEED: f32 = 8000.;
/// A coast slower than this, in pixels per second, is no longer seen moving.
const STOP_SPEED: f32 = 10.;

/// How a coast slows down.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Physics {
    /// `UIScrollView`: the velocity decays by this factor every millisecond.
    Decay(f32),
    /// Android's `OverScroller` with this friction, in density-independent
    /// pixels.
    Spline(f32),
}

impl Physics {
    const fn platform() -> Self {
        if cfg!(target_os = "android") {
            // `ViewConfiguration.getScrollFriction()`.
            Self::Spline(0.015)
        } else {
            // `UIScrollView.DecelerationRate.normal`.
            Self::Decay(0.998)
        }
    }

    /// How long a coast launched at `speed` pixels per second lasts.
    fn duration(self, speed: f32) -> Duration {
        match self {
            Self::Decay(rate) => {
                if speed <= STOP_SPEED {
                    return Duration::ZERO;
                }
                Duration::from_secs_f32((STOP_SPEED / speed).log(rate) / 1000.)
            }
            Self::Spline(friction) => Duration::from_secs_f64(
                (spline::deceleration(speed, friction) / (spline::RATE - 1.)).exp(),
            ),
        }
    }

    /// How far a coast launched at `speed` pixels per second has gone after
    /// `elapsed`.
    fn distance(self, speed: f32, elapsed: Duration) -> f32 {
        let duration = self.duration(speed);
        if duration.is_zero() {
            return 0.;
        }
        let elapsed = elapsed.min(duration);
        match self {
            Self::Decay(rate) => {
                let milliseconds = elapsed.as_secs_f32() * 1000.;
                speed / 1000. * (rate.powf(milliseconds) - 1.) / rate.ln()
            }
            Self::Spline(friction) => {
                let total = f64::from(friction)
                    * spline::COEFFICIENT
                    * (spline::RATE / (spline::RATE - 1.) * spline::deceleration(speed, friction))
                        .exp();
                let share = elapsed.as_secs_f64() / duration.as_secs_f64();
                narrow(total) * spline::progress(share)
            }
        }
    }
}

/// `SplineOverScroller` from AOSP (Apache-2.0), in density-independent
/// pixels: 160 of them per inch.
mod spline {
    const INFLEXION: f64 = 0.35;
    const START_TENSION: f64 = 0.5;
    const P1: f64 = START_TENSION * INFLEXION;
    /// `1 − END_TENSION · (1 − INFLEXION)`, with an end tension of 1.
    const P2: f64 = INFLEXION;
    /// `DECELERATION_RATE`: `ln(0.78) / ln(0.9)`.
    pub const RATE: f64 = 2.358_201_815_425_945;
    /// `mPhysicalCoeff`: gravity in pixels at 160 per inch, times 0.84.
    pub const COEFFICIENT: f64 = 9.806_65 * 39.37 * 160. * 0.84;

    /// `getSplineDeceleration`.
    pub fn deceleration(speed: f32, friction: f32) -> f64 {
        (INFLEXION * f64::from(speed) / (f64::from(friction) * COEFFICIENT)).ln()
    }

    /// The share of its distance a coast has gone at `time`, a share of its
    /// duration: the Bézier curve AOSP samples into `SPLINE_POSITION`,
    /// solved for that time.
    pub fn progress(time: f64) -> f32 {
        if time >= 1. {
            return 1.;
        }
        let (mut low, mut high) = (0., 1.);
        let mut x = 0.5;
        for _ in 0..32 {
            x = f64::midpoint(low, high);
            let at = (x * x).mul_add(x, 3. * x * (1. - x) * (1. - x).mul_add(P1, x * P2));
            if at > time {
                high = x;
            } else {
                low = x;
            }
        }
        super::narrow((x * x).mul_add(x, 3. * x * (1. - x) * (1. - x).mul_add(START_TENSION, x)))
    }
}

/// The finger being followed, by the time the screen sampled it.
#[derive(Default)]
struct Tracker {
    finger: Option<u64>,
    /// Seconds on the host's clock and logical pixels.
    samples: VecDeque<(f64, Point<f32>)>,
    /// The velocity the finger lifted at, in logical pixels per second, until
    /// a coast takes it.
    released: Option<Point<f32>>,
    /// The finger landed on a coast: it stops it and is not a tap.
    caught: bool,
    /// When the followed finger went down and when it was last sampled, in
    /// seconds on the host's clock, kept after it lifts.
    held: Option<(f64, f64)>,
}

impl Tracker {
    fn touch(&mut self, finger: u64, phase: TouchPhase, position: Point<f32>, seconds: f64) {
        match phase {
            TouchPhase::Started => {
                if self.finger.is_some() {
                    return;
                }
                self.finger = Some(finger);
                self.samples.clear();
                self.samples.push_back((seconds, position));
                self.released = None;
                self.held = Some((seconds, seconds));
            }
            _ if self.finger != Some(finger) => {}
            TouchPhase::Moved => {
                self.hold_until(seconds);
                self.samples.push_back((seconds, position));
                if self.samples.len() > MAX_SAMPLES {
                    self.samples.pop_front();
                }
            }
            TouchPhase::Ended => {
                // The lift repeats the last position later: it only says
                // whether the finger had stopped.
                let moving = self
                    .samples
                    .back()
                    .is_some_and(|(last, _)| seconds - last <= STOPPED);
                self.hold_until(seconds);
                self.released = Some(if moving {
                    velocity(&self.samples)
                } else {
                    Point::default()
                });
                self.finger = None;
            }
            TouchPhase::Cancelled => {
                self.released = None;
                self.finger = None;
                self.held = None;
            }
        }
    }

    /// The followed finger was sampled at `seconds`.
    const fn hold_until(&mut self, seconds: f64) {
        if let Some((down, last)) = &mut self.held
            && seconds >= *down
        {
            *last = seconds;
        }
    }
}

/// The velocity at the newest sample, in pixels per second: the slope of a
/// parabola fitted by least squares over the last [`HORIZON`], as Android's
/// `lsq2` strategy and Flutter do. Two samples give their difference.
fn velocity(samples: &VecDeque<(f64, Point<f32>)>) -> Point<f32> {
    let Some(&(newest, _)) = samples.back() else {
        return Point::default();
    };
    let mut previous = newest;
    let recent: Vec<(f64, f64, f64)> = samples
        .iter()
        .rev()
        .take_while(|(time, _)| {
            let keep = newest - time <= HORIZON && previous - time <= STOPPED;
            previous = *time;
            keep
        })
        .map(|(time, at)| (time - newest, f64::from(at.x), f64::from(at.y)))
        .collect();
    let slope = |value: fn(&(f64, f64, f64)) -> f64| -> f32 {
        let fitted = if recent.len() >= 3 {
            parabola_slope(&recent, value)
        } else {
            None
        };
        let slope = fitted.unwrap_or_else(|| match (recent.first(), recent.last()) {
            (Some(new), Some(old)) if new.0 - old.0 > f64::EPSILON => {
                (value(new) - value(old)) / (new.0 - old.0)
            }
            _ => 0.,
        });
        narrow(slope)
    };
    point(slope(|s| s.1), slope(|s| s.2))
}

/// `value` in single precision, for pixels.
#[allow(clippy::as_conversions, clippy::cast_possible_truncation)]
const fn narrow(value: f64) -> f32 {
    value as f32
}

/// The slope at time zero of `value = a + b·t + c·t²` fitted to the
/// samples, or `None` when they are too few in time to fit.
fn parabola_slope(samples: &[(f64, f64, f64)], value: fn(&(f64, f64, f64)) -> f64) -> Option<f64> {
    let (mut n, mut t1, mut t2, mut t3, mut t4) = (0., 0., 0., 0., 0.);
    let (mut v, mut vt, mut vt2) = (0., 0., 0.);
    for sample in samples {
        let (t, y) = (sample.0, value(sample));
        n += 1.;
        t1 += t;
        t2 = t.mul_add(t, t2);
        t3 = (t * t).mul_add(t, t3);
        t4 = (t * t * t).mul_add(t, t4);
        v += y;
        vt = y.mul_add(t, vt);
        vt2 = (y * t).mul_add(t, vt2);
    }
    // Cramer's rule on the normal equations, for the linear coefficient.
    let determinant = det([[n, t1, t2], [t1, t2, t3], [t2, t3, t4]]);
    if determinant.abs() < 1e-12 {
        return None;
    }
    Some(det([[n, v, t2], [t1, vt, t3], [t2, vt2, t4]]) / determinant)
}

fn det([[a1, a2, a3], [b1, b2, b3], [c1, c2, c3]]: [[f64; 3]; 3]) -> f64 {
    a3.mul_add(
        b1.mul_add(c2, -b2 * c1),
        a1.mul_add(b2.mul_add(c3, -b3 * c2), -a2 * b1.mul_add(c3, -b3 * c1)),
    )
}

/// A coast in progress.
struct Coast {
    /// Where its pan started: the coast scrolls what is under it.
    position: Point<Pixels>,
    /// The unit vector it moves along.
    direction: Point<f32>,
    speed: f32,
    started: Instant,
    gone: f32,
    /// A finger landed on it: it ends on the next frame.
    stopped: bool,
}

thread_local! {
    static TRACKER: RefCell<Tracker> = RefCell::default();
    static COAST: RefCell<Option<Coast>> = const { RefCell::new(None) };
    /// GPUI's own coast for the pan just released is being dropped.
    static REPLACING: Cell<bool> = const { Cell::new(false) };
    /// A step of the coast is being dispatched.
    static OURS: Cell<bool> = const { Cell::new(false) };
    /// The unit vector of the axis the latest pan moved along.
    static AXIS: Cell<Point<f32>> = const { Cell::new(point(0., 1.)) };
}

/// Reports a sample of a touch to time flings with.
///
/// `seconds` is when the screen took it, on the host's monotonic clock, and
/// `position` is in the window's logical pixels. Hosts call it on the main
/// thread for each sample, before the touch reaches GPUI.
pub fn touch(finger: u64, phase: TouchPhase, position: Point<f32>, seconds: f64) {
    if phase == TouchPhase::Started {
        let coasting = COAST.with_borrow_mut(|coast| {
            coast.as_mut().is_some_and(|coast| {
                coast.stopped = true;
                true
            })
        });
        TRACKER.with_borrow_mut(|tracker| {
            if tracker.finger.is_none() {
                tracker.caught = coasting;
            }
        });
    }
    TRACKER.with_borrow_mut(|tracker| tracker.touch(finger, phase, position, seconds));
}

/// Velocity in logical pixels per second at the last lift, using the device's
/// sample clock even when several events were dispatched in one frame.
#[must_use]
pub fn release_velocity() -> Option<Point<f32>> {
    TRACKER.with_borrow(|tracker| tracker.released)
}

/// How long the latest touch held its first finger down.
///
/// It is measured by the times the screen sampled it: until it lifted, or
/// until its latest sample while it is still down. A busy main thread delays
/// GPUI's own timing, never these. `None` before any touch the host
/// reported, as on the desktop.
#[must_use]
pub fn held() -> Option<std::time::Duration> {
    TRACKER.with_borrow(|tracker| {
        let (down, last) = tracker.held?;
        std::time::Duration::try_from_secs_f64(last - down).ok()
    })
}

/// Whether a step is one of the coast this module dispatches: it goes
/// through to the views as it is.
pub(crate) fn dispatching() -> bool {
    OURS.get()
}

/// Whether the touch that just lifted landed on a coast: it stopped the
/// content and is no tap.
pub(crate) fn caught() -> bool {
    TRACKER.with_borrow(|tracker| tracker.caught)
}

/// A tap that landed on a coast was let go of.
pub(crate) fn forget_catch() {
    TRACKER.with_borrow_mut(|tracker| tracker.caught = false);
}

/// Follows a step of a pan that views scroll with, returning whether to drop
/// it. The release launches a coast at the velocity the host measured, along
/// the pan's axis; GPUI's own coast is then dropped as this one replaces it.
pub(crate) fn follow(event: &ScrollEvent, window: &Window) -> bool {
    if event.touch_phase == TouchPhase::Started {
        REPLACING.set(false);
        // The finger moves: it is a pan, not a tap.
        forget_catch();
    }
    if REPLACING.get() {
        if matches!(event.touch_phase, TouchPhase::Ended | TouchPhase::Cancelled) {
            REPLACING.set(false);
        }
        return true;
    }
    if let ScrollDelta::Pixels(delta) = event.delta
        && delta != Point::default()
    {
        // GPUI locks a pan to one axis.
        AXIS.set(if delta.x.abs() > delta.y.abs() {
            point(1., 0.)
        } else {
            point(0., 1.)
        });
    }
    if event.touch_phase == TouchPhase::Ended
        && let Some(velocity) = TRACKER.with_borrow_mut(|tracker| tracker.released.take())
    {
        REPLACING.set(true);
        launch(event.position, velocity, AXIS.get(), window);
    }
    false
}

/// Starts a coast at `position` with the finger's `velocity`, kept to the
/// pan's axis.
fn launch(position: Point<Pixels>, velocity: Point<f32>, along: Point<f32>, window: &Window) {
    let speed = velocity.x.mul_add(along.x, velocity.y * along.y);
    if speed.abs() < MIN_SPEED {
        return;
    }
    let direction = point(along.x * speed.signum(), along.y * speed.signum());
    COAST.with_borrow_mut(|coast| {
        *coast = Some(Coast {
            position,
            direction,
            speed: speed.abs().min(MAX_SPEED),
            started: Instant::now(),
            gone: 0.,
            stopped: false,
        });
    });
    window.on_next_frame(tick);
}

/// Moves the coast to where it is on this frame and asks for the next one.
fn tick(window: &mut Window, cx: &mut App) {
    let physics = Physics::platform();
    let Some((position, delta, phase)) = COAST.with_borrow_mut(|slot| {
        let coast = slot.as_mut()?;
        let elapsed = coast.started.elapsed();
        let done = coast.stopped || elapsed >= physics.duration(coast.speed);
        let gone = if coast.stopped {
            coast.gone
        } else {
            physics.distance(coast.speed, elapsed)
        };
        let step = gone - coast.gone;
        coast.gone = gone;
        let delta = point(px(coast.direction.x * step), px(coast.direction.y * step));
        let position = coast.position;
        if done {
            *slot = None;
        }
        Some((
            position,
            delta,
            if done {
                TouchPhase::Ended
            } else {
                TouchPhase::Moved
            },
        ))
    }) else {
        return;
    };
    OURS.set(true);
    window.dispatch_event(
        PlatformInput::Scroll(ScrollEvent {
            position,
            delta: ScrollDelta::Pixels(delta),
            modifiers: Modifiers::default(),
            touch_phase: phase,
            source: ScrollSource::Touch,
        }),
        cx,
    );
    OURS.set(false);
    if phase == TouchPhase::Moved {
        window.on_next_frame(tick);
    }
}

#[cfg(test)]
mod tests {
    use super::{Physics, Tracker, spline};
    use gpui_kit::{TouchPhase, point};
    use std::time::Duration;

    /// A finger moving down at `speed` points per second, sampled every
    /// 8 ms, that lifts `pause` seconds after its last sample.
    fn flick(speed: f32, pause: f64) -> Tracker {
        let mut tracker = Tracker::default();
        let mut time = 0.;
        let mut y = 0.;
        tracker.touch(1, TouchPhase::Started, point(0., y), time);
        for _ in 0..12 {
            time += 0.008;
            y = speed.mul_add(0.008, y);
            tracker.touch(1, TouchPhase::Moved, point(0., y), time);
        }
        tracker.touch(1, TouchPhase::Ended, point(0., y), time + pause);
        tracker
    }

    #[test]
    fn a_flick_lifts_at_the_speed_of_its_samples() {
        let released = flick(2000., 0.004).released.unwrap_or_default();
        assert!((released.y - 2000.).abs() < 1., "{released:?}");
        assert!(released.x.abs() < f32::EPSILON);
    }

    #[test]
    fn a_finger_that_stopped_before_lifting_does_not_coast() {
        let released = flick(2000., 0.1).released.unwrap_or_default();
        assert!(released.y.abs() < f32::EPSILON, "{released:?}");
    }

    #[test]
    fn a_second_finger_does_not_disturb_the_first() {
        let mut tracker = Tracker::default();
        tracker.touch(1, TouchPhase::Started, point(0., 0.), 0.);
        tracker.touch(2, TouchPhase::Started, point(50., 50.), 0.004);
        tracker.touch(1, TouchPhase::Moved, point(0., 16.), 0.008);
        tracker.touch(2, TouchPhase::Ended, point(50., 50.), 0.01);
        tracker.touch(1, TouchPhase::Ended, point(0., 16.), 0.012);
        let released = tracker.released.unwrap_or_default();
        assert!((released.y - 2000.).abs() < 1., "{released:?}");
    }

    #[test]
    fn a_touch_is_held_from_its_first_finger_down_to_its_lift() {
        let mut tracker = Tracker::default();
        tracker.touch(1, TouchPhase::Started, point(0., 0.), 10.);
        tracker.touch(2, TouchPhase::Started, point(50., 50.), 10.1);
        tracker.touch(1, TouchPhase::Moved, point(0., 1.), 10.3);
        // Another finger's samples are not the first's.
        tracker.touch(2, TouchPhase::Moved, point(50., 60.), 10.9);
        assert_eq!(tracker.held, Some((10., 10.3)));
        tracker.touch(1, TouchPhase::Ended, point(0., 1.), 10.6);
        assert_eq!(tracker.held, Some((10., 10.6)));
        // The next touch starts over; a cancelled one holds nothing.
        tracker.touch(3, TouchPhase::Started, point(0., 0.), 12.);
        assert_eq!(tracker.held, Some((12., 12.)));
        tracker.touch(3, TouchPhase::Cancelled, point(0., 0.), 0.);
        assert_eq!(tracker.held, None);
    }

    #[test]
    fn ios_decelerates_like_uiscrollview() {
        let physics = Physics::Decay(0.998);
        // v₀ / ln(1/0.998) ≈ 0.4995 v₀ pixels in all.
        let total = physics.distance(2000., Duration::from_secs(10));
        let expected = 2000. * 0.4995 * (1. - 10. / 2000.);
        assert!((total - expected).abs() < 2., "{total}");
        let half_second = physics.distance(2000., Duration::from_millis(500));
        assert!(
            half_second > total * 0.6 && half_second < total,
            "{half_second}"
        );
    }

    #[test]
    fn android_follows_overscroller() {
        let physics = Physics::Spline(0.015);
        // OverScroller.fling(0, 0, 0, 4000, …) on a 160 dpi screen: a
        // distance and a duration from `getSplineFlingDistance` and
        // `getSplineFlingDuration`.
        let duration = physics.duration(4000.);
        let distance = physics.distance(4000., duration);
        let expected = 0.015
            * spline::COEFFICIENT
            * (spline::RATE / (spline::RATE - 1.) * spline::deceleration(4000., 0.015)).exp();
        assert!(
            (f64::from(distance) - expected).abs() < 0.5,
            "{distance} {expected}"
        );
        // `getSplineFlingDuration`: 1000 · e^(l / (DECELERATION_RATE − 1)) ms.
        assert!(duration > Duration::from_millis(1500) && duration < Duration::from_millis(1600));
        assert!((spline::RATE - 0.78f64.log(0.9)).abs() < 1e-12);
        assert!(spline::progress(0.).abs() < 1e-3);
        assert!(spline::progress(0.5) > 0.7, "a fast start");
    }
}
