//! Keep line identities through filtering and sorting. Never rewrite unrelated task lines.
use crate::TextKey;
use datalith_core::todo_txt::{self, TaskFilter, TaskSort};
pub use datalith_core::todo_txt::{TaskDeadline, TaskList, TaskRow, TaskViewOptions};

#[uniffi::remote(Record)]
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

#[uniffi::remote(Record)]
pub struct TaskList {
    pub progress: String,
    pub rows: Vec<TaskRow>,
    pub parse_errors: Vec<u64>,
}

/// Filter and sort a snapshot without changing the order in the file.
#[uniffi::export]
#[must_use]
pub fn tasks(
    source: &str,
    filter: TextKey,
    priority: &str,
    sort: TextKey,
    reverse: bool,
    query: &str,
) -> TaskList {
    tasks_collapsed(source, filter, priority, sort, reverse, query, &[])
}

#[must_use]
pub fn tasks_collapsed(
    source: &str,
    filter: TextKey,
    priority: &str,
    sort: TextKey,
    reverse: bool,
    query: &str,
    collapsed: &[u64],
) -> TaskList {
    task_view(
        source, filter, priority, sort, reverse, query, collapsed, None,
    )
}

#[uniffi::remote(Enum)]
pub enum TaskDeadline {
    All,
    Overdue,
    Today,
    Week,
    Month,
    Later,
    Undated,
}

#[uniffi::export]
#[must_use]
pub fn task_view_options(
    project: String,
    context: String,
    deadline: TaskDeadline,
    today: &str,
    done_last: bool,
) -> TaskViewOptions {
    todo_txt::task_view_options(project, context, deadline, today, done_last)
}

#[uniffi::remote(Record)]
pub struct TaskViewOptions {
    pub project: String,
    pub context: String,
    pub due_from: String,
    pub due_before: String,
    pub undated: bool,
    pub done_last: bool,
}

#[uniffi::export(name="tasks_collapsed", default(options=None))]
#[must_use]
#[expect(
    clippy::too_many_arguments,
    reason = "The existing mobile API takes seven arguments. The last record is optional for older clients."
)]
pub fn task_view(
    source: &str,
    filter: TextKey,
    priority: &str,
    sort: TextKey,
    reverse: bool,
    query: &str,
    collapsed: &[u64],
    options: Option<TaskViewOptions>,
) -> TaskList {
    let filter = match filter {
        TextKey::Incomplete => TaskFilter::Incomplete,
        TextKey::Completed => TaskFilter::Completed,
        TextKey::Priority => TaskFilter::Priority,
        _ => TaskFilter::All,
    };
    let sort = match sort {
        TextKey::FileOrder => TaskSort::FileOrder,
        TextKey::Priority => TaskSort::Priority,
        TextKey::Date => TaskSort::Date,
        TextKey::DueDate => TaskSort::DueDate,
        TextKey::Project => TaskSort::Project,
        TextKey::Context => TaskSort::Context,
        _ => TaskSort::Description,
    };
    todo_txt::task_view(
        source, filter, priority, sort, reverse, query, collapsed, options,
    )
}

/// Supply today's local ISO date to disambiguate creation and completion dates.
#[uniffi::export]
#[must_use]
pub fn toggle_task(source: &str, line: u64, today: &str) -> String {
    todo_txt::toggle_task(source, line, today)
}

/// Append with the document's own line ending.
#[uniffi::export]
#[must_use]
pub fn add_task(source: String, input: &str) -> String {
    todo_txt::add_task(source, input)
}

/// Replace a single task's authored content, retaining its indent and terminator.
#[uniffi::export]
#[must_use]
pub fn edit_task(source: &str, line: u64, input: &str) -> String {
    todo_txt::edit_task(source, line, input)
}

#[uniffi::export]
#[must_use]
pub fn task_description(source: &str, line: u64) -> Option<String> {
    todo_txt::task_description(source, line)
}

/// Apply the field to the snapshot used to open it, including after clearing it.
#[uniffi::export]
#[must_use]
pub fn set_task_description(source: &str, line: u64, description: &str) -> Option<String> {
    todo_txt::set_task_description(source, line, description)
}

#[uniffi::export]
#[must_use]
pub fn set_task_priority(source: &str, line: u64, priority: &str) -> Option<String> {
    todo_txt::set_task_priority(source, line, priority)
}

#[uniffi::export]
#[must_use]
pub fn set_task_date(source: &str, line: u64, date: &str) -> Option<String> {
    todo_txt::set_task_date(source, line, date)
}

#[uniffi::export]
#[must_use]
pub fn add_subtask(source: &str, line: u64, today: &str, description: &str) -> Option<String> {
    todo_txt::add_subtask(source, line, today, description)
}

mod deletion {
    use datalith_core::todo_txt;
    pub use todo_txt::TaskDeletion;

    #[uniffi::remote(Record)]
    pub struct TaskDeletion {
        pub source: String,
        pub original: String,
        pub removed: Vec<u64>,
    }

    #[uniffi::export]
    #[must_use]
    pub fn delete_task(source: &str, line: u64) -> Option<TaskDeletion> {
        todo_txt::delete_task(source, line)
    }

    #[uniffi::export]
    #[must_use]
    pub fn undo_task_deletion(source: &str, deletion: TaskDeletion) -> Option<String> {
        todo_txt::undo_task_deletion(source, deletion)
    }
}
pub use deletion::*;

mod due {
    use datalith_core::todo_txt;

    /// Replace only the authored due token. Retain the indentation, other extensions and line ending.
    #[uniffi::export]
    #[must_use]
    pub fn set_task_due(source: &str, line: u64, due: &str) -> Option<String> {
        todo_txt::set_task_due(source, line, due)
    }
}
pub use due::set_task_due;

mod writes;
pub use writes::*;

#[uniffi::export]
#[must_use]
pub fn task_tag_slug(query: &str) -> String {
    todo_txt::task_tag_slug(query)
}

pub use todo_txt::TaskInput;

#[uniffi::remote(Record)]
pub struct TaskInput {
    pub title: String,
    pub priority: String,
    pub due: String,
    pub project: String,
    pub context: String,
}

#[uniffi::export]
#[must_use]
pub fn compose_task(input: &TaskInput, today: &str) -> Option<String> {
    todo_txt::compose_task(input, today)
}

#[uniffi::export]
#[must_use]
pub fn task_input(source: &str, line: u64) -> Option<TaskInput> {
    todo_txt::task_input(source, line)
}

#[uniffi::export]
#[must_use]
pub fn apply_task_input(source: &str, line: u64, input: &TaskInput) -> Option<String> {
    todo_txt::apply_task_input(source, line, input)
}

pub use todo_txt::TaskInsertion;

#[uniffi::remote(Record)]
pub struct TaskInsertion {
    pub source: String,
    pub line: u64,
}

#[uniffi::export]
#[must_use]
pub fn subtask_position(source: &str, line: u64) -> Option<u64> {
    todo_txt::subtask_position(source, line)
}

#[uniffi::export]
#[must_use]
pub fn append_subtask(
    source: &str,
    line: u64,
    today: &str,
    input: &TaskInput,
) -> Option<TaskInsertion> {
    todo_txt::append_subtask(source, line, today, input)
}
