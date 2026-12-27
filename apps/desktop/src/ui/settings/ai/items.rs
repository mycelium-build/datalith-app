//! AI settings page items: provider registry, model registry, and `ai.toml` location.

use gpui_kit::component::setting::SettingItem;
use gpui_kit::component::{
    ActiveTheme, IconName, Sizable,
    button::{Button, ButtonVariants as _},
    h_flex, v_flex,
};
use gpui_kit::{
    AnyElement, Context, Entity, InteractiveElement, IntoElement, ParentElement, SharedString,
    Styled, div,
};

use datalith_ai::{GlobalConfig, Model, Provider};

use super::{AiSettingsState, ModelTarget, ProviderTarget, capability_label, kind_label};
use crate::ui::DatalithView;
use crate::ui::settings::SettingsView;
use crate::ui::settings::ai_config::cached_config;
use crate::ui::settings::form::muted_empty;

impl SettingsView {
    /// The provider registry, one row per provider, with add, edit and delete.
    pub(super) fn providers_item(cx: &Context<DatalithView>) -> SettingItem {
        let view = cx.entity();
        SettingItem::render(move |_options, _window, cx| {
            let config = cached_config();
            let mut list = v_flex().w_full().gap_2();
            if config.providers.is_empty() {
                list = list.child(muted_empty("No providers yet.", cx));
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
                                view.settings.ai.provider_edit_target = Some(ProviderTarget::New);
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
                list = list.child(muted_empty("No models yet.", cx));
            }
            for (alias, model) in &config.models {
                list = list.child(model_row(alias, model, &config, &view, cx));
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
                                view.settings.ai.model_edit_target = Some(ModelTarget::New);
                                cx.notify();
                            });
                        }
                    }),
            )
            .into_any_element()
        })
        .description("The models features can choose from, each with one capability.")
    }

    pub(super) fn config_file_item() -> SettingItem {
        SettingItem::render(move |_options, _window, cx| {
            let path = GlobalConfig::file().map_or_else(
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
                                    view.settings.ai.provider_edit_target =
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
                                    AiSettingsState::delete_provider(&name, window, cx);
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
    config: &GlobalConfig,
    view: &Entity<DatalithView>,
    cx: &gpui_kit::App,
) -> AnyElement {
    let usage = if config.sorting.model.as_deref() == Some(alias) {
        " · Sorting"
    } else if config.search.model.as_deref() == Some(alias) {
        " · Search"
    } else {
        ""
    };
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
                            "{} · {} · {}{usage}",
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
                                    view.settings.ai.model_edit_target =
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
                                    AiSettingsState::delete_model(&alias, window, cx);
                                });
                            }
                        }),
                ),
        )
        .into_any_element()
}
