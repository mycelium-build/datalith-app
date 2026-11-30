//! The commands of what is being edited: a Markdown note, whose commands a
//! touch keyboard hides or buries (`[[` sits behind two layouts on an
//! AZERTY iPhone). A task is edited in its sheet, which holds its commands.
//!
//! The bar belongs to the editing, not to the keyboard: it closes the
//! document pane whenever something is edited, directly above the software
//! keyboard when there is one and at the bottom of the screen when a
//! hardware keyboard is used or the software one is put away. While it
//! shows, the bars hold no document commands: one bar, for what is being
//! done. Its commands scroll sideways. A note pins Done at the end, the one
//! way back to reading; a task pins hiding the keyboard on iOS while it is
//! up, which Android's own navigation bar offers.
//!
//! Each key is built on its own and erased to an `AnyElement` before the
//! next: nine buttons held by value in one frame overflowed the 1 MB stack
//! of an iPhone's main thread in a debug build.
use super::Workspace;
use datalith_ui::actions::{Bold, InsertWikiLink, Italic, ToggleChecklist, ToggleHeading};
use datalith_ui::icons::DatalithIcon;
use datalith_ui::touch::TouchSize as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Indent, Outdent, Redo, Undo};
use gpui_kit::component::{ActiveTheme as _, Icon, IconName, Sizable as _, h_flex};
use gpui_kit::prelude::*;
use gpui_kit::{Action, AnyElement, Context, FontWeight, div, px};

/// One key. It grows with the text size up to a limit: the row of keys sits
/// over the text being edited, which needs the room more at large sizes.
fn key(id: &'static str, label: &'static str) -> Button {
    Button::new(id)
        .ghost()
        // A button draws its icon at three quarters of its size.
        .with_size(px(GLYPH / 0.75))
        .touch_w(48.)
        .touch_h(44.)
        .max_w(px(64.))
        .max_h(px(56.))
        .accessibility_label(label)
}

/// The size of a key's glyph, in points, at any text size: it stays inside
/// its key, which stops growing.
const GLYPH: f32 = 20.;

/// What is being edited, which decides the keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Editing {
    /// A Markdown note.
    Note,
}

/// How a key shows its command: a pixel icon, or a styled letter.
#[derive(Clone, Copy)]
enum Glyph {
    Pixel(DatalithIcon),
    Undo,
    Bold,
    Italic,
}

/// What a key does: an action of the text editor.
#[derive(Clone, Copy)]
enum Run {
    Editor(fn() -> Box<dyn Action>),
}

/// One key of the bar.
#[inline(never)]
fn command(
    id: &'static str,
    label: &'static str,
    glyph: Glyph,
    run: Run,
    cx: &Context<Workspace>,
) -> AnyElement {
    let button = key(id, label);
    let button = match glyph {
        Glyph::Pixel(icon) => button.icon(Icon::new(icon)),
        Glyph::Undo => button.icon(IconName::Undo),
        Glyph::Bold => button.child(
            div()
                .text_size(px(GLYPH))
                .font_weight(FontWeight::BOLD)
                .child("B"),
        ),
        Glyph::Italic => button.child(div().text_size(px(GLYPH)).italic().child("I")),
    };
    button
        .on_click(cx.listener(move |v: &mut Workspace, _, w, cx| match run {
            Run::Editor(action) => v.editor_action(action(), w, cx),
        }))
        .into_any_element()
}

