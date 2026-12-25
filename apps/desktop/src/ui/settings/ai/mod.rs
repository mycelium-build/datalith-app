//! AI settings page: the provider and model registry, and the feature choices.

mod dialog;
mod folder;
mod items;
mod model;
mod provider;

pub(super) use folder::{FolderEdit, FolderTarget};

use gpui_kit::component::WindowExt as _;
use gpui_kit::component::input::{InputState, Textarea, TextareaState};
use gpui_kit::component::setting::SettingGroup;
use gpui_kit::{
    AnyElement, AppContext, Context, Entity, FocusHandle, Focusable, IntoElement, Window, div, rems,
};

use datalith_ai::{ApiKind, Capability, GlobalConfig, VaultSortingConfig};
use datalith_ui::modal::Dialog;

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

/// Marker for opening the vault extra-instructions edit dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct InstructionsTarget;

/// The open vault extra-instructions edit dialog.
pub(super) struct InstructionsEdit {
    vault_root: std::path::PathBuf,
    text: Entity<TextareaState>,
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
                Self::branching_item(),
                Self::branch_margin_item(),
                Self::config_file_item(),
            ]),
            SettingGroup::new().title("Vault Sorting").items(vec![
                Self::extra_instructions_item(cx),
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
        if let Some(edit) = &self.instructions_edit {
            return render_instructions_edit(edit, cx);
        }
        div().into_any_element()
    }

    /// Build the pending extra-instructions dialog when triggered from AI settings.
    pub(crate) fn ensure_instructions_edit(
        &mut self,
        vault_root: Option<&std::path::Path>,
        window: &mut Window,
        cx: &mut Context<DatalithView>,
    ) {
        if self.instructions_edit_target.is_none() {
            self.instructions_edit = None;
            return;
        }
        if self.instructions_edit.is_some() {
            return;
        }
        let Some(vault_root) = vault_root.map(std::path::Path::to_path_buf) else {
            self.instructions_edit_target = None;
            return;
        };
        let initial = match VaultSortingConfig::load(&vault_root) {
            Ok(config) => config.extra_instructions,
            Err(error) => {
                self.instructions_edit_target = None;
                window.push_notification(notifications::ai_config_load_failed(&error), cx);
                return;
            }
        };
        let text = cx.new(|cx| {
            let state = TextareaState::new(window, cx)
                .placeholder("Vault-specific sorting rules (e.g. prefer active project folders)");
            match initial {
                Some(value) => state.default_value(value),
                None => state,
            }
        });
        let focus_handle = cx.focus_handle();
        text.read(cx).focus_handle(cx).focus(window, cx);
        self.instructions_edit = Some(InstructionsEdit {
            vault_root,
            text,
            focus_handle,
        });
        cx.notify();
    }

    fn save_instructions_edit(&mut self, window: &mut Window, cx: &mut Context<DatalithView>) {
        let Some(edit) = self.instructions_edit.as_ref() else {
            return;
        };
        let text = edit.text.read(cx).value().to_string();
        if let Err(error) = VaultSortingConfig::set_extra_instructions(&edit.vault_root, &text) {
            window.push_notification(notifications::ai_config_save_failed(&error), cx);
            return;
        }
        invalidate_vault_sorting_cache();
        self.instructions_edit = None;
        self.instructions_edit_target = None;
        cx.notify();
    }

    fn close_instructions_edit(&mut self, _window: &mut Window, cx: &mut Context<DatalithView>) {
        self.instructions_edit = None;
        self.instructions_edit_target = None;
        cx.notify();
    }

    pub(super) fn clear_extra_instructions(
        vault_root: &std::path::Path,
        window: &mut Window,
        cx: &mut Context<DatalithView>,
    ) {
        if let Err(error) = VaultSortingConfig::set_extra_instructions(vault_root, "") {
            window.push_notification(notifications::ai_config_save_failed(&error), cx);
            return;
        }
        invalidate_vault_sorting_cache();
        cx.notify();
    }

    /// Drop the cached `folders.toml` after a save so same-length edits within one mtime tick are visible.
    pub(crate) fn invalidate_purposes_cache() {
        PURPOSES_CACHE.with(|cache| {
            *cache.borrow_mut() = None;
        });
    }
}

