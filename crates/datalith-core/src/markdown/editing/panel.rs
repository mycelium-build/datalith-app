use super::{EditorChange, replace};
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoteAction {
    Plain,
    H1,
    H2,
    H3,
    H4,
    H5,
    CycleHeading,
    Task,
    Bullet,
    Number,
    Quote,
    Bold,
    Italic,
    WikiLink,
    Strike,
    InlineCode,
    CodeBlock,
    MoveUp,
    MoveDown,
}

use NoteAction as Action;

// Exclude both the final line ending and a line touched only at its start.
fn lines(source: &str, range: &Range<usize>) -> Option<Range<usize>> {
    let start = source
        .get(..range.start)?
        .rfind('\n')
        .map_or(0, |i| i.saturating_add(1));
    let end = if !range.is_empty() && source.get(..range.end)?.ends_with('\n') {
        range.end.checked_sub(1)?
    } else {
        range.end.checked_add(
            source
                .get(range.end..)?
                .find('\n')
                .unwrap_or(source.len().checked_sub(range.end)?),
        )?
    };
    Some(start..source.get(..end)?.strip_suffix('\r').map_or(end, str::len))
}

fn number(token: &str) -> Option<&str> {
    let digits = token.strip_suffix(['.', ')'])?;
    (!digits.is_empty() && digits.len() <= 9 && digits.bytes().all(|c| c.is_ascii_digit()))
        .then_some(digits)
}

/// Continue a list, preserving an isolated number when Return would remove its marker.
#[must_use]
pub fn continue_list_in_context(source: &str, cursor: usize) -> Option<(Range<usize>, String)> {
    let (range, value) = super::continue_list(source, cursor)?;
    if !range.is_empty() {
        let token = source.get(range.clone())?.split_ascii_whitespace().next()?;
        if token.ends_with(['.', ')']) && !numbered_item(source, range.start, token) {
            return None;
        }
    }
    Some((range, value))
}

fn numbered_item(source: &str, at: usize, token: &str) -> bool {
    let Some(digits) = number(token) else {
        return false;
    };
    if digits == "1" {
        return true;
    }
    let Some(before) = source.get(..at) else {
        return false;
    };
    let (previous, prefix) = before.rsplit_once('\n').unwrap_or(("", before));
    let Some(current) = source.get(at.saturating_sub(prefix.len())..) else {
        return false;
    };
    let indent = |line: &str| {
        line.len()
            .saturating_sub(line.trim_start_matches([' ', '\t', '>']).len())
    };
    let depth = indent(current);
    // A continuation or nested list belongs to the item above it.
    // The first nonblank line at this depth or less decides membership.
    let sibling = |line: &str| {
        if line.trim().is_empty() || indent(line) > depth {
            return None;
        }
        let other = line
            .trim_start_matches([' ', '\t', '>'])
            .split_ascii_whitespace()
            .next()
            .unwrap_or_default();
        Some(
            indent(line) == depth
                && number(other).is_some()
                && other.as_bytes().last() == token.as_bytes().last(),
        )
    };
    previous.lines().rev().find_map(sibling).unwrap_or(false)
        || current.lines().skip(1).find_map(sibling).unwrap_or(false)
}

fn marker(source: &str, at: usize, line: &str) -> (Action, usize) {
    let (token, rest) = line.split_at(line.find([' ', '\t']).unwrap_or(line.len()));
    let gap = usize::from(!rest.is_empty());
    let length = token.len().saturating_add(gap);
    let kind = match token {
        "#" => Action::H1,
        "##" => Action::H2,
        "###" => Action::H3,
        "####" => Action::H4,
        "#####" | "######" => Action::H5,
        "-" | "+" | "*" => Action::Bullet,
        _ if line.starts_with('>') => {
            return (
                Action::Quote,
                if line.starts_with("> ") || line.starts_with(">\t") {
                    2
                } else {
                    1
                },
            );
        }
        _ if numbered_item(source, at, token) => Action::Number,
        _ => return (Action::Plain, 0),
    };
    if matches!(kind, Action::Bullet | Action::Number)
        && let Some(after) = line.get(length..)
        && matches!(after.get(..3), Some("[ ]" | "[x]" | "[X]"))
        && after
            .get(3..)
            .is_some_and(|s| s.is_empty() || s.starts_with([' ', '\t']))
    {
        return (Action::Task, length.saturating_add(after.len().min(4)));
    }
    (kind, length)
}

fn prefix(action: Action, old: Action, index: usize) -> Option<String> {
    Some(
        match action {
            Action::CycleHeading => match old {
                Action::H1 => "## ",
                Action::H2 => "### ",
                Action::H3 | Action::H4 | Action::H5 => "",
                _ => "# ",
            },
            Action::Plain => "",
            Action::H1 => "# ",
            Action::H2 => "## ",
            Action::H3 => "### ",
            Action::H4 => "#### ",
            Action::H5 => "##### ",
            Action::Task | Action::Bullet | Action::Number | Action::Quote if old == action => "",
            Action::Task => "- [ ] ",
            Action::Bullet => "- ",
            Action::Quote => "> ",
            Action::Number => return Some(format!("{}. ", index.checked_add(1)?)),
            _ => return None,
        }
        .to_owned(),
    )
}

