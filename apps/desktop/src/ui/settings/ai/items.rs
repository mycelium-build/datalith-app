//! The AI settings page's setting groups: the provider and model registries, and the sorting choices.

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
    Capability, DEFAULT_MAX_DEPTH, DEFAULT_MIN_CONFIDENCE, GlobalConfig, MAX_CONFIDENCE, MAX_DEPTH,
    MIN_CONFIDENCE, MIN_DEPTH, Model, Provider,
};

use super::{
    ModelTarget, ProviderTarget, cached_config, capability_label, kind_label, load_config_app,
};
use std::path::PathBuf;

use crate::app::{ai, system};
use crate::channel::Channel;
use crate::ui::DatalithView;
use crate::ui::notifications;
use crate::ui::settings::SettingsView;

impl SettingsView {
    /// The provider registry, one row per provider, with add, edit and delete.
    pub(super) fn providers_item(cx: &Context<DatalithView>) -> SettingItem {
        let view = cx.entity();
        SettingItem::render(move |_options, _window, cx| {
            let config = cached_config();
            let mut list = v_flex().w_full().gap_2();
            if config.providers.is_empty() {
                list = list.child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child("No providers yet."),
                );
            }
            for (name, provider) in &config.providers {
                list = list.child(provider_row(name, provider, &view, cx));
            }
            list.child(
                Button::new("add-provider")
                    .outline()
                    .small()
                    .icon(IconName::Plus)
                    .label("Add provider")
                    .on_click({
                        let view = view.clone();
                        move |_, _, cx| {
                            view.update(cx, |view, cx| {
                                view.settings.provider_edit_target = Some(ProviderTarget::New);
                                cx.notify();
                            });
                        }
                    }),
            )
            .into_any_element()
        })
        .description("The AI services Datalith can reach. Each keeps its key in the OS keychain.")
    }

    /// The model registry, one row per model, with add, edit and delete.
    pub(super) fn models_item(cx: &Context<DatalithView>) -> SettingItem {
        let view = cx.entity();
        SettingItem::render(move |_options, _window, cx| {
            let config = cached_config();
            let mut list = v_flex().w_full().gap_2();
            if config.models.is_empty() {
                list = list.child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child("No models yet."),
                );
            }
            for (alias, model) in &config.models {
                list = list.child(model_row(alias, model, &view, cx));
            }
            list.child(
                Button::new("add-model")
                    .outline()
                    .small()
                    .icon(IconName::Plus)
                    .label("Add model")
                    .on_click({
                        let view = view.clone();
                        move |_, _, cx| {
                            view.update(cx, |view, cx| {
                                view.settings.model_edit_target = Some(ModelTarget::New);
                                cx.notify();
                            });
                        }
                    }),
            )
            .into_any_element()
        })
        .description("The models features can choose from, each with one capability.")
    }

    /// The model sorting uses, among the decision models.
    pub(super) fn sorting_model_item() -> SettingItem {
        SettingItem::new(
            "Model",
            SettingField::dropdown(
                decision_model_options(),
                |_| {
                    let config = cached_config();
                    config.sorting.model.unwrap_or_default().into()
                },
                |value: SharedString, cx| {
                    update_config(cx, |config| {
                        config.sorting.model = optional_text(value.as_str());
                    });
                },
            ),
        )
        .description("The decision model that sorts notes. The vault file may repoint it.")
    }

    pub(super) fn min_confidence_item() -> SettingItem {
        SettingItem::new(
            "Minimum Confidence",
            SettingField::number_input(
                NumberFieldOptions {
                    min: MIN_CONFIDENCE,
                    max: MAX_CONFIDENCE,
                    step: 0.05,
                },
                |_| {
                    let config = cached_config();
                    config
                        .sorting
                        .min_confidence
                        .unwrap_or(DEFAULT_MIN_CONFIDENCE)
                },
                |value: f64, cx| {
                    if !(MIN_CONFIDENCE..=MAX_CONFIDENCE).contains(&value) {
                        return;
                    }
                    update_config(cx, |config| {
                        config.sorting.min_confidence = Some(value);
                    });
                },
            ),
        )
        .description("Below this confidence the sorter leaves the note where it is.")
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
                    let config = cached_config();
                    let depth = config.sorting.max_depth.unwrap_or(DEFAULT_MAX_DEPTH);
                    u32::try_from(depth).map_or_else(
                        |_| DEFAULT_MAX_DEPTH.approx_as::<f64>().unwrap_or(f64::NAN),
                        f64::from,
                    )
                },
                |value: f64, cx| {
                    let rounded = value.round();
                    let min = MIN_DEPTH.approx_as::<f64>().unwrap_or(f64::NAN);
                    let max = MAX_DEPTH.approx_as::<f64>().unwrap_or(f64::NAN);
                    if !(min..=max).contains(&rounded) {
                        return;
                    }
                    let Ok(depth) = rounded.approx_as::<usize>() else {
                        return;
                    };
                    update_config(cx, |config| {
                        config.sorting.max_depth = Some(depth);
                    });
                },
            ),
        )
        .description("How many folders deep a sort may go.")
    }

    pub(super) fn config_file_item() -> SettingItem {
        SettingItem::render(move |_options, _window, cx| {
            let path = datalith_ai::AiConfig::global_file().map_or_else(
                || "Unavailable on this platform".to_string(),
                |path| path.display().to_string(),
            );
            div()
                .text_color(cx.theme().muted_foreground)
                .child(path)
                .into_any_element()
        })
        .description("The registry lives here. The CLI reads the same file.")
    }

    /// The command that puts the bundled CLI on the PATH.
    pub(super) fn cli_install_item(command: String) -> SettingItem {
        SettingItem::render(move |_options, _window, cx| {
            let copied = command.clone();
            h_flex()
                .w_full()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_color(cx.theme().muted_foreground)
                        .child(command.clone()),
                )
                .child(
                    Button::new("cli-install-copy")
                        .small()
                        .label("Copy")
                        .on_click(move |_, _, cx| {
                            if let Err(error) = system::copy_text(&copied) {
                                notifications::push_window_notification(
                                    cx,
                                    notifications::copy_command_failed(&error),
                                );
                            }
                        }),
                )
                .into_any_element()
        })
        .description("Run once in a terminal to use datalith-cli.")
    }
}

