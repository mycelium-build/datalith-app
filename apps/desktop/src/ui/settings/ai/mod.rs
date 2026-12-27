//! AI settings page: shared provider and model registries backed by `ai.toml`.

mod items;
mod model;
mod provider;

use gpui_kit::component::input::InputState;
use gpui_kit::component::setting::SettingGroup;
use gpui_kit::{AnyElement, Context, Entity, FocusHandle, IntoElement, Window, div};

use datalith_ai::{ApiKind, Capability};

use super::SettingsView;
use crate::ui::DatalithView;

/// Dialog state owned by the AI settings page.
#[derive(Default)]
pub(super) struct AiSettingsState {
    provider_edit_target: Option<ProviderTarget>,
    provider_edit: Option<ProviderEdit>,
    model_edit_target: Option<ModelTarget>,
    model_edit: Option<ModelEdit>,
}

impl AiSettingsState {
    pub(super) const fn has_overlay(&self) -> bool {
        self.provider_edit.is_some() || self.model_edit.is_some()
    }

    pub(super) fn render_overlay(&self, cx: &Context<DatalithView>) -> AnyElement {
        if let Some(edit) = &self.provider_edit {
            return provider::render_provider_edit(edit, cx);
        }
        if let Some(edit) = &self.model_edit {
            return model::render_model_edit(edit, cx);
        }
        div().into_any_element()
    }

    pub(super) fn ensure_edits(&mut self, window: &mut Window, cx: &mut Context<DatalithView>) {
        self.ensure_provider_edit(window, cx);
        self.ensure_model_edit(window, cx);
    }
}

/// Which provider the edit dialog targets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum ProviderTarget {
    /// A provider being created.
    New,
    /// The name of the provider being edited.
    Edit(String),
}

/// Which model the edit dialog targets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum ModelTarget {
    /// A model being created.
    New,
    /// The alias of the model being edited.
    Edit(String),
}

/// The open provider dialog.
pub(super) struct ProviderEdit {
    /// The provider's current name, `None` while creating one.
    original: Option<String>,
    name: Entity<InputState>,
    kind: ApiKind,
    base_url: Entity<InputState>,
    key: Entity<InputState>,
    /// Whether saving should delete the stored keychain entry (unless a new key is typed).
    clear_key: bool,
    focus_handle: FocusHandle,
}

/// The open model dialog.
pub(super) struct ModelEdit {
    /// The model's current alias, `None` while creating one.
    original: Option<String>,
    alias: Entity<InputState>,
    provider: String,
    capability: Capability,
    model_id: Entity<InputState>,
    focus_handle: FocusHandle,
}

impl SettingsView {
    pub(super) fn ai_groups(cx: &Context<DatalithView>) -> Vec<SettingGroup> {
        vec![
            SettingGroup::new()
                .title("Providers")
                .items(vec![Self::providers_item(cx)]),
            SettingGroup::new()
                .title("Models")
                .items(vec![Self::models_item(cx), Self::config_file_item()]),
        ]
    }
}

/// The display name of an API shape.
fn kind_label(kind: ApiKind) -> String {
    match kind {
        ApiKind::SystemOne => "System One".to_string(),
        ApiKind::OpenAi => "OpenAI".to_string(),
    }
}

/// The display name of a capability.
const fn capability_label(capability: Capability) -> &'static str {
    match capability {
        Capability::Decision => "Decision",
        Capability::Embedding => "Embedding",
        Capability::Llm => "LLM",
    }
}