fn blocks(
    mut source: String,
    mut range: Range<usize>,
    block: Range<usize>,
    action: Action,
) -> Option<EditorChange> {
    let mut at = block.start;
    let mut edits = Vec::new();
    for (index, row) in source.get(block)?.split('\n').enumerate() {
        let line = row.trim_end_matches('\r').trim_start_matches([' ', '\t']);
        let offset = at.checked_add(
            row.len()
                .checked_sub(row.trim_start_matches([' ', '\t']).len())?,
        )?;
        let (old, len) = marker(&source, at, line);
        edits.push((
            offset..offset.checked_add(len)?,
            prefix(action, old, index)?,
        ));
        at = at.checked_add(row.len())?.checked_add(1)?;
    }
    for (edit, value) in edits.into_iter().rev() {
        let shift = |i: usize| {
            if i < edit.start {
                Some(i)
            } else {
                i.max(edit.end)
                    .checked_sub(edit.len())?
                    .checked_add(value.len())
            }
        };
        range = shift(range.start)?..shift(range.end)?;
        source.replace_range(edit, &value);
    }
    Some(EditorChange {
        source,
        start: range.start,
        end: range.end,
    })
}

fn move_lines(
    source: String,
    range: &Range<usize>,
    block: Range<usize>,
    up: bool,
) -> Option<EditorChange> {
    let adjacent = if up {
        let at = block.start.checked_sub(1)?;
        lines(&source, &(at..at))?
    } else {
        let tail = source.get(block.end..)?;
        let at = block.end.checked_add(tail.find('\n')?)?.checked_add(1)?;
        if at == source.len() {
            return None;
        }
        lines(&source, &(at..at))?
    };
    let (first, last) = if up {
        (&adjacent, &block)
    } else {
        (&block, &adjacent)
    };
    let gap = source.get(first.end..last.start)?;
    let value = format!(
        "{}{gap}{}",
        source.get(last.clone())?,
        source.get(first.clone())?
    );
    let start = range.start.checked_sub(block.start)?.checked_add(if up {
        0
    } else {
        adjacent.len().checked_add(gap.len())?
    })?;
    let end = start.checked_add(range.len())?.min(value.len());
    replace(source, first.start..last.end, &value, start..end)
}

fn fence(source: &str, range: &Range<usize>) -> Option<(Range<usize>, Range<usize>)> {
    let mut open: Option<(usize, usize, &str)> = None;
    let mut offset = 0usize;
    for row in source.split_inclusive('\n') {
        let line = row.trim_end_matches(['\r', '\n']);
        let next = offset.checked_add(row.len())?;
        if let Some((start, body, token)) = open {
            if line.trim_end() == token {
                if start <= range.start && range.end <= next {
                    let raw = source.get(body..offset)?;
                    let content = raw
                        .strip_suffix("\r\n")
                        .or_else(|| raw.strip_suffix('\n'))
                        .unwrap_or(raw);
                    return Some((
                        start..offset.checked_add(line.len())?,
                        body..body.checked_add(content.len())?,
                    ));
                }
                open = None;
            }
        } else if line.starts_with("```") || line.starts_with("~~~") {
            let first = line.chars().next()?;
            let token = line.get(..line.find(|c| c != first).unwrap_or(line.len()))?;
            let body = if token.len() == line.len() {
                next
            } else {
                // Keep the entire info string as the first line of plain text.
                offset.checked_add(token.len())?
            };
            open = Some((offset, body, token));
        }
        offset = next;
    }
    None
}

fn ticks(value: &str, min: usize) -> String {
    "`".repeat(
        value
            .split(|c| c != '`')
            .map(str::len)
            .max()
            .unwrap_or_default()
            .saturating_add(1)
            .max(min),
    )
}

fn code_block(source: String, range: &Range<usize>, block: Range<usize>) -> Option<EditorChange> {
    if let Some((outer, inner)) = fence(&source, range) {
        let pos = |at: usize| at.clamp(inner.start, inner.end).saturating_sub(inner.start);
        let value = source.get(inner.clone())?.to_owned();
        return replace(source, outer, &value, pos(range.start)..pos(range.end));
    }
    let body = source.get(block.clone())?;
    let token = ticks(body, 3);
    let nl = if source.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let start = token
        .len()
        .checked_add(nl.len())?
        .checked_add(range.start.checked_sub(block.start)?)?;
    let end = start.checked_add(range.end.min(block.end).checked_sub(range.start)?)?;
    let value = format!("{token}{nl}{body}{nl}{token}");
    replace(source, block, &value, start..end)
}

