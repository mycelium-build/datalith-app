//! Editor commands over Markdown source, as pure functions that return edit plans.
//!
//! Every function here reads the whole text and a selection and returns what to change; none
//! of them holds state or touches a widget. The desktop editor (`datalith-ui`) and the mobile
//! editor session (`datalith-native-core`, architecture §2.7) apply the plans with their own
//! widget.
//!
//! Offsets are UTF-8 byte offsets unless a name says `utf16`. Mobile widgets count UTF-16 code
//! units (`UITextView`, Compose `TextFieldState`): [`command_utf16`] and [`plan_return_utf16`]
//! take and return UTF-16 offsets, and [`EditPlan::to_utf16`] converts any plan.
//!
//! Which app uses which rule (architecture §11):
//!
//! | Command | Desktop | Mobile ([`command`]) |
//! |---|---|---|
//! | Bold, Italic | [`emphasis::toggle_wrap`]: unwraps only a selection that is exactly a wrapped run | [`emphasis::toggle_emphasis`]: a caret or selection inside a run removes it (decision 5, the iOS rule) |
//! | Wikilink key | [`emphasis::toggle_wrap`] with `[[` `]]` | the same rule, as [`emphasis::wrap_plan`] |
//! | Return in a list | the editor's plain line break (no continuation) | [`list::plan_return`] (decision 6) |
//! | Heading, Task | none | [`list::cycle_heading`], [`list::toggle_line_prefix`] |
//! | Indent, Outdent | the editor's own Tab (gpui-kit) | [`list::indent`], [`list::outdent`] |
//! | Wikilink context | [`wikilink::wiki_link_at`], [`wikilink::MIN_QUERY_CHARS`] | the same functions (decision 7) |

pub mod emphasis;
pub mod list;
pub mod wikilink;

use std::ops::Range;

/// Replace `range` of the text with `replacement`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextEdit {
    pub range: Range<usize>,
    pub replacement: String,
}

/// What a command changes: `edits` in the text before the plan, in descending order and never
/// overlapping, so each one can be applied without shifting the next; then `selection`, in the
/// text after the plan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditPlan {
    pub edits: Vec<TextEdit>,
    pub selection: Range<usize>,
}

impl EditPlan {
    /// A plan of one edit.
    #[must_use]
    pub fn single(
        range: Range<usize>,
        replacement: impl Into<String>,
        selection: Range<usize>,
    ) -> Self {
        Self {
            edits: vec![TextEdit {
                range,
                replacement: replacement.into(),
            }],
            selection,
        }
    }

    /// The text after the plan, or `None` when an edit does not fit `text`.
    #[must_use]
    pub fn apply(&self, text: &str) -> Option<String> {
        let mut result = text.to_owned();
        for edit in &self.edits {
            result.get(edit.range.clone())?;
            result.replace_range(edit.range.clone(), &edit.replacement);
        }
        Some(result)
    }

    /// The same plan in UTF-16 code units, for the text it was computed against.
    ///
    /// Returns `None` when an offset is not a character boundary of `text` (or, for the
    /// selection, of the text after the plan).
    #[must_use]
    pub fn to_utf16(&self, text: &str) -> Option<Utf16Plan> {
        let edits = self
            .edits
            .iter()
            .map(|edit| {
                Some(Utf16Edit {
                    start: byte_to_utf16(text, edit.range.start)?,
                    end: byte_to_utf16(text, edit.range.end)?,
                    replacement: edit.replacement.clone(),
                })
            })
            .collect::<Option<Vec<_>>>()?;
        let after = self.apply(text)?;
        Some(Utf16Plan {
            edits,
            selection: byte_to_utf16(&after, self.selection.start)?
                ..byte_to_utf16(&after, self.selection.end)?,
        })
    }
}

/// [`TextEdit`] in UTF-16 code units.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Utf16Edit {
    pub start: u32,
    pub end: u32,
    pub replacement: String,
}

/// [`EditPlan`] in UTF-16 code units, with the same ordering rules.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Utf16Plan {
    pub edits: Vec<Utf16Edit>,
    pub selection: Range<u32>,
}

/// The UTF-16 offset of byte `offset`, or `None` when it is past the end or inside a character.
#[must_use]
pub fn byte_to_utf16(text: &str, offset: usize) -> Option<u32> {
    let before = text.get(..offset)?;
    before.chars().try_fold(0u32, |count, character| {
        count.checked_add(u32::try_from(character.len_utf16()).ok()?)
    })
}

/// The byte offset of UTF-16 `offset`, or `None` when it is past the end or splits a surrogate
/// pair.
#[must_use]
pub fn utf16_to_byte(text: &str, offset: u32) -> Option<usize> {
    let mut count = 0u32;
    for (byte, character) in text.char_indices() {
        if count == offset {
            return Some(byte);
        }
        count = count.checked_add(u32::try_from(character.len_utf16()).ok()?)?;
        if count > offset {
            return None;
        }
    }
    (count == offset).then_some(text.len())
}

