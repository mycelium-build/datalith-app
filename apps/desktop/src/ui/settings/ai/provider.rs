//! The provider edit dialog: create, edit and delete a provider, and keep its API key in the OS keychain.

use gpui_kit::base::FocusTrapElement as _;
use gpui_kit::base::actions::Cancel;
use gpui_kit::component::{
    ActiveTheme as _, Sizable,
    button::{Button, ButtonVariants as _},
    input::{Input, InputState},
    menu::{DropdownMenu as _, PopupMenuItem},
    v_flex,
};
use gpui_kit::{
    Anchor, AnyElement, AppContext, Context, Entity, Focusable, InteractiveElement, IntoElement,
    ParentElement, StatefulInteractiveElement, Styled, Window, prelude::FluentBuilder as _, px,
    rems,
};

use datalith_ai::{ApiKind, Provider, keys};

use super::dialog::{dialog_footer, dialog_header, field, hint};
use super::{ProviderEdit, ProviderTarget, kind_label, load_config, report};
use crate::app::ai;
use crate::ui::settings::SettingsView;
use crate::ui::{DatalithView, modal};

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
        let config = load_config();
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
            report(window, cx, "the provider needs a name");
            return;
        }
        if base_url.is_empty() {
            report(window, cx, "the provider needs a base URL");
            return;
        }
        let mut config = load_config();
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
                report(window, cx, &error.to_string());
                return;
            }
        }
        if !key.is_empty()
            && let Err(error) = keys::set(&name, &key)
        {
            report(window, cx, &error.to_string());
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
            report(window, cx, &error.to_string());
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
            report(window, cx, &error.to_string());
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
        let mut config = load_config();
        if let Some(alias) = config
            .models
            .iter()
            .find(|(_, model)| model.provider == name)
            .map(|(alias, _)| alias.clone())
        {
            report(
                window,
                cx,
                &format!("provider {name} is used by model {alias}"),
            );
            return;
        }
        let Some(provider) = config.providers.remove(name) else {
            return;
        };
        drop(provider);
        if let Err(error) = ai::save_config(&config) {
            report(window, cx, &error.to_string());
            return;
        }
        if let Err(error) = keys::delete(name) {
            report(window, cx, &error.to_string());
        }
        cx.notify();
    }
}

/// The provider edit dialog.
pub(super) fn render_provider_edit(edit: &ProviderEdit, cx: &Context<DatalithView>) -> AnyElement {
    let focus_handle = edit.focus_handle.clone();
    let title = if edit.original.is_some() {
        "Edit provider"
    } else {
        "Add provider"
    };
    modal::backdrop(
        "provider-backdrop",
        cx,
        DatalithView::close_provider_edit_proxy,
    )
    .p(px(32.))
    .bg(cx.theme().overlay)
    .on_click(cx.listener(|view: &mut DatalithView, _, window, cx| {
        view.settings.close_provider_edit(window, cx);
    }))
    .child(
        modal::panel("provider-panel", cx)
            .w(rems(40.))
            .max_w_full()
            .track_focus(&focus_handle)
            .on_action(
                cx.listener(|view: &mut DatalithView, _: &Cancel, window, cx| {
                    view.settings.close_provider_edit(window, cx);
                }),
            )
            .child(
                v_flex()
                    .w_full()
                    .p_4()
                    .gap_3()
                    .child(dialog_header(
                        title,
                        DatalithView::close_provider_edit_proxy,
                        cx,
                    ))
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
                    ))
                    .when(edit.original.is_some(), |this| {
                        this.child(
                            Button::new("clear-provider-key")
                                .ghost()
                                .small()
                                .label("Clear stored key")
                                .on_click(cx.listener(|view: &mut DatalithView, _, window, cx| {
                                    view.settings.clear_provider_key(window, cx);
                                })),
                        )
                    })
                    .child(dialog_footer(
                        DatalithView::close_provider_edit_proxy,
                        DatalithView::save_provider_edit_proxy,
                        cx,
                    )),
            )
            .focus_trap("provider-edit-focus", &focus_handle),
    )
    .into_any_element()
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

impl DatalithView {
    /// Close the provider dialog, as a fn pointer for the modal backdrop.
    pub(crate) fn close_provider_edit_proxy(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.settings.close_provider_edit(window, cx);
    }

    /// Save the provider dialog, as a fn pointer for the dialog footer.
    pub(crate) fn save_provider_edit_proxy(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings.save_provider_edit(window, cx);
    }
}
