//! The open vault, on the IO side (architecture §2.5, §6).
//!
//! One [`VaultSession`] at a time, opened, read and written on io-serial only. `update` never
//! touches it: it sends [`crate::update::Job`]s and gets plain values back.
//!
//! The session owns the vault's one `VaultCatalog` (and, on Android, the provider mount behind
//! it): one catalog per vault (§6).

use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use datalith_core::file_types::{FileKind, registered_file_types};
use datalith_vault::links::{self, LinkTarget};
use datalith_vault::source::provider::{Attributes, DocumentProvider as Backend, Mount};
use datalith_vault::source::{self, EmbeddedVault};
use datalith_vault::{
    CatalogState, VaultCatalog, draft, environment, file_ops, path as vault_path,
};
use serde::{Deserialize, Serialize};

use crate::platform::{DocumentProvider, Platform, PlatformError, VaultAccess};
use crate::reader::Target;
use crate::view::FileRowKind;

include!(concat!(env!("OUT_DIR"), "/docs_vault.rs"));

/// The documentation vault, embedded read-only (the vault switcher's first entry).
pub const DOCUMENTATION: EmbeddedVault =
    EmbeddedVault::new("documentation", "Datalith Documentation", DOCS_FILES);

static ENVIRONMENT_DIR: OnceLock<PathBuf> = OnceLock::new();

/// Declares the embedded documentation and where vault caches live, once per process. The first
/// caller wins.
///
/// Drafts are not kept there: they are user data, and the cache folder is purgeable (iOS
/// `Library/Caches`). They live in [`drafts_dir`] under `AppConfig::data_dir`.
pub fn init_environment(cache_dir: &Path) {
    ENVIRONMENT_DIR.get_or_init(|| cache_dir.to_owned());
    environment::init(environment::VaultEnvironment {
        embedded_vaults: &[DOCUMENTATION],
        channel_directory: None,
        app_data_dir: || ENVIRONMENT_DIR.get().cloned().unwrap_or_default(),
    });
}

/// Where the editor stages drafts (`datalith_vault::draft`): user data, under `AppConfig::data_dir`
/// (iOS Application Support or the App Group container, Android `filesDir`), never the cache.
#[must_use]
pub fn drafts_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("drafts")
}

/// Moves the drafts an earlier build left under `cache_dir/drafts` to [`drafts_dir`], once.
///
/// Earlier builds staged drafts in the vault environment's data folder, which was the cache. The
/// old folder is removed when empty. A draft already in the new folder is newer and stays. Best
/// effort: a draft that cannot be moved stays where it was, and the next start tries again.
pub fn migrate_drafts(cache_dir: &Path, data_dir: &Path) {
    let legacy = cache_dir.join("drafts");
    let target = drafts_dir(data_dir);
    if legacy == target {
        return;
    }
    let Ok(entries) = std::fs::read_dir(&legacy) else {
        return;
    };
    let _ = std::fs::create_dir_all(&target);
    for entry in entries.flatten() {
        let from = entry.path();
        // A draft is named by its note's key: 64 hex digits. Anything else is not ours to move.
        let name = entry.file_name();
        let is_draft = name.to_str().is_some_and(|name| {
            name.len() == 64 && name.bytes().all(|byte| byte.is_ascii_hexdigit())
        });
        if !is_draft || !from.is_file() {
            continue;
        }
        let to = target.join(&name);
        // Renamed, or copied across volumes; the old copy goes once the new one is there.
        let moved =
            to.exists() || std::fs::rename(&from, &to).is_ok() || std::fs::copy(&from, &to).is_ok();
        if moved && from.exists() {
            let _ = std::fs::remove_file(&from);
        }
    }
    let _ = std::fs::remove_dir(&legacy);
}

/// The row of the walk copy among the recent vaults: the switcher's walk steps act on a recent
/// row, which a fresh install has none of (§12.7).
#[cfg(feature = "parity-walk")]
pub const WALK_GRANT: &str = "parity-walk";

/// Which vault: what `prefs.json` remembers and what a job opens.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum VaultRef {
    /// The embedded documentation, read-only.
    Documentation,
    /// A folder the user granted; the grant is the shell's opaque token.
    Folder { grant: String },
    /// A writable copy of the documentation for the parity walk (§12.7). Never remembered.
    #[cfg(feature = "parity-walk")]
    #[serde(skip)]
    WalkCopy,
}

impl VaultRef {
    /// Its key in `prefs.json`'s per-vault memory.
    #[must_use]
    pub fn key(&self) -> String {
        match self {
            Self::Documentation => "documentation".to_owned(),
            Self::Folder { grant } => format!("folder:{grant}"),
            #[cfg(feature = "parity-walk")]
            Self::WalkCopy => "walk".to_owned(),
        }
    }

    /// Whether the app remembers it across launches.
    #[must_use]
    pub const fn remembered(&self) -> bool {
        match self {
            Self::Documentation | Self::Folder { .. } => true,
            #[cfg(feature = "parity-walk")]
            Self::WalkCopy => false,
        }
    }

    /// The grant of its row among the switcher's recent vaults: a folder's own; the walk copy's
    /// [`WALK_GRANT`]; none for the documentation, which has no row.
    #[must_use]
    pub fn row_grant(&self) -> Option<&str> {
        match self {
            Self::Folder { grant } => Some(grant),
            Self::Documentation => None,
            #[cfg(feature = "parity-walk")]
            Self::WalkCopy => Some(WALK_GRANT),
        }
    }

    #[must_use]
    pub fn grant(&self) -> Option<&str> {
        match self {
            Self::Folder { grant } => Some(grant),
            Self::Documentation => None,
            #[cfg(feature = "parity-walk")]
            Self::WalkCopy => None,
        }
    }
}

/// One file or folder of the tree, in depth-first order: folders first, then by name.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct TreeEntry {
    /// Vault-relative, `/`-separated: the row id.
    pub path: String,
    pub name: String,
    pub kind: FileRowKind,
    /// 0 at the root.
    pub depth: u32,
}

