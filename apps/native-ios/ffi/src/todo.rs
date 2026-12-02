//! Touch projection of datalith-ui/src/todo_txt/{workspace,filter,sort,mod}.rs.
//! Physical line IDs index the original source, independently of filter and sort order.
use std::collections::HashSet;
use txtodo::{
    Priority, SortDirection, Task, TaskFilters, TaskSorts, TodoTxtParser, TodoTxtSerializer,
};

use crate::VaultError;

#[derive(Clone, Copy, Default, uniffi::Enum)]
pub enum TodoFilter {
    #[default]
    All,
    Incomplete,
    Completed,
    PriorityA,
    PriorityB,
    PriorityC,
}

#[derive(Clone, Copy, Default, uniffi::Enum)]
pub enum TodoSort {
    Priority,
    #[default]
    Date,
    Description,
    Project,
    Context,
}

#[derive(Default, uniffi::Record)]
pub struct TodoQuery {
    pub filter: TodoFilter,
    pub sort: TodoSort,
    pub descending: bool,
    pub search: String,
    pub tags: Vec<String>,
    pub collapsed: Vec<u64>,
}

#[derive(uniffi::Record)]
pub struct TodoRow {
    pub line: u64,
    pub depth: u32,
    pub has_children: bool,
    pub completed: bool,
    pub priority: Option<String>,
    pub date: Option<String>,
    pub description: String,
    pub tags: Vec<String>,
}

#[derive(Default, uniffi::Record)]
pub struct TodoPage {
    pub rows: Vec<TodoRow>,
    pub total: u64,
    pub completed: u64,
    pub errors: u64,
}

struct Node {
    line: u64,
    task: Task,
    children: Vec<Self>,
}

// Parse with the same parent inheritance as TodoTxtParser::parse_file. Keep invalid
// lines in the backing source so editing a valid neighbour never rewrites them.
fn parse_nodes(source: &str, page: &mut TodoPage) -> Vec<Node> {
    let parser = TodoTxtParser::new();
    let mut roots = Vec::new();
    let mut stack: Vec<Node> = Vec::new();
    for (line, raw) in (0u64..)
        .zip(source.lines())
        .filter(|(_, s)| !s.trim().is_empty())
    {
        let indent = raw.chars().take_while(|c| c.is_whitespace()).count();
        while stack.last().is_some_and(|n| n.task.indent_level >= indent) {
            finish_node(&mut stack, &mut roots);
        }
        let Ok(task) = parser.parse_line_with_parent(raw, stack.last().map(|n| &n.task)) else {
            page.errors = page.errors.saturating_add(1);
            continue;
        };
        page.total = page.total.saturating_add(1);
        page.completed = page.completed.saturating_add(u64::from(task.completed));
        stack.push(Node {
            line,
            task,
            children: Vec::new(),
        });
    }
    while !stack.is_empty() {
        finish_node(&mut stack, &mut roots);
    }
    roots
}

fn finish_node(stack: &mut Vec<Node>, roots: &mut Vec<Node>) {
    if let Some(node) = stack.pop() {
        stack
            .last_mut()
            .map_or(roots, |n| &mut n.children)
            .push(node);
    }
}

// datalith-ui/src/todo_txt/mod.rs::matches_task
fn matches_task(task: &Task, query: &str) -> bool {
    task.description.to_lowercase().contains(query)
        || task
            .priority
            .is_some_and(|p| p.to_string().to_lowercase().contains(query))
        || task
            .creation_date
            .is_some_and(|d| d.to_string().contains(query))
        || task
            .projects
            .iter()
            .chain(&task.contexts)
            .any(|s| s.to_lowercase().contains(query))
        || task.extensions.iter().any(|(k, v)| {
            k.to_lowercase().contains(query) || v.to_string().to_lowercase().contains(query)
        })
}

fn append_visible(
    node: Node,
    depth: u32,
    matches: &impl Fn(&Task, &[String]) -> bool,
    collapsed: &HashSet<u64>,
    rows: &mut Vec<TodoRow>,
) {
    let start = rows.len();
    let task = node.task;
    let tags: Vec<_> = task
        .projects
        .iter()
        .map(|s| format!("+{s}"))
        .chain(task.contexts.iter().map(|s| format!("@{s}")))
        .collect();
    let own_match = matches(&task, &tags);
    rows.push(TodoRow {
        line: node.line,
        depth,
        has_children: !node.children.is_empty(),
        priority: task.priority.map(|p| p.as_char().to_string()),
        completed: task.completed,
        date: task.creation_date.map(|d| d.to_string()),
        description: task.description,
        tags,
    });
    let after_parent = rows.len();
    for child in node.children {
        append_visible(child, depth.saturating_add(1), matches, collapsed, rows);
    }
    if !own_match && rows.len() == after_parent {
        rows.truncate(start);
    } else if collapsed.contains(&node.line) {
        rows.truncate(after_parent);
    }
}