/// The command linking the CLI bundled in the macOS app or the `AppImage`
/// when no usual PATH directory has it yet.
/// Homebrew, the Linux packages and the Windows installer put it on the PATH themselves.
pub(super) fn cli_install_command() -> Option<String> {
    let appimage = std::env::var_os("APPIMAGE").map(PathBuf::from);
    if !cfg!(target_os = "macos") && appimage.is_none() {
        return None;
    }
    let bundled = std::env::current_exe().ok()?.parent()?.join("datalith-cli");
    if !bundled.is_file() {
        return None;
    }
    let name = format!("{}-cli", Channel::current().stem());
    let mut directories = vec![
        PathBuf::from("/opt/homebrew/bin"),
        PathBuf::from("/usr/local/bin"),
    ];
    directories.extend(dirs::home_dir().map(|home| home.join(".local/bin")));
    directories.extend(
        std::env::var_os("PATH")
            .iter()
            .flat_map(std::env::split_paths),
    );
    if directories
        .iter()
        .any(|directory| directory.join(&name).exists())
    {
        return None;
    }
    // An AppImage runs the CLI when started through a link named *-cli.
    Some(appimage.map_or_else(
        || {
            format!(
                "sudo mkdir -p /usr/local/bin && sudo ln -sf '{}' /usr/local/bin/{name}",
                bundled.display()
            )
        },
        |appimage| {
            format!(
                "mkdir -p ~/.local/bin && ln -sf '{}' ~/.local/bin/{name}",
                appimage.display()
            )
        },
    ))
}

