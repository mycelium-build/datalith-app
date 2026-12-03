//! Line commands: Return in a list, line prefixes (heading, task) and indent or outdent.
//!
//! The list rules are ported from `feat/mobile-gpui` (`datalith-ui/src/editors/markdown/mod.rs`,
//! the behaviour accepted on GPUI). The desktop does not call them: its Return is the editor's
//! plain line break and its Tab is gpui-kit's.

use std::ops::Range;

use super::{EditPlan, TextEdit};

/// The prefix the Task key adds or removes.
pub const TASK_PREFIX: &str = "- [ ] ";

/// The heading levels the Heading key cycles through before it removes the heading.
pub const MAX_HEADING_CYCLE: usize = 3;

/// What Indent adds to a line that is not a list item under another one, and the most Outdent
/// removes from such a line: two spaces, the desktop editor's tab size.
pub const INDENT: &str = "  ";

/// The edit Return makes at byte offset `cursor` when its line is a list item.
///
/// It is the range to replace and its replacement. A task continues unchecked and a numbered item with the next
/// number. An empty nested item steps out to its parent's level; an empty item at the top
/// level ends the list (architecture §11, decision 6).
#[must_use]
pub fn list_continuation(text: &str, cursor: usize) -> Option<(Range<usize>, String)> {
    let start = super::line_start(text, cursor);
    text.get(..cursor)?;
    let end = super::line_end(text, cursor);
    let line = text.get(start..end)?;
    let (prefix, next) = list_prefix(line)?;
    if cursor < start.saturating_add(prefix) {
        return None;
    }
    if line.get(prefix..)?.trim().is_empty() {
        let parent = parent_item(text.get(..start)?, indent_of(line));
        Some((start..end, parent.unwrap_or_default()))
    } else {
        Some((cursor..cursor, format!("\n{next}")))
    }
}

/// [`list_continuation`] as a plan with the caret after the replacement. `None` when the
/// selection is not a caret or its line is not a list item.
#[must_use]
pub fn plan_return(text: &str, selection: Range<usize>) -> Option<EditPlan> {
    if !selection.is_empty() {
        return None;
    }
    let (range, replacement) = list_continuation(text, selection.start)?;
    let caret = range.start.saturating_add(replacement.len());
    Some(EditPlan::single(range, replacement, caret..caret))
}

/// The prefix of the item that follows the nearest list item above, in `above`, indented less
/// than `indent` bytes: the parent of a nested item.
#[must_use]
pub fn parent_item(above: &str, indent: usize) -> Option<String> {
    if indent == 0 {
        return None;
    }
    above.lines().rev().find_map(|line| {
        (indent_of(line) < indent)
            .then(|| list_prefix(line).map(|(_, next)| next))
            .flatten()
    })
}

