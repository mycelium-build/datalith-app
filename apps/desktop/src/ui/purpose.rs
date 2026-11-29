//! The folder-purpose dialog: describe what belongs in a folder.

use std::path::{Path, PathBuf};

use gpui_kit::component::{
    ActiveTheme, WindowExt as _,
    input::{Textarea, TextareaState},
};
use gpui_kit::{
    AnyElement, AppContext, Context, Entity, FocusHandle, Focusable, IntoElement, ParentElement,
    Styled, Window, div, rems,
};

use datalith_ai::Purposes;
use datalith_ui::modal::Dialog;

use super::{DatalithView, notifications};

/// The open purpose dialog.
pub struct PurposeEdit {
    /// The folder whose purpose is being edited.
    folder: PathBuf,
    /// The multi-line editor holding the purpose text.
    textarea: Entity<TextareaState>,
    /// Focus scope of the dialog panel.
    focus_handle: FocusHandle,
}

impl DatalithView {
    /// Build the dialog when a folder is pending.
    /// The action handler has no window, so the editor is created during render, like the rename flow.
    pub(crate) fn ensure_purpose_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(folder) = self.purpose_target.clone() else {
            self.purpose_edit = None;
            return;
        };
        if self.purpose_edit.is_some() {
            return;
        }
        let Some(root) = self.root_path.clone() else {
            self.purpose_target = None;
            return;
        };
        let current = Purposes::load(&root).ok().and_then(|purposes| {
            purposes
                .text(&purpose_key(&folder, &root))
                .map(str::to_string)
        });
        let textarea = cx.new(|cx| {
            let state = TextareaState::new(window, cx).placeholder("What belongs in this folder");
            match current {
                Some(text) => state.default_value(text),
                None => state,
            }
        });
        let focus_handle = cx.focus_handle();
        textarea.read(cx).focus_handle(cx).focus(window, cx);
        self.purpose_edit = Some(PurposeEdit {
            folder,
            textarea,
            focus_handle,
        });
        cx.notify();
    }

    /// Write the edited purpose to the store. Empty text removes the purpose.
    pub(crate) fn save_purpose(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(edit) = self.purpose_edit.take() else {
            return;
        };
        self.purpose_target = None;
        let Some(root) = self.root_path.clone() else {
            return;
        };
        let key = purpose_key(&edit.folder, &root);
        let text = edit.textarea.read(cx).value().to_string();
        let notification = match Purposes::set(&root, &key, &text) {
            Ok(()) => notifications::purpose_saved(&edit.folder),
            Err(error) => notifications::purpose_save_failed(&error),
        };
        window.push_notification(notification, cx);
        cx.notify();
    }

    /// Close the dialog without saving.
    pub(crate) fn close_purpose_edit(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {
        self.purpose_edit = None;
        self.purpose_target = None;
    }

    /// The dialog overlay, shown while a purpose edit is open.
    pub(crate) fn render_purpose_overlay(&self, cx: &Context<Self>) -> AnyElement {
        let Some(edit) = &self.purpose_edit else {
            return div().into_any_element();
        };
        Dialog::new(
            "purpose",
            &edit.focus_handle,
            |view: &mut Self, window, cx| view.close_purpose_edit(window, cx),
        )
        .title("Set purpose")
        .subtitle(folder_label(&edit.folder))
        .w(rems(40.))
        .child(Textarea::new(&edit.textarea).h(rems(8.)))
        .child(
            div()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child("What belongs in this folder. Leave empty to remove it."),
        )
        .save(|view: &mut Self, window, cx| view.save_purpose(window, cx))
        .render(cx)
    }
}

/// The folder's key in the purposes store, relative to the vault root.
fn purpose_key(folder: &Path, vault_root: &Path) -> String {
    let folder = folder
        .canonicalize()
        .unwrap_or_else(|_| folder.to_path_buf());
    let root = vault_root
        .canonicalize()
        .unwrap_or_else(|_| vault_root.to_path_buf());
    folder.strip_prefix(&root).map_or_else(
        |_| folder.display().to_string(),
        |relative| {
            let text = relative.display().to_string();
            if text.is_empty() {
                ".".to_string()
            } else {
                text
            }
        },
    )
}

/// The folder's name, for the dialog subtitle.
fn folder_label(folder: &Path) -> String {
    folder.file_name().map_or_else(
        || folder.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}