fn render_instructions_edit(edit: &InstructionsEdit, cx: &Context<DatalithView>) -> AnyElement {
    Dialog::new(
        "ai-extra-instructions",
        &edit.focus_handle,
        |view: &mut DatalithView, window, cx| view.settings.close_instructions_edit(window, cx),
    )
    .title("Extra sorting instructions")
    .w(rems(40.))
    .child(dialog::field("Instructions"))
    .child(Textarea::new(&edit.text).h(rems(9.)))
    .child(dialog::hint(
        "Appended to the sorting prompt for this vault. Leave empty to clear.",
        cx,
    ))
    .save(|view: &mut DatalithView, window, cx| {
        view.settings.save_instructions_edit(window, cx);
    })
    .render(cx)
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

/// Drop the cached `ai.toml` after a save so same-length edits within one mtime tick are visible.
fn invalidate_config_cache() {
    CONFIG_CACHE.with(|cache| {
        *cache.borrow_mut() = None;
    });
}

/// `(mtime, len)` of `ai.toml`, `None` when the file is absent or unstatable.
fn config_stamp() -> Option<(std::time::SystemTime, u64)> {
    let path = GlobalConfig::file()?;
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
    purposes: Option<datalith_ai::Purposes>,
    error: Option<String>,
    reported: bool,
}

thread_local! {
    static PURPOSES_CACHE: std::cell::RefCell<Option<CachedPurposes>> =
        const { std::cell::RefCell::new(None) };
}

/// Cached vault folder rules, re-parsed only when `folders.toml` changes.
/// On a load error, reports the failure once via notification and returns `Err(message)`
/// so callers show the error instead of pretending no rules are configured.
pub(super) fn cached_purposes(
    vault_root: &std::path::Path,
    cx: &mut gpui_kit::App,
) -> Result<datalith_ai::Purposes, String> {
    let file = datalith_ai::Purposes::file(vault_root);
    let stamp = std::fs::metadata(&file)
        .ok()
        .and_then(|meta| Some((meta.modified().ok()?, meta.len())));
    let (purposes, error, report_now) = PURPOSES_CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        let stale = cache
            .as_ref()
            .is_none_or(|cached| cached.vault_root != vault_root || cached.stamp != stamp);
        if stale {
            let (purposes, error) = match datalith_ai::Purposes::load(vault_root) {
                Ok(purposes) => (Some(purposes), None),
                Err(error) => (None, Some(error.to_string())),
            };
            *cache = Some(CachedPurposes {
                vault_root: vault_root.to_path_buf(),
                stamp,
                purposes,
                error,
                reported: false,
            });
        }
        cache.as_mut().map_or((None, None, false), |cached| {
            let report_now = cached.error.is_some() && !cached.reported;
            if report_now {
                cached.reported = true;
            }
            (cached.purposes.clone(), cached.error.clone(), report_now)
        })
    });
    if let Some(error) = error {
        if report_now {
            notifications::push_window_notification(
                cx,
                notifications::ai_config_load_failed(&anyhow::anyhow!("{error}")),
            );
        }
        return Err(error);
    }
    Ok(purposes.unwrap_or_default())
}

struct CachedVaultSorting {
    vault_root: std::path::PathBuf,
    stamp: Option<(std::time::SystemTime, u64)>,
    config: Option<VaultSortingConfig>,
    error: Option<String>,
    reported: bool,
}

thread_local! {
    static VAULT_SORTING_CACHE: std::cell::RefCell<Option<CachedVaultSorting>> =
        const { std::cell::RefCell::new(None) };
}

/// Drop the cached `sorting.toml` after a save so same-length edits within one mtime tick are visible.
fn invalidate_vault_sorting_cache() {
    VAULT_SORTING_CACHE.with(|cache| {
        *cache.borrow_mut() = None;
    });
}

/// Cached vault sorting overrides, re-parsed only when `sorting.toml` changes.
/// On a load error, reports the failure once via notification and returns `Err(message)`
/// so callers show the error instead of rendering empty defaults.
pub(super) fn cached_vault_sorting(
    vault_root: &std::path::Path,
    cx: &mut gpui_kit::App,
) -> Result<VaultSortingConfig, String> {
    let file = VaultSortingConfig::file(vault_root);
    let stamp = std::fs::metadata(&file)
        .ok()
        .and_then(|meta| Some((meta.modified().ok()?, meta.len())));
    let (config, error, report_now) = VAULT_SORTING_CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        let stale = cache
            .as_ref()
            .is_none_or(|cached| cached.vault_root != vault_root || cached.stamp != stamp);
        if stale {
            let (config, error) = match VaultSortingConfig::load(vault_root) {
                Ok(config) => (Some(config), None),
                Err(error) => (None, Some(error.to_string())),
            };
            *cache = Some(CachedVaultSorting {
                vault_root: vault_root.to_path_buf(),
                stamp,
                config,
                error,
                reported: false,
            });
        }
        cache.as_mut().map_or((None, None, false), |cached| {
            let report_now = cached.error.is_some() && !cached.reported;
            if report_now {
                cached.reported = true;
            }
            (cached.config.clone(), cached.error.clone(), report_now)
        })
    });
    if let Some(error) = error {
        if report_now {
            notifications::push_window_notification(
                cx,
                notifications::ai_config_load_failed(&anyhow::anyhow!("{error}")),
            );
        }
        return Err(error);
    }
    Ok(config.unwrap_or_default())
}
