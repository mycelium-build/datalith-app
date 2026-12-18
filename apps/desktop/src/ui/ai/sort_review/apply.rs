//! Background move execution and undo for staged batch sort plans.

use std::collections::HashSet;
use std::path::PathBuf;

use gpui_kit::{Context, Window};

use datalith_vault::{CatalogState, VaultCatalog, file_ops};

use super::state::relative_display;
use crate::app::AppState;
use crate::ui::{DatalithView, notifications};

impl DatalithView {
    /// Apply every active planned/picked move in the batch through the vault catalog.
    /// Moves and per-move catalog refreshes run sequentially on a background thread
    /// so backlinks stay consistent without blocking the UI.
    pub(crate) fn apply_batch_sort(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(catalog) = self
            .vault_catalog
            .as_ref()
            .filter(|catalog| catalog.state() == CatalogState::Ready)
            .cloned()
        else {
            self.pending_notifications
                .push(notifications::sort_while_loading());
            cx.notify();
            return;
        };
        let Some(batch) = self.batch_sort.as_mut() else {
            return;
        };
        if batch.in_progress || batch.applying {
            return;
        }
        let batch_id = batch.id;
        let vault_root = batch.vault_root.clone();
        let planned_moves: Vec<(PathBuf, PathBuf)> = batch
            .rows
            .iter()
            .filter_map(|row| {
                row.active_destination(&batch.vault_root)
                    .map(|destination| (row.note.clone(), destination))
            })
            .collect();
        if planned_moves.is_empty() {
            return;
        }
        batch.applying = true;
        let applying_title = batch.notification_title();
        notifications::replace_batch_sort_notification(
            batch_id,
            applying_title,
            "Review",
            false,
            open_batch_popup,
            cx,
        );
        cx.notify();

        cx.spawn(async move |this, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move { run_batch_moves(&catalog, &planned_moves) })
                .await;
            let _ = this.update(cx, |view, cx| {
                let moved_pairs = outcome.moved;
                let failures = outcome.failures;
                view.apply_batch_renames_to_ui(&moved_pairs, cx);

                let moved_count = moved_pairs.len();
                let failed_count = failures.len();
                let first_error = failures.first().map(|(src, reason)| {
                    format!("{}: {reason}", relative_display(src, &vault_root))
                });

                if let Some(batch) = view.batch_sort.as_mut()
                    && batch.id == batch_id
                {
                    batch.record_apply_outcome(&moved_pairs, &failures);
                    if failed_count == 0 {
                        view.batch_sort = None;
                        notifications::remove_batch_sort_notification(batch_id, cx);
                    } else {
                        let updated_title = batch.notification_title();
                        notifications::replace_batch_sort_notification(
                            batch_id,
                            updated_title,
                            "Review",
                            true,
                            open_batch_popup,
                            cx,
                        );
                    }
                }

                view.pending_notifications
                    .push(notifications::batch_sort_applied(
                        moved_count,
                        failed_count,
                        first_error.as_deref(),
                        move |_, cx| undo_batch_moves(&moved_pairs, cx),
                    ));
                cx.notify();
            });
        })
        .detach();
    }
}

struct BatchMoveOutcome {
    moved: Vec<(PathBuf, PathBuf)>,
    failures: Vec<(PathBuf, String)>,
}

/// Run a sequence of file moves through the vault catalog on a background thread,
/// refreshing affected paths after each move so later moves see updated backlinks.
/// Refuses to overwrite an existing file at a destination or move two notes to the same path.
fn run_batch_moves(catalog: &VaultCatalog, moves: &[(PathBuf, PathBuf)]) -> BatchMoveOutcome {
    let mut succeeded = Vec::new();
    let mut failures = Vec::new();
    let mut seen_destinations: HashSet<PathBuf> = HashSet::new();
    for (source, destination) in moves {
        if source == destination {
            failures.push((source.clone(), "already at destination".to_string()));
            continue;
        }
        if datalith_vault::source::is_read_only(source)
            || datalith_vault::source::is_read_only(destination)
        {
            failures.push((source.clone(), "target vault is read-only".to_string()));
            continue;
        }
        if datalith_vault::source::exists(destination) {
            failures.push((source.clone(), "a note already exists there".to_string()));
            continue;
        }
        if !seen_destinations.insert(destination.clone()) {
            failures.push((
                source.clone(),
                "another note in this batch targets the same path".to_string(),
            ));
            continue;
        }
        match file_ops::rename(catalog, source, destination) {
            Ok(result) => {
                catalog.refresh_paths(result.affected_paths(source, destination));
                succeeded.push((source.clone(), destination.clone()));
            }
            Err(error) => {
                failures.push((source.clone(), error.to_string()));
            }
        }
    }
    BatchMoveOutcome {
        moved: succeeded,
        failures,
    }
}

