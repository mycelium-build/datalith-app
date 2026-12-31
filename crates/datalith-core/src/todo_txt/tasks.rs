//! Keep line identities through filtering and sorting. Never rewrite unrelated task lines.
use txtodo::TodoTxtParser;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TaskFilter {
    All,
    Incomplete,
    Completed,
    Priority,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TaskSort {
    FileOrder,
    Priority,
    Date,
    DueDate,
    Project,
    Context,
    Description,
}

#[derive(Debug)]
pub struct TaskRow {
    pub line: u64,
    pub nested: bool,
    pub depth: u64,
    pub has_children: bool,
    pub done: bool,
    pub priority: String,
    pub date: String,
    pub due: String,
    pub description: String,
    pub tags: String,
}

pub struct TaskList {
    pub progress: String,
    pub rows: Vec<TaskRow>,
    pub parse_errors: Vec<u64>,
}

/// Filter and sort a snapshot without changing the order in the file.
#[must_use]
pub fn tasks(
    source: &str,
    filter: TaskFilter,
    priority: &str,
    sort: TaskSort,
    reverse: bool,
    query: &str,
) -> TaskList {
    tasks_collapsed(source, filter, priority, sort, reverse, query, &[])
}

#[must_use]
pub fn tasks_collapsed(
    source: &str,
    filter: TaskFilter,
    priority: &str,
    sort: TaskSort,
    reverse: bool,
    query: &str,
    collapsed: &[u64],
) -> TaskList {
    task_view(
        source, filter, priority, sort, reverse, query, collapsed, None,
    )
}

#[derive(Default)]
pub struct TaskViewOptions {
    pub project: String,
    pub context: String,
    pub due_from: String,
    pub due_before: String,
    pub undated: bool,
    pub done_last: bool,
}

impl TaskViewOptions {
    fn accepts(&self, tags: &[&str], due: &str) -> bool {
        (self.project.is_empty() || tags.contains(&self.project.as_str()))
            && (self.context.is_empty() || tags.contains(&self.context.as_str()))
            && (!self.undated || due.is_empty())
            && (self.due_from.is_empty() || due >= self.due_from.as_str())
            && (self.due_before.is_empty() || (!due.is_empty() && due < self.due_before.as_str()))
    }
}

#[must_use]
#[expect(
    clippy::too_many_arguments,
    reason = "The optional view settings extend the basic filters, ordering and collapsed lines."
)]
pub fn task_view(
    source: &str,
    filter: TaskFilter,
    priority: &str,
    sort: TaskSort,
    reverse: bool,
    query: &str,
    collapsed: &[u64],
    options: Option<TaskViewOptions>,
) -> TaskList {
    let options = options.unwrap_or_default();
    let collapsed: std::collections::HashSet<_> = collapsed.iter().copied().collect();
    let mut parse_errors = Vec::new();
    let parser = TodoTxtParser::new();
    let mut rows = Vec::new();
    let mut tree = Vec::new();
    let mut done = 0usize;
    let mut total = 0usize;
    let query = query.to_lowercase();
    for (line, raw) in source
        .lines()
        .enumerate()
        .filter(|(_, l)| !l.trim().is_empty())
    {
        let line = u64::try_from(line).unwrap_or_default();
        let Ok(task) = parser.parse_line(raw) else {
            parse_errors.push(line);
            continue;
        };
        total = total.saturating_add(1);
        done = done.saturating_add(usize::from(task.completed));
        let letter = task.priority.map_or_default(|p| p.as_char().to_string());
        let matches = !((filter == TaskFilter::Incomplete && task.completed)
            || (filter == TaskFilter::Completed && !task.completed)
            || ((filter == TaskFilter::Priority || !priority.is_empty()) && letter != priority))
            && raw.to_lowercase().contains(&query);
        let (tags, words): (Vec<_>, Vec<_>) = task
            .description
            .split_whitespace()
            .partition(|w| w.starts_with(['+', '@']) && w.len() > 1);
        let due = words
            .iter()
            .find_map(|word| due::date(word))
            .unwrap_or_default();
        tree.push((
            task.indent_level,
            matches && options.accepts(&tags, due),
            collapsed.contains(&line),
        ));
        let row = TaskRow {
            line,
            depth: 0,
            has_children: false,
            nested: task.indent_level > 0,
            done: task.completed,
            priority: letter,
            date: task.creation_date.map_or_default(|d| d.to_string()),
            due: due.to_owned(),
            description: words
                .into_iter()
                .filter(|word| due::date(word) != Some(due))
                .collect::<Vec<_>>()
                .join(" "),
            tags: tags.join(" "),
        };
        rows.push(row);
    }
    let mut rows = rows
        .into_iter()
        .zip(super::task_positions(tree))
        .filter_map(|(mut row, position)| {
            row.depth = u64::try_from(position.depth).unwrap_or_default();
            row.has_children = position.has_children;
            position.visible.then_some(row)
        })
        .collect();
    if sort != TaskSort::FileOrder || reverse || options.done_last {
        rows = sort_groups(rows, sort, reverse, options.done_last);
    }
    TaskList {
        progress: format!("{done} of {total} complete"),
        rows,
        parse_errors,
    }
}