/// A UTF-16 selection as bytes, start before end.
fn selection_bytes(text: &str, selection: &Range<u32>) -> Option<Range<usize>> {
    let start = utf16_to_byte(text, selection.start)?;
    let end = utf16_to_byte(text, selection.end)?;
    Some(start.min(end)..start.max(end))
}

/// A key of the mobile keyboard bar or a hardware shortcut that edits the text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Bold,
    Italic,
    Heading,
    Task,
    Wikilink,
    Indent,
    Outdent,
}

/// The plan of `command` for `selection` of `text`, with the mobile rules (see the module
/// table). `None` when the command changes nothing or the selection does not fit the text.
#[must_use]
pub fn command(text: &str, selection: Range<usize>, command: Command) -> Option<EditPlan> {
    let selection = selection.start.min(selection.end)..selection.start.max(selection.end);
    text.get(selection.clone())?;
    match command {
        Command::Bold => emphasis::toggle_emphasis(text, selection, emphasis::Emphasis::Bold),
        Command::Italic => emphasis::toggle_emphasis(text, selection, emphasis::Emphasis::Italic),
        Command::Wikilink => emphasis::wrap_plan(text, selection, "[[", "]]"),
        Command::Heading => list::cycle_heading(text, selection),
        Command::Task => list::toggle_line_prefix(text, selection, list::TASK_PREFIX),
        Command::Indent => list::indent(text, selection),
        Command::Outdent => list::outdent(text, selection),
    }
}

/// [`command`] in UTF-16 code units.
#[must_use]
pub fn command_utf16(text: &str, selection: &Range<u32>, kind: Command) -> Option<Utf16Plan> {
    command(text, selection_bytes(text, selection)?, kind)?.to_utf16(text)
}

/// The plan of Return at `selection`: `None` lets the widget insert its plain line break.
#[must_use]
pub fn plan_return(text: &str, selection: Range<usize>) -> Option<EditPlan> {
    list::plan_return(text, selection)
}

/// [`plan_return`] in UTF-16 code units.
#[must_use]
pub fn plan_return_utf16(text: &str, selection: &Range<u32>) -> Option<Utf16Plan> {
    plan_return(text, selection_bytes(text, selection)?)?.to_utf16(text)
}

/// The byte offset where the line holding `offset` starts.
fn line_start(text: &str, offset: usize) -> usize {
    // Bytes, not `str::get`: `offset` may sit inside a character (the last byte of a selection).
    let before = text
        .as_bytes()
        .get(..offset.min(text.len()))
        .unwrap_or_default();
    before
        .iter()
        .rposition(|&byte| byte == b'\n')
        .map_or(0, |newline| newline.saturating_add(1))
}

/// The byte offset where the line holding `offset` ends, before its line break.
fn line_end(text: &str, offset: usize) -> usize {
    text.as_bytes()
        .get(offset..)
        .and_then(|after| after.iter().position(|&byte| byte == b'\n'))
        .map_or(text.len(), |newline| offset.saturating_add(newline))
}

/// The start offsets of every line `selection` touches. A selection that ends right after a
/// line break does not touch the line after it.
fn touched_lines(text: &str, selection: &Range<usize>) -> Vec<usize> {
    let last = if selection.end > selection.start {
        line_start(text, selection.end.saturating_sub(1))
    } else {
        line_start(text, selection.start)
    };
    let mut starts = vec![line_start(text, selection.start)];
    while let Some(&current) = starts.last() {
        if current >= last {
            break;
        }
        let next = line_end(text, current).saturating_add(1);
        if next <= current || next > text.len() {
            break;
        }
        starts.push(next);
    }
    starts
}

/// Where `offset` lands after `edits` (ascending, non-overlapping, in the original text). An
/// offset inside a replaced range lands after its replacement, as iOS places the caret after
/// a heading prefix it rewrites.
fn map_offset(edits: &[TextEdit], offset: usize) -> usize {
    let mut added = 0usize;
    let mut removed = 0usize;
    for edit in edits {
        if edit.range.end <= offset {
            added = added.saturating_add(edit.replacement.len());
            removed = removed.saturating_add(edit.range.len());
        } else if edit.range.start < offset {
            return edit
                .range
                .start
                .saturating_add(edit.replacement.len())
                .saturating_add(added)
                .saturating_sub(removed);
        }
    }
    offset.saturating_add(added).saturating_sub(removed)
}

/// A plan from ascending `edits` that keeps the selection on the same characters.
fn plan_keeping_selection(mut edits: Vec<TextEdit>, selection: &Range<usize>) -> Option<EditPlan> {
    if edits.is_empty() {
        return None;
    }
    let selection = map_offset(&edits, selection.start)..map_offset(&edits, selection.end);
    edits.reverse();
    Some(EditPlan { edits, selection })
}

/// Test texts with `|` at the caret, or `[` and `]` around the selection.
#[cfg(test)]
mod marks {
    use std::ops::Range;

