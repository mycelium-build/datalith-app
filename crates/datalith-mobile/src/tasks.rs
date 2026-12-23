//! Keep line identities through filtering and sorting. Never rewrite unrelated task lines.
use crate::TextKey;
use txtodo::TodoTxtParser;

#[derive(uniffi::Record, Debug)]
pub struct TaskRow {
    pub line: u64,
    pub nested: bool,
    pub done: bool,
    pub priority: String,
    pub date: String,
    pub description: String,
    pub tags: String,
}

#[derive(uniffi::Record)]
pub struct TaskList {
    pub progress: String,
    pub rows: Vec<TaskRow>,
}

/// Filter and sort a snapshot without changing the order in the file.
#[uniffi::export]
#[must_use]
pub fn tasks(
    source: &str,
    filter: TextKey,
    priority: &str,
    sort: TextKey,
    reverse: bool,
    query: &str,
) -> TaskList {
    let parser = TodoTxtParser::new();
    let mut rows = Vec::new();
    let mut pending = Vec::new();
    let mut done = 0usize;
    let mut total = 0usize;
    let query = query.to_lowercase();
    for (line, raw) in source
        .lines()
        .enumerate()
        .filter(|(_, l)| !l.trim().is_empty())
    {
        let Ok(task) = parser.parse_line(raw) else {
            continue;
        };
        total = total.saturating_add(1);
        done = done.saturating_add(usize::from(task.completed));
        let letter = task.priority.map_or_default(|p| p.as_char().to_string());
        let matches = !((filter == TextKey::Incomplete && task.completed)
            || (filter == TextKey::Completed && !task.completed)
            || (filter == TextKey::Priority && letter != priority))
            && raw.to_lowercase().contains(&query);
        while pending
            .last()
            .is_some_and(|(level, _)| *level >= task.indent_level)
        {
            pending.pop();
        }
        let (tags, words): (Vec<_>, Vec<_>) = task
            .description
            .split_whitespace()
            .partition(|w| w.starts_with(['+', '@']) && w.len() > 1);
        let row = TaskRow {
            line: u64::try_from(line).unwrap_or_default(),
            nested: task.indent_level > 0,
            done: task.completed,
            priority: letter,
            date: task.creation_date.map_or_default(|d| d.to_string()),
            description: words.join(" "),
            tags: tags.join(" "),
        };
        // Emit each ancestor once, only when it or a descendant matches.
        if matches {
            for (_, ancestor) in std::mem::take(&mut pending) {
                rows.push(ancestor);
            }
            rows.push(row);
        } else {
            pending.push((task.indent_level, row));
        }
    }
    if sort != TextKey::FileOrder || reverse {
        rows = sort_groups(rows, sort, reverse);
    }
    TaskList {
        progress: format!("{done} of {total} complete"),
        rows,
    }
}

fn sort_groups(rows: Vec<TaskRow>, sort: TextKey, reverse: bool) -> Vec<TaskRow> {
    let mut groups: Vec<(TaskRow, Vec<TaskRow>)> = Vec::new();
    for row in rows {
        if row.nested
            && let Some((_, children)) = groups.last_mut()
        {
            children.push(row);
        } else {
            groups.push((row, Vec::new()));
        }
    }
    if sort != TextKey::FileOrder {
        groups.sort_by_cached_key(|(parent, _)| {
            let key = match sort {
                TextKey::Priority => &parent.priority,
                TextKey::Date => &parent.date,
                TextKey::Project | TextKey::Context => parent
                    .tags
                    .split_whitespace()
                    .find(|t| t.starts_with(if sort == TextKey::Project { '+' } else { '@' }))
                    .unwrap_or_default(),
                _ => &parent.description,
            };
            (key.is_empty(), key.to_lowercase())
        });
    }
    if reverse {
        groups.reverse();
    }
    groups
        .into_iter()
        .flat_map(|(parent, children)| std::iter::once(parent).chain(children))
        .collect()
}

/// Supply today's local ISO date to disambiguate creation and completion dates.
#[uniffi::export]
#[must_use]
pub fn toggle_task(source: &str, line: u64, today: &str) -> String {
    let mut out = String::new();
    for (index, raw) in source.split_inclusive('\n').enumerate() {
        if u64::try_from(index).unwrap_or_default() != line {
            out.push_str(raw);
            continue;
        }
        let body = raw.trim_start_matches([' ', '\t']);
        if let Some(indent) = raw.strip_suffix(body) {
            out.push_str(indent);
        }
        if let Some(rest) = body.strip_prefix("x ") {
            let has_date = TodoTxtParser::new()
                .parse_line(body)
                .is_ok_and(|t| t.completion_date.is_some());
            out.push_str(if has_date {
                rest.split_once(' ').map_or(rest, |(_, s)| s)
            } else {
                rest
            });
        } else {
            out.push_str("x ");
            out.push_str(today);
            out.push(' ');
            out.push_str(body);
        }
    }
    out
}

/// Append with the document's own line ending.
#[uniffi::export]
#[must_use]
pub fn add_task(mut source: String, input: &str) -> String {
    let eol = if source.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    if !input.trim().is_empty() {
        if !source.is_empty() && !source.ends_with('\n') {
            source.push_str(eol);
        }
        source.push_str(input.trim());
        source.push_str(eol);
    }
    source
}

/// Replace a single task's authored content, retaining its indent and terminator.
#[uniffi::export]
#[must_use]
pub fn edit_task(source: &str, line: u64, input: &str) -> String {
    let mut result = String::new();
    for (index, raw) in source.split_inclusive('\n').enumerate() {
        if u64::try_from(index).ok() != Some(line)
            || input.trim().is_empty()
            || input.contains(['\n', '\r'])
        {
            result.push_str(raw);
            continue;
        }
        let value = raw.trim_start_matches([' ', '\t']);
        result.push_str(raw.strip_suffix(value).unwrap_or_default());
        result.push_str(input.trim());
        result.push_str(
            value
                .strip_prefix(value.trim_end_matches(['\r', '\n']))
                .unwrap_or_default(),
        );
    }
    result
}
