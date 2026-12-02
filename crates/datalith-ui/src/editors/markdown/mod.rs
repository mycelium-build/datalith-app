use std::path::{Path, PathBuf};

use gpui_kit::component::input::{
    Editor, EditorState, Enter, Escape, InputEditsEvent, MoveDown, MoveUp,
};
use gpui_kit::{
    Action, AnyElement, App, AppContext, Context, Div, Entity, FocusHandle, Focusable,
    InteractiveElement as _, IntoElement, MouseButton, ParentElement, Styled, Window, div, px,
};

use crate::LINE_HEIGHT;
use crate::actions::{
    Bold, InsertTag, InsertWikiLink, Italic, Strikethrough, ToggleChecklist, ToggleHeading,
};
use datalith_vault::VaultCatalog;

mod wikilink;

use wikilink::WikiLinkAutocomplete;

pub struct MarkdownEditor {
    input: Entity<EditorState>,
    source: PathBuf,
    autocomplete: Option<Entity<WikiLinkAutocomplete>>,
    read_only: bool,
}

impl MarkdownEditor {
    pub fn new_state(path: &Path, window: &mut Window, cx: &mut App) -> Entity<EditorState> {
        let content = datalith_vault::source::read_to_string(path).unwrap_or_default();
        let input = cx.new(|cx| {
            EditorState::new(window, cx)
                .language("markdown")
                .line_number(false)
                .folding(false)
                .default_value(content)
        });
        continue_list_on_typed_return(&input, cx);
        input
    }

    #[must_use]
    pub fn new(input: Entity<EditorState>, source: &Path, read_only: bool) -> Self {
        Self {
            input,
            source: source.to_path_buf(),
            autocomplete: None,
            read_only,
        }
    }

    pub fn set_vault_catalog(&mut self, catalog: VaultCatalog, cx: &mut App) {
        if self.read_only {
            return;
        }

        if let Some(autocomplete) = &self.autocomplete {
            autocomplete.update(cx, |autocomplete, cx| autocomplete.set_catalog(catalog, cx));
        } else {
            let input = self.input.clone();
            let source = self.source.clone();
            self.autocomplete =
                Some(cx.new(|cx| WikiLinkAutocomplete::new(input, source, catalog, cx)));
        }
    }

    #[must_use]
    pub const fn input(&self) -> &Entity<EditorState> {
        &self.input
    }

    pub fn render(&self, cx: &mut App) -> AnyElement {
        let base_font_size = crate::fonts::editor_font_size(cx);
        let line_height = LINE_HEIGHT;

        let mut container = div().relative().size_full();
        if !self.read_only {
            container = capture_menu_key::<Enter>(
                container,
                self.autocomplete.clone(),
                WikiLinkAutocomplete::handle_enter,
            );
            container = capture_menu_key::<MoveUp>(
                container,
                self.autocomplete.clone(),
                WikiLinkAutocomplete::handle_up,
            );
            container = capture_menu_key::<MoveDown>(
                container,
                self.autocomplete.clone(),
                WikiLinkAutocomplete::handle_down,
            );
            container = capture_menu_key::<Escape>(
                container,
                self.autocomplete.clone(),
                WikiLinkAutocomplete::handle_escape,
            );

            container = continue_list_on_enter(container, &self.input);

            container = wrap_on::<Bold>(container, &self.input, "**", "**");
            container = wrap_on::<Italic>(container, &self.input, "*", "*");
            container = wrap_on::<Strikethrough>(container, &self.input, "~~", "~~");
            container = wrap_on::<InsertWikiLink>(container, &self.input, "[[", "]]");
            container = wrap_on::<InsertTag>(container, &self.input, "#", "");
            container = line_prefix_on::<ToggleHeading>(container, &self.input, "# ");
            container = line_prefix_on::<ToggleChecklist>(container, &self.input, "- [ ] ");

            let autocomplete = self.autocomplete.clone();
            container = container.on_mouse_down(MouseButton::Left, move |_, window, cx| {
                if let Some(autocomplete) = autocomplete.as_ref() {
                    autocomplete.update(cx, |menu, cx| {
                        menu.handle_mouse_down(window, cx);
                    });
                }
            });
        }

        container
            .child(
                Editor::new(&self.input)
                    .h_full()
                    .appearance(false)
                    .readonly(self.read_only)
                    .text_size(px(base_font_size))
                    .line_height(px(base_font_size * line_height)),
            )
            .children(self.autocomplete.clone())
            .into_any_element()
    }

    pub(crate) fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.focus_handle(cx)
    }
}

