//! Share extensions only need the stable folder rules and a directory check.
use datalith_vault::{incoming::safe_relative, purposes};
use std::path::Path;

#[derive(Debug, PartialEq, Eq, uniffi::Error)]
pub enum InboxError {
    Unavailable,
    Invalid,
}

impl std::fmt::Display for InboxError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Unavailable => "Cannot read inbox folders",
            Self::Invalid => "Invalid folder rules",
        })
    }
}

impl std::error::Error for InboxError {}

impl From<uniffi::UnexpectedUniFFICallbackError> for InboxError {
    fn from(_: uniffi::UnexpectedUniFFICallbackError) -> Self {
        Self::Unavailable
    }
}

#[uniffi::export(callback_interface)]
pub trait InboxSource: Send + Sync {
    /// Read only the supplied .datalith/folders.toml within the grant, without
    /// following symlinks. Return None only when the file is absent.
    /// # Errors
    /// Report unavailable or incomplete reads.
    fn read_folders_toml(&self, path: String) -> Result<Option<Vec<u8>>, InboxError>;

    /// Check a visible relative path within the same grant, without following
    /// symlinks. A missing folder or a regular file returns false.
    /// # Errors
    /// Report a provider failure when the folder cannot be checked.
    fn is_folder(&self, path: String) -> Result<bool, InboxError>;
}

/// Existing clipper destinations in path order. The empty string is the root.
/// # Errors
/// Distinguishes unavailable storage from invalid folder rules.
#[uniffi::export]
#[expect(
    clippy::needless_pass_by_value,
    reason = "UniFFI passes an owned callback interface for the duration of this call"
)]
pub fn inbox_folders(source: Box<dyn InboxSource>) -> Result<Vec<String>, InboxError> {
    // The share extension can run before start() installs the vault environment.
    let path = Path::new(datalith_vault::DATALITH_DIR_NAME).join(purposes::PURPOSES_FILE);
    let Some(bytes) = source.read_folders_toml(path.to_string_lossy().into_owned())? else {
        return Ok(Vec::new());
    };
    let content = std::str::from_utf8(&bytes).map_err(|_| InboxError::Invalid)?;
    let entries = purposes::parse(content, Path::new(".")).map_err(|_| InboxError::Invalid)?;
    let mut folders = Vec::new();
    for path in purposes::inbox_folders(&entries) {
        if path == "." {
            folders.push(String::new());
        } else if safe_relative(path) && source.is_folder(path.to_owned())? {
            folders.push(path.to_owned());
        }
    }
    Ok(folders)
}

/// Return updated stable folder rules. Supply None only for a missing file.
///
/// # Errors
/// Returns Invalid for invalid UTF-8, malformed rules or an unsafe folder.
#[uniffi::export]
pub fn ensure_inbox_folders_toml(
    existing: Option<Vec<u8>>,
    folder: &str,
) -> Result<Vec<u8>, InboxError> {
    let content =
        String::from_utf8(existing.unwrap_or_default()).map_err(|_| InboxError::Invalid)?;
    purposes::ensure_inbox(&content, folder)
        .map(String::into_bytes)
        .map_err(|_| InboxError::Invalid)
}
