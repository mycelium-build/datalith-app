//! Search settings page items:
//! result limit, hybrid ratio, embedding model, auto-update, and per-vault vector database management.

use conv::ConvUtil as _;
use gpui_kit::base::Disableable as _;
use gpui_kit::component::setting::{NumberFieldOptions, SettingField, SettingItem};
use gpui_kit::component::{
    ActiveTheme, IconName, Sizable,
    button::{Button, ButtonVariants as _},
    h_flex, v_flex,
};
use gpui_kit::{
    AnyElement, Context, Entity, InteractiveElement, IntoElement, ParentElement, SharedString,
    Styled, Task, div,
};

use datalith_ai::{
    AutoUpdateMode, Capability, DEFAULT_DEBOUNCE_SECS, DEFAULT_HYBRID_WEIGHT, DEFAULT_SEARCH_LIMIT,
    MAX_DEBOUNCE_SECS, MAX_HYBRID_WEIGHT, MAX_SEARCH_LIMIT, MIN_DEBOUNCE_SECS, MIN_HYBRID_WEIGHT,
    MIN_SEARCH_LIMIT, active_store_id,
};
use datalith_vault::vectors::VectorStoreInfo;

use super::cached_vector_stores;
use super::vectors::{VectorDeleteTarget, VectorEditTarget};
use crate::app::{AppState, vectors};
use crate::ui::DatalithView;
use crate::ui::settings::SettingsView;
use crate::ui::settings::ai_config::{
    cached_config, load_config_app, model_options_for, optional_text, update_config,
};
use crate::ui::settings::form::muted_empty;

impl SettingsView {
    pub(super) fn search_limit_item() -> SettingItem {
        SettingItem::new(
            "Result Limit",
            SettingField::number_input(
                NumberFieldOptions {
                    min: MIN_SEARCH_LIMIT.approx_as::<f64>().unwrap_or(1.0),
                    max: MAX_SEARCH_LIMIT.approx_as::<f64>().unwrap_or(500.0),
                    step: 5.0,
                },
                |_| {
                    let limit = cached_config().search.limit.unwrap_or(DEFAULT_SEARCH_LIMIT);
                    u32::try_from(limit).map_or_else(
                        |_| DEFAULT_SEARCH_LIMIT.approx_as::<f64>().unwrap_or(25.0),
                        f64::from,
                    )
                },
                |value: f64, cx| {
                    let Ok(limit) = value.round().approx_as::<usize>() else {
                        return;
                    };
                    update_config(cx, |config| config.set_search_limit(limit));
                },
            ),
        )
        .description("Maximum number of results returned by Text, Hybrid, and Semantic search.")
    }

    pub(super) fn hybrid_ratio_item() -> SettingItem {
        SettingItem::new(
            "Hybrid Ratio",
            SettingField::number_input(
                NumberFieldOptions {
                    min: MIN_HYBRID_WEIGHT,
                    max: MAX_HYBRID_WEIGHT,
                    step: 0.05,
                },
                |_| {
                    cached_config()
                        .search
                        .hybrid_weight
                        .unwrap_or(DEFAULT_HYBRID_WEIGHT)
                },
                |value: f64, cx| {
                    let rounded = (value * 100.0).round() / 100.0;
                    update_config(cx, |config| config.set_hybrid_weight(rounded));
                },
            ),
        )
        .description(
            "Balance between keyword and semantic search (0 = full text, 1 = full semantic).",
        )
    }

    /// The embedding model semantic and hybrid search use.
    pub(super) fn search_model_item() -> SettingItem {
        SettingItem::new(
            "Embedding Model",
            SettingField::dropdown(
                model_options_for(Capability::Embedding),
                |_| cached_config().search.model.unwrap_or_default().into(),
                |value: SharedString, cx| {
                    update_config(cx, |config| {
                        config.set_search_model(optional_text(value.as_str()).as_deref())
                    });
                    Self::invalidate_vector_stores_cache();
                    if let Some(view) = AppState::view(cx) {
                        view.update(cx, |view, cx| {
                            view.vector_debounce_task = Task::ready(());
                            view.vector_sync_dirty = false;
                            let catalog = view.vault_catalog.clone();
                            view.palette
                                .refresh_vector_availability(catalog.as_ref(), cx);
                            vectors::startup_vector_sync(view, cx);
                            cx.notify();
                        });
                    }
                },
            ),
        )
        .description("The embedding model used for semantic and hybrid search. Selecting a model picks its matching vector DB.")
    }