/// Id, spoken label, glyph and effect of each key, most used first: an
/// iPhone shows the first seven beside Done, and the eighth peeks out to
/// tell the row scrolls. A link, a task and a heading lead: a touch keyboard
/// buries them deepest. Indent nests a list item, which a keyboard without
/// Tab cannot do; Return on an empty nested item steps back out, so Outdent
/// and Redo, rarer, wait past the edge. A tag and strikethrough are left to
/// the keyboard: `#` and `~` sit one layout away.
type Command = (&'static str, &'static str, Glyph, Run);
const NOTE: [Command; 9] = [
    (
        "undo",
        "Undo",
        Glyph::Undo,
        Run::Editor(|| Undo.boxed_clone()),
    ),
    (
        "insert-link",
        "Insert link",
        Glyph::Pixel(DatalithIcon::Link),
        Run::Editor(|| InsertWikiLink.boxed_clone()),
    ),
    (
        "checklist",
        "Checklist item",
        Glyph::Pixel(DatalithIcon::Todo),
        Run::Editor(|| ToggleChecklist.boxed_clone()),
    ),
    (
        "heading",
        "Heading",
        Glyph::Pixel(DatalithIcon::Heading),
        Run::Editor(|| ToggleHeading.boxed_clone()),
    ),
    (
        "bold",
        "Bold",
        Glyph::Bold,
        Run::Editor(|| Bold.boxed_clone()),
    ),
    (
        "italic",
        "Italic",
        Glyph::Italic,
        Run::Editor(|| Italic.boxed_clone()),
    ),
    (
        "indent",
        "Indent",
        Glyph::Pixel(DatalithIcon::Indent),
        Run::Editor(|| Indent.boxed_clone()),
    ),
    (
        "outdent",
        "Outdent",
        Glyph::Pixel(DatalithIcon::Outdent),
        Run::Editor(|| Outdent.boxed_clone()),
    ),
    (
        "redo",
        "Redo",
        Glyph::Pixel(DatalithIcon::Redo),
        Run::Editor(|| Redo.boxed_clone()),
    ),
];
/// The keys, each already erased: the tables hold only words.
#[inline(never)]
fn commands(editing: Editing, cx: &Context<Workspace>) -> Vec<AnyElement> {
    let table: &[Command] = match editing {
        Editing::Note => &NOTE,
    };
    table
        .iter()
        .map(|&(id, label, glyph, run)| command(id, label, glyph, run, cx))
        .collect()
}

/// The bar. A note pins Done, which puts the keyboard away and goes back
/// to reading. A task pins the key that puts the keyboard away on iOS while
/// it is up (`keyboard`); Android's own navigation bar offers it.
pub(super) fn render(editing: Editing, keyboard: bool, cx: &Context<Workspace>) -> AnyElement {
    let bar = h_flex()
        .min_h(px(44.))
        .border_t_1()
        .border_color(cx.theme().border)
        .bg(cx.theme().secondary)
        .child(
            h_flex()
                .id("keyboard-commands")
                .flex_1()
                .min_w_0()
                .px_1()
                .overflow_x_scroll()
                .children(commands(editing, cx)),
        );
    if editing == Editing::Note {
        return bar
            .child(
                key("done", "Done")
                    .icon(IconName::Check)
                    .border_l_1()
                    .border_color(cx.theme().border)
                    .on_click(cx.listener(|v: &mut Workspace, _, w, cx| v.toggle_mode(w, cx)))
                    .into_any_element(),
            )
            .into_any_element();
    }
    if keyboard && !cfg!(target_os = "android") {
        return bar
            .child(
                key("hide-keyboard", "Hide keyboard")
                    .icon(IconName::ChevronDown)
                    .on_click(cx.listener(|_, _, w: &mut gpui_kit::Window, _| {
                        w.dismiss_virtual_keyboard();
                    }))
                    .into_any_element(),
            )
            .into_any_element();
    }
    bar.into_any_element()
}

#[cfg(test)]
mod tests {
    use super::NOTE;

    fn ids(table: &[super::Command]) -> Vec<&'static str> {
        table.iter().map(|&(id, ..)| id).collect()
    }

    #[test]
    fn a_note_shows_the_buried_commands_before_the_row_scrolls() {
        let note = ids(&NOTE);
        assert_eq!(
            note.get(..7),
            Some(
                &[
                    "undo",
                    "insert-link",
                    "checklist",
                    "heading",
                    "bold",
                    "italic",
                    "indent"
                ][..]
            )
        );
        // Done is pinned beside the row, not one of its keys.
        assert!(!note.contains(&"done"));
        // A touch keyboard has no Tab: list items nest from the bar.
        assert!(note.contains(&"indent") && note.contains(&"outdent"));
        let mut unique = note.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), note.len());
    }
}
