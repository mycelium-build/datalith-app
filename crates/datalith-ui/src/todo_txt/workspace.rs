use std::cmp::Ordering;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

use conv::{UnwrapOrSaturate, ValueFrom};
use txtodo::{Priority, Task, TaskPatch, TodoOptions, TodoTxt, TodoTxtParser, TodoTxtSerializer};

use super::{FilterKind, FocusTarget, MutationOutcome, SortKind, matches_task, today_string};
use crate::handler::ReloadOutcome;

pub struct TodoTxtWorkspace {
    todo: TodoTxt,
    source: String,
    lines: Vec<usize>,
    path: PathBuf,
    search_query: String,
    filter: FilterKind,
    sort: Option<SortKind>,
    sort_descending: bool,
    expanded: HashSet<usize>,
    selected: Option<usize>,
    parse_errors: Vec<String>,
    add_error: Option<String>,
    read_only: bool,
}

impl TodoTxtWorkspace {
    #[must_use]
    pub fn open(path: &Path) -> Self {
        let mut read_only = datalith_vault::source::is_read_only(path);
        let mut parse_errors = Vec::new();
        let source = datalith_vault::source::read_to_string(path).unwrap_or_else(|error| {
            read_only = true;
            parse_errors.push(error.to_string());
            String::new()
        });
        // The default options have no extensions to initialize. Only the workspace writes.
        #[allow(clippy::expect_used)]
        let mut todo = TodoTxt::new(TodoOptions::default()).expect("Failed to create TodoTxt");
        let (tasks, lines) = parse_rows(&source, &mut parse_errors);
        todo.tasks = tasks;
        let expanded = todo
            .list()
            .iter()
            .enumerate()
            .filter_map(|(index, task)| (!task.subtasks.is_empty()).then_some(index))
            .collect();
        Self {
            todo,
            path: path.to_owned(),
            source,
            lines,
            search_query: String::new(),
            filter: FilterKind::All,
            sort: Some(SortKind::DateCreated),
            sort_descending: false,
            expanded,
            selected: None,
            parse_errors,
            add_error: None,
            read_only,
        }
    }

    /// An isolated, read-only sample with no filesystem destination.
    pub(crate) fn from_content(content: &str) -> anyhow::Result<Self> {
        let mut todo = TodoTxt::new(TodoOptions::default())?;
        todo.tasks = TodoTxtParser::new().parse_file(content)?;
        Ok(Self {
            todo,
            path: PathBuf::new(),
            source: content.to_owned(),
            lines: Vec::new(),
            search_query: String::new(),
            filter: FilterKind::All,
            sort: Some(SortKind::DateCreated),
            sort_descending: false,
            expanded: HashSet::new(),
            selected: None,
            parse_errors: Vec::new(),
            add_error: None,
            read_only: true,
        })
    }

    #[must_use]
    pub fn tasks(&self) -> Vec<&Task> {
        self.todo.list()
    }
    #[must_use]
    pub fn task(&self, index: usize) -> Option<&Task> {
        self.todo.list().get(index).copied()
    }
    #[must_use]
    pub fn task_count(&self) -> usize {
        self.todo.list().len()
    }
    #[must_use]
    pub fn completed_count(&self) -> usize {
        self.todo
            .list()
            .iter()
            .filter(|task| task.completed)
            .count()
    }
    #[must_use]
    pub const fn parse_error_count(&self) -> usize {
        self.parse_errors.len()
    }
    #[must_use]
    pub fn warning(&self) -> Option<String> {
        let count = self.parse_error_count();
        self.add_error
            .clone()
            .or_else(|| (count > 0).then(|| format!("{count} line(s) failed to parse")))
    }

    #[must_use]
    pub const fn selected(&self) -> Option<usize> {
        self.selected
    }
    #[must_use]
    pub fn is_expanded(&self, index: usize) -> bool {
        self.expanded.contains(&index)
    }
    #[must_use]
    pub const fn sort_descending(&self) -> bool {
        self.sort_descending
    }
    #[must_use]
    pub const fn is_read_only(&self) -> bool {
        self.read_only
    }

