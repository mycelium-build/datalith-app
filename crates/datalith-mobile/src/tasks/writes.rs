use datalith_core::todo_txt::{self, TaskWriteQueue};
pub use datalith_core::todo_txt::{TaskReconciliation, TaskWriteBatch};
use std::sync::{Arc, Mutex};

#[uniffi::remote(Record)]
pub struct TaskWriteBatch {
    pub expected: String,
    pub data: String,
    pub count: u64,
}

#[uniffi::remote(Enum)]
pub enum TaskReconciliation {
    Saved,
    Retry,
    Conflict,
}

/// Reapply a captured edit synchronously, without calling back into the queue.
#[uniffi::export(callback_interface)]
pub trait TaskReapply: Send + Sync {
    fn apply(&self, source: String) -> Option<String>;
}

#[derive(Default, uniffi::Object)]
pub struct MobileTaskWrites(Mutex<TaskWriteQueue>);

impl MobileTaskWrites {
    fn queue(&self) -> std::sync::MutexGuard<'_, TaskWriteQueue> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

#[uniffi::export]
impl MobileTaskWrites {
    #[uniffi::constructor]
    #[must_use]
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    pub fn submit(&self, original: &str, after: String, edit: Box<dyn TaskReapply>) {
        self.queue()
            .submit(original, after, Box::new(move |s| edit.apply(s.to_owned())));
    }

    #[must_use]
    pub fn batch(&self) -> Option<TaskWriteBatch> {
        self.queue().batch()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.queue().pending().is_none()
    }

    pub fn confirm(&self, count: u64) {
        self.queue().confirm(count);
    }

    #[must_use]
    pub fn reconcile(&self, latest: String) -> TaskReconciliation {
        self.queue().reconcile(latest)
    }
}

#[uniffi::export]
#[must_use]
pub fn unchanged_task_line(original: &str, line: u64, source: &str) -> Option<u64> {
    todo_txt::unchanged_task_line(original, line, source)
}