impl TreeEntry {
    #[must_use]
    pub fn is_folder(&self) -> bool {
        self.kind == FileRowKind::Folder
    }
}

/// What opening a vault gives `update`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Opened {
    /// The folder's name; `None` for the documentation, which `update` names from the table.
    pub name: Option<String>,
    pub writable: bool,
    pub entries: Vec<TreeEntry>,
    /// Where the vault resolved: its canonical folder, or its provider's mount. Two grants of one
    /// folder (a folder deleted and made again, then picked) resolve to the same root.
    pub root: String,
}

/// What a new item is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NewKind {
    Note,
    Todo,
    Base,
    Folder,
}

impl NewKind {
    /// The extension a new item of this kind gets, with its dot; empty for a folder.
    #[must_use]
    pub const fn extension(self) -> &'static str {
        match self {
            Self::Note => ".md",
            Self::Todo => ".todotxt",
            Self::Base => ".base",
            Self::Folder => "",
        }
    }
}

/// A write to the vault, on io-serial. Paths are vault-relative; `""` is the root.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum FileOp {
    /// `name` already carries its extension.
    Create {
        folder: String,
        name: String,
        kind: NewKind,
    },
    /// A rename or a move: `to` is the whole new vault-relative path. Links are rewritten.
    Rename {
        path: String,
        to: String,
    },
    Duplicate {
        path: String,
    },
    /// Moves the item aside; `token` names it for an undo.
    Delete {
        path: String,
        token: u64,
    },
    /// Puts a deleted item back. `current`: the current file when it was deleted, the item or
    /// one inside it, current again once it is back.
    Restore {
        token: u64,
        path: String,
        current: Option<String>,
    },
}

/// What a write did.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum FileDone {
    Created { path: String },
    Renamed { links: u64, complete: bool },
    Duplicated { path: String },
    Deleted,
    Restored,
}

/// Why a write was refused or failed. Not `message`: Kotlin exceptions already have one.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum FileError {
    /// Something already has that name.
    NameTaken,
    /// The path is not a valid item of this vault.
    Invalid,
    Failed {
        reason: String,
    },
}

/// A grant the platform resolved: released exactly once, when this is dropped (a failed open, a
/// replaced session, the app object going away).
pub struct Grant {
    grant: String,
    host: Arc<dyn Platform>,
}

impl Drop for Grant {
    fn drop(&mut self) {
        self.host.release_vault(std::mem::take(&mut self.grant));
    }
}

/// A vault the core opened. One at a time; dropping it releases its grant.
///
/// Fields drop in order: the catalog, then the provider mount
/// that backs them, then the grant that backs the mount.
pub struct VaultSession {
    pub id: u64,
    pub target: VaultRef,
    root: PathBuf,
    catalog: VaultCatalog,
    writable: bool,
    /// The root is a folder of the filesystem: paths are checked against links.
    local: bool,
    /// Where this session's notes stage their drafts: [`drafts_dir`].
    drafts: PathBuf,
    /// What identifies each note this session read or wrote ([`source::identity`]), as it was
    /// then: how a note renamed by another app is found again (`find_note`).
    identities: Mutex<std::collections::HashMap<PathBuf, String>>,
    _mount: Option<Mount>,
    _grant: Option<Grant>,
}

impl std::fmt::Debug for VaultSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VaultSession")
            .field("id", &self.id)
            .field("target", &self.target)
            .field("root", &self.root)
            .finish_non_exhaustive()
    }
}

impl VaultSession {
    /// The session's one catalog.
    #[must_use]
    pub const fn catalog(&self) -> &VaultCatalog {
        &self.catalog
    }

    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    #[must_use]
    pub const fn writable(&self) -> bool {
        self.writable
    }

    /// The path of a vault-relative key, checked lexically: no hidden part, nothing that climbs.
    fn resolve(&self, key: &str) -> Result<PathBuf, FileError> {
        if key.is_empty() {
            return Ok(self.root.clone());
        }
        let hidden = Path::new(key).components().any(|part| match part {
            Component::Normal(name) => name.to_string_lossy().starts_with('.'),
            Component::CurDir
            | Component::ParentDir
            | Component::RootDir
            | Component::Prefix(_) => true,
        });
        if hidden {
            return Err(FileError::Invalid);
        }
        vault_path::path_from_vault_relative(key, &self.root)
            .ok()
            .flatten()
            .filter(|path| path.starts_with(&self.root))
            .ok_or(FileError::Invalid)
    }

    /// An existing item a write acts on (renamed, moved, copied, deleted): [`Self::destination`]
    /// checks, and the item itself is no link.
    fn item(&self, key: &str) -> Result<PathBuf, FileError> {
        if key.is_empty() {
            return Err(FileError::Invalid);
        }
        let path = self.destination(key)?;
        if self.local
            && path
                .symlink_metadata()
                .is_ok_and(|meta| meta.file_type().is_symlink())
        {
            return Err(FileError::Invalid);
        }
        if !source::exists(&path) {
            return Err(FileError::Invalid);
        }
        Ok(path)
    }

    /// A folder a write creates in.
    fn folder(&self, key: &str) -> Result<PathBuf, FileError> {
        let path = self.resolve(key)?;
        self.contained(&path)?;
        if !source::is_dir(&path) {
            return Err(FileError::Invalid);
        }
        Ok(path)
    }

    /// A path a write puts an item at: its folder is the vault's, through no link.
    fn destination(&self, key: &str) -> Result<PathBuf, FileError> {
        let path = self.resolve(key)?;
        let parent = path.parent().ok_or(FileError::Invalid)?;
        self.contained(parent)?;
        Ok(path)
    }

    /// Whether `folder` really is inside the vault on disk, as the old iOS `file_actions` checked:
    /// the lexical checks of [`Self::resolve`] pass a link to a folder outside. The nearest folder
    /// that exists must resolve to itself, so no link sits anywhere between it and the root (the
    /// root is canonical). A folder still to create (Undo into a folder deleted since) is checked
    /// at its nearest existing parent. A provider's paths are names, never followed by the OS.
    fn contained(&self, folder: &Path) -> Result<(), FileError> {
        if !self.local {
            return Ok(());
        }
        let existing = folder
            .ancestors()
            .take_while(|ancestor| ancestor.starts_with(&self.root))
            .find(|ancestor| ancestor.symlink_metadata().is_ok())
            .ok_or(FileError::Invalid)?;
        match existing.canonicalize() {
            Ok(real) if real == existing && real.starts_with(&self.root) => Ok(()),
            _ => Err(FileError::Invalid),
        }
    }

