//! AI features wiring

use std::path::{Path, PathBuf};

use gpui_kit::App;

use datalith_ai::{
    AiClient, DECISION_TIMEOUT, GlobalConfig, Overrides, Purposes, SortConfig, SortOutcome,
    SortRequest, collect_folder_notes, collect_unsorted_notes, sort_walk,
};
use datalith_vault::VaultCatalog;

use crate::app::state::AppState;
use crate::ui::DatalithView;
use crate::ui::ai::{BatchRowStatus, BatchSortConfirm, BatchSortState};
use crate::ui::notifications;

/// Maximum number of notes queued in a single batch sort to bound model calls.
pub const MAX_BATCH_SORT_NOTES: usize = 256;

/// Batch sorts larger than this ask for confirmation before starting model calls.
const BATCH_CONFIRM_THRESHOLD: usize = 16;

/// The provider and model registry of the global config file.
///
/// # Errors
///
/// Returns an error when the file exists but cannot be read or parsed.
pub fn load_config() -> anyhow::Result<GlobalConfig> {
    GlobalConfig::load()
}

/// Save the registry back to the global config file.
///
/// # Errors
///
/// Returns an error when the file cannot be written.
pub fn save_config(config: &GlobalConfig) -> anyhow::Result<()> {
    config.save()
}

/// Sort one note into the vault's folder tree and move it when the model settles.
/// The walk runs on a background thread,
/// the move and its notification land on the main window when it finishes.
pub fn sort_note(note: PathBuf, catalog: VaultCatalog, cx: &mut App) {
    let vault_root = catalog.root();
    let config = match SortConfig::load(Some(&vault_root), &Overrides::default()) {
        Ok(config) => config,
        Err(error) => {
            notifications::push_window_notification(cx, notifications::sort_failed(&note, &error));
            return;
        }
    };

    let notification_id = rand::random::<u64>();
    notifications::push_window_notification(
        cx,
        notifications::sort_started(&note, notification_id),
    );

    cx.spawn(async move |cx| {
        let note_for_task = note.clone();
        let catalog_for_task = catalog.clone();
        let config_for_task = config.clone();
        let outcome = cx
            .background_executor()
            .spawn(async move { run_walk(&config_for_task, &catalog_for_task, &note_for_task) })
            .await;
        let vault_for_apply = vault_root.clone();
        cx.update(|cx| {
            notifications::remove_sort_started(notification_id, cx);
            match outcome {
                Ok(SortOutcome::Plan(plan)) => {
                    apply_plan(&plan, &vault_for_apply, cx);
                }
                Ok(SortOutcome::Undecided(undecided)) => {
                    notifications::push_window_notification(
                        cx,
                        notifications::sort_undecided(&undecided.note, undecided.reason),
                    );
                }
                Err(error) => {
                    notifications::push_window_notification(
                        cx,
                        notifications::sort_failed(&note, &error),
                    );
                }
            }
        });
    })
    .detach();
}

/// Sort every searchable note inside `folder` (including subfolders),
/// confirming batches larger than [`BATCH_CONFIRM_THRESHOLD`] (capped at [`MAX_BATCH_SORT_NOTES`])
/// before queueing model calls,
/// then staging plans in a persistent review notification
/// and popup so the user can review, undo rows, and apply.
pub fn sort_folder(folder: &Path, catalog: VaultCatalog, cx: &mut App) {
    let label = folder.file_name().map_or_else(
        || folder.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    );
    let mut notes = match collect_folder_notes(&catalog, folder, true) {
        Ok(notes) => notes,
        Err(error) => {
            notifications::push_window_notification(cx, notifications::sort_failed(folder, &error));
            return;
        }
    };
    if notes.is_empty() {
        notifications::push_window_notification(
            cx,
            notifications::batch_sort_empty(&format!("\"{label}\"")),
        );
        return;
    }
    let total_found = notes.len();
    notes.truncate(MAX_BATCH_SORT_NOTES);
    let title = format!("Sort \"{label}\"");
    if total_found > BATCH_CONFIRM_THRESHOLD {
        request_batch_sort_confirm(
            title,
            format!("\"{label}\""),
            total_found,
            notes,
            catalog,
            cx,
        );
    } else {
        start_batch_sort(title, notes, catalog, cx);
    }
}

