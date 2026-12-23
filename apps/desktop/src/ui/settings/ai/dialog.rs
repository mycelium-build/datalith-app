//! The form pieces shared by the provider and model edit dialogs.

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::{Context, ParentElement, Styled, div};

use crate::ui::DatalithView;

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
