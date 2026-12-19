use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use super::VaultCatalog;
use crate::source;

impl VaultCatalog {
    /// Lists direct non-hidden subdirectories of `folder`, sorted by path.
    ///
    /// Returned paths keep `folder`'s prefix without canonicalizing non-symlink entries.
    /// Symlinked directories that are broken or resolve outside the vault root are skipped.
    ///
    /// # Errors
    /// Returns an error if `folder` cannot be read.
    pub fn child_dirs(&self, folder: &Path) -> Result<Vec<PathBuf>> {
        let canonical_root = source::canonicalize(&self.root()).ok();
        let mut dirs: Vec<PathBuf> = source::read_dir(folder)
            .with_context(|| format!("Failed to list {}", folder.display()))?
            .into_iter()
            .filter(|path| {
                !source::is_hidden(path)
                    && within_vault_if_symlink(path, canonical_root.as_deref())
                    && source::is_dir(path)
            })
            .collect();
        dirs.sort();
        Ok(dirs)
    }

    /// Lists files with `text_search` capability inside `folder`, sorted by path.
    ///
    /// Returned paths keep `folder`'s prefix without canonicalizing non-symlink entries,
    /// matching [`Self::child_dirs`].
    /// Symlinks that are broken or resolve outside the vault root are skipped,
    /// and directory traversal tracks canonical visited directories
    /// so symlink cycles cannot cause unbounded recursion.
    ///
    /// `max_depth` controls how many subfolder levels to descend:
    /// - `Some(0)` lists only direct files in `folder`,
    /// - `Some(n)` descends up to `n` non-hidden subfolder levels,
    /// - `None` scans the entire non-hidden subtree.
    ///
    /// # Errors
    /// Returns an error if `folder` or a visited subdirectory cannot be read.
    pub fn searchable_files(
        &self,
        folder: &Path,
        max_depth: Option<usize>,
    ) -> Result<Vec<PathBuf>> {
        let canonical_root = source::canonicalize(&self.root()).ok();
        let start_canonical = source::canonicalize(folder).ok();
        let mut visited = BTreeSet::new();
        if let Some(ref canonical) = start_canonical {
            visited.insert(canonical.clone());
        }
        let mut files = Vec::new();
        self.collect_searchable_inner(
            folder,
            start_canonical.as_deref(),
            canonical_root.as_deref(),
            max_depth,
            &mut visited,
            &mut files,
        )?;
        files.sort();
        Ok(files)
    }

    /// Returns `true` when `folder` contains at least one searchable file within `max_depth`,
    /// or contains no non-hidden files at all (genuinely empty folder).
    ///
    /// `max_depth` follows the same semantics as [`Self::searchable_files`]:
    /// `Some(0)` checks only direct files, `Some(n)` descends up to `n` levels,
    /// and `None` scans the entire non-hidden subtree.
    ///
    /// # Errors
    /// Returns an error if `folder` or a visited subdirectory cannot be read.
    pub fn has_searchable_files_or_is_empty(
        &self,
        folder: &Path,
        max_depth: Option<usize>,
    ) -> Result<bool> {
        let canonical_root = source::canonicalize(&self.root()).ok();
        let start_canonical = source::canonicalize(folder).ok();
        let mut visited = BTreeSet::new();
        if let Some(ref canonical) = start_canonical {
            visited.insert(canonical.clone());
        }
        let mut saw_any_file = false;
        if self.scan_for_searchable(
            folder,
            start_canonical.as_deref(),
            canonical_root.as_deref(),
            max_depth,
            &mut visited,
            &mut saw_any_file,
        )? {
            return Ok(true);
        }
        Ok(!saw_any_file)
    }

    fn collect_searchable_inner(
        &self,
        dir: &Path,
        dir_canonical: Option<&Path>,
        canonical_root: Option<&Path>,
        remaining_depth: Option<usize>,
        visited: &mut BTreeSet<PathBuf>,
        out: &mut Vec<PathBuf>,
    ) -> Result<()> {
        for path in
            source::read_dir(dir).with_context(|| format!("Failed to list {}", dir.display()))?
        {
            if source::is_hidden(&path) {
                continue;
            }
            let EntryAccess::Allow(child_canonical) =
                resolve_entry_canonical(&path, dir_canonical, canonical_root)
            else {
                continue;
            };
            if source::is_file(&path) && self.is_searchable(&path) {
                out.push(path);
            } else if source::is_dir(&path) && remaining_depth != Some(0) {
                if let Some(ref canonical) = child_canonical
                    && !visited.insert(canonical.clone())
                {
                    continue;
                }
                self.collect_searchable_inner(
                    &path,
                    child_canonical.as_deref(),
                    canonical_root,
                    remaining_depth.map(|depth| depth.saturating_sub(1)),
                    visited,
                    out,
                )?;
            }
        }
        Ok(())
    }

    fn scan_for_searchable(
        &self,
        dir: &Path,
        dir_canonical: Option<&Path>,
        canonical_root: Option<&Path>,
        remaining_depth: Option<usize>,
        visited: &mut BTreeSet<PathBuf>,
        saw_any_file: &mut bool,
    ) -> Result<bool> {
        let entries =
            source::read_dir(dir).with_context(|| format!("Failed to list {}", dir.display()))?;
        for path in entries {
            if source::is_hidden(&path) {
                continue;
            }
            let EntryAccess::Allow(child_canonical) =
                resolve_entry_canonical(&path, dir_canonical, canonical_root)
            else {
                continue;
            };
            if source::is_file(&path) {
                *saw_any_file = true;
                if self.is_searchable(&path) {
                    return Ok(true);
                }
            } else if source::is_dir(&path) && remaining_depth != Some(0) {
                if let Some(ref canonical) = child_canonical
                    && !visited.insert(canonical.clone())
                {
                    continue;
                }
                if self.scan_for_searchable(
                    &path,
                    child_canonical.as_deref(),
                    canonical_root,
                    remaining_depth.map(|depth| depth.saturating_sub(1)),
                    visited,
                    saw_any_file,
                )? {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }
}

fn is_symlink(path: &Path) -> bool {
    !source::is_read_only(path)
        && std::fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_symlink())
}

/// Returns `false` when `path` is a symlink that is broken or resolves outside `canonical_root`.
fn within_vault_if_symlink(path: &Path, canonical_root: Option<&Path>) -> bool {
    if !is_symlink(path) {
        return true;
    }
    let Some(root) = canonical_root else {
        return false;
    };
    source::canonicalize(path).is_ok_and(|real| real.starts_with(root))
}

enum EntryAccess {
    Skip,
    Allow(Option<PathBuf>),
}

/// Resolves an entry's canonical path for cycle tracking and vault-containment checks.
///
/// Only calls `canonicalize` on symlinks; returns [`EntryAccess::Skip`] when a symlink is broken
/// or resolves outside `canonical_root`.
fn resolve_entry_canonical(
    path: &Path,
    dir_canonical: Option<&Path>,
    canonical_root: Option<&Path>,
) -> EntryAccess {
    if is_symlink(path) {
        let Some(root) = canonical_root else {
            return EntryAccess::Skip;
        };
        let Ok(real) = source::canonicalize(path) else {
            return EntryAccess::Skip;
        };
        if real.starts_with(root) {
            EntryAccess::Allow(Some(real))
        } else {
            EntryAccess::Skip
        }
    } else {
        let child = dir_canonical.and_then(|base| path.file_name().map(|name| base.join(name)));
        EntryAccess::Allow(child)
    }
}
