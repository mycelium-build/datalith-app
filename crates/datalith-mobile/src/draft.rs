pub use datalith_core::draft::DraftReconciliation;
use datalith_core::draft::DraftWrites;
use std::sync::Mutex;

#[uniffi::remote(Enum)]
pub enum DraftReconciliation {
    Saved,
    Retry,
    Conflict,
}

#[derive(uniffi::Record)]
pub struct PendingDraft {
    pub expected: String,
    pub data: String,
}

/// The native writer serializes provider operations. A checkpoint can run
/// concurrently without waiting on I/O.
#[derive(uniffi::Object)]
pub struct MobileDraftWrites(Mutex<DraftWrites>);

impl MobileDraftWrites {
    fn state(&self) -> std::sync::MutexGuard<'_, DraftWrites> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

#[uniffi::export]
impl MobileDraftWrites {
    #[uniffi::constructor]
    #[must_use]
    pub const fn new(expected: String) -> Self {
        Self(Mutex::new(DraftWrites::new(expected)))
    }

    #[must_use]
    pub fn checkpoint(&self, local: &str) -> Option<String> {
        self.state().checkpoint(local).map(str::to_owned)
    }

    #[must_use]
    pub fn pending(&self) -> Option<PendingDraft> {
        self.state().pending().map(|(expected, data)| PendingDraft {
            expected: expected.to_owned(),
            data: data.to_owned(),
        })
    }

    #[must_use]
    pub fn begin(&self, local: String) -> Option<String> {
        self.state().begin(local).map(str::to_owned)
    }

    pub fn confirm(&self) {
        self.state().confirm();
    }

    #[must_use]
    pub fn reconcile(&self, current: String, local: &str) -> DraftReconciliation {
        self.state().reconcile(current, local)
    }
}