/// Wraps the selection in `open` and `close` on `A`, or unwraps it when it
/// is already wrapped, then keeps the inner text selected.
fn wrap_on<A: Action + 'static>(
    container: Div,
    input: &Entity<EditorState>,
    open: &'static str,
    close: &'static str,
) -> Div {
    let input = input.clone();
    container.on_action(move |_: &A, window, cx| {
        input.update(cx, |state, cx| {
            let selection = state.selected_range();
            let start = selection.start;
            let selected = state.selected_text().to_string();
            let (replacement, inner) = toggle_wrap(&selected, open, close);
            // replace() writes the same text at every cursor. This replacement
            // was computed from the active selection only.
            state.set_selected_range(selection, cx);
            state.replace(replacement, window, cx);
            let inner_start = start.saturating_add(inner.start);
            let inner_end = start.saturating_add(inner.end);
            state.set_selected_range(inner_start..inner_end, cx);
        });
    })
}

/// Adds `prefix` at the start of the cursor's line, or removes it when the
/// line already starts with it, keeping the cursor on the same character.
fn line_prefix_on<A: Action + 'static>(
    container: Div,
    input: &Entity<EditorState>,
    prefix: &'static str,
) -> Div {
    let input = input.clone();
    container.on_action(move |_: &A, window, cx| {
        input.update(cx, |state, cx| {
            let text = state.value();
            let cursor = state.selected_range().start;
            let edit = toggle_line_prefix(&text, cursor, prefix);
            state.set_selected_range(edit.range, cx);
            state.replace(edit.replacement, window, cx);
            state.set_selected_range(edit.cursor..edit.cursor, cx);
        });
    })
}

/// Enter inside a list item starts the next item; on an empty item it ends
/// the list. Anywhere else the editor inserts its plain line break.
fn continue_list_on_enter(container: Div, input: &Entity<EditorState>) -> Div {
    let input = input.clone();
    container.capture_action(move |action: &Enter, window, cx| {
        if action.secondary || action.shift {
            return;
        }
        let continued = input.update(cx, |state, cx| {
            let selection = state.selected_range();
            if !selection.is_empty() {
                return false;
            }
            let Some((range, text)) = list_continuation(&state.value(), selection.start) else {
                return false;
            };
            let cursor = range.start.saturating_add(text.len());
            state.set_selected_range(range, cx);
            state.replace(text, window, cx);
            state.set_selected_range(cursor..cursor, cx);
            true
        });
        if continued {
            cx.stop_propagation();
        }
    })
}

/// A software keyboard types Return as a line break, never as the Enter
/// action: the break just typed continues a list as Enter would.
fn continue_list_on_typed_return(input: &Entity<EditorState>, cx: &mut App) {
    cx.subscribe(input, |input, event: &InputEditsEvent, cx| {
        let [(edit, after)] = event.edits() else {
            return;
        };
        let at = edit.start_byte;
        if edit.old_end_byte != at || edit.new_end_byte != at.saturating_add(1) {
            return;
        }
        let after = after.to_string();
        if after.get(at..edit.new_end_byte) != Some("\n") {
            return;
        }
        let Some((range, text)) = typed_return(&after, at) else {
            return;
        };
        let Some(window) = cx.active_window() else {
            return;
        };
        let _ = window.update(cx, |_, window, cx| {
            input.update(cx, |state, cx| {
                // Only while the text is still the one the break was typed in.
                if state.value() != after.as_str() || state.cursor() != at.saturating_add(1) {
                    return;
                }
                let cursor = range.start.saturating_add(text.len());
                state.set_selected_range(range, cx);
                state.replace(text, window, cx);
                state.set_selected_range(cursor..cursor, cx);
            });
        });
    })
    .detach();
}

/// The edit that turns a line break just typed at byte `at` of `after` into
/// what Enter makes there, in the coordinates of `after`.
fn typed_return(after: &str, at: usize) -> Option<(std::ops::Range<usize>, String)> {
    let mut before = after.to_owned();
    before.replace_range(at..at.saturating_add(1), "");
    let (range, text) = list_continuation(&before, at)?;
    // The range holds `at`, where the break now sits: it covers the break.
    Some((range.start..range.end.saturating_add(1), text))
}

/// The edit Enter makes at byte offset `cursor` when its line is a list item:
/// the range to replace and its replacement. A task continues unchecked and a
/// numbered item with the next number.
fn list_continuation(text: &str, cursor: usize) -> Option<(std::ops::Range<usize>, String)> {
    let start = text
        .get(..cursor)?
        .rfind('\n')
        .map_or(0, |newline| newline.saturating_add(1));
    let end = text
        .get(cursor..)?
        .find('\n')
        .map_or(text.len(), |newline| cursor.saturating_add(newline));
    let line = text.get(start..end)?;
    let (prefix, next) = list_prefix(line)?;
    if cursor < start.saturating_add(prefix) {
        return None;
    }
    if line.get(prefix..)?.trim().is_empty() {
        // An empty nested item steps out to its parent's level; an empty
        // item at the top level ends the list.
        let parent = parent_item(
            text.get(..start)?,
            line.len()
                .saturating_sub(line.trim_start_matches([' ', '\t']).len()),
        );
        Some((start..end, parent.unwrap_or_default()))
    } else {
        Some((cursor..cursor, format!("\n{next}")))
    }
}