    /// How the active vector database stays in sync with vault edits.
    pub(super) fn auto_update_item() -> SettingItem {
        SettingItem::new(
            "Auto-update",
            SettingField::dropdown(
                vec![
                    (
                        "debounced".into(),
                        "Debounced (on startup & after edits)".into(),
                    ),
                    ("manual".into(), "Manual only".into()),
                ],
                |_| {
                    let mode = cached_config().search.auto_update.unwrap_or_default();
                    match mode {
                        AutoUpdateMode::Debounced => "debounced",
                        AutoUpdateMode::Manual => "manual",
                    }
                    .into()
                },
                |value: SharedString, cx| {
                    let mode = if value.as_str() == "manual" {
                        AutoUpdateMode::Manual
                    } else {
                        AutoUpdateMode::Debounced
                    };
                    update_config(cx, |config| {
                        config.set_auto_update(mode);
                        Ok(())
                    });
                },
            ),
        )
        .description("Automatically embed new and changed notes for the active embedding model.")
    }

    /// Debounce delay before re-embedding edited notes.
    pub(super) fn debounce_delay_item() -> SettingItem {
        SettingItem::new(
            "Update Delay (seconds)",
            SettingField::number_input(
                NumberFieldOptions {
                    min: MIN_DEBOUNCE_SECS.approx_as::<f64>().unwrap_or(5.0),
                    max: MAX_DEBOUNCE_SECS.approx_as::<f64>().unwrap_or(3600.0),
                    step: 15.0,
                },
                |_| {
                    let secs = cached_config()
                        .search
                        .debounce_secs
                        .unwrap_or(DEFAULT_DEBOUNCE_SECS);
                    secs.approx_as::<f64>().unwrap_or(60.0)
                },
                |value: f64, cx| {
                    let Ok(secs) = value.round().approx_as::<u64>() else {
                        return;
                    };
                    update_config(cx, |config| config.set_debounce_secs(secs));
                },
            ),
        )
        .description("Wait time after the last note edit before updating the active vector DB.")
    }

    /// Per-vault vector databases: status, build, configure (chunk size & dims), regen, delete.
    pub(super) fn vector_stores_item(cx: &Context<DatalithView>) -> SettingItem {
        let view = cx.entity();
        SettingItem::render(move |_options, _window, cx| {
            let (vault_root, sync_store_id, sync_progress) = {
                let state = view.read(cx);
                let sync_info = state.vector_sync.as_ref().map(|sync| {
                    (sync.store_id.clone(), sync.done, sync.total, sync.is_regen)
                });
                (
                    state.root_path.clone(),
                    sync_info.as_ref().map(|(id, _, _, _)| id.clone()),
                    sync_info,
                )
            };
            let Some(vault_root) = vault_root else {
                return muted_empty("Open a vault to manage its vector databases.", cx)
                    .into_any_element();
            };
            let config = cached_config();
            let search_config = vectors::cached_search_config(&vault_root);
            let active_model = search_config.model;
            let active_id = active_model.as_ref().map(active_store_id);
            let stores = cached_vector_stores(&vault_root);
            let active_has_store = active_id
                .as_deref()
                .is_some_and(|id| stores.iter().any(|s| s.store_id == id));

            let mut list = v_flex().w_full().gap_2();
            if let Some((ref id, done, total, is_regen)) = sync_progress {
                let verb = if is_regen { "Regenerating" } else { "Updating" };
                let label = if total > 0 {
                    format!("{verb} {id} ({done}/{total} notes)…")
                } else {
                    format!("{verb} {id}…")
                };
                list = list.child(div().text_sm().text_color(cx.theme().info).child(label));
            }
            if stores.is_empty() {
                list = list.child(muted_empty(
                    "No vector databases built for this vault yet.",
                    cx,
                ));
            }
            for info in &stores {
                let is_active = active_id.as_deref() == Some(info.store_id.as_str());
                let is_busy = sync_store_id.as_deref() == Some(info.store_id.as_str());
                let can_regen =
                    vectors::resolve_model_for_store(&config, &info.provider, &info.model_id)
                        .is_some();
                list = list.child(vector_store_row(
                    info,
                    is_active,
                    is_busy,
                    can_regen,
                    &view,
                    cx,
                ));
            }
            if active_model.is_some() && !active_has_store {
                list = list.child(build_active_vector_button(sync_store_id.is_some(), &view));
            } else if active_model.is_none() && stores.is_empty() {
                list = list.child(muted_empty(
                    "Pick an embedding model above to build a vector database.",
                    cx,
                ));
            }
            list.into_any_element()
        })
        .description(
            "One Turso vector database per embedding model. Switching the embedding model picks its matching database.",
        )
    }
}

