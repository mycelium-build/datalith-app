//! Vault folder sorting rules dialog inside AI settings:
//! add inbox folders, add excluded folders, and add/edit folder purposes.

mod suggestions;

use std::path::{Path, PathBuf};

use gpui_kit::component::{
    Sizable, WindowExt as _,
    checkbox::Checkbox,
    input::{InputState, Textarea, TextareaState},
    v_flex,
};
use gpui_kit::{
    AnyElement, AppContext, Context, Entity, FocusHandle, Focusable, ParentElement, Styled,
    Subscription, Window, rems,
};

use datalith_ai::Purposes;
use datalith_ui::modal::Dialog;
use datalith_vault::source;

use self::suggestions::{FolderSuggestions, folder_input_with_suggestions, subscribe_folder_input};
use super::SortingSettingsState;
use crate::ui::DatalithView;
use crate::ui::notifications;
use crate::ui::settings::SettingsView;
use crate::ui::settings::form::{field, hint};

/// Maximum folder nesting collected for folder suggestions.
const MAX_PICKER_DEPTH: usize = 8;

/// Dialog width in rems (matches `p_4` horizontal padding so the input is `38rem` wide).
const DIALOG_WIDTH_REMS: f32 = 40.0;

/// Which folder rule dialog to open in Sorting settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum FolderTarget {
    /// Pick a vault folder to mark as an inbox.
    AddInbox,
    /// Pick a vault folder to exclude from sort destinations.
    AddExclude,
    /// Pick a vault folder and add a purpose (plus optional flags).
    NewPurpose,
    /// Edit an existing folder's purpose and flags.
    EditPurpose(String),
}

/// The open vault-folder edit dialog inside Sorting settings.
pub(super) struct FolderEdit {
    target: FolderTarget,
    vault_root: PathBuf,
    folder: Entity<InputState>,
    suggestions: FolderSuggestions,
    purpose: Option<Entity<TextareaState>>,
    exclude: bool,
    inbox: bool,
    focus_handle: FocusHandle,
    _folder_subscription: Subscription,
}

impl SortingSettingsState {
    /// Build the pending folder-rule dialog when triggered from Sorting settings.
    pub(super) fn ensure_folder_edit(
        &mut self,
        vault_root: Option<&Path>,
        window: &mut Window,
        cx: &mut Context<DatalithView>,
    ) {
        let Some(target) = self.folder_edit_target.clone() else {
            self.folder_edit = None;
            return;
        };
        if self.folder_edit.is_some() {
            return;
        }
        let Some(vault_root) = vault_root.map(Path::to_path_buf) else {
            self.folder_edit_target = None;
            return;
        };
        let purposes = match Purposes::load(&vault_root) {
            Ok(purposes) => purposes,
            Err(error) => {
                self.folder_edit_target = None;
                window.push_notification(notifications::purpose_save_failed(&error), cx);
                return;
            }
        };
        let available_folders = vault_folders(&vault_root);
        let (initial_folder, initial_text, exclude, inbox, needs_textarea) = match &target {
            FolderTarget::AddInbox => (String::new(), None, false, true, false),
            FolderTarget::AddExclude => (String::new(), None, true, false, false),
            FolderTarget::NewPurpose => (String::new(), None, false, false, true),
            FolderTarget::EditPurpose(path) => {
                let entry = purposes.entry(path);
                (
                    path.clone(),
                    entry.and_then(|e| (!e.text.is_empty()).then(|| e.text.clone())),
                    entry.is_some_and(|e| e.exclude),
                    entry.is_some_and(|e| e.inbox),
                    true,
                )
            }
        };
        let is_edit_purpose = matches!(target, FolderTarget::EditPurpose(_));
        let folder = cx.new(|cx| {
            let state = InputState::new(window, cx).placeholder("Type a folder path");
            if initial_folder.is_empty() {
                state
            } else {
                state.default_value(initial_folder)
            }
        });
        let folder_subscription = subscribe_folder_input(&folder, window, cx);
        let purpose = needs_textarea.then(|| {
            cx.new(|cx| {
                let state =
                    TextareaState::new(window, cx).placeholder("What belongs in this folder");
                match initial_text {
                    Some(text) => state.default_value(text),
                    None => state,
                }
            })
        });
        let focus_handle = cx.focus_handle();
        if is_edit_purpose && let Some(textarea) = &purpose {
            textarea.read(cx).focus_handle(cx).focus(window, cx);
        } else {
            folder.read(cx).focus_handle(cx).focus(window, cx);
        }
        self.folder_edit = Some(FolderEdit {
            target,
            vault_root,
            folder,
            suggestions: FolderSuggestions::new(available_folders),
            purpose,
            exclude,
            inbox,
            focus_handle,
            _folder_subscription: folder_subscription,
        });
        cx.notify();
    }

