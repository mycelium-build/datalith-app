use std::cell::OnceCell;
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};

use conv::{UnwrapOrSaturate, ValueFrom};
use txtodo::{Priority, Task, TaskPatch, TodoOptions, TodoTxt, TodoTxtParser, TodoTxtSerializer};

use super::{FilterKind, FocusTarget, MutationOutcome, SortKind, matches_task, today_string};
use crate::handler::ReloadOutcome;

/// The versions on either side of one deletion. Restore via the same
/// compare-and-save used for document edits so a later edit always wins.
#[derive(Clone, Debug)]
pub struct TaskDeletion {
    path: PathBuf,
    before: std::sync::Arc<str>,
    after: std::sync::Arc<str>,
}

impl TaskDeletion {
    /// Restores the original bytes, including indentation and line endings.
    ///
    /// # Errors
    /// Returns an error if storage failed or the document changed since deletion.
    pub fn restore(&self) -> anyhow::Result<&Path> {
        datalith_vault::source::save_version(
            &self.path,
            Some(self.after.as_bytes()),
            self.before.as_bytes(),
        )?;
        Ok(&self.path)
    }
}

pub struct TodoTxtWorkspace {
    todo: TodoTxt,
    external: Option<datalith_vault::draft::Edit>,
    path: PathBuf,
    search_query: String,
    filter: FilterKind,
    touch_priority: Option<char>,
    tag_filters: BTreeSet<String>,
    /// Complete tokens for each flattened task, including inherited projects and contexts.
    task_tags: OnceCell<Vec<Vec<String>>>,
    sort: Option<SortKind>,
    sort_descending: bool,
    expanded: HashSet<usize>,
    selected: Option<usize>,
    parse_errors: Vec<String>,
    read_only: bool,
}

/// A subtask inherits a parent's projects or contexts when it supplies none of its own.
fn collect_tags(tasks: &[Task], inherited: &[String], all: &mut Vec<Vec<String>>) {
    for task in tasks {
        let mut tags = Vec::new();
        for token in super::tags(&task.description) {
            if !tags.iter().any(|tag| tag == token) {
                tags.push(token.to_owned());
            }
        }
        for prefix in ['+', '@'] {
            if !tags.iter().any(|tag| tag.starts_with(prefix)) {
                tags.extend(
                    inherited
                        .iter()
                        .filter(|tag| tag.starts_with(prefix))
                        .cloned(),
                );
            }
        }
        all.push(tags.clone());
        collect_tags(&task.subtasks, &tags, all);
    }
}

impl TodoTxtWorkspace {
    #[must_use]
    pub fn open(path: &Path) -> Self {
        let path = path.to_path_buf();
        let read_only = datalith_vault::source::is_read_only(&path);
        let provider = datalith_vault::source::is_provider(&path);
        let mut external = None;
        let mut todo = {
            let options = TodoOptions {
                file_path: (!read_only && !provider).then(|| path.to_string_lossy().to_string()),
                auto_save: !read_only && !provider,
                ..Default::default()
            };
            // `TodoTxt::new` only fails when a configured extension fails to initialize; the default options register no extensions.
            #[allow(clippy::expect_used)]
            TodoTxt::new(options).expect("Failed to create TodoTxt")
        };
        let parse_errors = if read_only || provider {
            match (|| -> anyhow::Result<String> {
                let contents = datalith_vault::source::read_to_string(&path)?;
                if provider {
                    let edit = datalith_vault::draft::Edit::open(&path, contents.clone())?;
                    let restored = edit.pending.clone();
                    external = Some(edit);
                    Ok(restored.unwrap_or(contents))
                } else {
                    Ok(contents)
                }
            })() {
                Ok(contents) => match TodoTxtParser::new().parse_file(&contents) {
                    Ok(tasks) => {
                        todo.tasks = tasks;
                        Vec::new()
                    }
                    Err(error) => vec![error.to_string()],
                },
                Err(error) => vec![error.to_string()],
            }
        } else {
            todo.load(None)
                .err()
                .map(|error| error.to_string())
                .into_iter()
                .collect()
        };
        let expanded = todo
            .list()
            .iter()
            .enumerate()
            .filter_map(|(index, task)| (!task.subtasks.is_empty()).then_some(index))
            .collect();
        Self {
            todo,
            external,
            path,
            search_query: String::new(),
            filter: FilterKind::All,
            touch_priority: None,
            tag_filters: BTreeSet::new(),
            task_tags: OnceCell::new(),
            sort: Some(SortKind::DateCreated),
            sort_descending: false,
            expanded,
            selected: None,
            read_only: read_only || (provider && !parse_errors.is_empty()),
            parse_errors,
        }
    }

