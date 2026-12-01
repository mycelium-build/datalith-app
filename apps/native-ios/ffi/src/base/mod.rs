//! Vault-backed Base views. Re-evaluation reads the latest definition and catalog.
mod actions;
mod cells;
mod graph;
mod image;
mod presentation;
mod snapshot;

pub use graph::*;
pub use presentation::*;

use crate::{Vault, VaultError, file_actions::failure};
use datalith_core::base::{BaseDefinition, BaseView, ViewType};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq, Debug, uniffi::Enum)]
pub enum BaseViewKind {
    Table,
    List,
    Cards,
    Kanban,
    Graph,
}

impl From<ViewType> for BaseViewKind {
    fn from(kind: ViewType) -> Self {
        match kind {
            ViewType::Table => Self::Table,
            ViewType::List => Self::List,
            ViewType::Cards => Self::Cards,
            ViewType::Kanban => Self::Kanban,
            ViewType::Graph => Self::Graph,
        }
    }
}

// Source: crates/datalith-ui/src/viewers/base/mod.rs (view switcher).
#[derive(Clone, Debug, uniffi::Record)]
pub struct BaseViewInfo {
    pub name: String,
    pub kind: BaseViewKind,
}

// Source: crates/datalith-ui/src/viewers/base/mod.rs (render and rebuild).
#[derive(Debug, uniffi::Enum)]
pub enum BaseState {
    Loading { message: String },
    Empty { message: String },
    DefinitionError { message: String },
    QueryError { message: String },
    Ready { snapshot: BaseViewSnapshot },
}

/// Initial state while a background evaluation is in flight.
// Source: crates/datalith-ui/src/viewers/base/mod.rs (spawn_query).
#[uniffi::export]
#[must_use]
pub fn base_loading_state() -> BaseState {
    BaseState::Loading {
        message: "Loading Base...".into(),
    }
}

#[derive(uniffi::Object)]
pub struct NativeBase {
    vault: Arc<Vault>,
    path: String,
}

#[uniffi::export]
impl Vault {
    /// Opens a Base, including a broken definition that the YAML editor can repair.
    /// # Errors
    /// The path must identify a readable Base in the current vault.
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

impl NativeBase {
    fn definition(&self) -> Result<BaseDefinition, VaultError> {
        BaseDefinition::parse(&self.vault.read(&self.path)?).map_err(failure)
    }
}

fn selected<'a>(definition: &'a BaseDefinition, name: &str) -> Result<&'a BaseView, VaultError> {
    definition
        .views
        .iter()
        .find(|view| view.name == name)
        .ok_or_else(|| failure("Base view is missing"))
}

#[uniffi::export]
impl NativeBase {
    /// # Errors
    /// Returns the desktop parser's message when the current YAML is invalid.
    pub fn views(&self) -> Result<Vec<BaseViewInfo>, VaultError> {
        Ok(self
            .definition()?
            .views
            .into_iter()
            .map(|view| BaseViewInfo {
                name: view.name,
                kind: view.view_type.into(),
            })
            .collect())
    }

    /// Use on a worker thread. Retry loading results after catalog indexing completes.
    #[must_use]
    #[allow(
        clippy::needless_pass_by_value,
        reason = "UniFFI owns the callback handle"
    )]
    pub fn evaluate(&self, name: &str, metrics: Box<dyn BaseTextMetrics>) -> BaseState {
        let definition = match self.definition() {
            Ok(definition) => definition,
            Err(error) => {
                return BaseState::DefinitionError {
                    message: error.to_string(),
                };
            }
        };
        let view = match selected(&definition, name) {
            Ok(view) => view,
            Err(error) => {
                return BaseState::QueryError {
                    message: error.to_string(),
                };
            }
        };
        if self.vault.is_indexing() {
            return base_loading_state();
        }
        match pollster::block_on(snapshot::load_snapshot(
            &definition,
            view,
            &self.vault.catalog,
        )) {
            Ok(projection) if projection.rows.is_empty() => BaseState::Empty {
                message: "No matching files".into(),
            },
            Ok(projection) => BaseState::Ready {
                snapshot: presentation::present(
                    &self.vault,
                    &definition,
                    view,
                    projection,
                    metrics.as_ref(),
                ),
            },
            Err(error) => BaseState::QueryError {
                message: error.to_string(),
            },
        }
    }
}
