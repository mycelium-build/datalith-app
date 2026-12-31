use std::{path::Path, rc::Rc};

use gpui_kit::component::{
    Sizable as _, WindowExt as _,
    button::Button,
    notification::{Notification, NotificationType},
};
use gpui_kit::{
    App, AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render, SharedString,
    Styled as _, Window, div, rems,
};

use datalith_ai::UndecidedReason;

/// Reactive text body mounted inside a persistent progress notification so counter
/// ticks update in place instead of removing and re-pushing the toast
/// (which replays its slide-in animation on every tick).
pub struct LiveNotificationMessage {
    text: SharedString,
}

impl LiveNotificationMessage {
    #[must_use]
    pub fn new(text: impl Into<SharedString>, cx: &mut App) -> Entity<Self> {
        cx.new(|_| Self { text: text.into() })
    }

    pub fn set_text(entity: &Entity<Self>, text: impl Into<SharedString>, cx: &mut App) {
        let text = text.into();
        entity.update(cx, |state, cx| {
            if state.text != text {
                state.text = text;
                cx.notify();
            }
        });
    }
}

impl Render for LiveNotificationMessage {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .text_sm()
            .line_height(rems(1.25))
            .child(self.text.clone())
    }
}

struct FileDeletion;
struct ThemeDeletion;
struct SortStarted;
struct SortCompleted;
struct BatchSortStatus;
struct BatchSortApplied;
struct VectorSyncStatus;

fn deletion<T>(
    kind: &'static str,
    button_id: &'static str,
    notification_id: u64,
    title: impl Into<SharedString>,
    on_undo: impl Fn(&mut Window, &mut App) + 'static,
) -> Notification
where
    T: Sized + 'static,
{
    let on_undo = Rc::new(on_undo);
    Notification::new()
        .id1::<T>((kind, notification_id))
        .title(title)
        .action(move |_, _, _| {
            let on_undo = Rc::clone(&on_undo);
            Button::new(button_id)
                .small()
                .label("Undo")
                .on_click(move |_, window, cx| {
                    window.remove_notification1::<T>((kind, notification_id), cx);
                    on_undo(window, cx);
                })
        })
        .autohide(true)
}

pub fn file_deletion(
    name: impl Into<SharedString>,
    notification_id: u64,
    on_undo: impl Fn(&mut Window, &mut App) + 'static,
) -> Notification {
    deletion::<FileDeletion>(
        "file-deletion",
        "undo-file-delete",
        notification_id,
        format!("\"{}\" deleted", name.into()),
        on_undo,
    )
}

pub fn remove_file_deletion(notification_id: u64, window: &mut Window, cx: &mut App) {
    window.remove_notification1::<FileDeletion>(("file-deletion", notification_id), cx);
}

pub fn theme_deletion(
    message: impl Into<SharedString>,
    notification_id: u64,
    on_undo: impl Fn(&mut Window, &mut App) + 'static,
) -> Notification {
    deletion::<ThemeDeletion>(
        "theme-deletion",
        "undo-theme-delete",
        notification_id,
        message,
        on_undo,
    )
}

pub fn remove_theme_deletion(notification_id: u64, window: &mut Window, cx: &mut App) {
    window.remove_notification1::<ThemeDeletion>(("theme-deletion", notification_id), cx);
}

