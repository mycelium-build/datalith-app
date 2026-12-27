use super::{TodoTxtParser, task_line, toggle_task};

#[derive(uniffi::Record)]
pub struct TaskDeletion {
    pub source: String,
    pub original: String,
    pub removed: Vec<u64>,
}

#[uniffi::export]
#[must_use]
pub fn delete_task(source: &str, line: u64) -> Option<TaskDeletion> {
    let (offset, raw, parent) = task_line(source, line)?;
    let mut result = source.get(..offset)?.to_owned();
    let parser = TodoTxtParser::new();
    let mut deleting = true;
    let mut removed = vec![line];
    let mut index = line;
    for next in source
        .get(offset.checked_add(raw.len())?..)?
        .split_inclusive('\n')
    {
        index = index.checked_add(1)?;
        if deleting
            && !next.trim().is_empty()
            && let Ok(task) = parser.parse_line(next)
        {
            if task.indent_level > parent.indent_level {
                removed.push(index);
                continue;
            }
            deleting = false;
        }
        result.push_str(next);
    }
    Some(TaskDeletion {
        removed,
        source: result,
        original: source.to_owned(),
    })
}

#[uniffi::export]
#[must_use]
pub fn undo_task_deletion(source: &str, deletion: TaskDeletion) -> Option<String> {
    if source == deletion.source {
        return Some(deletion.original);
    }
    let mut kept = deletion.source.split_inclusive('\n');
    let mut current = source.split_inclusive('\n');
    let mut result = String::new();
    for (index, line) in deletion.original.split_inclusive('\n').enumerate() {
        if deletion
            .removed
            .binary_search(&u64::try_from(index).ok()?)
            .is_ok()
        {
            result.push_str(line);
        } else {
            let old = kept.next()?;
            let new = current.next()?;
            if old != line || !same_task(old, new) {
                return None;
            }
            result.push_str(new);
        }
    }
    if kept.next().is_some() {
        return None;
    }
    for line in current {
        if !result.is_empty() && !result.ends_with('\n') {
            result.push_str(if source.contains("\r\n") {
                "\r\n"
            } else {
                "\n"
            });
        }
        result.push_str(line);
    }
    Some(result)
}

// Only the completion prefix may differ. Never replace an unrelated task.
fn same_task(old: &str, new: &str) -> bool {
    fn open(line: &str) -> String {
        if line.trim_start().starts_with("x ") {
            toggle_task(line, 0, "")
        } else {
            line.to_owned()
        }
    }
    old == new
        || open(old.trim_end_matches(['\r', '\n'])) == open(new.trim_end_matches(['\r', '\n']))
}