/// Sort all notes in configured inbox folders into a review batch.
pub fn sort_inbox(catalog: VaultCatalog, cx: &mut App) {
    let vault_root = catalog.root();
    let purposes = match Purposes::load(&vault_root) {
        Ok(purposes) => purposes,
        Err(error) => {
            notifications::push_window_notification(
                cx,
                notifications::sort_failed(&vault_root, &error),
            );
            return;
        }
    };
    let mut notes = match collect_unsorted_notes(&catalog, &purposes) {
        Ok(notes) => notes,
        Err(error) => {
            notifications::push_window_notification(
                cx,
                notifications::sort_failed(&vault_root, &error),
            );
            return;
        }
    };
    if notes.is_empty() {
        notifications::push_window_notification(
            cx,
            notifications::batch_sort_empty("inbox folders"),
        );
        return;
    }
    let total_found = notes.len();
    notes.truncate(MAX_BATCH_SORT_NOTES);
    if total_found > BATCH_CONFIRM_THRESHOLD {
        request_batch_sort_confirm(
            "Sort inbox notes".to_string(),
            "inbox folders".to_string(),
            total_found,
            notes,
            catalog,
            cx,
        );
    } else {
        start_batch_sort("Sort inbox notes".to_string(), notes, catalog, cx);
    }
}

fn request_batch_sort_confirm(
    title: String,
    scope_label: String,
    total_found: usize,
    notes: Vec<PathBuf>,
    catalog: VaultCatalog,
    cx: &mut App,
) {
    let vault_root = catalog.root();
    if let Err(error) = SortConfig::load(Some(&vault_root), &Overrides::default()) {
        notifications::push_window_notification(
            cx,
            notifications::sort_failed(&vault_root, &error),
        );
        return;
    }
    let Some(view) = AppState::view(cx) else {
        return;
    };
    view.update(cx, |view, cx| {
        view.pending_batch_confirm = Some(BatchSortConfirm {
            title,
            scope_label,
            total_found,
            notes,
            catalog,
            focus_handle: cx.focus_handle(),
            needs_focus: true,
        });
        cx.notify();
    });
}

fn start_batch_sort(title: String, notes: Vec<PathBuf>, catalog: VaultCatalog, cx: &mut App) {
    let Some(view) = AppState::view(cx) else {
        return;
    };
    view.update(cx, |view, cx| {
        start_batch_sort_in_view(view, title, notes, catalog, cx);
    });
}

pub fn start_batch_sort_in_view(
    view: &mut DatalithView,
    title: String,
    notes: Vec<PathBuf>,
    catalog: VaultCatalog,
    cx: &mut gpui_kit::Context<DatalithView>,
) {
    let vault_root = catalog.root();
    let config = match SortConfig::load(Some(&vault_root), &Overrides::default()) {
        Ok(config) => config,
        Err(error) => {
            notifications::push_window_notification(
                cx,
                notifications::sort_failed(&vault_root, &error),
            );
            return;
        }
    };
    let batch_id = rand::random::<u64>();
    if let Some(previous) = view.batch_sort.take() {
        notifications::remove_batch_sort_notification(previous.id, cx);
    }
    let mut state = BatchSortState::new(batch_id, title, vault_root, &notes, cx.focus_handle());
    let initial_title = state.notification_title();
    state.toast = Some(notifications::push_batch_sort_notification(
        batch_id,
        initial_title,
        "Review",
        open_batch_popup,
        cx,
    ));
    view.batch_sort = Some(state);
    cx.notify();

    cx.spawn(async move |_, cx| {
        for (index, note) in notes.into_iter().enumerate() {
            let keep_going = cx.update(|cx| mark_row_sorting(batch_id, index, cx));
            if !keep_going {
                return;
            }
            let config_for_task = config.clone();
            let catalog_for_task = catalog.clone();
            let note_for_task = note.clone();
            let outcome = cx
                .background_executor()
                .spawn(async move { run_walk(&config_for_task, &catalog_for_task, &note_for_task) })
                .await;

            cx.update(|cx| record_row_outcome(batch_id, index, outcome, cx));
        }
        cx.update(|cx| finish_batch_sort(batch_id, cx));
    })
    .detach();
}

fn open_batch_popup(window: &mut gpui_kit::Window, cx: &mut App) {
    if let Some(view) = AppState::view(cx) {
        view.update(cx, |view, cx| {
            view.open_batch_sort(window, cx);
        });
    }
}

