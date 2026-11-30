mod edit;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, HashSet};

use datalith_core::todo_txt::{FilterKind, SortKind, visible_tasks};
use txtodo::{Task, TodoOptions, TodoTxt, TodoTxtParser};

use crate::{FfiError, Result};
pub use edit::*;

#[derive(Clone, Debug, uniffi::Record)]
pub struct TodoTask {
    /// Preorder index in this source revision.
    pub id: i32,
    /// Zero-based physical line, including blank lines.
    pub line: i32,
    pub done: bool,
    pub priority: Option<String>,
    pub creation_date: Option<String>,
    pub due: Option<String>,
    pub description: String,
    pub projects: Vec<String>,
    pub contexts: Vec<String>,
    pub depth: i32,
    pub children: Vec<i32>,
}

#[derive(Clone, Copy, Default, uniffi::Enum)]
pub enum TodoStatus {
    #[default]
    All,
    Incomplete,
    Completed,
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

#[derive(Clone, Default, uniffi::Record)]
pub struct TodoQuery {
    pub search: String,
    pub status: TodoStatus,
    pub priority: Option<String>,
    pub tags: Vec<String>,
    pub sort: TodoSort,
    pub reverse: bool,
    pub collapsed: Vec<i32>,
}

#[derive(uniffi::Record)]
pub struct TodoTag {
    pub token: String,
    pub count: i32,
}

#[derive(uniffi::Record)]
pub struct TodoPage {
    pub tasks: Vec<TodoTask>,
    pub visible: Vec<i32>,
    pub tags: Vec<TodoTag>,
    pub completed: i32,
}

fn document(source: &str) -> Result<TodoTxt> {
    let mut todo = TodoTxt::new(TodoOptions::default()).map_err(FfiError::from_error)?;
    todo.tasks = TodoTxtParser::new()
        .parse_file(source)
        .map_err(FfiError::from_error)?;
    Ok(todo)
}

// txtodo truncates hyphenated names. Keep the desktop's per-kind inheritance,
// while using complete tokens for Android's pills and tag filters.
fn tokens(description: &str, prefix: char, inherited: &[String]) -> Vec<String> {
    let mut tokens = Vec::new();
    for token in description
        .split_whitespace()
        .filter(|s| s.starts_with(prefix) && s.len() > 1)
    {
        if !tokens.iter().any(|t| t == token) {
            tokens.push(token.to_owned());
        }
    }
    if tokens.is_empty() {
        inherited.to_vec()
    } else {
        tokens
    }
}

fn records(flat: &[&Task], source: &str) -> Vec<TodoTask> {
    let lines = source
        .lines()
        .enumerate()
        .filter(|(_, s)| !s.trim().is_empty());
    let mut tasks: Vec<TodoTask> = Vec::with_capacity(flat.len());
    let mut ancestors: Vec<(usize, usize)> = Vec::new();
    for ((id, task), (line, _)) in flat.iter().enumerate().zip(lines) {
        while ancestors
            .last()
            .is_some_and(|(_, indent)| *indent >= task.indent_level)
        {
            ancestors.pop();
        }
        let parent = ancestors.last().map(|(id, _)| &mut tasks[*id]);
        let (projects, contexts) = match parent {
            Some(parent) => {
                parent.children.push(id as i32);
                (parent.projects.as_slice(), parent.contexts.as_slice())
            }
            None => (&[][..], &[][..]),
        };
        let row = TodoTask {
            id: id as i32,
            line: line as i32,
            done: task.completed,
            priority: task.priority.map(|p| p.as_char().to_string()),
            creation_date: task.creation_date.map(|d| d.to_string()),
            due: task.extensions.get("due").map(ToString::to_string),
            description: task.description.clone(),
            projects: tokens(&task.description, '+', projects),
            contexts: tokens(&task.description, '@', contexts),
            depth: ancestors.len() as i32,
            children: Vec::new(),
        };
        tasks.push(row);
        ancestors.push((id, task.indent_level));
    }
    tasks
}

#[uniffi::export]
pub fn parse_todo(source: &str) -> Result<Vec<TodoTask>> {
    Ok(records(&document(source)?.list(), source))
}

#[uniffi::export]
pub fn query_todo(source: &str, query: TodoQuery) -> Result<TodoPage> {
    let todo = document(source)?;
    let flat = todo.list();
    let tasks = records(&flat, source);
    let status = match query.status {
        TodoStatus::All => FilterKind::All,
        TodoStatus::Incomplete => FilterKind::Incomplete,
        TodoStatus::Completed => FilterKind::Completed,
    };
    let sort = match query.sort {
        TodoSort::Priority => SortKind::Priority,
        TodoSort::Date => SortKind::DateCreated,
        TodoSort::Description => SortKind::Description,
        TodoSort::Project => SortKind::Project,
        TodoSort::Context => SortKind::Context,
    };
    let collapsed: HashSet<_> = query.collapsed.into_iter().collect();
    let visible = visible_tasks(
        &flat,
        status,
        &query.search,
        Some(sort),
        query.reverse,
        |id| !collapsed.contains(&(id as i32)),
        |id| {
            let t = &tasks[id];
            query
                .priority
                .as_ref()
                .is_none_or(|p| t.priority.as_ref() == Some(p))
                && query
                    .tags
                    .iter()
                    .all(|tag| t.projects.contains(tag) || t.contexts.contains(tag))
        },
    )
    .into_iter()
    .map(|(id, _)| id as i32)
    .collect();
    let mut counts = BTreeMap::new();
    for task in &tasks {
        for token in task.projects.iter().chain(&task.contexts) {
            *counts.entry(token.clone()).or_default() += 1;
        }
    }
    let tags = counts
        .into_iter()
        .map(|(token, count)| TodoTag { token, count })
        .collect();
    let completed = tasks.iter().filter(|t| t.done).count() as i32;
    Ok(TodoPage {
        tasks,
        visible,
        tags,
        completed,
    })
}