    /// An isolated, read-only sample with no filesystem destination.
    pub(crate) fn from_content(content: &str) -> anyhow::Result<Self> {
        let mut todo = TodoTxt::new(TodoOptions::default())?;
        todo.tasks = TodoTxtParser::new().parse_file(content)?;
        Ok(Self {
            todo,
            path: PathBuf::new(),
            external: None,
            search_query: String::new(),
            filter: FilterKind::All,
            touch_priority: None,
            tag_filters: BTreeSet::new(),
            task_tags: OnceCell::new(),
            sort: Some(SortKind::DateCreated),
            sort_descending: false,
            expanded: HashSet::new(),
            selected: None,
            parse_errors: Vec::new(),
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

    pub(crate) const fn touch_priority(&self) -> Option<char> {
        self.touch_priority
    }

    pub(crate) const fn toggle_priority(&mut self, value: char) {
        self.touch_priority = match self.touch_priority {
            Some(selected) if selected == value => None,
            _ => Some(value),
        };
    }

    pub(crate) const fn tag_filters(&self) -> &BTreeSet<String> {
        &self.tag_filters
    }

    pub(crate) fn toggle_tag(&mut self, tag: String) {
        if !self.tag_filters.remove(&tag) {
            self.tag_filters.insert(tag);
        }
    }

    fn task_tags(&self) -> &[Vec<String>] {
        self.task_tags.get_or_init(|| {
            let mut all = Vec::new();
            collect_tags(&self.todo.tasks, &[], &mut all);
            all
        })
    }

    pub(crate) fn tags_at(&self, index: usize) -> &[String] {
        self.task_tags().get(index).map_or(&[], Vec::as_slice)
    }

    pub(crate) fn tag_counts(&self) -> BTreeMap<&str, usize> {
        let mut counts = BTreeMap::new();
        for tag in self.task_tags().iter().flatten() {
            let count = counts.entry(tag.as_str()).or_insert(0_usize);
            *count = count.saturating_add(1);
        }
        // An external edit can remove the last occurrence of a selected tag.
        for tag in &self.tag_filters {
            counts.entry(tag.as_str()).or_default();
        }
        counts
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
        if let Some(edit) = &mut self.external {
            let Some(text) = edit.refresh()? else {
                return Ok(ReloadOutcome::Unchanged);
            };
            self.todo.tasks = TodoTxtParser::new().parse_file(&text)?;
            self.task_tags.take();
            self.selected = None;
            self.expanded.clear();
            return Ok(ReloadOutcome::Reloaded);
        }
        let disk_content = datalith_vault::source::read_to_string(&self.path)?;
        let current_content = TodoTxtSerializer::new()
            .serialize_tasks(&self.todo.tasks)
            .map_err(|error| anyhow::anyhow!(error.to_string()))?;
        if disk_content == current_content {
            return Ok(ReloadOutcome::Unchanged);
        }
        self.task_tags.take();
        if let Err(error) = self.todo.load(None) {
            self.parse_errors = vec![error.to_string()];
            return Err(anyhow::anyhow!(error.to_string()));
        }
        self.parse_errors.clear();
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

    fn persist_external(&mut self) -> anyhow::Result<()> {
        self.task_tags.take();
        if let Some(edit) = &mut self.external {
            let text = TodoTxtSerializer::new().serialize_tasks(&self.todo.tasks)?;
            edit.save(&text)?;
        }
        Ok(())
    }
    pub(crate) fn has_draft(&self) -> bool {
        self.external.as_ref().is_some_and(|e| e.pending.is_some())
    }
    pub(crate) fn resolve_draft(&mut self, copy: bool) {
        let result = if copy {
            self.external
                .as_mut()
                .map(datalith_vault::draft::Edit::keep_both)
                .transpose()
                .map(|_| {
                    *self = Self::open(&self.path);
                })
        } else {
            self.persist_external()
        };
        if let Err(e) = result {
            self.parse_errors.push(e.to_string());
        }
    }
    pub fn add_task(&mut self, description: &str) {
        if self.read_only {
            return;
        }
        let description = description.trim();
        if description.is_empty() {
            return;
        }
        // A priority typed first stays first: todo.txt puts it before the
        // creation date.
        let line = match description.as_bytes() {
            [b'(', letter, b')', b' ', ..] if letter.is_ascii_uppercase() => format!(
                "{} {} {}",
                description.get(..3).unwrap_or_default(),
                today_string(),
                description.get(4..).unwrap_or_default().trim_start()
            ),
            _ => format!("{} {description}", today_string()),
        };
        if let Err(error) = self.todo.add(line) {
            self.parse_errors.push(format!("Add task failed: {error}"));
        } else if let Err(e) = self.persist_external() {
            self.parse_errors.push(e.to_string());
        }
    }

    pub fn toggle_complete(&mut self, index: usize) -> anyhow::Result<()> {
        if self.read_only {
            return Ok(());
        }
        if let Some(task) = self.task(index) {
            if task.completed {
                self.todo.unmark([index_as_i64(index)])?;
            } else {
                self.todo.mark([index_as_i64(index)])?;
            }
        }
        self.persist_external()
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
        // Inserting re-reads every task from its raw line: lines edited
        // since the file was read must be current, or the edits are lost.
        self.sync_raw_lines();
        if let Err(error) = self.todo.insert(index_as_i64(insert_at), raw) {
            self.parse_errors
                .push(format!("Add subtask failed: {error}"));
            return MutationOutcome::default();
        }
        if let Err(e) = self.persist_external() {
            self.parse_errors.push(e.to_string());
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

    /// Rewrites each task's raw line from what the task now holds.
    fn sync_raw_lines(&mut self) {
        let serializer = TodoTxtSerializer::new();
        let lines: Option<Vec<String>> = self
            .todo
            .list()
            .iter()
            .map(|task| {
                serializer
                    .serialize_task(task)
                    .ok()
                    .and_then(|lines| lines.into_iter().next())
            })
            .collect();
        for (index, line) in lines.into_iter().flatten().enumerate() {
            let patch = TaskPatch {
                raw: Some(line),
                ..Default::default()
            };
            if let Err(error) = self.todo.update(index_as_i64(index), patch) {
                self.parse_errors.push(format!("Save failed: {error}"));
                return;
            }
        }
    }

    pub(crate) fn delete_with_undo(
        &mut self,
        index: usize,
    ) -> anyhow::Result<(MutationOutcome, TaskDeletion)> {
        let before = datalith_vault::source::read_to_string(&self.path)?;
        let outcome = self.delete_task(index)?;
        let after = TodoTxtSerializer::new().serialize_tasks(&self.todo.tasks)?;
        Ok((
            outcome,
            TaskDeletion {
                path: self.path.clone(),
                before: before.into(),
                after: after.into(),
            },
        ))
    }

    pub fn delete_task(&mut self, index: usize) -> anyhow::Result<MutationOutcome> {
        if self.read_only {
            return Ok(MutationOutcome::default());
        }
        let old_len = self.task_count();
        self.todo.remove([index_as_i64(index)])?;
        self.persist_external()?;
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
        if let Err(error) = self.todo.update(index_as_i64(index), patch) {
            self.parse_errors.push(format!("Save failed: {error}"));
        } else if let Err(e) = self.persist_external() {
            self.parse_errors.push(e.to_string());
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
                && self
                    .touch_priority
                    .is_none_or(|p| task.priority.is_some_and(|v| v.as_char() == p))
                && self
                    .tag_filters
                    .iter()
                    .all(|tag| self.tags_at(index).contains(tag))
                && (query.is_empty()
                    || matches_task(task, &query)
                    || (super::is_tag(&query)
                        && self
                            .tags_at(index)
                            .iter()
                            .any(|tag| tag.eq_ignore_ascii_case(&query))));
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

fn index_as_i64(index: usize) -> i64 {
    i64::value_from(index).unwrap_or_saturate()
}

#[cfg(test)]
mod tests {

    use super::*;
    use crate::todo_txt::FocusTarget;

    #[test]
    fn touch_filters_combine_status_priority_and_inherited_complete_tags() {
        let mut ws = TodoTxtWorkspace::from_content(
            "Group +a-b @home
    (A) Child @shop @shop
(A) Other +a-b @home
x Done +a-b @shop",
        )
        .unwrap();
        assert_eq!(ws.tag_counts().get("+a-b"), Some(&4));
        assert_eq!(ws.tag_counts().get("@shop"), Some(&2));
        ws.toggle_expanded(0);
        ws.set_filter(FilterKind::Incomplete);
        ws.toggle_priority('A');
        ws.toggle_tag("+a-b".into());
        ws.toggle_tag("@shop".into());
        assert_eq!(
            ws.visible_tasks()
                .iter()
                .map(|(i, _)| *i)
                .collect::<Vec<_>>(),
            [0, 1]
        );
        ws.toggle_tag("@shop".into());
        ws.toggle_tag("+a-b".into());
        ws.toggle_priority('A');
        assert_eq!(ws.visible_tasks().len(), 3);
    }

    #[test]
    fn undo_restores_the_original_subtree_and_refuses_a_later_edit() {
        let original = "Keep this\r\nParent +a\r\n    Child @b\r\n";
        let (mut ws, path) = workspace(original);
        let (_, deletion) = ws.delete_with_undo(1).unwrap();
        assert!(!std::fs::read_to_string(&path).unwrap().contains("Parent"));
        deletion.restore().unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
        std::fs::write(&path, "Another edit").unwrap();
        assert!(deletion.restore().is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "Another edit");
        std::fs::remove_file(path).unwrap();
    }

    fn workspace(contents: &str) -> (TodoTxtWorkspace, PathBuf) {
        // Tests run in parallel and the clock is coarse: number each file.
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "datalith-todo-{}-{}-{}.txt",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::write(&path, contents).unwrap();
        (TodoTxtWorkspace::open(&path), path)
    }

    #[test]
    fn matching_child_keeps_parent_visible() {
        let (mut workspace, path) = workspace("Parent\n    matching child\nOther\n");
        assert_eq!(
            workspace
                .tasks()
                .iter()
                .map(|task| (task.description.as_str(), task.indent_level))
                .collect::<Vec<_>>(),
            vec![("Parent", 0), ("matching child", 4), ("Other", 0)]
        );
        workspace.set_search_query("matching".into());
        assert_eq!(
            workspace
                .visible_tasks()
                .iter()
                .map(|v| v.0)
                .collect::<Vec<_>>(),
            vec![0, 1]
        );
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn a_priority_typed_first_is_the_new_tasks_priority() {
        let (mut workspace, path) = workspace("");
        workspace.add_task("(A) Pay the bill @computer");
        workspace.add_task("(not a priority) Read");
        let tasks = workspace.tasks();
        assert_eq!(tasks[0].priority.map(Priority::as_char), Some('A'));
        assert_eq!(tasks[0].description, "Pay the bill @computer");
        assert!(tasks[0].creation_date.is_some());
        assert_eq!(tasks[1].priority, None);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn an_edit_survives_a_new_subtask() {
        let (mut workspace, path) = workspace(
            "(A) 2026-11-18 Call the plumber @phone +house\nx 2026-11-19 2026-11-17 Return books\n",
        );
        workspace.update_description(0, "Call the plumber @phone +house on Sunday");
        workspace.toggle_complete(1).unwrap();
        workspace.add_subtask(0);
        assert!(workspace.task(2).is_some_and(|t| !t.completed));
        assert_eq!(
            workspace.task(0).map(|t| t.description.as_str()),
            Some("Call the plumber @phone +house on Sunday")
        );
        let saved = std::fs::read_to_string(&path).unwrap();
        assert!(saved.contains("on Sunday"), "{saved}");
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn deleting_parent_repairs_expansion_and_focus() {
        let (mut workspace, path) = workspace("Parent\n    Child\nNext\n");
        let outcome = workspace.delete_task(0).unwrap();
        assert_eq!(workspace.task_count(), 1);
        assert_eq!(outcome.focus, Some(FocusTarget::Task(0)));
        assert!(!workspace.is_expanded(0));
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn immutable_todo_source_rejects_every_content_mutation_without_extraction() {
        let root = datalith_vault::testing::DOCUMENTATION.root();
        let path = root.join("Tour.todotxt");
        let mut workspace = TodoTxtWorkspace::open(&path);
        assert!(workspace.is_read_only());
        assert!(workspace.task_count() > 0);
        assert!(!workspace.task(1).unwrap().completed);
        assert_eq!(workspace.task(1).unwrap().priority, Some(Priority('A')));

        let before = TodoTxtSerializer::new()
            .serialize_tasks(&workspace.todo.tasks)
            .unwrap();
        workspace.add_task("Should not be added");
        workspace.toggle_complete(0).unwrap();
        assert_eq!(workspace.add_subtask(1), MutationOutcome::default());
        assert_eq!(
            workspace.delete_task(1).unwrap(),
            MutationOutcome::default()
        );
        workspace.update_description(1, "Changed description");
        workspace.update_date(1, "2026-09-25");
        workspace.update_priority(1, "(Z)");
        assert_eq!(
            workspace.reload_from_disk().unwrap(),
            ReloadOutcome::Unchanged
        );

        let after = TodoTxtSerializer::new()
            .serialize_tasks(&workspace.todo.tasks)
            .unwrap();
        assert_eq!(after, before);
        assert!(!root.exists());
    }
}
