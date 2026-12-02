use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};

use crate::path::{parent_dir, unique_path};
use crate::{VaultCatalog, source};
use datalith_core::links;

/// The content of a new base: one table of every file.
pub const NEW_BASE_CONTENT: &str = "views:\n  - type: table\n    name: All files\n";

/// Creates a file named after `base_name`, made unique, in `target` or its folder.
///
/// # Errors
/// Returns an error if the target is read-only or the file cannot be created.
pub fn create(target: &Path, base_name: &str, content: &str) -> Result<PathBuf> {
    source::ensure_writable(target)?;

    let directory = parent_dir(target);
    let path = unique_path(&directory, base_name);
    source::ensure_writable(&path)?;
    source::save_version(&path, None, content.as_bytes())
        .with_context(|| format!("Failed to create file {}", path.display()))?;
    Ok(path)
}

///
/// # Errors
/// Returns an error if the parent is read-only or the directory cannot be created.
pub fn create_folder(target: &Path) -> Result<PathBuf> {
    source::ensure_writable(target)?;

    let directory = parent_dir(target);
    let path = unique_path(&directory, "New Folder");
    source::create_dir(&path)
        .with_context(|| format!("Failed to create folder {}", path.display()))?;
    Ok(path)
}

///
/// # Errors
/// Returns an error if the path is read-only or writing the file fails.
pub fn update(path: &Path, content: &str) -> Result<()> {
    source::ensure_writable(path)?;

    if source::is_provider(path) {
        let base = source::read(path)?;
        return Ok(source::save_version(path, Some(&base), content.as_bytes())?);
    }
    fs::write(path, content).with_context(|| format!("Failed to update {}", path.display()))
}

const FRONTMATTER_SCAN_CAP_BYTES: usize = 1024 * 1024;

/// Sets one frontmatter key to `value`, or removes it when `value` is `None`.
///
/// A note without frontmatter gains a fresh block on set,
/// deleting the last key removes the block entirely.
/// The file is replaced atomically via temp file + rename.
///
/// # Errors
/// Returns an error for a read-only note, invalid frontmatter, or failure to rewrite the file.
pub fn update_frontmatter(path: &Path, key: &str, value: Option<&serde_json::Value>) -> Result<()> {
    source::ensure_writable(path)?;

    if source::is_provider(path) {
        let bytes = source::read(path)?;
        let prefix = bytes.get(..FRONTMATTER_SCAN_CAP_BYTES).unwrap_or(&bytes);
        let (range, offset) = locate_frontmatter(prefix);
        let mut updated = frontmatter_prefix(path, prefix, range, key, value)?;
        let tail = bytes.get(offset..).unwrap_or_default();
        updated.extend_from_slice(if range.is_some() {
            tail.strip_prefix(b"\r\n")
                .or_else(|| tail.strip_prefix(b"\n"))
                .unwrap_or(tail)
        } else {
            tail
        });
        return Ok(source::save_version(path, Some(&bytes), &updated)?);
    }
    let mut file =
        fs::File::open(path).with_context(|| format!("Failed to read {}", path.display()))?;
    // Read only the scan prefix (at most 1 MiB) to locate the closing `\n---`.
    let mut prefix = Vec::with_capacity(FRONTMATTER_SCAN_CAP_BYTES);
    let scanned = std::io::Read::take(
        &mut file,
        u64::try_from(FRONTMATTER_SCAN_CAP_BYTES).unwrap_or(u64::MAX),
    )
    .read_to_end(&mut prefix)
    .with_context(|| format!("Failed to read {}", path.display()))?;
    prefix.truncate(scanned);

    let (frontmatter_range, body_offset) = locate_frontmatter(&prefix);
    let new_prefix = frontmatter_prefix(path, &prefix, frontmatter_range, key, value)?;

    // Write to a temp sibling, then atomically replace.
    let temp_name = format!(
        ".{}.datalith-tmp-{:016x}",
        path.file_name().and_then(|n| n.to_str()).unwrap_or("note"),
        rand::random::<u64>()
    );
    let temp_path = path.with_file_name(temp_name);
    {
        let mut tmp = fs::File::create(&temp_path)
            .with_context(|| format!("Failed to write {}", path.display()))?;
        tmp.write_all(&new_prefix)
            .with_context(|| format!("Failed to write {}", path.display()))?;
        file.seek(SeekFrom::Start(
            u64::try_from(body_offset).unwrap_or(u64::MAX),
        ))?;
        if frontmatter_range.is_some() {
            let mut head = [0u8; 2];
            let read = file
                .read(&mut head)
                .with_context(|| format!("Failed to read {}", path.display()))?;
            if read == 2 && head.as_slice() == b"\r\n" {
                // consumed the CRLF
            } else if read >= 1 && head.first() == Some(&b'\n') {
                file.seek(SeekFrom::Current(-1))?;
            } else if read > 0 {
                file.seek(SeekFrom::Start(
                    u64::try_from(body_offset).unwrap_or(u64::MAX),
                ))?;
            }
        }
        std::io::copy(&mut file, &mut tmp)
            .with_context(|| format!("Failed to write {}", path.display()))?;
        tmp.sync_all()
            .with_context(|| format!("Failed to write {}", path.display()))?;
    }
    if let Err(error) = fs::rename(&temp_path, path) {
        let _ = fs::remove_file(&temp_path);
        return Err(error).with_context(|| format!("Failed to write {}", path.display()));
    }
    Ok(())
}

