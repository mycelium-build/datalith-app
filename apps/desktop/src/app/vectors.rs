//! Background vector database sync, regeneration, deletion, and availability checks.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, SystemTime};

use gpui_kit::{App, Context, Entity, Task};

use datalith_ai::{
    AutoUpdateMode, Capability, GlobalConfig, ResolvedModel, SearchConfig, SearchOverrides,
    SearchSettings, active_store_id, default_store_config, regen_vault_vectors, sync_vault_vectors,
};
use datalith_vault::VaultCatalog;
use datalith_vault::vectors::{
    SyncProgress, VectorStoreConfig, delete_store, find_store_by_id, has_ready_store,
    prune_store_paths,
};

use crate::app::state::AppState;
use crate::ui::DatalithView;
use crate::ui::notifications;
use crate::ui::settings::SettingsView;

/// Tracks an in-flight vector indexing or regeneration job for the open vault.
pub struct VectorSyncState {
    pub id: u64,
    pub store_id: String,
    pub done: usize,
    pub total: usize,
    pub is_regen: bool,
    pub cancel: Arc<AtomicBool>,
    toast: Option<Entity<notifications::LiveNotificationMessage>>,
}

struct CachedSearchConfig {
    vault_root: PathBuf,
    ai_stamp: Option<(SystemTime, u64)>,
    vault_stamp: Option<(SystemTime, u64)>,
    config: SearchConfig,
}

thread_local! {
    static SEARCH_CONFIG_CACHE: RefCell<Option<CachedSearchConfig>> = const { RefCell::new(None) };
}

fn file_stamp(path: Option<&Path>) -> Option<(SystemTime, u64)> {
    let meta = std::fs::metadata(path?).ok()?;
    let modified = meta.modified().ok()?;
    Some((modified, meta.len()))
}

/// Drop the cached per-vault [`SearchConfig`] after settings writes.
pub fn invalidate_search_config_cache() {
    SEARCH_CONFIG_CACHE.with(|cache| {
        *cache.borrow_mut() = None;
    });
}

/// Stamp-cached per-vault [`SearchConfig`] (`ai.toml` + `<vault>/.datalith/[<channel>/]search.toml`).
///
/// Re-parses TOML only when the vault changes or either config file's `(mtime, len)` changes.
#[must_use]
pub fn cached_search_config(vault_root: &Path) -> SearchConfig {
    let ai_file = GlobalConfig::file();
    let vault_file = datalith_vault::environment::vault_dir(vault_root)
        .ok()
        .map(|dir| dir.join("search.toml"));
    let ai_stamp = file_stamp(ai_file.as_deref());
    let vault_stamp = file_stamp(vault_file.as_deref());

    SEARCH_CONFIG_CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        let stale = cache.as_ref().is_none_or(|cached| {
            cached.vault_root != vault_root
                || cached.ai_stamp != ai_stamp
                || cached.vault_stamp != vault_stamp
        });
        if stale {
            let config = SearchConfig::load(Some(vault_root), &SearchOverrides::default())
                .unwrap_or_else(|_| SearchConfig {
                    model: None,
                    settings: SearchSettings::default(),
                });
            *cache = Some(CachedSearchConfig {
                vault_root: vault_root.to_path_buf(),
                ai_stamp,
                vault_stamp,
                config,
            });
        }
        cache.as_ref().map_or_else(
            || SearchConfig {
                model: None,
                settings: SearchSettings::default(),
            },
            |cached| cached.config.clone(),
        )
    })
}

/// Whether the active embedding model has a ready vector DB (with indexed chunks) in `vault_root`.
#[must_use]
pub fn has_active_vector_db(vault_root: &Path) -> bool {
    let Ok(config) = SearchConfig::load(Some(vault_root), &SearchOverrides::default()) else {
        return false;
    };
    let Some(model) = config.model else {
        return false;
    };
    has_ready_store(vault_root, &model.provider_name, &model.model_id)
}

/// Resolve an existing vector DB's `(provider, model_id)` to a configured [`ResolvedModel`].
#[must_use]
pub fn resolve_model_for_store(
    config: &GlobalConfig,
    provider_name: &str,
    model_id: &str,
) -> Option<ResolvedModel> {
    config
        .models
        .iter()
        .find(|(_, model)| {
            model.capability == Capability::Embedding
                && model.provider == provider_name
                && model.model_id == model_id
        })
        .and_then(|(alias, model)| {
            config
                .providers
                .get(&model.provider)
                .map(|provider| ResolvedModel {
                    provider_name: model.provider.clone(),
                    provider: provider.clone(),
                    model_alias: alias.clone(),
                    model_id: model.model_id.clone(),
                    capability: model.capability,
                })
        })
}

