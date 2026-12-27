use super::{task_line, valid_date};

pub(super) fn date(word: &str) -> Option<&str> {
    word.strip_prefix("due:").filter(|value| valid_date(value))
}

/// Replace only the authored due token. Retain the indentation, other extensions and line ending.
#[uniffi::export]
#[must_use]
pub fn set_task_due(source: &str, line: u64, due: &str) -> Option<String> {
    if !due.is_empty() && !valid_date(due) {
        return None;
    }
    let (offset, raw, _) = task_line(source, line)?;
    let mut result = source.to_owned();
    let mut rest = raw;
    while let Some(word) = rest.split_whitespace().next() {
        let start = rest.find(word)?;
        rest = rest.get(start.checked_add(word.len())?..)?;
        if let Some(old) = date(word) {
            if old == due {
                return Some(result);
            }
            let end = offset.checked_add(raw.len().checked_sub(rest.len())?)?;
            let start = end.checked_sub(word.len())?;
            if !due.is_empty() {
                result.replace_range(start..end, &format!("due:{due}"));
            } else if raw.get(..start.checked_sub(offset)?)?.ends_with(' ') {
                result.replace_range(start.checked_sub(1)?..end, "");
            } else {
                result.replace_range(
                    start..end.checked_add(usize::from(rest.starts_with(' ')))?,
                    "",
                );
            }
            return Some(result);
        }
    }
    if !due.is_empty() {
        result.insert_str(
            offset.checked_add(raw.trim_end().len())?,
            &format!(" due:{due}"),
        );
    }
    Some(result)
}
