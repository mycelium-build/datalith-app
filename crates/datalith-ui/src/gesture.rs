//! Which one-finger pan belongs to whom, on touch screens.
//!
//! GPUI turns a moving finger into [`ScrollEvent`]s locked to one axis: after
//! the touch slop the dominant axis holds for the whole pan, so a pan is
//! either horizontal or vertical, never both. The mobile shell owns two pans
//! on content, and views keep every other one:
//!
//! - a pan to the **right** opens the sidebar;
//! - a pan **down** that starts while the content is at its top reveals search.
//!
//! The shell decides when a pan starts, before any view sees it, and keeps
//! the decision until the finger lifts. A view tells it what it needs by
//! laying a region over the part of the screen it scrolls:
//!
//! ```ignore
//! // A table that scrolls sideways: a pan right scrolls it back until it is
//! // at its left edge, then opens the sidebar, as nested scrolls do on iOS.
//! div()
//!     .relative()
//!     .child(div().id("rows").overflow_x_scroll().track_scroll(&handle).child(rows))
//!     .child(gesture::scroll_region(&handle, Axis::Horizontal))
//!
//! // The page of a note: a pull down at its top reveals search.
//! div()
//!     .relative()
//!     .size_full()
//!     .child(div().id("page").overflow_y_scroll().track_scroll(&scroll).child(page))
//!     .child(gesture::scroll_region(&scroll, Axis::Vertical))
//!
//! // Anything else, from what the view knows: a board whose columns page
//! // sideways keeps a pan right until its first column.
//! .child(gesture::region(move |direction| match direction {
//!     Direction::Right if shown > 0 => Claim::Mine,
//!     Direction::Left | Direction::Right => Claim::Free,
//!     _ => Claim::Pass,
//! }))
//! ```
//!
//! Put a region in a `relative()` parent that holds the scrolling element,
//! not inside it, so it stays over the visible part. Rules:
//!
//! - Without a region, a pan right opens the sidebar and a pan down never
//!   reveals search: search needs a region saying the content is at its top
//!   ([`Claim::Free`] for [`Direction::Down`]). A view that does not scroll
//!   vertically answers `Free` for `Down` everywhere search may start.
//! - Never stop the propagation of a horizontal pan right, or of a pan down
//!   at the top, to keep it: answer [`Claim::Mine`] instead. The shell sees
//!   pans first, so stopping propagation in a view cannot take them back.
//! - Drags that start with a long press (`LongPressEvent`) or that claim the
//!   touch before it moves (`TouchDragEvent`) are not pans: they never reach
//!   the shell and need no region.
//! - A pan to the left on a row is free for row actions while the sidebar
//!   is closed; when it is open, the sidebar covers the content.
//! - A layer over other views starts with an [`occluder`], so the regions
//!   it hides do not answer for pans that start over it.

use std::cell::Cell;

use gpui_kit::{
    App, Axis, DispatchPhase, IntoElement, MouseDownEvent, MouseUpEvent, Pixels, Point,
    ScrollDelta, ScrollEvent, ScrollHandle, ScrollSource, Styled as _, TouchPhase, Window, canvas,
};

/// The way a finger moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Left,
    Right,
    Up,
    Down,
}

impl Direction {
    /// The way the finger moves in a step of a touch pan, or `None` for a
    /// trackpad, a wheel or a step that does not move. GPUI locks a touch pan
    /// to one axis, so the step moves along one only.
    #[must_use]
    pub fn of(event: &ScrollEvent) -> Option<Self> {
        if event.source != ScrollSource::Touch {
            return None;
        }
        let ScrollDelta::Pixels(delta) = event.delta else {
            return None;
        };
        let (x, y) = (f32::from(delta.x), f32::from(delta.y));
        if x == 0. && y == 0. {
            None
        } else if x.abs() > y.abs() {
            Some(if x > 0. { Self::Right } else { Self::Left })
        } else {
            Some(if y > 0. { Self::Down } else { Self::Up })
        }
    }

    #[must_use]
    pub const fn axis(self) -> Axis {
        match self {
            Self::Left | Self::Right => Axis::Horizontal,
            Self::Up | Self::Down => Axis::Vertical,
        }
    }
}

