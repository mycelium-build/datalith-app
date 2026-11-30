//! The model edit dialog: create, edit and delete a model, linking it to a provider and a capability.

use gpui_kit::component::{
    Sizable, WindowExt as _,
    button::Button,
    input::{Input, InputState},
    menu::{DropdownMenu as _, PopupMenuItem},
};
use gpui_kit::{
    Anchor, AnyElement, AppContext, Context, Entity, Focusable, IntoElement, Styled, Window,
    prelude::FluentBuilder as _, rems,
};

use datalith_ai::{ApiKind, Capability, GlobalConfig, Model};
use datalith_ui::modal::Dialog;

use super::dialog::field;
use super::{ModelEdit, ModelTarget, cached_config, capability_label, kind_label, load_config};
use crate::app::ai;
use crate::ui::DatalithView;
use crate::ui::notifications;
use crate::ui::settings::SettingsView;

impl SettingsView {
    /// Build the pending model dialog.
    pub(crate) fn ensure_model_edit(
        &mut self,
        window: &mut Window,
        cx: &mut Context<DatalithView>,
    ) {
        let Some(target) = self.model_edit_target.clone() else {
            self.model_edit = None;
            return;
        };
        if self.model_edit.is_some() {
            return;
        }
        let Some(config) = load_config(window, cx) else {
            return;
        };
        let (original, alias_value, provider, capability, model_id_value) = match &target {
            ModelTarget::Edit(alias) => {
                let Some(model) = config.models.get(alias) else {
                    self.model_edit_target = None;
                    return;
                };
                (
                    Some(alias.clone()),
                    alias.clone(),
                    model.provider.clone(),
                    model.capability,
                    model.model_id.clone(),
                )
            }
            ModelTarget::New => {
                let provider = config.providers.keys().next().cloned().unwrap_or_default();
                (
                    None,
                    String::new(),
                    provider,
                    Capability::Decision,
                    String::new(),
                )
            }
        };
        let alias = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(alias_value)
                .placeholder("d1")
        });
        let model_id = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(model_id_value)
                .placeholder("d1-2b")
        });
        let focus_handle = cx.focus_handle();
        alias.read(cx).focus_handle(cx).focus(window, cx);
        self.model_edit = Some(ModelEdit {
            original,
            alias,
            provider,
            capability,
            model_id,
            focus_handle,
        });
        cx.notify();
    }

    /// Write the edited model to the registry.
    pub(super) fn save_model_edit(&mut self, window: &mut Window, cx: &mut Context<DatalithView>) {
        let Some(edit) = self.model_edit.as_ref() else {
            return;
        };
        let alias = edit.alias.read(cx).value().trim().to_string();
        let model_id = edit.model_id.read(cx).value().trim().to_string();
        if alias.is_empty() {
            window.push_notification(
                notifications::ai_settings_change_rejected("the model needs an alias"),
                cx,
            );
            return;
        }
        if model_id.is_empty() {
            window.push_notification(
                notifications::ai_settings_change_rejected("the model needs a model id"),
                cx,
            );
            return;
        }
        let Some(mut config) = load_config(window, cx) else {
            return;
        };
        if config.models.contains_key(&alias) && edit.original.as_deref() != Some(alias.as_str()) {
            window.push_notification(
                notifications::ai_settings_change_rejected(&format!(
                    "a model named {alias} already exists"
                )),
                cx,
            );
            return;
        }
        let Some(provider) = config.providers.get(&edit.provider).cloned() else {
            window.push_notification(
                notifications::ai_settings_change_rejected("the model needs a provider"),
                cx,
            );
            return;
        };
        if !edit.capability.served_by(provider.kind) {
            window.push_notification(
                notifications::ai_settings_change_rejected(&format!(
                    "provider {} cannot serve that capability",
                    edit.provider
                )),
                cx,
            );
            return;
        }
        if let Some(original) = &edit.original
            && original != &alias
        {
            config.models.remove(original);
            if config.sorting.model.as_deref() == Some(original.as_str()) {
                config.sorting.model = Some(alias.clone());
            }
        }
        config.models.insert(
            alias,
            Model {
                provider: edit.provider.clone(),
                model_id,
                capability: edit.capability,
            },
        );
        if let Err(error) = ai::save_config(&config) {
            window.push_notification(notifications::ai_config_save_failed(&error), cx);
            return;
        }
        self.model_edit = None;
        self.model_edit_target = None;
        cx.notify();
    }

    /// Close the model dialog without saving.
    pub(super) fn close_model_edit(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<DatalithView>,
    ) {
        self.model_edit = None;
        self.model_edit_target = None;
        cx.notify();
    }

    /// Delete a model, refusing while a feature uses it.
    pub(super) fn delete_model(alias: &str, window: &mut Window, cx: &mut Context<DatalithView>) {
        let Some(mut config) = load_config(window, cx) else {
            return;
        };
        if config.sorting.model.as_deref() == Some(alias) {
            window.push_notification(
                notifications::ai_settings_change_rejected(&format!(
                    "model {alias} is used by sorting"
                )),
                cx,
            );
            return;
        }
        let Some(model) = config.models.remove(alias) else {
            return;
        };
        drop(model);
        if let Err(error) = ai::save_config(&config) {
            window.push_notification(notifications::ai_config_save_failed(&error), cx);
            return;
        }
        cx.notify();
    }
}