fn inline(source: String, range: &Range<usize>, action: Action) -> Option<EditorChange> {
    let selected = source.get(range.clone())?;
    let token;
    let (left, right) = match action {
        Action::Bold => ("**", "**"),
        Action::Italic => ("*", "*"),
        Action::WikiLink => ("[[", "]]"),
        Action::Strike => ("~~", "~~"),
        Action::InlineCode => {
            let before = source
                .get(..range.start)?
                .chars()
                .rev()
                .take_while(|c| *c == '`')
                .count();
            let after = source
                .get(range.end..)?
                .chars()
                .take_while(|c| *c == '`')
                .count();
            token = if before > 0 && before == after {
                "`".repeat(before)
            } else {
                ticks(selected, 1)
            };
            (token.as_str(), token.as_str())
        }
        _ => return None,
    };
    let trailing = selected
        .strip_suffix("\r\n")
        .or_else(|| selected.strip_suffix('\n'))
        .unwrap_or(selected);
    let mut outer = range.start..range.start.checked_add(trailing.len())?;
    if source.get(..outer.start)?.ends_with(left)
        && source.get(outer.end..)?.starts_with(right)
        && (action != Action::Italic
            || !source.get(..outer.start)?.ends_with("**")
            || source.get(..outer.start)?.ends_with("***"))
    {
        outer = outer.start.checked_sub(left.len())?..outer.end.checked_add(right.len())?;
    }
    let piece = source.get(outer.clone())?;
    let mut value = String::new();
    let mut inner = 0..0;
    for (i, row) in piece.split('\n').enumerate() {
        if i > 0 {
            value.push('\n');
        }
        let line = row.strip_suffix('\r').unwrap_or(row);
        let (formatted, span) = if line.is_empty() && !piece.is_empty() {
            (String::new(), 0..0)
        } else {
            super::toggle_wrap(line, left, right)
        };
        if i == 0 {
            inner.start = span.start;
        }
        inner.end = value.len().checked_add(span.end)?;
        value.push_str(&formatted);
        if line.len() != row.len() {
            value.push('\r');
        }
    }
    replace(source, outer, &value, inner)
}

/// One source replacement, with both returned offsets inside the edited text.
#[must_use]
pub fn apply_note_action(
    source: String,
    start: usize,
    end: usize,
    action: NoteAction,
) -> Option<EditorChange> {
    let range = start..end;
    source.get(range.clone())?;
    let block = lines(&source, &range)?;
    match action {
        Action::MoveUp | Action::MoveDown => {
            move_lines(source, &range, block, action == Action::MoveUp)
        }
        Action::CodeBlock => code_block(source, &range, block),
        Action::Strike | Action::InlineCode | Action::Bold | Action::Italic | Action::WikiLink => {
            inline(source, &range, action)
        }
        _ => blocks(source, range, block, action),
    }
}

/// Additional formatting states. Bold, italic and links are supplied by `selection_styles`.
#[must_use]
pub fn active_note_actions(source: &str, start: usize, end: usize) -> Vec<NoteAction> {
    let range = start..end;
    if source.get(range.clone()).is_none() {
        return Vec::new();
    }
    if fence(source, &range).is_some() {
        return vec![Action::CodeBlock];
    }
    let Some(block) = lines(source, &range) else {
        return Vec::new();
    };
    let mut result = vec![
        marker(
            source,
            block.start,
            source
                .get(block)
                .unwrap_or_default()
                .split('\n')
                .next()
                .unwrap_or_default()
                .trim_end_matches('\r')
                .trim_start_matches([' ', '\t']),
        )
        .0,
    ];
    let before = source
        .get(..range.start)
        .and_then(|s| s.rsplit('\n').next())
        .unwrap_or_default();
    let after = source
        .get(range.end..)
        .and_then(|s| s.split('\n').next())
        .unwrap_or_default();
    let runs = before.split(|c| c != '`').filter(|s| !s.is_empty());
    let open = runs.fold(None, |open, run| match open {
        Some(previous) if previous == run => None,
        Some(_) => open,
        None => Some(run),
    });
    if open.is_some_and(|run| after.split(|c| c != '`').any(|other| other == run)) {
        result.push(Action::InlineCode);
    } else if before.matches("~~").count() % 2 == 1 && after.contains("~~") {
        result.push(Action::Strike);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::{NoteAction as A, active_note_actions, apply_note_action};

    #[test]
    fn block_keys_replace_the_marker_and_keep_a_terminal_newline() {
        for (action, first, second) in [
            (A::Plain, "", ""),
            (A::H1, "# ", "# "),
            (A::H2, "## ", "## "),
            (A::H3, "### ", "### "),
            (A::H4, "#### ", "#### "),
            (A::H5, "##### ", "##### "),
            (A::Bullet, "- ", "- "),
            (A::Number, "1. ", "2. "),
            (A::Quote, "> ", "> "),
            (A::Task, "- [ ] ", "- [ ] "),
        ] {
            let edit = apply_note_action("# a\n# b\nc".into(), 0, 8, action).unwrap();
            assert_eq!(edit.source, format!("{first}a\n{second}b\nc"));
            assert!(active_note_actions(&edit.source, edit.start, edit.start).contains(&action));
        }
    }
}
