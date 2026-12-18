//! Vault folder sorting rules dialog inside AI settings:
//! add inbox folders, add excluded folders, and add/edit folder purposes.

use std::ops::Range;
use std::path::{Path, PathBuf};

use gpui_kit::base::actions::Cancel;
use gpui_kit::component::{
    ActiveTheme as _, Icon, IconName, Sizable, WindowExt as _,
    checkbox::Checkbox,
    h_flex,
    input::{Input, InputEvent, InputState, Textarea, TextareaState},
    v_flex,
};
use gpui_kit::{
    Anchor, AnyElement, AppContext, Context, Entity, FocusHandle, Focusable, HighlightStyle,
    InteractiveElement as _, IntoElement, KeyDownEvent, MouseButton, ParentElement, SharedString,
    Styled, StyledText, Subscription, Window, anchored, deferred, div, prelude::FluentBuilder as _,
    px, rems,
};

use datalith_ai::Purposes;
use datalith_ui::modal::Dialog;
use datalith_vault::source;

use super::dialog::{field, hint};
use crate::ui::DatalithView;
use crate::ui::notifications;
use crate::ui::settings::SettingsView;

/// Maximum folder nesting collected for folder suggestions.
const MAX_PICKER_DEPTH: usize = 8;

/// Minimum characters typed before opening the folder suggest window.
const MIN_SUGGEST_CHARS: usize = 3;

/// Maximum ranked folder suggestions kept for one query.
const MAX_SUGGESTIONS: usize = 16;

/// Maximum rows shown at once inside the suggest window.
const MAX_VISIBLE_SUGGESTIONS: usize = 6;

/// Dialog width in rems (matches `p_4` horizontal padding so the input is `38rem` wide).
const DIALOG_WIDTH_REMS: f32 = 40.0;
const SUGGEST_WIDTH_REMS: f32 = 38.0;

/// Which folder rule dialog to open in AI settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::ui::settings) enum FolderTarget {
    /// Pick a vault folder to mark as an inbox.
    AddInbox,
    /// Pick a vault folder to exclude from sort destinations.
    AddExclude,
    /// Pick a vault folder and add a purpose (plus optional flags).
    NewPurpose,
    /// Edit an existing folder's purpose and flags.
    EditPurpose(String),
}

/// Autocomplete suggestion state for the folder input.
struct FolderSuggestions {
    available: Vec<String>,
    items: Vec<String>,
    selected: usize,
    open: bool,
    suppress_next_change: bool,
}

impl FolderSuggestions {
    const fn new(available: Vec<String>) -> Self {
        Self {
            available,
            items: Vec::new(),
            selected: 0,
            open: false,
            suppress_next_change: false,
        }
    }

    fn refresh(&mut self, raw_query: &str) {
        let query = raw_query.trim();
        if query.chars().count() < MIN_SUGGEST_CHARS {
            self.close();
            return;
        }
        let matches = match_folders(&self.available, query);
        if matches.is_empty() {
            self.close();
            return;
        }
        let previous = self.items.get(self.selected).cloned();
        self.selected = previous
            .and_then(|item| matches.iter().position(|candidate| candidate == &item))
            .unwrap_or(0);
        self.items = matches;
        self.open = true;
    }

    fn close(&mut self) {
        self.open = false;
        self.items.clear();
        self.selected = 0;
    }

    fn move_selection(&mut self, delta: isize) -> bool {
        if !self.open || self.items.is_empty() {
            return false;
        }
        let len = self.items.len();
        self.selected = if delta < 0 {
            self.selected
                .checked_sub(1)
                .unwrap_or_else(|| len.saturating_sub(1))
        } else {
            self.selected
                .saturating_add(1)
                .checked_rem(len)
                .unwrap_or(0)
        };
        true
    }

    fn accept(&mut self, index: usize) -> Option<String> {
        let chosen = self.items.get(index)?.clone();
        self.suppress_next_change = true;
        self.close();
        Some(chosen)
    }
}

/// The open vault-folder edit dialog inside AI settings.
pub(in crate::ui::settings) struct FolderEdit {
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

impl SettingsView {
    /// Build the pending folder-rule dialog when triggered from AI settings.
    pub(crate) fn ensure_folder_edit(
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
        Self::invalidate_purposes_cache();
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
        Self::invalidate_purposes_cache();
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
        Self::invalidate_purposes_cache();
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
        Self::invalidate_purposes_cache();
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
        |view: &mut DatalithView, window, cx| view.settings.close_folder_edit(window, cx),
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
                                if let Some(edit) = view.settings.folder_edit.as_mut() {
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
                                if let Some(edit) = view.settings.folder_edit.as_mut() {
                                    edit.inbox = *checked;
                                }
                                cx.notify();
                            })),
                    ),
            );
    }

    dialog
        .save(|view: &mut DatalithView, window, cx| {
            view.settings.save_folder_edit(window, cx);
        })
        .render(cx)
}