    fn relative(&self, path: &Path) -> String {
        relative(&self.root, path)
    }

    /// The whole tree.
    ///
    /// # Errors
    /// The root cannot be listed.
    pub fn entries(&self) -> Result<Vec<TreeEntry>, String> {
        let mut out = Vec::new();
        self.collect(&self.root, 0, &mut out)
            .map_err(|error| error.to_string())?;
        Ok(out)
    }

    fn collect(&self, dir: &Path, depth: u32, out: &mut Vec<TreeEntry>) -> std::io::Result<()> {
        let mut children: Vec<(bool, String, PathBuf)> = Vec::new();
        for path in source::read_dir(dir)? {
            let name = vault_path::display_name(&path).to_owned();
            if name.starts_with('.') || (!source::is_provider(&path) && path.is_symlink()) {
                continue;
            }
            let folder = source::is_dir(&path);
            if !folder && !source::is_file(&path) {
                continue;
            }
            children.push((folder, name, path));
        }
        children.sort_by_cached_key(|(folder, name, path)| {
            (!*folder, name.to_lowercase(), path.clone())
        });
        for (folder, name, path) in children {
            let kind = if folder {
                FileRowKind::Folder
            } else {
                kind_of(&path)
            };
            out.push(TreeEntry {
                path: self.relative(&path),
                name,
                kind,
                depth,
            });
            if folder {
                // A folder that cannot be listed shows empty rather than failing the tree.
                let _ = self.collect(&path, depth.saturating_add(1), out);
            }
        }
        Ok(())
    }

    /// Reads the note at `key` and renders it, its links resolved. Waits for the catalog's first
    /// sync, which resolves them.
    ///
    /// # Errors
    /// The file cannot be read, or is not text.
    pub fn read_note(&self, key: &str) -> Result<NoteContent, String> {
        let path = self
            .resolve(key)
            .map_err(|_| format!("{key} is not in the vault"))?;
        let bytes = source::read(&path).map_err(|error| error.to_string())?;
        let text = String::from_utf8(bytes.into_owned())
            .map_err(|_| "the file is not UTF-8 text".to_owned())?;
        self.note_identity(&path);
        let (draft, draft_conflict) = self.pending_draft(&path, &text);
        Ok(NoteContent {
            draft,
            draft_conflict,
            ..self.render(&path, text)
        })
    }

    /// The text the editor staged for the file at `key` (a note or a Base definition) and never
    /// wrote, when it differs from `text`, the file's: [`Self::read_note`]'s rule.
    #[must_use]
    pub fn read_draft(&self, key: &str, text: &str) -> (Option<String>, Option<DraftConflict>) {
        self.resolve(key)
            .map_or((None, None), |path| self.pending_draft(&path, text))
    }

    fn pending_draft(&self, path: &Path, text: &str) -> (Option<String>, Option<DraftConflict>) {
        let mut edit = self
            .writable
            .then(|| draft::Edit::open_in(&self.drafts, path, text.to_owned()).ok())
            .flatten()
            .filter(|edit| {
                edit.pending
                    .as_ref()
                    .is_some_and(|pending| *pending != text)
            });
        // The file changed since the draft was typed over it (a sync while the app was closed):
        // the draft wins, as in editing, and the other version is kept beside the file.
        let draft_conflict = edit
            .as_mut()
            .filter(|edit| edit.base() != text)
            .map(|edit| self.keep_conflict(path, text, edit));
        (edit.and_then(|edit| edit.pending), draft_conflict)
    }

    /// Writes `theirs`, the version of `path` a restored draft replaces, to `Name (conflict).md`
    /// beside it, and takes it as the draft's base so it is kept once.
    fn keep_conflict(&self, path: &Path, theirs: &str, edit: &mut draft::Edit) -> DraftConflict {
        let (Some(folder), Some(stem)) = (path.parent(), path.file_stem()) else {
            return DraftConflict::Overwritten;
        };
        let extension = path
            .extension()
            .map_or_else(String::new, |e| format!(".{}", e.to_string_lossy()));
        let name = format!("{} (conflict){extension}", stem.to_string_lossy());
        let copy = vault_path::unique_path(folder, &name);
        if source::save_version(&copy, None, theirs.as_bytes()).is_err() {
            return DraftConflict::Overwritten;
        }
        let _ = edit.rebase(theirs.to_owned());
        self.catalog.refresh_paths(vec![copy.clone()]);
        DraftConflict::Kept(self.relative(&copy))
    }

    /// Stages `text` as the draft of the note at `key`, without writing the file: what typing
    /// that never pauses leaves to recover. A draft already there keeps the version it was typed
    /// over; a new one is typed over `base`, the version the editor last read or wrote, never the
    /// file as it is now: a sync that wrote it meanwhile is then kept as a conflict copy when the
    /// draft is restored.
    ///
    /// # Errors
    /// The vault is read-only, or the draft cannot be written.
    pub fn stage_draft(&self, key: &str, base: &str, text: &str) -> Result<(), String> {
        if !self.writable {
            return Err("This vault is read-only".to_owned());
        }
        let path = self
            .resolve(key)
            .map_err(|_| format!("{key} is not in the vault"))?;
        draft::Edit::open_in(&self.drafts, &path, base.to_owned())
            .and_then(|mut edit| edit.stage(text))
            .map_err(|error| format!("{error:#}"))
    }

    /// Remembers what identifies the note at `path` now ([`source::identity`]).
    fn note_identity(&self, path: &Path) {
        let mut identities = self
            .identities
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        match source::identity(path) {
            Some(identity) => identities.insert(path.to_owned(), identity),
            None => identities.remove(path),
        };
    }