fn sort_groups(rows: Vec<TaskRow>, sort: TaskSort, reverse: bool, done_last: bool) -> Vec<TaskRow> {
    let mut groups: Vec<(TaskRow, Vec<TaskRow>)> = Vec::new();
    for row in rows {
        if row.depth > 0
            && let Some((_, children)) = groups.last_mut()
        {
            children.push(row);
        } else {
            groups.push((row, Vec::new()));
        }
    }
    if sort != TaskSort::FileOrder {
        groups.sort_by_cached_key(|(parent, _)| {
            let key = match sort {
                TaskSort::Priority => &parent.priority,
                TaskSort::Date => &parent.date,
                TaskSort::DueDate => &parent.due,
                TaskSort::Project | TaskSort::Context => parent
                    .tags
                    .split_whitespace()
                    .find(|t| t.starts_with(if sort == TaskSort::Project { '+' } else { '@' }))
                    .unwrap_or_default(),
                TaskSort::Description | TaskSort::FileOrder => &parent.description,
            };
            (key.is_empty(), key.to_lowercase())
        });
    }
    if reverse {
        groups.reverse();
    }
    if done_last {
        groups.sort_by_key(|(parent, _)| parent.done);
    }
    groups
        .into_iter()
        .flat_map(|(parent, children)| std::iter::once(parent).chain(children))
        .collect()
}

/// Supply today's local ISO date to disambiguate creation and completion dates.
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

// Keep the spelling and separators of extensions, even repeated keys which
// txtodo's parsed map would coalesce. Anchor each after its visible words.
fn description_parts(task: &txtodo::Task) -> (String, Vec<(usize, &str)>) {
    let mut visible = String::new();
    let mut extensions = Vec::new();
    let mut rest = task.description.as_str();
    let mut words = 0usize;
    while !rest.is_empty() {
        let start = rest.trim_start();
        let end = start.find(char::is_whitespace).unwrap_or(start.len());
        let (word, tail) = start.split_at(end);
        if word.split_once(':').is_some_and(|(key, value)| {
            // The parser indexes arbitrary key:value words, including phone numbers.
            // Only keep recognized task metadata outside the editable description.
            matches!(key, "due" | "t" | "rec" | "pri" | "id")
                && !value.is_empty()
                && !value.starts_with("//")
                && task.extensions.contains_key(key)
        }) {
            let next = if words == 0 { tail.trim_start() } else { tail };
            extensions.push((words, rest.strip_suffix(next).unwrap_or_default()));
            rest = next;
        } else {
            visible.push_str(rest.strip_suffix(tail).unwrap_or_default());
            words = words.saturating_add(1);
            rest = tail;
        }
    }
    (visible, extensions)
}

#[must_use]
pub fn task_description(source: &str, line: u64) -> Option<String> {
    let (_, _, task) = task_line(source, line)?;
    Some(description_parts(&task).0)
}

