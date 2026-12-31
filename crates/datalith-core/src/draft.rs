//! Exact snapshots of a single text draft. Native callers serialize writes
//! and reads, but the editor can keep changing while a write is in flight.
#[derive(Debug, PartialEq, Eq)]
pub enum DraftReconciliation {
    Saved,
    Retry,
    Conflict,
}

pub struct DraftWrites {
    expected: String,
    attempted: Option<String>,
}

impl DraftWrites {
    #[must_use]
    pub const fn new(expected: String) -> Self {
        Self {
            expected,
            attempted: None,
        }
    }

    /// Keep a checkpoint even for an undo to the original during a write.
    #[must_use]
    pub fn checkpoint(&self, local: &str) -> Option<&str> {
        (self.attempted.is_some() || local != self.expected).then_some(&self.expected)
    }

    /// The provider may have written these bytes before reporting a failure.
    #[must_use]
    pub fn pending(&self) -> Option<(&str, &str)> {
        Some((&self.expected, self.attempted.as_deref()?))
    }

    /// Compare against the last confirmed bytes. Resolve any uncertain
    /// provider write with a read before starting a different one.
    #[must_use]
    pub fn begin(&mut self, local: String) -> Option<&str> {
        if local == self.expected {
            return None;
        }
        self.attempted = Some(local);
        Some(&self.expected)
    }

    pub fn confirm(&mut self) {
        if let Some(saved) = self.attempted.take() {
            self.expected = saved;
        }
    }

    /// Also used on reopen with the checkpoint's original as the expected text.
    /// A matching local copy needs no further write, regardless of who saved it.
    #[must_use]
    pub fn reconcile(&mut self, current: String, local: &str) -> DraftReconciliation {
        let saved = current == local;
        if !saved && current != self.expected && self.attempted.as_ref() != Some(&current) {
            return DraftReconciliation::Conflict;
        }
        self.expected = current;
        self.attempted = None;
        if saved {
            DraftReconciliation::Saved
        } else {
            DraftReconciliation::Retry
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        DraftReconciliation::{Conflict, Retry, Saved},
        DraftWrites,
    };

    #[test]
    fn only_confirmed_bytes_advance_the_next_conditional_write() {
        let mut writes = DraftWrites::new("one".into());
        assert_eq!(writes.begin("one".into()), None);
        assert_eq!(writes.checkpoint("one"), None);
        assert_eq!(writes.begin("two".into()), Some("one"));
        assert_eq!(writes.pending(), Some(("one", "two")));
        assert_eq!(writes.checkpoint("one"), Some("one"));
        writes.confirm();
        assert_eq!(writes.pending(), None);
        assert_eq!(writes.checkpoint("two"), None);
        assert_eq!(writes.checkpoint("three"), Some("two"));
        assert_eq!(writes.begin("three".into()), Some("two"));
        writes.confirm();
        assert_eq!(writes.checkpoint("three"), None);
    }

    #[test]
    fn failed_write_can_be_retried_or_already_on_disk() {
        for (disk, local, decision, base) in [
            ("one", "two", Retry, Some("one")),
            ("one", "one", Saved, None),
            ("two", "two", Saved, None),
            ("two", "three", Retry, Some("two")),
            ("two", "one", Retry, Some("two")),
            ("three", "three", Saved, None),
        ] {
            let mut writes = DraftWrites::new("one".into());
            assert_eq!(writes.begin("two".into()), Some("one"));
            assert_eq!(writes.reconcile(disk.into(), local), decision);
            assert_eq!(writes.pending(), None);
            assert_eq!(writes.checkpoint(local), base);
            assert_eq!(writes.begin(local.into()), base);
        }
    }

    #[test]
    fn conflict_keeps_the_original_and_attempt_until_a_known_reload() {
        let mut writes = DraftWrites::new("old".into());
        assert_eq!(writes.begin("mine".into()), Some("old"));
        assert_eq!(writes.reconcile("other".into(), "newer"), Conflict);
        assert_eq!(writes.pending(), Some(("old", "mine")));
        assert_eq!(writes.checkpoint("newer"), Some("old"));
        assert_eq!(writes.reconcile("mine".into(), "newer"), Retry);
        assert_eq!(writes.begin("newer".into()), Some("mine"));
    }

    #[test]
    fn reopen_uses_exact_bytes_including_line_endings_and_accents() {
        for (disk, local, decision) in [
            ("É\r\n", "É\r\n", Saved),
            ("É\r\n", "local", Retry),
            ("É\n", "local", Conflict),
            ("E\u{301}\r\n", "local", Conflict),
            ("local", "local", Saved),
            ("", "", Saved),
        ] {
            let mut writes = DraftWrites::new("É\r\n".into());
            assert_eq!(writes.reconcile(disk.into(), local), decision);
            assert_eq!(writes.checkpoint(local).is_none(), decision == Saved);
        }
    }
}
