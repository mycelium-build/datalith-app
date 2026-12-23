//! Small, app-private preferences. Bookmarks and persisted grants stay native.
use crate::{VaultError, documentation::DATA_DIR};
use datalith_vault::file_ops::write_atomic;
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;

static WRITER: Mutex<()> = Mutex::new(());

fn path() -> Result<PathBuf, VaultError> {
    DATA_DIR
        .get()
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join("mobile-settings.json"))
        .ok_or(VaultError::Unavailable)
}

/// # Errors
/// Only a missing file is equivalent to using defaults. Invalid JSON is never overwritten.
#[uniffi::export]
pub fn read_settings() -> Result<HashMap<String, String>, VaultError> {
    match fs::read(path()?) {
        Ok(data) => serde_json::from_slice(&data).map_err(|_| VaultError::Unavailable),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(HashMap::new()),
        Err(_) => Err(VaultError::Unavailable),
    }
}

/// # Errors
/// Reports storage failures and rejects stale updates to the same preference.
#[uniffi::export]
pub fn set_setting(key: String, expected: Option<String>, value: String) -> Result<(), VaultError> {
    let _guard = WRITER.lock().map_err(|_| VaultError::Unavailable)?;
    let mut settings = read_settings()?;
    match (settings.insert(key, value), expected) {
        (None, None) => {}
        (Some(old), Some(expected)) if old == expected => {}
        _ => return Err(VaultError::Conflict),
    }
    let bytes = serde_json::to_vec(&settings).map_err(|_| VaultError::Unavailable)?;
    write_atomic(&path()?, &bytes).map_err(|_| VaultError::Unavailable)
}