/// The prefix of the item that follows the nearest list item above, in
/// `above`, indented less than `indent` bytes: the parent of a nested item.
fn parent_item(above: &str, indent: usize) -> Option<String> {
    if indent == 0 {
        return None;
    }
    above.lines().rev().find_map(|line| {
        let depth = line
            .len()
            .saturating_sub(line.trim_start_matches([' ', '\t']).len());
        (depth < indent)
            .then(|| list_prefix(line).map(|(_, next)| next))
            .flatten()
    })
}

/// The length of a list item's prefix (indent, marker, checkbox) and the
/// prefix of the item that follows it.
fn list_prefix(line: &str) -> Option<(usize, String)> {
    let body = line.trim_start_matches([' ', '\t']);
    let indent = line.strip_suffix(body)?;
    let bullet = ["- ", "* ", "+ "]
        .iter()
        .find_map(|marker| Some(((*marker).to_owned(), body.strip_prefix(marker)?)));
    let (marker, rest) = bullet.or_else(|| numbered(body))?;
    let (checkbox, rest) = ["[ ] ", "[x] ", "[X] "]
        .iter()
        .find_map(|checkbox| rest.strip_prefix(checkbox))
        .map_or(("", rest), |rest| ("[ ] ", rest));
    let prefix = line.len().saturating_sub(rest.len());
    Some((prefix, format!("{indent}{marker}{checkbox}")))
}

/// `3. ` or `3) `: the marker of the next item and the text after this one.
fn numbered(body: &str) -> Option<(String, &str)> {
    let rest = body.trim_start_matches(|c: char| c.is_ascii_digit());
    let number: u32 = body.strip_suffix(rest)?.parse().ok()?;
    let delimiter = rest.chars().next().filter(|c| matches!(c, '.' | ')'))?;
    let rest = rest.strip_prefix(delimiter)?.strip_prefix(' ')?;
    Some((format!("{}{delimiter} ", number.saturating_add(1)), rest))
}

/// One text edit: replace `range` with `replacement`, then put the cursor at `cursor`.
#[derive(Debug, PartialEq, Eq)]
struct LineEdit {
    range: std::ops::Range<usize>,
    replacement: &'static str,
    cursor: usize,
}

/// The edit that toggles `prefix` on the line holding byte offset `cursor`.
fn toggle_line_prefix(text: &str, cursor: usize, prefix: &'static str) -> LineEdit {
    let cursor = cursor.min(text.len());
    let start = text
        .get(..cursor)
        .and_then(|before| before.rfind('\n'))
        .map_or(0, |newline| newline.saturating_add(1));
    let end = start.saturating_add(prefix.len());
    if text.get(start..end) == Some(prefix) {
        LineEdit {
            range: start..end,
            replacement: "",
            cursor: cursor.saturating_sub(prefix.len()).max(start),
        }
    } else {
        LineEdit {
            range: start..start,
            replacement: prefix,
            cursor: cursor.saturating_add(prefix.len()),
        }
    }
}

/// The text replacing `selected`, and the range of its inner text.
fn toggle_wrap(selected: &str, open: &str, close: &str) -> (String, std::ops::Range<usize>) {
    let unwrapped = selected
        .strip_prefix(open)
        .and_then(|rest| rest.strip_suffix(close))
        .filter(|_| selected.len() >= open.len().saturating_add(close.len()));
    unwrapped.map_or_else(
        || {
            let inner_end = open.len().saturating_add(selected.len());
            (format!("{open}{selected}{close}"), open.len()..inner_end)
        },
        |inner| (inner.to_owned(), 0..inner.len()),
    )
}

/// Routes wiki-link popup keys before the editor handles them itself.
fn capture_menu_key<A: Action + 'static>(
    container: Div,
    autocomplete: Option<Entity<WikiLinkAutocomplete>>,
    handler: fn(&mut WikiLinkAutocomplete, &Window, &mut Context<WikiLinkAutocomplete>) -> bool,
) -> Div {
    container.capture_action(move |_action: &A, window, cx| {
        let Some(autocomplete) = autocomplete.as_ref() else {
            return;
        };
        let consumed = autocomplete.update(cx, |menu, cx| handler(menu, window, cx));
        if consumed {
            cx.stop_propagation();
        }
    })
}

#[cfg(test)]
mod tests {

