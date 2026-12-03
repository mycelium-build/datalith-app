//! A todo.txt list as an app shows it: its tasks, the search, filter and sort, which parents are
//! expanded, and the edits, with the expansion following inserts and deletes.
//!
//! Two modes share every rule:
//! - **File** (the desktop): the list loads and saves itself through `txtodo` (`with_todo`).
//! - **Source** (mobile, `from_source`): the list holds the file's text and each edit rewrites only
//!   the lines it changes, so every other byte (blank lines, CRLF, the last line's end) is kept.
//!   The caller writes [`TodoTxtWorkspace::source`] to the file.

use std::collections::HashSet;
use std::ops::Range;
use std::path::{Path, PathBuf};

use txtodo::{Task, TodoOptions, TodoTxt, TodoTxtParser, TodoTxtSerializer};

use super::{FilterKind, SortKind, today_string};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusTarget {
    Task(usize),
    Search,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct MutationOutcome {
    pub focus: Option<FocusTarget>,
}

pub struct TodoTxtWorkspace {
    todo: TodoTxt,
    path: PathBuf,
    /// Source mode: the text of the file, which edits patch line by line.
    source: Option<String>,
    search_query: String,
    filter: FilterKind,
    sort: Option<SortKind>,
    sort_descending: bool,
    expanded: HashSet<usize>,
    selected: Option<usize>,
    parse_errors: Vec<String>,
    read_only: bool,
}

impl std::fmt::Debug for TodoTxtWorkspace {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TodoTxtWorkspace")
            .field("path", &self.path)
            .field("tasks", &self.todo.tasks.len())
            .field("read_only", &self.read_only)
            .finish_non_exhaustive()
    }
}

impl Clone for TodoTxtWorkspace {
    fn clone(&self) -> Self {
        // `TodoTxt` is not `Clone`: the same options again, with the same tasks.
        let mut todo = new_todo(Self::options(
            &self.path,
            self.read_only,
            self.source.is_some(),
        ));
        todo.tasks.clone_from(&self.todo.tasks);
        Self {
            todo,
            path: self.path.clone(),
            source: self.source.clone(),
            search_query: self.search_query.clone(),
            filter: self.filter,
            sort: self.sort,
            sort_descending: self.sort_descending,
            expanded: self.expanded.clone(),
            selected: self.selected,
            parse_errors: self.parse_errors.clone(),
            read_only: self.read_only,
        }
    }
}

fn new_todo(options: TodoOptions) -> TodoTxt {
    // `TodoTxt::new` only fails when a configured extension fails to initialize; the options here
    // register no extensions.
    #[allow(clippy::expect_used)]
    TodoTxt::new(options).expect("Failed to create TodoTxt")
}

fn parents(tasks: &[&Task]) -> HashSet<usize> {
    tasks
        .iter()
        .enumerate()
        .filter_map(|(index, task)| (!task.subtasks.is_empty()).then_some(index))
        .collect()
}

impl TodoTxtWorkspace {
    /// The options of a file-mode list at `path`: it saves itself unless it is read-only.
    #[must_use]
    pub fn file_options(path: &Path, read_only: bool) -> TodoOptions {
        Self::options(path, read_only, false)
    }

    fn options(path: &Path, read_only: bool, source: bool) -> TodoOptions {
        let saves = !read_only && !source;
        TodoOptions {
            file_path: saves.then(|| path.to_string_lossy().to_string()),
            auto_save: saves,
            ..Default::default()
        }
    }

    /// A file-mode list (the desktop's), loaded by its opener: every parent starts expanded.
    #[must_use]
    pub fn with_todo(
        todo: TodoTxt,
        path: PathBuf,
        read_only: bool,
        parse_errors: Vec<String>,
    ) -> Self {
        let expanded = parents(&todo.list());
        Self {
            todo,
            path,
            source: None,
            search_query: String::new(),
            filter: FilterKind::All,
            sort: Some(SortKind::DateCreated),
            sort_descending: false,
            expanded,
            selected: None,
            parse_errors,
            read_only,
        }
    }

