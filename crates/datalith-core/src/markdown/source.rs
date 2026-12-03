//! Where the parts of a rendered note sit in its source text, so a reader
//! can act on the source: check a task off, flip a boolean property, or
//! keep its place when switching between reading and editing.
//!
//! The offsets are bytes of the original text. The rendered document is
//! parsed from a rewritten body (wiki links converted, quote depths
//! normalized), which keeps its blocks and tasks in the same order: the
//! n-th block or task rendered is the n-th found here.

use std::ops::Range;

use pulldown_cmark::{Event, Options, Parser};

/// Where the body starts, after the frontmatter the renderer shows as
/// properties.
#[must_use]
pub fn body_start(text: &str) -> usize {
    if !text.starts_with("---") {
        return 0;
    }
    text.get(3..)
        .and_then(|rest| rest.find("\n---"))
        .map_or(0, |end| end.saturating_add(7))
}

fn events(text: &str) -> (usize, impl Iterator<Item = (Event<'_>, Range<usize>)>) {
    let start = body_start(text);
    let body = text.get(start..).unwrap_or_default();
    let mut options = Options::empty();
    options.insert(Options::ENABLE_STRIKETHROUGH);
    options.insert(Options::ENABLE_TABLES);
    options.insert(Options::ENABLE_TASKLISTS);
    (start, Parser::new_ext(body, options).into_offset_iter())
}

/// The start of each top-level block of the body, in rendering order.
#[must_use]
pub fn block_starts(text: &str) -> Vec<usize> {
    let (start, events) = events(text);
    let mut depth = 0usize;
    let mut starts = Vec::new();
    for (event, range) in events {
        match event {
            Event::Start(_) => {
                if depth == 0 {
                    starts.push(start.saturating_add(range.start));
                }
                depth = depth.saturating_add(1);
            }
            Event::End(_) => depth = depth.saturating_sub(1),
            Event::Rule if depth == 0 => starts.push(start.saturating_add(range.start)),
            _ => {}
        }
    }
    starts
}

/// The index of the top-level block holding byte `offset`, or the last one
/// before it.
#[must_use]
pub fn block_at(text: &str, offset: usize) -> Option<usize> {
    let starts = block_starts(text);
    starts
        .iter()
        .rposition(|&start| start <= offset)
        .or_else(|| (!starts.is_empty()).then_some(0))
}

/// A task's checkbox in the source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskMarker {
    /// The character between the brackets: a space or an `x`.
    pub mark: Range<usize>,
    pub checked: bool,
}

/// Every task checkbox of the body, in rendering order.
#[must_use]
pub fn task_markers(text: &str) -> Vec<TaskMarker> {
    let (start, events) = events(text);
    events
        .filter_map(|(event, range)| {
            let Event::TaskListMarker(checked) = event else {
                return None;
            };
            let open = start.saturating_add(range.start);
            let open = open.saturating_add(text.get(open..)?.find('[')?);
            let mark = open.saturating_add(1)..open.saturating_add(2);
            Some(TaskMarker { mark, checked })
        })
        .collect()
}

/// The edit that checks task `index` off, or back on, when it is still
/// `checked` as rendered: the range to replace and its replacement.
#[must_use]
pub fn toggle_task(
    text: &str,
    index: usize,
    checked: bool,
) -> Option<(Range<usize>, &'static str)> {
    let marker = task_markers(text).into_iter().nth(index)?;
    (marker.checked == checked).then_some((marker.mark, if checked { " " } else { "x" }))
}

/// The edit that checks the task whose mark (the character between the brackets) starts at
/// byte `mark` off, or back on, when it is still `checked` as rendered.
///
/// A reader that names a task
/// by where its marker sits never toggles another one, even when it shows fewer checkboxes than
/// the source holds (a loose list's items).
#[must_use]
pub fn toggle_task_at(
    text: &str,
    mark: usize,
    checked: bool,
) -> Option<(Range<usize>, &'static str)> {
    let marker = task_markers(text)
        .into_iter()
        .find(|marker| marker.mark.start == mark)?;
    (marker.checked == checked).then_some((marker.mark, if checked { " " } else { "x" }))
}