/// Apply the field to the snapshot used to open it, including after clearing it.
#[must_use]
pub fn set_task_description(source: &str, line: u64, description: &str) -> Option<String> {
    if description.contains(['\n', '\r']) {
        return None;
    }
    let (offset, raw, task) = task_line(source, line)?;
    let (visible, extensions) = description_parts(&task);
    if visible == description {
        return Some(source.to_owned());
    }
    let end = raw.trim_end().len();
    let mut start = end.checked_sub(task.description.len())?;
    let mut rest = description.trim();
    let mut replacement = String::new();
    let count = visible.split_whitespace().count();
    let mut consumed = 0usize;
    for (words, token) in extensions {
        if words == count && words > 0 {
            replacement.push_str(rest);
            rest = "";
        } else {
            while consumed < words && !rest.is_empty() {
                let word = rest.trim_start();
                let tail = word.get(word.find(char::is_whitespace).unwrap_or(word.len())..)?;
                replacement.push_str(rest.strip_suffix(tail)?);
                rest = tail;
                consumed = consumed.checked_add(1)?;
            }
        }
        replacement.push_str(token);
        if words == 0 && !rest.is_empty() && !token.ends_with(char::is_whitespace) {
            replacement.push(' ');
        }
    }
    replacement.push_str(rest);
    let mut value = replacement.trim().to_owned();
    if task.description.is_empty() && !value.is_empty() {
        value.insert(0, ' ');
    } else if value.is_empty() && start > raw.len().checked_sub(raw.trim_start().len())? {
        start = start.checked_sub(1)?;
    }
    let mut result = source.to_owned();
    result.replace_range(offset.checked_add(start)?..offset.checked_add(end)?, &value);
    Some(result)
}

fn valid_date(value: &str) -> bool {
    TodoTxtParser::new().parse_line(value).is_ok_and(|task| {
        task.creation_date
            .is_some_and(|date| date.to_string() == value)
    })
}

#[must_use]
pub fn set_task_priority(source: &str, line: u64, priority: &str) -> Option<String> {
    let token = match priority {
        "" => String::new(),
        "A" | "B" | "C" | "D" | "E" => format!("({priority})"),
        _ => return None,
    };
    change_field(source, line, &token, true)
}

#[must_use]
pub fn set_task_date(source: &str, line: u64, date: &str) -> Option<String> {
    if !date.is_empty() && !valid_date(date) {
        return None;
    }
    change_field(source, line, date, false)
}

fn task_line(source: &str, line: u64) -> Option<(usize, &str, txtodo::Task)> {
    let mut offset = 0;
    for (index, raw) in source.split_inclusive('\n').enumerate() {
        if u64::try_from(index).ok()? == line {
            if raw.trim().is_empty() {
                return None;
            }
            return Some((offset, raw, TodoTxtParser::new().parse_line(raw).ok()?));
        }
        offset = offset.checked_add(raw.len())?;
    }
    None
}

// Splice just the token identified by txtodo. Reparse because, for example,
// removing priority can turn a creation date into a completion date.
fn change_field(source: &str, line: u64, token: &str, priority: bool) -> Option<String> {
    let (offset, raw, task) = task_line(source, line)?;
    let mut rest = raw.trim();
    let skip = usize::from(task.completed)
        .saturating_add(usize::from(task.completion_date.is_some()))
        .saturating_add(usize::from(!priority && task.priority.is_some()));
    for _ in 0..skip {
        rest = rest.split_once(' ').map_or("", |(_, tail)| tail);
    }
    let present = if priority {
        task.priority.is_some()
    } else {
        task.creation_date.is_some()
    };
    if !present && token.is_empty() {
        return Some(source.to_owned());
    }
    let mut start = raw.trim_end().len().checked_sub(rest.len())?;
    let mut end = start;
    let mut replacement = token.to_owned();
    if present {
        end = end.checked_add(rest.find(' ').unwrap_or(rest.len()))?;
        if token.is_empty() {
            if rest.contains(' ') {
                end = end.checked_add(1)?;
            } else if skip > 0 {
                start = start.checked_sub(1)?;
            }
        }
    } else if rest.is_empty() {
        replacement.insert(0, ' ');
    } else {
        replacement.push(' ');
    }
    let mut result = source.to_owned();
    result.replace_range(
        offset.checked_add(start)?..offset.checked_add(end)?,
        &replacement,
    );
    let (_, _, changed) = task_line(&result, line)?;
    let correct = if priority {
        changed
            .priority
            .map_or_default(|p| format!("({})", p.as_char()))
            == token
            && changed.creation_date == task.creation_date
    } else {
        changed.creation_date.map_or_default(|d| d.to_string()) == token
            && changed.priority == task.priority
    };
    (correct
        && changed.completed == task.completed
        && changed.completion_date == task.completion_date
        && changed.description == task.description
        && changed.indent_level == task.indent_level)
        .then_some(result)
}

