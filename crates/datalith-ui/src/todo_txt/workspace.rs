use std::collections::HashSet;
use std::path::{Path, PathBuf};

use datalith_core::todo_txt;
use txtodo::{Task, TodoOptions, TodoTxt, TodoTxtParser, TodoTxtSerializer};

use super::{FilterKind, FocusTarget, MutationOutcome, SortKind};
use crate::handler::ReloadOutcome;

pub struct TodoTxtWorkspace {
    todo: TodoTxt,
    path: PathBuf,
    search_query: String,
    filter: FilterKind,
    sort: Option<SortKind>,
    sort_descending: bool,
    expanded: HashSet<usize>,
    selected: Option<usize>,
    parse_errors: Vec<String>,
    read_only: bool,
}

impl TodoTxtWorkspace {
    #[must_use]
    pub fn open(path: &Path) -> Self {
        let path = path.to_path_buf();
        let read_only = datalith_vault::source::is_read_only(&path);
        let mut todo = {
            let options = TodoOptions {
                file_path: (!read_only).then(|| path.to_string_lossy().to_string()),
                auto_save: !read_only,
                ..Default::default()
            };
            // `TodoTxt::new` only fails when a configured extension fails to initialize; the default options register no extensions.
            #[allow(clippy::expect_used)]
            TodoTxt::new(options).expect("Failed to create TodoTxt")
        };
        let parse_errors = if read_only {
            match datalith_vault::source::read_to_string(&path) {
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
            path,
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
    pub(crate) fn from_content(content: &str) -> anyhow::Result<Self> {
        let mut todo = TodoTxt::new(TodoOptions::default())?;
        todo.tasks = TodoTxtParser::new().parse_file(content)?;
        Ok(Self {
            todo,
            path: PathBuf::new(),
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
        let current_content = TodoTxtSerializer::new()
            .serialize_tasks(&self.todo.tasks)
            .map_err(|error| anyhow::anyhow!(error.to_string()))?;
        if disk_content == current_content {
            return Ok(ReloadOutcome::Unchanged);
        }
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

    pub fn add_task(&mut self, description: &str) {
        if self.read_only {
            return;
        }
        let description = description.trim();
        if description.is_empty() {
            return;
        }
        if let Err(error) = todo_txt::add_task(&mut self.todo, description) {
            self.parse_errors.push(format!("Add task failed: {error}"));
        }
    }

    pub fn toggle_complete(&mut self, index: usize) -> anyhow::Result<()> {
        if self.read_only {
            return Ok(());
        }
        todo_txt::toggle_complete(&mut self.todo, index)?;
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
        if let Err(error) = todo_txt::add_subtask(&mut self.todo, parent_index) {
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
        todo_txt::delete_task(&mut self.todo, index)?;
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
        self.apply_update(index, todo_txt::description_patch(value));
    }

    pub fn update_date(&mut self, index: usize, value: &str) {
        self.apply_update(index, todo_txt::date_patch(value));
    }

    pub fn update_priority(&mut self, index: usize, value: &str) {
        self.apply_update(index, todo_txt::priority_patch(value));
    }

    fn apply_update(&mut self, index: usize, patch: txtodo::TaskPatch) {
        if !self.read_only
            && let Err(error) = todo_txt::update(&mut self.todo, index, patch)
        {
            self.parse_errors.push(format!("Save failed: {error}"));
        }
    }

    #[must_use]
    pub fn visible_tasks(&self) -> Vec<(usize, bool)> {
        todo_txt::visible_tasks(
            &self.todo.list(),
            self.filter,
            &self.search_query,
            self.sort,
            self.sort_descending,
            |index| self.expanded.contains(&index),
            |_| true,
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
}

#[cfg(test)]
mod tests {

    use super::*;
    use crate::todo_txt::FocusTarget;
    use txtodo::Priority;

    fn workspace(contents: &str) -> (TodoTxtWorkspace, PathBuf) {
        let path = std::env::temp_dir().join(format!(
            "datalith-todo-{}-{}.txt",
            std::process::id(),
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
