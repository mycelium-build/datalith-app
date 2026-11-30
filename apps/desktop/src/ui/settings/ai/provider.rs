//! The provider edit dialog: create, edit and delete a provider, and keep its API key in the OS keychain.

use gpui_kit::component::{
    Sizable, WindowExt as _,
    button::{Button, ButtonVariants as _},
    input::{Input, InputState},
    menu::{DropdownMenu as _, PopupMenuItem},
};
use gpui_kit::{
    Anchor, AnyElement, AppContext, Context, Entity, Focusable, IntoElement, Styled, Window, rems,
};

use datalith_ai::{ApiKind, Provider, keys};
use datalith_ui::modal::Dialog;

use super::dialog::{field, hint};
use super::{ProviderEdit, ProviderTarget, kind_label, load_config};
use crate::app::ai;
use crate::ui::DatalithView;
use crate::ui::notifications;
use crate::ui::settings::SettingsView;

impl SettingsView {
    /// Build the pending provider dialog, like the rename and purpose flows:
    /// the list buttons have no window, so the inputs are created during render.
    pub(crate) fn ensure_provider_edit(
        &mut self,
        window: &mut Window,
        cx: &mut Context<DatalithView>,
    ) {
        let Some(target) = self.provider_edit_target.clone() else {
            self.provider_edit = None;
            return;
        };
        if self.provider_edit.is_some() {
            return;
        }
        let Some(config) = load_config(window, cx) else {
            return;
        };
        let (original, name_value, kind, base_url_value) = match &target {
            ProviderTarget::Edit(name) => {
                let Some(provider) = config.providers.get(name) else {
                    self.provider_edit_target = None;
                    return;
                };
                (
                    Some(name.clone()),
                    name.clone(),
                    provider.kind,
                    provider.base_url.clone(),
                )
            }
            ProviderTarget::New => (None, String::new(), ApiKind::SystemOne, String::new()),
        };
        let name = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(name_value)
                .placeholder("lmstudio")
        });
        let base_url = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(base_url_value)
                .placeholder("http://localhost:1234/v1")
        });
        let key = cx.new(|cx| {
            InputState::new(window, cx)
                .masked(true)
                .placeholder("Leave empty to keep the stored key")
        });
        let focus_handle = cx.focus_handle();
        name.read(cx).focus_handle(cx).focus(window, cx);
        self.provider_edit = Some(ProviderEdit {
            original,
            name,
            kind,
            base_url,
            key,
            focus_handle,
        });
        cx.notify();
    }

    /// Write the edited provider to the registry and its key to the keychain.
    pub(super) fn save_provider_edit(
        &mut self,
        window: &mut Window,
        cx: &mut Context<DatalithView>,
    ) {
        let Some(edit) = self.provider_edit.as_ref() else {
            return;
        };
        let name = edit.name.read(cx).value().trim().to_string();
        let base_url = edit.base_url.read(cx).value().trim().to_string();
        let key = edit.key.read(cx).value().trim().to_string();
        if name.is_empty() {
            window.push_notification(
                notifications::ai_settings_change_rejected("the provider needs a name"),
                cx,
            );
            return;
        }
        if base_url.is_empty() {
            window.push_notification(
                notifications::ai_settings_change_rejected("the provider needs a base URL"),
                cx,
            );
            return;
        }
        let Some(mut config) = load_config(window, cx) else {
            return;
        };
        if config.providers.contains_key(&name) && edit.original.as_deref() != Some(name.as_str()) {
            window.push_notification(
                notifications::ai_settings_change_rejected(&format!(
                    "a provider named {name} already exists"
                )),
                cx,
            );
            return;
        }
        // The new kind must serve every model that points at this provider.
        if let Some(original) = &edit.original
            && let Some((alias, _)) = config.models.iter().find(|(_, model)| {
                &model.provider == original && !model.capability.served_by(edit.kind)
            })
        {
            window.push_notification(
                notifications::ai_settings_change_rejected(&format!(
                    "provider {name} cannot serve model {alias}"
                )),
                cx,
            );
            return;
        }
        if let Some(original) = &edit.original
            && original != &name
        {
            config.providers.remove(original);
            for model in config.models.values_mut() {
                if &model.provider == original {
                    model.provider.clone_from(&name);
                }
            }
            if let Err(error) = keys::rename(original, &name) {
                window.push_notification(notifications::ai_config_keychain_failed(&error), cx);
                return;
            }
        }
        if !key.is_empty()
            && let Err(error) = keys::set(&name, &key)
        {
            window.push_notification(notifications::ai_config_keychain_failed(&error), cx);
            return;
        }
        config.providers.insert(
            name,
            Provider {
                kind: edit.kind,
                base_url,
            },
        );
        if let Err(error) = ai::save_config(&config) {
            window.push_notification(notifications::ai_config_save_failed(&error), cx);
            return;
        }
        self.provider_edit = None;
        self.provider_edit_target = None;
        cx.notify();
    }

    /// Remove the stored key of the provider being edited.
    pub(super) fn clear_provider_key(&self, window: &mut Window, cx: &mut Context<DatalithView>) {
        let Some(edit) = self.provider_edit.as_ref() else {
            return;
        };
        let Some(original) = &edit.original else {
            return;
        };
        if let Err(error) = keys::delete(original) {
            window.push_notification(notifications::ai_config_keychain_failed(&error), cx);
            return;
        }
        edit.key.update(cx, |key, cx| key.set_value("", window, cx));
        cx.notify();
    }

    /// Close the provider dialog without saving.
    pub(super) fn close_provider_edit(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<DatalithView>,
    ) {
        self.provider_edit = None;
        self.provider_edit_target = None;
        cx.notify();
    }

    /// Delete a provider, refusing while any model runs on it.
    pub(super) fn delete_provider(name: &str, window: &mut Window, cx: &mut Context<DatalithView>) {
        let Some(mut config) = load_config(window, cx) else {
            return;
        };
        if let Some(alias) = config
            .models
            .iter()
            .find(|(_, model)| model.provider == name)
            .map(|(alias, _)| alias.clone())
        {
            window.push_notification(
                notifications::ai_settings_change_rejected(&format!(
                    "provider {name} is used by model {alias}"
                )),
                cx,
            );
            return;
        }
        let Some(provider) = config.providers.remove(name) else {
            return;
        };
        drop(provider);
        if let Err(error) = ai::save_config(&config) {
            window.push_notification(notifications::ai_config_save_failed(&error), cx);
            return;
        }
        if let Err(error) = keys::delete(name) {
            window.push_notification(notifications::ai_config_keychain_failed(&error), cx);
        }
        cx.notify();
    }
}

