mod theme;
pub use theme::*;
mod base;
pub use base::*;
mod graph;
pub use graph::*;
mod edit;
mod intents;
pub use intents::*;
mod kanban;
mod markdown;
mod provider;
pub mod todo;

#[cfg(test)]
use datalith_core::file_types::{FileKind, RegisteredFileTypes, registered_file_types};
use datalith_vault::{
    VaultCatalog, path,
    source::{self, provider::Mount},
};
pub use edit::{Edit, continue_list};
pub use markdown::{Block, BlockKind, SourceRange, Span};
use provider::name;
pub use provider::{DocumentProvider, Metadata};
#[cfg(test)]
use std::sync::LazyLock;
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

uniffi::setup_scaffolding!();

/// Render bundled documents without requiring a vault or resolving vault links.
#[uniffi::export]
pub fn render_static_markdown(source: &str) -> Vec<Block> {
    markdown::render(source)
}

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum FfiError {
    #[error("{reason}")]
    Failure { reason: String },
}
impl FfiError {
    fn from_error(error: impl std::fmt::Display) -> Self {
        Self::Failure {
            reason: error.to_string(),
        }
    }
}
impl From<uniffi::UnexpectedUniFFICallbackError> for FfiError {
    fn from(error: uniffi::UnexpectedUniFFICallbackError) -> Self {
        Self::from_error(error)
    }
}
type Result<T> = std::result::Result<T, FfiError>;
#[derive(uniffi::Record)]
pub struct Hit {
    pub path: String,
    pub name: String,
    pub score: f32,
    pub excerpt: String,
    pub highlights: Vec<SourceRange>,
}
#[uniffi::export(callback_interface)]
pub trait ChangeListener: Send + Sync {
    fn changed(&self, paths: Vec<String>, structure_changed: bool);
}

#[derive(uniffi::Object)]
pub struct Vault {
    catalog: VaultCatalog,
    /// A provider mount the tests open themselves; the app's vaults are the core's (S1A).
    _mount: Option<Mount>,
}
/// The file types the tests' own catalogs use; the app's catalogs are the core's.
#[cfg(test)]
static ANDROID_FILE_TYPES: LazyLock<RegisteredFileTypes> =
    LazyLock::new(|| registered_file_types().with_filenames(&[("todo.txt", FileKind::TodoTxt)]));

impl Vault {
    /// Wraps a catalog the native core opened, so this namespace and the core share it during the
    /// migration (architecture §9.1). Rust only: never exported to Kotlin. The caller keeps a
    /// provider mount alive for as long as the catalog.
    #[must_use]
    pub fn from_catalog(catalog: VaultCatalog) -> Arc<Self> {
        Arc::new(Self {
            catalog,
            _mount: None,
        })
    }

    /// The catalog this vault reads.
    #[must_use]
    pub const fn catalog(&self) -> &VaultCatalog {
        &self.catalog
    }