    pub fn set_search_query(&mut self, query: String) {
        self.search_query = query;
    }
    pub const fn set_filter(&mut self, filter: FilterKind) {
        self.filter = filter;
    }
    pub const fn set_sort(&mut self, sort: Option<SortKind>) {
        self.sort = sort;
    }
    pub const fn toggle_sort_direction(&mut self) {
        self.sort_descending = !self.sort_descending;
    }
    pub fn toggle_expanded(&mut self, index: usize) {
        if !self.expanded.remove(&index) {
            self.expanded.insert(index);
        }
    }

    pub fn reload_from_disk(&mut self) -> anyhow::Result<ReloadOutcome> {
        if self.read_only {
            return Ok(ReloadOutcome::Unchanged);
        }
        let disk_content = datalith_vault::source::read_to_string(&self.path)?;
        if disk_content == self.source {
            return Ok(ReloadOutcome::Unchanged);
        }
        self.source = disk_content;
        self.parse_errors.clear();
        (self.todo.tasks, self.lines) = parse_rows(&self.source, &mut self.parse_errors);
        self.expanded = self
            .todo
            .list()
            .iter()
            .enumerate()
            .filter_map(|(index, task)| (!task.subtasks.is_empty()).then_some(index))
            .collect();
        if self
            .selected
            .is_some_and(|index| index >= self.task_count())
        {
            self.selected = self.task_count().checked_sub(1);
        }
        Ok(ReloadOutcome::Reloaded)
    }

    // A flat task index is not a file line. Splice only the requested rows so
    // blank lines and lines rejected by the parser survive every operation.
    fn change(
        &mut self,
        index: usize,
        edit: impl FnOnce(&mut TodoTxt) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        let before = self.task_count();
        edit(&mut self.todo)?;
        let result = self.write_change(index, before);
        if result.is_err() {
            self.parse_errors.clear();
            (self.todo.tasks, self.lines) = parse_rows(&self.source, &mut self.parse_errors);
        }
        result
    }

    fn write_change(&mut self, index: usize, before: usize) -> anyhow::Result<()> {
        let mut raw = self
            .source
            .split_inclusive('\n')
            .map(str::to_owned)
            .collect::<Vec<_>>();
        let count = self.task_count();
        if count < before {
            let removed = before.saturating_sub(count);
            for row in self.lines.iter().skip(index).take(removed).rev() {
                raw.remove(*row);
            }
        } else {
            let task = self
                .task(index)
                .ok_or_else(|| anyhow::anyhow!("Missing task"))?;
            let mut line = TodoTxtSerializer::new()
                .serialize_task(task)?
                .into_iter()
                .next()
                .ok_or_else(|| anyhow::anyhow!("Missing task text"))?;
            if count == before {
                let previous = self
                    .lines
                    .get(index)
                    .and_then(|i| raw.get_mut(*i))
                    .ok_or_else(|| anyhow::anyhow!("Missing task line"))?;
                if previous.ends_with('\n') {
                    line.push('\n');
                }
                *previous = line;
            } else {
                let at = if task.indent_level == 0 {
                    raw.len()
                } else {
                    index
                        .checked_sub(1)
                        .and_then(|i| self.lines.get(i))
                        .map_or(raw.len(), |i| i.saturating_add(1))
                };
                if at == raw.len()
                    && let Some(last) = raw.last_mut()
                    && !last.ends_with('\n')
                {
                    last.push('\n');
                }
                line.push('\n');
                raw.insert(at, line);
            }
        }
        let source = raw.concat();
        let mut errors = Vec::new();
        let (tasks, lines) = parse_rows(&source, &mut errors);
        anyhow::ensure!(lines.len() == count, "The edit changed the number of tasks");
        anyhow::ensure!(
            datalith_vault::source::read_to_string(&self.path)? == self.source,
            "Task list changed"
        );
        datalith_vault::file_ops::write_atomic(&self.path, source.as_bytes())?;
        self.source = source;
        self.todo.tasks = tasks;
        self.lines = lines;
        self.parse_errors = errors;
        Ok(())
    }

    pub fn add_task(&mut self, description: &str) -> bool {
        if self.read_only {
            return false;
        }
        let description = description.trim();
        if description.is_empty() {
            return false;
        }
        if let Err(error) = self.change(self.task_count(), |todo| {
            Ok(todo.add(format!("{} {description}", today_string()))?)
        }) {
            let _ = self.reload_from_disk();
            self.add_error = Some(format!("Task not added: {error}"));
            return false;
        }
        self.add_error = None;
        true
    }