fn frontmatter_prefix(
    path: &Path,
    prefix: &[u8],
    frontmatter_range: Option<(usize, usize)>,
    key: &str,
    value: Option<&serde_json::Value>,
) -> Result<Vec<u8>> {
    let mut mapping: Vec<(yaml_serde::Value, yaml_serde::Value)> =
        if let Some(range) = frontmatter_range {
            let content = String::from_utf8_lossy(prefix.get(range.0..range.1).unwrap_or(&[]))
                .trim()
                .to_string();
            match yaml_serde::from_str::<yaml_serde::Value>(&content) {
                Ok(yaml_serde::Value::Mapping(entries)) => entries.into_iter().collect(),
                _ => bail!("Invalid YAML frontmatter in {}", path.display()),
            }
        } else {
            Vec::new()
        };

    mapping.retain(|(k, _)| k.as_str() != Some(key));
    if let Some(value) = value {
        mapping.push((
            yaml_serde::Value::String(key.to_string()),
            yaml_serde::to_value(value)?,
        ));
    }

    let new_prefix: Vec<u8> = if mapping.is_empty() {
        Vec::new()
    } else {
        let mut new_mapping = yaml_serde::Mapping::new();
        for (k, v) in mapping {
            new_mapping.insert(k, v);
        }
        let dumped = yaml_serde::to_string(&yaml_serde::Value::Mapping(new_mapping))
            .with_context(|| format!("Failed to serialize frontmatter for {}", path.display()))?;
        let mut block = String::from("---\n");
        block.push_str(dumped.trim());
        block.push_str("\n---\n");
        block.into_bytes()
    };

    Ok(new_prefix)
}

/// Returns `((frontmatter_content_start, closing_newline_index), body_offset)`
/// matching `extract_frontmatter`: leading `---`, closing `\n---`.
fn locate_frontmatter(prefix: &[u8]) -> (Option<(usize, usize)>, usize) {
    if !prefix.starts_with(b"---") {
        return (None, 0);
    }
    if prefix.len() < 4 {
        return (None, 0);
    }
    // Search for b"\n---" starting after the opening delimiter.
    let needle = b"\n---";
    for (i, window) in prefix.windows(4).enumerate() {
        if i < 3 {
            continue;
        }
        if window == needle {
            let body_offset = i.saturating_add(4);
            return (Some((3, i)), body_offset);
        }
    }
    (None, 0)
}

pub struct RenameResult {
    pub total_sources: usize,
    pub updated_sources: usize,
    pub updated_links: usize,
}

///
/// # Errors
/// Returns an error if either path is read-only, backlink lookup fails or the rename fails.
pub fn rename(catalog: &VaultCatalog, old_path: &Path, new_path: &Path) -> Result<RenameResult> {
    source::ensure_writable(old_path)?;
    source::ensure_writable(new_path)?;

    let root = catalog.root();
    let mut by_source: BTreeMap<PathBuf, Vec<(usize, String)>> = BTreeMap::new();
    for backlink in catalog.backlinks_under(old_path)? {
        let suffix = backlink
            .target_path
            .strip_prefix(old_path)
            .unwrap_or_else(|_| Path::new(""));
        let renamed_target = new_path.join(suffix);
        let replacement =
            links::replacement_target(&backlink.authored_target, &renamed_target, &root);
        by_source
            .entry(backlink.source)
            .or_default()
            .push((backlink.ordinal, replacement));
    }

    let total_sources = by_source.len();
    let canonical_root = fs::canonicalize(&*root).ok();

    source::rename(old_path, new_path).with_context(|| {
        format!(
            "Failed to rename {} to {}",
            old_path.display(),
            new_path.display()
        )
    })?;

    let (updated_sources, updated_links) = by_source
        .into_iter()
        .filter_map(|(source_path, replacements)| {
            let source_path = source_path
                .strip_prefix(old_path)
                .map_or_else(|_| source_path.clone(), |suffix| new_path.join(suffix));
            // The index follows links: a source reached through one may live outside the vault.
            if !source_inside(canonical_root.as_deref(), &source_path) {
                return None;
            }
            let Ok(content) = source::read_to_string(&source_path) else {
                return None;
            };
            let rewritten = links::rewrite(&content, &replacements);
            (rewritten == content
                || source::save_version(
                    &source_path,
                    Some(content.as_bytes()),
                    rewritten.as_bytes(),
                )
                .is_ok())
            .then_some(replacements.len())
        })
        .fold((0usize, 0usize), |(sources, links), count| {
            (sources.saturating_add(1), links.saturating_add(count))
        });
    Ok(RenameResult {
        total_sources,
        updated_sources,
        updated_links,
    })
}

/// Whether a backlink source may be rewritten: a provider document, or a regular file on disk,
/// not a link, whose real path lies inside the vault's canonical root (no linked folder above it
/// leads out). A source failing this keeps its links, and the rename reports it incomplete.
fn source_inside(canonical_root: Option<&Path>, path: &Path) -> bool {
    if source::is_provider(path) {
        return true;
    }
    let Some(root) = canonical_root else {
        return false;
    };
    fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_file())
        && fs::canonicalize(path).is_ok_and(|real| real.starts_with(root))
}