#[must_use]
#[uniffi::export]
pub fn todo_page(source: &str, query: &TodoQuery) -> TodoPage {
    let mut page = TodoPage::default();
    let mut roots = parse_nodes(source, &mut page);
    let direction = if query.descending {
        SortDirection::Desc
    } else {
        SortDirection::Asc
    };
    let sorter = match query.sort {
        TodoSort::Priority => TaskSorts::by_priority(direction),
        TodoSort::Date => TaskSorts::by_date_created(direction),
        TodoSort::Description => TaskSorts::by_description(direction),
        TodoSort::Project => TaskSorts::by_project(direction),
        TodoSort::Context => TaskSorts::by_context(direction),
    };
    roots.sort_by(|a, b| sorter(&a.task, &b.task));
    let predicate = match query.filter {
        TodoFilter::All => None,
        TodoFilter::Incomplete => Some(TaskFilters::incomplete()),
        TodoFilter::Completed => Some(TaskFilters::completed()),
        TodoFilter::PriorityA => Some(TaskFilters::by_priority(Priority('A'))),
        TodoFilter::PriorityB => Some(TaskFilters::by_priority(Priority('B'))),
        TodoFilter::PriorityC => Some(TaskFilters::by_priority(Priority('C'))),
    };
    let search = query.search.to_lowercase();
    let collapsed = query.collapsed.iter().copied().collect();
    let matches = |task: &Task, tags: &[String]| {
        predicate.as_ref().is_none_or(|p| p(task))
            && matches_task(task, &search)
            && query.tags.iter().all(|tag| tags.contains(tag))
    };
    for root in roots {
        append_visible(root, 0, &matches, &collapsed, &mut page.rows);
    }
    page
}

#[derive(uniffi::Enum)]
pub enum TodoEdit {
    Add {
        text: String,
    },
    Toggle {
        line: u64,
    },
    Edit {
        line: u64,
        description: String,
        priority: Option<String>,
        date: Option<String>,
    },
    Subtask {
        line: u64,
    },
    Delete {
        line: u64,
    },
    Restore {
        deleted: TodoDeletion,
    },
}

#[derive(Clone, uniffi::Record)]
pub struct TodoDeletion {
    pub line: u64,
    pub text: String,
}

#[derive(uniffi::Record)]
pub struct TodoChange {
    pub source: String,
    pub line: u64,
    pub deleted: Option<TodoDeletion>,
}

#[allow(
    clippy::needless_pass_by_value,
    reason = "Also used as Result::map_err callback"
)]
fn invalid(message: impl ToString) -> VaultError {
    VaultError::File {
        message: message.to_string(),
    }
}

fn single_line(text: &str) -> Result<&str, VaultError> {
    let text = text.trim();
    if text.is_empty() || text.contains(['\n', '\r']) {
        return Err(invalid("Enter a single task"));
    }
    Ok(text)
}

fn update_task(task: &mut Task, edit: TodoEdit) -> Result<(), VaultError> {
    let today = time::OffsetDateTime::now_utc().date();
    match edit {
        TodoEdit::Add { .. } => {
            task.creation_date.get_or_insert(today);
        }
        TodoEdit::Toggle { .. } => {
            task.completed = !task.completed;
            task.completion_date = task.completed.then_some(today);
        }
        TodoEdit::Edit {
            description,
            priority,
            date,
            ..
        } => {
            task.description = description;
            let parsed = TodoTxtParser::new()
                .parse_line(single_line(&task.description)?)
                .map_err(invalid)?;
            task.extensions = parsed.extensions;
            task.priority = priority
                .map(|p| Priority::from_token(&p))
                .transpose()
                .map_err(invalid)?;
            task.creation_date = date
                .map(|d| {
                    time::Date::parse(
                        &d,
                        time::macros::format_description!("[year]-[month]-[day]"),
                    )
                })
                .transpose()
                .map_err(invalid)?;
        }
        _ => return Err(invalid("Invalid task operation")),
    }
    Ok(())
}

fn write_line(lines: &mut Vec<String>, index: usize, mut raw: String, end: &str, inserting: bool) {
    if inserting {
        if index < lines.len() || lines.last().is_some_and(|s| s.ends_with('\n')) {
            raw.push_str(end);
        }
        if index == lines.len()
            && let Some(last) = lines.last_mut()
            && !last.ends_with('\n')
        {
            last.push_str(end);
        }
        lines.insert(index, raw);
    } else if let Some(old) = lines.get_mut(index) {
        if old.ends_with("\r\n") {
            raw.push_str("\r\n");
        } else if old.ends_with('\n') {
            raw.push('\n');
        }
        *old = raw;
    }
}

