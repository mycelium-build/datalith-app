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

const OPEN_MODE: &str = "openMode";

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum OpeningMode {
    Reading,
    Editing,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct OpeningPreference {
    pub mode: OpeningMode,
    pub saved: Option<String>,
}

/// Reading avoids opening the keyboard on each visit.
/// # Errors
/// Returns the storage error if settings cannot be read.
#[uniffi::export]
pub fn opening_preference() -> Result<OpeningPreference, VaultError> {
    let saved = read_settings()?.remove(OPEN_MODE);
    let mode = if saved.as_deref() == Some("editing") {
        OpeningMode::Editing
    } else {
        OpeningMode::Reading
    };
    Ok(OpeningPreference { mode, saved })
}

/// # Errors
/// Rejects stale changes and reports storage errors.
#[uniffi::export]
pub fn choose_opening_mode(expected: Option<String>, mode: OpeningMode) -> Result<(), VaultError> {
    let value = match mode {
        OpeningMode::Editing => "editing",
        OpeningMode::Reading => "reading",
    };
    set_setting(OPEN_MODE.into(), expected, value.into())
}

/// Use the cached preference for existing notes. Bases and task lists open in
/// their structured views. Creation enters the editor for any writable text file.
#[must_use]
#[uniffi::export]
pub fn document_mode(
    preference: OpeningMode,
    path: &str,
    read_only: bool,
    created: bool,
) -> OpeningMode {
    use datalith_core::file_types::FileKind;
    if read_only {
        return OpeningMode::Reading;
    }
    match FileKind::for_path(std::path::Path::new(path)) {
        Some(FileKind::Markdown | FileKind::TodoTxt | FileKind::Base) if created => {
            OpeningMode::Editing
        }
        Some(FileKind::Markdown) => preference,
        _ => OpeningMode::Reading,
    }
}

const THEME_PREFERENCE: &str = "theme_preference";

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum ThemePreference {
    System,
    Light,
    Dark,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct AppearancePreference {
    pub mode: ThemePreference,
    pub saved: Option<String>,
}

/// Use the desktop setting independently of the two theme names.
/// # Errors
/// Returns the storage error if settings cannot be read.
#[uniffi::export]
pub fn appearance_preference() -> Result<AppearancePreference, VaultError> {
    let saved = read_settings()?.remove(THEME_PREFERENCE);
    let mode = match saved.as_deref() {
        Some("light") => ThemePreference::Light,
        Some("dark") => ThemePreference::Dark,
        _ => ThemePreference::System,
    };
    Ok(AppearancePreference { mode, saved })
}

/// # Errors
/// Rejects stale changes and reports storage errors.
#[uniffi::export]
pub fn choose_appearance(
    expected: Option<String>,
    mode: ThemePreference,
) -> Result<(), VaultError> {
    let value = match mode {
        ThemePreference::System => "system",
        ThemePreference::Light => "light",
        ThemePreference::Dark => "dark",
    };
    set_setting(THEME_PREFERENCE.into(), expected, value.into())
}