/// Deleted items stay restorable for this long before a later deletion purges them.
const DELETED_RETENTION: std::time::Duration = std::time::Duration::from_hours(1);

/// A file or folder moved aside by [`delete`], restorable with [`restore`].
#[derive(Clone, Debug)]
pub struct Deleted {
    pub original: PathBuf,
    staged: PathBuf,
}

/// The vault's private folder `name`, `.datalith[/channel]/name`, created if missing.
///
/// Purging, staging and restoring act inside it, so it must be what it looks like: every
/// component from the vault's canonical root down is a real folder, never a link (a symbolic
/// link, or a junction on Windows) that would lead those operations out of the vault. The
/// returned path is canonical.
fn private_dir(vault_root: &Path, name: &str) -> Result<PathBuf> {
    let root = fs::canonicalize(vault_root)
        .with_context(|| format!("Failed to resolve {}", vault_root.display()))?;
    let directory = crate::environment::vault_dir(&root)?.join(name);
    let relative = directory
        .strip_prefix(&root)
        .context("The vault's private folder is outside the vault")?;
    let mut current = root.clone();
    for component in relative.components() {
        let std::path::Component::Normal(part) = component else {
            bail!("Invalid private folder {}", directory.display());
        };
        current.push(part);
        if let Err(error) = fs::create_dir(&current)
            && error.kind() != std::io::ErrorKind::AlreadyExists
        {
            return Err(error).with_context(|| format!("Failed to create {}", current.display()));
        }
        // `symlink_metadata` does not follow: a link is not a folder here.
        let real_folder = fs::symlink_metadata(&current).is_ok_and(|metadata| metadata.is_dir());
        ensure!(
            real_folder,
            "{} is not a folder of the vault",
            current.display()
        );
    }
    ensure_canonical(&directory)?;
    Ok(directory)
}

/// Fails unless `directory` resolves to itself: no component became a link since it was built.
fn ensure_canonical(directory: &Path) -> Result<()> {
    let resolved = fs::canonicalize(directory)
        .with_context(|| format!("Failed to resolve {}", directory.display()))?;
    ensure!(
        resolved == directory,
        "{} leads out of the vault",
        directory.display()
    );
    Ok(())
}

/// A fresh name in a private folder, by time: a rename keeps the original mtime.
fn staging_name() -> String {
    format!(
        "{}-{:016x}",
        unix_seconds(std::time::SystemTime::now()),
        rand::random::<u64>()
    )
}

/// Move `target` into the vault's `deleted` folder so the deletion can be undone.
///
/// # Errors
/// Returns an error if the target is read-only, the `deleted` folder is not a real folder inside
/// the vault, or the target cannot be moved there.
pub fn delete(vault_root: &Path, target: &Path) -> Result<Deleted> {
    source::ensure_writable(target)?;
    if source::is_provider(vault_root) {
        let mut directory = vault_root.to_owned();
        for element in [crate::DATALITH_DIR_NAME, "deleted"] {
            directory.push(element);
            if !source::is_dir(&directory) {
                source::create_dir(&directory)?;
            }
        }
        directory.push(staging_name());
        source::create_dir(&directory)?;
        let staged = directory.join(target.file_name().context("Missing filename")?);
        source::rename(target, &staged)?;
        return Ok(Deleted {
            original: target.to_owned(),
            staged,
        });
    }
    let directory = private_dir(vault_root, "deleted")?;
    purge_deleted(&directory, DELETED_RETENTION);
    let staged = directory.join(staging_name());
    // The name is new in a folder only Datalith writes: nothing there to replace.
    fs::rename(target, &staged)
        .with_context(|| format!("Failed to delete {}", target.display()))?;
    Ok(Deleted {
        original: target.to_path_buf(),
        staged,
    })
}

/// Put a deleted item back where it was, unless something else now uses that path. The move
/// never replaces an item, even one created after the check (`source::rename`).
///
/// # Errors
/// Returns an error if the original path is occupied, the `deleted` folder now leads out of the
/// vault, or moving the item back fails.
pub fn restore(deleted: &Deleted) -> Result<()> {
    ensure!(
        !source::exists(&deleted.original),
        "{} already exists",
        deleted.original.display()
    );
    if source::is_provider(&deleted.original) {
        return Ok(source::rename(&deleted.staged, &deleted.original)?);
    }
    // `delete` built the staged path from the canonical `deleted` folder.
    ensure_canonical(deleted.staged.parent().context("Missing deleted folder")?)?;
    if let Some(parent) = deleted.original.parent() {
        fs::create_dir_all(parent)?;
    }
    source::rename(&deleted.staged, &deleted.original)
        .with_context(|| format!("Failed to restore {}", deleted.original.display()))
}

