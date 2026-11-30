use std::ops::Range;

use datalith_core::todo_txt as model;
use txtodo::{Priority, TodoTxtSerializer};

use super::{FfiError, Result, document};

#[derive(uniffi::Enum)]
pub enum TodoEdit {
    Add { text: String },
    Toggle,
    SetText { text: String },
    SetPriority { priority: Option<String> },
    PriorityUp,
    PriorityDown,
    SetDate { date: Option<String> },
    AddSubtask,
    Delete,
}

#[derive(uniffi::Record)]
pub struct TodoDeletion {
    pub removed: i32,
    pub before: String,
    pub after: String,
}

#[derive(uniffi::Record)]
pub struct TodoChange {
    pub text: String,
    pub focus: Option<i32>,
    pub deletion: Option<TodoDeletion>,
}

#[uniffi::export]
pub fn undo_todo_delete(source: &str, deletion: TodoDeletion) -> Result<String> {
    if source != deletion.after {
        return Err(FfiError::from_error("Tasks changed since deletion"));
    }
    Ok(deletion.before)
}

fn line_ranges(source: &str) -> Vec<Range<usize>> {
    let mut offset = 0;
    source
        .split_inclusive('\n')
        .filter_map(|line| {
            let start = offset;
            offset += line.len();
            (!line.trim().is_empty()).then_some(start..offset)
        })
        .collect()
}

fn single_line(text: &str) -> Result<String> {
    // A soft line break in the sheet must never create another task on disk.
    let text = text
        .trim()
        .lines()
        .map(str::trim)
        .collect::<Vec<_>>()
        .join(" ");
    if text.is_empty() {
        return Err(FfiError::from_error("Enter a task description"));
    }
    Ok(text)
}

#[uniffi::export]
pub fn edit_todo(source: &str, id: Option<i32>, edit: TodoEdit) -> Result<TodoChange> {
    let mut todo = document(source)?;
    let lines = line_ranges(source);
    let index = if matches!(edit, TodoEdit::Add { .. }) {
        lines.len()
    } else {
        id.and_then(|id| usize::try_from(id).ok())
            .filter(|&id| id < lines.len())
            .ok_or_else(|| FfiError::from_error("Task no longer exists"))?
    };
    let insert = matches!(edit, TodoEdit::Add { .. } | TodoEdit::AddSubtask);
    let child = matches!(edit, TodoEdit::AddSubtask);
    let mut change = TodoChange {
        text: source.to_owned(),
        focus: None,
        deletion: None,
    };
    match edit {
        TodoEdit::Delete => {
            model::delete_task(&mut todo, index).map_err(FfiError::from_error)?;
            let removed = lines.len() - todo.list().len();
            change
                .text
                .replace_range(lines[index].start..lines[index + removed - 1].end, "");
            change.deletion = Some(TodoDeletion {
                removed: removed as i32,
                before: source.into(),
                after: change.text.clone(),
            });
            return Ok(change);
        }
        TodoEdit::Add { text } => model::add_task(&mut todo, &single_line(&text)?),
        TodoEdit::AddSubtask => model::add_subtask(&mut todo, index),
        TodoEdit::Toggle => model::toggle_complete(&mut todo, index),
        TodoEdit::SetText { text } => {
            let text = single_line(&text)?;
            if todo.list()[index].description == text {
                return Ok(change);
            }
            model::update(&mut todo, index, model::description_patch(&text))
        }
        TodoEdit::SetDate { date } => {
            if date
                .as_ref()
                .is_some_and(|date| model::parse_date(date).is_none())
            {
                return Err(FfiError::from_error("Invalid creation date"));
            }
            let patch = model::date_patch(date.as_deref().unwrap_or(""));
            if patch.creation_date == Some(todo.list()[index].creation_date) {
                return Ok(change);
            }
            model::update(&mut todo, index, patch)
        }
        TodoEdit::SetPriority { priority } => {
            if priority
                .as_ref()
                .is_some_and(|p| Priority::from_token(p).is_err())
            {
                return Err(FfiError::from_error("Invalid priority"));
            }
            let patch = model::priority_patch(priority.as_deref().unwrap_or(""));
            if patch.priority == Some(todo.list()[index].priority) {
                return Ok(change);
            }
            model::update(&mut todo, index, patch)
        }
        TodoEdit::PriorityUp | TodoEdit::PriorityDown => {
            let value = model::stepped_priority(
                todo.list()[index].priority,
                matches!(edit, TodoEdit::PriorityUp),
            );
            model::update(&mut todo, index, model::priority_patch(&value))
        }
    }
    .map_err(FfiError::from_error)?;
    let target = index + usize::from(child);
    let flat = todo.list();
    let task = flat[target];
    if task.completed
        && task.creation_date.is_some()
        && task.completion_date.is_none()
        && task.priority.is_none()
    {
        return Err(FfiError::from_error(
            "todo.txt needs a completion date or priority to distinguish this creation date",
        ));
    }
    // Extensions are already present verbatim in the description. Serialize just the
    // edited line: inherited extensions and descendants belong to other source lines.
    let row = txtodo::Task {
        description: task.description.clone(),
        completed: task.completed,
        priority: task.priority,
        completion_date: task.completion_date,
        creation_date: task.creation_date,
        indent_level: task.indent_level,
        raw: String::new(),
        projects: Vec::new(),
        contexts: Vec::new(),
        extensions: Default::default(),
        subtasks: Vec::new(),
        parent: None,
    };
    let line = TodoTxtSerializer::new()
        .serialize_tasks(&[row])
        .map_err(FfiError::from_error)?;
    if insert {
        // Keep all untouched bytes, including CRLF, separators and EOF convention.
        let newline = if source.contains("\r\n") {
            "\r\n"
        } else {
            "\n"
        };
        let offset = if child {
            lines[index].end
        } else {
            source.len()
        };
        let before = if offset > 0 && !source[..offset].ends_with('\n') {
            newline
        } else {
            ""
        };
        let after = if offset < source.len() || source.ends_with('\n') {
            newline
        } else {
            ""
        };
        change
            .text
            .insert_str(offset, &format!("{before}{line}{after}"));
        if child {
            change.focus = Some(target as i32);
        }
    } else {
        let range = &lines[index];
        let len = source[range.clone()].trim_end_matches(['\r', '\n']).len();
        change
            .text
            .replace_range(range.start..range.start + len, &line);
    }
    Ok(change)
}
