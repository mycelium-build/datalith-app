//! AI features wiring

use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui_kit::App;

use datalith_ai::{
    AiConfig, GlobalSorting, Overrides, Purposes, RemoteModel, SortOutcome, SortRequest, sort_walk,
};

use crate::app::state::AppState;
use crate::ui::notifications;

/// How long any single decision-model call may take, like the CLI.
const DECISION_TIMEOUT: Duration = Duration::from_secs(30);

/// The decision-model settings of the global config file.
///
/// # Errors
///
/// Returns an error when the file exists but cannot be read or parsed.
pub fn load_sorting() -> anyhow::Result<GlobalSorting> {
    GlobalSorting::load()
}

/// Save the decision-model settings back to the global config file.
///
/// # Errors
///
/// Returns an error when the file cannot be written.
pub fn save_sorting(sorting: &GlobalSorting) -> anyhow::Result<()> {
    sorting.save()
}

/// Sort one note into the vault's folder tree and move it when the model settles.
/// The walk runs on a background thread,
/// the move and its notification land on the main window when it finishes.
pub fn sort_note(note: PathBuf, vault_root: PathBuf, cx: &mut App) {
    let config = match AiConfig::load(Some(&vault_root), &Overrides::default()) {
        Ok(config) => config,
        Err(error) => {
            notifications::push_window_notification(cx, notifications::sort_failed(&note, &error));
            return;
        }
    };
    if let Err(error) = config.ensure_provider() {
        notifications::push_window_notification(cx, notifications::sort_failed(&note, &error));
        return;
    }

    let notification_id = rand::random::<u64>();
    notifications::push_window_notification(
        cx,
        notifications::sort_started(&note, notification_id),
    );

    cx.spawn(async move |cx| {
        let note_for_task = note.clone();
        let vault_for_task = vault_root.clone();
        let config_for_task = config.clone();
        let outcome = cx
            .background_executor()
            .spawn(async move { run_walk(&config_for_task, &vault_for_task, &note_for_task) })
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

/// The blocking walk: load the vault's purposes, reach the model, decide.
fn run_walk(config: &AiConfig, vault_root: &Path, note: &Path) -> anyhow::Result<SortOutcome> {
    let purposes = Purposes::load(vault_root)?;
    let model = RemoteModel::new(config, DECISION_TIMEOUT)?;
    sort_walk(
        &SortRequest {
            root: vault_root,
            vault_root,
            purposes: &purposes,
            note,
        },
        &config.settings,
        &model,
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
