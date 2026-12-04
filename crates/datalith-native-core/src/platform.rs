//! What the core asks of its host (architecture §2.2, §2.5).

use std::sync::Arc;

use crate::view::{Effect, Update};

/// A failure the host reports.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Error)]
pub enum PlatformError {
    // Not `message`: Kotlin exceptions already have one.
    Failed {
        reason: String,
    },
    /// The destination exists: a document provider refuses to create or move over an item.
    Exists,
}

impl std::fmt::Display for PlatformError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Failed { reason } => f.write_str(reason),
            Self::Exists => f.write_str("The destination exists"),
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
#[derive(Clone, Debug, Default, PartialEq, Eq, uniffi::Record)]
pub struct DocumentAttributes {
    pub size: i64,
    pub modified_ns: i64,
    /// An id of the document that stays the same when it is renamed or moved (a provider's
    /// stable document id): how the core finds a note in editing another app renamed. Empty when
    /// the provider has none. Path-based ids (a renamed document gets a new one) may be given: the
    /// core then finds a renamed note only by its content, when that is unambiguous.
    pub document_id: String,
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
    /// The content differs from `expected`, the document exists when `expected` is `None`
    /// (`Exists`), or the write fails.
    fn save(
        &self,
        path: String,
        expected: Option<Vec<u8>>,
        content: Vec<u8>,
    ) -> Result<(), PlatformError>;
    /// # Errors
    /// The folder exists (`Exists`) or cannot be created.
    fn mkdir(&self, path: String) -> Result<(), PlatformError>;
    /// # Errors
    /// The destination exists (`Exists`: never replace it) or the provider refuses the move.
    fn rename(&self, from: String, to: String) -> Result<(), PlatformError>;
}

/// How the core reaches a vault the user granted.
#[derive(uniffi::Enum)]
pub enum VaultAccess {
    /// iOS, after `startAccessingSecurityScopedResource`.
    Folder { path: String },
    /// Android, through the Storage Access Framework. `writable`: the permission the shell
    /// persisted for the grant includes writing (`FLAG_GRANT_WRITE_URI_PERMISSION`). The core never
    /// calls a write method of a read-only grant's provider, and opens its vault read-only.
    Provider {
        provider: Arc<dyn DocumentProvider>,
        writable: bool,
    },
}

/// Services only the host can give. Called from the core's worker threads, never from the UI
/// thread.
#[uniffi::export(with_foreign)]
pub trait Platform: Send + Sync {
    /// Turns an opaque grant the shell persisted into access to the vault. Each successful call
    /// is balanced by exactly one `release_vault` of the same grant: when the vault fails to open
    /// after all, when another vault replaces it, and when the app object goes away.
    /// # Errors
    /// The grant is no longer valid.
    fn resolve_vault(&self, grant: String) -> Result<VaultAccess, PlatformError>;
    fn release_vault(&self, grant: String);
    /// The local date, ISO 8601: Rust cannot read the local offset safely on mobile.
    fn today(&self) -> String;
    /// Of `paths`, absolute paths of a `Folder` vault's files, those not local yet (kept only in
    /// the cloud), whose download it starts. Called again with the rest until none is left; a host
    /// whose files are always local returns nothing.
    fn download(&self, paths: Vec<String>) -> Vec<String>;
    /// A line for the system log (subsystem `build.mycelium.datalith.core`, category `vault`):
    /// how long each step of opening a vault took.
    fn log(&self, message: String);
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
