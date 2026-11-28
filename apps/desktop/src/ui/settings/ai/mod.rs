//! AI settings page: the provider and model registry, and the feature choices.

mod dialog;
mod items;
mod model;
mod provider;

use gpui_kit::component::WindowExt as _;
use gpui_kit::component::input::InputState;
use gpui_kit::component::setting::SettingGroup;
use gpui_kit::{AnyElement, Context, Entity, FocusHandle, IntoElement, Window, div};

use datalith_ai::{ApiKind, Capability, GlobalConfig};

use super::SettingsView;
use crate::app::ai;
use crate::ui::DatalithView;
use crate::ui::notifications;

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
                .items(vec![Self::models_item(cx)]),
            SettingGroup::new().title("Sorting").items(vec![
                Self::sorting_model_item(),
                Self::min_confidence_item(),
                Self::max_depth_item(),
                Self::config_file_item(),
            ]),
        ]
    }

    /// The edit dialog overlay, shown above the settings panel.
    pub(crate) fn render_ai_edit_overlay(&self, cx: &Context<DatalithView>) -> AnyElement {
        if let Some(edit) = &self.provider_edit {
            return provider::render_provider_edit(edit, cx);
        }
        if let Some(edit) = &self.model_edit {
            return model::render_model_edit(edit, cx);
        }
        div().into_any_element()
    }
}

/// The saved registry, or defaults when the file cannot be read.
fn load_config() -> GlobalConfig {
    ai::load_config().unwrap_or_default()
}

/// Report a failed AI settings change.
fn report(window: &mut Window, cx: &mut Context<DatalithView>, message: &str) {
    window.push_notification(
        notifications::settings_save_failed("AI settings", &anyhow::anyhow!("{message}")),
        cx,
    );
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