/// The edit that flips the boolean property `key`, written on one line of
/// the frontmatter as `key: true` or `key: false`.
#[must_use]
pub fn toggle_boolean_property(text: &str, key: &str) -> Option<(Range<usize>, &'static str)> {
    let end = body_start(text);
    if end == 0 {
        return None;
    }
    let mut offset = 0usize;
    for line in text.get(..end)?.split_inclusive('\n') {
        let at = offset;
        offset = offset.saturating_add(line.len());
        let Some(rest) = line.strip_prefix(key) else {
            continue;
        };
        let Some(value) = rest.strip_prefix(':') else {
            continue;
        };
        let trimmed = value.trim_start();
        let start = at
            .saturating_add(key.len())
            .saturating_add(1)
            .saturating_add(value.len().saturating_sub(trimmed.len()));
        let word = trimmed.trim_end();
        let replacement = match word {
            "true" => "false",
            "false" => "true",
            _ => return None,
        };
        return Some((start..start.saturating_add(word.len()), replacement));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apply(text: &str, edit: (Range<usize>, &str)) -> String {
        let mut text = text.to_owned();
        text.replace_range(edit.0, edit.1);
        text
    }

    #[test]
    fn the_body_starts_after_the_frontmatter() {
        assert_eq!(body_start("plain"), 0);
        let text = "---\na: 1\n---\nBody";
        assert_eq!(text.get(body_start(text)..), Some("\nBody"));
    }

    #[test]
    fn blocks_are_found_in_rendering_order() {
        let text = "---\na: 1\n---\n# Title\n\nPara [[link]]\n\n- a\n- b\n\n---\n\n> quote";
        let starts = block_starts(text);
        let firsts: Vec<_> = starts
            .iter()
            .map(|&s| text.get(s..s.saturating_add(2)).unwrap_or_default())
            .collect();
        assert_eq!(firsts, ["# ", "Pa", "- ", "--", "> "]);
        let paragraph = text.find("[[").unwrap_or_default();
        assert_eq!(block_at(text, paragraph), Some(1));
        assert_eq!(block_at(text, 0), Some(0));
    }

    #[test]
    fn a_task_is_checked_off_and_back_on_in_the_source() {
        let text = "---\ndone: [x]\n---\n- [ ] one\n  - [x] two\n\n```\n- [ ] code\n```\n";
        let checked: Vec<_> = task_markers(text).iter().map(|m| m.checked).collect();
        assert_eq!(checked, [false, true]);
        let once = apply(text, toggle_task(text, 0, false).expect("first"));
        assert!(once.contains("- [x] one"));
        let twice = apply(&once, toggle_task(&once, 1, true).expect("second"));
        assert!(twice.contains("  - [ ] two"));
        assert!(twice.contains("- [ ] code"));
        // A task changed since it was rendered is left alone.
        assert_eq!(toggle_task(text, 0, true), None);
        assert_eq!(toggle_task(text, 5, false), None);
    }

    #[test]
    fn a_task_is_toggled_by_where_its_marker_sits() {
        let text = "- [ ] one\n\n- [ ] two\n\n## Work\n\n- [ ] three\n";
        let three = text.find("[ ] three").expect("three").saturating_add(1);
        let once = apply(text, toggle_task_at(text, three, false).expect("three"));
        assert!(once.contains("- [x] three") && once.contains("- [ ] one"));
        // Not a marker, or no longer as rendered: left alone.
        assert_eq!(toggle_task_at(text, three.saturating_add(1), false), None);
        assert_eq!(toggle_task_at(text, three, true), None);
    }

    #[test]
    fn a_boolean_property_flips_in_the_frontmatter() {
        let text = "---\ntitle: x\npublished:  true \n---\npublished: false";
        let flipped = apply(
            text,
            toggle_boolean_property(text, "published").expect("edit"),
        );
        assert_eq!(
            flipped,
            "---\ntitle: x\npublished:  false \n---\npublished: false"
        );
        assert_eq!(toggle_boolean_property(text, "title"), None);
        assert_eq!(
            toggle_boolean_property("published: true", "published"),
            None
        );
    }
}