fn subscribe_folder_input(
    folder: &Entity<InputState>,
    window: &Window,
    cx: &mut Context<DatalithView>,
) -> Subscription {
    cx.subscribe_in(
        folder,
        window,
        |view: &mut DatalithView,
         input: &Entity<InputState>,
         event: &InputEvent,
         window: &mut Window,
         cx: &mut Context<DatalithView>| match event {
            InputEvent::Change => {
                let Some(edit) = view.settings.folder_edit.as_mut() else {
                    return;
                };
                if edit.suggestions.suppress_next_change {
                    edit.suggestions.suppress_next_change = false;
                    return;
                }
                if matches!(edit.target, FolderTarget::EditPurpose(_)) {
                    return;
                }
                let query = input.read(cx).value();
                edit.suggestions.refresh(&query);
                cx.notify();
            }
            InputEvent::PressEnter { .. } => {
                let accepted = view.settings.folder_edit.as_mut().and_then(|edit| {
                    if !edit.suggestions.open {
                        return None;
                    }
                    edit.suggestions.accept(edit.suggestions.selected)
                });
                if let Some(chosen) = accepted {
                    input.update(cx, |state, cx| {
                        state.set_value(chosen, window, cx);
                    });
                    cx.notify();
                }
            }
            InputEvent::Blur => {
                if let Some(edit) = view.settings.folder_edit.as_mut()
                    && edit.suggestions.open
                {
                    edit.suggestions.close();
                    cx.notify();
                }
            }
            InputEvent::Focus => {}
        },
    )
}

fn folder_input_with_suggestions(
    edit: &FolderEdit,
    locked: bool,
    cx: &Context<DatalithView>,
) -> impl IntoElement {
    let show_suggestions = !locked && edit.suggestions.open && !edit.suggestions.items.is_empty();
    let query = edit.folder.read(cx).value();

    v_flex()
        .w_full()
        .capture_action(cx.listener(|view, _: &Cancel, _, cx| {
            if let Some(edit) = view.settings.folder_edit.as_mut()
                && edit.suggestions.open
            {
                edit.suggestions.close();
                cx.stop_propagation();
                cx.notify();
            }
        }))
        .on_key_down(cx.listener(|view, event: &KeyDownEvent, _, cx| {
            let Some(edit) = view.settings.folder_edit.as_mut() else {
                return;
            };
            let moved = match event.keystroke.key.as_str() {
                "up" => edit.suggestions.move_selection(-1),
                "down" => edit.suggestions.move_selection(1),
                _ => false,
            };
            if moved {
                cx.stop_propagation();
                cx.notify();
            }
        }))
        .child(Input::new(&edit.folder).small().disabled(locked))
        .when(show_suggestions, |this| {
            this.child(
                div().relative().w_full().h_0().child(
                    deferred(
                        anchored()
                            .anchor(Anchor::TopLeft)
                            .snap_to_window_with_margin(px(8.))
                            .child(
                                div()
                                    .pt_1()
                                    .w(rems(SUGGEST_WIDTH_REMS))
                                    .child(render_suggest_popup(&edit.suggestions, &query, cx)),
                            ),
                    )
                    .with_priority(1),
                ),
            )
        })
}

