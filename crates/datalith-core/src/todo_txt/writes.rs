//! Queue of local edits to a single todo.txt file. Acknowledgements always
//! describe a prefix, since more edits can arrive during an asynchronous save.

type Reapply = Box<dyn Fn(&str) -> Option<String> + Send + Sync>;

struct Change {
    after: String,
    apply: Reapply,
}

#[derive(Default)]
pub struct TaskWriteQueue {
    base: String,
    changes: Vec<Change>,
}

pub struct TaskWriteBatch {
    pub expected: String,
    pub data: String,
    pub count: u64,
}

#[derive(Debug, PartialEq, Eq)]
pub enum TaskReconciliation {
    Saved,
    Retry,
    Conflict,
}

impl TaskWriteQueue {
    pub fn submit(&mut self, original: &str, after: String, apply: Reapply) {
        if self.changes.is_empty() {
            original.clone_into(&mut self.base);
        }
        self.changes.push(Change { after, apply });
    }

    #[must_use]
    pub fn pending(&self) -> Option<&str> {
        self.changes.last().map(|change| change.after.as_str())
    }

    #[must_use]
    pub fn batch(&self) -> Option<TaskWriteBatch> {
        Some(TaskWriteBatch {
            data: self.pending()?.to_owned(),
            expected: self.base.clone(),
            count: u64::try_from(self.changes.len()).ok()?,
        })
    }

    pub fn confirm(&mut self, count: u64) {
        if let Ok(n) = usize::try_from(count)
            && n <= self.changes.len()
            && let Some(last) = self.changes.drain(..n).next_back()
        {
            self.base = last.after;
        }
    }

    /// Recognize only exact file states, never the presence of individual tasks.
    /// For an unknown state, stage the entire replay before replacing any snapshot.
    #[must_use]
    pub fn reconcile(&mut self, latest: String) -> TaskReconciliation {
        if let Some(position) = self
            .changes
            .iter()
            .rposition(|change| change.after == latest)
        {
            self.changes.drain(..=position);
        } else if latest != self.base {
            let mut snapshots = Vec::with_capacity(self.changes.len());
            for change in &self.changes {
                let previous = snapshots.last().unwrap_or(&latest);
                let Some(next) = (change.apply)(previous) else {
                    return TaskReconciliation::Conflict;
                };
                snapshots.push(next);
            }
            for (change, after) in self.changes.iter_mut().zip(snapshots) {
                change.after = after;
            }
        }
        self.base = latest;
        if self.changes.is_empty() {
            TaskReconciliation::Saved
        } else {
            TaskReconciliation::Retry
        }
    }
}

/// A targeted edit follows a moved line only if both versions identify it uniquely.
#[must_use]
pub fn unchanged_task_line(original: &str, line: u64, source: &str) -> Option<u64> {
    let target = original.lines().nth(usize::try_from(line).ok()?)?;
    if source == original {
        return Some(line);
    }
    if original.lines().filter(|s| *s == target).count() != 1 {
        return None;
    }
    let mut matches = source
        .lines()
        .enumerate()
        .filter(|(_, text)| *text == target);
    let (index, _) = matches.next()?;
    if matches.next().is_some() {
        return None;
    }
    u64::try_from(index).ok()
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::todo_txt::{add_task, toggle_task};
    use std::fs;

    #[test]
    fn reconcile_uses_whole_snapshots_and_preserves_intent() {
        let path = std::env::temp_dir().join(format!("datalith-task-queue-{}", std::process::id()));
        for (case, inputs, disk, expected, blocked) in [
            (
                "nothing written",
                ["Water", "Call"],
                "Garden\n",
                "Garden\nWater\nCall\n",
                false,
            ),
            (
                "first written",
                ["Water", "Call"],
                "Garden\nWater\n",
                "Garden\nWater\nCall\n",
                false,
            ),
            (
                "both written",
                ["Water", "Call"],
                "Garden\nWater\nCall\n",
                "Garden\nWater\nCall\n",
                false,
            ),
            (
                "intentional twins",
                ["Water", "Water"],
                "Garden\nWater\n",
                "Garden\nWater\nWater\n",
                false,
            ),
            (
                "external edit",
                ["Water", "Call"],
                "Garden\nOther\n",
                "Garden\nOther\nWater\nCall\n",
                false,
            ),
            (
                "unrelated twin",
                ["Water", "Call"],
                "Other\nWater\n",
                "Other\nWater\nWater\nCall\n",
                false,
            ),
            (
                "moved",
                ["tick", "Call"],
                "Other\nGarden\n",
                "Other\nx 2026-12-30 Garden\nCall\n",
                false,
            ),
            ("removed", ["tick", "Call"], "Other\n", "Other\n", true),
            ("changed", ["tick", "Call"], "Gardens\n", "Gardens\n", true),
        ] {
            let mut queue = TaskWriteQueue::default();
            let mut local = "Garden\n".to_owned();
            for input in inputs {
                let original = local.clone();
                let apply = move |source: &str| {
                    if input == "tick" {
                        let line = unchanged_task_line(&original, 0, source)?;
                        Some(toggle_task(source, line, "2026-12-30"))
                    } else {
                        Some(add_task(source.to_owned(), input))
                    }
                };
                let next = apply(&local).unwrap();
                queue.submit(&local, next.clone(), Box::new(apply));
                local = next;
            }
            fs::write(&path, disk).unwrap();
            let result = queue.reconcile(fs::read_to_string(&path).unwrap());
            assert_eq!(result == TaskReconciliation::Conflict, blocked, "{case}");
            if blocked {
                assert_eq!(queue.pending(), Some(local.as_str()));
            } else if let Some(batch) = queue.batch() {
                assert_eq!(batch.expected, disk, "{case}");
                fs::write(&path, &batch.data).unwrap();
                queue.confirm(batch.count);
            } else {
                assert_eq!(result, TaskReconciliation::Saved, "{case}");
            }
            assert_eq!(fs::read_to_string(&path).unwrap(), expected, "{case}");
            assert_eq!(queue.pending().is_some(), blocked, "{case}");
        }
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn confirming_a_snapshot_keeps_later_edits_and_rebased_states() {
        let mut queue = TaskWriteQueue::default();
        queue.submit(
            "A\n",
            "A\nB\n".into(),
            Box::new(|s| Some(add_task(s.into(), "B"))),
        );
        let in_flight = queue.batch().unwrap();
        queue.submit(
            "A\nB\n",
            "A\nB\nC\n".into(),
            Box::new(|s| Some(add_task(s.into(), "C"))),
        );
        queue.confirm(in_flight.count);
        assert_eq!(queue.batch().unwrap().expected, "A\nB\n");
        assert_eq!(
            queue.reconcile("Other\nA\nB\n".into()),
            TaskReconciliation::Retry
        );
        assert_eq!(queue.pending(), Some("Other\nA\nB\nC\n"));
        assert_eq!(
            queue.reconcile("Other\nA\nB\nC\n".into()),
            TaskReconciliation::Saved
        );
        assert!(queue.batch().is_none());
    }
}
