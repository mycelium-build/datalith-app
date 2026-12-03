//! Document access for filesystem vaults and read-only resources embedded in the binary.
//!
//! Embedded paths are logical keys in a reserved namespace, never extraction destinations.
//! Callers keep path-shaped document identities while all content access is routed here.

use std::borrow::Cow;
use std::collections::BTreeSet;
use std::io;
use std::path::{Component, Path, PathBuf};

pub mod provider;
pub use provider::is_provider;

const EMBEDDED_NAMESPACE: &str = "datalith-embedded:";

/// An immutable resource collection. Register additional bundles alongside documentation.
#[derive(Clone, Copy)]
pub struct EmbeddedVault {
    id: &'static str,
    name: &'static str,
    files: &'static [(&'static str, &'static [u8])],
}

impl EmbeddedVault {
    /// Declares a vault from files embedded in the binary.
    ///
    /// `id` names its cache directory, `name` is shown to people and each file is a path
    /// relative to the vault root, with `/` separators, and its content.
    #[must_use]
    pub const fn new(
        id: &'static str,
        name: &'static str,
        files: &'static [(&'static str, &'static [u8])],
    ) -> Self {
        Self { id, name, files }
    }

    #[must_use]
    pub const fn id(self) -> &'static str {
        self.id
    }
    #[must_use]
    pub const fn name(self) -> &'static str {
        self.name
    }
    #[must_use]
    pub fn root(self) -> PathBuf {
        Path::new(EMBEDDED_NAMESPACE).join(self.id)
    }
    #[must_use]
    pub fn paths(self) -> Vec<PathBuf> {
        let root = self.root();
        self.files.iter().map(|(name, _)| root.join(name)).collect()
    }
    fn bytes(self, relative: &Path) -> Option<&'static [u8]> {
        let relative = normalized_relative(relative)?;
        self.files
            .iter()
            .find_map(|(name, bytes)| (Path::new(name) == relative).then_some(*bytes))
    }
}

/// The backing source of a vault; source capability does not depend on its display name.
#[derive(Clone)]
pub enum VaultSource {
    Directory(PathBuf),
    Embedded(EmbeddedVault),
    Provider(PathBuf),
}

impl VaultSource {
    ///
    /// # Errors
    /// Returns an error if the root is unavailable or the embedded vault is unknown.
    pub fn for_root(root: &Path) -> io::Result<Self> {
        if is_read_only(root) {
            let vault = embedded_vault(root)
                .filter(|vault| vault.root() == root)
                .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "Unknown embedded vault"))?;
            Ok(Self::Embedded(vault))
        } else if is_provider(root) && is_dir(root) {
            Ok(Self::Provider(root.to_owned()))
        } else if root.is_dir() {
            Ok(Self::Directory(root.to_path_buf()))
        } else {
            Err(io::Error::new(
                io::ErrorKind::NotFound,
                "Vault folder is unavailable",
            ))
        }
    }

    /// The vault's root path; derived on the fly for embedded vaults.
    #[must_use]
    pub fn root(&self) -> Cow<'_, Path> {
        match self {
            Self::Directory(root) | Self::Provider(root) => Cow::Borrowed(root),
            Self::Embedded(vault) => Cow::Owned(vault.root()),
        }
    }

    /// Lists the files in this vault.
    ///
    /// # Errors
    /// Returns an error if the root directory cannot be enumerated.
    pub fn paths(&self) -> io::Result<Vec<PathBuf>> {
        match self {
            Self::Embedded(vault) => Ok(vault.paths()),
            Self::Provider(root) => {
                let mut files = Vec::new();
                let mut pending = vec![root.clone()];
                while let Some(directory) = pending.pop() {
                    for child in read_dir(&directory)? {
                        if child
                            .file_name()
                            .is_some_and(|n| n == crate::DATALITH_DIR_NAME)
                        {
                            continue;
                        }
                        if is_dir(&child) {
                            pending.push(child);
                        } else {
                            files.push(child);
                        }
                    }
                }
                Ok(files)
            }
            Self::Directory(root) => {
                let mut files = Vec::new();
                let mut pending = vec![root.clone()];
                while let Some(directory) = pending.pop() {
                    let entries = match std::fs::read_dir(&directory) {
                        Ok(entries) => entries,
                        Err(error) if directory == *root => return Err(error),
                        // Preserve discovery of accessible files in a personal vault.
                        Err(_) => continue,
                    };
                    for entry in entries.flatten() {
                        if entry.file_name() == crate::DATALITH_DIR_NAME {
                            continue;
                        }
                        let path = entry.path();
                        if path.is_dir() {
                            pending.push(path);
                        } else if path.is_file() {
                            files.push(path);
                        }
                    }
                }
                Ok(files)
            }
        }
    }
}