    /// Persist the edited folder rule to `.datalith/folders.toml`.
    pub(super) fn save_folder_edit(&mut self, window: &mut Window, cx: &mut Context<DatalithView>) {
        let Some(edit) = self.folder_edit.as_ref() else {
            return;
        };
        let folder = edit.folder.read(cx).value().trim().to_string();
        if folder.is_empty() {
            window.push_notification(
                notifications::ai_settings_change_rejected("Enter a folder path first."),
                cx,
            );
            return;
        }
        let key = match canonical_folder_key(&edit.vault_root, &folder) {
            Ok(key) => key,
            Err(error) => {
                window.push_notification(
                    notifications::ai_settings_change_rejected(&error.to_string()),
                    cx,
                );
                return;
            }
        };
        if !matches!(edit.target, FolderTarget::EditPurpose(_))
            && key != "."
            && !source::is_dir(&edit.vault_root.join(&key))
        {
            window.push_notification(
                notifications::ai_settings_change_rejected(&format!(
                    "Folder \"{key}\" does not exist in this vault."
                )),
                cx,
            );
            return;
        }
        let result = match &edit.target {
            FolderTarget::AddInbox => Purposes::set_inbox(&edit.vault_root, &key, true),
            FolderTarget::AddExclude => Purposes::set_excluded(&edit.vault_root, &key, true),
            FolderTarget::NewPurpose | FolderTarget::EditPurpose(_) => {
                let text = edit
                    .purpose
                    .as_ref()
                    .map_or_default(|textarea| textarea.read(cx).value().to_string());
                Purposes::set_entry(&edit.vault_root, &key, &text, edit.exclude, edit.inbox)
            }
        };
        if let Err(error) = result {
            window.push_notification(notifications::purpose_save_failed(&error), cx);
            return;
        }
        SettingsView::invalidate_purposes_cache();
        self.folder_edit = None;
        self.folder_edit_target = None;
        cx.notify();
    }

    /// Close the folder rule dialog without saving.
    pub(super) fn close_folder_edit(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<DatalithView>,
    ) {
        self.folder_edit = None;
        self.folder_edit_target = None;
        cx.notify();
    }

    /// Remove a folder's `inbox` flag.
    pub(super) fn remove_inbox_folder(
        vault_root: &Path,
        folder: &str,
        window: &mut Window,
        cx: &mut Context<DatalithView>,
    ) {
        if let Err(error) = Purposes::set_inbox(vault_root, folder, false) {
            window.push_notification(notifications::purpose_save_failed(&error), cx);
            return;
        }
        SettingsView::invalidate_purposes_cache();
        cx.notify();
    }

    /// Remove a folder's `exclude` flag.
    pub(super) fn remove_excluded_folder(
        vault_root: &Path,
        folder: &str,
        window: &mut Window,
        cx: &mut Context<DatalithView>,
    ) {
        if let Err(error) = Purposes::set_excluded(vault_root, folder, false) {
            window.push_notification(notifications::purpose_save_failed(&error), cx);
            return;
        }
        SettingsView::invalidate_purposes_cache();
        cx.notify();
    }

    /// Remove a folder's purpose text (keeping any `exclude` / `inbox` flags).
    pub(super) fn delete_folder_purpose(
        vault_root: &Path,
        folder: &str,
        window: &mut Window,
        cx: &mut Context<DatalithView>,
    ) {
        if let Err(error) = Purposes::remove(vault_root, folder) {
            window.push_notification(notifications::purpose_save_failed(&error), cx);
            return;
        }
        SettingsView::invalidate_purposes_cache();
        cx.notify();
    }
}

