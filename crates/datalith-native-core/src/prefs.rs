//! `prefs.json`: every preference of the app in one versioned file in `data_dir`, written
//! atomically by the core (architecture §2.5). The slices add their fields.

use std::io::Write as _;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// The file name inside `AppConfig::data_dir`.
pub const FILE_NAME: &str = "prefs.json";

/// The format this build writes.
pub const VERSION: u32 = 1;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub version: u32,
    /// Launches counted so far; the empty-content hint stops after the third (§2.3).
    pub launches: u32,
    /// Keys a newer build wrote, kept as they are so a downgrade loses nothing.
    #[serde(flatten)]
    pub unknown: Map<String, Value>,
}

impl Prefs {
    /// A fresh file.
    #[must_use]
    pub fn new() -> Self {
        Self {
            version: VERSION,
            ..Self::default()
        }
    }
}

#[must_use]
pub fn path(data_dir: &Path) -> PathBuf {
    data_dir.join(FILE_NAME)
}

/// Reads `prefs.json`. A missing file gives fresh preferences.
///
/// # Errors
/// The file exists but cannot be read or is not valid preferences JSON.
pub fn load(data_dir: &Path) -> Result<Prefs, String> {
    let file = path(data_dir);
    match std::fs::read(&file) {
        Ok(bytes) => {
            let mut prefs: Prefs = serde_json::from_slice(&bytes)
                .map_err(|error| format!("{}: {error}", file.display()))?;
            prefs.version = prefs.version.max(VERSION);
            Ok(prefs)
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Prefs::new()),
        Err(error) => Err(format!("{}: {error}", file.display())),
    }
}

/// Writes `prefs.json` through a temporary sibling and a rename, so a reader never sees half a
/// file.
///
/// # Errors
/// The folder cannot be created or written.
pub fn save(data_dir: &Path, prefs: &Prefs) -> Result<(), String> {
    let describe = |error: &dyn std::fmt::Display| format!("{}: {error}", path(data_dir).display());
    std::fs::create_dir_all(data_dir).map_err(|error| describe(&error))?;
    let bytes = serde_json::to_vec_pretty(prefs).map_err(|error| describe(&error))?;
    let mut temporary =
        tempfile::NamedTempFile::new_in(data_dir).map_err(|error| describe(&error))?;
    temporary
        .write_all(&bytes)
        .and_then(|()| temporary.as_file().sync_all())
        .map_err(|error| describe(&error))?;
    temporary
        .persist(path(data_dir))
        .map_err(|error| describe(&error))?;
    Ok(())
}

#[cfg(test)]
#[allow(clippy::panic_in_result_fn, reason = "a test fails by asserting")]
mod tests {
    use super::{Prefs, VERSION, load, path, save};

    #[test]
    fn missing_file_gives_fresh_prefs() -> Result<(), String> {
        let dir = tempfile::tempdir().map_err(|error| error.to_string())?;
        assert_eq!(load(dir.path())?, Prefs::new());
        Ok(())
    }

    #[test]
    fn round_trip_keeps_unknown_keys() -> Result<(), String> {
        let dir = tempfile::tempdir().map_err(|error| error.to_string())?;
        std::fs::write(
            path(dir.path()),
            r#"{"version": 1, "launches": 2, "futureKey": [1, 2]}"#,
        )
        .map_err(|error| error.to_string())?;
        let mut prefs = load(dir.path())?;
        assert_eq!(prefs.launches, 2);
        prefs.launches = 3;
        save(dir.path(), &prefs)?;
        let again = load(dir.path())?;
        assert_eq!(again, prefs);
        assert_eq!(again.version, VERSION);
        assert!(again.unknown.contains_key("futureKey"));
        Ok(())
    }

    #[test]
    fn unreadable_file_is_an_error() -> Result<(), String> {
        let dir = tempfile::tempdir().map_err(|error| error.to_string())?;
        std::fs::write(path(dir.path()), "{").map_err(|error| error.to_string())?;
        assert!(load(dir.path()).is_err());
        Ok(())
    }
}
