//! Dialogs for building, configuring (chunk size & overlap), and deleting vector DBs.

use std::path::PathBuf;

use gpui_kit::component::{
    ActiveTheme as _, Sizable as _, WindowExt as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    input::{Input, InputState},
};
use gpui_kit::{
    AnyElement, AppContext, Context, Entity, FocusHandle, Focusable, ParentElement, Styled, Window,
    div, rems,
};

use datalith_ai::{
    DEFAULT_CHUNK_SIZE, MAX_CHUNK_SIZE, MAX_VECTOR_DIMS, MIN_CHUNK_SIZE, MIN_VECTOR_DIMS,
    SearchConfig, SearchOverrides,
};
use datalith_ui::modal::Dialog;
use datalith_vault::vectors::{DEFAULT_CHUNK_OVERLAP, VectorStoreConfig, find_store_by_id};

use super::SearchSettingsState;
use crate::app::vectors;
use crate::ui::DatalithView;
use crate::ui::notifications;
use crate::ui::settings::ai_config::load_config;
use crate::ui::settings::form::{field, hint};

/// Which vector DB dialog to open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum VectorEditTarget {
    /// Build a new vector DB for the currently selected embedding model.
    BuildActive,
    /// Configure chunk size / overlap for an existing vector DB (regenerates on save).
    Configure(String),
}

/// Whether the dialog is creating a new vector DB or configuring an existing one.
#[derive(Clone, Debug)]
enum VectorEditMode {
    Create,
    Existing {
        store_id: String,
        requested_dimensions: Option<usize>,
    },
}

/// Active build/configure dialog state.
pub(super) struct VectorEdit {
    vault_root: PathBuf,
    mode: VectorEditMode,
    title_label: String,
    chunk_size: Entity<InputState>,
    chunk_overlap: Entity<InputState>,
    dimensions: Entity<InputState>,
    focus_handle: FocusHandle,
}

/// Pending confirmation to delete one vector database.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct VectorDeleteTarget {
    pub(super) store_id: String,
    pub(super) label: String,
}

/// Active delete confirmation dialog state.
pub(super) struct VectorDeleteConfirm {
    vault_root: PathBuf,
    store_id: String,
    label: String,
    focus_handle: FocusHandle,
}

impl SearchSettingsState {
    /// Build the pending vector DB build/configure dialog when triggered from Search settings.
    pub(super) fn ensure_vector_edit(
        &mut self,
        vault_root: Option<&std::path::Path>,
        window: &mut Window,
        cx: &mut Context<DatalithView>,
    ) {
        let Some(target) = self.edit_target.clone() else {
            self.edit = None;
            return;
        };
        if self.edit.is_some() {
            return;
        }
        let Some(vault_root) = vault_root.map(std::path::Path::to_path_buf) else {
            self.edit_target = None;
            return;
        };
        let (mode, title_label, init_chunk, init_overlap, init_dims) = match target {
            VectorEditTarget::BuildActive => {
                let search_cfg = SearchConfig::load(Some(&vault_root), &SearchOverrides::default())
                    .unwrap_or_else(|_| SearchConfig {
                        model: None,
                        settings: datalith_ai::SearchSettings::default(),
                    });
                let dims = search_cfg
                    .settings
                    .default_dimensions
                    .map_or_else(|| "auto".to_string(), |d| d.to_string());
                (
                    VectorEditMode::Create,
                    "Build vector database".to_string(),
                    search_cfg.settings.default_chunk_size.to_string(),
                    DEFAULT_CHUNK_OVERLAP.to_string(),
                    dims,
                )
            }
            VectorEditTarget::Configure(id) => {
                let Ok(Some(info)) = find_store_by_id(&vault_root, &id) else {
                    self.edit_target = None;
                    return;
                };
                let dims = match (info.requested_dimensions, info.dimensions) {
                    (None, 0) => "auto".to_string(),
                    (None, actual) => format!("{actual} (auto)"),
                    (Some(req), _) => req.to_string(),
                };
                (
                    VectorEditMode::Existing {
                        store_id: id,
                        requested_dimensions: info.requested_dimensions,
                    },
                    format!("Configure {} ({})", info.model_id, info.provider),
                    info.chunk_size.to_string(),
                    info.chunk_overlap.to_string(),
                    dims,
                )
            }
        };

        let chunk_size = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(init_chunk)
                .placeholder(DEFAULT_CHUNK_SIZE.to_string())
        });
        let chunk_overlap = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(init_overlap)
                .placeholder(DEFAULT_CHUNK_OVERLAP.to_string())
        });
        let dimensions = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(init_dims)
                .placeholder("auto")
        });
        let focus_handle = cx.focus_handle();
        chunk_size.read(cx).focus_handle(cx).focus(window, cx);
        self.edit = Some(VectorEdit {
            vault_root,
            mode,
            title_label,
            chunk_size,
            chunk_overlap,
            dimensions,
            focus_handle,
        });
        cx.notify();
    }

    /// Build the pending delete-vector-DB confirmation dialog.
    pub(super) fn ensure_vector_delete(
        &mut self,
        vault_root: Option<&std::path::Path>,
        window: &mut Window,
        cx: &mut Context<DatalithView>,
    ) {
        let Some(target) = self.delete_target.clone() else {
            self.delete = None;
            return;
        };
        if self.delete.is_some() {
            return;
        }
        let Some(vault_root) = vault_root.map(std::path::Path::to_path_buf) else {
            self.delete_target = None;
            return;
        };
        let focus_handle = cx.focus_handle();
        focus_handle.focus(window, cx);
        self.delete = Some(VectorDeleteConfirm {
            vault_root,
            store_id: target.store_id,
            label: target.label,
            focus_handle,
        });
        cx.notify();
    }

    pub(super) fn close_vector_edit(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<DatalithView>,
    ) {
        self.edit = None;
        self.edit_target = None;
        cx.notify();
    }

    pub(super) fn close_vector_delete(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<DatalithView>,
    ) {
        self.delete = None;
        self.delete_target = None;
        cx.notify();
    }
}