/// The provider edit dialog.
pub(super) fn render_provider_edit(edit: &ProviderEdit, cx: &Context<DatalithView>) -> AnyElement {
    let title = if edit.original.is_some() {
        "Edit provider"
    } else {
        "Add provider"
    };
    let dialog = Dialog::new(
        "provider",
        &edit.focus_handle,
        |view: &mut DatalithView, window, cx| view.settings.close_provider_edit(window, cx),
    )
    .title(title)
    .w(rems(40.))
    .child(field("Name"))
    .child(Input::new(&edit.name))
    .child(field("API shape"))
    .child(provider_kind_button(edit.kind, cx))
    .child(field("Base URL"))
    .child(Input::new(&edit.base_url))
    .child(field("API key"))
    .child(Input::new(&edit.key))
    .child(hint(
        "Stored in the OS keychain. Leave empty to keep the stored key.",
        cx,
    ));
    // Only an existing provider can drop its stored key.
    let dialog = if edit.original.is_some() {
        dialog.child(
            Button::new("clear-provider-key")
                .ghost()
                .small()
                .label("Clear stored key")
                .on_click(cx.listener(|view: &mut DatalithView, _, window, cx| {
                    view.settings.clear_provider_key(window, cx);
                })),
        )
    } else {
        dialog
    };
    dialog
        .save(|view: &mut DatalithView, window, cx| {
            view.settings.save_provider_edit(window, cx);
        })
        .render(cx)
}

/// The API shape picker of the provider dialog.
fn provider_kind_button(kind: ApiKind, cx: &Context<DatalithView>) -> impl IntoElement {
    let view = cx.entity();
    Button::new("provider-kind")
        .outline()
        .small()
        .w_full()
        .justify_start()
        .label(kind_label(kind))
        .dropdown_caret(true)
        .dropdown_menu_with_anchor(Anchor::BottomLeft, move |menu, _, _| {
            menu.item(
                PopupMenuItem::new("System One (OpenRouter, LM Studio)")
                    .checked(kind == ApiKind::SystemOne)
                    .on_click({
                        let view = view.clone();
                        move |_, _, cx| set_provider_kind(&view, ApiKind::SystemOne, cx)
                    }),
            )
            .item(
                PopupMenuItem::new("OpenAI Decisions")
                    .checked(kind == ApiKind::OpenAi)
                    .on_click({
                        let view = view.clone();
                        move |_, _, cx| set_provider_kind(&view, ApiKind::OpenAi, cx)
                    }),
            )
        })
}

/// Set the API shape of the provider being edited.
fn set_provider_kind(view: &Entity<DatalithView>, kind: ApiKind, cx: &mut gpui_kit::App) {
    view.update(cx, |view, cx| {
        if let Some(edit) = view.settings.provider_edit.as_mut() {
            edit.kind = kind;
        }
        cx.notify();
    });
}