    pub fn toggle_complete(&mut self, index: usize) -> anyhow::Result<()> {
        if self.read_only {
            return Ok(());
        }
        if let Some(task) = self.task(index) {
            if task.completed {
                self.change(index, |todo| Ok(todo.unmark([index_as_i64(index)])?))?;
            } else {
                self.change(index, |todo| Ok(todo.mark([index_as_i64(index)])?))?;
            }
        }
        Ok(())
    }

    pub fn add_subtask(&mut self, parent_index: usize) -> MutationOutcome {
        if self.read_only {
            return MutationOutcome::default();
        }
        let Some(parent) = self.task(parent_index) else {
            return MutationOutcome::default();
        };
        // Unlikely user will have more than usize::MAX
        let insert_at = parent_index.saturating_add(1);
        let raw = format!(
            "{}{} New subtask",
            " ".repeat(parent.indent_level.saturating_add(1)),
            today_string()
        );
        if let Err(error) = self.change(insert_at, |todo| {
            Ok(todo.insert(index_as_i64(insert_at), raw)?)
        }) {
            self.parse_errors
                .push(format!("Add subtask failed: {error}"));
            return MutationOutcome::default();
        }
        self.shift_expanded_after_insert(insert_at);
        self.expanded.insert(parent_index);
        if self.selected.is_some_and(|selected| selected >= insert_at) {
            self.selected = self.selected.map(|selected| selected.saturating_add(1));
        }
        MutationOutcome {
            focus: Some(FocusTarget::Task(insert_at)),
        }
    }

    pub fn delete_task(&mut self, index: usize) -> anyhow::Result<MutationOutcome> {
        if self.read_only {
            return Ok(MutationOutcome::default());
        }
        let old_len = self.task_count();
        self.change(index, |todo| Ok(todo.remove([index_as_i64(index)])?))?;
        let new_len = self.task_count();
        let removed = old_len.saturating_sub(new_len);

        let old_expanded = std::mem::take(&mut self.expanded);
        for expanded in old_expanded {
            if expanded < index {
                self.expanded.insert(expanded);
            } else if expanded >= index.saturating_add(removed) {
                self.expanded.insert(expanded.saturating_sub(removed));
            }
        }

        if let Some(selected) = self.selected {
            if selected >= new_len && new_len > 0 {
                self.selected = Some(new_len.saturating_sub(1));
            } else if selected >= index.saturating_add(removed) {
                self.selected = Some(selected.saturating_sub(removed));
            }
        }

        let focus = if new_len == 0 {
            Some(FocusTarget::Search)
        } else if index > 0 {
            Some(FocusTarget::Task(index.saturating_sub(1)))
        } else {
            Some(FocusTarget::Task(0))
        };
        Ok(MutationOutcome { focus })
    }

    pub fn update_description(&mut self, index: usize, value: &str) {
        if self.read_only {
            return;
        }
        let parsed = TodoTxtParser::new().parse_line(value).ok();
        self.update(
            index,
            TaskPatch {
                description: Some(
                    parsed
                        .as_ref()
                        .map_or_else(|| value.to_string(), |t| t.description.clone()),
                ),
                projects: parsed.as_ref().map(|t| t.projects.clone()),
                contexts: parsed.as_ref().map(|t| t.contexts.clone()),
                extensions: parsed.map(|t| t.extensions),
                ..Default::default()
            },
        );
    }

    pub fn update_date(&mut self, index: usize, value: &str) {
        if self.read_only {
            return;
        }
        self.update(
            index,
            TaskPatch {
                creation_date: Some(super::parse_date(value)),
                ..Default::default()
            },
        );
    }

    pub fn update_priority(&mut self, index: usize, value: &str) {
        if self.read_only {
            return;
        }
        let priority = if value.is_empty() {
            None
        } else {
            Priority::from_token(value).ok()
        };
        self.update(
            index,
            TaskPatch {
                priority: Some(priority),
                ..Default::default()
            },
        );
    }

    fn update(&mut self, index: usize, patch: TaskPatch) {
        if self.read_only {
            return;
        }
        if let Err(error) = self.change(index, |todo| Ok(todo.update(index_as_i64(index), patch)?))
        {
            self.parse_errors.push(format!("Save failed: {error}"));
        }
    }

