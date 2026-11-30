use crate::markdown::SourceRange;

#[derive(Debug, PartialEq, uniffi::Record)]
pub struct Edit {
    pub range: SourceRange,
    pub replacement: String,
}

/// A replacement for Return at a UTF-16 cursor. None delegates to ordinary newline insertion.
#[uniffi::export]
pub fn continue_list(text: &str, cursor: i32) -> Option<Edit> {
    let mut consumed = 0i32;
    let byte = text
        .char_indices()
        .map(|(i, c)| (i, c.len_utf16() as i32))
        .chain(std::iter::once((text.len(), 0)))
        .find_map(|(i, n)| {
            let at_cursor = consumed == cursor;
            consumed += n;
            at_cursor.then_some(i)
        })?;
    let before = &text[..byte];
    let line = before.rsplit('\n').next()?;
    let trimmed = line.trim_start_matches([' ', '\t']);
    let indent = &line[..line.len() - trimmed.len()];
    let (marker, rest) = trimmed.split_once(' ')?;
    let next = match marker {
        "-" | "+" | "*" => marker.to_owned(),
        ordered => {
            let digits = ordered.strip_suffix(['.', ')'])?;
            if !digits.bytes().all(|n| n.is_ascii_digit()) {
                return None;
            }
            format!(
                "{}{}",
                digits.parse::<u64>().ok()?.checked_add(1)?,
                &ordered[digits.len()..]
            )
        }
    };
    let task = ["[ ]", "[x]", "[X]"]
        .into_iter()
        .find(|mark| rest == *mark || rest.strip_prefix(*mark).is_some_and(|s| s.starts_with(' ')));
    let body = task.and_then(|m| rest.strip_prefix(m)).unwrap_or(rest);
    let at_end = text[byte..].split('\n').next()?.trim().is_empty();
    let (start, replacement) = if body.trim().is_empty() && at_end {
        (cursor - line.encode_utf16().count() as i32, String::new())
    } else {
        (
            cursor,
            format!(
                "\n{indent}{next} {}",
                if task.is_some() { "[ ] " } else { "" }
            ),
        )
    };
    Some(Edit {
        range: SourceRange { start, end: cursor },
        replacement,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn return_continues_and_ends_items_at_utf16_cursor() {
        for (text, replacement) in [
            ("- 🦀", "\n- "),
            ("  * [x] ok", "\n  * [ ] "),
            ("9. done", "\n10. "),
            ("- [ ] ", ""),
        ] {
            let edit = continue_list(text, text.encode_utf16().count() as i32).unwrap();
            assert_eq!(edit.replacement, replacement);
            if replacement.is_empty() {
                assert_eq!(edit.range.start, 0);
            }
        }
        assert!(continue_list("hello", 5).is_none());
    }
}