#[must_use]
pub fn embedded_vault(path: &Path) -> Option<EmbeddedVault> {
    crate::environment::embedded_vaults()
        .iter()
        .copied()
        .find(|vault| path.starts_with(vault.root()))
}

/// Also protects unknown resources in the reserved namespace from filesystem writes.
#[must_use]
pub fn is_read_only(path: &Path) -> bool {
    path.starts_with(EMBEDDED_NAMESPACE)
}

///
/// # Errors
/// Returns a permission error for a path in the embedded vault namespace.
pub fn ensure_writable(path: &Path) -> io::Result<()> {
    if is_read_only(path) {
        Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "This vault is read-only",
        ))
    } else {
        Ok(())
    }
}

fn normalized_relative(path: &Path) -> Option<PathBuf> {
    let mut result = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Normal(name) => result.push(name),
            Component::CurDir => {}
            Component::ParentDir => {
                if !result.pop() {
                    return None;
                }
            }
            Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    Some(result)
}

#[must_use]
pub fn embedded_bytes(path: &Path) -> Option<&'static [u8]> {
    let vault = embedded_vault(path)?;
    vault.bytes(path.strip_prefix(vault.root()).ok()?)
}

///
/// # Errors
/// Returns an I/O error if the file is missing or inaccessible.
pub fn read(path: &Path) -> io::Result<Cow<'static, [u8]>> {
    if is_provider(path) {
        let (p, r) = provider::resolve(path)?;
        return p.read(r).map(Cow::Owned);
    }
    if is_read_only(path) {
        embedded_bytes(path)
            .map(Cow::Borrowed)
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "Embedded document not found"))
    } else {
        std::fs::read(path).map(Cow::Owned)
    }
}

///
/// # Errors
/// Returns an error if the file cannot be read or decoded as UTF-8.
pub fn read_to_string(path: &Path) -> io::Result<String> {
    String::from_utf8(read(path)?.into_owned())
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

#[must_use]
pub fn is_file(path: &Path) -> bool {
    if is_provider(path) {
        return provider::resolve(path)
            .and_then(|(p, r)| p.is_directory(r))
            .is_ok_and(|d| !d);
    }
    if is_read_only(path) {
        embedded_bytes(path).is_some()
    } else {
        path.is_file()
    }
}

#[must_use]
pub fn is_dir(path: &Path) -> bool {
    if is_provider(path) {
        return provider::resolve(path)
            .and_then(|(p, r)| p.is_directory(r))
            .unwrap_or(false);
    }
    if is_read_only(path) {
        embedded_vault(path).is_some_and(|vault| {
            path.strip_prefix(vault.root())
                .ok()
                .and_then(normalized_relative)
                .is_some_and(|relative| {
                    relative.as_os_str().is_empty()
                        || vault.files.iter().any(|(name, _)| {
                            Path::new(name).starts_with(&relative) && Path::new(name) != relative
                        })
                })
        })
    } else {
        path.is_dir()
    }
}

#[must_use]
pub fn exists(path: &Path) -> bool {
    is_file(path) || is_dir(path)
}

/// Lists immediate child identities, equally for disk directories and embedded resource folders.
///
/// # Errors
/// Returns an I/O error if the directory cannot be read.
pub fn read_dir(path: &Path) -> io::Result<Vec<PathBuf>> {
    if is_provider(path) {
        let (p, r) = provider::resolve(path)?;
        return p.list(r)?.into_iter().map(|name| {
            if !matches!(Path::new(&name).components().collect::<Vec<_>>().as_slice(),[Component::Normal(n)] if *n==name.as_str()) {return Err(io::Error::other("Invalid provider filename"));}
            Ok(path.join(name))
        }).collect();
    }
    if is_read_only(path) {
        if !is_dir(path) {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "Resource folder not found",
            ));
        }
        let vault = embedded_vault(path)
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "Unknown embedded vault"))?;
        let relative =
            normalized_relative(path.strip_prefix(vault.root()).map_err(io::Error::other)?)
                .ok_or_else(|| {
                    io::Error::new(io::ErrorKind::InvalidInput, "Invalid resource path")
                })?;
        let children = vault
            .files
            .iter()
            .filter_map(|(name, _)| {
                let suffix = Path::new(name).strip_prefix(&relative).ok()?;
                let first = suffix.components().next()?;
                Some(path.join(first.as_os_str()))
            })
            .collect::<BTreeSet<_>>();
        Ok(children.into_iter().collect())
    } else {
        std::fs::read_dir(path)?
            .map(|entry| entry.map(|entry| entry.path()))
            .collect()
    }
}

