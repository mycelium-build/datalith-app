//! Sorting settings page items:
//! decision model, walk bounds, extra instructions, and vault folder rules (inbox, excluded, purposes).

use std::path::Path;

use conv::ConvUtil as _;
use gpui_kit::component::setting::{NumberFieldOptions, SettingField, SettingItem};
use gpui_kit::component::{
    ActiveTheme, IconName, Sizable,
    button::{Button, ButtonVariants as _},
    h_flex, v_flex,
};
use gpui_kit::{
    AnyElement, Context, Entity, InteractiveElement, IntoElement, ParentElement, SharedString,
    Styled, div,
};

use datalith_ai::{
    Capability, DEFAULT_BRANCH_DEPTH, DEFAULT_BRANCH_MARGIN, DEFAULT_MAX_DEPTH, MAX_BRANCH_MARGIN,
    MAX_DEPTH, MIN_BRANCH_MARGIN, MIN_DEPTH,
};

use super::folder::FolderTarget;
use super::{InstructionsTarget, SortingSettingsState, cached_purposes, cached_vault_sorting};
use crate::ui::DatalithView;
use crate::ui::settings::SettingsView;
use crate::ui::settings::ai_config::{
    cached_config, model_options_for, optional_text, update_config,
};
use crate::ui::settings::form::{config_load_error, muted_empty};

impl SettingsView {
    /// The model sorting uses, among the decision models.
    pub(super) fn sorting_model_item() -> SettingItem {
        SettingItem::new(
            "Model",
            SettingField::dropdown(
                model_options_for(Capability::Decision),
                |_| cached_config().sorting.model.unwrap_or_default().into(),
                |value: SharedString, cx| {
                    update_config(cx, |config| {
                        config.set_sorting_model(optional_text(value.as_str()).as_deref())
                    });
                },
            ),
        )
        .description("The decision model that sorts notes. The vault file may repoint it.")
    }

    pub(super) fn max_depth_item() -> SettingItem {
        SettingItem::new(
            "Maximum Depth",
            SettingField::number_input(
                NumberFieldOptions {
                    min: MIN_DEPTH.approx_as::<f64>().unwrap_or(f64::NAN),
                    max: MAX_DEPTH.approx_as::<f64>().unwrap_or(f64::NAN),
                    step: 1.0,
                },
                |_| {
                    let depth = cached_config()
                        .sorting
                        .max_depth
                        .unwrap_or(DEFAULT_MAX_DEPTH);
                    u32::try_from(depth).map_or_else(
                        |_| DEFAULT_MAX_DEPTH.approx_as::<f64>().unwrap_or(f64::NAN),
                        f64::from,
                    )
                },
                |value: f64, cx| {
                    let Ok(depth) = value.round().approx_as::<usize>() else {
                        return;
                    };
                    update_config(cx, |config| config.set_max_depth(depth));
                },
            ),
        )
        .description("How many folders deep a sort may go.")
    }

    pub(super) fn branching_item() -> SettingItem {
        SettingItem::new(
            "Branching",
            SettingField::dropdown(
                vec![
                    ("0".into(), "1 (off)".into()),
                    ("1".into(), "2".into()),
                    ("2".into(), "4".into()),
                    ("3".into(), "8".into()),
                ],
                |_| {
                    cached_config()
                        .sorting
                        .branch_depth
                        .unwrap_or(DEFAULT_BRANCH_DEPTH)
                        .to_string()
                        .into()
                },
                |value: SharedString, cx| {
                    if let Ok(depth) = value.as_str().parse::<usize>() {
                        update_config(cx, |config| config.set_branch_depth(depth));
                    }
                },
            ),
        )
        .description("Maximum paths explored on close splits.")
    }

    pub(super) fn branch_margin_item() -> SettingItem {
        SettingItem::new(
            "Branch Margin",
            SettingField::number_input(
                NumberFieldOptions {
                    min: MIN_BRANCH_MARGIN,
                    max: MAX_BRANCH_MARGIN,
                    step: 0.05,
                },
                |_| {
                    cached_config()
                        .sorting
                        .branch_margin
                        .unwrap_or(DEFAULT_BRANCH_MARGIN)
                },
                |value: f64, cx| {
                    let rounded = (value * 100.0).round() / 100.0;
                    update_config(cx, |config| config.set_branch_margin(rounded));
                },
            ),
        )
        .description("Relative margin below which close options branch (0.0 to 0.5).")
    }

