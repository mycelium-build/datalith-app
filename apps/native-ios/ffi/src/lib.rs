//! Native vault sessions. Paths crossing this boundary are relative to the selected folder.
mod base;
pub use base::*;
mod clip;
mod deeplink;
pub use clip::*;
pub use deeplink::*;
mod file_actions;
mod markdown;
mod theme;
pub use theme::*;
mod todo;
mod tree;
pub use todo::*;

use std::io::Write as _;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
#[cfg(test)]
use std::sync::OnceLock;

#[cfg(test)]
use datalith_core::file_types::registered_file_types;
#[cfg(test)]
use datalith_vault::environment;
use datalith_vault::{VaultCatalog, path, source};
pub use markdown::*;
// The tests open the documentation themselves; the app gets every vault from the core.
#[cfg(test)]
include!(concat!(env!("OUT_DIR"), "/docs_vault.rs"));
#[cfg(test)]
const DOCUMENTATION: source::EmbeddedVault =
    source::EmbeddedVault::new("documentation", "Datalith Documentation", DOCS_FILES);
pub use tree::{NodeKind, TreeNode};

uniffi::setup_scaffolding!();

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum VaultError {
    #[error("Invalid vault path")]
    InvalidPath,
    #[error("{message}")]
    File { message: String },
    #[error("Could not open catalog: {message}")]
    Catalog { message: String },
}