    #[must_use]
    pub fn visible_tasks(&self) -> Vec<(usize, bool)> {
        let flat = self.todo.list();
        let query = self.search_query.to_lowercase();
        let filter = self.filter.predicate();
        let mut subtree_match = vec![false; flat.len()];
        for index in (0..flat.len()).rev() {
            let Some(task) = flat.get(index) else {
                continue;
            };
            let own_match = filter.as_ref().is_none_or(|predicate| predicate(task))
                && (query.is_empty() || matches_task(task, &query));
            let child_match = ((index.saturating_add(1))..flat.len())
                .take_while(|&child| {
                    flat.get(child)
                        .is_some_and(|child_task| child_task.indent_level > task.indent_level)
                })
                .any(|child| subtree_match.get(child).copied().unwrap_or(false));
            if let Some(cell) = subtree_match.get_mut(index) {
                *cell = own_match || child_match;
            }
        }
        let mut visible = Vec::new();
        let mut collapsed_depth = None;
        for (index, task) in flat.iter().enumerate() {
            if let Some(depth) = collapsed_depth {
                if task.indent_level > depth {
                    continue;
                }
                collapsed_depth = None;
            }
            if !subtree_match.get(index).copied().unwrap_or(false) {
                continue;
            }
            visible.push(index);
            if !task.subtasks.is_empty() && !self.expanded.contains(&index) {
                collapsed_depth = Some(task.indent_level);
            }
        }
        if let Some(sort) = self.sort {
            let sorter = sort.sorter(self.sort_descending);
            let mut groups: Vec<(usize, Vec<usize>)> = Vec::new();
            for &index in &visible {
                let Some(task) = flat.get(index) else {
                    continue;
                };
                if task.indent_level == 0 {
                    groups.push((index, vec![index]));
                } else if let Some((_, group)) = groups.last_mut() {
                    group.push(index);
                }
            }
            groups.sort_by(|(a, _), (b, _)| {
                let Some(left) = flat.get(*a) else {
                    return Ordering::Equal;
                };
                let Some(right) = flat.get(*b) else {
                    return Ordering::Equal;
                };
                sorter(left, right)
            });
            visible = groups.into_iter().flat_map(|(_, group)| group).collect();
        }
        visible
            .into_iter()
            .map(|index| {
                (
                    index,
                    flat.get(index).is_some_and(|task| {
                        !task.subtasks.is_empty() && self.expanded.contains(&index)
                    }),
                )
            })
            .collect()
    }

    fn shift_expanded_after_insert(&mut self, at: usize) {
        self.expanded = std::mem::take(&mut self.expanded)
            .into_iter()
            .map(|index| {
                if index >= at {
                    index.saturating_add(1)
                } else {
                    index
                }
            })
            .collect();
    }
}

fn parse_rows(source: &str, errors: &mut Vec<String>) -> (Vec<Task>, Vec<usize>) {
    let parser = TodoTxtParser::new();
    let mut lines = Vec::new();
    let mut valid = String::new();
    for (index, line) in source
        .lines()
        .enumerate()
        .filter(|(_, l)| !l.trim().is_empty())
    {
        if let Err(error) = parser.parse_line(line) {
            errors.push(error.to_string());
            continue;
        }
        lines.push(index);
        valid.push_str(line);
        valid.push('\n');
    }
    match parser.parse_file(&valid) {
        Ok(tasks) => (tasks, lines),
        Err(error) => {
            errors.push(error.to_string());
            (Vec::new(), Vec::new())
        }
    }
}