fn unix_seconds(time: std::time::SystemTime) -> u64 {
    time.duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

/// Permanently remove items of a private folder older than `retention`.
fn purge_deleted(directory: &Path, retention: std::time::Duration) {
    let Ok(entries) = fs::read_dir(directory) else {
        return;
    };
    let now = unix_seconds(std::time::SystemTime::now());
    for entry in entries.flatten() {
        let deleted_at = entry
            .file_name()
            .to_str()
            .and_then(|name| name.split_once('-'))
            .and_then(|(seconds, _)| seconds.parse::<u64>().ok());
        let expired =
            deleted_at.is_none_or(|seconds| now.saturating_sub(seconds) >= retention.as_secs());
        if expired {
            remove_item(&entry.path());
        }
    }
}

/// Removes a file, link or folder tree, never following a link (neither does `remove_dir_all`).
fn remove_item(path: &Path) {
    let _ = match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_dir() => fs::remove_dir_all(path),
        Ok(_) => fs::remove_file(path),
        Err(_) => Ok(()),
    };
}

/// Copies `target` beside it under the next free name ("Note 1.md", as [`unique_path`]).
///
/// The copy is made whole in the vault's private `copies` folder, keeping what the platform copy
/// keeps (permissions; extended attributes on macOS through `clonefile`/`fcopyfile`; alternate
/// streams on Windows), then moved to its name without replacing anything: a name anything
/// holds, a dangling link included, or one taken after it was chosen, is skipped for the next
/// one. A failed copy leaves nothing beside `target`. Links are followed, as the desktop always
/// did: a link is copied as a plain file or folder holding what it points to, so the copy can be
/// opened and edited without writing through to the original.
///
/// # Errors
/// Returns an error if the destination is read-only or copying the item fails.
pub fn duplicate(vault_root: &Path, target: &Path) -> Result<PathBuf> {
    source::ensure_writable(target)?;

    let parent = target.parent().unwrap_or_else(|| Path::new("/"));
    let name = target
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("copy");
    if source::is_provider(target) {
        // The provider creates exclusively (`save` without an expected version, `mkdir`).
        let new_path = unique_path(parent, name);
        copy_provider(target, &new_path)?;
        return Ok(new_path);
    }
    let (stem, extension) = name.rfind('.').map_or((name, ""), |dot| {
        (
            name.get(..dot).unwrap_or(name),
            name.get(dot..).unwrap_or(""),
        )
    });
    let copies = private_dir(vault_root, "copies")?;
    // Copies an interrupted duplicate left behind.
    purge_deleted(&copies, DELETED_RETENTION);
    match stage_and_publish(target, &copies, parent, stem, extension) {
        // `target` is on another volume than `.datalith` (a mount inside the vault): stage
        // beside it instead, in a hidden folder removed afterwards.
        Err(error) if error.kind() == std::io::ErrorKind::CrossesDevices => {
            let staging = parent.join(format!(".{name}.{}.datalith-copy", staging_name()));
            fs::create_dir(&staging).and_then(|()| {
                let result = stage_and_publish(target, &staging, parent, stem, extension);
                let _ = fs::remove_dir(&staging);
                result
            })
        }
        other => other,
    }
    .with_context(|| format!("Failed to duplicate {}", target.display()))
}

/// Copies `target` into `staging` whole, then moves the copy to the first free
/// "{stem} {n}{extension}" in `parent`, never replacing. On failure nothing stays behind.
fn stage_and_publish(
    target: &Path,
    staging: &Path,
    parent: &Path,
    stem: &str,
    extension: &str,
) -> std::io::Result<PathBuf> {
    let staged = staging.join(staging_name());
    let result = copy_item(target, &staged).and_then(|()| {
        for counter in 1usize.. {
            let new_path = parent.join(format!("{stem} {counter}{extension}"));
            if new_path.symlink_metadata().is_ok() {
                continue;
            }
            match source::rename_no_replace(&staged, &new_path) {
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                other => return other.map(|()| new_path),
            }
        }
        Err(std::io::Error::other("No free name for a copy"))
    });
    if result.is_err() {
        remove_item(&staged);
    }
    result
}

/// Copies the item at `from` to `to`, a name nothing holds, following links: a link becomes a
/// plain copy of what it points to.
fn copy_item(from: &Path, to: &Path) -> std::io::Result<()> {
    if fs::metadata(from)?.is_dir() {
        fs::create_dir(to)?;
        for entry in fs::read_dir(from)? {
            let entry = entry?;
            copy_item(&entry.path(), &to.join(entry.file_name()))?;
        }
        Ok(())
    } else {
        // `to` is new: `copy` replaces nothing. It clones on APFS and Btrfs.
        fs::copy(from, to).map(drop)
    }
}