/// One provider row of the registry list.
fn provider_row(
    name: &str,
    provider: &Provider,
    view: &Entity<DatalithView>,
    cx: &gpui_kit::App,
) -> AnyElement {
    h_flex()
        .id(SharedString::from(format!("provider-row-{name}")))
        .w_full()
        .justify_between()
        .items_center()
        .gap_2()
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .child(div().text_sm().child(name.to_string()))
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child(format!(
                            "{} · {}",
                            kind_label(provider.kind),
                            provider.base_url
                        )),
                ),
        )
        .child(
            h_flex()
                .gap_1()
                .child(
                    Button::new(SharedString::from(format!("edit-provider-{name}")))
                        .ghost()
                        .small()
                        .label("Edit")
                        .on_click({
                            let view = view.clone();
                            let name = name.to_string();
                            move |_, _, cx| {
                                view.update(cx, |view, cx| {
                                    view.settings.provider_edit_target =
                                        Some(ProviderTarget::Edit(name.clone()));
                                    cx.notify();
                                });
                            }
                        }),
                )
                .child(
                    Button::new(SharedString::from(format!("delete-provider-{name}")))
                        .ghost()
                        .small()
                        .label("Delete")
                        .on_click({
                            let view = view.clone();
                            let name = name.to_string();
                            move |_, window, cx| {
                                view.update(cx, |_, cx| {
                                    SettingsView::delete_provider(&name, window, cx);
                                });
                            }
                        }),
                ),
        )
        .into_any_element()
}

/// One model row of the registry list.
fn model_row(
    alias: &str,
    model: &Model,
    view: &Entity<DatalithView>,
    cx: &gpui_kit::App,
) -> AnyElement {
    h_flex()
        .id(SharedString::from(format!("model-row-{alias}")))
        .w_full()
        .justify_between()
        .items_center()
        .gap_2()
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .child(div().text_sm().child(alias.to_string()))
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child(format!(
                            "{} · {} · {}",
                            capability_label(model.capability),
                            model.provider,
                            model.model_id
                        )),
                ),
        )
        .child(
            h_flex()
                .gap_1()
                .child(
                    Button::new(SharedString::from(format!("edit-model-{alias}")))
                        .ghost()
                        .small()
                        .label("Edit")
                        .on_click({
                            let view = view.clone();
                            let alias = alias.to_string();
                            move |_, _, cx| {
                                view.update(cx, |view, cx| {
                                    view.settings.model_edit_target =
                                        Some(ModelTarget::Edit(alias.clone()));
                                    cx.notify();
                                });
                            }
                        }),
                )
                .child(
                    Button::new(SharedString::from(format!("delete-model-{alias}")))
                        .ghost()
                        .small()
                        .label("Delete")
                        .on_click({
                            let view = view.clone();
                            let alias = alias.to_string();
                            move |_, window, cx| {
                                view.update(cx, |_, cx| {
                                    SettingsView::delete_model(&alias, window, cx);
                                });
                            }
                        }),
                ),
        )
        .into_any_element()
}

/// Apply a change and persist it, reporting failures.
fn update_config(cx: &mut gpui_kit::App, change: impl FnOnce(&mut GlobalConfig)) {
    let Some(mut config) = load_config_app(cx) else {
        return;
    };
    change(&mut config);
    if let Err(error) = ai::save_config(&config) {
        notifications::push_window_notification(cx, notifications::ai_config_save_failed(&error));
    }
}

/// The decision models as dropdown options.
fn decision_model_options() -> Vec<(SharedString, SharedString)> {
    let config = cached_config();
    config
        .models
        .iter()
        .filter(|(_, model)| model.capability == Capability::Decision)
        .map(|(alias, model)| {
            (
                alias.clone().into(),
                format!("{} ({})", alias, model.model_id).into(),
            )
        })
        .collect()
}

/// Trimmed text, or `None` when empty.
fn optional_text(value: &str) -> Option<String> {
    let trimmed = value.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}
