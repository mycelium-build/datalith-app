//! Small reusable form and setting-row primitives shared across settings pages.

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::{AnyElement, Context, IntoElement as _, ParentElement, Styled, div};

use crate::ui::DatalithView;

/// A form field label inside a settings dialog.
pub(super) fn field(label: &str) -> gpui_kit::Div {
    div().text_sm().child(label.to_string())
}

/// A muted one-line hint inside a settings dialog.
pub(super) fn hint(text: &str, cx: &Context<DatalithView>) -> gpui_kit::Div {
    div()
        .text_sm()
        .text_color(cx.theme().muted_foreground)
        .child(text.to_string())
}

/// A muted empty-state line inside a settings list.
pub(super) fn muted_empty(text: &str, cx: &gpui_kit::App) -> gpui_kit::Div {
    div()
        .text_sm()
        .text_color(cx.theme().muted_foreground)
        .child(text.to_string())
}

/// An inline error line shown when a per-vault config file fails to load.
pub(super) fn config_load_error(file_name: &str, error: &str, cx: &gpui_kit::App) -> AnyElement {
    div()
        .text_sm()
        .text_color(cx.theme().danger_foreground)
        .child(format!("Could not load {file_name}: {error}"))
        .into_any_element()
}