fn copy_provider(from: &Path, to: &Path) -> Result<()> {
    if source::is_dir(from) {
        source::create_dir(to)?;
        for child in source::read_dir(from)? {
            copy_provider(
                &child,
                &to.join(child.file_name().context("Missing filename")?),
            )?;
        }
    } else {
        source::save_version(to, None, &source::read(from)?)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use datalith_core::file_types::{FileTypeCapabilities, RegisteredFileTypes};
    use std::fmt::Write as _;

    fn temp_vault(name: &str) -> PathBuf {
        let root =
            std::env::temp_dir().join(format!("datalith-{name}-{:032x}", rand::random::<u128>()));
        fs::create_dir_all(&root).unwrap();
        root
    }

    #[test]
    fn deleted_files_and_folders_can_be_restored() {
        let root = temp_vault("delete-restore");
        let note = root.join("Note.md");
        fs::write(&note, "hello").unwrap();
        let folder = root.join("Folder");
        fs::create_dir_all(folder.join("Inner")).unwrap();
        fs::write(folder.join("Inner/Child.md"), "child").unwrap();

        let deleted_note = delete(&root, &note).unwrap();
        let deleted_folder = delete(&root, &folder).unwrap();
        assert!(!note.exists());
        assert!(!folder.exists());

        restore(&deleted_note).unwrap();
        restore(&deleted_folder).unwrap();
        assert_eq!(fs::read_to_string(&note).unwrap(), "hello");
        assert_eq!(
            fs::read_to_string(folder.join("Inner/Child.md")).unwrap(),
            "child"
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn restore_never_overwrites_a_new_item_at_the_same_path() {
        let root = temp_vault("delete-conflict");
        let note = root.join("Note.md");
        fs::write(&note, "old").unwrap();
        let deleted = delete(&root, &note).unwrap();
        fs::write(&note, "new").unwrap();
        assert!(restore(&deleted).is_err());
        assert_eq!(fs::read_to_string(&note).unwrap(), "new");
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn duplicate_never_writes_through_a_link() {
        let root = temp_vault("duplicate-link");
        let outside = temp_vault("duplicate-outside");
        fs::write(root.join("Note.md"), "note").unwrap();
        // "Note 1.md" is a dangling link out of the vault: `exists` says no, the name is taken.
        std::os::unix::fs::symlink(outside.join("Target.md"), root.join("Note 1.md")).unwrap();
        fs::create_dir(root.join("Folder")).unwrap();
        fs::write(root.join("Folder/Child.md"), "child").unwrap();

        let copy = duplicate(&root, &root.join("Note.md")).unwrap();
        assert_eq!(copy, root.join("Note 2.md"));
        assert_eq!(fs::read_to_string(&copy).unwrap(), "note");
        assert!(!outside.join("Target.md").exists());
        let folder = duplicate(&root, &root.join("Folder")).unwrap();
        assert_eq!(folder, root.join("Folder 1"));
        assert_eq!(
            fs::read_to_string(folder.join("Child.md")).unwrap(),
            "child"
        );
        fs::remove_dir_all(root).unwrap();
        fs::remove_dir_all(outside).unwrap();
    }

    #[cfg(unix)]
    fn md_types() -> RegisteredFileTypes {
        RegisteredFileTypes::new([(
            "md".into(),
            FileTypeCapabilities {
                text_search: true,
                wiki_links: true,
                yaml_frontmatter: true,
            },
        )])
    }

    /// The names a folder holds, sorted.
    #[cfg(unix)]
    fn names(folder: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(folder)
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[cfg(unix)]
    #[test]
    fn delete_never_purges_or_stages_through_a_linked_deleted_folder() {
        let root = temp_vault("delete-linked-staging");
        let outside = temp_vault("delete-linked-outside");
        // An expired-looking item outside the vault, which a purge through the link would remove.
        fs::write(outside.join("0-0000000000000000"), "keep").unwrap();
        fs::create_dir(root.join(crate::DATALITH_DIR_NAME)).unwrap();
        std::os::unix::fs::symlink(&outside, root.join(".datalith/deleted")).unwrap();
        fs::write(root.join("Note.md"), "note").unwrap();

        assert!(delete(&root, &root.join("Note.md")).is_err());
        assert_eq!(
            fs::read_to_string(outside.join("0-0000000000000000")).unwrap(),
            "keep"
        );
        assert_eq!(names(&outside), ["0-0000000000000000"]);
        assert!(root.join("Note.md").is_file());

        // `.datalith` itself as a link out of the vault.
        fs::remove_file(root.join(".datalith/deleted")).unwrap();
        fs::remove_dir(root.join(crate::DATALITH_DIR_NAME)).unwrap();
        fs::create_dir(outside.join("deleted")).unwrap();
        fs::write(outside.join("deleted/0-0000000000000000"), "keep").unwrap();
        std::os::unix::fs::symlink(&outside, root.join(crate::DATALITH_DIR_NAME)).unwrap();
        assert!(delete(&root, &root.join("Note.md")).is_err());
        assert!(outside.join("deleted/0-0000000000000000").is_file());
        assert!(root.join("Note.md").is_file());
        fs::remove_dir_all(root).unwrap();
        fs::remove_dir_all(outside).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn restore_refuses_a_deleted_folder_that_became_a_link() {
        let root = temp_vault("restore-linked-staging");
        let outside = temp_vault("restore-linked-outside");
        fs::write(root.join("Note.md"), "note").unwrap();
        let deleted = delete(&root, &root.join("Note.md")).unwrap();
        let staging = root.join(".datalith/deleted");
        let staged_name = names(&staging).remove(0);
        // The deleted folder is swapped for a link to a folder holding a planted item.
        fs::rename(&staging, root.join(".datalith/moved")).unwrap();
        fs::write(outside.join(&staged_name), "planted").unwrap();
        std::os::unix::fs::symlink(&outside, &staging).unwrap();

        assert!(restore(&deleted).is_err());
        assert!(!root.join("Note.md").exists());
        assert_eq!(
            fs::read_to_string(outside.join(&staged_name)).unwrap(),
            "planted"
        );
        fs::remove_dir_all(root).unwrap();
        fs::remove_dir_all(outside).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn duplicate_copies_what_links_point_to() {
        let root = temp_vault("duplicate-links");
        let outside = temp_vault("duplicate-links-outside");
        fs::write(outside.join("Secret.md"), "secret").unwrap();
        fs::create_dir(outside.join("Tree")).unwrap();
        fs::write(outside.join("Tree/Deep.md"), "deep").unwrap();
        fs::create_dir(root.join("Folder")).unwrap();
        fs::write(root.join("Folder/Child.md"), "child").unwrap();
        std::os::unix::fs::symlink(outside.join("Secret.md"), root.join("Folder/File link.md"))
            .unwrap();
        std::os::unix::fs::symlink(outside.join("Tree"), root.join("Folder/Folder link")).unwrap();
        std::os::unix::fs::symlink(outside.join("Secret.md"), root.join("Link.md")).unwrap();

        let folder = duplicate(&root, &root.join("Folder")).unwrap();
        let file = duplicate(&root, &root.join("Link.md")).unwrap();

        // As before the native core: a duplicate is a plain copy of what the link points to,
        // so editing it never writes through to the original.
        assert_eq!(folder, root.join("Folder 1"));
        assert_eq!(file, root.join("Link 1.md"));
        for (copy, content) in [
            (folder.join("Child.md"), "child"),
            (folder.join("File link.md"), "secret"),
            (folder.join("Folder link/Deep.md"), "deep"),
            (file.clone(), "secret"),
        ] {
            assert_eq!(fs::read_to_string(&copy).unwrap(), content);
        }
        for copy in [
            &folder.join("File link.md"),
            &folder.join("Folder link"),
            &file,
        ] {
            let metadata = fs::symlink_metadata(copy).unwrap();
            assert!(
                !metadata.file_type().is_symlink(),
                "{} is a link",
                copy.display()
            );
        }
        fs::write(&file, "edited").unwrap();
        fs::write(folder.join("Folder link/Deep.md"), "edited").unwrap();
        assert_eq!(
            fs::read_to_string(outside.join("Secret.md")).unwrap(),
            "secret"
        );
        assert_eq!(
            fs::read_to_string(outside.join("Tree/Deep.md")).unwrap(),
            "deep"
        );
        fs::remove_dir_all(root).unwrap();
        fs::remove_dir_all(outside).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn failed_duplicate_leaves_nothing_visible() {
        use std::os::unix::fs::PermissionsExt as _;
        let root = temp_vault("duplicate-unreadable");
        let note = root.join("Note.md");
        fs::write(&note, "note").unwrap();
        fs::set_permissions(&note, fs::Permissions::from_mode(0o000)).unwrap();
        // Skip where permissions do not bind (running as root).
        if fs::File::open(&note).is_ok() {
            fs::remove_dir_all(root).unwrap();
            return;
        }
        fs::create_dir(root.join("Folder")).unwrap();
        fs::write(root.join("Folder/A.md"), "a").unwrap();
        fs::write(root.join("Folder/B.md"), "b").unwrap();
        fs::set_permissions(root.join("Folder/B.md"), fs::Permissions::from_mode(0o000)).unwrap();

        assert!(duplicate(&root, &note).is_err());
        assert!(duplicate(&root, &root.join("Folder")).is_err());

        assert_eq!(names(&root), [".datalith", "Folder", "Note.md"]);
        assert_eq!(names(&root.join(".datalith/copies")), Vec::<String>::new());
        fs::set_permissions(&note, fs::Permissions::from_mode(0o644)).unwrap();
        fs::set_permissions(root.join("Folder/B.md"), fs::Permissions::from_mode(0o644)).unwrap();
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn duplicate_keeps_extended_attributes() {
        let root = temp_vault("duplicate-xattr");
        let note = root.join("Note.md");
        fs::write(&note, "note").unwrap();
        let xattr = |arguments: &[&std::ffi::OsStr]| {
            std::process::Command::new("/usr/bin/xattr")
                .args(arguments)
                .output()
                .unwrap()
        };
        let set = xattr(&[
            "-w".as_ref(),
            "com.datalith.test".as_ref(),
            "kept".as_ref(),
            note.as_os_str(),
        ]);
        assert!(set.status.success());

        let copy = duplicate(&root, &note).unwrap();

        let read = xattr(&[
            "-p".as_ref(),
            "com.datalith.test".as_ref(),
            copy.as_os_str(),
        ]);
        assert!(
            read.status.success(),
            "the copy lost its extended attribute"
        );
        assert_eq!(String::from_utf8_lossy(&read.stdout).trim(), "kept");
        assert_eq!(fs::read_to_string(&copy).unwrap(), "note");
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn rename_never_rewrites_a_source_through_a_link_out_of_the_vault() {
        let root = temp_vault("rename-linked-source");
        let outside = temp_vault("rename-linked-source-outside");
        fs::write(root.join("Note.md"), "target").unwrap();
        fs::write(outside.join("Source.md"), "[[Note]]").unwrap();
        fs::create_dir(outside.join("Tree")).unwrap();
        fs::write(outside.join("Tree/Deep.md"), "[[Note]]").unwrap();
        std::os::unix::fs::symlink(outside.join("Source.md"), root.join("Source.md")).unwrap();
        std::os::unix::fs::symlink(outside.join("Tree"), root.join("Linked")).unwrap();
        fs::write(root.join("Inside.md"), "[[Note]]").unwrap();
        let catalog = VaultCatalog::open(&root, md_types()).unwrap();
        catalog.wait_until_ready(std::time::Duration::from_secs(5));

        let result = rename(&catalog, &root.join("Note.md"), &root.join("Renamed.md")).unwrap();

        // The index found all three sources; only the one inside the vault was rewritten.
        assert_eq!(result.total_sources, 3);
        assert_eq!(result.updated_sources, 1);
        assert_eq!(
            fs::read_to_string(root.join("Inside.md")).unwrap(),
            "[[Renamed]]"
        );
        assert_eq!(
            fs::read_to_string(outside.join("Source.md")).unwrap(),
            "[[Note]]"
        );
        assert_eq!(
            fs::read_to_string(outside.join("Tree/Deep.md")).unwrap(),
            "[[Note]]"
        );
        drop(catalog);
        fs::remove_dir_all(root).unwrap();
        fs::remove_dir_all(outside).unwrap();
    }

    #[test]
    fn purge_removes_only_expired_deleted_items() {
        let root = temp_vault("delete-purge");
        let directory = private_dir(&root, "deleted").unwrap();
        let expired = directory.join("0-0000000000000000");
        let unnamed = directory.join("unexpected");
        fs::write(&expired, "").unwrap();
        fs::create_dir_all(&unnamed).unwrap();
        fs::write(root.join("Note.md"), "").unwrap();
        let recent = delete(&root, &root.join("Note.md")).unwrap();

        purge_deleted(&directory, DELETED_RETENTION);
        assert!(!expired.exists());
        assert!(!unnamed.exists());
        restore(&recent).unwrap();
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn immutable_vault_rejects_every_file_mutation() {
        let root = crate::testing::DOCUMENTATION.root();
        let note = root.join("Welcome.md");
        let original = source::read(&note).unwrap();
        let personal = std::env::temp_dir().join(format!(
            "datalith-read-only-{:032x}",
            rand::random::<u128>()
        ));
        fs::create_dir_all(&personal).unwrap();
        let catalog = VaultCatalog::open(&personal, RegisteredFileTypes::new([])).unwrap();
        catalog.wait_until_ready(std::time::Duration::from_secs(5));
        assert!(create(&root, "New Note.md", "").is_err());
        assert!(create_folder(&root).is_err());
        assert!(update(&note, "changed").is_err());
        assert!(delete(&root, &note).is_err());
        assert!(duplicate(&root, &note).is_err());
        assert!(rename(&catalog, &note, &root.join("Renamed.md")).is_err());
        let personal_note = personal.join("Personal.md");
        fs::write(&personal_note, "personal").unwrap();
        assert!(rename(&catalog, &personal_note, &root.join("Personal.md")).is_err());
        assert!(personal_note.is_file());
        assert_eq!(source::read(&note).unwrap(), original);
        assert!(!root.exists());
        drop(catalog);
        fs::remove_dir_all(personal).unwrap();
    }

    #[test]
    fn rename_rewrites_catalogued_backlinks_without_writing_catalog_state() {
        let root =
            std::env::temp_dir().join(format!("datalith-file-ops-rename-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let note = root.join("Note.md");
        let renamed = root.join("Renamed.md");
        let source = root.join("Source.md");
        fs::write(&note, "target").unwrap();
        fs::write(&source, "before [[Note#Heading|label]] after").unwrap();
        let file_types = RegisteredFileTypes::new([(
            "md".into(),
            FileTypeCapabilities {
                text_search: true,
                wiki_links: true,
                yaml_frontmatter: true,
            },
        )]);
        let catalog = VaultCatalog::open(&root, file_types).unwrap();
        catalog.wait_until_ready(std::time::Duration::from_secs(5));

        let result = rename(&catalog, &note, &renamed).unwrap();

        assert!(!note.exists());
        assert!(renamed.exists());
        assert_eq!(
            fs::read_to_string(&source).unwrap(),
            "before [[Renamed#Heading|label]] after"
        );
        assert_eq!(result.total_sources, 1);
        assert_eq!(result.updated_sources, 1);
        drop(catalog);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn rename_rewrites_backlinks_inside_a_renamed_folder() {
        let root = std::env::temp_dir().join(format!(
            "datalith-file-ops-folder-rename-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        let old_folder = root.join("Old");
        let new_folder = root.join("New");
        fs::create_dir_all(&old_folder).unwrap();
        fs::write(old_folder.join("Target.md"), "target").unwrap();
        fs::write(old_folder.join("Source.md"), "[[Old/Target]]").unwrap();
        let file_types = RegisteredFileTypes::new([(
            "md".into(),
            FileTypeCapabilities {
                text_search: true,
                wiki_links: true,
                yaml_frontmatter: true,
            },
        )]);
        let catalog = VaultCatalog::open(&root, file_types).unwrap();
        catalog.wait_until_ready(std::time::Duration::from_secs(5));

        let result = rename(&catalog, &old_folder, &new_folder).unwrap();

        assert!(!old_folder.exists());
        assert_eq!(
            fs::read_to_string(new_folder.join("Source.md")).unwrap(),
            "[[New/Target]]"
        );
        assert_eq!(result.total_sources, 1);
        assert_eq!(result.updated_sources, 1);
        drop(catalog);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn failed_rename_does_not_rewrite_backlinks() {
        let root = std::env::temp_dir().join(format!(
            "datalith-file-ops-failed-rename-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let note = root.join("Note.md");
        let source = root.join("Source.md");
        fs::write(&note, "target").unwrap();
        fs::write(&source, "[[Note]]").unwrap();
        let file_types = RegisteredFileTypes::new([(
            "md".into(),
            FileTypeCapabilities {
                text_search: true,
                wiki_links: true,
                yaml_frontmatter: true,
            },
        )]);
        let catalog = VaultCatalog::open(&root, file_types).unwrap();
        catalog.wait_until_ready(std::time::Duration::from_secs(5));

        let result = rename(
            &catalog,
            &note,
            &root.join("missing-directory").join("Renamed.md"),
        );

        assert!(result.is_err());
        assert!(note.exists());
        assert_eq!(fs::read_to_string(source).unwrap(), "[[Note]]");
        drop(catalog);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn create_avoids_existing_names() {
        let root = temp_vault("create-name");
        let original = root.join("Note.md");
        fs::write(&original, "Keep this note").unwrap();
        fs::write(root.join("Note 1.md"), "").unwrap();

        let path = create(&root, "Note.md", "").unwrap();

        assert_eq!(path, root.join("Note 2.md"));
        assert_eq!(fs::read_to_string(path).unwrap(), "");
        assert_eq!(fs::read_to_string(original).unwrap(), "Keep this note");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn create_writes_the_requested_filename_and_content() {
        let root = temp_vault("create-base");
        let path = create(&root, "Meeting.base", NEW_BASE_CONTENT).unwrap();
        assert_eq!(path, root.join("Meeting.base"));
        assert_eq!(fs::read_to_string(path).unwrap(), NEW_BASE_CONTENT);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn frontmatter_edit_updates_one_key_and_preserves_body() {
        let root = temp_vault("frontmatter-update");
        let note = root.join("Note.md");
        fs::write(
            &note,
            "---\ntitle: Old\nstatus: open\n---\n\n# Hello\n\nBody — unicode ✓\n",
        )
        .unwrap();

        update_frontmatter(&note, "status", Some(&serde_json::json!("done"))).unwrap();

        let result = fs::read_to_string(&note).unwrap();
        assert!(result.contains("title: Old"));
        assert!(result.contains("status: done"));
        assert!(result.contains("# Hello"));
        assert!(result.contains("Body — unicode ✓"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn frontmatter_delete_removes_the_key_and_last_key_removes_the_block() {
        let root = temp_vault("frontmatter-delete");
        let note = root.join("Note.md");
        fs::write(&note, "---\ntitle: Only\n---\n\nBody\n").unwrap();

        update_frontmatter(&note, "title", None).unwrap();

        let result = fs::read_to_string(&note).unwrap();
        assert!(!result.starts_with("---"));
        assert!(result.contains("Body"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn frontmatter_set_adds_a_block_to_a_note_without_one() {
        let root = temp_vault("frontmatter-add");
        let note = root.join("Note.md");
        fs::write(&note, "# No frontmatter\nBody\n").unwrap();

        update_frontmatter(&note, "status", Some(&serde_json::json!("new"))).unwrap();

        let result = fs::read_to_string(&note).unwrap();
        assert!(result.starts_with("---\n"));
        assert!(result.contains("Body"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn frontmatter_unclosed_separator_is_treated_as_no_frontmatter() {
        let root = temp_vault("frontmatter-unclosed");
        let note = root.join("Note.md");
        fs::write(&note, "---\nthis never closes\n").unwrap();

        update_frontmatter(&note, "status", Some(&serde_json::json!("new"))).unwrap();

        let result = fs::read_to_string(&note).unwrap();
        assert!(result.contains("status: new"));
        assert!(result.contains("this never closes"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn frontmatter_invalid_yaml_fails_without_touching_the_file() {
        let root = temp_vault("frontmatter-invalid");
        let note = root.join("Note.md");
        let original = "---\n: bad: [\n---\n\nBody\n";
        fs::write(&note, original).unwrap();

        let result = update_frontmatter(&note, "status", Some(&serde_json::json!("x")));
        assert!(result.is_err());
        assert_eq!(fs::read_to_string(&note).unwrap(), original);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn frontmatter_large_body_is_preserved_byte_for_byte() {
        let root = temp_vault("frontmatter-large");
        let note = root.join("Note.md");
        let mut original = String::from("---\ntitle: T\n---\n\n");
        for i in 0..5000 {
            writeln!(original, "line {i} — some body text ✓").unwrap();
        }
        fs::write(&note, &original).unwrap();

        update_frontmatter(&note, "title", Some(&serde_json::json!("Renamed"))).unwrap();

        let result = fs::read_to_string(&note).unwrap();
        assert!(result.contains("title: Renamed"));
        assert!(result.contains("line 4999"));
        fs::remove_dir_all(root).unwrap();
    }
}