    /// The notes at or under `from` are now at or under `into`: what identifies them follows.
    fn identities_moved(&self, from: &Path, into: &Path) {
        let mut identities = self
            .identities
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let moved: Vec<PathBuf> = identities
            .keys()
            .filter(|path| path.starts_with(from))
            .cloned()
            .collect();
        for old in moved {
            let Some(identity) = identities.remove(&old) else {
                continue;
            };
            let new = match old.strip_prefix(from) {
                Ok(rest) if rest.as_os_str().is_empty() => into.to_owned(),
                Ok(rest) => into.join(rest),
                Err(_) => continue,
            };
            identities.insert(new, identity);
        }
    }

    /// The note in editing at `key` left the tree with `text` not saved (another app renamed,
    /// moved or deleted it). Stages `text` as its draft first (typed over `base`, what the editor
    /// last read or wrote), then looks for it among `candidates`, the notes new in the tree. Its
    /// draft follows it there. `None` when it is not found for sure.
    ///
    /// Found by its file identity (inode on a folder, a provider's stable document id) when the
    /// storage gives one. Else by its content, and only when exactly one candidate holds `base` or
    /// `text`, neither empty: an empty note proves nothing, and two equal notes are ambiguous.
    /// Writing the text to the wrong note would overwrite it; `None` instead writes it to `key`
    /// again and leaves every candidate untouched.
    #[must_use]
    pub fn find_note(
        &self,
        key: &str,
        candidates: &[String],
        base: &str,
        text: &str,
    ) -> Option<String> {
        let _ = self.stage_draft(key, base, text);
        let from = self.resolve(key).ok()?;
        let known = self
            .identities
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&from)
            .cloned();
        let by_identity = known.and_then(|known| {
            candidates.iter().find(|candidate| {
                self.resolve(candidate)
                    .ok()
                    .and_then(|path| source::identity(&path))
                    .is_some_and(|identity| identity == known)
            })
        });
        let found = by_identity.or_else(|| {
            let mut holding = candidates.iter().filter(|candidate| {
                self.read_text(candidate).is_ok_and(|disk| {
                    (!base.is_empty() && disk == base) || (!text.is_empty() && disk == text)
                })
            });
            let first = holding.next()?;
            holding.next().is_none().then_some(first)
        })?;
        if let Ok(to) = self.resolve(found) {
            let _ = draft::rename_in(&self.drafts, &from, &to);
            self.note_identity(&to);
        }
        Some(found.clone())
    }

    /// Checks the task of the note at `key` whose mark sits at byte `mark` off, or back on when
    /// it is `checked`, if the file still holds `expected`: the text it was rendered from.
    /// Returns the note as written.
    ///
    /// # Errors
    /// The vault is read-only, the file changed since, or it cannot be written.
    pub fn toggle_task(
        &self,
        key: &str,
        mark: usize,
        checked: bool,
        expected: &str,
    ) -> Result<NoteContent, String> {
        if !self.writable {
            return Err("This vault is read-only".to_owned());
        }
        let path = self
            .resolve(key)
            .map_err(|_| format!("{key} is not in the vault"))?;
        let current = source::read(&path).map_err(|error| error.to_string())?;
        if current.as_ref() != expected.as_bytes() {
            return Err("the note changed on disk".to_owned());
        }
        let (range, replacement) =
            datalith_core::markdown::source::toggle_task_at(expected, mark, checked)
                .ok_or_else(|| "the task is no longer there".to_owned())?;
        let mut text = expected.to_owned();
        text.replace_range(range, replacement);
        source::save_version(&path, Some(expected.as_bytes()), text.as_bytes())
            .map_err(|error| error.to_string())?;
        self.catalog.refresh_paths(vec![path.clone()]);
        Ok(self.render(&path, text))
    }

    /// Reads the todo list at `key`, and whether it can be written: a file the system marks
    /// read-only in a writable vault is shown read-only.
    ///
    /// # Errors
    /// The file cannot be read, or is not text.
    pub fn read_todo(&self, key: &str) -> Result<(String, bool), String> {
        let text = self.read_text(key)?;
        let locked = self
            .resolve(key)
            .ok()
            .and_then(|path| std::fs::metadata(path).ok())
            .is_some_and(|meta| meta.permissions().readonly());
        Ok((text, self.writable && !locked))
    }

    /// Writes `text` over the todo list at `key`, if the file still holds `base`: the text the
    /// list's last edit started from.
    ///
    /// # Errors
    /// The vault is read-only, the file changed since, or it cannot be written.
    pub fn write_todo(&self, key: &str, base: &str, text: &str) -> Result<(), String> {
        if !self.writable {
            return Err("This vault is read-only".to_owned());
        }
        let path = self
            .resolve(key)
            .map_err(|_| format!("{key} is not in the vault"))?;
        source::save_version(&path, Some(base.as_bytes()), text.as_bytes())
            .map_err(|error| error.to_string())?;
        self.catalog.refresh_paths(vec![path]);
        Ok(())
    }

    /// Writes `text` over the note at `key`, which the editor read as `base`. Returns whether it
    /// wrote over a version another app had saved since.
    ///
    /// The text is staged as a draft first (`datalith_vault::draft`), so it survives a kill or a
    /// failed write; the draft goes once the file holds the text. A draft that cannot be staged
    /// does not stop the write. The file is written with `base`
    /// as the version expected; when another app changed it, the editor's text is written over
    /// that version (the desktop's rule: a conflict keeps the local text and saves it last). A
    /// note deleted meanwhile is created again.
    ///
    /// # Errors
    /// The vault is read-only, or the file cannot be written.
    pub fn save_note(&self, key: &str, base: &str, text: &str) -> Result<bool, String> {
        if !self.writable {
            return Err("This vault is read-only".to_owned());
        }
        let path = self
            .resolve(key)
            .map_err(|_| format!("{key} is not in the vault"))?;
        // The draft is a safety net: when it cannot be staged, the file is still written.
        let mut edit = draft::Edit::open_in(&self.drafts, &path, base.to_owned()).ok();
        if let Some(edit) = edit.as_mut() {
            let _ = edit.stage(text);
        }
        let overwrote = match source::read(&path) {
            Ok(disk) if disk.as_ref() == text.as_bytes() => false,
            Ok(disk) if disk.as_ref() == base.as_bytes() => {
                source::save_version(&path, Some(base.as_bytes()), text.as_bytes())
                    .map_err(|error| error.to_string())?;
                false
            }
            Ok(disk) => {
                source::save_version(&path, Some(disk.as_ref()), text.as_bytes())
                    .map_err(|error| error.to_string())?;
                true
            }
            // A provider may not report a missing document as `NotFound`: it is asked whether it
            // exists.
            Err(error)
                if error.kind() == std::io::ErrorKind::NotFound || !source::exists(&path) =>
            {
                source::save_version(&path, None, text.as_bytes())
                    .map_err(|error| error.to_string())?;
                true
            }
            Err(error) => return Err(error.to_string()),
        };
        // The file holds the text: the draft goes. One left behind holds the file's text, and a
        // draft equal to the file is never restored.
        if let Some(mut edit) = edit {
            let _ = edit.accept(text.to_owned());
        }
        self.note_identity(&path);
        self.catalog.refresh_paths(vec![path]);
        Ok(overwrote)
    }

    /// A write of a Base (`crate::base::BaseWrite`): a property of a note's front matter, or a new
    /// card's note. Returns the note a new card created.
    ///
    /// # Errors
    /// The vault is read-only, the path is not in it, or the file cannot be written.
    pub fn write_base(&self, write: &crate::base::BaseWrite) -> Result<Option<String>, String> {
        use crate::base::BaseWrite;
        if !self.writable {
            return Err("This vault is read-only".to_owned());
        }
        match write {
            BaseWrite::SetProperty { path, key, value } => {
                let file = self
                    .resolve(path)
                    .map_err(|_| format!("{path} is not in the vault"))?;
                if !self.catalog.has_yaml_frontmatter(Path::new(path)) {
                    return Err("This file type has no YAML frontmatter".to_owned());
                }
                datalith_vault::file_ops::update_frontmatter(&file, key, value.as_ref())
                    .map_err(|error| error.to_string())?;
                self.catalog.refresh_paths(vec![file]);
                Ok(None)
            }
            BaseWrite::CreateCard {
                folder,
                title,
                property,
            } => {
                let folder = self
                    .folder(folder)
                    .map_err(|_| format!("{folder} is not a folder of the vault"))?;
                let name = format!("{title}.md");
                let created = datalith_vault::file_ops::create(&folder.join(&name), &name, "")
                    .map_err(|error| error.to_string())?;
                // Its title too, as the Android app wrote it: a Base that filters on titles shows it.
                if property.as_ref().is_none_or(|(key, _)| key != "title") {
                    let title = serde_json::Value::String(title.clone());
                    datalith_vault::file_ops::update_frontmatter(&created, "title", Some(&title))
                        .map_err(|error| error.to_string())?;
                }
                if let Some((key, value)) = property {
                    datalith_vault::file_ops::update_frontmatter(&created, key, Some(value))
                        .map_err(|error| error.to_string())?;
                }
                self.catalog.refresh_paths(vec![created.clone()]);
                Ok(Some(self.relative(&created)))
            }
        }
    }

    /// The text of the note at `key`, as the file holds it now.
    ///
    /// # Errors
    /// The file cannot be read, or is not text.
    pub fn read_text(&self, key: &str) -> Result<String, String> {
        let path = self
            .resolve(key)
            .map_err(|_| format!("{key} is not in the vault"))?;
        let bytes = source::read(&path).map_err(|error| error.to_string())?;
        self.note_identity(&path);
        String::from_utf8(bytes.into_owned()).map_err(|_| "the file is not UTF-8 text".to_owned())
    }

    /// A file's bytes (the data plane: images, covers, shares).
    ///
    /// # Errors
    /// The path is not in the vault, or the file cannot be read.
    pub fn read_bytes(&self, key: &str) -> Result<Vec<u8>, String> {
        let path = self
            .resolve(key)
            .map_err(|_| format!("{key} is not in the vault"))?;
        if !source::is_file(&path) {
            return Err(format!("{key} is not a file"));
        }
        source::read(&path)
            .map(std::borrow::Cow::into_owned)
            .map_err(|error| error.to_string())
    }

    /// The notes to suggest for the wiki link `query` typed in the note `from` (never itself),
    /// best first, at most `wikilink::MAX_SUGGESTIONS`: the desktop's query and targets.
    #[must_use]
    pub fn suggest(&self, query: &str, from: &str) -> Vec<crate::editor::Suggestion> {
        use datalith_core::markdown::edit::{byte_to_utf16, wikilink};
        let _ = self.catalog.await_initial_sync();
        let excluded = self.resolve(from).ok();
        let (_, name) = wikilink::query_parts(query);
        self.catalog
            .suggest_wiki_links(query, excluded.as_deref(), wikilink::MAX_SUGGESTIONS)
            .into_iter()
            .map(|found| {
                let highlight = wikilink::highlight_in(&found.label, name).and_then(|range| {
                    Some(crate::editor::TextRange {
                        start: byte_to_utf16(&found.label, range.start)?,
                        end: byte_to_utf16(&found.label, range.end)?,
                    })
                });
                crate::editor::Suggestion {
                    target: self.catalog.wiki_link_target(&found.path, &found.label),
                    key: found.path,
                    label: found.label,
                    detail: found.detail,
                    highlight,
                }
            })
            .collect()
    }

    /// The desktop's ranked hits for `query` (already trimmed and long enough), with each score's
    /// label and tier (`datalith_vault::search::presentation`) and the excerpt's highlights in
    /// UTF-16.
    #[must_use]
    pub fn search(&self, query: &str) -> Vec<crate::search::Found> {
        use datalith_core::markdown::edit::byte_to_utf16;
        use datalith_vault::search::presentation;
        let hits = self.catalog.search(query);
        let best = presentation::best_score(hits.iter().map(|hit| hit.score));
        hits.into_iter()
            .map(|hit| crate::search::Found {
                path: relative(&self.root, &hit.path),
                name: vault_path::display_name(&hit.path).to_owned(),
                score: presentation::score_label(hit.score),
                tier: presentation::score_tier(hit.score, best).into(),
                highlights: hit
                    .highlights
                    .iter()
                    .filter_map(|range| {
                        Some(crate::editor::TextRange {
                            start: byte_to_utf16(&hit.snippet, range.start)?,
                            end: byte_to_utf16(&hit.snippet, range.end)?,
                        })
                    })
                    .collect(),
                excerpt: hit.snippet,
            })
            .collect()
    }

    /// Where `url`, followed in the note at `from`, leads (`datalith_vault::links`, the desktop's
    /// rule). `None` for a link to a fragment of the same note.
    #[must_use]
    pub fn follow(&self, from: &str, url: &str) -> Option<LinkOutcome> {
        let source = self.resolve(from).ok()?;
        let _ = self.catalog.await_initial_sync();
        let target = links::resolve(url, &source, Some(&self.root), Some(&self.catalog), opens)?;
        Some(match target {
            LinkTarget::File(path) => LinkOutcome::File(self.relative(&path)),
            LinkTarget::External => LinkOutcome::External,
            LinkTarget::NotFound => LinkOutcome::NotFound,
        })
    }

    fn render(&self, path: &Path, text: String) -> NoteContent {
        let _ = self.catalog.await_initial_sync();
        let (root, catalog) = (Some(self.root.as_path()), Some(&self.catalog));
        let mut resolve = |url: &str, target| {
            let found = match target {
                Target::Link => links::resolve(url, path, root, catalog, opens),
                // A Markdown image: beside the note first, then vault-wide.
                Target::Image => links::resolve_image(url, path, root, catalog, opens),
            };
            match found {
                Some(LinkTarget::File(file)) => Some(self.relative(&file)),
                _ => None,
            }
        };
        let rendered = crate::reader::render(&text, &mut resolve);
        NoteContent {
            source: text,
            rendered,
            draft: None,
            draft_conflict: None,
        }
    }

    fn apply(&self, op: &FileOp, undo: &UndoStore) -> Result<FileDone, FileError> {
        if !self.writable {
            return Err(FileError::Failed {
                reason: "This vault is read-only".to_owned(),
            });
        }
        match op {
            FileOp::Create { folder, name, kind } => {
                let folder = self.folder(folder)?;
                if !valid_name(name) {
                    return Err(FileError::Invalid);
                }
                let target = folder.join(name);
                if source::exists(&target) {
                    return Err(FileError::NameTaken);
                }
                // Both create exclusively: a name taken since the check fails, never replaced.
                if *kind == NewKind::Folder {
                    source::create_dir(&target).map_err(io_error)?;
                } else {
                    let content = if *kind == NewKind::Base {
                        file_ops::NEW_BASE_CONTENT
                    } else {
                        ""
                    };
                    source::save_version(&target, None, content.as_bytes()).map_err(io_error)?;
                }
                self.catalog.refresh_paths(vec![target.clone()]);
                Ok(FileDone::Created {
                    path: self.relative(&target),
                })
            }
            FileOp::Rename { path, to } => {
                let old = self.item(path)?;
                let new = self.destination(to)?;
                if to.is_empty() || new.starts_with(&old) {
                    return Err(FileError::Invalid);
                }
                // A case-only rename of the item finds its own name taken on a case-insensitive
                // volume: the boundary below tells it from another item.
                if source::exists(&new) && !case_only(&old, &new) {
                    return Err(FileError::NameTaken);
                }
                // Links are rewritten from the index: wait for the first sync.
                self.catalog.await_initial_sync().map_err(failed)?;
                if self.catalog.state() != CatalogState::Ready {
                    return Err(FileError::Failed {
                        reason: "The index is unavailable".to_owned(),
                    });
                }
                // `source::rename` never replaces an item: a name taken since the check (a sync
                // client, another app) comes back as `NameTaken`.
                let result = file_ops::rename(&self.catalog, &old, &new).map_err(anyhow_error)?;
                // A note's unsaved text follows it, under the folder renamed too.
                if let (Ok(from), Ok(into)) = (self.resolve(path), self.resolve(to)) {
                    let _ = draft::rename_in(&self.drafts, &from, &into);
                    self.identities_moved(&from, &into);
                }
                self.catalog.refresh_paths(vec![old, new]);
                Ok(FileDone::Renamed {
                    links: u64::try_from(result.updated_links).unwrap_or(u64::MAX),
                    complete: result.updated_sources == result.total_sources,
                })
            }
            FileOp::Duplicate { path } => {
                let target = self.item(path)?;
                let copy = file_ops::duplicate(&self.root, &target).map_err(anyhow_error)?;
                self.catalog.refresh_paths(vec![copy.clone()]);
                Ok(FileDone::Duplicated {
                    path: self.relative(&copy),
                })
            }
            FileOp::Delete { path, token } => {
                let target = self.item(path)?;
                let deleted = file_ops::delete(&self.root, &target).map_err(failed)?;
                self.catalog.refresh_paths(vec![target]);
                undo.lock().unwrap_or_else(PoisonError::into_inner).insert(
                    *token,
                    Undo {
                        root: self.root.clone(),
                        deleted,
                    },
                );
                Ok(FileDone::Deleted)
            }
            FileOp::Restore { token, .. } => {
                let undo = undo
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .remove(token)
                    .ok_or(FileError::Invalid)?;
                if undo.root != self.root {
                    return Err(FileError::Invalid);
                }
                // The folder it goes back to may have become a link since the delete.
                let original = &undo.deleted.original;
                if !original.starts_with(&self.root) {
                    return Err(FileError::Invalid);
                }
                self.contained(original.parent().ok_or(FileError::Invalid)?)?;
                // Never over an item that took its place: `restore` moves without replacing.
                file_ops::restore(&undo.deleted).map_err(anyhow_error)?;
                self.catalog.refresh_paths(vec![undo.deleted.original]);
                Ok(FileDone::Restored)
            }
        }
    }
}

