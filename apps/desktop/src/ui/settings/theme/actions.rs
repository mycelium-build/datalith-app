use gpui_kit::component::WindowExt as _;
use gpui_kit::{App, PathPromptOptions, Window};

use crate::app::{
    AppState,
    themes::{self, DeletedTheme, ThemeLibrary},
};
use crate::ui::notifications;

/// Copy a built-in family into a custom "<name> - Copy" family and edit it.
pub(super) fn customize_bundled(id: u64, window: &mut Window, cx: &mut App) {
    let library = cx.global_mut::<ThemeLibrary>();
    let Some(name) = library.family(id).map(|family| family.name().to_owned()) else {
        return;
    };
    let copy_name = library.suggested_copy_name(&name);
    match library.copy_family(id, &copy_name) {
        Ok(copy) => open_editor(copy, window, cx),
        Err(error) => {
            window.push_notification(notifications::settings_save_failed("theme", &error), cx);
        }
    }
}

pub(super) fn open_editor(id: u64, window: &mut Window, cx: &mut App) {
    if let Some(view) = AppState::view(cx) {
        view.update(cx, |view, cx| view.open_theme_editor_for(id, window, cx));
    }
}

pub(super) fn create_theme(window: &mut Window, cx: &mut App) {
    match cx.global_mut::<ThemeLibrary>().create_family() {
        Ok(id) => open_editor(id, window, cx),
        Err(error) => {
            window.push_notification(notifications::theme_create_failed(&error), cx);
        }
    }
}

/// Refresh the open editor for a family after the library changed it elsewhere.
pub fn refresh_theme_editor(family_id: u64, reload: bool, window: &mut Window, cx: &mut App) {
    let Some(editor) = AppState::view(cx)
        .and_then(|view| view.read(cx).tabs.theme_editor_for(family_id, cx).cloned())
    else {
        return;
    };
    editor.update(cx, |editor, cx| {
        if reload {
            editor.reload_variants(window, cx);
        } else {
            editor.refresh_variants(window, cx);
        }
    });
}

pub(super) fn delete_family(id: u64, window: &mut Window, cx: &mut App) {
    match cx.global_mut::<ThemeLibrary>().delete_family(id) {
        Ok(deleted) => {
            themes::refresh_current(cx);
            show_undo(id, deleted, window, cx);
        }
        Err(error) => {
            window.push_notification(notifications::settings_save_failed("theme", &error), cx);
        }
    }
}

pub fn close_deleted_editor(family_id: u64, window: &Window, cx: &mut App) {
    if cx.global::<ThemeLibrary>().family(family_id).is_some() {
        return;
    }
    // Defer until the editor's current update has released its entity.
    window.defer(cx, move |window, cx| {
        if let Some(view) = AppState::view(cx) {
            view.update(cx, |view, cx| {
                view.close_theme_editor(family_id, window, cx);
            });
        }
    });
}

pub fn show_undo(family_id: u64, deleted: DeletedTheme, window: &mut Window, cx: &mut App) {
    close_deleted_editor(family_id, window, cx);
    let notification_id = rand::random::<u64>();
    let message = deleted.message();
    let deleted = std::rc::Rc::new(std::cell::RefCell::new(Some(deleted)));
    window.push_notification(
        notifications::theme_deletion(message, notification_id, move |window, cx| {
            let pending = deleted.borrow_mut().take();
            if let Some(undo) = pending {
                if let Err(error) = cx.global_mut::<ThemeLibrary>().undo_delete(undo.clone()) {
                    *deleted.borrow_mut() = Some(undo);
                    window.push_notification(
                        notifications::settings_save_failed("theme", &error),
                        cx,
                    );
                } else {
                    themes::refresh_current(cx);
                    refresh_theme_editor(family_id, false, window, cx);
                    notifications::remove_theme_deletion(notification_id, window, cx);
                    cx.refresh_windows();
                }
            }
        }),
        cx,
    );
}

pub(super) fn import_theme(cx: &App) {
    let receiver = cx.prompt_for_paths(PathPromptOptions {
        files: true,
        directories: false,
        multiple: false,
        prompt: Some("Import theme".into()),
    });
    cx.spawn(async move |cx| {
        if let Ok(Ok(Some(paths))) = receiver.await
            && let Some(path) = paths.first()
        {
            let path = path.clone();
            cx.update(|cx| {
                if let Err(error) = cx.global_mut::<ThemeLibrary>().import(&path) {
                    notifications::push_window_notification(
                        cx,
                        notifications::settings_save_failed("theme import", &error),
                    );
                }
            });
        }
    })
    .detach();
}

pub(super) fn export_family(id: u64, cx: &App) {
    let Some(name) = cx
        .global::<ThemeLibrary>()
        .family(id)
        .map(|family| family.name().to_owned())
    else {
        return;
    };
    let receiver = cx.prompt_for_new_path(
        &std::env::current_dir().unwrap_or_default(),
        Some(&format!("{name}.json")),
    );
    cx.spawn(async move |cx| {
        if let Ok(Ok(Some(path))) = receiver.await {
            cx.update(|cx| {
                if let Err(error) = cx.global_mut::<ThemeLibrary>().export(id, &path) {
                    notifications::push_window_notification(
                        cx,
                        notifications::settings_save_failed("theme export", &error),
                    );
                }
            });
        }
    })
    .detach();
}
