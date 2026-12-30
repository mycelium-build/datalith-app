//! Sorting settings page: decision model, walk behavior, and per-vault sorting rules.

mod folder;
mod items;

use std::path::{Path, PathBuf};

use gpui_kit::component::WindowExt as _;
use gpui_kit::component::input::{Textarea, TextareaState};
use gpui_kit::component::setting::SettingGroup;
use gpui_kit::{
    AnyElement, AppContext, Context, Entity, FocusHandle, Focusable, IntoElement, Window, div, rems,
};

use datalith_ai::VaultSortingConfig;
use datalith_ui::modal::Dialog;

use self::folder::{FolderEdit, FolderTarget};
use super::SettingsView;
use super::form::{field, hint};
use crate::ui::DatalithView;
use crate::ui::notifications;

/// Dialog state owned by the Sorting settings page.
#[derive(Default)]
pub(super) struct SortingSettingsState {
    folder_edit_target: Option<FolderTarget>,
    folder_edit: Option<FolderEdit>,
    instructions_edit_target: Option<InstructionsTarget>,
    instructions_edit: Option<InstructionsEdit>,
}

/// Marker for opening the vault extra-instructions edit dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct InstructionsTarget;

/// The open vault extra-instructions edit dialog.
pub(super) struct InstructionsEdit {
    vault_root: PathBuf,
    text: Entity<TextareaState>,
    focus_handle: FocusHandle,
}

impl SortingSettingsState {
    pub(super) const fn has_overlay(&self) -> bool {
        self.folder_edit.is_some() || self.instructions_edit.is_some()
    }

    pub(super) fn render_overlay(&self, cx: &Context<DatalithView>) -> AnyElement {
        if let Some(edit) = &self.folder_edit {
            return folder::render_folder_edit(edit, cx);
        }
        if let Some(edit) = &self.instructions_edit {
            return render_instructions_edit(edit, cx);
        }
        div().into_any_element()
    }

    pub(super) fn ensure_edits(
        &mut self,
        vault_root: Option<&Path>,
        window: &mut Window,
        cx: &mut Context<DatalithView>,
    ) {
        self.ensure_folder_edit(vault_root, window, cx);
        self.ensure_instructions_edit(vault_root, window, cx);
    }

    fn ensure_instructions_edit(
        &mut self,
        vault_root: Option<&Path>,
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
        let Some(vault_root) = vault_root.map(Path::to_path_buf) else {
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
        vault_root: &Path,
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
}

impl SettingsView {
    pub(super) fn sorting_groups(cx: &Context<DatalithView>) -> Vec<SettingGroup> {
        vec![
            SettingGroup::new().title("Sorting").items(vec![
                Self::sorting_model_item(),
                Self::max_depth_item(),
                Self::branching_item(),
                Self::branch_margin_item(),
            ]),
            SettingGroup::new().title("Vault Sorting").items(vec![
                Self::extra_instructions_item(cx),
                Self::inbox_folders_item(cx),
                Self::excluded_folders_item(cx),
                Self::folder_purposes_item(cx),
            ]),
        ]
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
        |view: &mut DatalithView, window, cx| {
            view.settings.sorting.close_instructions_edit(window, cx);
        },
    )
    .title("Extra sorting instructions")
    .w(rems(40.))
    .child(field("Instructions"))
    .child(Textarea::new(&edit.text).h(rems(9.)))
    .child(hint(
        "Appended to the sorting prompt for this vault. Leave empty to clear.",
        cx,
    ))
    .save(|view: &mut DatalithView, window, cx| {
        view.settings.sorting.save_instructions_edit(window, cx);
    })
    .render(cx)
}

struct CachedPurposes {
    vault_root: PathBuf,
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
    vault_root: &Path,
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
    vault_root: PathBuf,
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
    vault_root: &Path,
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