    /// Vault-specific extra sorting instructions stored in `sorting.toml`.
    pub(super) fn extra_instructions_item(cx: &Context<DatalithView>) -> SettingItem {
        let view = cx.entity();
        SettingItem::render(move |_options, _window, cx| {
            let Some(vault_root) = view.read(cx).root_path.clone() else {
                return no_vault_notice(cx);
            };
            let current = match cached_vault_sorting(&vault_root, cx) {
                Ok(config) => config.extra_instructions,
                Err(error) => {
                    return config_load_error("sorting.toml", &error, cx);
                }
            };
            let mut body = v_flex().w_full().gap_2();
            if let Some(text) = &current {
                body = body.child(div().text_sm().child(text.clone()));
            } else {
                body = body.child(muted_empty("No extra instructions for this vault.", cx));
            }
            body.child(extra_instructions_actions(
                &view,
                vault_root,
                current.is_some(),
            ))
            .into_any_element()
        })
        .description("Extra guidance appended to the sorting prompt for this vault.")
    }

    /// Folders marked as inbox (notes sorted out, never sorted into).
    pub(super) fn inbox_folders_item(cx: &Context<DatalithView>) -> SettingItem {
        let view = cx.entity();
        SettingItem::render(move |_options, _window, cx| {
            let Some(vault_root) = view.read(cx).root_path.clone() else {
                return no_vault_notice(cx);
            };
            let purposes = match cached_purposes(&vault_root, cx) {
                Ok(purposes) => purposes,
                Err(error) => {
                    return config_load_error("folders.toml", &error, cx);
                }
            };
            let folders: Vec<String> = purposes
                .inbox_folders()
                .into_iter()
                .map(str::to_string)
                .collect();
            let mut list = v_flex().w_full().gap_2();
            if folders.is_empty() {
                list = list.child(muted_empty("No inbox folders configured.", cx));
            }
            for folder in &folders {
                list = list.child(flag_folder_row("inbox", folder, &vault_root, &view, true));
            }
            list.child(add_folder_button(
                "add-inbox-folder",
                "Add inbox folder",
                FolderTarget::AddInbox,
                &view,
            ))
            .into_any_element()
        })
        .description("Inbox folders: notes here are sorted out and included in global sort.")
    }

    /// Folders excluded from sort destinations.
    pub(super) fn excluded_folders_item(cx: &Context<DatalithView>) -> SettingItem {
        let view = cx.entity();
        SettingItem::render(move |_options, _window, cx| {
            let Some(vault_root) = view.read(cx).root_path.clone() else {
                return no_vault_notice(cx);
            };
            let purposes = match cached_purposes(&vault_root, cx) {
                Ok(purposes) => purposes,
                Err(error) => {
                    return config_load_error("folders.toml", &error, cx);
                }
            };
            let folders: Vec<String> = purposes
                .excluded_folders()
                .into_iter()
                .map(str::to_string)
                .collect();
            let mut list = v_flex().w_full().gap_2();
            if folders.is_empty() {
                list = list.child(muted_empty("No excluded folders configured.", cx));
            }
            for folder in &folders {
                list = list.child(flag_folder_row(
                    "exclude",
                    folder,
                    &vault_root,
                    &view,
                    false,
                ));
            }
            list.child(add_folder_button(
                "add-excluded-folder",
                "Add excluded folder",
                FolderTarget::AddExclude,
                &view,
            ))
            .into_any_element()
        })
        .description(
            "Excluded folders and their subfolders are never offered as sort destinations.",
        )
    }

    /// Vault folders with declared purpose descriptions.
    pub(super) fn folder_purposes_item(cx: &Context<DatalithView>) -> SettingItem {
        let view = cx.entity();
        SettingItem::render(move |_options, _window, cx| {
            let Some(vault_root) = view.read(cx).root_path.clone() else {
                return no_vault_notice(cx);
            };
            let purposes = match cached_purposes(&vault_root, cx) {
                Ok(purposes) => purposes,
                Err(error) => {
                    return config_load_error("folders.toml", &error, cx);
                }
            };
            let entries: Vec<(String, String)> = purposes
                .entries()
                .filter(|entry| !entry.text.is_empty())
                .map(|entry| (entry.path.clone(), entry.text.clone()))
                .collect();
            let mut list = v_flex().w_full().gap_2();
            if entries.is_empty() {
                list = list.child(muted_empty("No folder purposes yet.", cx));
            }
            for (path, text) in &entries {
                list = list.child(purpose_row(path, text, &vault_root, &view, cx));
            }
            list.child(add_folder_button(
                "add-folder-purpose",
                "Add purpose",
                FolderTarget::NewPurpose,
                &view,
            ))
            .into_any_element()
        })
        .description("Describe what belongs in specific folders to guide the decision model.")
    }
}

