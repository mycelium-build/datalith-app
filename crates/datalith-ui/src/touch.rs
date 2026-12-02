//! Touch target sizes that follow the text size.
//!
//! A size is given in points at the default 16 pt text size. It scales with the
//! window's rem, so a larger text setting also enlarges rows and buttons, and it
//! never drops below the 44 pt minimum touch target.

use gpui_kit::{Styled, px, rems};

/// The smallest comfortable touch target, in points.
pub const MINIMUM: f32 = 44.;

/// Sizes a touch target from points at the default text size.
pub trait TouchSize: Styled + Sized {
    /// Sets the height, scaled with the text size, at least [`MINIMUM`].
    #[must_use]
    fn touch_h(self, points: f32) -> Self {
        self.h(rems(points / 16.)).min_h(px(points.max(MINIMUM)))
    }

    /// Sets the width, scaled with the text size, at least [`MINIMUM`].
    #[must_use]
    fn touch_w(self, points: f32) -> Self {
        self.w(rems(points / 16.)).min_w(px(points.max(MINIMUM)))
    }

    /// Sets a square size, scaled with the text size, at least [`MINIMUM`].
    #[must_use]
    fn touch_size(self, points: f32) -> Self {
        self.touch_h(points).touch_w(points)
    }
}

impl<E: Styled> TouchSize for E {}

/// How much the scrim under a drawer or a sheet darkens what it covers, the
/// same everywhere: enough to read as covered in a dark theme too.
pub const SCRIM: f32 = 0.45;

/// The text size from which a layout stops placing things side by side:
/// the accessibility sizes of iOS and the largest font scales of Android.
const ACCESSIBILITY_TEXT: f32 = 24.;

/// Whether text is at an accessibility size.
///
/// Spacing and icons are sized in
/// rems and grow with the text, so a row that held a name, a value and two
/// buttons at 17 pt holds only an ellipsis at 53 pt. At these sizes a layout
/// stacks its parts, lets names wrap, and drops what a gesture also does.
#[must_use]
pub fn accessibility_text(cx: &gpui_kit::App) -> bool {
    use gpui_kit::component::ActiveTheme as _;
    cx.theme().font_size >= px(ACCESSIBILITY_TEXT)
}

/// No system bar is this tall, and every software keyboard is taller.
const KEYBOARD_MINIMUM: f32 = 120.;

/// Whether a software keyboard covers the bottom of the window.
///
/// This is the one fact that bars follow: an editor can keep its focus and
/// its Edit mode after the keyboard is put away, and a hardware keyboard
/// shows none at all. iOS reports the keyboard as its own inset. Android
/// shrinks the content area instead, so there the keyboard is a bottom inset
/// far taller than the navigation bar.
#[must_use]
pub fn keyboard_visible(window: &gpui_kit::Window) -> bool {
    let insets = window.insets();
    insets.ime.bottom.max(insets.safe_area.bottom) > px(KEYBOARD_MINIMUM)
}

/// Covers its parent and calls `action` when a long press starts inside it.
///
/// GPUI recognizes long presses but offers no element listener for them, so
/// this registers one while painting, scoped to the parent's visible bounds.
/// Give the parent `relative()`. The overlay has no hitbox, so taps and hover
/// still reach the parent.
pub fn long_press_area(
    action: impl Fn(gpui_kit::Point<gpui_kit::Pixels>, &mut gpui_kit::Window, &mut gpui_kit::App)
    + 'static,
) -> impl gpui_kit::IntoElement {
    use gpui_kit::{DispatchPhase, LongPressEvent, TouchPhase};
    gpui_kit::canvas(
        |_, _, _| {},
        move |bounds, (), window, _| {
            // Clip to what is visible, so a row scrolled out of its list never
            // answers a press on whatever now sits at its old position.
            let bounds = bounds.intersect(&window.content_mask().bounds);
            window.on_mouse_event(move |event: &LongPressEvent, phase, window, cx| {
                if phase == DispatchPhase::Bubble
                    && event.phase == TouchPhase::Started
                    && bounds.contains(&event.start_position)
                    && !window.default_prevented()
                {
                    window.prevent_default();
                    cx.stop_propagation();
                    action(event.start_position, window, cx);
                }
            });
        },
    )
    // Pinned to the parent's corner: without it, the overlay starts where
    // it would flow, under the parent's first child, and answers for the
    // next row.
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// Covers its parent and calls `action` the moment a finger lands inside it,
/// before GPUI knows whether the touch is a tap, a pan or a long press.
///
/// GPUI turns a touch into a click only when the finger lifts, so a row
/// cannot show it is pressed from its click alone. It offers every touch as a
/// drag when it starts, which this listens to without claiming it: the touch
/// goes on to become whatever it becomes. Give the parent `relative()`.
pub fn touch_down_area(
    action: impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
) -> impl gpui_kit::IntoElement {
    use gpui_kit::{DispatchPhase, TouchDragEvent, TouchPhase};
    gpui_kit::canvas(
        |_, _, _| {},
        move |bounds, (), window, _| {
            let bounds = bounds.intersect(&window.content_mask().bounds);
            window.on_mouse_event(move |event: &TouchDragEvent, phase, window, cx| {
                if phase == DispatchPhase::Bubble
                    && event.phase == TouchPhase::Started
                    && bounds.contains(&event.start_position)
                {
                    action(window, cx);
                }
            });
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}
