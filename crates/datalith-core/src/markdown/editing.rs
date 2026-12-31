//! Source-level Markdown edits. Offsets in this module are UTF-8 bytes.
use std::ops::Range;

mod find;
pub use find::{literal_matches, replace_all_literals};

mod panel;
pub use panel::{NoteAction, active_note_actions, apply_note_action, continue_list_in_context};

/// Edited Markdown with the selection in the new source.
pub struct EditorChange {
    pub source: String,
    pub start: usize,
    pub end: usize,
}

/// Replace a source range and select a span relative to the inserted text.
#[must_use]
pub fn replace(
    mut source: String,
    range: Range<usize>,
    value: &str,
    inner: Range<usize>,
) -> Option<EditorChange> {
    source.get(range.clone())?;
    value.get(..inner.start)?;
    value.get(..inner.end)?;
    let start = range.start.checked_add(inner.start)?;
    let end = range.start.checked_add(inner.end)?;
    source.replace_range(range, value);
    Some(EditorChange { source, start, end })
}

/// Revalidate against parser events, so literal examples in code cannot be edited.
#[must_use]
pub fn toggle_checkbox(mut source: String, offset: usize) -> Option<String> {
    if !super::positioned_note(&source)
        .positions
        .markers
        .contains(&Some(offset))
    {
        return None;
    }
    let pos = offset.checked_add(1)?;
    let replacement = match source.as_bytes().get(pos)? {
        b'x' | b'X' => " ",
        b' ' => "x",
        _ => return None,
    };
    source.replace_range(pos..pos.checked_add(1)?, replacement);
    Some(source)
}

/// The text replacing `selected`, and the range of its inner text.
#[must_use]
pub fn toggle_wrap(selected: &str, open: &str, close: &str) -> (String, std::ops::Range<usize>) {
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

pub const MIN_QUERY_CHARS: usize = 3;
pub const MAX_SUGGESTIONS: usize = 16;

pub struct WikiLink {
    pub query: String,
    pub replace_start: usize,
    pub replace_end: usize,
}

#[must_use]
pub fn wiki_link_at(before: &str, after: &str, line_start: usize) -> Option<WikiLink> {
    let offset = line_start.checked_add(before.len())?;
    let open_index = before.rfind("[[")?;
    let query = before.get(open_index.saturating_add(2)..)?;

    // A closed link or a link that already points at an anchor or label is not being edited any more.
    if query.contains("]]") || query.contains(['|', '#']) {
        return None;
    }

    let replace_start = line_start.checked_add(open_index)?;
    let replace_end = if after.starts_with("]]") {
        offset.saturating_add(2)
    } else {
        offset
    };

    Some(WikiLink {
        query: query.trim().to_string(),
        replace_start,
        replace_end,
    })
}

/// A replacement for Return on a list item. Let the Markdown parser exclude
/// code blocks, frontmatter and horizontal rules before copying source syntax.
#[must_use]
pub fn continue_list(source: &str, cursor: usize) -> Option<(Range<usize>, String)> {
    use pulldown_cmark::{Event, Parser, Tag};
    let prefix = source.get(..cursor)?;
    let line = prefix.rsplit('\n').next()?;
    let text = line.trim_start_matches([' ', '\t', '>']);
    let marker = cursor.checked_sub(text.len())?;
    let split = text.find([' ', '\t'])?;
    let bullet = text.get(..split)?;
    let next = match bullet {
        "-" | "+" | "*" => bullet.to_owned(),
        _ => {
            let digits = bullet.strip_suffix(['.', ')'])?;
            let number = digits.parse::<u64>().ok()?.checked_add(1)?;
            let delimiter = bullet.chars().next_back()?;
            format!("{number}{delimiter}")
        }
    };
    let (_, body) = super::extract_frontmatter(source);
    let at = marker.checked_sub(source.len().checked_sub(body.len())?)?;
    if !Parser::new(&body)
        .into_offset_iter()
        .take_while(|(_, r)| r.start <= at)
        .any(|(event, range)| {
            matches!(event, Event::Start(Tag::Item))
                && body
                    .get(range.start..at)
                    .is_some_and(|s| s.trim_matches([' ', '\t']).is_empty())
        })
    {
        return None;
    }
    let rest = text.get(split..)?;
    let content = rest.trim_start_matches([' ', '\t']);
    let spaces = rest.strip_suffix(content)?;
    let mut checkbox = String::new();
    let mut item = content;
    if matches!(content.get(..3), Some("[ ]" | "[x]" | "[X]"))
        && let Some(tail) = content.get(3..)
        && (tail.is_empty() || tail.starts_with([' ', '\t']))
    {
        item = tail.trim_start_matches([' ', '\t']);
        checkbox = format!("[ ]{}", tail.strip_suffix(item)?);
    }
    let after = source.get(cursor..)?.split('\n').next()?;
    if item.trim().is_empty() && after.trim().is_empty() {
        return Some((marker..cursor, String::new()));
    }
    let eol = if after.ends_with('\r')
        || (!source.get(cursor..)?.contains('\n') && prefix.strip_suffix(line)?.ends_with("\r\n"))
    {
        "\r\n"
    } else {
        "\n"
    };
    let indent = line.strip_suffix(text)?;
    Some((
        cursor..cursor,
        format!("{eol}{indent}{next}{spaces}{checkbox}"),
    ))
}

struct Row<'a> {
    start: usize,
    end: usize,
    prefix: &'a str,
    width: usize,
    parent: Option<usize>,
    previous: Option<usize>,
}

