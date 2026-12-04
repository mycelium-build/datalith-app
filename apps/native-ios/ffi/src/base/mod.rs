//! A Base's graph view for the old graph screen, until S7: the core reads every other view (S6).
mod graph;

pub use graph::*;

use crate::{Vault, VaultError, file_actions::failure};
use datalith_core::base::BaseDefinition;
use std::sync::Arc;

#[derive(uniffi::Object)]
pub struct NativeBase {
    vault: Arc<Vault>,
    path: String,
}

#[uniffi::export]
impl Vault {
    /// Opens a Base for its graph.
    /// # Errors
    /// The path must identify a Base in the current vault.
    pub fn open_base(self: Arc<Self>, path: String) -> Result<Arc<NativeBase>, VaultError> {
        let file = self.file(&path)?;
        if !file
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("base"))
        {
            return Err(VaultError::InvalidPath);
        }
        Ok(Arc::new(NativeBase { vault: self, path }))
    }
}

#[uniffi::export]
impl NativeBase {
    /// The graph of the view `view_name`, laid out from the desktop's snapshot. Use on a worker
    /// thread: it waits for the catalog's first sync.
    /// # Errors
    /// The definition does not parse, has no such graph view, or its query fails.
    pub fn graph(&self, view_name: &str) -> Result<Arc<GraphSnapshot>, VaultError> {
        let definition = BaseDefinition::parse(&self.vault.read(&self.path)?).map_err(failure)?;
        let _ = self.vault.catalog.await_initial_sync();
        let snapshot = pollster::block_on(datalith_vault::base::load_snapshot(
            definition,
            Some(view_name),
            self.vault.catalog.clone(),
            &[],
        ))
        .map_err(failure)?;
        let config = snapshot
            .definition
            .views
            .get(snapshot.view_index)
            .filter(|view| view.name == view_name)
            .and_then(|view| view.as_graph())
            .ok_or_else(|| failure("Base view is missing"))?;
        Ok(Arc::new(graph::build(config, &snapshot.rows)))
    }
}
