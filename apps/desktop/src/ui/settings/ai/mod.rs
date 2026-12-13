//! AI settings page: the provider and model registry, and the feature choices.

mod dialog;
mod folder;
mod items;
mod model;
mod provider;

pub(super) use folder::{FolderEdit, FolderTarget};

use gpui_kit::component::WindowExt as _;
use gpui_kit::component::input::InputState;
use gpui_kit::component::setting::SettingGroup;
use gpui_kit::{AnyElement, Context, Entity, FocusHandle, IntoElement, Window, div};

use datalith_ai::{AiConfig, ApiKind, Capability, GlobalConfig};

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
                Self::max_depth_item(),
                Self::config_file_item(),
            ]),
            SettingGroup::new().title("Vault Folders").items(vec![
                Self::inbox_folders_item(cx),
                Self::excluded_folders_item(cx),
                Self::folder_purposes_item(cx),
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
        if let Some(edit) = &self.folder_edit {
            return folder::render_folder_edit(edit, cx);
        }
        div().into_any_element()
    }
}

/// The parsed registry cached by file stamp:
/// render paths read this instead of re-parsing `ai.toml` on every frame.
/// Only the stamp (mtime and length) is read per call,
/// the file is parsed again only when the stamp changes.
struct CachedConfig {
    stamp: Option<(std::time::SystemTime, u64)>,
    config: Option<GlobalConfig>,
    error: Option<String>,
    reported: bool,
}

thread_local! {
    static CONFIG_CACHE: std::cell::RefCell<Option<CachedConfig>> =
        const { std::cell::RefCell::new(None) };
}

/// `(mtime, len)` of `ai.toml`, `None` when the file is absent or unstatable.
fn config_stamp() -> Option<(std::time::SystemTime, u64)> {
    let path = AiConfig::global_file()?;
    let metadata = std::fs::metadata(&path).ok()?;
    let modified = metadata.modified().ok()?;
    Some((modified, metadata.len()))
}

/// The cached registry, refreshing only when `ai.toml` changed on disk.
/// On a load error the registry is `None` and the error is kept for reporting.
fn refresh_config() -> (Option<GlobalConfig>, Option<String>) {
    let stamp = config_stamp();
    CONFIG_CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        let stale = cache.as_ref().is_none_or(|cached| cached.stamp != stamp);
        if stale {
            let (config, error) = match ai::load_config() {
                Ok(config) => (Some(config), None),
                Err(error) => (None, Some(error.to_string())),
            };
            *cache = Some(CachedConfig {
                stamp,
                config,
                error,
                reported: false,
            });
        }
        cache.as_ref().map_or((None, None), |cached| {
            (cached.config.clone(), cached.error.clone())
        })
    })
}

/// The cached registry for render paths: defaults on a load error, never a save.
/// Errors are surfaced by [`load_config`] on the next edit.
fn cached_config() -> GlobalConfig {
    refresh_config().0.unwrap_or_default()
}

/// The saved registry for edits, or `None` on a load error:
/// a malformed `ai.toml` is reported through a notification
/// and never replaced by defaults,
/// so a later save cannot wipe the registry.
/// Each distinct broken file is reported once, not once per frame.
fn load_config(window: &mut Window, cx: &mut Context<DatalithView>) -> Option<GlobalConfig> {
    let (config, error) = refresh_config();
    if let Some(error) = error {
        let unreported = CONFIG_CACHE.with(|cache| {
            let mut cache = cache.borrow_mut();
            cache.as_mut().is_some_and(|cached| {
                let unreported = !cached.reported;
                cached.reported = true;
                unreported
            })
        });
        if unreported {
            window.push_notification(
                notifications::ai_config_load_failed(&anyhow::anyhow!("{error}")),
                cx,
            );
        }
        return None;
    }
    config
}

/// [`load_config`] for handlers that only have an `App` context.
fn load_config_app(cx: &mut gpui_kit::App) -> Option<GlobalConfig> {
    let (config, error) = refresh_config();
    if let Some(error) = error {
        let unreported = CONFIG_CACHE.with(|cache| {
            let mut cache = cache.borrow_mut();
            cache.as_mut().is_some_and(|cached| {
                let unreported = !cached.reported;
                cached.reported = true;
                unreported
            })
        });
        if unreported {
            notifications::push_window_notification(
                cx,
                notifications::ai_config_load_failed(&anyhow::anyhow!("{error}")),
            );
        }
        return None;
    }
    config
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

struct CachedPurposes {
    vault_root: std::path::PathBuf,
    stamp: Option<(std::time::SystemTime, u64)>,
    purposes: datalith_ai::Purposes,
}

thread_local! {
    static PURPOSES_CACHE: std::cell::RefCell<Option<CachedPurposes>> =
        const { std::cell::RefCell::new(None) };
}

/// Cached vault folder rules, re-parsed only when `<vault>/.datalith/folders.toml` changes.
pub(super) fn cached_purposes(vault_root: &std::path::Path) -> datalith_ai::Purposes {
    let file = vault_root
        .join(datalith_vault::DATALITH_DIR_NAME)
        .join(datalith_ai::sorting::purposes::PURPOSES_FILE);
    let stamp = std::fs::metadata(&file)
        .ok()
        .and_then(|meta| Some((meta.modified().ok()?, meta.len())));
    PURPOSES_CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        let stale = cache
            .as_ref()
            .is_none_or(|cached| cached.vault_root != vault_root || cached.stamp != stamp);
        if stale {
            let purposes = datalith_ai::Purposes::load(vault_root).unwrap_or_default();
            *cache = Some(CachedPurposes {
                vault_root: vault_root.to_path_buf(),
                stamp,
                purposes,
            });
        }
        cache
            .as_ref()
            .map_or_else(datalith_ai::Purposes::default, |cached| {
                cached.purposes.clone()
            })
    })
}