fn rows(source: &str) -> Vec<Row<'_>> {
    use pulldown_cmark::{Event, Parser, Tag, TagEnd};
    let (_, body) = super::extract_frontmatter(source);
    let offset = source.len().saturating_sub(body.len());
    let mut rows = Vec::new();
    let mut lists = Vec::<Option<usize>>::new();
    for (event, range) in Parser::new(&body).into_offset_iter() {
        match event {
            Event::Start(Tag::List(_)) => lists.push(None),
            Event::End(TagEnd::List(_)) => {
                lists.pop();
            }
            Event::Start(Tag::Item) => {
                let marker = offset.saturating_add(range.start);
                // A tab can make the parser include the previous newline.
                let marker = marker.saturating_add(source.get(marker..).map_or(0, |s| {
                    s.len()
                        .saturating_sub(s.trim_start_matches(['\r', '\n']).len())
                }));
                let start = source
                    .get(..marker)
                    .and_then(|s| s.rfind('\n'))
                    .map_or(0, |i| i.saturating_add(1));
                let line = source
                    .get(start..)
                    .and_then(|s| s.split('\n').next())
                    .unwrap_or_default();
                let content = line.trim_start_matches([' ', '\t', '>']);
                let prefix = line.strip_suffix(content).unwrap_or_default();
                let width = content
                    .find([' ', '\t', '\r'])
                    .unwrap_or(content.len())
                    .saturating_add(1);
                let parent = lists.iter().rev().nth(1).copied().flatten();
                let previous = lists.last_mut().and_then(|last| last.replace(rows.len()));
                rows.push(Row {
                    start,
                    end: offset.saturating_add(range.end),
                    prefix,
                    width,
                    parent,
                    previous,
                });
            }
            _ => {}
        }
    }
    rows
}