/// Whether the app opens the file at `path`: it exists and its kind is one the app shows.
fn opens(path: &Path) -> bool {
    source::is_file(path) && kind_of(path) != FileRowKind::Other
}

/// Where a followed link leads, vault-relative.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum LinkOutcome {
    File(String),
    External,
    NotFound,
}

/// A note's text and its rendering.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NoteContent {
    pub source: String,
    pub rendered: crate::reader::Rendered,
    /// Text the editor staged for this note and never wrote (`datalith_vault::draft`): the app was
    /// killed, or the save failed. It differs from `source`.
    pub draft: Option<String>,
    /// The file changed outside the app since `draft` was typed over it (a sync while the app was
    /// closed). The draft still wins, as in editing; this says where the other version went.
    pub draft_conflict: Option<DraftConflict>,
}

/// Where the version a restored draft replaces went.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DraftConflict {
    /// Kept beside the note, at this vault-relative path.
    Kept(String),
    /// It could not be kept: the draft is written over it.
    Overwritten,
}

/// Whether `to` only changes the case of `from`'s name, in the same folder.
fn case_only(from: &Path, to: &Path) -> bool {
    let name = |path: &Path| {
        path.file_name()
            .map(|name| name.to_string_lossy().to_lowercase())
    };
    from != to && from.parent() == to.parent() && name(from) == name(to)
}

