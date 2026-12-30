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

use super::{AiSettingsState, ProviderEdit, ProviderTarget, kind_label};
use crate::app::ai;
use crate::ui::DatalithView;
use crate::ui::notifications;
use crate::ui::settings::ai_config::{invalidate_config_cache, load_config};
use crate::ui::settings::form::{field, hint};

impl AiSettingsState {
    /// Build the pending provider dialog, like the rename and purpose flows:
    /// the list buttons have no window, so the inputs are created during render.
    pub(super) fn ensure_provider_edit(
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
                .placeholder("LM Studio")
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
            clear_key: false,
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
        let Some(mut config) = load_config(window, cx) else {
            return;
        };
        let original = edit.original.clone();
        let clear_key = edit.clear_key;
        let provider = Provider {
            kind: edit.kind,
            base_url,
        };
        if let Err(error) = config.put_provider(original.as_deref(), &name, provider) {
            window.push_notification(
                notifications::ai_settings_change_rejected(&error.to_string()),
                cx,
            );
            return;
        }
        if let Err(error) = ai::save_config(&config) {
            window.push_notification(notifications::ai_config_save_failed(&error), cx);
            return;
        }
        invalidate_config_cache();
        // The keychain follows the saved file, never the other way around.
        let renamed = original.filter(|original| original != &name);
        let keychain = if !key.is_empty() {
            renamed
                .map_or(Ok(()), |original| keys::delete(&original))
                .and_then(|()| keys::set(&name, &key))
        } else if clear_key {
            let target = renamed.as_deref().unwrap_or(&name);
            keys::delete(target)
        } else {
            renamed.map_or(Ok(()), |original| keys::rename(&original, &name))
        };
        if let Err(error) = keychain {
            window.push_notification(notifications::ai_config_keychain_failed(&error), cx);
        }
        self.provider_edit = None;
        self.provider_edit_target = None;
        cx.notify();
    }

    /// Stage or unstage deletion of the stored key, applied only when Save runs.
    pub(super) fn toggle_clear_provider_key(
        &mut self,
        window: &mut Window,
        cx: &mut Context<DatalithView>,
    ) {
        let Some(edit) = self.provider_edit.as_mut() else {
            return;
        };
        if edit.original.is_none() {
            return;
        }
        edit.clear_key = !edit.clear_key;
        if edit.clear_key {
            edit.key.update(cx, |key, cx| key.set_value("", window, cx));
        }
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
        if let Err(error) = config.remove_provider(name) {
            window.push_notification(
                notifications::ai_settings_change_rejected(&error.to_string()),
                cx,
            );
            return;
        }
        if let Err(error) = ai::save_config(&config) {
            window.push_notification(notifications::ai_config_save_failed(&error), cx);
            return;
        }
        invalidate_config_cache();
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
    let key_hint = if edit.clear_key {
        "Stored key will be removed when you save. Enter a new key to replace it instead."
    } else {
        "Stored in the OS keychain."
    };
    let dialog = Dialog::new(
        "provider",
        &edit.focus_handle,
        |view: &mut DatalithView, window, cx| view.settings.ai.close_provider_edit(window, cx),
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
    .child(hint(key_hint, cx));
    // Only an existing provider can drop its stored key.
    let dialog = if edit.original.is_some() {
        let label = if edit.clear_key {
            "Keep stored key"
        } else {
            "Clear stored key"
        };
        dialog.child(
            Button::new("clear-provider-key")
                .ghost()
                .small()
                .label(label)
                .on_click(cx.listener(|view: &mut DatalithView, _, window, cx| {
                    view.settings.ai.toggle_clear_provider_key(window, cx);
                })),
        )
    } else {
        dialog
    };
    dialog
        .save(|view: &mut DatalithView, window, cx| {
            view.settings.ai.save_provider_edit(window, cx);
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
        if let Some(edit) = view.settings.ai.provider_edit.as_mut() {
            edit.kind = kind;
        }
        cx.notify();
    });
}
