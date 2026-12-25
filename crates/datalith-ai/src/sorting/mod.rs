//! Note sorter
//!
//! A decision model walks the vault's folder tree one branch point at a time.
//! At each step it scores walker-enumerated options:
//! - keep the note in the current folder
//! - or move down into one listed child.

pub mod apply;
pub mod purposes;
pub mod state;
pub mod walk;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use datalith_vault::{VaultCatalog, source};

use purposes::Purposes;

/// Collect canonical paths of searchable notes inside `folder`, sorted by path.
///
/// When `recursive` is `false`, only direct searchable files in `folder` are returned.
/// When `recursive` is `true`, non-hidden subdirectories are scanned as well.
///
/// # Errors
///
/// Returns an error when `folder` does not exist, is not a directory, or cannot be read.
pub fn collect_folder_notes(
    catalog: &VaultCatalog,
    folder: &Path,
    recursive: bool,
) -> Result<Vec<PathBuf>> {
    let root = source::canonicalize(folder)
        .with_context(|| format!("Folder {} is unavailable", folder.display()))?;
    ensure!(source::is_dir(&root), "{} is not a folder", root.display());
    let max_depth = (!recursive).then_some(0);
    catalog.searchable_files(&root, max_depth)
}

/// Collect canonical paths of direct searchable notes in every folder marked `inbox = true`.
///
/// Loose notes at the vault root are not included unless `.` itself is marked as an inbox folder.
///
/// # Errors
///
/// Returns an error when the vault root does not exist or cannot be read.
pub fn collect_unsorted_notes(catalog: &VaultCatalog, purposes: &Purposes) -> Result<Vec<PathBuf>> {
    let root = source::canonicalize(&catalog.root())
        .with_context(|| format!("Vault root {} is unavailable", catalog.root().display()))?;
    ensure!(source::is_dir(&root), "{} is not a folder", root.display());
    let mut unique = BTreeSet::new();
    for inbox_rel in purposes.inbox_folders() {
        let inbox_dir = if inbox_rel == "." {
            root.clone()
        } else {
            root.join(inbox_rel)
        };
        if source::is_dir(&inbox_dir) {
            for note in collect_folder_notes(catalog, &inbox_dir, false)? {
                unique.insert(note);
            }
        }
    }
    Ok(unique.into_iter().collect())
}

#[cfg(test)]
pub(crate) fn open_test_catalog(root: &Path) -> VaultCatalog {
    let catalog = VaultCatalog::open(root, datalith_core::file_types::registered_file_types())
        .expect("test vault catalog must open");
    catalog.wait_until_ready(std::time::Duration::from_secs(10));
    catalog
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn collects_direct_folder_notes_and_skips_non_searchable_files() {
        let root = std::env::temp_dir().join(format!(
            "datalith-ai-collect-{:032x}",
            rand::random::<u128>()
        ));
        fs::create_dir_all(root.join("sub")).unwrap();
        fs::write(root.join("a.md"), "alpha").unwrap();
        fs::write(root.join("b.todotxt"), "task").unwrap();
        fs::write(root.join("pic.png"), "png").unwrap();
        fs::write(root.join("sub").join("nested.md"), "nested").unwrap();
        let root = root.canonicalize().unwrap();
        let catalog = open_test_catalog(&root);

        let direct = collect_folder_notes(&catalog, &root, false).unwrap();
        assert_eq!(direct.len(), 2);
        assert!(direct.iter().all(|p| p.parent() == Some(root.as_path())));

        let all = collect_folder_notes(&catalog, &root, true).unwrap();
        assert_eq!(all.len(), 3);
        drop(catalog);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn collects_unsorted_notes_only_from_inbox_folders() {
        let root = std::env::temp_dir().join(format!(
            "datalith-ai-unsorted-{:032x}",
            rand::random::<u128>()
        ));
        fs::create_dir_all(root.join("Inbox")).unwrap();
        fs::create_dir_all(root.join("Projects")).unwrap();
        fs::write(root.join("Loose.md"), "loose").unwrap();
        fs::write(root.join("Inbox").join("Captured.md"), "captured").unwrap();
        fs::write(root.join("Projects").join("Filed.md"), "filed").unwrap();
        let root = root.canonicalize().unwrap();

        Purposes::set_inbox(&root, "Inbox", true).unwrap();
        let purposes = Purposes::load(&root).unwrap();
        let catalog = open_test_catalog(&root);

        let unsorted = collect_unsorted_notes(&catalog, &purposes).unwrap();
        let names: Vec<String> = unsorted
            .iter()
            .filter_map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
            .collect();
        assert_eq!(names, vec!["Captured.md"]);
        drop(catalog);
        let _ = fs::remove_dir_all(root);
    }
}