fn failed(error: impl std::fmt::Display) -> FileError {
    FileError::Failed {
        reason: format!("{error:#}"),
    }
}

/// A write's IO error: an existing destination is the name sheet's "name taken".
fn io_error(error: std::io::Error) -> FileError {
    if error.kind() == std::io::ErrorKind::AlreadyExists {
        FileError::NameTaken
    } else {
        failed(error)
    }
}

/// [`io_error`] for an error with context.
fn anyhow_error(error: anyhow::Error) -> FileError {
    let exists = error.chain().any(|cause| {
        cause
            .downcast_ref::<std::io::Error>()
            .is_some_and(|io| io.kind() == std::io::ErrorKind::AlreadyExists)
    });
    if exists {
        FileError::NameTaken
    } else {
        failed(error)
    }
}

/// A deleted item, restorable while its toast lives (§2.6).
pub struct Undo {
    root: PathBuf,
    deleted: file_ops::Deleted,
}

/// The undo tokens of the toasts alive, by token.
pub type UndoStore = Mutex<BTreeMap<u64, Undo>>;

/// The vault-relative path of `path`, `/`-separated.
#[must_use]
pub fn relative(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .components()
        .map(|part| part.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/")
}

/// The kind of a file, by the desktop's registered file types (§11, decision 14: other files
/// are listed and not opened).
#[must_use]
pub fn kind_of(path: &Path) -> FileRowKind {
    match registered_file_types().kind(path) {
        Some(FileKind::Markdown) => FileRowKind::Note,
        Some(FileKind::TodoTxt) => FileRowKind::Todo,
        Some(FileKind::Base) => FileRowKind::Base,
        Some(FileKind::Image) => FileRowKind::Image,
        None => FileRowKind::Other,
    }
}

/// A name an item may take: not empty, no separator, no leading dot, no control character
/// (`file_actions::validate_name` of the old iOS crate).
#[must_use]
pub fn valid_name(name: &str) -> bool {
    !(name.trim().is_empty()
        || name.starts_with('.')
        || name.contains(['/', '\\', ':'])
        || name.chars().any(char::is_control))
}

/// Opens a vault on io-serial, its drafts in [`drafts_dir`] of `data_dir`.
///
/// A folder's files not
/// local yet are downloaded first (`loading::await_local`), `downloading` hearing `done` of
/// `total`. `settle` runs with the resolved root before the catalog opens: it waits for catalogs
/// of the same storage still syncing.
///
/// # Errors
/// The grant cannot be resolved, or the folder or its catalog cannot be opened.
pub fn open(
    id: u64,
    target: &VaultRef,
    platform: Option<&Arc<dyn Platform>>,
    cache_dir: &Path,
    data_dir: &Path,
    settle: &dyn Fn(&Path),
    downloading: &mut dyn FnMut(u32, u32),
) -> Result<VaultSession, String> {
    let started = std::time::Instant::now();
    // `grant` is released when this returns an error, or with the session.
    let mut grant = None;
    let (root, mount, provider_writable) = match target {
        VaultRef::Documentation => (DOCUMENTATION.root(), None, None),
        VaultRef::Folder { grant: token } => {
            let platform = platform.ok_or("no platform to resolve the grant")?;
            let access = platform
                .resolve_vault(token.clone())
                .map_err(|error| error.to_string())?;
            grant = Some(Grant {
                grant: token.clone(),
                host: Arc::clone(platform),
            });
            match access {
                VaultAccess::Folder { path } => {
                    let root = Path::new(&path)
                        .canonicalize()
                        .map_err(|error| format!("{path}: {error}"))?;
                    platform.log(format!(
                        "open: grant resolved in {} ms",
                        started.elapsed().as_millis()
                    ));
                    if source::is_dir(&root) {
                        crate::loading::await_local(
                            platform.as_ref(),
                            &root,
                            &registered_file_types(),
                            crate::loading::DOWNLOAD_POLL,
                            downloading,
                        );
                    }
                    (root, None, None)
                }
                VaultAccess::Provider { provider, writable } => {
                    let key = datalith_vault::draft::storage_key(token.as_bytes());
                    let backend = Provider {
                        shell: provider,
                        writable,
                    };
                    let mount =
                        Mount::new(&key, Arc::new(backend)).map_err(|error| error.to_string())?;
                    (mount.root().to_owned(), Some(mount), Some(writable))
                }
            }
        }
        #[cfg(feature = "parity-walk")]
        VaultRef::WalkCopy => (walk_copy(cache_dir, id)?, None, None),
    };
    #[cfg(not(feature = "parity-walk"))]
    let _ = cache_dir;
    if !source::is_dir(&root) {
        return Err(format!("{} is not a folder", root.display()));
    }
    settle(&root);
    let catalog =
        VaultCatalog::open(&root, registered_file_types()).map_err(|error| format!("{error:#}"))?;
    if let Some(platform) = platform {
        platform.log(format!(
            "open: catalog opened, {} ms after the open started",
            started.elapsed().as_millis()
        ));
    }
    let local = !source::is_read_only(&root) && !source::is_provider(&root);
    // A provider says what its grant allows; a folder, what its permissions do.
    let writable = provider_writable.unwrap_or_else(|| {
        local
            && root
                .metadata()
                .is_ok_and(|meta| !meta.permissions().readonly())
    });
    Ok(VaultSession {
        id,
        target: target.clone(),
        root,
        catalog,
        writable,
        local,
        drafts: drafts_dir(data_dir),
        identities: Mutex::default(),
        _mount: mount,
        _grant: grant,
    })
}

/// Writes a fresh copy of the documentation under `cache_dir`, for the parity walk: one folder
/// per session, so a catalog still winding down never shares a folder with the next. Older copies
/// are removed when they can be.
#[cfg(feature = "parity-walk")]
fn walk_copy(cache_dir: &Path, session: u64) -> Result<PathBuf, String> {
    let walk = cache_dir.join("parity-walk");
    if let Ok(entries) = std::fs::read_dir(&walk) {
        for entry in entries.flatten() {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
    let root = walk
        .join(session.to_string())
        .join("Datalith Documentation");
    let describe = |error: std::io::Error| format!("{}: {error}", root.display());
    for (name, bytes) in DOCS_FILES {
        let path = root.join(name);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(describe)?;
        }
        std::fs::write(&path, bytes).map_err(describe)?;
    }
    root.canonicalize().map_err(describe)
}

/// The shell's document provider as `datalith-vault` reads it (Android SAF). A read-only grant's
/// write methods are never called: they fail here, before the shell.
struct Provider {
    shell: Arc<dyn DocumentProvider>,
    writable: bool,
}

fn name(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// The shell's error as `std::io` reads it: an existing destination keeps its kind.
fn provider_error(error: PlatformError) -> std::io::Error {
    match error {
        PlatformError::Exists => std::io::Error::from(std::io::ErrorKind::AlreadyExists),
        PlatformError::Failed { .. } => std::io::Error::other(error),
    }
}

impl Provider {
    fn writes(&self) -> std::io::Result<()> {
        if self.writable {
            Ok(())
        } else {
            Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "This vault is read-only",
            ))
        }
    }
}

impl Backend for Provider {
    fn list(&self, directory: &Path) -> std::io::Result<Vec<String>> {
        self.shell.list(name(directory)).map_err(provider_error)
    }
    fn is_directory(&self, path: &Path) -> std::io::Result<bool> {
        self.shell.is_directory(name(path)).map_err(provider_error)
    }
    fn read(&self, path: &Path) -> std::io::Result<Vec<u8>> {
        self.shell.read(name(path)).map_err(provider_error)
    }
    fn attributes(&self, path: &Path) -> std::io::Result<Attributes> {
        self.shell
            .attributes(name(path))
            .map(|attributes| Attributes {
                size: attributes.size,
                modified_ns: attributes.modified_ns,
                created_ns: 0,
            })
            .map_err(provider_error)
    }
    fn save(&self, path: &Path, expected: Option<&[u8]>, content: &[u8]) -> std::io::Result<()> {
        self.writes()?;
        self.shell
            .save(name(path), expected.map(<[u8]>::to_vec), content.to_vec())
            .map_err(provider_error)
    }
    fn mkdir(&self, path: &Path) -> std::io::Result<()> {
        self.writes()?;
        self.shell.mkdir(name(path)).map_err(provider_error)
    }
    fn rename(&self, from: &Path, to: &Path) -> std::io::Result<()> {
        self.writes()?;
        self.shell
            .rename(name(from), name(to))
            .map_err(provider_error)
    }
    fn identity(&self, path: &Path) -> std::io::Result<Option<String>> {
        self.shell
            .attributes(name(path))
            .map(|attributes| Some(attributes.document_id).filter(|id| !id.is_empty()))
            .map_err(provider_error)
    }
}

/// The slot holding the open session, shared by the lanes and the `App` (its data plane).
pub type SessionSlot = Arc<Mutex<Option<Arc<VaultSession>>>>;

/// What a write did, and the tree read after it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Applied {
    pub result: Result<FileDone, FileError>,
    /// Read only after a write that was done, and reported apart: a write that is done stays
    /// done (its Undo toast, the file it opens) when the tree then cannot be read.
    pub tree: Option<Result<Vec<TreeEntry>, String>>,
}

