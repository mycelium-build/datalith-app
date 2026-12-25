use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};

use crate::source;

/// Deleted items stay restorable for this long before a later deletion purges them.
pub(super) const DELETED_RETENTION: std::time::Duration = std::time::Duration::from_hours(1);

/// A file or folder moved aside by [`delete`], restorable with [`restore`].
#[derive(Clone, Debug)]
pub struct Deleted {
    pub original: PathBuf,
    staged: PathBuf,
}

pub(super) fn deleted_dir(vault_root: &Path) -> Result<PathBuf> {
    Ok(crate::environment::vault_dir(vault_root)?.join("deleted"))
}

/// Choose a private trash path and expire old backups for the current vault.
///
/// # Errors
/// Returns an error if the trash directory cannot be created.
pub fn deletion_destination(vault_root: &Path) -> Result<PathBuf> {
    let directory = deleted_dir(vault_root)?;
    purge_deleted(&directory, DELETED_RETENTION);
    fs::create_dir_all(&directory)
        .with_context(|| format!("Failed to create {}", directory.display()))?;
    // Name staged items by deletion time: a rename keeps the original mtime.
    Ok(directory.join(format!(
        "{}-{:016x}",
        unix_seconds(std::time::SystemTime::now()),
        rand::random::<u64>()
    )))
}

/// Move `target` into the vault's `deleted` folder so the deletion can be undone.
///
/// # Errors
/// Returns an error if the target is read-only or cannot be moved to the deleted folder.
pub fn delete(vault_root: &Path, target: &Path) -> Result<Deleted> {
    source::ensure_writable(target)?;
    let staged = deletion_destination(vault_root)?;
    fs::rename(target, &staged)
        .with_context(|| format!("Failed to delete {}", target.display()))?;
    Ok(Deleted {
        original: target.to_path_buf(),
        staged,
    })
}

/// Put a deleted item back where it was, unless something else now uses that path.
///
/// # Errors
/// Returns an error if the original path is occupied or moving the item back fails.
pub fn restore(deleted: &Deleted) -> Result<()> {
    ensure!(
        !deleted.original.exists(),
        "{} already exists",
        deleted.original.display()
    );
    if let Some(parent) = deleted.original.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::rename(&deleted.staged, &deleted.original)
        .with_context(|| format!("Failed to restore {}", deleted.original.display()))
}

fn unix_seconds(time: std::time::SystemTime) -> u64 {
    time.duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

/// Permanently remove deleted items older than `retention`.
pub(super) fn purge_deleted(directory: &Path, retention: std::time::Duration) {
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
            let path = entry.path();
            let _ = if path.is_dir() {
                fs::remove_dir_all(&path)
            } else {
                fs::remove_file(&path)
            };
        }
    }
}