/// Immediately prune removed vault paths from the active model's vector DB on a background thread.
pub fn prune_removed_paths(catalog: &VaultCatalog, removed: Vec<PathBuf>, cx: &App) {
    if removed.is_empty() {
        return;
    }
    let root = catalog.root();
    let config = cached_search_config(&root);
    let Some(model) = config.model else {
        return;
    };
    let id = active_store_id(&model);
    let catalog = catalog.clone();
    cx.background_executor()
        .spawn(async move {
            if let Err(error) = prune_store_paths(&catalog, &id, &removed) {
                eprintln!("Failed to prune removed paths from vector DB {id}: {error}");
            }
        })
        .detach();
}

/// Trigger startup (or follow-up) incremental sync if `auto_update == Debounced` and the active model has a DB.
pub fn startup_vector_sync(view: &mut DatalithView, cx: &mut Context<DatalithView>) {
    let Some(catalog) = view.vault_catalog.clone() else {
        return;
    };
    let root = catalog.root();
    let Ok(config) = SearchConfig::load(Some(&root), &SearchOverrides::default()) else {
        return;
    };
    if config.settings.auto_update != AutoUpdateMode::Debounced {
        return;
    }
    let Some(model) = config.model else {
        return;
    };
    let id = active_store_id(&model);
    if find_store_by_id(&root, &id).ok().flatten().is_none() {
        return;
    }
    let default_cfg = default_store_config(&config.settings);
    start_vector_job(view, catalog, model, default_cfg, false, false, cx);
}

/// Schedule (or reset) the debounced auto-sync timer after vault file edits.
pub fn schedule_debounced_sync(view: &mut DatalithView, cx: &Context<DatalithView>) {
    let Some(catalog) = view.vault_catalog.clone() else {
        view.vector_debounce_task = Task::ready(());
        return;
    };
    let root = catalog.root();
    let config = cached_search_config(&root);
    if config.settings.auto_update != AutoUpdateMode::Debounced {
        view.vector_debounce_task = Task::ready(());
        return;
    }
    let Some(model) = config.model else {
        view.vector_debounce_task = Task::ready(());
        return;
    };
    let id = active_store_id(&model);
    if find_store_by_id(&root, &id).ok().flatten().is_none() {
        view.vector_debounce_task = Task::ready(());
        return;
    }
    let delay = Duration::from_secs(config.settings.debounce_secs);
    let expected_root = root;
    let expected_generation = view.vault_load_generation;
    view.vector_debounce_task = cx.spawn(async move |this, cx| {
        cx.background_executor().timer(delay).await;
        let _ = this.update(cx, |view, cx| {
            if view.root_path.as_deref() != Some(expected_root.as_path())
                || view.vault_load_generation != expected_generation
            {
                return;
            }
            if view.vector_sync.is_some() {
                view.vector_sync_dirty = true;
                return;
            }
            // Re-validate active model and DB existence when the timer fires
            // so a deleted DB or inactive model is never silently recreated.
            let Ok(fresh_config) =
                SearchConfig::load(Some(&expected_root), &SearchOverrides::default())
            else {
                return;
            };
            if fresh_config.settings.auto_update != AutoUpdateMode::Debounced {
                return;
            }
            let Some(active_model) = fresh_config.model else {
                return;
            };
            let active_id = active_store_id(&active_model);
            if find_store_by_id(&expected_root, &active_id)
                .ok()
                .flatten()
                .is_none()
            {
                return;
            }
            let Some(current_catalog) = view.vault_catalog.clone() else {
                return;
            };
            let default_cfg = default_store_config(&fresh_config.settings);
            start_vector_job(
                view,
                current_catalog,
                active_model,
                default_cfg,
                false,
                false,
                cx,
            );
        });
    });
}

/// Start an explicit build or atomic regeneration of a vector DB from an `App` context.
pub fn start_regen(
    catalog: VaultCatalog,
    model: ResolvedModel,
    store_config: VectorStoreConfig,
    cx: &mut App,
) {
    let Some(view) = AppState::view(cx) else {
        return;
    };
    view.update(cx, |view, cx| {
        start_regen_in_view(view, catalog, model, store_config, cx);
    });
}

/// Start an explicit build or atomic regeneration of a vector DB when already updating `DatalithView`.
pub fn start_regen_in_view(
    view: &mut DatalithView,
    catalog: VaultCatalog,
    model: ResolvedModel,
    store_config: VectorStoreConfig,
    cx: &mut Context<DatalithView>,
) {
    start_vector_job(view, catalog, model, store_config, true, true, cx);
}

