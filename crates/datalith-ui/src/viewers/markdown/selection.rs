//! Register each rendered text run with the window's selection controller.
//! The controller owns long presses, handle drags, Copy and dismissal. The
//! reader supplies its actual styled layout so links and code keep their metrics.
use gpui_kit::base::{TextSelectionHandle, TextSelectionRegistration, TextSelectionRun};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::{
    Bounds, HitboxBehavior, IntoElement, Pixels, SharedString, Styled as _, TextLayout, Window,
    canvas, fill, point, px, size,
};

pub(super) fn underlay(order: usize, text: SharedString, layout: TextLayout) -> impl IntoElement {
    canvas(
        move |bounds, window, cx| {
            let state = window.use_keyed_state(("reading-selection", order), cx, |window, cx| {
                let handle = TextSelectionHandle::new("", cx);
                let subscription = handle.refresh_window_on_change(window, cx);
                (handle, subscription)
            });
            let handle = state.read(cx).0.clone();
            let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
            let handles = handle.prepaint_touch_handles(window, cx);
            (handle, hitbox, handles)
        },
        move |_, (handle, hitbox, handles), window, cx| {
            let bounds = layout.bounds();
            let order = u64::try_from(order).unwrap_or_default();
            let mut registration = TextSelectionRegistration::new(hitbox, bounds)
                .with_document_order(order)
                .with_text_bounds(vec![bounds])
                .with_rendered_element(&handle, window, cx);
            let run =
                TextSelectionRun::new(text, layout.clone(), bounds).with_document_order(order);
            let projection = handle.update_runs(&[run], cx);
            if let Some(range) = projection.ranges().first().and_then(Option::as_ref)
                && let Some(start) = layout.position_for_index(range.start)
                && let Some(end) = layout.position_for_index(range.end)
            {
                let height = layout.line_height();
                let caret = size(px(1.), height);
                registration = registration
                    .with_selection_edges(Bounds::new(start, caret), Bounds::new(end, caret));
                paint_range(start, end, bounds, height, cx.theme().selection, window);
            }
            handle.register(registration, window, cx);
            handle.paint_touch_handles(&handles, cx.theme().primary, window, cx);
        },
    )
    .absolute()
    .inset_0()
}

fn paint_range(
    start: gpui_kit::Point<Pixels>,
    end: gpui_kit::Point<Pixels>,
    bounds: Bounds<Pixels>,
    line: Pixels,
    color: gpui_kit::Hsla,
    window: &mut Window,
) {
    let mut row = |a, b| window.paint_quad(fill(Bounds::from_corners(a, b), color));
    let first_bottom = Bounds::new(start, size(px(0.), line)).bottom();
    let last_bottom = Bounds::new(end, size(px(0.), line)).bottom();
    if start.y == end.y {
        row(start, point(end.x, last_bottom));
    } else {
        row(start, point(bounds.right(), first_bottom));
        if first_bottom < end.y {
            row(
                point(bounds.left(), first_bottom),
                point(bounds.right(), end.y),
            );
        }
        row(point(bounds.left(), end.y), point(end.x, last_bottom));
    }
}
