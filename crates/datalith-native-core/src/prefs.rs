//! `prefs.json`: every preference of the app in one versioned file in `data_dir`, written
//! atomically by the core (architecture §2.5). The slices add their fields.

use std::collections::BTreeMap;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::files::{RecentVault, VaultMemory};
use crate::vault::VaultRef;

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
    /// The vaults the user opened, most recent first, with their opaque grants.
    pub recent_vaults: Vec<RecentVault>,
    /// The vault reopened at launch.
    pub open_vault: Option<VaultRef>,
    /// Expanded folders and the current file, per vault (`VaultRef::key`).
    pub vaults: BTreeMap<String, VaultMemory>,
    /// Keys this build does not know, kept as they are so nothing is lost on a rewrite.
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

/// Reads `prefs.json`: `None` when there is no file yet.
///
/// # Errors
/// The file exists but cannot be read, is not valid preferences JSON, or was written by a newer
/// format than [`VERSION`]. The caller must then leave the file alone.
pub fn load(data_dir: &Path) -> Result<Option<Prefs>, String> {
    let file = path(data_dir);
    let describe = |error: &dyn std::fmt::Display| format!("{}: {error}", file.display());
    match std::fs::read(&file) {
        Ok(bytes) => {
            let mut prefs: Prefs =
                serde_json::from_slice(&bytes).map_err(|error| describe(&error))?;
            if prefs.version > VERSION {
                return Err(describe(&format_args!(
                    "format {} is newer than this build's {VERSION}",
                    prefs.version
                )));
            }
            prefs.version = VERSION;
            Ok(Some(prefs))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(describe(&error)),
    }
}

/// Writes `prefs.json` through a temporary sibling and a rename, then syncs the folder, so a
/// reader never sees half a file and the rename survives a power loss.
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
    sync_directory(data_dir).map_err(|error| describe(&error))
}

/// Makes a rename inside `directory` durable.
#[cfg(unix)]
fn sync_directory(directory: &Path) -> std::io::Result<()> {
    std::fs::File::open(directory)?.sync_all()
}

/// Windows cannot open a folder as a file; NTFS journals the rename.
#[cfg(not(unix))]
#[expect(clippy::unnecessary_wraps, reason = "the Unix version can fail")]
const fn sync_directory(_directory: &Path) -> std::io::Result<()> {
    Ok(())
}

#[cfg(test)]
#[allow(clippy::panic_in_result_fn, reason = "a test fails by asserting")]
mod tests {
    use super::{Prefs, VERSION, load, path, save};

    #[test]
    fn missing_file_is_none() -> Result<(), String> {
        let dir = tempfile::tempdir().map_err(|error| error.to_string())?;
        assert_eq!(load(dir.path())?, None);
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
        let mut prefs = load(dir.path())?.ok_or("no prefs")?;
        assert_eq!(prefs.launches, 2);
        prefs.launches = 3;
        save(dir.path(), &prefs)?;
        let again = load(dir.path())?.ok_or("no prefs")?;
        assert_eq!(again, prefs);
        assert_eq!(again.version, VERSION);
        assert!(again.unknown.contains_key("futureKey"));
        Ok(())
    }

    #[test]
    fn a_file_without_version_is_this_version() -> Result<(), String> {
        let dir = tempfile::tempdir().map_err(|error| error.to_string())?;
        std::fs::write(path(dir.path()), r#"{"launches": 4}"#)
            .map_err(|error| error.to_string())?;
        let prefs = load(dir.path())?.ok_or("no prefs")?;
        assert_eq!((prefs.version, prefs.launches), (VERSION, 4));
        Ok(())
    }

    #[test]
    fn unreadable_files_are_errors() -> Result<(), String> {
        for content in [
            "{",
            r#"{"version": 1, "launches": "three"}"#,
            r#"{"version": 2, "launches": 1}"#,
        ] {
            let dir = tempfile::tempdir().map_err(|error| error.to_string())?;
            std::fs::write(path(dir.path()), content).map_err(|error| error.to_string())?;
            assert!(load(dir.path()).is_err(), "{content}");
        }
        Ok(())
    }

    #[test]
    fn save_creates_the_folder() -> Result<(), String> {
        let dir = tempfile::tempdir().map_err(|error| error.to_string())?;
        let nested = dir.path().join("a/b");
        save(&nested, &Prefs::new())?;
        assert_eq!(load(&nested)?, Some(Prefs::new()));
        Ok(())
    }
}
