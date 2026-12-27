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
    let current: Vec<_> = source.split_inclusive('\n').collect();
    let kept: Vec<_> = deletion.source.split_inclusive('\n').collect();
    let positions = surviving_lines(&kept, &current)?;
    let mut rows = Vec::new();
    let mut start = 0;
    for (index, line) in deletion.original.split_inclusive('\n').enumerate() {
        let Ok(removed) = deletion.removed.binary_search(&u64::try_from(index).ok()?) else {
            continue;
        };
        let gap = index.checked_sub(removed)?;
        let at = positions.get(gap).copied().unwrap_or(current.len());
        rows.extend_from_slice(current.get(start..at)?);
        rows.push(line);
        start = at;
    }
    rows.extend_from_slice(current.get(start..)?);
    let mut result = String::new();
    for line in rows {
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

// Another message may have removed or restored a neighbour. Match surviving
// rows in order and anchor each gap to the next surviving row.
fn surviving_lines(kept: &[&str], current: &[&str]) -> Option<Vec<usize>> {
    let mut positions = Vec::with_capacity(kept.len());
    let mut cursor = 0usize;
    if current.len() < kept.len() {
        for line in kept {
            positions.push(cursor);
            if current
                .get(cursor)
                .is_some_and(|next| same_task(line, next))
            {
                cursor = cursor.checked_add(1)?;
            }
        }
        return (cursor == current.len()).then_some(positions);
    }
    for line in kept {
        let skip = current
            .get(cursor..)?
            .iter()
            .position(|next| same_task(line, next))?;
        cursor = cursor.checked_add(skip)?;
        positions.push(cursor);
        cursor = cursor.checked_add(1)?;
    }
    Some(positions)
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