    /// An isolated, read-only sample with no filesystem destination.
    ///
    /// # Errors
    /// The content cannot be parsed.
    pub fn from_content(content: &str) -> anyhow::Result<Self> {
        let mut todo = TodoTxt::new(TodoOptions::default())?;
        todo.tasks = TodoTxtParser::new().parse_file(content)?;
        Ok(Self {
            todo,
            path: PathBuf::new(),
            source: None,
            search_query: String::new(),
            filter: FilterKind::All,
            sort: Some(SortKind::DateCreated),
            sort_descending: false,
            expanded: HashSet::new(),
            selected: None,
            parse_errors: Vec::new(),
            read_only: true,
        })
    }

    /// A source-mode list over `source`, the file's text: every parent starts expanded. A text
    /// that does not parse shows no task and one parse error.
    #[must_use]
    pub fn from_source(source: &str, read_only: bool) -> Self {
        let mut todo = new_todo(TodoOptions::default());
        let parse_errors = match TodoTxtParser::new().parse_file(source) {
            Ok(tasks) => {
                todo.tasks = tasks;
                Vec::new()
            }
            Err(error) => vec![error.to_string()],
        };
        let mut workspace = Self::with_todo(todo, PathBuf::new(), read_only, parse_errors);
        workspace.source = Some(source.to_owned());
        workspace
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
    pub fn parse_errors(&self) -> &[String] {
        &self.parse_errors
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
    pub const fn expanded(&self) -> &HashSet<usize> {
        &self.expanded
    }
    pub fn set_expanded(&mut self, expanded: HashSet<usize>) {
        self.expanded = expanded;
    }
    #[must_use]
    pub const fn sort_descending(&self) -> bool {
        self.sort_descending
    }
    #[must_use]
    pub const fn is_read_only(&self) -> bool {
        self.read_only
    }
    #[must_use]
    pub fn search_query(&self) -> &str {
        &self.search_query
    }
    #[must_use]
    pub const fn filter(&self) -> FilterKind {
        self.filter
    }
    #[must_use]
    pub const fn sort(&self) -> Option<SortKind> {
        self.sort
    }
    /// The file a file-mode list loads and saves.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }
    /// Source mode: the text to write to the file.
    #[must_use]
    pub fn source(&self) -> Option<&str> {
        self.source.as_deref()
    }

    /// The tasks as the file would hold them, serialized again.
    ///
    /// # Errors
    /// A task cannot be serialized.
    pub fn serialized(&self) -> anyhow::Result<String> {
        TodoTxtSerializer::new()
            .serialize_tasks(&self.todo.tasks)
            .map_err(|error| anyhow::anyhow!(error.to_string()))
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
    pub const fn set_sort_descending(&mut self, descending: bool) {
        self.sort_descending = descending;
    }
    pub const fn toggle_sort_direction(&mut self) {
        self.sort_descending = !self.sort_descending;
    }
    pub fn toggle_expanded(&mut self, index: usize) {
        if !self.expanded.remove(&index) {
            self.expanded.insert(index);
        }
    }

    /// The file holds `disk_content` now. File mode loads it again through `txtodo` when it is not
    /// what the list would write; source mode takes it as the new source. Every parent is expanded
    /// again. Returns whether the list changed.
    ///
    /// # Errors
    /// The file cannot be parsed; the list keeps its tasks and records the error.
    pub fn reload(&mut self, disk_content: &str) -> anyhow::Result<bool> {
        if self.read_only && self.source.is_none() {
            return Ok(false);
        }
        if let Some(source) = &self.source {
            if source == disk_content {
                return Ok(false);
            }
            match TodoTxtParser::new().parse_file(disk_content) {
                Ok(tasks) => self.todo.tasks = tasks,
                Err(error) => {
                    self.parse_errors = vec![error.to_string()];
                    return Err(anyhow::anyhow!(error.to_string()));
                }
            }
            self.source = Some(disk_content.to_owned());
        } else {
            if disk_content == self.serialized()? {
                return Ok(false);
            }
            if let Err(error) = self.todo.load(None) {
                self.parse_errors = vec![error.to_string()];
                return Err(anyhow::anyhow!(error.to_string()));
            }
        }
        self.parse_errors.clear();
        self.expanded = parents(&self.todo.list());
        if self
            .selected
            .is_some_and(|index| index >= self.task_count())
        {
            self.selected = self.task_count().checked_sub(1);
        }
        Ok(true)
    }

    pub fn add_task(&mut self, description: &str) {
        if self.read_only {
            return;
        }
        let description = description.trim();
        if description.is_empty() {
            return;
        }
        if self.source.is_some() {
            let description = single_line(description);
            let index = self.task_count();
            let result = super::add_task(&mut self.todo, &description)
                .map_err(|error| error.to_string())
                .and_then(|()| self.patch(index, Patch::Insert { after: None }));
            if let Err(error) = result {
                self.parse_errors.push(format!("Add task failed: {error}"));
            }
            return;
        }
        if let Err(error) = super::add_task(&mut self.todo, description) {
            self.parse_errors.push(format!("Add task failed: {error}"));
        }
    }

    /// # Errors
    /// The task cannot be marked or saved.
    pub fn toggle_complete(&mut self, index: usize) -> anyhow::Result<()> {
        if self.read_only {
            return Ok(());
        }
        super::toggle_complete(&mut self.todo, index)?;
        if self.source.is_some() {
            self.patch(index, Patch::Replace)
                .map_err(|error| anyhow::anyhow!(error))?;
        }
        Ok(())
    }

    pub fn add_subtask(&mut self, parent_index: usize) -> MutationOutcome {
        if self.read_only {
            return MutationOutcome::default();
        }
        if self.task(parent_index).is_none() {
            return MutationOutcome::default();
        }
        let insert_at = parent_index.saturating_add(1);
        let added = if self.source.is_some() {
            self.insert_subtask(parent_index)
        } else {
            super::add_subtask(&mut self.todo, parent_index).map_err(|error| error.to_string())
        };
        if let Err(error) = added {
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

    /// # Errors
    /// The index is out of range, or the list cannot be saved.
    pub fn delete_task(&mut self, index: usize) -> anyhow::Result<MutationOutcome> {
        if self.read_only {
            return Ok(MutationOutcome::default());
        }
        let old_len = self.task_count();
        super::delete_task(&mut self.todo, index)?;
        let new_len = self.task_count();
        let removed = old_len.saturating_sub(new_len);
        if self.source.is_some() {
            self.patch(index, Patch::Remove { count: removed })
                .map_err(|error| anyhow::anyhow!(error))?;
        }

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
        if self.source.is_some() {
            let value = single_line(value);
            if value.is_empty() || self.task(index).is_some_and(|t| t.description == value) {
                return;
            }
            self.apply_update(index, super::description_patch(&value));
            return;
        }
        self.apply_update(index, super::description_patch(value));
    }

    pub fn update_date(&mut self, index: usize, value: &str) {
        self.apply_update(index, super::date_patch(value));
    }

    pub fn update_priority(&mut self, index: usize, value: &str) {
        self.apply_update(index, super::priority_patch(value));
    }

    fn apply_update(&mut self, index: usize, patch: txtodo::TaskPatch) {
        if self.read_only {
            return;
        }
        let result = super::update(&mut self.todo, index, patch)
            .map_err(|error| error.to_string())
            .and_then(|()| {
                if self.source.is_some() {
                    self.patch(index, Patch::Replace)
                } else {
                    Ok(())
                }
            });
        if let Err(error) = result {
            self.parse_errors.push(format!("Save failed: {error}"));
        }
    }

    #[must_use]
    pub fn visible_tasks(&self) -> Vec<(usize, bool)> {
        self.visible_tasks_where(|_| true)
    }

    /// [`Self::visible_tasks`], keeping only the tasks `extra_match` accepts (and their ancestors).
    #[must_use]
    pub fn visible_tasks_where(&self, extra_match: impl Fn(usize) -> bool) -> Vec<(usize, bool)> {
        super::visible_tasks(
            &self.todo.list(),
            self.filter,
            &self.search_query,
            self.sort,
            self.sort_descending,
            |index| self.expanded.contains(&index),
            extra_match,
        )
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

    /// Source mode: inserts "New subtask" as the first child of `parent`, at the indentation of
    /// its children, else one step deeper than the parent, so its siblings stay its siblings.
    fn insert_subtask(&mut self, parent: usize) -> Result<(), String> {
        let Some(source) = self.source.clone() else {
            return Ok(());
        };
        let lines = task_lines(&source);
        let Some(range) = lines.get(parent) else {
            return Err("Task no longer exists".to_owned());
        };
        let own = indentation(part(&source, range));
        let indent = lines
            .get(parent.saturating_add(1))
            .map(|child| indentation(part(&source, child)))
            .filter(|child| child.len() > own.len() && child.starts_with(own))
            .map_or_else(|| format!("{own}{}", indent_unit(&source)), str::to_owned);
        let line = format!("{indent}{} New subtask", today_string());
        let text = insert_line(&source, range.end, &line);
        self.set_source(text)
    }

    /// Source mode: writes the change `patch` describes, made to the task `index` in `self.todo`,
    /// into the source, then parses the source again.
    fn patch(&mut self, index: usize, patch: Patch) -> Result<(), String> {
        let Some(source) = self.source.clone() else {
            return Ok(());
        };
        let lines = task_lines(&source);
        let text = match patch {
            Patch::Remove { count } => {
                let (Some(first), Some(last)) = (
                    lines.get(index),
                    lines.get(index.saturating_add(count).saturating_sub(1)),
                ) else {
                    return Err("Task no longer exists".to_owned());
                };
                let mut text = source;
                text.replace_range(first.start..last.end, "");
                text
            }
            Patch::Replace | Patch::Insert { .. } => {
                let task = self
                    .todo
                    .list()
                    .get(index)
                    .copied()
                    .ok_or_else(|| "Task no longer exists".to_owned())?;
                let line = line_of(task)?;
                if let Patch::Insert { after } = patch {
                    let offset = after
                        .and_then(|after| lines.get(after))
                        .map_or(source.len(), |range| range.end);
                    insert_line(&source, offset, &line)
                } else {
                    let range = lines
                        .get(index)
                        .ok_or_else(|| "Task no longer exists".to_owned())?;
                    let raw = part(&source, range);
                    let len = raw.trim_end_matches(['\r', '\n']).len();
                    let mut text = source.clone();
                    let indent = indentation(raw);
                    text.replace_range(
                        range.start..range.start.saturating_add(len),
                        &format!("{indent}{}", line.trim_start()),
                    );
                    text
                }
            }
        };
        self.set_source(text)
    }

    fn set_source(&mut self, text: String) -> Result<(), String> {
        self.todo.tasks = TodoTxtParser::new()
            .parse_file(&text)
            .map_err(|error| error.to_string())?;
        self.source = Some(text);
        Ok(())
    }
}

/// What an edit does to the source's lines.
#[derive(Clone, Copy)]
enum Patch {
    /// The task's line is written again.
    Replace,
    /// The task's line is inserted after the task `after`, or at the end.
    Insert { after: Option<usize> },
    /// The task's line and its `count - 1` descendants go.
    Remove { count: usize },
}

/// A soft line break typed in a field never makes another task.
fn single_line(text: &str) -> String {
    text.trim()
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// The text of `range` in `source`, empty when it is not one.
fn part<'a>(source: &'a str, range: &Range<usize>) -> &'a str {
    source.get(range.clone()).unwrap_or_default()
}

/// The byte range of each task's line, its line break included: the non-blank lines, in order.
fn task_lines(source: &str) -> Vec<Range<usize>> {
    let mut offset = 0_usize;
    source
        .split_inclusive('\n')
        .filter_map(|line| {
            let start = offset;
            offset = offset.saturating_add(line.len());
            (!line.trim().is_empty()).then_some(start..offset)
        })
        .collect()
}

fn indentation(line: &str) -> &str {
    let trimmed = line.trim_start_matches([' ', '\t']);
    line.get(..line.len().saturating_sub(trimmed.len()))
        .unwrap_or_default()
}

/// One step of indentation, as the file already nests its tasks; a space when it does not.
fn indent_unit(source: &str) -> String {
    let mut previous = "";
    source
        .lines()
        .filter(|line| !line.trim().is_empty())
        .find_map(|line| {
            let current = indentation(line);
            let deeper = current
                .strip_prefix(previous)
                .filter(|suffix| !suffix.is_empty());
            previous = current;
            deeper
        })
        .unwrap_or(" ")
        .to_owned()
}

/// Inserts `line` at `offset`, a line start or the end, keeping the file's line breaks.
fn insert_line(source: &str, offset: usize, line: &str) -> String {
    let newline = if source.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let before = if offset > 0 && !source.get(..offset).unwrap_or_default().ends_with('\n') {
        newline
    } else {
        ""
    };
    let after = if offset < source.len() || source.ends_with('\n') {
        newline
    } else {
        ""
    };
    let mut text = source.to_owned();
    text.insert_str(offset, &format!("{before}{line}{after}"));
    text
}

/// The task's own line. Its extensions are already in its description; what it inherits and its
/// descendants belong to other lines.
fn line_of(task: &Task) -> Result<String, String> {
    if task.completed
        && task.creation_date.is_some()
        && task.completion_date.is_none()
        && task.priority.is_none()
    {
        return Err(
            "todo.txt needs a completion date or priority to distinguish this creation date"
                .to_owned(),
        );
    }
    let mut row = task.clone();
    row.raw.clear();
    row.projects.clear();
    row.contexts.clear();
    row.extensions.clear();
    row.subtasks.clear();
    row.parent = None;
    TodoTxtSerializer::new()
        .serialize_tasks(&[row])
        .map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source(text: &str) -> TodoTxtWorkspace {
        TodoTxtWorkspace::from_source(text, false)
    }

    fn visible(workspace: &TodoTxtWorkspace) -> Vec<usize> {
        workspace.visible_tasks().iter().map(|v| v.0).collect()
    }

    #[test]
    fn matching_child_keeps_parent_visible() {
        let mut workspace = source("Parent\n    matching child\nOther\n");
        assert_eq!(
            workspace
                .tasks()
                .iter()
                .map(|task| (task.description.as_str(), task.indent_level))
                .collect::<Vec<_>>(),
            vec![("Parent", 0), ("matching child", 4), ("Other", 0)]
        );
        workspace.set_search_query("matching".into());
        assert_eq!(visible(&workspace), vec![0, 1]);
    }

    #[test]
    fn deleting_parent_repairs_expansion_and_focus() {
        let mut workspace = source("Parent\n    Child\nNext\n");
        let outcome = workspace.delete_task(0).unwrap();
        assert_eq!(workspace.task_count(), 1);
        assert_eq!(outcome.focus, Some(FocusTarget::Task(0)));
        assert!(!workspace.is_expanded(0));
        assert_eq!(workspace.source(), Some("Next\n"));
    }

    #[test]
    fn expansion_follows_inserts_and_deletes() {
        // 0 A, 1 A1, 2 B, 3 B1, 4 C, 5 C1: every parent starts expanded.
        let mut workspace = source("A\n  A1\nB\n  B1\nC\n  C1\n");
        assert_eq!(workspace.expanded(), &HashSet::from([0, 2, 4]));
        workspace.toggle_expanded(4);
        assert_eq!(visible(&workspace), vec![0, 1, 2, 3, 4]);

        // A subtask of A goes first under it: B and C move down one, C stays collapsed.
        let outcome = workspace.add_subtask(0);
        assert_eq!(outcome.focus, Some(FocusTarget::Task(1)));
        assert_eq!(workspace.expanded(), &HashSet::from([0, 3]));
        assert_eq!(workspace.task(1).unwrap().description, "New subtask");
        assert_eq!(workspace.task(3).unwrap().description, "B");
        assert_eq!(visible(&workspace), vec![0, 1, 2, 3, 4, 5]);

        // A leaf parent gains a child and is expanded to show it.
        workspace.add_subtask(4);
        assert!(workspace.is_expanded(4));

        // Deleting B takes its subtree; C (collapsed) moves up two and stays collapsed.
        let b = 3;
        workspace.delete_task(b).unwrap();
        assert_eq!(workspace.task(b).unwrap().description, "C");
        assert!(!workspace.is_expanded(b));
        assert_eq!(workspace.expanded(), &HashSet::from([0]));
        assert_eq!(visible(&workspace), vec![0, 1, 2, 3]);
    }

    #[test]
    fn todo_edits_preserve_unedited_lines() {
        let text = "(A) Keep   spacing +p\r\n\r\n\tIndented child @c\r\nx 2026-01-02 2026-01-01 Done\r\nLast";
        let mut workspace = source(text);
        assert_eq!(workspace.task_count(), 4);

        workspace.update_priority(0, "(B)");
        let after = workspace.source().unwrap().to_owned();
        assert!(after.starts_with("(B) Keep   spacing +p\r\n\r\n\tIndented child @c\r\n"));
        assert!(after.ends_with("x 2026-01-02 2026-01-01 Done\r\nLast"));

        workspace.update_description(1, "Renamed\nchild @c");
        let after = workspace.source().unwrap().to_owned();
        assert!(after.contains("\r\n\r\n\tRenamed child @c\r\nx 2026-01-02"));

        workspace.add_task("New one");
        let after = workspace.source().unwrap().to_owned();
        assert!(after.starts_with("(B) Keep   spacing +p\r\n\r\n\tRenamed child @c\r\n"));
        assert!(after.ends_with(&format!("Last\r\n{} New one", today_string())));

        workspace.delete_task(2).unwrap();
        assert_eq!(
            workspace.source().unwrap(),
            format!(
                "(B) Keep   spacing +p\r\n\r\n\tRenamed child @c\r\nLast\r\n{} New one",
                today_string()
            )
        );

        workspace.toggle_complete(0).unwrap();
        let after = workspace.source().unwrap().to_owned();
        assert!(after.starts_with("x "));
        assert!(after.contains("\r\n\r\n\tRenamed child @c\r\nLast\r\n"));
    }

    #[test]
    fn a_new_subtask_takes_its_siblings_indentation() {
        let text = "(C) Try the search @guide\n    Or use Overview.base\n(D) Discover\n";
        let mut workspace = source(text);
        workspace.add_subtask(0);
        let lines: Vec<&str> = workspace.source().unwrap().lines().collect();
        assert_eq!(lines[1], format!("    {} New subtask", today_string()));
        assert_eq!(lines[2], "    Or use Overview.base");
        workspace.delete_task(1).unwrap();
        assert_eq!(workspace.source().unwrap(), text);
    }

    #[test]
    fn read_only_source_rejects_every_edit() {
        let mut workspace = TodoTxtWorkspace::from_source("(A) One\nTwo", true);
        workspace.add_task("Three");
        workspace.toggle_complete(0).unwrap();
        workspace.add_subtask(0);
        workspace.delete_task(1).unwrap();
        workspace.update_description(0, "Changed");
        workspace.update_priority(0, "(B)");
        assert_eq!(workspace.source(), Some("(A) One\nTwo"));
    }
}