fn indentation(line: &str) -> &str {
    line.strip_suffix(line.trim_start_matches([' ', '\t']))
        .unwrap_or_default()
}

// Blank lines between tasks do not break their hierarchy. Leave trailing blank
// lines outside the subtree so removing its last task preserves the separator.
fn subtree_end(lines: &[String], index: usize, prefix: &str) -> usize {
    let depth = prefix.chars().count();
    let mut end = index.saturating_add(1);
    for (i, line) in lines.iter().enumerate().skip(end) {
        if line.trim().is_empty() {
            continue;
        }
        if indentation(line).chars().count() <= depth {
            break;
        }
        end = i.saturating_add(1);
    }
    end
}

fn child_indent(lines: &[String], parent: usize, end: usize, prefix: &str) -> String {
    if let Some(child) = lines
        .get(parent.saturating_add(1)..end)
        .unwrap_or_default()
        .iter()
        .filter(|line| !line.trim().is_empty())
        .min_by_key(|line| indentation(line).len())
    {
        return indentation(child).into();
    }
    let mut previous = "";
    let unit = lines
        .iter()
        .filter(|line| !line.trim().is_empty())
        .find_map(|line| {
            let current = indentation(line);
            let deeper = current
                .strip_prefix(previous)
                .filter(|suffix| !suffix.is_empty());
            previous = current;
            deeper
        })
        .unwrap_or(" ");
    format!("{prefix}{unit}")
}

/// # Errors
/// Returns an error for an invalid edit or stale line. The input source is immutable.
#[uniffi::export]
pub fn change_todo(source: &str, edit: TodoEdit) -> Result<TodoChange, VaultError> {
    let mut lines: Vec<String> = source.split_inclusive('\n').map(str::to_owned).collect();
    let end = if source.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let number = match &edit {
        TodoEdit::Add { .. } => u64::try_from(lines.len()).unwrap_or(u64::MAX),
        TodoEdit::Restore { deleted } => deleted.line,
        TodoEdit::Delete { line }
        | TodoEdit::Subtask { line }
        | TodoEdit::Edit { line, .. }
        | TodoEdit::Toggle { line } => *line,
    };
    let mut index = usize::try_from(number).map_err(invalid)?;
    let parser = TodoTxtParser::new();

    let existing = || {
        lines
            .get(index)
            .ok_or_else(|| invalid("Task no longer exists"))
    };
    let mut deleted = None;
    match edit {
        TodoEdit::Restore { deleted: undo } => {
            if index > lines.len() {
                return Err(invalid("Task location changed"));
            }
            lines.insert(index, undo.text);
        }
        TodoEdit::Delete { .. } => {
            let raw = existing()?;
            parser.parse_line(raw).map_err(invalid)?;
            let end = subtree_end(&lines, index, indentation(raw));
            let removed = lines.drain(index..end).collect::<String>();
            deleted = Some(TodoDeletion {
                line: number,
                text: removed,
            });
        }
        TodoEdit::Subtask { .. } => {
            let raw = existing()?;
            parser.parse_line(raw).map_err(invalid)?;
            let prefix = indentation(raw);
            let after = subtree_end(&lines, index, prefix);
            let prefix = child_indent(&lines, index, after, prefix);
            let date = time::OffsetDateTime::now_utc().date();
            write_line(
                &mut lines,
                after,
                format!("{prefix}{date} New subtask"),
                end,
                true,
            );
            index = after;
        }
        other => {
            let inserting = matches!(other, TodoEdit::Add { .. });
            let mut task = if let TodoEdit::Add { text } = &other {
                parser.parse_line(single_line(text)?).map_err(invalid)?
            } else {
                parser.parse_line(existing()?).map_err(invalid)?
            };
            if let TodoEdit::Edit {
                description,
                priority,
                date,
                ..
            } = &other
                && description == &task.description
                && *priority == task.priority.map(|p| p.as_char().to_string())
                && *date == task.creation_date.map(|d| d.to_string())
            {
                return Ok(TodoChange {
                    source: source.into(),
                    line: number,
                    deleted: None,
                });
            }
            update_task(&mut task, other)?;
            let raw = TodoTxtSerializer::new()
                .serialize_tasks(&[task])
                .map_err(invalid)?;
            let raw = if inserting {
                raw
            } else {
                format!("{}{}", indentation(existing()?), raw.trim_start())
            };
            write_line(&mut lines, index, raw, end, inserting);
        }
    }
    Ok(TodoChange {
        source: lines.concat(),
        line: u64::try_from(index).unwrap_or(number),
        deleted,
    })
}