    #[test]
    fn a_line_prefix_is_added_at_the_line_start_and_removed_when_present() {
        let text = "first\nsecond line";
        let add = super::toggle_line_prefix(text, 9, "# ");
        assert_eq!(add.range, 6..6);
        assert_eq!(add.replacement, "# ");
        assert_eq!(add.cursor, 11);

        let text = "first\n# second line";
        let remove = super::toggle_line_prefix(text, 11, "# ");
        assert_eq!(remove.range, 6..8);
        assert_eq!(remove.replacement, "");
        assert_eq!(remove.cursor, 9);

        let start = super::toggle_line_prefix("- [ ] task", 2, "- [ ] ");
        assert_eq!((start.range, start.cursor), (0..6, 0));
    }

    use super::{list_continuation, toggle_wrap};

    /// The text and cursor after Enter at `cursor`, when a list handles it.
    fn enter(text: &str, cursor: usize) -> Option<(String, usize)> {
        let (range, insert) = list_continuation(text, cursor)?;
        let after = range.start.checked_add(insert.len())?;
        let mut text = text.to_owned();
        text.replace_range(range, &insert);
        Some((text, after))
    }

    #[test]
    fn enter_continues_a_list_item_with_the_same_kind_of_item() {
        assert_eq!(
            enter("- [ ] milk", 10),
            Some(("- [ ] milk\n- [ ] ".into(), 17))
        );
        assert_eq!(
            enter("- [x] milk", 10),
            Some(("- [x] milk\n- [ ] ".into(), 17))
        );
        assert_eq!(
            enter("a\n  * b\nc", 7),
            Some(("a\n  * b\n  * \nc".into(), 12))
        );
        assert_eq!(enter("9. nine", 7), Some(("9. nine\n10. ".into(), 12)));
        assert_eq!(enter("1) one", 6), Some(("1) one\n2) ".into(), 10)));
        // Enter in the middle of an item splits it into two items.
        assert_eq!(enter("- ab", 3), Some(("- a\n- b".into(), 6)));
    }

    #[test]
    fn enter_on_an_empty_item_ends_the_list() {
        assert_eq!(
            enter("- [ ] milk\n- [ ] ", 17),
            Some(("- [ ] milk\n".into(), 11))
        );
        assert_eq!(enter("- a\n- \nb", 6), Some(("- a\n\nb".into(), 4)));
        assert_eq!(enter("2. ", 3), Some((String::new(), 0)));
    }

    #[test]
    fn enter_on_an_empty_nested_item_steps_out_to_its_parent() {
        assert_eq!(
            enter("- a\n  - b\n  - ", 14),
            Some(("- a\n  - b\n- ".into(), 12))
        );
        assert_eq!(
            enter("1. a\n   - [x] b\n   - [ ] ", 25),
            Some(("1. a\n   - [x] b\n2. ".into(), 19))
        );
        // A deeper parent is skipped for the nearest shallower one.
        assert_eq!(
            enter("- a\n  - b\n    - c\n    - ", 24),
            Some(("- a\n  - b\n    - c\n  - ".into(), 22))
        );
    }

    #[test]
    fn a_typed_line_break_continues_the_list_like_enter() {
        let typed = |after: &str, at: usize| {
            let (range, insert) = super::typed_return(after, at)?;
            let cursor = range.start.checked_add(insert.len())?;
            let mut text = after.to_owned();
            text.replace_range(range, &insert);
            Some((text, cursor))
        };
        assert_eq!(
            typed("- [x] milk\n", 10),
            Some(("- [x] milk\n- [ ] ".into(), 17))
        );
        assert_eq!(typed("- milk\n- \n", 9), Some(("- milk\n".into(), 7)));
        assert_eq!(typed("plain\n", 5), None);
    }

    #[test]
    fn enter_elsewhere_is_left_to_the_editor() {
        assert_eq!(enter("plain text", 5), None);
        assert_eq!(enter("---", 3), None);
        assert_eq!(enter("-not a list", 4), None);
        assert_eq!(enter("2024 was long", 4), None);
        // Before the marker ends, Enter pushes the item down as it is.
        assert_eq!(enter("- item", 0), None);
    }

    #[test]
    fn toggle_wrap_wraps_then_unwraps() {
        assert_eq!(
            toggle_wrap("word", "**", "**"),
            ("**word**".to_owned(), 2..6)
        );
        assert_eq!(
            toggle_wrap("**word**", "**", "**"),
            ("word".to_owned(), 0..4)
        );
        assert_eq!(toggle_wrap("", "[[", "]]"), ("[[]]".to_owned(), 2..2));
        assert_eq!(toggle_wrap("*", "*", "*"), ("***".to_owned(), 1..2));
    }
}
