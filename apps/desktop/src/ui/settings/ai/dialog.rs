//! The pieces shared by the provider and model edit dialogs.

use gpui_kit::component::{
    ActiveTheme as _, IconName, Sizable,
    button::{Button, ButtonVariants as _},
    h_flex,
};
use gpui_kit::{Context, IntoElement, ParentElement, Styled, Window, div};

use crate::ui::DatalithView;

/// The title row of an edit dialog, with its close button.
pub(super) fn dialog_header(
    title: &str,
    close: fn(&mut DatalithView, &mut Window, &mut Context<DatalithView>),
    cx: &Context<DatalithView>,
) -> impl IntoElement {
    h_flex()
        .w_full()
        .justify_between()
        .items_center()
        .child(div().text_sm().child(title.to_string()))
        .child(
            Button::new("close-dialog")
                .ghost()
                .small()
                .icon(IconName::Close)
                .accessibility_label("Close")
                .on_click(cx.listener(move |view: &mut DatalithView, _, window, cx| {
                    close(view, window, cx);
                })),
        )
}

/// The Cancel and Save row of an edit dialog.
pub(super) fn dialog_footer(
    cancel: fn(&mut DatalithView, &mut Window, &mut Context<DatalithView>),
    save: fn(&mut DatalithView, &mut Window, &mut Context<DatalithView>),
    cx: &Context<DatalithView>,
) -> impl IntoElement {
    h_flex()
        .w_full()
        .justify_end()
        .gap_2()
        .child(
            Button::new("cancel-dialog")
                .ghost()
                .small()
                .label("Cancel")
                .on_click(cx.listener(move |view: &mut DatalithView, _, window, cx| {
                    cancel(view, window, cx);
                })),
        )
        .child(
            Button::new("save-dialog")
                .primary()
                .small()
                .label("Save")
                .on_click(cx.listener(move |view: &mut DatalithView, _, window, cx| {
                    save(view, window, cx);
                })),
        )
}

/// A form field label.
pub(super) fn field(label: &str) -> gpui_kit::Div {
    div().text_sm().child(label.to_string())
}

/// A muted one-line hint inside a dialog.
pub(super) fn hint(text: &str, cx: &Context<DatalithView>) -> gpui_kit::Div {
    div()
        .text_sm()
        .text_color(cx.theme().muted_foreground)
        .child(text.to_string())
}