impl DatalithView {
    pub(super) fn submit_vector_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(edit) = self.settings.search.edit.as_ref() else {
            return;
        };
        let Some(catalog) = self.vault_catalog.clone() else {
            window.push_notification(
                notifications::ai_settings_change_rejected("No vault catalog is ready"),
                cx,
            );
            return;
        };
        let chunk_raw = edit.chunk_size.read(cx).value().trim().to_string();
        let overlap_raw = edit.chunk_overlap.read(cx).value().trim().to_string();
        let dims_raw = edit.dimensions.read(cx).value().trim().to_string();
        let vault_root = edit.vault_root.clone();
        let mode = edit.mode.clone();

        let config = match parse_vector_store_config(&chunk_raw, &overlap_raw, &dims_raw, &mode) {
            Ok(config) => config,
            Err(message) => {
                window.push_notification(notifications::ai_settings_change_rejected(&message), cx);
                return;
            }
        };
        let store_id = match &mode {
            VectorEditMode::Create => None,
            VectorEditMode::Existing { store_id, .. } => Some(store_id.as_str()),
        };
        let Some(model) = resolve_edit_model(&vault_root, store_id, window, cx) else {
            return;
        };

        self.settings.search.edit = None;
        self.settings.search.edit_target = None;
        vectors::start_regen_in_view(self, catalog, model, config, cx);
        cx.notify();
    }

    pub(super) fn confirm_vector_delete(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(confirm) = self.settings.search.delete.take() else {
            return;
        };
        self.settings.search.delete_target = None;
        vectors::remove_vector_db_in_view(self, &confirm.vault_root, &confirm.store_id, cx);
    }
}

fn parse_vector_store_config(
    chunk_raw: &str,
    overlap_raw: &str,
    dims_raw: &str,
    mode: &VectorEditMode,
) -> Result<VectorStoreConfig, String> {
    let chunk_size: usize = chunk_raw
        .parse()
        .map_err(|_| "Chunk size must be a whole number".to_string())?;
    if !(MIN_CHUNK_SIZE..=MAX_CHUNK_SIZE).contains(&chunk_size) {
        return Err(format!(
            "Chunk size must be between {MIN_CHUNK_SIZE} and {MAX_CHUNK_SIZE}"
        ));
    }
    let chunk_overlap: usize = overlap_raw
        .parse()
        .map_err(|_| "Chunk overlap must be a whole number".to_string())?;
    let requested_dimensions = match mode {
        VectorEditMode::Existing {
            requested_dimensions,
            ..
        } => *requested_dimensions,
        VectorEditMode::Create => {
            if dims_raw.is_empty() || dims_raw.eq_ignore_ascii_case("auto") {
                None
            } else {
                match dims_raw.parse::<usize>() {
                    Ok(n) if (MIN_VECTOR_DIMS..=MAX_VECTOR_DIMS).contains(&n) => Some(n),
                    _ => {
                        return Err(format!(
                            "Vector dimensions must be `auto` or between {MIN_VECTOR_DIMS} and {MAX_VECTOR_DIMS}"
                        ));
                    }
                }
            }
        }
    };
    Ok(VectorStoreConfig {
        chunk_size,
        chunk_overlap,
        requested_dimensions,
    }
    .normalized())
}

