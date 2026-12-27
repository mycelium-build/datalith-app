//! Search settings page: result limit, hybrid ratio, semantic search model, and vault vector DBs.

mod items;
mod vectors;

use std::path::Path;

use gpui_kit::component::setting::SettingGroup;
use gpui_kit::{AnyElement, Context, IntoElement, Window, div};

use self::vectors::{VectorDeleteConfirm, VectorDeleteTarget, VectorEdit, VectorEditTarget};
use super::SettingsView;
use crate::ui::DatalithView;

/// Dialog state owned by the Search settings page.
#[derive(Default)]
pub(super) struct SearchSettingsState {
    edit_target: Option<VectorEditTarget>,
    edit: Option<VectorEdit>,
    delete_target: Option<VectorDeleteTarget>,
    delete: Option<VectorDeleteConfirm>,
}

impl SearchSettingsState {
    pub(super) const fn has_overlay(&self) -> bool {
        self.edit.is_some() || self.delete.is_some()
    }

    pub(super) fn render_overlay(&self, cx: &Context<DatalithView>) -> AnyElement {
        if let Some(edit) = &self.edit {
            return vectors::render_vector_edit(edit, cx);
        }
        if let Some(confirm) = &self.delete {
            return vectors::render_vector_delete(confirm, cx);
        }
        div().into_any_element()
    }

    pub(super) fn ensure_edits(
        &mut self,
        vault_root: Option<&Path>,
        window: &mut Window,
        cx: &mut Context<DatalithView>,
    ) {
        self.ensure_vector_edit(vault_root, window, cx);
        self.ensure_vector_delete(vault_root, window, cx);
    }
}

impl SettingsView {
    pub(super) fn search_groups(cx: &Context<DatalithView>) -> Vec<SettingGroup> {
        vec![
            SettingGroup::new()
                .title("Search")
                .items(vec![Self::search_limit_item(), Self::hybrid_ratio_item()]),
            SettingGroup::new().title("Semantic Search").items(vec![
                Self::search_model_item(),
                Self::auto_update_item(),
                Self::debounce_delay_item(),
            ]),
            SettingGroup::new()
                .title("Vault Vector Databases")
                .items(vec![Self::vector_stores_item(cx)]),
        ]
    }

    /// Drop the cached vector store listing after a build, regen, or delete.
    pub(crate) fn invalidate_vector_stores_cache() {
        VECTOR_STORES_CACHE.with(|cache| {
            *cache.borrow_mut() = None;
        });
    }
}

struct CachedVectorStores {
    vault_root: std::path::PathBuf,
    stamp: Option<std::time::SystemTime>,
    stores: Vec<datalith_vault::vectors::VectorStoreInfo>,
}

thread_local! {
    static VECTOR_STORES_CACHE: std::cell::RefCell<Option<CachedVectorStores>> =
        const { std::cell::RefCell::new(None) };
}

/// Cached list of vector databases for `vault_root`,
/// refreshed when the `vectors/` dir mtime changes
/// or after explicit invalidation.
pub(super) fn cached_vector_stores(
    vault_root: &Path,
) -> Vec<datalith_vault::vectors::VectorStoreInfo> {
    let stamp = datalith_vault::vectors::vectors_dir(vault_root)
        .ok()
        .and_then(|dir| std::fs::metadata(dir).ok())
        .and_then(|meta| meta.modified().ok());
    VECTOR_STORES_CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        let stale = cache
            .as_ref()
            .is_none_or(|cached| cached.vault_root != vault_root || cached.stamp != stamp);
        if stale {
            let stores = datalith_vault::vectors::list_stores(vault_root).unwrap_or_default();
            *cache = Some(CachedVectorStores {
                vault_root: vault_root.to_path_buf(),
                stamp,
                stores,
            });
        }
        cache
            .as_ref()
            .map_or_else(Vec::new, |cached| cached.stores.clone())
    })
}