/// The length of a list item's prefix (indent, marker, checkbox) and the prefix of the item
/// that follows it.
#[must_use]
pub fn list_prefix(line: &str) -> Option<(usize, String)> {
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
#[must_use]
pub fn numbered(body: &str) -> Option<(String, &str)> {
    let rest = body.trim_start_matches(|c: char| c.is_ascii_digit());
    let number: u32 = body.strip_suffix(rest)?.parse().ok()?;
    let delimiter = rest.chars().next().filter(|c| matches!(c, '.' | ')'))?;
    let rest = rest.strip_prefix(delimiter)?.strip_prefix(' ')?;
    Some((format!("{}{delimiter} ", number.saturating_add(1)), rest))
}

/// The bytes of leading spaces and tabs.
fn indent_of(line: &str) -> usize {
    line.len()
        .saturating_sub(line.trim_start_matches([' ', '\t']).len())
}

/// Adds `prefix` at the start of the line holding the selection's start, or removes it when
/// the line already starts with it, keeping the selection on the same characters.
#[must_use]
pub fn toggle_line_prefix(text: &str, selection: Range<usize>, prefix: &str) -> Option<EditPlan> {
    text.get(selection.clone())?;
    let start = super::line_start(text, selection.start);
    let end = start.saturating_add(prefix.len());
    let edit = if text.get(start..end) == Some(prefix) {
        TextEdit {
            range: start..end,
            replacement: String::new(),
        }
    } else {
        TextEdit {
            range: start..start,
            replacement: prefix.to_owned(),
        }
    };
    super::plan_keeping_selection(vec![edit], &selection)
}

/// The Task key: turns the line into a task, or a task back into what it was.
///
/// A plain line becomes a task (`- [ ] `, after its indent), a list item gains a checkbox after
/// its marker (`- item` becomes `- [ ] item`, never `- [ ] - item`), and a task loses its checkbox
/// and stays a list item (`- [x] item` becomes `- item`). The selection keeps its characters.
#[must_use]
pub fn toggle_task(text: &str, selection: Range<usize>) -> Option<EditPlan> {
    text.get(selection.clone())?;
    let start = super::line_start(text, selection.start);
    let line = text.get(start..super::line_end(text, start))?;
    let indent = indent_of(line);
    let body = line.get(indent..)?;
    let marker = ["- ", "* ", "+ "]
        .iter()
        .find(|marker| body.starts_with(**marker))
        .map(|marker| marker.len())
        .or_else(|| {
            let (_, rest) = numbered(body)?;
            Some(body.len().saturating_sub(rest.len()))
        });
    let edit = if let Some(marker) = marker {
        let at = start.saturating_add(indent).saturating_add(marker);
        let rest = body.get(marker..)?;
        // `[ ] ` before the item's text, or a bare `[ ]` ending the line.
        let checkbox = ["[ ] ", "[x] ", "[X] ", "[ ]", "[x]", "[X]"]
            .iter()
            .find(|checkbox| {
                rest.strip_prefix(**checkbox)
                    .is_some_and(|after| checkbox.ends_with(' ') || after.is_empty())
            })
            .map(|checkbox| checkbox.len());
        checkbox.map_or_else(
            || TextEdit {
                range: at..at,
                replacement: "[ ] ".to_owned(),
            },
            |width| TextEdit {
                range: at..at.saturating_add(width),
                replacement: String::new(),
            },
        )
    } else {
        let at = start.saturating_add(indent);
        TextEdit {
            range: at..at,
            replacement: TASK_PREFIX.to_owned(),
        }
    };
    super::plan_keeping_selection(vec![edit], &selection)
}

/// The Heading key (iOS rule): no heading becomes `# `, `# ` becomes `## `, `## ` becomes
/// `### `, and `### ` or deeper loses its heading. The selection keeps its characters.
#[must_use]
pub fn cycle_heading(text: &str, selection: Range<usize>) -> Option<EditPlan> {
    text.get(selection.clone())?;
    let start = super::line_start(text, selection.start);
    let line = text.get(start..super::line_end(text, start))?;
    let hashes = line
        .len()
        .saturating_sub(line.trim_start_matches('#').len());
    let level = if hashes > 0 && line.get(hashes..)?.starts_with(' ') {
        hashes
    } else {
        0
    };
    let old = if level > 0 {
        level.saturating_add(1)
    } else {
        0
    };
    let replacement = if level >= MAX_HEADING_CYCLE {
        String::new()
    } else {
        format!("{} ", "#".repeat(level.saturating_add(1)))
    };
    let edit = TextEdit {
        range: start..start.saturating_add(old),
        replacement,
    };
    super::plan_keeping_selection(vec![edit], &selection)
}

/// Indent every line the selection touches.
///
/// A list item that follows a sibling item at its level moves under that sibling (by the
/// sibling's marker width, so `1. ` gives three spaces); any other line gets [`INDENT`]. The
/// selected lines below a selected list item and indented more (its children) move with it, by
/// the same width, so they keep their level under it. An ordered item that moves continues the
/// ordered list it joins, or starts it at `1.`: Markdown reads an indented `2.` under an item's
/// text as that text, never as a nested list.
#[must_use]
pub fn indent(text: &str, selection: Range<usize>) -> Option<EditPlan> {
    text.get(selection.clone())?;
    let mut subtrees = Subtrees::default();
    let mut moved = Moved::new(text, &selection);
    let mut edits = Vec::new();
    for start in super::touched_lines(text, &selection) {
        let line = text
            .get(start..super::line_end(text, start))
            .unwrap_or_default();
        let child = subtrees.shift_of(line);
        let width = child.unwrap_or_else(|| {
            text.get(..start)
                .and_then(|above| sibling_content_offset(above, line))
                .unwrap_or(INDENT.len())
        });
        subtrees.enter(line, width);
        let number = child
            .is_none()
            .then(|| moved.number_at(line, indent_of(line).saturating_add(width), true))
            .flatten();
        moved.push(line, &" ".repeat(width), 0, number.clone());
        edits.push(TextEdit {
            range: start..start,
            replacement: " ".repeat(width),
        });
        edits.extend(renumber(start, number));
    }
    super::plan_keeping_selection(edits, &selection)
}

/// Outdent every line the selection touches.
///
/// A nested list item moves to its parent's level; any other line loses one tab or up to
/// [`INDENT`]'s spaces. The selected lines below a selected list item and indented more (its
/// children) move back as far as it does. An ordered item that moves out continues the ordered
/// list it joins. `None` when no line is indented.
#[must_use]
pub fn outdent(text: &str, selection: Range<usize>) -> Option<EditPlan> {
    text.get(selection.clone())?;
    let mut subtrees = Subtrees::default();
    let mut moved = Moved::new(text, &selection);
    let mut edits = Vec::new();
    for start in super::touched_lines(text, &selection) {
        let Some(line) = text.get(start..super::line_end(text, start)) else {
            continue;
        };
        let indent = indent_of(line);
        let child = subtrees.shift_of(line);
        let remove = child.map_or_else(
            || {
                let parent =
                    list_prefix(line).and_then(|_| parent_indent(text.get(..start)?, indent));
                parent.map_or_else(
                    || {
                        if line.starts_with('\t') {
                            1
                        } else {
                            line.bytes()
                                .take(INDENT.len())
                                .take_while(|&byte| byte == b' ')
                                .count()
                        }
                    },
                    |parent| indent.saturating_sub(parent),
                )
            },
            // A child never loses more than its indent.
            |shift| shift.min(indent),
        );
        subtrees.enter(line, remove);
        let number = (child.is_none() && remove > 0)
            .then(|| moved.number_at(line, indent.saturating_sub(remove), false))
            .flatten();
        moved.push(line, "", remove, number.clone());
        if remove > 0 {
            edits.push(TextEdit {
                range: start..start.saturating_add(remove),
                replacement: String::new(),
            });
        }
        edits.extend(renumber(start, number));
    }
    super::plan_keeping_selection(edits, &selection)
}

/// The edit that gives the line at `start` its new `number`, if it takes one.
fn renumber(start: usize, number: Option<(Range<usize>, u32)>) -> Option<TextEdit> {
    let (digits, number) = number?;
    Some(TextEdit {
        range: start.saturating_add(digits.start)..start.saturating_add(digits.end),
        replacement: number.to_string(),
    })
}

/// The touched lines as they read once moved: where an ordered item that moves finds its
/// siblings.
struct Moved<'a> {
    /// The text above the first touched line, as it is.
    above: &'a str,
    /// The touched lines handled so far, as they read after the plan.
    lines: Vec<String>,
}