    /// `text` without its markers, and the selection they mark.
    pub fn marked(text: &str) -> (String, Range<usize>) {
        if let Some(caret) = text.find('|') {
            return (text.replace('|', ""), caret..caret);
        }
        let start = text.find('[').unwrap();
        let end = text.find(']').unwrap().saturating_sub(1);
        (text.replacen('[', "", 1).replacen(']', "", 1), start..end)
    }

    /// `text` with markers at `selection`.
    pub fn unmarked(text: &str, selection: &Range<usize>) -> String {
        let mut out = text.to_owned();
        if selection.is_empty() {
            out.insert(selection.start, '|');
        } else {
            out.insert(selection.end, ']');
            out.insert(selection.start, '[');
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf16_offsets_round_trip_on_boundaries_only() {
        let text = "a🦀é\nb";
        assert_eq!(byte_to_utf16(text, 0), Some(0));
        assert_eq!(byte_to_utf16(text, 1), Some(1));
        assert_eq!(byte_to_utf16(text, 2), None);
        assert_eq!(byte_to_utf16(text, 5), Some(3));
        assert_eq!(byte_to_utf16(text, 7), Some(4));
        assert_eq!(byte_to_utf16(text, text.len()), Some(6));
        assert_eq!(byte_to_utf16(text, text.len() + 1), None);
        assert_eq!(utf16_to_byte(text, 2), None);
        assert_eq!(utf16_to_byte(text, 3), Some(5));
        assert_eq!(utf16_to_byte(text, 6), Some(text.len()));
        assert_eq!(utf16_to_byte(text, 7), None);
    }

    /// Mobile widgets count UTF-16 code units: plans take and give them, edits in descending
    /// order, the selection in the text after the plan.
    #[test]
    fn edit_plans_count_utf16() {
        let edit = |start, end, replacement: &str| Utf16Edit {
            start,
            end,
            replacement: replacement.to_owned(),
        };

        // 🦀 is two units: Bold inside `**bold**` removes the run, the caret stays in `bold`.
        let text = "🦀 **bold** é";
        let plan = command_utf16(text, &(7..7), Command::Bold).unwrap();
        assert_eq!(plan.edits, [edit(3, 11, "bold")]);
        assert_eq!(plan.selection, 5..5);

        // The wikilink key wraps a CJK selection and selects it again.
        let plan = command_utf16("日本 x", &(0..2), Command::Wikilink).unwrap();
        assert_eq!(plan.edits, [edit(0, 2, "[[日本]]")]);
        assert_eq!(plan.selection, 2..4);

        // Heading after an emoji line.
        let plan = command_utf16("🦀\n🦀", &(5..5), Command::Heading).unwrap();
        assert_eq!(plan.edits, [edit(3, 3, "# ")]);
        assert_eq!(plan.selection, 7..7);

        // Indent over two lines: two edits, descending, the selection keeps its characters.
        let plan = command_utf16("🦀\n🦀\nx", &(0..5), Command::Indent).unwrap();
        assert_eq!(plan.edits, [edit(3, 3, "  "), edit(0, 0, "  ")]);
        assert_eq!(plan.selection, 2..9);

        // Return after an emoji item.
        let plan = plan_return_utf16("- 🦀", &(4..4)).unwrap();
        assert_eq!(plan.edits, [edit(4, 4, "\n- ")]);
        assert_eq!(plan.selection, 7..7);

        // An empty item after an emoji item ends the list.
        let plan = plan_return_utf16("- 🦀\n- ", &(7..7)).unwrap();
        assert_eq!(plan.edits, [edit(5, 7, "")]);
        assert_eq!(plan.selection, 5..5);

        // A caret inside a surrogate pair or past the end is refused, never clamped.
        assert_eq!(command_utf16("🦀", &(1..1), Command::Bold), None);
        assert_eq!(plan_return_utf16("- a", &(4..4)), None);
        // A reversed selection is read start first.
        let (start, end) = (2, 0);
        let plan = command_utf16("ab", &(start..end), Command::Italic).unwrap();
        assert_eq!(plan.edits, [edit(0, 2, "*ab*")]);

        // A byte plan converts the same way, and applying it gives the text the units describe.
        let byte_plan = command("é **x**", 5..5, Command::Bold).unwrap();
        assert_eq!(byte_plan.apply("é **x**").unwrap(), "é x");
        assert_eq!(
            byte_plan.to_utf16("é **x**").unwrap().edits,
            [edit(2, 7, "x")]
        );
    }

    #[test]
    fn touched_lines_stop_before_a_trailing_break() {
        let text = "one\ntwo\nthree";
        assert_eq!(touched_lines(text, &(1..1)), [0]);
        assert_eq!(touched_lines(text, &(1..5)), [0, 4]);
        assert_eq!(touched_lines(text, &(0..4)), [0]);
        assert_eq!(touched_lines(text, &(0..text.len())), [0, 4, 8]);
        assert_eq!(touched_lines("a\n", &(2..2)), [2]);
    }
}
