use std::path::{Path, PathBuf};

use anyhow::Result;

use crate::db::LocalDb;
#[cfg(test)]
use crate::db::PooledConnection;

mod document;
mod link_resolution;
mod query;
mod schema;
mod suggest;

// The v6 column is NOT NULL. Reserve a value outside the filesystem clock's
// nonnegative range so an actual Unix epoch still sorts as a date.
pub(super) const UNKNOWN_CREATION: i64 = i64::MIN;

pub(super) const FILE_NAME_SQL: &str = "substr(path, \
    CASE WHEN folder = '' THEN 1 ELSE length(folder) + 2 END, \
    length(path) - CASE WHEN folder = '' THEN 1 ELSE length(folder) + 2 END - length(extension))";
pub(super) const FILE_BASENAME_SQL: &str =
    "substr(path, CASE WHEN folder = '' THEN 1 ELSE length(folder) + 2 END)";
pub(super) const PATH_WITHOUT_EXTENSION_SQL: &str =
    "substr(path, 1, length(path) - length(extension) - 1)";

#[derive(Clone, Debug)]
pub struct Backlink {
    pub source: PathBuf,
    pub ordinal: usize,
    pub authored_target: String,
    pub target_path: PathBuf,
}

#[derive(Clone, Debug)]
pub(super) struct SynchronizedFiles {
    pub(super) all: Vec<PathBuf>,
    pub(super) changed: Vec<PathBuf>,
}

#[derive(Clone)]
pub(super) struct CatalogDatabase {
    pub(super) root: PathBuf,
    pub(super) db: LocalDb,
}

impl CatalogDatabase {
    pub(super) async fn open(root: &Path) -> Result<Self> {
        let metadata_dir = crate::environment::vault_dir(root)?;
        let database_path = metadata_dir.join("catalog.db");
        let db = LocalDb::open_or_create(&database_path, schema::SCHEMA).await?;
        Ok(Self {
            root: root.to_path_buf(),
            db,
        })
    }

    #[cfg(test)]
    pub(super) async fn connection(&self) -> Result<PooledConnection> {
        self.db.connection().await
    }
}

pub(super) fn path_text(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

pub(super) fn escape_like_pattern(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
}
