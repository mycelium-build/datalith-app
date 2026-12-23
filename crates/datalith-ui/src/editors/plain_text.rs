use std::path::Path;

use gpui_kit::component::input::{Editor, EditorState};
use gpui_kit::{
    AnyElement, App, AppContext, Context, Entity, FocusHandle, Focusable, IntoElement,
    ParentElement, Styled, Window, div,
};

use crate::handler::{FileHandler, ReloadOutcome};

pub(crate) fn reload_text(
    path: &Path,
    handler: &mut FileHandler,
    window: &mut Window,
    cx: &mut Context<FileHandler>,
) -> anyhow::Result<ReloadOutcome> {
    let Some(input) = handler.input().cloned() else {
        return Ok(ReloadOutcome::Unsupported);
    };
    let content = datalith_vault::source::read_to_string(path)?;
    if input.read(cx).value().as_ref() == content {
        return Ok(ReloadOutcome::Unchanged);
    }
    input.update(cx, |input, cx| input.set_value(&content, window, cx));
    Ok(ReloadOutcome::Reloaded)
}

pub struct PlainTextEditor {
    input: Entity<EditorState>,
    read_only: bool,
}

impl PlainTextEditor {
    #[must_use]
    pub const fn new(input: Entity<EditorState>, read_only: bool) -> Self {
        Self { input, read_only }
    }

    pub fn new_state(path: &Path, window: &mut Window, cx: &mut App) -> Entity<EditorState> {
        let content = datalith_vault::source::read_to_string(path).unwrap_or_default();
        cx.new(|cx| {
            EditorState::new(window, cx)
                .line_number(false)
                .folding(false)
                .searchable(true)
                .default_value(content)
        })
    }

    #[must_use]
    pub const fn input(&self) -> &Entity<EditorState> {
        &self.input
    }

    pub(crate) fn render(&self, _cx: &mut App) -> AnyElement {
        div()
            .flex_1()
            .child(
                Editor::new(&self.input)
                    .font_features(crate::fonts::code_font_features())
                    .h_full()
                    .appearance(false)
                    .readonly(self.read_only),
            )
            .into_any_element()
    }

    pub(crate) fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.focus_handle(cx)
    }
}