/// What a region says about a pan that starts over it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Claim {
    /// The region uses the pan: the shell leaves it alone.
    Mine,
    /// The region is at its boundary that way, or has no use for the pan:
    /// the shell may take it. For a pan down this is what allows search.
    Free,
    /// The region has no say on this axis.
    Pass,
}

impl Claim {
    /// The claim of something that scrolls along `axis` and is `scrolled`
    /// away from its start (its top or its left edge): it keeps a pan back
    /// toward its start until it gets there, and every pan the other way.
    #[must_use]
    pub const fn scrolling(axis: Axis, scrolled: bool, direction: Direction) -> Self {
        match (axis, direction) {
            (Axis::Horizontal, Direction::Right) | (Axis::Vertical, Direction::Down) => {
                if scrolled { Self::Mine } else { Self::Free }
            }
            (Axis::Horizontal, Direction::Left) | (Axis::Vertical, Direction::Up) => Self::Mine,
            _ => Self::Pass,
        }
    }
}

/// The answers of the regions under the step being dispatched: the step's
/// address, whether one keeps it, and whether one leaves it free. Everything
/// runs on the main thread, one step at a time.
#[derive(Clone, Copy, Default)]
struct Answers {
    step: usize,
    mine: bool,
    free: bool,
}

thread_local! {
    static ANSWERS: Cell<Answers> = Cell::default();
    static STREAM: Cell<(Stream, Point<Pixels>)> = Cell::new((Stream::Idle, Point::default()));
}

fn step_id(event: &ScrollEvent) -> usize {
    std::ptr::from_ref(event).addr()
}

