//! Source-level Markdown edits. Offsets in this module are UTF-8 bytes.
use std::ops::Range;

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