fn undo_batch_moves(moved_pairs: &[(PathBuf, PathBuf)], cx: &gpui_kit::App) {
    let Some(view) = AppState::view(cx) else {
        return;
    };
    let Some(catalog) = view
        .read(cx)
        .vault_catalog
        .as_ref()
        .filter(|catalog| catalog.state() == CatalogState::Ready)
        .cloned()
    else {
        return;
    };
    let vault_root = catalog.root();
    let reverse_moves: Vec<(PathBuf, PathBuf)> = moved_pairs
        .iter()
        .rev()
        .map(|(original, destination)| (destination.clone(), original.clone()))
        .collect();
    cx.spawn(async move |cx| {
        let outcome = cx
            .background_executor()
            .spawn(async move { run_batch_moves(&catalog, &reverse_moves) })
            .await;
        cx.update(|cx| {
            view.update(cx, |view, cx| {
                view.apply_batch_renames_to_ui(&outcome.moved, cx);
                let restored = outcome.moved.len();
                let failed = outcome.failures.len();
                let first_error = outcome.failures.first().map(|(src, reason)| {
                    format!("{}: {reason}", relative_display(src, &vault_root))
                });
                view.pending_notifications
                    .push(notifications::batch_sort_undone(
                        restored,
                        failed,
                        first_error.as_deref(),
                    ));
                cx.notify();
            });
        });
    })
    .detach();
}

fn open_batch_popup(window: &mut Window, cx: &mut gpui_kit::App) {
    if let Some(view) = AppState::view(cx) {
        view.update(cx, |view, cx| {
            view.open_batch_sort(window, cx);
        });
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use datalith_core::file_types::{FileTypeCapabilities, RegisteredFileTypes};

    use super::*;

    fn test_catalog(root: &Path) -> VaultCatalog {
        crate::app::docs::init_environment();
        let file_types = RegisteredFileTypes::new([(
            "md".into(),
            FileTypeCapabilities {
                text_search: true,
                wiki_links: true,
                yaml_frontmatter: true,
            },
        )]);
        let catalog = VaultCatalog::open(root, file_types).unwrap();
        let start = std::time::Instant::now();
        while catalog.state() == CatalogState::Syncing {
            assert!(
                start.elapsed() <= std::time::Duration::from_secs(5),
                "VaultCatalog sync did not complete within 5s"
            );
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        catalog
    }

    #[test]
    fn batch_moves_refuse_to_overwrite_existing_or_colliding_destinations() {
        let root = std::env::temp_dir().join(format!(
            "datalith-batch-moves-{:032x}",
            rand::random::<u128>()
        ));
        fs::create_dir_all(root.join("Projects")).unwrap();
        fs::create_dir_all(root.join("Archive")).unwrap();
        fs::create_dir_all(root.join("Work")).unwrap();

        let first = root.join("Projects/notes.md");
        let second = root.join("Archive/notes.md");
        let existing_src = root.join("Projects/taken.md");
        let existing_dst = root.join("Work/taken.md");
        fs::write(&first, "from projects").unwrap();
        fs::write(&second, "from archive").unwrap();
        fs::write(&existing_src, "incoming").unwrap();
        fs::write(&existing_dst, "keep existing").unwrap();

        let catalog = test_catalog(&root);
        let work_notes = root.join("Work/notes.md");
        let outcome = run_batch_moves(
            &catalog,
            &[
                (first.clone(), work_notes.clone()),
                (second.clone(), work_notes.clone()),
                (existing_src.clone(), existing_dst.clone()),
            ],
        );

        assert_eq!(outcome.moved, vec![(first, work_notes.clone())]);
        assert_eq!(outcome.failures.len(), 2);
        assert_eq!(fs::read_to_string(&work_notes).unwrap(), "from projects");
        assert_eq!(fs::read_to_string(&second).unwrap(), "from archive");
        assert_eq!(fs::read_to_string(&existing_dst).unwrap(), "keep existing");
        assert_eq!(fs::read_to_string(&existing_src).unwrap(), "incoming");

        drop(catalog);
        let _ = fs::remove_dir_all(root);
    }
}