impl From<std::io::Error> for VaultError {
    fn from(error: std::io::Error) -> Self {
        Self::File {
            message: error.to_string(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, uniffi::Record)]
pub struct TextRange {
    pub location: u64,
    pub length: u64,
}

fn units(text: &str) -> u64 {
    u64::try_from(text.encode_utf16().count()).unwrap_or(u64::MAX)
}

fn utf16_range(text: &str, bytes: Range<usize>) -> Option<TextRange> {
    Some(TextRange {
        location: units(text.get(..bytes.start)?),
        length: units(text.get(bytes)?),
    })
}

#[derive(uniffi::Record)]
pub struct SearchHit {
    pub path: String,
    pub name: String,
    pub folder: String,
    pub score: f32,
    pub snippet: String,
    pub highlights: Vec<TextRange>,
}

#[derive(uniffi::Record)]
pub struct Suggestion {
    pub path: String,
    pub label: String,
}

#[uniffi::export(callback_interface)]
pub trait CatalogListener: Send + Sync {
    fn changed(&self, paths: Vec<String>, structure_changed: bool);
}

#[derive(uniffi::Object)]
pub struct Vault {
    root: PathBuf,
    catalog: VaultCatalog,
    base_edits: std::sync::Mutex<()>,
}

#[cfg(test)]
static DATA_DIR: OnceLock<PathBuf> = OnceLock::new();

fn relative(root: &Path, path: &Path) -> Option<String> {
    path.strip_prefix(root).ok()?.to_str().map(str::to_owned)
}

impl Vault {
    /// Wraps a catalog the native core opened, so this namespace and the core share it during the
    /// migration (architecture §9.1). Rust only: never exported to Swift.
    #[must_use]
    pub fn from_catalog(catalog: VaultCatalog) -> Arc<Self> {
        Arc::new(Self {
            root: catalog.root(),
            catalog,
            base_edits: std::sync::Mutex::default(),
        })
    }

    /// The catalog this vault reads.
    #[must_use]
    pub const fn catalog(&self) -> &VaultCatalog {
        &self.catalog
    }

    fn file(&self, relative: &str) -> Result<PathBuf, VaultError> {
        let path = path::path_from_vault_relative(relative, &self.root)
            .ok()
            .flatten()
            .ok_or(VaultError::InvalidPath)?;
        let path = if source::is_read_only(&self.root) {
            path
        } else {
            path.canonicalize()?
        };
        if !path.starts_with(&self.root)
            || !source::is_file(&path)
            || path.starts_with(self.root.join(datalith_vault::DATALITH_DIR_NAME))
        {
            return Err(VaultError::InvalidPath);
        }
        Ok(path)
    }
}

#[cfg(test)]
impl Vault {
    /// Opens a vault as the app did before the core (the tests' fixtures).
    /// # Errors
    /// The folder must be accessible and support the catalog's on-disk indexes.
    pub fn open(root: &str, app_data_dir: &str) -> Result<Arc<Self>, VaultError> {
        DATA_DIR.get_or_init(|| PathBuf::from(app_data_dir));
        environment::init(environment::VaultEnvironment {
            embedded_vaults: &[DOCUMENTATION],
            channel_directory: None,
            app_data_dir: || DATA_DIR.get().cloned().unwrap_or_default(),
        });
        let root = if Path::new(root) == DOCUMENTATION.root() {
            DOCUMENTATION.root()
        } else {
            Path::new(root).canonicalize()?
        };
        if !source::is_dir(&root) {
            return Err(VaultError::InvalidPath);
        }
        let catalog = VaultCatalog::open(&root, registered_file_types()).map_err(|error| {
            VaultError::Catalog {
                message: format!("{error:#}"),
            }
        })?;
        Ok(Arc::new(Self {
            root,
            catalog,
            base_edits: std::sync::Mutex::default(),
        }))
    }

    #[must_use]
    pub fn name(&self) -> String {
        source::embedded_vault(&self.root).map_or_else(
            || path::display_name(&self.root).to_owned(),
            |vault| vault.name().to_owned(),
        )
    }
}

impl Vault {
    #[must_use]
    pub fn writable(&self) -> bool {
        !source::is_read_only(&self.root)
            && self
                .root
                .metadata()
                .is_ok_and(|meta| !meta.permissions().readonly())
    }
}

#[uniffi::export]
impl Vault {
    /// The vault's folder; the documentation's embedded root names no folder on disk.
    #[must_use]
    pub fn root(&self) -> String {
        self.root.to_string_lossy().into_owned()
    }

    /// # Errors
    /// Returns a file error if a directory cannot be listed.
    pub fn tree(&self) -> Result<Vec<TreeNode>, VaultError> {
        tree::children(&self.root, &self.root)
    }

    /// # Errors
    /// The vault-relative path must identify a readable file inside this vault.
    pub fn file_kind(&self, path: &str) -> Result<NodeKind, VaultError> {
        self.file(path)?;
        Ok(tree::file_kind(Path::new(path)))
    }

    /// # Errors
    /// Returns an error for inaccessible paths or non-UTF-8 documents.
    pub fn read(&self, path: &str) -> Result<String, VaultError> {
        Ok(source::read_to_string(&self.file(path)?)?)
    }

    /// # Errors
    /// The resource must be a readable file inside this vault.
    pub fn read_bytes(&self, path: &str) -> Result<Vec<u8>, VaultError> {
        Ok(source::read(&self.file(path)?)?.into_owned())
    }

    /// Reconciles an open document after a native file presenter observes its replacement.
    /// # Errors
    /// Returns an error when the document is no longer accessible in this vault.
    pub fn refresh(&self, path: &str) -> Result<(), VaultError> {
        self.catalog.refresh_paths(vec![self.file(path)?]);
        Ok(())
    }

    /// Atomically replaces an existing document.
    /// # Errors
    /// Returns an error if the destination cannot be written.
    pub fn write(&self, path: &str, text: &str) -> Result<(), VaultError> {
        self.write_bytes(path, text.as_bytes())
    }

    /// Preserves the encoding of plain-text documents on atomic replacement.
    /// # Errors
    /// Returns an error if the destination cannot be written.
    pub fn write_bytes(&self, path: &str, bytes: &[u8]) -> Result<(), VaultError> {
        self.ensure_writable()?;
        let path = self.file(path)?;
        if path.metadata()?.permissions().readonly() {
            return Err(VaultError::File {
                message: "This file is read-only".into(),
            });
        }
        let mut file =
            tempfile::NamedTempFile::new_in(path.parent().ok_or(VaultError::InvalidPath)?)?;
        file.as_file()
            .set_permissions(path.metadata()?.permissions())?;
        file.write_all(bytes)?;
        file.persist(&path).map_err(|error| error.error)?;
        self.catalog.refresh_paths(vec![path]);
        Ok(())
    }

    /// # Errors
    /// Returns an error if the listener thread cannot start.
    pub fn subscribe(&self, listener: Box<dyn CatalogListener>) -> Result<(), VaultError> {
        let receiver = self.catalog.events();
        let root = self.root.clone();
        std::thread::Builder::new()
            .name("ios-catalog-events".into())
            .spawn(move || {
                for event in receiver {
                    let paths = event
                        .paths
                        .iter()
                        .filter_map(|path| relative(&root, path))
                        .collect();
                    listener.changed(paths, event.structure_changed);
                }
            })?;
        Ok(())
    }

    #[must_use]
    pub fn is_indexing(&self) -> bool {
        self.catalog.state() == datalith_vault::CatalogState::Syncing
    }

    #[must_use]
    pub fn search(&self, query: &str) -> Vec<SearchHit> {
        let query = query.trim();
        if query.len() < 3 {
            return Vec::new();
        }
        self.catalog
            .search(query)
            .into_iter()
            .filter_map(|hit| {
                let path = relative(&self.root, &hit.path)?;
                let folder = Path::new(&path)
                    .parent()
                    .and_then(Path::to_str)
                    .unwrap_or_default()
                    .into();
                let highlights = hit
                    .highlights
                    .into_iter()
                    .filter_map(|range| utf16_range(&hit.snippet, range))
                    .collect();
                Some(SearchHit {
                    name: path::display_name(&hit.path).to_owned(),
                    folder,
                    path,
                    score: hit.score,
                    snippet: hit.snippet,
                    highlights,
                })
            })
            .collect()
    }

    #[must_use]
    pub fn resolve(&self, target: &str) -> Option<String> {
        relative(&self.root, &self.catalog.resolve(target)?)
    }

    #[must_use]
    pub fn suggest(&self, prefix: &str, current: &str) -> Vec<Suggestion> {
        if prefix.trim().chars().count() < 3 {
            return Vec::new();
        }
        self.catalog
            .suggest_wiki_links(prefix.trim(), Some(&self.root.join(current)), 16)
            .into_iter()
            .map(|hit| Suggestion {
                path: hit.path,
                label: hit.label,
            })
            .collect()
    }

    #[must_use]
    pub fn wiki_link_target(&self, path: &str, label: &str) -> String {
        self.catalog.wiki_link_target(path, label)
    }
}

#[cfg(test)]
mod tests;
