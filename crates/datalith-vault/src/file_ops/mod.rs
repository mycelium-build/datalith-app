mod frontmatter;
#[cfg(test)]
mod tests;
mod trash;

use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use crate::path::{parent_dir, unique_path};
use crate::{VaultCatalog, source};
use datalith_core::links;

pub use frontmatter::{patch_property, update_frontmatter};
pub use trash::{Deleted, delete, deletion_destination, restore};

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
    fs::write(&path, content)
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
    fs::create_dir(&path).with_context(|| format!("Failed to create folder {}", path.display()))?;
    Ok(path)
}

///
/// # Errors
/// Returns an error if the path is read-only or writing the file fails.
pub fn update(path: &Path, content: &str) -> Result<()> {
    source::ensure_writable(path)?;

    fs::write(path, content).with_context(|| format!("Failed to update {}", path.display()))
}

pub struct RenameResult {
    pub total_sources: usize,
    pub updated_sources: usize,
    pub updated_source_paths: Vec<PathBuf>,
}

impl RenameResult {
    /// Every path touched by the rename: `old_path`, `new_path`, and every rewritten backlink source.
    #[must_use]
    pub fn affected_paths(&self, old_path: &Path, new_path: &Path) -> Vec<PathBuf> {
        let mut paths = Vec::with_capacity(self.updated_source_paths.len().saturating_add(2));
        paths.push(old_path.to_path_buf());
        paths.push(new_path.to_path_buf());
        paths.extend(self.updated_source_paths.iter().cloned());
        paths
    }
}

#[derive(Default)]
pub struct LinkEdits {
    pub targets: Vec<(usize, String)>,
    pub replacements: Vec<(usize, String)>,
}

/// # Errors
/// Returns an error if backlinks cannot be resolved.
pub fn rename_edits(
    catalog: &VaultCatalog,
    old_path: &Path,
    new_path: &Path,
) -> Result<BTreeMap<PathBuf, LinkEdits>> {
    let root = catalog.root();
    let mut by_source: BTreeMap<PathBuf, LinkEdits> = BTreeMap::new();
    for backlink in catalog.backlinks_under(old_path)? {
        let suffix = backlink
            .target_path
            .strip_prefix(old_path)
            .unwrap_or_else(|_| Path::new(""));
        let renamed_target = new_path.join(suffix);
        let replacement =
            links::replacement_target(&backlink.authored_target, &renamed_target, &root);
        let edits = by_source.entry(backlink.source).or_default();
        edits
            .targets
            .push((backlink.ordinal, backlink.authored_target));
        edits.replacements.push((backlink.ordinal, replacement));
    }

    Ok(by_source)
}

///
/// # Errors
/// Returns an error if either path is read-only, backlink lookup fails or the rename fails.
pub fn rename(catalog: &VaultCatalog, old_path: &Path, new_path: &Path) -> Result<RenameResult> {
    source::ensure_writable(old_path)?;
    source::ensure_writable(new_path)?;

    let by_source = rename_edits(catalog, old_path, new_path)?;
    let total_sources = by_source.len();

    fs::rename(old_path, new_path).with_context(|| {
        format!(
            "Failed to rename {} to {}",
            old_path.display(),
            new_path.display()
        )
    })?;

    let updated_source_paths: Vec<PathBuf> = by_source
        .into_iter()
        .filter_map(|(source_path, edits)| {
            let source_path = source_path
                .strip_prefix(old_path)
                .map_or_else(|_| source_path.clone(), |suffix| new_path.join(suffix));
            let Ok(content) = fs::read_to_string(&source_path) else {
                return None;
            };
            let rewritten = links::rewrite(&content, &edits.replacements);
            (rewritten == content || update(&source_path, &rewritten).is_ok())
                .then_some(source_path)
        })
        .collect();
    let updated_sources = updated_source_paths.len();
    Ok(RenameResult {
        total_sources,
        updated_sources,
        updated_source_paths,
    })
}

///
/// # Errors
/// Returns an error if the destination is read-only or copying the item fails.
pub fn duplicate(target: &Path) -> Result<PathBuf> {
    source::ensure_writable(target)?;

    let parent = target.parent().unwrap_or_else(|| Path::new("/"));
    let name = target
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("copy");
    let new_path = unique_path(parent, name);
    if source::is_dir(target) {
        copy_dir(target, &new_path)
            .with_context(|| format!("Failed to duplicate dir {}", target.display()))?;
    } else {
        fs::copy(target, &new_path)
            .with_context(|| format!("Failed to duplicate file {}", target.display()))?;
    }
    Ok(new_path)
}

