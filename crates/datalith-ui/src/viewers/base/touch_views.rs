//! The views of a Base on a touch screen, whatever their layout.
//!
//! One quiet line names the view shown; a tap on it drops the other views
//! down under it, each a full-width row, the one shown checked. A Base with
//! one view has nothing to switch and shows no line. The list covers the
//! view with a dimmed scrim: a tap on the scrim, or Back, closes it (see
//! `BaseViewer::dismiss_control`).
//!
//! It replaces a strip of pills that scrolled sideways: a second row of
//! filled buttons above every view, which also kept a sideways swipe of its
//! own where the swipe right opens the sidebar.

use super::{BaseViewState, touch_choice};
use crate::touch::TouchSize as _;
use datalith_core::base::BaseDefinition;
use gpui_kit::component::{ActiveTheme, Icon, IconName, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, Context, ElementId, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, Window, div, px,
};

/// The height of the line that names the view, in points at the default
/// text size.
const LINE: f32 = 44.;

/// The height of the line on screen, which grows with the text size.
fn line_height(window: &Window) -> gpui_kit::Pixels {
    px((LINE / 16. * f32::from(window.rem_size())).max(crate::touch::MINIMUM))
}

impl BaseViewState {
    /// The line that names the view shown, or nothing for a single view.
    pub(super) fn touch_view_line(
        &self,
        definition: &BaseDefinition,
        active: Option<&str>,
        cx: &Context<Self>,
    ) -> AnyElement {
        if definition.views.len() < 2 {
            return div().into_any_element();
        }
        let theme = cx.theme();
        let name = active.unwrap_or_default().to_owned();
        let open = self.choosing_view;
        h_flex()
            .id("base-views")
            .flex_shrink_0()
            .w_full()
            .touch_h(LINE)
            .px_3()
            .gap_1()
            .items_center()
            .border_b_1()
            .border_color(theme.border)
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .font_weight(gpui_kit::FontWeight::MEDIUM)
                    .child(name),
            )
            .child(
                Icon::new(if open {
                    IconName::ChevronUp
                } else {
                    IconName::ChevronDown
                })
                .small()
                .flex_none()
                .text_color(theme.muted_foreground),
            )
            .on_click(cx.listener(|state, _, _, cx| {
                state.choosing_view = !state.choosing_view;
                cx.notify();
            }))
            .into_any_element()
    }

    /// The views, dropped down under their line over a dimmed view, while
    /// they are being chosen.
    pub(super) fn touch_view_choice(
        &self,
        definition: &BaseDefinition,
        active: Option<&str>,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        if !self.choosing_view || definition.views.len() < 2 {
            return None;
        }
        let active = active.or_else(|| definition.views.first().map(|v| v.name.as_str()));
        let theme = cx.theme();
        let rows = definition.views.iter().map(|view| {
            let name = view.name.clone();
            let chosen = active == Some(name.as_str());
            h_flex()
                .id(ElementId::Name(format!("base-view-{name}").into()))
                .w_full()
                .flex_shrink_0()
                .min_h(px(touch_choice::ROW_HEIGHT))
                .px_3()
                .py_2()
                .gap_2()
                .items_center()
                .border_b_1()
                .border_color(theme.border)
                // At accessibility text sizes the line names the view only
                // by its start: here a long name wraps, whole.
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .whitespace_normal()
                        .when(chosen, |el| el.font_weight(gpui_kit::FontWeight::MEDIUM))
                        .child(name.clone()),
                )
                .when(chosen, |el| {
                    el.child(
                        Icon::new(IconName::Check)
                            .small()
                            .flex_none()
                            .text_color(theme.primary),
                    )
                })
                .on_click(cx.listener(move |state, _, _, cx| {
                    state.choosing_view = false;
                    if state.selected_view.as_deref() == Some(&name) {
                        cx.notify();
                    } else {
                        state.select_view(name.clone(), cx);
                    }
                }))
        });
        Some(
            v_flex()
                .id("base-view-choice")
                // Open, the choice keeps every pan: no sidebar or search
                // comes over it.
                .child(crate::gesture::region(|_| crate::gesture::Claim::Mine))
                .absolute()
                .top(line_height(window))
                .left_0()
                .right_0()
                .bottom_0()
                .occlude()
                .child(
                    // Many views scroll within the top of the screen.
                    v_flex()
                        .id("base-view-options")
                        .flex_shrink_0()
                        .max_h(gpui_kit::relative(0.7))
                        .overflow_y_scroll()
                        .bg(theme.popover)
                        .border_b_1()
                        .border_color(theme.border)
                        .shadow_md()
                        .children(rows),
                )
                .child(
                    div()
                        .id("base-view-scrim")
                        .flex_1()
                        .w_full()
                        .bg(gpui_kit::black().opacity(crate::touch::SCRIM))
                        .on_click(cx.listener(|state, _, _, cx| {
                            state.choosing_view = false;
                            cx.notify();
                        })),
                )
                .into_any_element(),
        )
    }
}