/// Covers its `relative()` parent and answers for the pans that start over
/// it. See the module docs.
pub fn region(answer: impl Fn(Direction) -> Claim + 'static) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, (), window, _| {
            let bounds = bounds.intersect(&window.content_mask().bounds);
            window.on_mouse_event(move |event: &ScrollEvent, phase, _, _| {
                if phase != DispatchPhase::Capture || !bounds.contains(&event.position) {
                    return;
                }
                let Some(direction) = Direction::of(event) else {
                    return;
                };
                let claim = answer(direction);
                ANSWERS.with(|cell| {
                    let mut answers = cell.get();
                    if answers.step != step_id(event) {
                        answers = Answers {
                            step: step_id(event),
                            ..Answers::default()
                        };
                    }
                    answers.mine |= claim == Claim::Mine;
                    answers.free |= claim == Claim::Free;
                    cell.set(answers);
                });
            });
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// Hides the regions beneath a layer drawn over other views.
///
/// It covers its `relative()` parent, a drawer or a sheet: the regions under
/// it no longer answer for the pans that start over it. Put it first in the
/// layer, before the layer's own regions.
#[must_use]
pub fn occluder() -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, (), window, _| {
            let bounds = bounds.intersect(&window.content_mask().bounds);
            window.on_mouse_event(move |event: &ScrollEvent, phase, _, _| {
                if phase == DispatchPhase::Capture && bounds.contains(&event.position) {
                    ANSWERS.with(|cell| {
                        cell.set(Answers {
                            step: step_id(event),
                            ..Answers::default()
                        });
                    });
                }
            });
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// A region for an element that scrolls along `axis` with `handle`.
#[must_use]
pub fn scroll_region(handle: &ScrollHandle, axis: Axis) -> impl IntoElement {
    let handle = handle.clone();
    region(move |direction| {
        let offset = handle.offset();
        let scrolled = match axis {
            Axis::Horizontal => offset.x < Pixels::from(-0.5),
            Axis::Vertical => offset.y < Pixels::from(-0.5),
        };
        Claim::scrolling(axis, scrolled, direction)
    })
}

/// A pan as the shell sees it when it starts.
#[derive(Clone, Copy, Debug)]
pub struct Pan {
    pub direction: Direction,
    /// Where the finger went down.
    pub position: Point<Pixels>,
    /// A region under it keeps it.
    pub mine: bool,
    /// A region under it leaves it free, and none keeps it.
    pub free: bool,
}

/// How far a touch that caught a fling travels before its pan is decided.
///
/// GPUI gives such a touch no slop: its axis is that of its first pixel, so a
/// pull down that wobbles right as it lands is locked sideways. Waiting for
/// this much travel along the locked axis keeps that wobble from opening the
/// sidebar; a real swipe right gets there at once.
const CAUGHT_SLOP: f32 = 10.;

#[derive(Clone, Copy, PartialEq)]
enum Stream {
    Idle,
    /// Started without moving: the first step that moves decides, or, for a
    /// touch that caught a fling, the first that has gone [`CAUGHT_SLOP`].
    /// `after_shell`: the fling it caught was the momentum of a pan the
    /// shell took. `travel`: how far a caught touch has gone so far.
    Undecided {
        after_shell: bool,
        caught: bool,
        travel: Point<Pixels>,
    },
    /// The shell follows it; `ended` once the finger lifted, while the
    /// momentum that may follow is swallowed.
    Taken {
        ended: bool,
    },
    Passed,
}

/// The shell's side: put it last in the tree, after every view, so it hears
/// each step after the regions and before any view.
///
/// `take` decides, once per pan, whether the shell follows it; `follow`
/// then receives each of its steps until the finger lifts (the release step
/// included). Views never see a pan the shell takes, nor its momentum.
pub fn arbiter(
    take: impl Fn(&Pan, &mut Window, &mut App) -> bool + 'static,
    follow: impl Fn(&ScrollEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |_, (), window, _| {
            window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
                if phase != DispatchPhase::Capture
                    || event.source != ScrollSource::Touch
                    || crate::fling::dispatching()
                {
                    return;
                }
                let answers = ANSWERS.with(|cell| cell.replace(Answers::default()));
                let answers = if answers.step == step_id(event) {
                    answers
                } else {
                    Answers::default()
                };
                // Every step of a pan, and of its momentum, carries where it
                // started: a step from elsewhere belongs to a pan whose start
                // a view kept to itself.
                let (mut stream, start) = STREAM.with(Cell::get);
                if event.touch_phase == TouchPhase::Started {
                    stream = Stream::Undecided {
                        after_shell: matches!(stream, Stream::Taken { .. }),
                        // A pan that left the slop starts with its travel;
                        // a touch that caught a fling starts still.
                        caught: Direction::of(event).is_none(),
                        travel: Point::default(),
                    };
                } else if start != event.position {
                    stream = Stream::Passed;
                }
                // The step the shell follows first: for a caught touch, all
                // of its travel so far, so the sidebar starts under the finger.
                let mut first = None;
                if let Stream::Undecided {
                    after_shell,
                    caught,
                    travel,
                } = stream
                    && let Some(direction) = Direction::of(event)
                {
                    let step = delta_of(event);
                    let travel = gpui_kit::point(
                        gpui_kit::px(f32::from(travel.x) + f32::from(step.x)),
                        gpui_kit::px(f32::from(travel.y) + f32::from(step.y)),
                    );
                    let far = f32::from(travel.x.abs().max(travel.y.abs())) >= CAUGHT_SLOP;
                    stream = if caught && !far {
                        Stream::Undecided {
                            after_shell,
                            caught,
                            travel,
                        }
                    } else {
                        let pan = Pan {
                            direction,
                            position: event.position,
                            mine: answers.mine,
                            free: answers.free && !answers.mine,
                        };
                        if take(&pan, window, cx) {
                            first = caught.then(|| ScrollEvent {
                                delta: ScrollDelta::Pixels(travel),
                                ..event.clone()
                            });
                            Stream::Taken { ended: false }
                        } else {
                            Stream::Passed
                        }
                    };
                }
                let lifted = matches!(event.touch_phase, TouchPhase::Ended | TouchPhase::Cancelled);
                if let Stream::Taken { ended } = stream {
                    if !ended {
                        follow(first.as_ref().unwrap_or(event), window, cx);
                    }
                    cx.stop_propagation();
                    stream = Stream::Taken {
                        ended: ended || lifted,
                    };
                } else if let Stream::Undecided { after_shell, .. } = stream
                    && lifted
                {
                    // GPUI makes a touch that catches a fling a pan, never a
                    // tap. The shell swallows its own momentum, so nothing
                    // was seen moving: the touch is a tap, and lands as one.
                    if after_shell && event.touch_phase == TouchPhase::Ended {
                        tap(event.position, window, cx);
                    }
                    stream = Stream::Idle;
                } else if stream == Stream::Passed && crate::fling::follow(event, window) {
                    // GPUI's coast, replaced by one at the host's velocity.
                    cx.stop_propagation();
                }
                STREAM.with(|cell| cell.set((stream, event.position)));
            });
            drop_caught_taps(window);
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// A finger that lands on a coast stops it: it is no tap.
fn drop_caught_taps(window: &mut Window) {
    window.on_mouse_event(|_: &MouseDownEvent, phase, _, cx| {
        if phase == DispatchPhase::Capture && crate::fling::caught() {
            cx.stop_propagation();
        }
    });
    window.on_mouse_event(|_: &MouseUpEvent, phase, _, cx| {
        if phase == DispatchPhase::Capture && crate::fling::caught() {
            crate::fling::forget_catch();
            cx.stop_propagation();
        }
    });
}

/// How far a step of a pan moves.
fn delta_of(event: &ScrollEvent) -> Point<Pixels> {
    match event.delta {
        ScrollDelta::Pixels(delta) => delta,
        ScrollDelta::Lines(_) => Point::default(),
    }
}

/// Presses and releases at `position`, once the step being dispatched is done.
fn tap(position: Point<Pixels>, window: &Window, cx: &mut App) {
    use gpui_kit::{Modifiers, MouseButton, PlatformInput};
    window.defer(cx, move |window, cx| {
        window.dispatch_event(
            PlatformInput::MouseDown(MouseDownEvent {
                button: MouseButton::Left,
                position,
                modifiers: Modifiers::default(),
                click_count: 1,
                first_mouse: false,
            }),
            cx,
        );
        window.dispatch_event(
            PlatformInput::MouseUp(MouseUpEvent {
                button: MouseButton::Left,
                position,
                modifiers: Modifiers::default(),
                click_count: 1,
            }),
            cx,
        );
    });
}

#[cfg(test)]
mod tests {
    use super::{Claim, Direction};
    use gpui_kit::{
        Axis, Modifiers, ScrollDelta, ScrollEvent, ScrollSource, TouchPhase, point, px,
    };

    fn step(x: f32, y: f32, source: ScrollSource) -> ScrollEvent {
        ScrollEvent {
            position: point(px(10.), px(10.)),
            delta: ScrollDelta::Pixels(point(px(x), px(y))),
            modifiers: Modifiers::default(),
            touch_phase: TouchPhase::Moved,
            source,
        }
    }

    #[test]
    fn a_step_moves_one_way() {
        let touch = |x, y| Direction::of(&step(x, y, ScrollSource::Touch));
        assert_eq!(touch(12., 0.), Some(Direction::Right));
        assert_eq!(touch(-12., 0.), Some(Direction::Left));
        assert_eq!(touch(0., 9.), Some(Direction::Down));
        assert_eq!(touch(0., -9.), Some(Direction::Up));
        assert_eq!(touch(0., 0.), None);
        assert_eq!(Direction::of(&step(12., 0., ScrollSource::Pointer)), None);
    }

    #[test]
    fn a_scroller_keeps_pans_until_it_reaches_its_start() {
        use Direction::{Down, Left, Right, Up};
        let wide = |scrolled, d| Claim::scrolling(Axis::Horizontal, scrolled, d);
        assert_eq!(wide(true, Right), Claim::Mine);
        assert_eq!(wide(false, Right), Claim::Free, "at its left edge");
        assert_eq!(wide(false, Left), Claim::Mine);
        assert_eq!(wide(false, Down), Claim::Pass);
        let tall = |scrolled, d| Claim::scrolling(Axis::Vertical, scrolled, d);
        assert_eq!(tall(false, Down), Claim::Free, "at its top: search");
        assert_eq!(tall(true, Down), Claim::Mine);
        assert_eq!(tall(true, Up), Claim::Mine);
        assert_eq!(tall(true, Right), Claim::Pass);
    }
}