/// Reads catalog attributes without loading the file body.
///
/// # Errors
/// Returns the provider or filesystem error when the file cannot be queried.
pub fn attributes(path: &Path) -> io::Result<provider::Attributes> {
    if is_provider(path) {
        let (p, r) = provider::resolve(path)?;
        p.attributes(r)
    } else if is_read_only(path) {
        Ok(provider::Attributes {
            size: i64::try_from(read(path)?.len()).unwrap_or(i64::MAX),
            ..Default::default()
        })
    } else {
        Ok((&std::fs::metadata(path)?).into())
    }
}
/// What identifies the document at `path` across renames, when the storage tells.
///
/// The device, inode and creation date of a local file (a rename keeps them; the date tells apart
/// a file made on a freed inode), or the id a provider reports for it. `None` when unknown: an
/// embedded file, a provider without stable ids, a platform without inodes.
#[must_use]
pub fn identity(path: &Path) -> Option<String> {
    if is_provider(path) {
        let (p, r) = provider::resolve(path).ok()?;
        return p.identity(r).ok().flatten().filter(|id| !id.is_empty());
    }
    if is_read_only(path) {
        return None;
    }
    local_identity(path)
}

#[cfg(unix)]
fn local_identity(path: &Path) -> Option<String> {
    use std::os::unix::fs::MetadataExt as _;
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() {
        return None;
    }
    let born = meta
        .created()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |since| since.as_nanos());
    Some(format!("file:{}:{}:{born}", meta.dev(), meta.ino()))
}

#[cfg(not(unix))]
fn local_identity(_: &Path) -> Option<String> {
    None
}

/// Saves a new document or replaces the version the editor actually read.
///
/// # Errors
/// Returns an error if the provider rejects the write or the document changed.
pub fn save_version(path: &Path, expected: Option<&[u8]>, content: &[u8]) -> io::Result<()> {
    use std::io::Write as _;
    ensure_writable(path)?;
    if is_provider(path) {
        let (p, r) = provider::resolve(path)?;
        return p.save(r, expected, content);
    }
    if let Some(base) = expected {
        if std::fs::read(path)? != base {
            return Err(io::Error::other("Document changed in another app"));
        }
        std::fs::write(path, content)
    } else {
        std::fs::File::create_new(path)?.write_all(content)
    }
}
/// Creates a directory within a writable vault.
///
/// # Errors
/// Returns the storage error when creation fails.
pub fn create_dir(path: &Path) -> io::Result<()> {
    ensure_writable(path)?;
    if is_provider(path) {
        let (p, r) = provider::resolve(path)?;
        p.mkdir(r)
    } else {
        std::fs::create_dir(path)
    }
}
/// Moves an item within its vault, never over another one.
///
/// Never replaces an item at `to`, even one that appears after a caller checked the name: that
/// fails with [`io::ErrorKind::AlreadyExists`]. A rename that only changes the case of the same
/// item's name, which a case-insensitive volume (APFS and NTFS by default) sees as taken, renames
/// it.
///
/// # Errors
/// Returns an error if `to` exists, the volume cannot move without risking a replacement
/// ([`io::ErrorKind::Unsupported`]) or the provider cannot move the item.
pub fn rename(from: &Path, to: &Path) -> io::Result<()> {
    ensure_writable(from)?;
    ensure_writable(to)?;
    if is_provider(from) || is_provider(to) {
        let (p, f) = provider::resolve(from)?;
        let (q, t) = provider::resolve(to)?;
        if !std::sync::Arc::ptr_eq(&p, &q) {
            return Err(io::Error::other("Cannot move between vaults"));
        }
        // Providers refuse an existing destination themselves.
        p.rename(f, t)
    } else {
        match rename_no_replace(from, to) {
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists && same_item(from, to) => {
                std::fs::rename(from, to)
            }
            other => other,
        }
    }
}