fn build_active_vector_button(busy: bool, view: &Entity<DatalithView>) -> Button {
    Button::new("build-active-vector-db")
        .outline()
        .small()
        .disabled(busy)
        .icon(IconName::Plus)
        .label("Build vector DB for active model")
        .on_click({
            let view = view.clone();
            move |_, _, cx| {
                view.update(cx, |view, cx| {
                    view.settings.search.edit_target = Some(VectorEditTarget::BuildActive);
                    cx.notify();
                });
            }
        })
}

fn vector_store_row(
    info: &VectorStoreInfo,
    is_active: bool,
    is_busy: bool,
    can_regen: bool,
    view: &Entity<DatalithView>,
    cx: &gpui_kit::App,
) -> AnyElement {
    let store_id = info.store_id.clone();
    let dims = match (info.requested_dimensions, info.dimensions) {
        (None, 0) => "auto".to_string(),
        (None, actual) => format!("{actual} (auto)"),
        (Some(req), _) => req.to_string(),
    };
    let active_tag = if is_active { " · Active" } else { "" };
    let title = format!("{} · {}{active_tag}", info.model_id, info.provider);
    let details = format!(
        "{} · dims {dims} · chunk {} · {} notes / {} chunks · {}",
        info.store_id,
        info.chunk_size,
        info.document_count,
        info.chunk_count,
        format_bytes(info.size_bytes),
    );
    h_flex()
        .id(SharedString::from(format!("vector-store-{store_id}")))
        .w_full()
        .justify_between()
        .items_center()
        .gap_2()
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .child(div().text_sm().child(title))
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(details),
                ),
        )
        .child(vector_store_actions(info, is_busy, can_regen, view))
        .into_any_element()
}

fn vector_store_actions(
    info: &VectorStoreInfo,
    is_busy: bool,
    can_regen: bool,
    view: &Entity<DatalithView>,
) -> impl IntoElement {
    let store_id = info.store_id.clone();
    let provider = info.provider.clone();
    let model_id = info.model_id.clone();
    let store_config = info.config();
    let label = format!("{} ({})", info.model_id, info.provider);

    h_flex()
        .gap_1()
        .child(
            Button::new(SharedString::from(format!("config-vector-{store_id}")))
                .ghost()
                .small()
                .disabled(is_busy || !can_regen)
                .label("Configure")
                .on_click({
                    let view = view.clone();
                    let store_id = store_id.clone();
                    move |_, _, cx| {
                        view.update(cx, |view, cx| {
                            view.settings.search.edit_target =
                                Some(VectorEditTarget::Configure(store_id.clone()));
                            cx.notify();
                        });
                    }
                }),
        )
        .child(
            Button::new(SharedString::from(format!("regen-vector-{store_id}")))
                .ghost()
                .small()
                .disabled(is_busy || !can_regen)
                .label("Regen")
                .on_click({
                    let view = view.clone();
                    move |_, _, cx| {
                        let Some(config) = load_config_app(cx) else {
                            return;
                        };
                        let Some(model) =
                            vectors::resolve_model_for_store(&config, &provider, &model_id)
                        else {
                            return;
                        };
                        if let Some(catalog) = view.read(cx).vault_catalog.clone() {
                            vectors::start_regen(catalog, model, store_config, cx);
                        }
                    }
                }),
        )
        .child(
            Button::new(SharedString::from(format!("delete-vector-{store_id}")))
                .ghost()
                .small()
                .disabled(is_busy)
                .label("Delete")
                .on_click({
                    let view = view.clone();
                    move |_, _, cx| {
                        view.update(cx, |view, cx| {
                            view.settings.search.delete_target = Some(VectorDeleteTarget {
                                store_id: store_id.clone(),
                                label: label.clone(),
                            });
                            cx.notify();
                        });
                    }
                }),
        )
}

fn format_bytes(bytes: u64) -> String {
    const KIB: u64 = 1024;
    const MIB: u64 = 1024 * 1024;
    if bytes >= MIB {
        let whole = bytes / MIB;
        let tenths = (bytes % MIB).saturating_mul(10) / MIB;
        format!("{whole}.{tenths} MiB")
    } else if bytes >= KIB {
        let whole = bytes / KIB;
        format!("{whole} KiB")
    } else {
        format!("{bytes} B")
    }
}