impl<'a> Moved<'a> {
    fn new(text: &'a str, selection: &Range<usize>) -> Self {
        let first = super::line_start(text, selection.start);
        Self {
            above: text.get(..first).unwrap_or_default(),
            lines: Vec::new(),
        }
    }

    /// Records `line` as it reads after the plan: `prefix` added, `removed` bytes taken from its
    /// start, its number replaced.
    fn push(
        &mut self,
        line: &str,
        prefix: &str,
        removed: usize,
        number: Option<(Range<usize>, u32)>,
    ) {
        let mut out = line.to_owned();
        if let Some((digits, number)) = number
            && out.get(digits.clone()).is_some()
        {
            out.replace_range(digits, &number.to_string());
        }
        let rest = out.get(removed.min(out.len())..).unwrap_or_default();
        self.lines.push(format!("{prefix}{rest}"));
    }

    /// The number the ordered item `line` takes once at `indent`, with the range of its digits
    /// in `line`: one more than an ordered sibling at that indent above; `1` as the first item
    /// under its parent when it `nests` (an item above, shallower). `None` when it keeps its
    /// number.
    fn number_at(&self, line: &str, indent: usize, nests: bool) -> Option<(Range<usize>, u32)> {
        let (digits, current) = ordinal(line)?;
        let nearest = self
            .lines
            .iter()
            .rev()
            .map(String::as_str)
            .chain(self.above.lines().rev())
            .find(|above| indent_of(above) <= indent && list_prefix(above).is_some());
        let number = match nearest {
            Some(sibling) if indent_of(sibling) == indent => ordinal(sibling)?.1.saturating_add(1),
            Some(_) if nests => 1,
            _ => return None,
        };
        (number != current).then_some((digits, number))
    }
}