fn resolve_edit_model(
    vault_root: &std::path::Path,
    store_id: Option<&str>,
    window: &mut Window,
    cx: &mut Context<DatalithView>,
) -> Option<datalith_ai::ResolvedModel> {
    if let Some(id) = store_id {
        let Ok(Some(info)) = find_store_by_id(vault_root, id) else {
            window.push_notification(
                notifications::ai_settings_change_rejected("Vector database no longer exists"),
                cx,
            );
            return None;
        };
        let global = load_config(window, cx)?;
        let Some(resolved) =
            vectors::resolve_model_for_store(&global, &info.provider, &info.model_id)
        else {
            window.push_notification(
                notifications::ai_settings_change_rejected(
                    "No configured embedding model matches this vector database",
                ),
                cx,
            );
            return None;
        };
        return Some(resolved);
    }

    match SearchConfig::load(Some(vault_root), &SearchOverrides::default())
        .and_then(|cfg| cfg.require_model().cloned())
    {
        Ok(model) => Some(model),
        Err(error) => {
            window.push_notification(
                notifications::ai_settings_change_rejected(&error.to_string()),
                cx,
            );
            None
        }
    }
}

pub(super) fn render_vector_edit(edit: &VectorEdit, cx: &Context<DatalithView>) -> AnyElement {
    let is_existing = matches!(edit.mode, VectorEditMode::Existing { .. });
    let action_label = if is_existing { "Regenerate" } else { "Build" };
    let note = if is_existing {
        "Saving regenerates this vector database atomically; search stays usable while rebuilding."
    } else {
        "Builds a new Turso vector database for the selected embedding model."
    };

    let footer = h_flex()
        .w_full()
        .justify_end()
        .gap_2()
        .pt_1()
        .child(
            Button::new("vector-edit-cancel")
                .ghost()
                .small()
                .label("Cancel")
                .on_click(cx.listener(|view, _, window, cx| {
                    view.settings.search.close_vector_edit(window, cx);
                })),
        )
        .child(
            Button::new("vector-edit-submit")
                .primary()
                .small()
                .label(action_label)
                .on_click(cx.listener(|view, _, window, cx| {
                    view.submit_vector_edit(window, cx);
                })),
        );

    let dims_hint = if is_existing {
        "Vector dimensions are fixed when the database is created. Delete and rebuild to change them."
    } else {
        "Use `auto` for the model's default dimensions, or a number (e.g. 512)."
    };

    Dialog::new(
        "vector-edit",
        &edit.focus_handle,
        |view: &mut DatalithView, window, cx| view.settings.search.close_vector_edit(window, cx),
    )
    .title(edit.title_label.clone())
    .w(rems(36.))
    .child(field("Chunk size (characters)"))
    .child(Input::new(&edit.chunk_size))
    .child(field("Chunk overlap (characters)"))
    .child(Input::new(&edit.chunk_overlap))
    .child(field("Vector dimensions"))
    .child(Input::new(&edit.dimensions).disabled(is_existing))
    .child(hint(dims_hint, cx))
    .child(hint(note, cx))
    .child(footer)
    .render(cx)
}

pub(super) fn render_vector_delete(
    confirm: &VectorDeleteConfirm,
    cx: &Context<DatalithView>,
) -> AnyElement {
    let footer = h_flex()
        .w_full()
        .justify_end()
        .gap_2()
        .pt_1()
        .child(
            Button::new("vector-delete-cancel")
                .ghost()
                .small()
                .label("Cancel")
                .on_click(cx.listener(|view, _, window, cx| {
                    view.settings.search.close_vector_delete(window, cx);
                })),
        )
        .child(
            Button::new("vector-delete-confirm")
                .danger()
                .small()
                .label("Delete")
                .on_click(cx.listener(|view, _, window, cx| {
                    view.confirm_vector_delete(window, cx);
                })),
        );

    Dialog::new(
        "vector-delete",
        &confirm.focus_handle,
        |view: &mut DatalithView, window, cx| view.settings.search.close_vector_delete(window, cx),
    )
    .title(format!("Delete vector database \"{}\"?", confirm.store_id))
    .w(rems(34.))
    .child(
        div()
            .text_sm()
            .text_color(cx.theme().muted_foreground)
            .child(format!(
                "Removes the local vector database for {}. Your notes are untouched and you can rebuild it anytime.",
                confirm.label
            )),
    )
    .child(footer)
    .render(cx)
}
