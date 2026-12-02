//! One text-input layer between the touch keyboards and the GPUI inputs.
//!
//! A software keyboard does not press keys: it edits text through the
//! platform's input method (`UITextInput`, Android's `InputConnection`).
//! Every input registered here gets the same guarantees on both hosts:
//!
//! - Return is a key. Keyboards deliver it as the text `"\n"`, which would
//!   skip everything bound to Enter: list continuation, form submission, the
//!   wiki-link popup. It is dispatched as the [`Enter`] action instead.
//! - Composing text is text. A word being composed (every word, on Android)
//!   is announced as a change, so a search follows each letter.
//! - `UIKit` gets the document length it asks for.
//!
//! The component retains ownership of selection, composition, editing and geometry.
use gpui_kit::base::input::{Enter, InputBaseState, InputEvent, InputModeKind};
use gpui_kit::{
    App, Bounds, ClipboardItem, ElementInputHandler, Entity, Focusable, InputHandler, Pixels,
    Point, Styled, TextInputConfiguration, UTF16Selection, Window, canvas,
};
use std::ops::Range;

#[must_use]
pub fn registration<M: InputModeKind>(
    input: &Entity<InputBaseState<M>>,
) -> impl gpui_kit::IntoElement {
    let input = input.clone();
    canvas(
        |_, _, _| (),
        move |_, (), window, cx| {
            let state = input.read(cx);
            if !state.is_editable() {
                return;
            }
            let focus = state.focus_handle(cx);
            if focus.is_focused(window) {
                let inner = ElementInputHandler::new(state.input_bounds(), input.clone());
                window.handle_input(
                    &focus,
                    TextHandler {
                        inner,
                        input: input.clone(),
                    },
                    cx,
                );
            }
        },
    )
    .absolute()
}

struct TextHandler<M: InputModeKind> {
    inner: ElementInputHandler<InputBaseState<M>>,
    input: Entity<InputBaseState<M>>,
}

impl<M: InputModeKind> InputHandler for TextHandler<M> {
    fn text_length_utf16(&mut self, _: &mut Window, cx: &mut App) -> Option<usize> {
        Some(self.input.read(cx).text().len_utf16())
    }

    fn selected_text_range(
        &mut self,
        ignore_disabled_input: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<UTF16Selection> {
        self.inner
            .selected_text_range(ignore_disabled_input, window, cx)
    }

    fn marked_text_range(&mut self, window: &mut Window, cx: &mut App) -> Option<Range<usize>> {
        self.inner.marked_text_range(window, cx)
    }

    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        adjusted_range: &mut Option<Range<usize>>,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<String> {
        self.inner
            .text_for_range(range_utf16, adjusted_range, window, cx)
    }

    fn replace_text_in_range(
        &mut self,
        replacement_range: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(word) = before_return(text) {
            // Commit what Return ends, so Enter acts on the whole line: the
            // word alone leaves a composition open, and Android sends the
            // composed word and the line break as one insertion.
            if word.is_empty() {
                self.inner.unmark_text(window, cx);
            } else {
                self.inner
                    .replace_text_in_range(replacement_range, word, window, cx);
            }
            let enter = Enter {
                secondary: false,
                shift: false,
            };
            window.dispatch_action(Box::new(enter), cx);
            return;
        }
        self.inner
            .replace_text_in_range(replacement_range, text, window, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.inner.replace_and_mark_text_in_range(
            range_utf16,
            new_text,
            new_selected_range,
            window,
            cx,
        );
        self.input.update(cx, |_, cx| cx.emit(InputEvent::Change));
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut App) {
        self.inner.unmark_text(window, cx);
    }

    fn paste(&mut self, item: ClipboardItem, window: &mut Window, cx: &mut App) {
        self.inner.paste(item, window, cx);
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Bounds<Pixels>> {
        self.inner.bounds_for_range(range_utf16, window, cx)
    }

    fn selection_bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        window: &mut Window,
        cx: &mut App,
    ) -> Vec<Bounds<Pixels>> {
        self.inner
            .selection_bounds_for_range(range_utf16, window, cx)
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<usize> {
        self.inner.character_index_for_point(point, window, cx)
    }

    fn set_selected_text_range(
        &mut self,
        range_utf16: Range<usize>,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.inner.set_selected_text_range(range_utf16, window, cx);
    }

    fn element_bounds(&mut self, window: &mut Window, cx: &mut App) -> Option<Bounds<Pixels>> {
        self.inner.element_bounds(window, cx)
    }

    fn accepts_text_input(&mut self, window: &mut Window, cx: &mut App) -> bool {
        self.inner.accepts_text_input(window, cx)
    }

    fn prefers_ime_for_printable_keys(&mut self, window: &mut Window, cx: &mut App) -> bool {
        self.inner.prefers_ime_for_printable_keys(window, cx)
    }

    fn text_input_configuration(
        &mut self,
        window: &mut Window,
        cx: &mut App,
    ) -> TextInputConfiguration {
        self.inner.text_input_configuration(window, cx)
    }
}

/// The text a keyboard commits together with its Return key, when the
/// insertion is one: a single line that ends with the only line break.
/// Pasted paragraphs keep their line breaks as text.
fn before_return(text: &str) -> Option<&str> {
    let word = text
        .strip_suffix("\r\n")
        .or_else(|| text.strip_suffix(['\n', '\r']))?;
    (!word.contains(['\n', '\r'])).then_some(word)
}

#[cfg(test)]
mod tests {
    use super::before_return;

    #[test]
    fn return_is_one_final_line_break_with_the_word_it_commits() {
        assert_eq!(before_return("\n"), Some(""));
        assert_eq!(before_return("\r\n"), Some(""));
        assert_eq!(before_return("milk\n"), Some("milk"));
        assert_eq!(before_return("milk"), None);
        assert_eq!(before_return(""), None);
        assert_eq!(before_return("two\nlines\n"), None);
        assert_eq!(before_return("\n\n"), None);
    }
}