/// An ordered item's number, and the range of its digits in `line`.
fn ordinal(line: &str) -> Option<(Range<usize>, u32)> {
    let indent = indent_of(line);
    let body = line.get(indent..)?;
    numbered(body)?;
    let digits = body
        .len()
        .saturating_sub(body.trim_start_matches(|c: char| c.is_ascii_digit()).len());
    let number = body.get(..digits)?.parse().ok()?;
    Some((indent..indent.saturating_add(digits), number))
}

/// The selected list items whose children are still being read, outermost first: each item's
/// indent and how far it moves. The lines below an item indented more than it are its children
/// and move as far; a blank line neither moves the list on nor ends it.
#[derive(Default)]
struct Subtrees(Vec<(usize, usize)>);

impl Subtrees {
    /// How far `line` moves as a child of an item above, or `None` when it starts a subtree of
    /// its own. Items it is not a child of are dropped.
    fn shift_of(&mut self, line: &str) -> Option<usize> {
        if line.trim().is_empty() {
            return self.0.last().map(|&(_, shift)| shift);
        }
        let indent = indent_of(line);
        while self.0.last().is_some_and(|&(parent, _)| parent >= indent) {
            self.0.pop();
        }
        self.0.last().map(|&(_, shift)| shift)
    }

    /// Records `line`, moved by `shift`: a list item that moves starts a subtree.
    fn enter(&mut self, line: &str, shift: usize) {
        if shift > 0 && list_prefix(line).is_some() {
            self.0.push((indent_of(line), shift));
        }
    }
}

/// The indent of the nearest list item above indented less than `indent` bytes.
fn parent_indent(above: &str, indent: usize) -> Option<usize> {
    above.lines().rev().find_map(|line| {
        let depth = indent_of(line);
        (depth < indent && list_prefix(line).is_some()).then_some(depth)
    })
}