/// Delete a vector DB by id while updating `DatalithView` and refresh settings & palette state.
pub fn remove_vector_db_in_view(
    view: &mut DatalithView,
    vault_root: &Path,
    store_id: &str,
    cx: &mut Context<DatalithView>,
) {
    view.vector_debounce_task = Task::ready(());
    view.vector_sync_dirty = false;
    if view
        .vector_sync
        .as_ref()
        .is_some_and(|state| state.store_id == store_id)
        && let Some(state) = view.vector_sync.take()
    {
        state.cancel.store(true, Ordering::Relaxed);
        notifications::remove_vector_sync_notification(state.id, cx);
    }

    if let Some(catalog) = &view.vault_catalog {
        catalog.evict_vector_store(store_id);
    }
    match delete_store(vault_root, store_id) {
        Ok(_) => {
            SettingsView::invalidate_vector_stores_cache();
            let catalog = view.vault_catalog.clone();
            view.palette
                .refresh_vector_availability(catalog.as_ref(), cx);
            notifications::push_window_notification(
                cx,
                notifications::vector_store_deleted(store_id),
            );
            cx.notify();
        }
        Err(error) => {
            notifications::push_window_notification(
                cx,
                notifications::vector_store_delete_failed(store_id, &error),
            );
        }
    }
}

/// Cancel any currently running vector sync or regeneration job on `view` and clear pending debounce.
pub fn cancel_active_sync(view: &mut DatalithView, cx: &mut App) {
    view.vector_debounce_task = Task::ready(());
    view.vector_sync_dirty = false;
    if let Some(state) = view.vector_sync.take() {
        state.cancel.store(true, Ordering::Relaxed);
        notifications::remove_vector_sync_notification(state.id, cx);
    }
}

fn start_vector_job(
    view: &mut DatalithView,
    catalog: VaultCatalog,
    model: ResolvedModel,
    store_config: VectorStoreConfig,
    is_regen: bool,
    notify_when_empty: bool,
    cx: &mut Context<DatalithView>,
) {
    if let Some(previous) = view.vector_sync.take() {
        previous.cancel.store(true, Ordering::Relaxed);
        notifications::remove_vector_sync_notification(previous.id, cx);
    }
    view.vector_sync_dirty = false;

    let sync_id = rand::random::<u64>();
    let store_id = active_store_id(&model);
    let expected_root = catalog.root();
    let expected_generation = view.vault_load_generation;
    let cancel = Arc::new(AtomicBool::new(false));
    let toast =
        notify_when_empty.then(|| show_progress_toast(sync_id, &store_id, is_regen, 0, 0, cx));
    view.vector_sync = Some(VectorSyncState {
        id: sync_id,
        store_id: store_id.clone(),
        done: 0,
        total: 0,
        is_regen,
        cancel: Arc::clone(&cancel),
        toast,
    });
    cx.notify();

    let (progress_tx, progress_rx) = mpsc::channel::<SyncProgress>();
    let cancel_worker = Arc::clone(&cancel);
    let worker_task = cx.background_executor().spawn(async move {
        if is_regen {
            regen_vault_vectors(&catalog, &model, store_config, &cancel_worker, |p| {
                let _ = progress_tx.send(p);
            })
        } else {
            sync_vault_vectors(&catalog, &model, store_config, true, &cancel_worker, |p| {
                let _ = progress_tx.send(p);
            })
        }
    });

    let progress_poller =
        spawn_progress_poller(sync_id, store_id.clone(), is_regen, progress_rx, cx);

    cx.spawn(async move |this, cx| {
        let outcome = worker_task.await;
        drop(progress_poller);
        let _ = this.update(cx, |view, cx| {
            finish_vector_job(
                view,
                sync_id,
                &store_id,
                &expected_root,
                expected_generation,
                notify_when_empty,
                outcome,
                cx,
            );
        });
    })
    .detach();
}

fn spawn_progress_poller(
    sync_id: u64,
    store_id: String,
    is_regen: bool,
    progress_rx: mpsc::Receiver<SyncProgress>,
    cx: &Context<DatalithView>,
) -> Task<()> {
    cx.spawn(async move |this, cx| {
        loop {
            cx.background_executor()
                .timer(Duration::from_millis(150))
                .await;
            let (latest, disconnected) = drain_progress(&progress_rx);
            if let Some(progress) = latest {
                let _ = this.update(cx, |view, cx| {
                    apply_progress(view, sync_id, &store_id, is_regen, progress, cx);
                });
            }
            if disconnected {
                break;
            }
        }
    })
}

