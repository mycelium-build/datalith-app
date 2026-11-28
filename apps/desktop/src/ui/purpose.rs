//! The folder-purpose dialog: describe what belongs in a folder.

use std::path::{Path, PathBuf};

use gpui_kit::base::{FocusTrapElement as _, actions::Cancel};
use gpui_kit::component::{
    ActiveTheme, IconName, Sizable, WindowExt as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    input::{Textarea, TextareaState},
    v_flex,
};
use gpui_kit::{
    AnyElement, AppContext, Context, Entity, FocusHandle, Focusable, InteractiveElement,
    IntoElement, ParentElement, StatefulInteractiveElement, Styled, Window, div, px, rems,
};

use datalith_ai::Purposes;

use super::{DatalithView, modal, notifications};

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
        let focus_handle = edit.focus_handle.clone();
        modal::backdrop("purpose-backdrop", cx, Self::close_purpose_edit)
            .p(px(32.))
            .bg(cx.theme().overlay)
            .on_click(cx.listener(|view: &mut Self, _, window, cx| {
                view.close_purpose_edit(window, cx);
                cx.notify();
            }))
            .child(
                modal::panel("purpose-panel", cx)
                    .w(rems(40.))
                    .max_w_full()
                    .track_focus(&focus_handle)
                    .on_action(cx.listener(|view: &mut Self, _: &Cancel, window, cx| {
                        view.close_purpose_edit(window, cx);
                        cx.notify();
                    }))
                    .child(
                        v_flex()
                            .w_full()
                            .p_4()
                            .gap_3()
                            .child(
                                h_flex()
                                    .w_full()
                                    .justify_between()
                                    .items_center()
                                    .child(div().text_sm().child("Set purpose"))
                                    .child(
                                        Button::new("close-purpose")
                                            .ghost()
                                            .small()
                                            .icon(IconName::Close)
                                            .accessibility_label("Close")
                                            .on_click(cx.listener(
                                                |view: &mut Self, _, window, cx| {
                                                    view.close_purpose_edit(window, cx);
                                                    cx.notify();
                                                },
                                            )),
                                    ),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(folder_label(&edit.folder)),
                            )
                            .child(Textarea::new(&edit.textarea).h(rems(8.)))
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(
                                        "What belongs in this folder. Leave empty to remove it.",
                                    ),
                            )
                            .child(
                                h_flex()
                                    .w_full()
                                    .justify_end()
                                    .gap_2()
                                    .child(
                                        Button::new("cancel-purpose")
                                            .ghost()
                                            .small()
                                            .label("Cancel")
                                            .on_click(cx.listener(
                                                |view: &mut Self, _, window, cx| {
                                                    view.close_purpose_edit(window, cx);
                                                    cx.notify();
                                                },
                                            )),
                                    )
                                    .child(
                                        Button::new("save-purpose")
                                            .primary()
                                            .small()
                                            .label("Save")
                                            .on_click(cx.listener(
                                                |view: &mut Self, _, window, cx| {
                                                    view.save_purpose(window, cx);
                                                },
                                            )),
                                    ),
                            ),
                    )
                    .focus_trap("purpose-focus", &focus_handle),
            )
            .into_any_element()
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