fn index_as_i64(index: usize) -> i64 {
    i64::value_from(index).unwrap_or_saturate()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn adding_to_a_list_with_a_bad_date_preserves_the_original_file() {
        let path = std::env::temp_dir().join(format!("{}.todotxt", rand::random::<u64>()));
        let original = "Water\n\n2026-02-31 Invalid\nCall  Ana\n";
        fs::write(&path, original).unwrap();
        let mut list = TodoTxtWorkspace::open(&path);
        list.add_task("Milk");
        let bytes = fs::read(&path).unwrap();
        fs::remove_file(path).unwrap();
        assert!(bytes.starts_with(original.as_bytes()), "{bytes:?}");
        assert_eq!(list.task_count(), 3);
        assert_eq!(list.parse_error_count(), 1);
        assert!(
            String::from_utf8(bytes)
                .unwrap()
                .trim_end()
                .ends_with(" Milk")
        );
    }

    #[test]
    fn edits_address_only_valid_rows_even_after_sorting() {
        let path = std::env::temp_dir().join(format!("{}.todotxt", rand::random::<u64>()));
        let prefix = "# Plan  été\nWater\n\n2026-02-31 Invalid\n";
        let suffix = "\n\nCall  Ana\n";
        let original = format!("{prefix}Buy tea{suffix}");
        fs::write(&path, &original).unwrap();
        let mut list = TodoTxtWorkspace::open(&path);
        assert_eq!(list.parse_error_count(), 1);
        assert_eq!(list.task_count(), 4);
        list.toggle_sort_direction();
        let index = list
            .visible_tasks()
            .into_iter()
            .find(|(i, _)| list.task(*i).unwrap().description == "Buy tea")
            .unwrap()
            .0;
        assert_eq!(fs::read(&path).unwrap(), original.as_bytes());
        list.toggle_complete(index).unwrap();
        let checked = fs::read_to_string(&path).unwrap();
        assert!(checked.starts_with(&format!("{prefix}x ")));
        assert!(checked.ends_with(&format!(" Buy tea{suffix}")));
        list.toggle_complete(index).unwrap();
        list.update_description(index, "Buy coffee");
        assert_eq!(
            fs::read(&path).unwrap(),
            format!("{prefix}Buy coffee{suffix}").as_bytes()
        );
        list.delete_task(index).unwrap();
        let bytes = fs::read(&path).unwrap();
        fs::remove_file(path).unwrap();
        assert_eq!(bytes, format!("{prefix}\nCall  Ana\n").as_bytes());
    }

    #[test]
    fn invalid_lines_survive_changes_to_the_surrounding_subtree() {
        let path = std::env::temp_dir().join(format!("{}.todotxt", rand::random::<u64>()));
        let invalid = "2026-02-31 Invalid\r\n";
        let children = "\tFirst\r\n\tSecond\r\n";
        let tail = "\r\nNext  item";
        let rest = format!("{invalid}{children}{tail}");
        fs::write(&path, format!("Parent\n{rest}")).unwrap();
        let mut list = TodoTxtWorkspace::open(&path);
        list.toggle_complete(0).unwrap();
        let checked = fs::read_to_string(&path).unwrap();
        assert!(checked.starts_with("x "));
        assert!(checked.ends_with(&format!(" Parent\n{rest}")));
        list.add_subtask(0);
        let added = fs::read_to_string(&path).unwrap();
        assert!(added.starts_with(checked.lines().next().unwrap()));
        assert!(added.ends_with(&format!(" New subtask\n{rest}")));
        list.delete_task(0).unwrap();
        let bytes = fs::read(&path).unwrap();
        fs::remove_file(path).unwrap();
        assert_eq!(bytes, format!("{invalid}{tail}").as_bytes());
        assert_eq!(list.parse_error_count(), 1);
    }

    #[test]
    fn concurrent_add_reloads_the_file_and_keeps_the_warning_until_retry() {
        let path = std::env::temp_dir().join(format!("{}.todotxt", rand::random::<u64>()));
        fs::write(&path, "Water\n").unwrap();
        let mut list = TodoTxtWorkspace::open(&path);
        let external = "External\n\nCall  Ana\n";
        fs::write(&path, external).unwrap();
        list.add_task("Milk");
        assert_eq!(fs::read(&path).unwrap(), external.as_bytes());
        assert_eq!(list.task(0).unwrap().description, "External");
        assert_eq!(list.task_count(), 2);
        assert_eq!(list.parse_error_count(), 0);
        assert_eq!(list.reload_from_disk().unwrap(), ReloadOutcome::Unchanged);
        assert!(list.warning().unwrap().contains("Task not added"));
        list.add_task("Milk");
        let bytes = fs::read(&path).unwrap();
        fs::remove_file(path).unwrap();
        assert!(bytes.starts_with(external.as_bytes()));
        assert!(
            String::from_utf8(bytes)
                .unwrap()
                .trim_end()
                .ends_with(" Milk")
        );
        assert!(list.warning().is_none());
    }
}