fn mark_row_sorting(batch_id: u64, index: usize, cx: &mut App) -> bool {
    let Some(view) = AppState::view(cx) else {
        return false;
    };
    view.update(cx, |view, cx| {
        let Some(batch) = view.batch_sort.as_mut() else {
            return false;
        };
        if batch.id != batch_id {
            return false;
        }
        if let Some(row) = batch.rows.get_mut(index) {
            row.status = BatchRowStatus::Sorting;
        }
        cx.notify();
        true
    })
}

fn record_row_outcome(
    batch_id: u64,
    index: usize,
    outcome: anyhow::Result<SortOutcome>,
    cx: &mut App,
) {
    let Some(view) = AppState::view(cx) else {
        return;
    };
    let updated = view.update(cx, |view, cx| {
        let batch = view.batch_sort.as_mut()?;
        if batch.id != batch_id {
            return None;
        }
        batch.record_result(index, outcome);
        let title = batch.notification_title();
        let toast = batch.toast.clone();
        cx.notify();
        Some((title, toast))
    });
    if let Some((title, toast)) = updated {
        if let Some(toast) = toast {
            notifications::LiveNotificationMessage::set_text(&toast, title, cx);
        } else {
            notifications::replace_batch_sort_notification(
                batch_id,
                title,
                "Review",
                false,
                open_batch_popup,
                cx,
            );
        }
    }
}

fn finish_batch_sort(batch_id: u64, cx: &mut App) {
    let Some(view) = AppState::view(cx) else {
        return;
    };
    let final_title = view.update(cx, |view, cx| {
        let batch = view.batch_sort.as_mut()?;
        if batch.id != batch_id {
            return None;
        }
        batch.in_progress = false;
        batch.toast = None;
        let title = batch.notification_title();
        cx.notify();
        Some(title)
    });
    if let Some(title) = final_title {
        notifications::replace_batch_sort_notification(
            batch_id,
            title,
            "Review",
            true,
            open_batch_popup,
            cx,
        );
    }
}

/// The blocking walk: load the vault's purposes, reach the model, decide.
fn run_walk(
    config: &SortConfig,
    catalog: &VaultCatalog,
    note: &Path,
) -> anyhow::Result<SortOutcome> {
    let vault_root = catalog.root();
    let purposes = Purposes::load(&vault_root)?;
    let client = AiClient::new(&config.model, DECISION_TIMEOUT)?;
    sort_walk(
        &SortRequest {
            catalog,
            root: &vault_root,
            purposes: &purposes,
            note,
        },
        &config.settings,
        &client,
    )
}

/// Move the note of a finished plan through the live catalog and offer undo.
fn apply_plan(plan: &datalith_ai::SortPlan, vault_root: &Path, cx: &mut App) {
    let Some(view) = AppState::view(cx) else {
        return;
    };
    if plan.destination == plan.note {
        notifications::push_window_notification(
            cx,
            notifications::sort_already_in_place(&plan.note),
        );
        return;
    }
    let note = plan.note.clone();
    let destination = plan.destination.clone();
    let undo_note = note.clone();
    let undo_destination = destination.clone();
    view.update(cx, |view, cx| {
        let moved = view.move_file(&note, &destination, cx);
        match moved {
            Ok(Some(_)) => view
                .pending_notifications
                .push(notifications::sort_completed(
                    &note,
                    &destination,
                    vault_root,
                    move |_, cx| undo_sort(&undo_note, &undo_destination, cx),
                )),
            Ok(None) => view.pending_notifications.push(notifications::sort_failed(
                &note,
                &anyhow::anyhow!("the vault catalog is not ready"),
            )),
            Err(error) => view
                .pending_notifications
                .push(notifications::sort_failed(&note, &error)),
        }
        cx.notify();
    });
}

/// Move a sorted note back where it came from.
fn undo_sort(note: &Path, destination: &Path, cx: &mut App) {
    let Some(view) = AppState::view(cx) else {
        return;
    };
    let note = note.to_path_buf();
    let destination = destination.to_path_buf();
    view.update(cx, |view, cx| {
        match view.move_file(&destination, &note, cx) {
            Ok(Some(_)) => view
                .pending_notifications
                .push(notifications::sort_undo_completed(&note)),
            Ok(None) => view.pending_notifications.push(notifications::sort_failed(
                &note,
                &anyhow::anyhow!("the note could not be moved back"),
            )),
            Err(error) => view
                .pending_notifications
                .push(notifications::sort_failed(&note, &error)),
        }
        cx.notify();
    });
}
