//! The folder-purpose dialog: describe what belongs in a folder and set sorting flags.

use std::path::{Path, PathBuf};

use gpui_kit::component::{
    ActiveTheme, Sizable as _, WindowExt as _,
    checkbox::Checkbox,
    input::{Textarea, TextareaState},
    v_flex,
};
use gpui_kit::{
    AnyElement, AppContext, Context, Entity, FocusHandle, Focusable, IntoElement, ParentElement,
    Styled, Window, div, rems,
};

use datalith_ai::Purposes;
use datalith_ui::modal::Dialog;

use crate::ui::{DatalithView, notifications};

/// The open purpose dialog.
pub struct PurposeEdit {
    /// The folder whose rules are being edited.
    folder: PathBuf,
    /// The multi-line editor holding the purpose text.
    textarea: Entity<TextareaState>,
    /// Whether the folder and its subtree are excluded as sort destinations.
    exclude: bool,
    /// Whether the folder is treated as an inbox (notes sorted out, never into it).
    inbox: bool,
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
        let entry = Purposes::load(&root).ok().and_then(|purposes| {
            datalith_vault::path::path_to_vault_relative(
                datalith_vault::path::normalized_path(&folder),
                datalith_vault::path::normalized_path(&root),
            )
            .ok()
            .map(|relative| relative.unwrap_or_else(|| ".".to_string()))
            .and_then(|key| purposes.entry(&key).cloned())
        });
        let (current_text, exclude, inbox) = entry.map_or((None, false, false), |entry| {
            let text = (!entry.text.is_empty()).then_some(entry.text);
            (text, entry.exclude, entry.inbox)
        });
        let textarea = cx.new(|cx| {
            let state = TextareaState::new(window, cx).placeholder("What belongs in this folder");
            match current_text {
                Some(text) => state.default_value(text),
                None => state,
            }
        });
        let focus_handle = cx.focus_handle();
        textarea.read(cx).focus_handle(cx).focus(window, cx);
        self.purpose_edit = Some(PurposeEdit {
            folder,
            textarea,
            exclude,
            inbox,
            focus_handle,
        });
        cx.notify();
    }

    /// Write the edited purpose and flags to the store. Empty text with no flags removes the entry.
    pub(crate) fn save_purpose(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(edit) = self.purpose_edit.take() else {
            return;
        };
        self.purpose_target = None;
        let Some(root) = self.root_path.clone() else {
            return;
        };
        let text = edit.textarea.read(cx).value().to_string();
        let notification = match datalith_vault::path::path_to_vault_relative(
            datalith_vault::path::normalized_path(&edit.folder),
            datalith_vault::path::normalized_path(&root),
        )
        .map(|relative| relative.unwrap_or_else(|| ".".to_string()))
        .and_then(|key| Purposes::set_entry(&root, &key, &text, edit.exclude, edit.inbox))
        {
            Ok(()) => {
                crate::ui::settings::SettingsView::invalidate_purposes_cache();
                notifications::purpose_saved(&edit.folder)
            }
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
        let exclude = edit.exclude;
        let inbox = edit.inbox;
        Dialog::new(
            "purpose",
            &edit.focus_handle,
            |view: &mut Self, window, cx| view.close_purpose_edit(window, cx),
        )
        .title("Folder sorting rules")
        .subtitle(folder_label(&edit.folder))
        .w(rems(40.))
        .child(Textarea::new(&edit.textarea).h(rems(8.)))
        .child(
            div()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child("Describe what belongs in this folder. Leave empty to remove the purpose."),
        )
        .child(
            v_flex()
                .gap_2()
                .pt_1()
                .child(
                    Checkbox::new("purpose-exclude")
                        .small()
                        .checked(exclude)
                        .label("Exclude from AI sorting")
                        .on_click(cx.listener(|view, checked: &bool, _, cx| {
                            if let Some(edit) = view.purpose_edit.as_mut() {
                                edit.exclude = *checked;
                            }
                            cx.notify();
                        })),
                )
                .child(
                    Checkbox::new("purpose-inbox")
                        .small()
                        .checked(inbox)
                        .label("Treat as inbox folder")
                        .on_click(cx.listener(|view, checked: &bool, _, cx| {
                            if let Some(edit) = view.purpose_edit.as_mut() {
                                edit.inbox = *checked;
                            }
                            cx.notify();
                        })),
                ),
        )
        .save(|view: &mut Self, window, cx| view.save_purpose(window, cx))
        .render(cx)
    }
}

/// The folder's name, for the dialog subtitle.
fn folder_label(folder: &Path) -> String {
    folder.file_name().map_or_else(
        || folder.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}
