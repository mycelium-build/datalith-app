use txtodo::{Priority, TaskPatch, TodoTxt, TodoTxtParser, TxtodoError};

use super::{parse_date, today_string};

pub const PRIORITY_VALUES: [Option<char>; 6] =
    [None, Some('A'), Some('B'), Some('C'), Some('D'), Some('E')];

#[must_use]
pub fn stepped_priority(current: Option<Priority>, up: bool) -> String {
    let current_idx = current
        .and_then(|p| {
            PRIORITY_VALUES
                .iter()
                .position(|&item| item == Some(p.as_char()))
        })
        .unwrap_or(0);
    let max_idx = PRIORITY_VALUES.len().saturating_sub(1);
    let new_idx = if up {
        current_idx.checked_sub(1).unwrap_or(max_idx)
    } else {
        current_idx
            .checked_add(1)
            .filter(|&n| n < PRIORITY_VALUES.len())
            .unwrap_or(0)
    };
    PRIORITY_VALUES
        .get(new_idx)
        .copied()
        .unwrap_or_default()
        .map_or_default(|priority| format!("({priority})"))
}

fn index_as_i64(index: usize) -> i64 {
    i64::try_from(index).unwrap_or(i64::MAX)
}

/// # Errors
/// Returns the parser or auto-save error.
pub fn add_task(todo: &mut TodoTxt, description: &str) -> Result<(), TxtodoError> {
    let description = description.trim();
    if description.is_empty() {
        return Ok(());
    }
    todo.add(format!("{} {description}", today_string()))
}

/// # Errors
/// Returns an error if marking or saving fails.
pub fn toggle_complete(todo: &mut TodoTxt, index: usize) -> Result<(), TxtodoError> {
    if let Some(task) = todo.list().get(index) {
        if task.completed {
            todo.unmark([index_as_i64(index)])?;
        } else {
            todo.mark([index_as_i64(index)])?;
        }
    }
    Ok(())
}

/// # Errors
/// Returns the parser or auto-save error.
pub fn add_subtask(todo: &mut TodoTxt, parent_index: usize) -> Result<(), TxtodoError> {
    if let Some(parent) = todo.list().get(parent_index) {
        let raw = format!(
            "{}{} New subtask",
            " ".repeat(parent.indent_level.saturating_add(1)),
            today_string()
        );
        todo.insert(index_as_i64(parent_index.saturating_add(1)), raw)?;
    }
    Ok(())
}

/// # Errors
/// Returns an error for an invalid index or failed save.
pub fn delete_task(todo: &mut TodoTxt, index: usize) -> Result<(), TxtodoError> {
    todo.remove([index_as_i64(index)])
}

/// # Errors
/// Returns an error for an invalid index or failed save.
pub fn update(todo: &mut TodoTxt, index: usize, patch: TaskPatch) -> Result<(), TxtodoError> {
    todo.update(index_as_i64(index), patch)
}

#[must_use]
pub fn description_patch(value: &str) -> TaskPatch {
    let value = value.trim();
    // The description is kept as typed: a leading date, priority or `x ` is part of it. Its tags
    // are read behind a creation date, which the parser takes instead.
    let parsed = TodoTxtParser::new()
        .parse_line(&format!("2000-01-01 {value}"))
        .ok();
    TaskPatch {
        description: Some(value.to_owned()),
        projects: parsed.as_ref().map(|t| t.projects.clone()),
        contexts: parsed.as_ref().map(|t| t.contexts.clone()),
        extensions: parsed.map(|t| t.extensions),
        ..Default::default()
    }
}

#[must_use]
pub fn priority_patch(value: &str) -> TaskPatch {
    TaskPatch {
        priority: Some(Priority::from_token(value).ok()),
        ..Default::default()
    }
}

#[must_use]
pub fn date_patch(value: &str) -> TaskPatch {
    TaskPatch {
        creation_date: Some(parse_date(value)),
        ..Default::default()
    }
}