/// Moves `from` to `to` on disk, failing with [`io::ErrorKind::AlreadyExists`] when anything,
/// a dangling link included, holds `to`: atomically where the volume can.
///
/// # Errors
/// Returns the filesystem error, or [`io::ErrorKind::Unsupported`] on a volume that can neither
/// move exclusively nor hard-link a file.
#[cfg(any(target_vendor = "apple", target_os = "linux", target_os = "android"))]
pub(crate) fn rename_no_replace(from: &Path, to: &Path) -> io::Result<()> {
    use rustix::fs::{CWD, RenameFlags, renameat_with};
    // `renameatx_np(RENAME_EXCL)` on Apple, `renameat2(RENAME_NOREPLACE)` on Linux and Android.
    match renameat_with(CWD, from, CWD, to, RenameFlags::NOREPLACE) {
        Ok(()) => Ok(()),
        Err(error) => {
            let error = io::Error::from(error);
            // A volume without the flag (some network and FUSE ones).
            if matches!(
                error.kind(),
                io::ErrorKind::InvalidInput | io::ErrorKind::Unsupported
            ) {
                rename_without_flag(from, to)
            } else {
                Err(error)
            }
        }
    }
}

#[cfg(windows)]
pub(crate) use windows::rename_no_replace;

#[cfg(not(any(
    target_vendor = "apple",
    target_os = "linux",
    target_os = "android",
    windows
)))]
pub(crate) fn rename_no_replace(from: &Path, to: &Path) -> io::Result<()> {
    rename_without_flag(from, to)
}

/// The Unix fallback for a volume without an exclusive move.
///
/// A file is hard-linked at `to`, which fails atomically when `to` exists, then unlinked at
/// `from`; where hard links are unsupported too, the move fails with
/// [`io::ErrorKind::Unsupported`] rather than check the name and replace. A folder first claims
/// `to` with an empty folder, which fails when the name is taken; `rename(2)` then moves the
/// folder over that placeholder, the only item it can replace, and fails if anything was put in
/// it meanwhile.
#[cfg(not(windows))]
fn rename_without_flag(from: &Path, to: &Path) -> io::Result<()> {
    if std::fs::symlink_metadata(from)?.is_dir() {
        std::fs::create_dir(to)?;
        return std::fs::rename(from, to).inspect_err(|_| {
            let _ = std::fs::remove_dir(to);
        });
    }
    match std::fs::hard_link(from, to) {
        Ok(()) => std::fs::remove_file(from),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Err(error),
        Err(error) => Err(io::Error::new(
            io::ErrorKind::Unsupported,
            format!(
                "This volume cannot move {} without risking replacing another item ({error})",
                from.display()
            ),
        )),
    }
}

/// Whether `from` and `to` name one item whose name differs only in case: same folder, same
/// name ignoring case, same file on disk.
fn same_item(from: &Path, to: &Path) -> bool {
    let name = |path: &Path| {
        path.file_name()
            .map(|name| name.to_string_lossy().to_lowercase())
    };
    if from.parent() != to.parent() || name(from) != name(to) || from == to {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        match (
            std::fs::symlink_metadata(from),
            std::fs::symlink_metadata(to),
        ) {
            (Ok(a), Ok(b)) => a.dev() == b.dev() && a.ino() == b.ino(),
            _ => false,
        }
    }
    #[cfg(windows)]
    {
        matches!(
            (windows::file_id(from), windows::file_id(to)),
            (Ok(a), Ok(b)) if a == b
        )
    }
    #[cfg(not(any(unix, windows)))]
    {
        false
    }
}