#[must_use]
pub fn add_subtask(source: &str, line: u64, today: &str, description: &str) -> Option<String> {
    if !valid_date(today) || description.contains(['\n', '\r']) {
        return None;
    }
    let description = match description.trim() {
        "" => "New subtask",
        text => text,
    };
    let child = super::new_subtask("", today, description);
    Some(
        child_slot(source, line, false)?
            .insert(source, &child)
            .source,
    )
}

pub struct TaskInsertion {
    pub source: String,
    pub line: u64,
}

struct ChildSlot {
    line: u64,
    offset: usize,
    indent: String,
    eol: &'static str,
}

impl ChildSlot {
    fn insert(self, source: &str, child: &str) -> TaskInsertion {
        let mut result = source.to_owned();
        let Self {
            line,
            offset,
            indent,
            eol,
        } = self;
        let insertion = if offset == source.len() && !source.ends_with('\n') {
            format!("{eol}{indent}{child}")
        } else {
            format!("{indent}{child}{eol}")
        };
        result.insert_str(offset, &insertion);
        TaskInsertion {
            source: result,
            line,
        }
    }
}

// Ignore blank and malformed lines just as the task tree does. The first
// child supplies the indent, the last descendant supplies the append point.
fn child_slot(source: &str, line: u64, append: bool) -> Option<ChildSlot> {
    let (start, raw, parent) = task_line(source, line)?;
    let mut end = start.checked_add(raw.len())?;
    let mut last = line;
    let mut offset = end;
    let mut index = line;
    let mut indent = None;
    let parser = TodoTxtParser::new();
    for next in source.get(end..)?.split_inclusive('\n') {
        offset = offset.checked_add(next.len())?;
        index = index.checked_add(1)?;
        if next.trim().is_empty() {
            continue;
        }
        let Ok(task) = parser.parse_line(next) else {
            continue;
        };
        if task.indent_level <= parent.indent_level {
            break;
        }
        if indent.is_none() {
            indent = next.strip_suffix(next.trim_start());
        }
        if !append {
            break;
        }
        last = index;
        end = offset;
    }
    let before = source.get(..end)?;
    let crlf = before
        .rsplit_once('\n')
        .is_some_and(|(head, _)| head.ends_with('\r'));
    let indent = match indent {
        Some(sibling) => sibling.to_owned(),
        None => format!("{} ", raw.strip_suffix(raw.trim_start())?),
    };
    Some(ChildSlot {
        line: last.checked_add(1)?,
        offset: end,
        indent,
        eol: if crlf { "\r\n" } else { "\n" },
    })
}

#[must_use]
pub fn subtask_position(source: &str, line: u64) -> Option<u64> {
    Some(child_slot(source, line, true)?.line)
}

#[must_use]
pub fn append_subtask(
    source: &str,
    line: u64,
    today: &str,
    input: &TaskInput,
) -> Option<TaskInsertion> {
    let child = compose_task(input, today)?;
    Some(child_slot(source, line, true)?.insert(source, &child))
}

mod composition;
pub use composition::*;

mod deletion;
pub use deletion::*;

mod due;
pub use due::{TaskDeadline, set_task_due, task_view_options};

#[cfg(test)]
mod tests;
