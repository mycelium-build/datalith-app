//! What the core asks of its host (architecture §2.2, §2.5).

use std::sync::Arc;

use crate::view::{Effect, Update};

/// A failure the host reports.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Error)]
pub enum PlatformError {
    // Not `message`: Kotlin exceptions already have one.
    Failed { reason: String },
}

impl std::fmt::Display for PlatformError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Failed { reason } => f.write_str(reason),
        }
    }
}

impl std::error::Error for PlatformError {}

impl From<uniffi::UnexpectedUniFFICallbackError> for PlatformError {
    fn from(error: uniffi::UnexpectedUniFFICallbackError) -> Self {
        Self::Failed {
            reason: error.reason,
        }
    }
}

/// File attributes a document provider reports. Zero means unknown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, uniffi::Record)]
pub struct DocumentAttributes {
    pub size: i64,
    pub modified_ns: i64,
}

/// Names relative to a folder the user granted, served by the host (Android SAF). Paths are
/// logical and never handed to the OS as file paths. Called from the core's IO lanes.
#[uniffi::export(with_foreign)]
pub trait DocumentProvider: Send + Sync {
    /// # Errors
    /// The folder cannot be listed.
    fn list(&self, directory: String) -> Result<Vec<String>, PlatformError>;
    /// # Errors
    /// The item cannot be queried.
    fn is_directory(&self, path: String) -> Result<bool, PlatformError>;
    /// # Errors
    /// The document cannot be read.
    fn read(&self, path: String) -> Result<Vec<u8>, PlatformError>;
    /// Size and dates, without downloading the document.
    /// # Errors
    /// The metadata is unavailable.
    fn attributes(&self, path: String) -> Result<DocumentAttributes, PlatformError>;
    /// Refuses to replace a document that changed since `expected`; `None` creates exclusively.
    /// # Errors
    /// The content differs from `expected`, or the write fails.
    fn save(
        &self,
        path: String,
        expected: Option<Vec<u8>>,
        content: Vec<u8>,
    ) -> Result<(), PlatformError>;
    /// # Errors
    /// The folder exists or cannot be created.
    fn mkdir(&self, path: String) -> Result<(), PlatformError>;
    /// # Errors
    /// The destination exists or the provider refuses the move.
    fn rename(&self, from: String, to: String) -> Result<(), PlatformError>;
}

/// How the core reaches a vault the user granted.
#[derive(uniffi::Enum)]
pub enum VaultAccess {
    /// iOS, after `startAccessingSecurityScopedResource`.
    Folder { path: String },
    /// Android, through the Storage Access Framework.
    Provider { provider: Arc<dyn DocumentProvider> },
}

/// Services only the host can give. Called from the core's worker threads, never from the UI
/// thread.
#[uniffi::export(with_foreign)]
pub trait Platform: Send + Sync {
    /// Turns an opaque grant the shell persisted into access to the vault.
    /// # Errors
    /// The grant is no longer valid.
    fn resolve_vault(&self, grant: String) -> Result<VaultAccess, PlatformError>;
    fn release_vault(&self, grant: String);
    /// The local date, ISO 8601: Rust cannot read the local offset safely on mobile.
    fn today(&self) -> String;
}

/// Where the core delivers state and effects. Called on the core thread, in order.
///
/// Shells hop to their UI thread inside each call (iOS: `DispatchQueue.main.async`; Android:
/// `StateFlow.value` or a channel collected on Main) and return at once: the core thread waits
/// for nothing else. A call must not throw. If one does, the core logs it, stops calling the
/// sink, writes what is pending and ends; `App::dispatch` then returns `CoreError::Stopped`.
///
/// The first `update` is full (every slice) but not necessarily the launch state: it may already
/// carry `ShellView::loading == false` when the preferences were read before it was flushed
/// (§2.3, §6). Shells render whatever state arrives and never wait for a loading state.
#[uniffi::export(with_foreign)]
pub trait ShellSink: Send + Sync {
    fn update(&self, update: Update);
    fn effects(&self, effects: Vec<Effect>);
}