/// When `line` is a list item and the nearest list item above at its indent or less is at the
/// same indent, the bytes from that sibling's marker to its text: the indent that nests `line`
/// under it.
fn sibling_content_offset(above: &str, line: &str) -> Option<usize> {
    list_prefix(line)?;
    let indent = indent_of(line);
    let sibling = above
        .lines()
        .rev()
        .find(|candidate| indent_of(candidate) <= indent && list_prefix(candidate).is_some())?;
    if indent_of(sibling) != indent {
        return None;
    }
    let body = sibling.get(indent..)?;
    let marker = ["- ", "* ", "+ "]
        .iter()
        .find(|marker| body.starts_with(**marker))
        .map(|marker| marker.len())
        .or_else(|| {
            let (_, rest) = numbered(body)?;
            Some(body.len().saturating_sub(rest.len()))
        })?;
    Some(marker)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::markdown::edit::marks::{marked, unmarked};

    /// The text and cursor after Return at `cursor`, when a list handles it.
    fn enter(text: &str, cursor: usize) -> Option<(String, usize)> {
        let plan = plan_return(text, cursor..cursor)?;
        Some((plan.apply(text)?, plan.selection.start))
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
        // Return in the middle of an item splits it into two items.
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
    fn enter_elsewhere_is_left_to_the_editor() {
        assert_eq!(enter("plain text", 5), None);
        assert_eq!(enter("---", 3), None);
        assert_eq!(enter("-not a list", 4), None);
        assert_eq!(enter("2024 was long", 4), None);
        // Before the marker ends, Return pushes the item down as it is.
        assert_eq!(enter("- item", 0), None);
        // A selection is replaced by the widget's own line break.
        assert_eq!(plan_return("- item", 2..4), None);
    }

    /// Return in a list (architecture §11, decision 6): text with `|` as the caret, and the
    /// result with the caret, or `None` when the widget inserts its plain line break.
    #[test]
    fn list_continuation_table() {
        let table: &[(&str, Option<&str>)] = &[
            ("- milk|", Some("- milk\n- |")),
            ("* milk|", Some("* milk\n* |")),
            ("+ milk|", Some("+ milk\n+ |")),
            ("- [ ] milk|", Some("- [ ] milk\n- [ ] |")),
            ("- [X] milk|", Some("- [X] milk\n- [ ] |")),
            ("1. one|", Some("1. one\n2. |")),
            ("1) one|", Some("1) one\n2) |")),
            ("99. n|", Some("99. n\n100. |")),
            ("  - nested|", Some("  - nested\n  - |")),
            ("\t- tab|", Some("\t- tab\n\t- |")),
            ("- 🦀|", Some("- 🦀\n- |")),
            ("- sp|lit", Some("- sp\n- |lit")),
            // An empty item at the top level ends the list.
            ("- a\n- |", Some("- a\n|")),
            ("- a\n- [ ] |", Some("- a\n|")),
            ("1. a\n2. |", Some("1. a\n|")),
            // An empty nested item steps out one level.
            ("- a\n  - |", Some("- a\n- |")),
            ("1. a\n   - [ ] |", Some("1. a\n2. |")),
            ("- a\n  - b\n    - |", Some("- a\n  - b\n  - |")),
            // Elsewhere the widget breaks the line.
            ("plain|", None),
            ("-not|", None),
            ("2024| was", None),
            ("|- item", None),
            ("-| item", None),
            ("# Heading|", None),
        ];
        for (before, after) in table {
            let caret = before.find('|').unwrap();
            let text = before.replace('|', "");
            let result = plan_return(&text, caret..caret).map(|plan| {
                let mut out = plan.apply(&text).unwrap();
                out.insert(plan.selection.start, '|');
                out
            });
            assert_eq!(result.as_deref(), *after, "{before:?}");
        }
    }

    /// Task, Heading, Indent and Outdent: text with `[` `]` around the selection (or `|` as the
    /// caret), and the result, or `None` when the command changes nothing.
    #[test]
    fn line_prefix_and_indent_table() {
        type Command = fn(&str, Range<usize>) -> Option<EditPlan>;
        let task: Command = toggle_task;
        let table: &[(&str, Command, &str, Option<&str>)] = &[
            // A plain line becomes a task, a list item gains a checkbox, and a task loses it and
            // stays a list item: never `- [ ] - item`.
            ("task", task, "it|em", Some("- [ ] it|em")),
            ("task", task, "  it|em", Some("  - [ ] it|em")),
            ("task", task, "- it|em", Some("- [ ] it|em")),
            ("task", task, "* it|em", Some("* [ ] it|em")),
            ("task", task, "  - it|em", Some("  - [ ] it|em")),
            ("task", task, "1. it|em", Some("1. [ ] it|em")),
            ("task", task, "- |", Some("- [ ] |")),
            ("task", task, "- 🦀|", Some("- [ ] 🦀|")),
            ("task", task, "- [ ] it|em", Some("- it|em")),
            ("task", task, "- [x] it|em", Some("- it|em")),
            ("task", task, "  - [X] it|em", Some("  - it|em")),
            ("task", task, "3. [ ] it|em", Some("3. it|em")),
            ("task", task, "- [ ]|", Some("- |")),
            ("task", task, "- [ |] item", Some("- |item")),
            ("task", task, "a\nb|", Some("a\n- [ ] b|")),
            ("task", task, "[it]em", Some("- [ ] [it]em")),
            ("task", task, "-not|", Some("- [ ] -not|")),
            ("heading", cycle_heading, "Ti|tle", Some("# Ti|tle")),
            ("heading", cycle_heading, "# Ti|tle", Some("## Ti|tle")),
            ("heading", cycle_heading, "## Ti|tle", Some("### Ti|tle")),
            ("heading", cycle_heading, "### Ti|tle", Some("Ti|tle")),
            ("heading", cycle_heading, "#### Ti|tle", Some("Ti|tle")),
            ("heading", cycle_heading, "#|tag", Some("# #|tag")),
            ("heading", cycle_heading, "#| Title", Some("## |Title")),
            ("heading", cycle_heading, "|", Some("# |")),
            ("heading", cycle_heading, "one\n[two]", Some("one\n# [two]")),
            ("indent", indent, "pl|ain", Some("  pl|ain")),
            ("indent", indent, "- a|", Some("  - a|")),
            ("indent", indent, "- a\n- b|", Some("- a\n  - b|")),
            // An ordered item nested as the first under its parent is `1.`; one that joins an
            // ordered list continues it; Outdent continues the list it moves back to.
            ("indent", indent, "1. a\n2. b|", Some("1. a\n   1. b|")),
            ("indent", indent, "10. a\n11. b|", Some("10. a\n    1. b|")),
            ("indent", indent, "|2. b", Some("  |2. b")),
            (
                "indent",
                indent,
                "1. a\n   1. x\n2. b|",
                Some("1. a\n   1. x\n   2. b|"),
            ),
            (
                "indent",
                indent,
                "- a\n  - x\n- b|",
                Some("- a\n  - x\n  - b|"),
            ),
            (
                "indent",
                indent,
                "1. a\n[2. b\n3. c]",
                Some("1. a\n   [1. b\n   2. c]"),
            ),
            ("outdent", outdent, "1. a\n   1. b|", Some("1. a\n2. b|")),
            ("outdent", outdent, "- a\n  1. b|", Some("- a\n1. b|")),
            (
                "outdent",
                outdent,
                "1. a\n   1. x\n   2. b|",
                Some("1. a\n   1. x\n2. b|"),
            ),
            (
                "indent",
                indent,
                "- a\n  - b\n  - c|",
                Some("- a\n  - b\n    - c|"),
            ),
            ("indent", indent, "[a\nb]\nc", Some("  [a\n  b]\nc")),
            ("indent", indent, "[a\n]b", Some("  [a\n]b")),
            ("outdent", outdent, "- a\n  - b|", Some("- a\n- b|")),
            ("outdent", outdent, "1. a\n   - b|", Some("1. a\n- b|")),
            (
                "outdent",
                outdent,
                "- a\n  - b\n    - c|",
                Some("- a\n  - b\n  - c|"),
            ),
            ("outdent", outdent, "    te|xt", Some("  te|xt")),
            ("outdent", outdent, " |x", Some("|x")),
            ("outdent", outdent, "\tx|", Some("x|")),
            ("outdent", outdent, "  [a\n  b]", Some("[a\nb]")),
            ("outdent", outdent, "pl|ain", None),
            ("outdent", outdent, "[a\nb]", None),
        ];
        for (name, command, before, after) in table {
            let (text, selection) = marked(before);
            let result = command(&text, selection).map(|plan| {
                let out = plan.apply(&text).unwrap();
                unmarked(&out, &plan.selection)
            });
            assert_eq!(result.as_deref(), *after, "{name} {before:?}");
        }
    }

    #[test]
    fn a_line_prefix_is_added_at_the_line_start_and_removed_when_present() {
        let add = toggle_line_prefix("first\nsecond line", 9..9, "# ").unwrap();
        assert_eq!(
            add.apply("first\nsecond line").unwrap(),
            "first\n# second line"
        );
        assert_eq!(add.selection, 11..11);

        let remove = toggle_line_prefix("first\n# second line", 11..11, "# ").unwrap();
        assert_eq!(
            remove.apply("first\n# second line").unwrap(),
            "first\nsecond line"
        );
        assert_eq!(remove.selection, 9..9);

        let start = toggle_line_prefix("- [ ] task", 2..2, TASK_PREFIX).unwrap();
        assert_eq!(start.selection, 0..0);
    }
}