/// The model edit dialog.
pub(super) fn render_model_edit(edit: &ModelEdit, cx: &Context<DatalithView>) -> AnyElement {
    let config = cached_config();
    let provider_kind = config
        .providers
        .get(&edit.provider)
        .map_or(ApiKind::SystemOne, |provider| provider.kind);
    let title = if edit.original.is_some() {
        "Edit model"
    } else {
        "Add model"
    };
    Dialog::new(
        "model",
        &edit.focus_handle,
        |view: &mut DatalithView, window, cx| view.settings.close_model_edit(window, cx),
    )
    .title(title)
    .w(rems(40.))
    .child(field("Alias"))
    .child(Input::new(&edit.alias))
    .child(field("Provider"))
    .child(model_provider_button(edit, &config, cx))
    .child(field("Capability"))
    .child(model_capability_button(edit, provider_kind, cx))
    .child(field("Model id"))
    .child(Input::new(&edit.model_id))
    .save(|view: &mut DatalithView, window, cx| {
        view.settings.save_model_edit(window, cx);
    })
    .render(cx)
}

/// The provider picker of the model dialog, listing every registry provider.
fn model_provider_button(
    edit: &ModelEdit,
    config: &GlobalConfig,
    cx: &Context<DatalithView>,
) -> impl IntoElement {
    let view = cx.entity();
    let selected_provider = edit.provider.clone();
    let providers = config.providers.clone();
    Button::new("model-provider")
        .outline()
        .small()
        .w_full()
        .justify_start()
        .label(if selected_provider.is_empty() {
            "No providers".to_string()
        } else {
            selected_provider.clone()
        })
        .dropdown_caret(true)
        .dropdown_menu_with_anchor(Anchor::BottomLeft, move |menu, _, _| {
            let mut menu = menu;
            for (name, provider) in &providers {
                let selected = name == &selected_provider;
                menu = menu.item(
                    PopupMenuItem::new(format!("{} ({})", name, kind_label(provider.kind)))
                        .checked(selected)
                        .on_click({
                            let view = view.clone();
                            let name = name.clone();
                            let kind = provider.kind;
                            move |_, _, cx| set_model_provider(&view, &name, kind, cx)
                        }),
                );
            }
            menu
        })
}

/// The capability picker of the model dialog, offering only what the chosen provider's kind can serve.
fn model_capability_button(
    edit: &ModelEdit,
    provider_kind: ApiKind,
    cx: &Context<DatalithView>,
) -> impl IntoElement {
    let view = cx.entity();
    let capability = edit.capability;
    Button::new("model-capability")
        .outline()
        .small()
        .w_full()
        .justify_start()
        .label(capability_label(capability))
        .dropdown_caret(true)
        .dropdown_menu_with_anchor(Anchor::BottomLeft, move |menu, _, _| {
            menu.item(
                PopupMenuItem::new("Decision")
                    .checked(capability == Capability::Decision)
                    .on_click({
                        let view = view.clone();
                        move |_, _, cx| set_model_capability(&view, Capability::Decision, cx)
                    }),
            )
            .when(provider_kind == ApiKind::OpenAi, |menu| {
                menu.item(
                    PopupMenuItem::new("Embedding")
                        .checked(capability == Capability::Embedding)
                        .on_click({
                            let view = view.clone();
                            move |_, _, cx| set_model_capability(&view, Capability::Embedding, cx)
                        }),
                )
                .item(
                    PopupMenuItem::new("LLM")
                        .checked(capability == Capability::Llm)
                        .on_click({
                            let view = view.clone();
                            move |_, _, cx| set_model_capability(&view, Capability::Llm, cx)
                        }),
                )
            })
        })
}

/// Set the provider of the model being edited, forcing a capability the provider can serve.
fn set_model_provider(
    view: &Entity<DatalithView>,
    provider: &str,
    kind: ApiKind,
    cx: &mut gpui_kit::App,
) {
    view.update(cx, |view, cx| {
        if let Some(edit) = view.settings.model_edit.as_mut() {
            edit.provider = provider.to_string();
            if !edit.capability.served_by(kind) {
                edit.capability = Capability::Decision;
            }
        }
        cx.notify();
    });
}

/// Set the capability of the model being edited.
fn set_model_capability(
    view: &Entity<DatalithView>,
    capability: Capability,
    cx: &mut gpui_kit::App,
) {
    view.update(cx, |view, cx| {
        if let Some(edit) = view.settings.model_edit.as_mut() {
            edit.capability = capability;
        }
        cx.notify();
    });
}
