//! `prefs.json`: every preference of the app in one versioned file in `data_dir`, written
//! atomically by the core (architecture §2.5). The slices add their fields.

use std::collections::BTreeMap;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::files::{MAX_RECENT_VAULTS, RecentVault, VaultMemory};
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
    /// Expanded folders, the current file and the trail of ← →, per vault (`VaultRef::key`).
    pub vaults: BTreeMap<String, VaultMemory>,
    /// The settings of the schema (§12.4) that differ from their default, by their key.
    pub settings: BTreeMap<String, String>,
    /// The variant in the light slot, by name; the default when `None` (`theme::slots`).
    pub theme_light: Option<String>,
    /// The variant in the dark slot, by name.
    pub theme_dark: Option<String>,
    /// The imported theme families, each its normalized file.
    pub themes: Vec<String>,
    /// The font family chosen per variant (by name) and role (`interface`…), by its key.
    pub fonts: BTreeMap<String, BTreeMap<String, String>>,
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

/// A recent vault as an app kept it before the core.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct LegacyRecent {
    pub grant: String,
    pub name: String,
}

/// What an app remembered of one vault before the core.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct LegacyVaultMemory {
    /// The vault's grant; `None` is the documentation.
    pub grant: Option<String>,
    pub expanded: Vec<String>,
    pub current: Option<String>,
    /// The files search listed as recent, most recent first.
    pub recent_files: Vec<String>,
}

/// The preferences an app kept before the core (Android `DataStore`, iOS `UserDefaults`), handed
/// over once by [`migrate`] (architecture §9.3).
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct LegacyPrefs {
    /// Most recent first.
    pub recent_vaults: Vec<LegacyRecent>,
    /// The vault open last, by its grant, when it was a folder.
    pub open_grant: Option<String>,
    /// The vault open last was the documentation.
    pub open_documentation: bool,
    pub vaults: Vec<LegacyVaultMemory>,
}

impl LegacyPrefs {
    /// The same preferences in this build's format.
    #[must_use]
    pub fn into_prefs(self) -> Prefs {
        let mut prefs = Prefs::new();
        for recent in self.recent_vaults {
            if prefs.recent_vaults.len() < MAX_RECENT_VAULTS
                && !prefs
                    .recent_vaults
                    .iter()
                    .any(|known| known.grant == recent.grant)
            {
                prefs.recent_vaults.push(RecentVault {
                    grant: recent.grant,
                    name: recent.name,
                    root: None,
                });
            }
        }
        prefs.open_vault = match (self.open_documentation, self.open_grant) {
            (true, _) => Some(VaultRef::Documentation),
            (false, Some(grant)) => Some(VaultRef::Folder { grant }),
            (false, None) => None,
        };
        for memory in self.vaults {
            let target = memory
                .grant
                .map_or(VaultRef::Documentation, |grant| VaultRef::Folder { grant });
            prefs.vaults.insert(
                target.key(),
                VaultMemory {
                    expanded: memory.expanded.into_iter().collect(),
                    current: memory.current,
                    recent_files: memory
                        .recent_files
                        .into_iter()
                        .take(crate::search::MAX_RECENT_FILES)
                        .collect(),
                    ..VaultMemory::default()
                },
            );
        }
        prefs
    }
}

/// Writes `legacy` as `prefs.json` when there is no `prefs.json` yet.
///
/// Once: a later launch never overwrites what the core wrote. The old store is left as it is, so
/// a previous build still runs. Returns whether it wrote. The shell calls it before `AppStarted`.
///
/// # Errors
/// The folder cannot be read or written.
pub fn migrate(data_dir: &Path, legacy: LegacyPrefs) -> Result<bool, String> {
    match path(data_dir).try_exists() {
        Ok(true) => Ok(false),
        Ok(false) => save(data_dir, &legacy.into_prefs()).map(|()| true),
        Err(error) => Err(format!("{}: {error}", path(data_dir).display())),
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
    use super::{
        LegacyPrefs, LegacyRecent, LegacyVaultMemory, Prefs, VERSION, load, migrate, path, save,
    };
    use crate::vault::VaultRef;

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

    #[test]
    fn migration_runs_once_and_keeps_every_field() -> Result<(), String> {
        let dir = tempfile::tempdir().map_err(|error| error.to_string())?;
        let recent = |grant: &str| LegacyRecent {
            grant: grant.to_owned(),
            name: grant.to_uppercase(),
        };
        let legacy = LegacyPrefs {
            recent_vaults: vec![recent("b"), recent("a"), recent("b")],
            open_grant: Some("b".to_owned()),
            open_documentation: false,
            vaults: vec![
                LegacyVaultMemory {
                    grant: Some("b".to_owned()),
                    expanded: vec!["x".to_owned(), "x/y".to_owned()],
                    current: Some("x/y/Note.md".to_owned()),
                    recent_files: vec!["x/y/Note.md".to_owned(), "A.md".to_owned()],
                },
                LegacyVaultMemory {
                    grant: None,
                    expanded: Vec::new(),
                    current: Some("Welcome.md".to_owned()),
                    recent_files: Vec::new(),
                },
            ],
        };
        assert!(migrate(dir.path(), legacy.clone())?);
        let prefs = load(dir.path())?.ok_or("no prefs")?;
        let grants: Vec<&str> = prefs
            .recent_vaults
            .iter()
            .map(|recent| recent.grant.as_str())
            .collect();
        assert_eq!(grants, ["b", "a"], "deduplicated, order kept");
        assert_eq!(
            prefs.open_vault,
            Some(VaultRef::Folder {
                grant: "b".to_owned()
            })
        );
        let memory = prefs.vaults.get("folder:b").ok_or("no memory")?;
        assert_eq!(memory.current.as_deref(), Some("x/y/Note.md"));
        assert!(memory.expanded.contains("x/y"));
        assert_eq!(memory.recent_files, ["x/y/Note.md", "A.md"]);
        assert_eq!(
            prefs
                .vaults
                .get("documentation")
                .and_then(|memory| memory.current.as_deref()),
            Some("Welcome.md")
        );
        // Once: the core's own file is never replaced.
        let documentation = LegacyPrefs {
            open_documentation: true,
            ..legacy
        };
        assert!(!migrate(dir.path(), documentation.clone())?);
        assert_eq!(load(dir.path())?, Some(prefs));
        assert_eq!(
            documentation.into_prefs().open_vault,
            Some(VaultRef::Documentation)
        );
        Ok(())
    }
}