fn render_suggest_popup(
    suggestions: &FolderSuggestions,
    query: &str,
    cx: &Context<DatalithView>,
) -> impl IntoElement {
    let theme = cx.theme();
    let popover_background = theme.popover;
    let foreground = theme.foreground;
    let muted = theme.muted_foreground;
    let border = theme.border;
    let selected_background = theme.accent.opacity(0.25);
    let hover_background = theme.accent.opacity(0.10);
    let highlight_color = theme.primary;
    let radius = theme.radius;

    let visible = visible_range(suggestions.items.len(), suggestions.selected);
    let mut rows = Vec::with_capacity(visible.len());
    for index in visible {
        let Some(folder) = suggestions.items.get(index) else {
            continue;
        };
        let selected = index == suggestions.selected;
        let highlights = highlight_in(folder, query)
            .map_or_default(|range| vec![(range, highlight_style(highlight_color))]);
        let folder_id = SharedString::from(format!("ai-folder-suggest-{folder}"));
        let folder_label = folder.clone();
        rows.push(
            h_flex()
                .id(folder_id)
                .w_full()
                .min_w_0()
                .items_center()
                .gap_2()
                .px_2()
                .py_1()
                .rounded(radius)
                .text_sm()
                .when(selected, |this| this.bg(selected_background))
                .hover(move |this| this.bg(hover_background))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |view, _, window, cx| {
                        window.prevent_default();
                        cx.stop_propagation();
                        let picked = view.settings.folder_edit.as_mut().and_then(|edit| {
                            let chosen = edit.suggestions.accept(index)?;
                            Some((edit.folder.clone(), chosen))
                        });
                        if let Some((input, chosen)) = picked {
                            input.update(cx, |state, cx| {
                                state.set_value(chosen, window, cx);
                            });
                            cx.notify();
                        }
                    }),
                )
                .child(Icon::new(IconName::Folder).size_3p5().text_color(muted))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(StyledText::new(folder_label).with_highlights(highlights)),
                ),
        );
    }

    div()
        .id("ai-folder-suggest-popup")
        .w_full()
        .occlude()
        .overflow_hidden()
        .bg(popover_background)
        .text_color(foreground)
        .border_1()
        .border_color(border)
        .rounded(radius)
        .shadow_md()
        .p_1()
        .flex()
        .flex_col()
        .gap(px(1.))
        .on_mouse_down_out(cx.listener(|view, _, _, cx| {
            if let Some(edit) = view.settings.folder_edit.as_mut()
                && edit.suggestions.open
            {
                edit.suggestions.close();
                cx.notify();
            }
        }))
        .children(rows)
}

fn match_folders(folders: &[String], query: &str) -> Vec<String> {
    let needle = query.to_lowercase();
    let mut ranked: Vec<(u8, &String)> = folders
        .iter()
        .filter_map(|folder| {
            let folder_lower = folder.to_lowercase();
            let leaf_lower = folder_lower.rsplit('/').next().unwrap_or(&folder_lower);
            let rank = if leaf_lower == needle {
                0
            } else if leaf_lower.starts_with(&needle) {
                1
            } else if leaf_lower.contains(&needle) {
                2
            } else if folder_lower.contains(&needle) {
                3
            } else {
                return None;
            };
            Some((rank, folder))
        })
        .collect();
    ranked.sort_by(|(rank_a, path_a), (rank_b, path_b)| {
        rank_a.cmp(rank_b).then_with(|| path_a.cmp(path_b))
    });
    ranked
        .into_iter()
        .take(MAX_SUGGESTIONS)
        .map(|(_, path)| path.clone())
        .collect()
}

fn visible_range(total: usize, selected: usize) -> Range<usize> {
    if total <= MAX_VISIBLE_SUGGESTIONS {
        return 0..total;
    }
    let start = selected
        .saturating_sub(MAX_VISIBLE_SUGGESTIONS / 2)
        .min(total.saturating_sub(MAX_VISIBLE_SUGGESTIONS));
    start..start.saturating_add(MAX_VISIBLE_SUGGESTIONS)
}

fn highlight_style(color: gpui_kit::Hsla) -> HighlightStyle {
    HighlightStyle {
        color: Some(color),
        ..Default::default()
    }
}

fn highlight_in(text: &str, needle: &str) -> Option<Range<usize>> {
    let needle = needle.trim();
    if needle.is_empty() {
        return None;
    }
    let needle_folded = needle.to_lowercase();
    let needle_len = needle.chars().count();
    text.char_indices().find_map(|(start, _)| {
        let end = text
            .get(start..)?
            .char_indices()
            .nth(needle_len)
            .map_or(text.len(), |(offset, _)| start.saturating_add(offset));
        let candidate = text.get(start..end)?;
        (candidate.to_lowercase() == needle_folded).then_some(start..end)
    })
}

/// Normalizes a typed folder rule into a canonical vault-relative key (`"."` for the root),
/// rejecting paths that resolve outside `vault_root`.
fn canonical_folder_key(vault_root: &Path, raw: &str) -> anyhow::Result<String> {
    let normalized_input = raw.replace('\\', "/");
    let candidate = vault_root.join(&normalized_input);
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
        if source::is_hidden(&path) || !source::is_dir(&path) {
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