fn extra_instructions_actions(
    view: &Entity<DatalithView>,
    vault_root: std::path::PathBuf,
    has_instructions: bool,
) -> AnyElement {
    let mut actions = h_flex().gap_2().child(
        Button::new("edit-extra-instructions")
            .outline()
            .small()
            .label(if has_instructions {
                "Edit instructions"
            } else {
                "Add instructions"
            })
            .on_click({
                let view = view.clone();
                move |_, _, cx| {
                    view.update(cx, |view, cx| {
                        view.settings.sorting.instructions_edit_target = Some(InstructionsTarget);
                        cx.notify();
                    });
                }
            }),
    );
    if has_instructions {
        actions = actions.child(
            Button::new("clear-extra-instructions")
                .ghost()
                .small()
                .label("Clear")
                .on_click({
                    let view = view.clone();
                    move |_, window, cx| {
                        view.update(cx, |_, cx| {
                            SortingSettingsState::clear_extra_instructions(&vault_root, window, cx);
                        });
                    }
                }),
        );
    }
    actions.into_any_element()
}

fn no_vault_notice(cx: &gpui_kit::App) -> AnyElement {
    muted_empty("Open a vault to configure folder sorting rules.", cx).into_any_element()
}

fn add_folder_button(
    id: &'static str,
    label: &'static str,
    target: FolderTarget,
    view: &Entity<DatalithView>,
) -> Button {
    Button::new(id)
        .outline()
        .small()
        .icon(IconName::Plus)
        .label(label)
        .on_click({
            let view = view.clone();
            move |_, _, cx| {
                view.update(cx, |view, cx| {
                    view.settings.sorting.folder_edit_target = Some(target.clone());
                    cx.notify();
                });
            }
        })
}

fn flag_folder_row(
    prefix: &str,
    folder: &str,
    vault_root: &Path,
    view: &Entity<DatalithView>,
    is_inbox: bool,
) -> AnyElement {
    h_flex()
        .id(SharedString::from(format!("{prefix}-folder-row-{folder}")))
        .w_full()
        .justify_between()
        .items_center()
        .gap_2()
        .child(div().flex_1().min_w_0().text_sm().child(folder.to_string()))
        .child(
            Button::new(SharedString::from(format!("remove-{prefix}-{folder}")))
                .ghost()
                .small()
                .label("Remove")
                .on_click({
                    let view = view.clone();
                    let vault_root = vault_root.to_path_buf();
                    let folder = folder.to_string();
                    move |_, window, cx| {
                        view.update(cx, |_, cx| {
                            if is_inbox {
                                SortingSettingsState::remove_inbox_folder(
                                    &vault_root,
                                    &folder,
                                    window,
                                    cx,
                                );
                            } else {
                                SortingSettingsState::remove_excluded_folder(
                                    &vault_root,
                                    &folder,
                                    window,
                                    cx,
                                );
                            }
                        });
                    }
                }),
        )
        .into_any_element()
}

fn purpose_row(
    path: &str,
    text: &str,
    vault_root: &Path,
    view: &Entity<DatalithView>,
    cx: &gpui_kit::App,
) -> AnyElement {
    h_flex()
        .id(SharedString::from(format!("purpose-row-{path}")))
        .w_full()
        .justify_between()
        .items_center()
        .gap_2()
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .child(div().text_sm().child(path.to_string()))
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child(text.to_string()),
                ),
        )
        .child(
            h_flex()
                .gap_1()
                .child(
                    Button::new(SharedString::from(format!("edit-purpose-{path}")))
                        .ghost()
                        .small()
                        .label("Edit")
                        .on_click({
                            let view = view.clone();
                            let path = path.to_string();
                            move |_, _, cx| {
                                view.update(cx, |view, cx| {
                                    view.settings.sorting.folder_edit_target =
                                        Some(FolderTarget::EditPurpose(path.clone()));
                                    cx.notify();
                                });
                            }
                        }),
                )
                .child(
                    Button::new(SharedString::from(format!("delete-purpose-{path}")))
                        .ghost()
                        .small()
                        .label("Delete")
                        .on_click({
                            let view = view.clone();
                            let vault_root = vault_root.to_path_buf();
                            let path = path.to_string();
                            move |_, window, cx| {
                                view.update(cx, |_, cx| {
                                    SortingSettingsState::delete_folder_purpose(
                                        &vault_root,
                                        &path,
                                        window,
                                        cx,
                                    );
                                });
                            }
                        }),
                ),
        )
        .into_any_element()
}
