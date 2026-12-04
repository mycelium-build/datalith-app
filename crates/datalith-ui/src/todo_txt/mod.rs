//! The desktop's todo.txt list: `datalith_core::todo_txt::workspace`, opened and reloaded from the
//! vault's files.
use std::path::Path;

pub use datalith_core::todo_txt::{
    FilterKind, FocusTarget, SortKind, TodoTxtWorkspace, parse_date,
};
use txtodo::TodoTxtParser;

use crate::handler::ReloadOutcome;

/// Opening a list from a vault file, and reading it again when the file changes.
pub trait WorkspaceFile: Sized {
    #[must_use]
    fn open(path: &Path) -> Self;
    /// # Errors
    /// The file cannot be read or parsed.
    fn reload_from_disk(&mut self) -> anyhow::Result<ReloadOutcome>;
}

impl WorkspaceFile for TodoTxtWorkspace {
    fn open(path: &Path) -> Self {
        let path = path.to_path_buf();
        let read_only = datalith_vault::source::is_read_only(&path);
        let options = Self::file_options(&path, read_only);
        // `TodoTxt::new` only fails when a configured extension fails to initialize; the default options register no extensions.
        #[allow(clippy::expect_used)]
        let mut todo = txtodo::TodoTxt::new(options).expect("Failed to create TodoTxt");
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
        Self::with_todo(todo, path, read_only, parse_errors)
    }

    fn reload_from_disk(&mut self) -> anyhow::Result<ReloadOutcome> {
        if self.is_read_only() {
            return Ok(ReloadOutcome::Unchanged);
        }
        let disk_content = datalith_vault::source::read_to_string(self.path())?;
        Ok(if self.reload(&disk_content)? {
            ReloadOutcome::Reloaded
        } else {
            ReloadOutcome::Unchanged
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use datalith_core::todo_txt::MutationOutcome;
    use txtodo::Priority;

    #[test]
    fn immutable_todo_source_rejects_every_content_mutation_without_extraction() {
        let root = datalith_vault::testing::DOCUMENTATION.root();
        let path = root.join("Tour.todotxt");
        let mut workspace = TodoTxtWorkspace::open(&path);
        assert!(workspace.is_read_only());
        assert!(workspace.task_count() > 0);
        assert!(!workspace.task(1).unwrap().completed);
        assert_eq!(workspace.task(1).unwrap().priority, Some(Priority('A')));

        let before = workspace.serialized().unwrap();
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

        let after = workspace.serialized().unwrap();
        assert_eq!(after, before);
        assert!(!root.exists());
    }

    fn workspace(contents: &str) -> (TodoTxtWorkspace, std::path::PathBuf) {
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
    fn a_description_starting_with_a_date_keeps_it() {
        let (mut workspace, path) = workspace("2026-12-01 Old\n");
        workspace.update_description(0, "2026-12-31 invoice deadline +work");
        let task = workspace.task(0).unwrap();
        assert_eq!(task.description, "2026-12-31 invoice deadline +work");
        assert_eq!(task.projects, ["work"]);
        assert_eq!(
            std::fs::read_to_string(&path).unwrap().trim_end(),
            "2026-12-01 2026-12-31 invoice deadline +work"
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
}