/// Render the vault-folder edit dialog.
pub(super) fn render_folder_edit(edit: &FolderEdit, cx: &Context<DatalithView>) -> AnyElement {
    let title = match &edit.target {
        FolderTarget::AddInbox => "Add inbox folder",
        FolderTarget::AddExclude => "Add excluded folder",
        FolderTarget::NewPurpose => "Add folder purpose",
        FolderTarget::EditPurpose(_) => "Edit folder purpose",
    };
    let is_edit_purpose = matches!(edit.target, FolderTarget::EditPurpose(_));
    let exclude = edit.exclude;
    let inbox = edit.inbox;

    let mut dialog = Dialog::new(
        "ai-folder-rule",
        &edit.focus_handle,
        |view: &mut DatalithView, window, cx| view.settings.sorting.close_folder_edit(window, cx),
    )
    .title(title)
    .w(rems(DIALOG_WIDTH_REMS))
    .child(field("Folder"))
    .child(folder_input_with_suggestions(edit, is_edit_purpose, cx));

    if matches!(edit.target, FolderTarget::AddInbox) {
        dialog = dialog.child(hint(
            "Notes inside inbox folders are sorted out by \"Sort inbox notes\", never sorted into.",
            cx,
        ));
    } else if matches!(edit.target, FolderTarget::AddExclude) {
        dialog = dialog.child(hint(
            "Excluded folders and their subfolders are never offered as sort destinations.",
            cx,
        ));
    }

    if let Some(textarea) = edit.purpose.as_ref() {
        dialog = dialog
            .child(field("Purpose"))
            .child(Textarea::new(textarea).h(rems(7.)))
            .child(hint(
                "Describe what belongs in this folder. Leave empty to clear the purpose.",
                cx,
            ))
            .child(
                v_flex()
                    .gap_2()
                    .pt_1()
                    .child(
                        Checkbox::new("ai-folder-exclude")
                            .small()
                            .checked(exclude)
                            .label("Exclude from AI sorting")
                            .on_click(cx.listener(|view, checked: &bool, _, cx| {
                                if let Some(edit) = view.settings.sorting.folder_edit.as_mut() {
                                    edit.exclude = *checked;
                                }
                                cx.notify();
                            })),
                    )
                    .child(
                        Checkbox::new("ai-folder-inbox")
                            .small()
                            .checked(inbox)
                            .label("Treat as inbox folder")
                            .on_click(cx.listener(|view, checked: &bool, _, cx| {
                                if let Some(edit) = view.settings.sorting.folder_edit.as_mut() {
                                    edit.inbox = *checked;
                                }
                                cx.notify();
                            })),
                    ),
            );
    }

    dialog
        .save(|view: &mut DatalithView, window, cx| {
            view.settings.sorting.save_folder_edit(window, cx);
        })
        .render(cx)
}

/// Normalizes a typed folder rule into a canonical vault-relative key (`"."` for the root),
/// rejecting paths that resolve outside `vault_root`.
fn canonical_folder_key(vault_root: &Path, raw: &str) -> anyhow::Result<String> {
    let normalized_input = raw.replace('\\', "/");
    let candidate = vault_root.join(&normalized_input);
    datalith_vault::path::visible_relative_path(vault_root, &candidate)?;
    let key = datalith_vault::path::path_to_vault_relative(
        datalith_vault::path::normalized_path(&candidate),
        datalith_vault::path::normalized_path(vault_root),
    )
    .map_err(|_| anyhow::anyhow!("Folder \"{raw}\" is outside this vault."))?
    .unwrap_or_else(|| ".".to_string());
    Ok(key)
}

/// All non-hidden folders inside `vault_root`, sorted by vault-relative `/` path.
fn vault_folders(vault_root: &Path) -> Vec<String> {
    let mut out = Vec::new();
    collect_folders(vault_root, vault_root, MAX_PICKER_DEPTH, &mut out);
    out.sort();
    out
}

fn collect_folders(dir: &Path, vault_root: &Path, remaining_depth: usize, out: &mut Vec<String>) {
    if remaining_depth == 0 {
        return;
    }
    let Ok(entries) = source::read_dir(dir) else {
        return;
    };
    for path in entries {
        if !source::is_dir(&path) {
            continue;
        }
        if let Ok(Some(rel)) = datalith_vault::path::path_to_vault_relative(
            datalith_vault::path::normalized_path(&path),
            datalith_vault::path::normalized_path(vault_root),
        ) {
            out.push(rel);
        }
        collect_folders(&path, vault_root, remaining_depth.saturating_sub(1), out);
    }
}

#[cfg(test)]
mod tests {
    use super::canonical_folder_key;

    #[test]
    fn canonical_folder_key_normalizes_and_rejects_outside_paths() {
        let root = std::env::temp_dir().join(format!(
            "datalith-folder-key-{:032x}",
            rand::random::<u128>()
        ));
        std::fs::create_dir_all(root.join("Notes/Sub")).unwrap();

        assert_eq!(canonical_folder_key(&root, "Notes/").unwrap(), "Notes");
        assert_eq!(
            canonical_folder_key(&root, "./Notes/Sub/").unwrap(),
            "Notes/Sub"
        );
        assert_eq!(
            canonical_folder_key(&root, "Notes\\Sub").unwrap(),
            "Notes/Sub"
        );
        assert_eq!(canonical_folder_key(&root, ".").unwrap(), ".");
        assert!(canonical_folder_key(&root, "/tmp").is_err());
        assert!(canonical_folder_key(&root, "../outside").is_err());

        let _ = std::fs::remove_dir_all(root);
    }
}