    /// A catalog of the tests' own, over a folder or a provider mount.
    #[cfg(test)]
    fn open_root(root: PathBuf, mount: Option<Mount>) -> Result<Arc<Self>> {
        std::thread::Builder::new()
            .name("android-vault-open".into())
            .stack_size(16 * 1024 * 1024)
            .spawn(move || {
                let catalog = VaultCatalog::open(&root, ANDROID_FILE_TYPES.clone())
                    .map_err(FfiError::from_error)?;
                Ok(Arc::new(Self {
                    catalog,
                    _mount: mount,
                }))
            })
            .map_err(FfiError::from_error)?
            .join()
            .map_err(|_| FfiError::from_error("Catalog initialization failed"))?
    }
    fn path(&self, relative: &str) -> Result<PathBuf> {
        let root = self.catalog.root();
        Ok(path::path_from_vault_relative(relative, &root)
            .map_err(FfiError::from_error)?
            .unwrap_or(root))
    }
    fn relative(&self, path: &Path) -> String {
        name(path.strip_prefix(self.catalog.root()).unwrap_or(path))
    }
}
#[uniffi::export]
impl Vault {
    pub fn read(&self, path: &str) -> Result<String> {
        source::read_to_string(&self.path(path)?).map_err(FfiError::from_error)
    }
    pub fn write(&self, path: &str, expected: &str, text: &str) -> Result<()> {
        let path = self.path(path)?;
        source::save_version(&path, Some(expected.as_bytes()), text.as_bytes())
            .map_err(FfiError::from_error)?;
        self.catalog.refresh_paths(vec![path]);
        Ok(())
    }
    pub fn read_bytes(&self, path: &str) -> Result<Vec<u8>> {
        source::read(&self.path(path)?)
            .map(std::borrow::Cow::into_owned)
            .map_err(FfiError::from_error)
    }
    pub fn await_index(&self) -> Result<()> {
        self.catalog
            .await_initial_sync()
            .map_err(FfiError::from_error)
    }
    pub fn search(&self, query: &str) -> Result<Vec<Hit>> {
        self.await_index()?;
        Ok(hits(&self.catalog, query))
    }
    pub fn resolve(&self, target: &str) -> Option<String> {
        self.catalog.resolve(target).map(|p| self.relative(&p))
    }
    pub fn resolve_href(&self, current: &str, href: &str) -> Result<Option<String>> {
        if datalith_core::markdown::is_external_url(href) {
            return Ok(None);
        }
        let raw = href.split(['#', '?']).next().unwrap_or(href);
        let decoded = percent_encoding::percent_decode_str(raw).decode_utf8_lossy();
        let target = decoded.trim();
        if target.is_empty() {
            return Ok(Some(current.to_owned()));
        }
        let root = self.catalog.root();
        let relative = path::resolve_relative_link(&self.path(current)?, target, &root);
        let explicit = target.starts_with("./") || target.starts_with("../");
        let resolved = if explicit {
            relative.as_ref().and_then(|path| {
                if source::is_file(path) {
                    Some(path.clone())
                } else {
                    self.catalog.resolve(&self.relative(path))
                }
            })
        } else {
            self.catalog
                .resolve(target)
                .or_else(|| relative.filter(|path| source::is_file(path)))
        };
        resolved
            .map(|path| Some(self.relative(&path)))
            .ok_or_else(|| FfiError::from_error("Link target not found"))
    }
    pub fn resolve_image(&self, current: &str, target: &str) -> Result<Option<String>> {
        let root = self.catalog.root();
        let decoded = percent_encoding::percent_decode_str(target).decode_utf8_lossy();
        let relative = path::resolve_relative_link(&self.path(current)?, &decoded, &root);
        let from_root = self.path(decoded.trim_start_matches('/')).ok();
        let direct = relative
            .into_iter()
            .chain(from_root)
            .find(|p| source::is_file(p));
        if let Some(path) = direct {
            return Ok(Some(self.relative(&path)));
        }
        // Wiki embeds can refer to a unique attachment by filename alone.
        if !decoded.contains(['/', '\\']) {
            self.await_index()?;
            return Ok(self.resolve(&decoded));
        }
        Ok(None)
    }
    pub fn suggest_wiki_links(&self, prefix: &str, current: &str) -> Vec<String> {
        self.catalog
            .suggest_wiki_links(prefix, self.path(current).ok().as_deref(), 12)
            .into_iter()
            .map(|s| self.catalog.wiki_link_target(&s.path, &s.label))
            .collect()
    }
    pub fn render_markdown(&self, text: &str) -> Vec<Block> {
        let mut blocks = markdown::render(text);
        let targets = blocks
            .iter()
            .flat_map(|b| &b.spans)
            .filter_map(|s| s.wiki_target.clone())
            .collect();
        let resolved = self.catalog.resolve_paths(targets);
        for span in blocks.iter_mut().flat_map(|b| &mut b.spans) {
            span.resolved = span
                .wiki_target
                .as_ref()
                .and_then(|t| resolved.get(t))
                .is_some_and(Option::is_some);
        }
        blocks
    }
    pub fn events(&self, listener: Box<dyn ChangeListener>) -> Result<()> {
        let events = self.catalog.events();
        let root = self.catalog.root();
        std::thread::Builder::new()
            .name("android-vault-events".into())
            .spawn(move || {
                for event in events {
                    listener.changed(
                        event
                            .paths
                            .iter()
                            .filter_map(|p| p.strip_prefix(&root).ok().map(name))
                            .collect(),
                        event.structure_changed,
                    );
                }
            })
            .map_err(FfiError::from_error)?;
        Ok(())
    }
}
fn hits(catalog: &VaultCatalog, query: &str) -> Vec<Hit> {
    let query = query.trim();
    if query.len() < 3 {
        return vec![];
    }
    catalog
        .search(query)
        .into_iter()
        .map(|h| {
            let offsets = markdown::Offsets::new(&h.snippet);
            Hit {
                name: path::display_name(&h.path).to_owned(),
                path: name(h.path.strip_prefix(catalog.root()).unwrap_or(&h.path)),
                score: h.score,
                highlights: h.highlights.into_iter().map(|r| offsets.range(r)).collect(),
                excerpt: h.snippet,
            }
        })
        .collect()
}
#[cfg(test)]
mod tests;