fn copy_dir(src: &Path, dst: &Path) -> std::io::Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let path = entry.path();
        let destination = dst.join(entry.file_name());
        if path.is_dir() {
            copy_dir(&path, &destination)?;
        } else {
            fs::copy(&path, &destination)?;
        }
    }
    Ok(())
}

const MAX_SYMLINK_HOPS: usize = 32;

/// Resolves `path` through symlinks so [`write_atomic`] writes to the target file
/// without replacing the symlink itself.
fn resolve_write_target(path: &Path) -> Result<std::borrow::Cow<'_, Path>> {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return Ok(std::borrow::Cow::Borrowed(path));
    };
    if !meta.file_type().is_symlink() {
        return Ok(std::borrow::Cow::Borrowed(path));
    }
    match fs::canonicalize(path) {
        Ok(real) => Ok(std::borrow::Cow::Owned(real)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            let mut current = path.to_path_buf();
            for _ in 0..MAX_SYMLINK_HOPS {
                let Ok(meta) = fs::symlink_metadata(&current) else {
                    return Ok(std::borrow::Cow::Owned(current));
                };
                if !meta.file_type().is_symlink() {
                    return Ok(std::borrow::Cow::Owned(current));
                }
                let link_target = fs::read_link(&current)
                    .with_context(|| format!("Failed to read symlink {}", current.display()))?;
                current = if link_target.is_absolute() {
                    link_target
                } else {
                    current
                        .parent()
                        .unwrap_or_else(|| Path::new(""))
                        .join(link_target)
                };
            }
            bail!("Too many levels of symbolic links: {}", path.display());
        }
        Err(error) => {
            Err(error).with_context(|| format!("Failed to resolve symlink {}", path.display()))
        }
    }
}

/// Crash-safe replacement through a same-directory temporary file.
///
/// Rejects read-only/embedded vault paths via [`source::ensure_writable`],
/// preserves an existing target file's permissions,
/// and writes through symlinks rather than replacing the link itself.
/// On Unix, parent-directory fsync failures after a successful rename are logged rather than failing the write.
///
/// # Errors
/// Returns an error when the path is read-only,
/// a symlink cannot be resolved, or the file cannot be created, written, or renamed into place.
pub fn write_atomic(path: &Path, contents: &[u8]) -> Result<()> {
    source::ensure_writable(path)?;
    let target = resolve_write_target(path)?;
    source::ensure_writable(&target)?;

    let parent = target.parent().context("Path has no parent")?;
    fs::create_dir_all(parent)
        .with_context(|| format!("Failed to create directory: {}", parent.display()))?;
    let existing_permissions = fs::metadata(&target).ok().map(|meta| meta.permissions());
    let file_name = target
        .file_name()
        .context("Path has no file name")?
        .to_string_lossy();
    let temporary = parent.join(format!(".{file_name}.{:032x}.tmp", rand::random::<u128>()));
    let result = (|| -> Result<()> {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)
            .with_context(|| format!("Failed to create {}", temporary.display()))?;
        file.write_all(contents)
            .with_context(|| format!("Failed to write {}", temporary.display()))?;
        #[cfg(unix)]
        if let Some(permissions) = existing_permissions {
            file.set_permissions(permissions)
                .with_context(|| format!("Failed to set permissions on {}", temporary.display()))?;
        }
        file.sync_all()
            .with_context(|| format!("Failed to flush {}", temporary.display()))?;
        drop(file);
        #[cfg(not(unix))]
        if let Some(permissions) = existing_permissions {
            fs::set_permissions(&temporary, permissions)
                .with_context(|| format!("Failed to set permissions on {}", temporary.display()))?;
        }
        fs::rename(&temporary, &target)
            .with_context(|| format!("Failed to replace {}", target.display()))?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
        return result;
    }
    #[cfg(unix)]
    if let Err(error) = fs::File::open(parent).and_then(|dir| dir.sync_all()) {
        eprintln!(
            "Failed to sync parent directory {}: {error}",
            parent.display()
        );
    }
    Ok(())
}
