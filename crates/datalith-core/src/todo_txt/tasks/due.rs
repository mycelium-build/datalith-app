use super::{TaskViewOptions, task_line, valid_date};

pub(super) fn date(word: &str) -> Option<&str> {
    word.strip_prefix("due:").filter(|value| valid_date(value))
}

/// Replace only the authored due token. Retain the indentation, other extensions and line ending.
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskDeadline {
    All,
    Overdue,
    Today,
    Week,
    Month,
    Later,
    Undated,
}

/// Local ISO day supplied by the caller. The upper bound is exclusive.
/// An invalid day leaves the date range open without losing the other filters.
#[must_use]
pub fn task_view_options(
    project: String,
    context: String,
    deadline: TaskDeadline,
    today: &str,
    done_last: bool,
) -> TaskViewOptions {
    let mut options = TaskViewOptions {
        project,
        context,
        undated: deadline == TaskDeadline::Undated,
        done_last,
        ..TaskViewOptions::default()
    };
    if let Some((from, before)) = deadline.bounds(today) {
        options.due_from = from;
        options.due_before = before;
    }
    options
}

impl TaskDeadline {
    fn bounds(self, today: &str) -> Option<(String, String)> {
        use time::{Date, SignedDuration, macros::format_description};
        let date = Date::parse(today, format_description!("[year]-[month]-[day]")).ok()?;
        Some(match self {
            Self::All | Self::Undated => return None,
            Self::Overdue => (String::new(), date.to_string()),
            Self::Today => (date.to_string(), date.next_day()?.to_string()),
            Self::Week => (
                date.to_string(),
                date.checked_add(SignedDuration::weeks(1))?.to_string(),
            ),
            Self::Month | Self::Later => {
                let start = date.replace_day(1).ok()?;
                let days = date.month().length(date.year());
                let next = date.replace_day(days).ok()?.next_day()?;
                if self == Self::Month {
                    (start.to_string(), next.to_string())
                } else {
                    (next.to_string(), String::new())
                }
            }
        })
    }
}