/// Whitespace edits in original byte coordinates, one for each affected line.
/// A parent already includes all descendants, even when the selection covers both.
#[must_use]
pub fn list_indents(
    source: &str,
    selection: Range<usize>,
    outdent: bool,
) -> Option<Vec<(Range<usize>, String)>> {
    source.get(selection.clone())?;
    let rows = rows(source);
    let first = rows.iter().rposition(|r| {
        r.start <= selection.start
            && (selection.start < r.end
                || (r.end == source.len() && selection.start == r.end && !source.ends_with('\n')))
    })?;
    let mut edits = Vec::new();
    let mut covered = 0;
    for (i, row) in rows.iter().enumerate().skip(first) {
        if i != first && !selection.contains(&row.start) {
            break;
        }
        if row.start < covered {
            continue;
        }
        covered = row.end;
        let parent = row.parent.and_then(|id| rows.get(id));
        let (prefix, remove, insert) = if outdent {
            let prefix = parent?.prefix;
            let unit = row.prefix.strip_prefix(prefix)?;
            if unit.is_empty() || !unit.trim_matches([' ', '\t']).is_empty() {
                return None;
            }
            (prefix, unit, String::new())
        } else {
            let previous = row.previous?;
            let sibling = rows.get(previous)?;
            let child = rows
                .get(previous.checked_add(1)?)
                .filter(|child| child.parent == Some(previous));
            let unit = child
                .and_then(|c| c.prefix.strip_prefix(sibling.prefix))
                .or_else(|| parent.and_then(|p| row.prefix.strip_prefix(p.prefix)))
                .or_else(|| {
                    rows.iter()
                        .find_map(|r| r.prefix.strip_prefix(rows.get(r.parent?)?.prefix))
                })
                .filter(|s| {
                    (s.contains('\t') || s.len() >= sibling.width)
                        && s.trim_matches([' ', '\t']).is_empty()
                })
                .map_or_else(|| " ".repeat(sibling.width), str::to_owned);
            (row.prefix, "", unit)
        };
        let mut start = row.start;
        for line in source.get(row.start..row.end)?.split_inclusive('\n') {
            if !line.trim().is_empty() {
                let tail = line.strip_prefix(prefix)?;
                if !tail.starts_with(remove) {
                    return None;
                }
                let at = start.checked_add(prefix.len())?;
                edits.push((at..at.checked_add(remove.len())?, insert.clone()));
            }
            start = start.checked_add(line.len())?;
        }
    }
    (!edits.is_empty()).then_some(edits)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SelectionStyle {
    Bold,
    Italic,
    Link,
    Heading,
    List,
    Task,
}

/// Inline selections must fit inside one marked range. An insertion point
/// exactly before or after its delimiters is outside that style.
#[must_use]
pub fn selection_styles(source: &str, selection: Range<usize>) -> Vec<SelectionStyle> {
    use SelectionStyle as Style;
    use pulldown_cmark::{Event, Parser, Tag};
    let mut styles = Vec::new();
    let (_, body) = super::extract_frontmatter(source);
    let offset = source.len().saturating_sub(body.len());
    if selection.start < offset || source.get(selection.clone()).is_none() {
        return styles;
    }
    let mut quotes = super::Offsets::default();
    let mut links = super::Offsets::default();
    let normalized = super::blockquote::normalize(&body, &mut quotes);
    let converted = super::links::convert(&normalized, &mut links, true);
    let original = |byte| offset.saturating_add(quotes.original(links.original(byte)));
    let line_start = source
        .get(..selection.start)
        .and_then(|s| s.rfind('\n'))
        .map_or(0, |p| p.saturating_add(1));
    let line_end = source
        .get(selection.start..)
        .and_then(|s| s.find('\n'))
        .map_or(source.len(), |p| p.saturating_add(selection.start));
    for (event, range) in Parser::new_ext(&converted, super::options()).into_offset_iter() {
        let start = original(range.start);
        if start > line_end {
            break;
        }
        let end = original(range.end);
        let style = match event {
            Event::TaskListMarker(_) if start >= line_start && selection.end <= line_end => {
                Style::Task
            }
            Event::Start(Tag::Heading { .. } | Tag::List(_))
                if start <= selection.start
                    && selection.end <= end
                    && (selection.start < end
                        || (end == source.len() && !source.ends_with('\n'))) =>
            {
                if matches!(event, Event::Start(Tag::List(_))) {
                    Style::List
                } else {
                    Style::Heading
                }
            }
            Event::Start(tag)
                if end >= selection.end
                    && start <= selection.start
                    && (!selection.is_empty()
                        || (start < selection.start && selection.end < end)) =>
            {
                match tag {
                    Tag::Strong => Style::Bold,
                    Tag::Emphasis => Style::Italic,
                    Tag::Link { .. } => Style::Link,
                    _ => continue,
                }
            }
            _ => continue,
        };
        if !styles.contains(&style) {
            styles.push(style);
        }
    }
    styles
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_selected_pair_unwraps() {
        assert_eq!(toggle_wrap("**é**", "**", "**"), ("é".into(), 0..2));
        assert_eq!(toggle_wrap("", "[[", "]]"), ("[[]]".into(), 2..2));
        assert_eq!(toggle_wrap("**", "**", "**"), ("******".into(), 2..4));
    }
    #[test]
    fn completion_respects_labels_and_closing_brackets() {
        let link = wiki_link_at("é [[Cafe", "]]!", 3).unwrap();
        assert_eq!(link.query, "Cafe");
        assert_eq!((link.replace_start, link.replace_end), (6, 14));
        assert!(wiki_link_at("[[cafe|label", "", 0).is_none());
        assert!(wiki_link_at("[[cafe#part", "", 0).is_none());
    }
    #[test]
    fn continues_real_items_only() {
        for (line, expected) in [
            ("- a", "\n- "),
            ("  + [X] task", "\n  + [ ] "),
            ("9) item", "\n10) "),
            ("> * a", "\n> * "),
        ] {
            assert_eq!(continue_list(line, line.len()).unwrap().1, expected);
        }
        let source = "---\n- item\n---\n- body";
        assert!(continue_list(source, 10).is_none());
        assert_eq!(continue_list(source, source.len()).unwrap().1, "\n- ");
        for source in ["```\n- a", "- - -", "    - code"] {
            assert!(continue_list(source, source.len()).is_none());
        }
    }
}
