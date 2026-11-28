//! The model edit dialog: create, edit and delete a model, linking it to a provider and a capability.

use gpui_kit::base::FocusTrapElement as _;
use gpui_kit::base::actions::Cancel;
use gpui_kit::component::{
    ActiveTheme as _, Sizable,
    button::Button,
    input::{Input, InputState},
    menu::{DropdownMenu as _, PopupMenuItem},
    v_flex,
};
use gpui_kit::{
    Anchor, AnyElement, AppContext, Context, Entity, Focusable, InteractiveElement, IntoElement,
    ParentElement, StatefulInteractiveElement, Styled, Window, prelude::FluentBuilder as _, px,
    rems,
};

use datalith_ai::{ApiKind, Capability, GlobalConfig, Model};

use super::dialog::{dialog_footer, dialog_header, field};
use super::{ModelEdit, ModelTarget, capability_label, kind_label, load_config, report};
use crate::app::ai;
use crate::ui::settings::SettingsView;
use crate::ui::{DatalithView, modal};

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
        let config = load_config();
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
            report(window, cx, "the model needs an alias");
            return;
        }
        if model_id.is_empty() {
            report(window, cx, "the model needs a model id");
            return;
        }
        let mut config = load_config();
        let Some(provider) = config.providers.get(&edit.provider).cloned() else {
            report(window, cx, "the model needs a provider");
            return;
        };
        if !edit.capability.served_by(provider.kind) {
            report(
                window,
                cx,
                &format!("provider {} cannot serve that capability", edit.provider),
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
            report(window, cx, &error.to_string());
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
        let mut config = load_config();
        if config.sorting.model.as_deref() == Some(alias) {
            report(window, cx, &format!("model {alias} is used by sorting"));
            return;
        }
        let Some(model) = config.models.remove(alias) else {
            return;
        };
        drop(model);
        if let Err(error) = ai::save_config(&config) {
            report(window, cx, &error.to_string());
            return;
        }
        cx.notify();
    }
}

/// The model edit dialog.
pub(super) fn render_model_edit(edit: &ModelEdit, cx: &Context<DatalithView>) -> AnyElement {
    let focus_handle = edit.focus_handle.clone();
    let config = load_config();
    let provider_kind = config
        .providers
        .get(&edit.provider)
        .map_or(ApiKind::SystemOne, |provider| provider.kind);
    let title = if edit.original.is_some() {
        "Edit model"
    } else {
        "Add model"
    };
    modal::backdrop("model-backdrop", cx, DatalithView::close_model_edit_proxy)
        .p(px(32.))
        .bg(cx.theme().overlay)
        .on_click(cx.listener(|view: &mut DatalithView, _, window, cx| {
            view.settings.close_model_edit(window, cx);
        }))
        .child(
            modal::panel("model-panel", cx)
                .w(rems(40.))
                .max_w_full()
                .track_focus(&focus_handle)
                .on_action(
                    cx.listener(|view: &mut DatalithView, _: &Cancel, window, cx| {
                        view.settings.close_model_edit(window, cx);
                    }),
                )
                .child(
                    v_flex()
                        .w_full()
                        .p_4()
                        .gap_3()
                        .child(dialog_header(
                            title,
                            DatalithView::close_model_edit_proxy,
                            cx,
                        ))
                        .child(field("Alias"))
                        .child(Input::new(&edit.alias))
                        .child(field("Provider"))
                        .child(model_provider_button(edit, &config, cx))
                        .child(field("Capability"))
                        .child(model_capability_button(edit, provider_kind, cx))
                        .child(field("Model id"))
                        .child(Input::new(&edit.model_id))
                        .child(dialog_footer(
                            DatalithView::close_model_edit_proxy,
                            DatalithView::save_model_edit_proxy,
                            cx,
                        )),
                )
                .focus_trap("model-edit-focus", &focus_handle),
        )
        .into_any_element()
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

impl DatalithView {
    /// Close the model dialog, as a fn pointer for the modal backdrop.
    pub(crate) fn close_model_edit_proxy(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings.close_model_edit(window, cx);
    }

    /// Save the model dialog, as a fn pointer for the dialog footer.
    pub(crate) fn save_model_edit_proxy(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings.save_model_edit(window, cx);
    }
}