/// Runs a write against the open session `session`, then reads its tree.
#[must_use]
pub fn apply(slot: &SessionSlot, session: u64, op: &FileOp, undo: &UndoStore) -> Applied {
    let Some(current) = current(slot, session) else {
        return Applied {
            result: Err(FileError::Invalid),
            tree: None,
        };
    };
    let result = current.apply(op, undo);
    let tree = result.is_ok().then(|| current.entries());
    Applied { result, tree }
}

/// The open session, when it is `session`.
#[must_use]
pub fn current(slot: &SessionSlot, session: u64) -> Option<Arc<VaultSession>> {
    slot.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()
        .filter(|current| current.id == session)
        .map(Arc::clone)
}

/// A vault the share-in flow writes to, outside any session: its root and the provider mount
/// that backs it, kept alive for as long as the root is used.
///
/// # Errors
/// The folder is not reachable, or the provider cannot be mounted.
pub fn mount_access(access: VaultAccess) -> Result<(PathBuf, Option<Mount>), String> {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    match access {
        VaultAccess::Folder { path } => {
            let root = Path::new(&path)
                .canonicalize()
                .map_err(|error| format!("{path}: {error}"))?;
            Ok((root, None))
        }
        VaultAccess::Provider { provider, writable } => {
            let key = format!(
                "clip-{}",
                NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            );
            let backend = Provider {
                shell: provider,
                writable,
            };
            let mount = Mount::new(&key, Arc::new(backend)).map_err(|error| error.to_string())?;
            Ok((mount.root().to_owned(), Some(mount)))
        }
    }
}
