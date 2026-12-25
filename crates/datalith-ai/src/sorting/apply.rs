//! Applying a sort plan through the vault, so wiki links follow the note.

use std::path::Path;

use anyhow::{Context, Result};

use datalith_vault::VaultCatalog;
use datalith_vault::file_ops::{self, RenameResult};

use crate::sorting::walk::SortPlan;

/// Move the note of `plan` to its destination through the vault,
/// rewriting the catalogued backlinks that point at it.
/// A plan whose destination is the note's current location applies as a no-op.
///
/// # Errors
///
/// Returns an error when either path is read-only,
/// the backlink lookup fails or the move fails.
pub fn apply(catalog: &VaultCatalog, plan: &SortPlan) -> Result<RenameResult> {
    if plan.destination == plan.note {
        return Ok(RenameResult {
            total_sources: 0,
            updated_sources: 0,
            updated_source_paths: Vec::new(),
        });
    }
    file_ops::rename(catalog, &plan.note, &plan.destination).with_context(|| {
        format!(
            "Failed to move {} to {}",
            display(plan.note.as_path()),
            display(plan.destination.as_path())
        )
    })
}

/// Display a path with a placeholder for the unnamed edge case.
fn display(path: &Path) -> String {
    path.display().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use datalith_core::file_types::{FileTypeCapabilities, RegisteredFileTypes};
    use std::fs;
    use std::path::PathBuf;

    fn file_types() -> RegisteredFileTypes {
        RegisteredFileTypes::new([(
            "md".to_string(),
            FileTypeCapabilities {
                text_search: true,
                wiki_links: true,
                yaml_frontmatter: true,
            },
        )])
    }

    fn plan(note: PathBuf, destination: PathBuf) -> SortPlan {
        SortPlan {
            note,
            destination,
            trace: Vec::new(),
            branch: None,
        }
    }

    #[test]
    fn applying_a_plan_moves_the_note_and_rewrites_qualified_backlinks() {
        let root = std::env::temp_dir().join(format!(
            "datalith-ai-apply-move-{:032x}",
            rand::random::<u128>()
        ));
        fs::create_dir_all(root.join("drafts")).unwrap();
        fs::create_dir_all(root.join("projects")).unwrap();
        fs::write(root.join("drafts").join("Orphan.md"), "the orphan").unwrap();
        fs::write(
            root.join("Source.md"),
            "see [[drafts/Orphan]] and [[Orphan]]",
        )
        .unwrap();
        let catalog = VaultCatalog::open(&root, file_types()).unwrap();
        catalog.wait_until_ready(std::time::Duration::from_secs(5));

        let result = apply(
            &catalog,
            &plan(
                root.join("drafts").join("Orphan.md"),
                root.join("projects").join("Orphan.md"),
            ),
        )
        .unwrap_or_else(|error| panic!("{error}"));

        assert!(!root.join("drafts").join("Orphan.md").exists());
        assert!(root.join("projects").join("Orphan.md").is_file());
        assert_eq!(
            fs::read_to_string(root.join("Source.md")).unwrap(),
            // The qualified link follows the note; the bare link still
            // resolves by name, so it stays untouched.
            "see [[projects/Orphan]] and [[Orphan]]"
        );
        assert_eq!(result.total_sources, 1);
        assert_eq!(result.updated_sources, 1);
        drop(catalog);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn a_plan_that_moves_nothing_applies_as_a_no_op() {
        let root = std::env::temp_dir().join(format!(
            "datalith-ai-apply-noop-{:032x}",
            rand::random::<u128>()
        ));
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("Orphan.md"), "the orphan").unwrap();
        let catalog = VaultCatalog::open(&root, file_types()).unwrap();
        catalog.wait_until_ready(std::time::Duration::from_secs(5));

        let note = root.join("Orphan.md");
        let destination = root.join("Orphan.md");
        let result = apply(&catalog, &plan(note.clone(), destination))
            .unwrap_or_else(|error| panic!("{error}"));

        assert_eq!(result.total_sources, 0);
        assert_eq!(result.updated_sources, 0);
        assert!(note.is_file());
        drop(catalog);
        let _ = fs::remove_dir_all(root);
    }
}