#[cfg(windows)]
mod windows;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::DOCUMENTATION;

    #[test]
    fn embedded_documents_are_read_without_materialization() {
        let root = DOCUMENTATION.root();
        assert!(!root.exists());
        assert!(is_dir(&root));
        assert!(is_dir(&root.join("formats")));
        let welcome = root.join("Welcome.md");
        assert!(read_to_string(&welcome).unwrap().contains("Datalith"));
        assert!(read_dir(&root).unwrap().contains(&welcome));
        assert!(read_dir(&root).unwrap().contains(&root.join("formats")));
        for path in DOCUMENTATION.paths() {
            assert!(is_file(&path));
            assert!(!read(&path).unwrap().is_empty());
            assert!(ensure_writable(&path).is_err());
        }
        assert!(read(&root.join("../other/Welcome.md")).is_err());
        assert!(ensure_writable(&root.join("missing.md")).is_err());
        assert!(!root.exists());
    }

    fn temporary_dir(label: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "datalith-source-{label}-{:032x}",
            rand::random::<u128>()
        ));
        std::fs::create_dir_all(&root).unwrap();
        root.canonicalize().unwrap()
    }

    #[test]
    fn rename_never_replaces_a_file_or_a_folder() {
        let root = temporary_dir("no-replace");
        std::fs::write(root.join("A.md"), "a").unwrap();
        std::fs::write(root.join("B.md"), "b").unwrap();
        let error = rename(&root.join("A.md"), &root.join("B.md")).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(std::fs::read_to_string(root.join("A.md")).unwrap(), "a");
        assert_eq!(std::fs::read_to_string(root.join("B.md")).unwrap(), "b");

        // An empty folder is replaceable by `rename(2)`: not here.
        std::fs::create_dir(root.join("Full")).unwrap();
        std::fs::write(root.join("Full/Child.md"), "child").unwrap();
        std::fs::create_dir(root.join("Empty")).unwrap();
        let error = rename(&root.join("Full"), &root.join("Empty")).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
        assert!(root.join("Full/Child.md").is_file());
        assert!(root.join("Empty").is_dir());

        rename(&root.join("A.md"), &root.join("C.md")).unwrap();
        assert_eq!(std::fs::read_to_string(root.join("C.md")).unwrap(), "a");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn rename_changes_only_the_case_of_the_same_item() {
        let root = temporary_dir("case");
        std::fs::write(root.join("Note.md"), "note").unwrap();
        rename(&root.join("Note.md"), &root.join("note.md")).unwrap();
        let names: Vec<String> = std::fs::read_dir(&root)
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["note.md"]);
        std::fs::remove_dir_all(root).unwrap();
    }

    /// The path for volumes without an exclusive move: never replaces, a dangling link included.
    #[cfg(unix)]
    #[test]
    fn fallback_move_never_replaces_an_item() {
        let root = temporary_dir("fallback");
        std::fs::write(root.join("A.md"), "a").unwrap();
        std::fs::write(root.join("B.md"), "b").unwrap();
        std::os::unix::fs::symlink(root.join("Missing.md"), root.join("Dangling.md")).unwrap();
        for taken in ["B.md", "Dangling.md"] {
            let error = rename_without_flag(&root.join("A.md"), &root.join(taken)).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
        }
        assert_eq!(std::fs::read_to_string(root.join("B.md")).unwrap(), "b");
        assert!(!root.join("Missing.md").exists());

        std::fs::create_dir(root.join("Full")).unwrap();
        std::fs::write(root.join("Full/Child.md"), "child").unwrap();
        std::fs::create_dir(root.join("Empty")).unwrap();
        let error = rename_without_flag(&root.join("Full"), &root.join("Empty")).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
        assert!(root.join("Empty").is_dir());

        rename_without_flag(&root.join("Full"), &root.join("Moved")).unwrap();
        rename_without_flag(&root.join("A.md"), &root.join("C.md")).unwrap();
        assert_eq!(
            std::fs::read_to_string(root.join("Moved/Child.md")).unwrap(),
            "child"
        );
        assert_eq!(std::fs::read_to_string(root.join("C.md")).unwrap(), "a");
        assert!(!root.join("Full").exists() && !root.join("A.md").exists());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn unknown_embedded_paths_are_read_only_and_absent() {
        let unknown = Path::new(EMBEDDED_NAMESPACE).join("unknown");
        assert!(is_read_only(&unknown));
        assert!(embedded_vault(&unknown).is_none());
        assert!(!exists(&unknown.join("Welcome.md")));
    }
}