fn drain_progress(rx: &mpsc::Receiver<SyncProgress>) -> (Option<SyncProgress>, bool) {
    let mut latest = None;
    loop {
        match rx.try_recv() {
            Ok(progress) => latest = Some(progress),
            Err(mpsc::TryRecvError::Empty) => return (latest, false),
            Err(mpsc::TryRecvError::Disconnected) => return (latest, true),
        }
    }
}

fn apply_progress(
    view: &mut DatalithView,
    sync_id: u64,
    store_id: &str,
    is_regen: bool,
    progress: SyncProgress,
    cx: &mut Context<DatalithView>,
) {
    let Some(state) = view.vector_sync.as_mut() else {
        return;
    };
    if state.id != sync_id {
        return;
    }
    state.done = progress.done;
    state.total = progress.total;
    if progress.total > 0 {
        if let Some(toast) = state.toast.as_ref() {
            let title = progress_toast_title(store_id, is_regen, progress.done, progress.total);
            notifications::LiveNotificationMessage::set_text(toast, title, cx);
        } else {
            state.toast = Some(show_progress_toast(
                sync_id,
                store_id,
                is_regen,
                progress.done,
                progress.total,
                cx,
            ));
        }
    }
    cx.notify();
}

#[allow(clippy::too_many_arguments)]
fn finish_vector_job(
    view: &mut DatalithView,
    sync_id: u64,
    store_id: &str,
    expected_root: &Path,
    expected_generation: u64,
    notify_when_empty: bool,
    outcome: anyhow::Result<datalith_vault::vectors::SyncStats>,
    cx: &mut Context<DatalithView>,
) {
    let was_active = view
        .vector_sync
        .as_ref()
        .is_some_and(|state| state.id == sync_id);
    if was_active {
        view.vector_sync = None;
    }
    notifications::remove_vector_sync_notification(sync_id, cx);
    SettingsView::invalidate_vector_stores_cache();

    // Ignore completions from a previous vault so old notifications/state never leak across switches.
    if view.root_path.as_deref() != Some(expected_root)
        || view.vault_load_generation != expected_generation
    {
        return;
    }

    let catalog = view.vault_catalog.clone();
    view.palette
        .refresh_vector_availability(catalog.as_ref(), cx);
    let mut should_resync = false;
    match outcome {
        Ok(stats) if stats.cancelled => {
            if was_active {
                notifications::push_window_notification(
                    cx,
                    notifications::vector_sync_cancelled(store_id),
                );
            }
        }
        Ok(stats) => {
            should_resync = std::mem::take(&mut view.vector_sync_dirty);
            if stats.rejected > 0 {
                notifications::push_window_notification(
                    cx,
                    notifications::vector_notes_rejected(stats.rejected),
                );
            }
            if notify_when_empty || stats.indexed > 0 {
                notifications::push_window_notification(
                    cx,
                    notifications::vector_sync_completed(store_id, stats.indexed, stats.chunks),
                );
            }
        }
        Err(error) => {
            if notify_when_empty {
                notifications::push_window_notification(
                    cx,
                    notifications::vector_sync_failed(store_id, &error),
                );
            } else {
                eprintln!("Background vector sync failed for {store_id}: {error}");
            }
        }
    }
    if should_resync {
        startup_vector_sync(view, cx);
    }
    cx.notify();
}

fn progress_toast_title(store_id: &str, is_regen: bool, done: usize, total: usize) -> String {
    let verb = if is_regen { "Regenerating" } else { "Updating" };
    if total > 0 {
        format!("{verb} vector DB \"{store_id}\" ({done}/{total})…")
    } else {
        format!("{verb} vector DB \"{store_id}\"…")
    }
}

fn show_progress_toast(
    sync_id: u64,
    store_id: &str,
    is_regen: bool,
    done: usize,
    total: usize,
    cx: &mut App,
) -> Entity<notifications::LiveNotificationMessage> {
    let title = progress_toast_title(store_id, is_regen, done, total);
    notifications::push_vector_sync_notification(
        sync_id,
        title,
        move |_, cx| {
            if let Some(view) = AppState::view(cx) {
                view.update(cx, |view, cx| {
                    if let Some(state) = view.vector_sync.as_ref()
                        && state.id == sync_id
                    {
                        state.cancel.store(true, Ordering::Relaxed);
                    }
                    notifications::remove_vector_sync_notification(sync_id, cx);
                    cx.notify();
                });
            }
        },
        cx,
    )
}