fn note_name(note: &Path) -> String {
    note.file_name().map_or_else(
        || note.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

fn folder_name(destination: &Path, vault_root: &Path) -> String {
    let Some(parent) = destination.parent() else {
        return ".".to_string();
    };
    match parent.strip_prefix(vault_root) {
        Ok(relative) if relative.as_os_str().is_empty() => ".".to_string(),
        Ok(relative) => relative.display().to_string(),
        Err(_) => parent.display().to_string(),
    }
}

pub fn sort_started(note: &Path, notification_id: u64) -> Notification {
    Notification::info(format!("Sorting \"{}\"…", note_name(note)))
        .id1::<SortStarted>(("sort-started", notification_id))
        .autohide(false)
}

pub fn remove_sort_started(notification_id: u64, cx: &mut App) {
    if let Some(window) = cx.windows().first().copied()
        && let Err(error) = window.update(cx, |_, window, cx| {
            window.remove_notification1::<SortStarted>(("sort-started", notification_id), cx);
        })
    {
        eprintln!("Failed to remove notification: {error}");
    }
}

pub fn sort_completed(
    note: &Path,
    destination: &Path,
    vault_root: &Path,
    on_undo: impl Fn(&mut Window, &mut App) + 'static,
) -> Notification {
    let on_undo = Rc::new(on_undo);
    let notification_id = rand::random::<u64>();
    Notification::success(format!(
        "Sorted \"{}\" into \"{}\"",
        note_name(note),
        folder_name(destination, vault_root)
    ))
    .id1::<SortCompleted>(("sort-completed", notification_id))
    .action(move |_, _, _| {
        let on_undo = Rc::clone(&on_undo);
        Button::new("undo-sort")
            .small()
            .label("Undo")
            .on_click(move |_, window, cx| {
                window
                    .remove_notification1::<SortCompleted>(("sort-completed", notification_id), cx);
                on_undo(window, cx);
            })
    })
    .autohide(true)
}

pub fn sort_undo_completed(note: &Path) -> Notification {
    Notification::info(format!("Moved \"{}\" back", note_name(note)))
}

pub fn sort_already_in_place(note: &Path) -> Notification {
    Notification::info(format!(
        "\"{}\" already belongs in its folder",
        note_name(note)
    ))
}

pub fn sort_undecided(note: &Path, reason: UndecidedReason) -> Notification {
    let reason = match reason {
        UndecidedReason::LowConfidence => "low confidence",
        UndecidedReason::DepthExceeded => "depth cap reached",
    };
    Notification::warning(format!("Couldn't sort \"{}\": {reason}", note_name(note)))
        .autohide(false)
}

pub fn sort_while_loading() -> Notification {
    Notification::warning("Vault DB still loading, sort unavailable")
}

pub fn sort_failed(note: &Path, error: &anyhow::Error) -> Notification {
    Notification::error(format!("Couldn't sort \"{}\": {error}", note_name(note))).autohide(false)
}

pub fn batch_sort_empty(label: &str) -> Notification {
    Notification::info(format!("No sortable notes found in {label}"))
}

pub fn batch_sort_notification(
    batch_id: u64,
    title: impl Into<SharedString>,
    button_label: &'static str,
    finished: bool,
    on_open: impl Fn(&mut Window, &mut App) + 'static,
) -> Notification {
    let on_open = Rc::new(on_open);
    let base = if finished {
        Notification::success(title)
    } else {
        Notification::info(title)
    };
    base.id1::<BatchSortStatus>(("batch-sort", batch_id))
        .action(move |_, _, _| {
            let on_open = Rc::clone(&on_open);
            Button::new(("batch-sort-open", batch_id))
                .small()
                .label(button_label)
                .on_click(move |_, window, cx| {
                    on_open(window, cx);
                })
        })
        .autohide(false)
}

pub fn push_batch_sort_notification(
    batch_id: u64,
    title: impl Into<SharedString>,
    button_label: &'static str,
    on_open: impl Fn(&mut Window, &mut App) + 'static,
    cx: &mut App,
) -> Entity<LiveNotificationMessage> {
    let message = LiveNotificationMessage::new(title, cx);
    let body = message.clone();
    let on_open = Rc::new(on_open);
    let notification = Notification::new()
        .with_type(NotificationType::Info)
        .id1::<BatchSortStatus>(("batch-sort", batch_id))
        .content(move |_, _, _| body.clone().into_any_element())
        .action(move |_, _, _| {
            let on_open = Rc::clone(&on_open);
            Button::new(("batch-sort-open", batch_id))
                .small()
                .label(button_label)
                .on_click(move |_, window, cx| {
                    on_open(window, cx);
                })
        })
        .autohide(false);
    push_window_notification(cx, notification);
    message
}

pub fn replace_batch_sort_notification(
    batch_id: u64,
    title: impl Into<SharedString>,
    button_label: &'static str,
    finished: bool,
    on_open: impl Fn(&mut Window, &mut App) + 'static,
    cx: &mut App,
) {
    let notification = batch_sort_notification(batch_id, title, button_label, finished, on_open);
    cx.defer(move |cx| {
        if let Some(window) = cx.windows().first().copied()
            && let Err(error) = window.update(cx, |_, window, cx| {
                window.remove_notification1::<BatchSortStatus>(("batch-sort", batch_id), cx);
                window.push_notification(notification, cx);
            })
        {
            eprintln!("Failed to update batch sort notification: {error}");
        }
    });
}

pub fn remove_batch_sort_notification(batch_id: u64, cx: &mut App) {
    cx.defer(move |cx| {
        if let Some(window) = cx.windows().first().copied()
            && let Err(error) = window.update(cx, |_, window, cx| {
                window.remove_notification1::<BatchSortStatus>(("batch-sort", batch_id), cx);
            })
        {
            eprintln!("Failed to remove batch sort notification: {error}");
        }
    });
}

pub fn batch_sort_applied(
    moved: usize,
    failed: usize,
    first_error: Option<&str>,
    on_undo: impl Fn(&mut Window, &mut App) + 'static,
) -> Notification {
    let notification_id = rand::random::<u64>();
    let message = if failed > 0 {
        first_error.map_or_else(
            || format!("Moved {moved} note(s), {failed} failed"),
            |reason| format!("Moved {moved} note(s), {failed} failed, {reason}"),
        )
    } else {
        format!("Moved {moved} note(s)")
    };
    let base = if failed > 0 {
        Notification::warning(message)
    } else {
        Notification::success(message)
    };
    let autohide = failed == 0;
    if moved == 0 {
        return base.autohide(autohide);
    }
    let on_undo = Rc::new(on_undo);
    base.id1::<BatchSortApplied>(("batch-sort-applied", notification_id))
        .action(move |_, _, _| {
            let on_undo = Rc::clone(&on_undo);
            Button::new(("undo-batch-sort", notification_id))
                .small()
                .label("Undo")
                .on_click(move |_, window, cx| {
                    window.remove_notification1::<BatchSortApplied>(
                        ("batch-sort-applied", notification_id),
                        cx,
                    );
                    on_undo(window, cx);
                })
        })
        .autohide(autohide)
}

pub fn batch_sort_undone(
    restored: usize,
    failed: usize,
    first_error: Option<&str>,
) -> Notification {
    if failed > 0 {
        let message = first_error.map_or_else(
            || format!("Moved {restored} note(s) back, {failed} failed"),
            |reason| format!("Moved {restored} note(s) back, {failed} failed, {reason}"),
        );
        Notification::warning(message).autohide(false)
    } else {
        Notification::info(format!("Moved {restored} note(s) back"))
    }
}

pub fn purpose_saved(folder: &Path) -> Notification {
    Notification::success(format!(
        "Purpose set for \"{}\"",
        folder.file_name().map_or_else(
            || folder.display().to_string(),
            |name| name.to_string_lossy().into_owned()
        )
    ))
}

pub fn purpose_save_failed(error: &anyhow::Error) -> Notification {
    Notification::error(format!("Couldn't save purpose: {error}")).autohide(false)
}

/// Push a notification to the first window.
///
/// The push is deferred to the next effect flush:
/// callers run inside window updates (click handlers, render),
/// where the window is borrowed and a direct update fails with "window not found".
pub fn push_window_notification(cx: &mut App, notification: Notification) {
    cx.defer(move |cx| {
        if let Some(window) = cx.windows().first().copied()
            && let Err(error) = window.update(cx, |_, window, cx| {
                window.push_notification(notification, cx);
            })
        {
            eprintln!("Failed to push notification: {error}");
        }
    });
}

pub(super) fn vault_in_use_until_dropped(window: &mut Window, cx: &mut App) -> Entity<()> {
    cx.new(|cx| {
        let id = ("vault-in-use", cx.entity_id());
        window.push_notification(
            Notification::info("Vault in use. Waiting for the other process to finish.")
                .id1::<()>(id)
                .autohide(false),
            cx,
        );
        cx.on_release_in(window, move |(), window, cx| {
            window.remove_notification1::<()>(id, cx);
        })
        .detach();
    })
}

pub fn vault_db_ready() -> Notification {
    Notification::info("Vault DB ready")
}

pub fn vault_db_failed_to_load() -> Notification {
    Notification::error("Vault DB failed to load").autohide(false)
}

pub fn catalog_loading() -> Notification {
    Notification::info("Vault DB loading, some features degraded")
}

pub fn rename_while_loading() -> Notification {
    Notification::warning("Vault DB still loading, rename unavailable")
}

pub fn rename_completed(updated: usize) -> Notification {
    let msg = if updated == 0 {
        "Rename completed".to_string()
    } else {
        format!("Rename completed, {updated} files updated")
    };
    Notification::success(&msg)
}

pub fn rename_completed_partial(updated: usize, total: usize) -> Notification {
    Notification::warning(format!(
        "Rename completed partially, {updated}/{total} files updated",
    ))
    .autohide(false)
}

pub fn rename_failed(error: &anyhow::Error) -> Notification {
    Notification::error(format!("Rename failed: {error}")).autohide(false)
}

pub fn settings_save_failed(action: &str, error: &anyhow::Error) -> Notification {
    Notification::error(format!("Failed to save {action}: {error}")).autohide(false)
}

pub fn ai_config_load_failed(error: &anyhow::Error) -> Notification {
    Notification::error(format!("Failed to load AI config: {error}")).autohide(false)
}

pub fn ai_config_save_failed(error: &anyhow::Error) -> Notification {
    Notification::error(format!("Failed to save AI config: {error}")).autohide(false)
}

pub fn ai_config_keychain_failed(error: &anyhow::Error) -> Notification {
    Notification::error(format!("Failed to update AI config key: {error}")).autohide(false)
}

/// A rejected AI settings change:
/// a name collision, a missing field, or a combination the registry cannot serve.
pub fn ai_settings_change_rejected(message: &str) -> Notification {
    Notification::error(message).autohide(false)
}

pub fn workspace_load_failed(error: &anyhow::Error) -> Notification {
    Notification::error(format!("Failed to load workspace: {error}")).autohide(false)
}

pub fn workspace_save_failed(error: &anyhow::Error) -> Notification {
    Notification::error(format!("Failed to save workspace: {error}")).autohide(false)
}

pub fn documentation_open_failed(error: &anyhow::Error) -> Notification {
    Notification::error(format!("Failed to open documentation: {error}")).autohide(false)
}

pub fn reveal_in_file_manager_failed(target: &Path, error: &anyhow::Error) -> Notification {
    Notification::error(format!(
        "Failed to reveal {} in the file manager: {error}",
        target.display()
    ))
    .autohide(false)
}

pub fn copy_path_failed(target: &Path, error: &anyhow::Error) -> Notification {
    Notification::error(format!(
        "Failed to copy {} to the clipboard: {error}",
        target.display()
    ))
    .autohide(false)
}

pub fn open_url_failed(url: &str, error: &anyhow::Error) -> Notification {
    Notification::error(format!("Failed to open {url}: {error}")).autohide(false)
}

pub fn link_target_not_found(target: &str) -> Notification {
    Notification::error(format!("Link target not found: {target}")).autohide(false)
}

pub fn link_target_while_loading() -> Notification {
    Notification::warning("Vault DB still loading, link unavailable")
}

pub fn link_target_no_vault() -> Notification {
    Notification::error("No vault open, link unavailable").autohide(false)
}

pub fn link_target_catalog_failed() -> Notification {
    Notification::error("Vault DB failed to load, link unavailable").autohide(false)
}

pub fn save_file_failed(path: &Path, error: &anyhow::Error) -> Notification {
    Notification::error(format!("Failed to save {}: {error}", path.display())).autohide(false)
}

pub fn theme_editor_open_failed(error: &anyhow::Error) -> Notification {
    Notification::error(format!("Failed to open theme editor: {error}")).autohide(false)
}

pub fn theme_create_failed(error: &anyhow::Error) -> Notification {
    Notification::error(format!("Failed to create theme: {error}")).autohide(false)
}

pub fn theme_load_failed(theme: &str, error: &anyhow::Error) -> Notification {
    Notification::error(format!("Failed to load the {theme} theme: {error}")).autohide(false)
}

pub fn theme_values_ignored(theme: &str, values: &[String]) -> Notification {
    Notification::warning(format!(
        "Ignored invalid values in the {theme} theme: {}",
        values.join(", ")
    ))
    .autohide(false)
}

pub fn file_restore_failed(error: &anyhow::Error) -> Notification {
    Notification::error(format!("Failed to restore the deleted item: {error}")).autohide(false)
}

pub fn create_file_failed(base_name: &str, error: &anyhow::Error) -> Notification {
    Notification::error(format!("Failed to create {base_name}: {error}")).autohide(false)
}

pub fn theme_fallback(saved: &str, fallback: &str) -> Notification {
    Notification::warning(format!(
        "Saved theme \"{saved}\" is not available, using \"{fallback}\""
    ))
    .autohide(false)
}

pub fn font_load_failed(error: &anyhow::Error) -> Notification {
    Notification::error(format!("Failed to load the bundled Pixeloid font: {error}"))
        .autohide(false)
}

pub fn server_start_failed(port: u16, error: &str) -> Notification {
    Notification::error(format!(
        "Local Server could not start on {}:{port}: {error}",
        crate::server::BIND_HOST
    ))
    .autohide(false)
}

pub fn copy_command_failed(error: &anyhow::Error) -> Notification {
    Notification::error(format!("Failed to copy the command: {error}"))
}

pub fn copy_token_failed(error: &anyhow::Error) -> Notification {
    Notification::error(format!("Failed to copy the server token: {error}"))
}

pub fn deeplink_vault_not_found(vault: &str) -> Notification {
    Notification::error(format!("Deep link failed: unknown vault \"{vault}\"")).autohide(false)
}

pub fn update_up_to_date() -> Notification {
    Notification::info(match crate::channel::Channel::current() {
        crate::channel::Channel::Preview => {
            "Datalith Preview is up to date. No newer release candidate is available."
        }
        crate::channel::Channel::Stable | crate::channel::Channel::Dev => "Datalith is up to date",
    })
}

pub fn update_check_failed() -> Notification {
    Notification::error("Couldn't check for updates")
}

pub fn update_download_failed() -> Notification {
    Notification::error("Couldn't download the update")
}

pub fn push_vector_sync_notification(
    sync_id: u64,
    title: impl Into<SharedString>,
    on_cancel: impl Fn(&mut Window, &mut App) + 'static,
    cx: &mut App,
) -> Entity<LiveNotificationMessage> {
    let message = LiveNotificationMessage::new(title, cx);
    let body = message.clone();
    let on_cancel = Rc::new(on_cancel);
    let notification = Notification::new()
        .with_type(NotificationType::Info)
        .id1::<VectorSyncStatus>(("vector-sync", sync_id))
        .content(move |_, _, _| body.clone().into_any_element())
        .action(move |_, _, _| {
            let on_cancel = Rc::clone(&on_cancel);
            Button::new(("vector-sync-cancel", sync_id))
                .small()
                .label("Cancel")
                .on_click(move |_, window, cx| {
                    on_cancel(window, cx);
                })
        })
        .autohide(false);
    push_window_notification(cx, notification);
    message
}

pub fn remove_vector_sync_notification(sync_id: u64, cx: &mut App) {
    cx.defer(move |cx| {
        if let Some(window) = cx.windows().first().copied()
            && let Err(error) = window.update(cx, |_, window, cx| {
                window.remove_notification1::<VectorSyncStatus>(("vector-sync", sync_id), cx);
            })
        {
            eprintln!("Failed to remove vector sync notification: {error}");
        }
    });
}

pub fn vector_sync_completed(store_id: &str, indexed: usize, chunks: usize) -> Notification {
    Notification::success(format!(
        "Vector DB \"{store_id}\" updated ({indexed} note(s), {chunks} chunk(s))"
    ))
}

pub fn vector_notes_rejected(count: usize) -> Notification {
    Notification::warning(format!(
        "The embedding provider rejected {count} note(s). Edit them or regenerate to try again."
    ))
}

pub fn vector_sync_cancelled(store_id: &str) -> Notification {
    Notification::info(format!("Vector DB \"{store_id}\" indexing cancelled"))
}

pub fn vector_sync_failed(store_id: &str, error: &anyhow::Error) -> Notification {
    Notification::error(format!(
        "Vector DB \"{store_id}\" indexing failed: {error:#}"
    ))
    .autohide(false)
}

pub fn vector_store_deleted(store_id: &str) -> Notification {
    Notification::info(format!("Vector DB \"{store_id}\" deleted"))
}

pub fn vector_store_delete_failed(store_id: &str, error: &anyhow::Error) -> Notification {
    Notification::error(format!(
        "Failed to delete vector DB \"{store_id}\": {error}"
    ))
    .autohide(false)
}
