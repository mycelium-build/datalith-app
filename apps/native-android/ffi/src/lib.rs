mod edit;
mod markdown;
mod provider;

use datalith_core::file_types::{FileKind, registered_file_types};
use datalith_vault::{
    VaultCatalog, environment, path,
    source::{self, provider::Mount},
};
pub use edit::{Edit, continue_list};
pub use markdown::{Block, BlockKind, SourceRange, Span};
use provider::{Adapter, name};
pub use provider::{DocumentProvider, Metadata};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, OnceLock},
};

uniffi::setup_scaffolding!();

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
#[derive(Clone, Copy, PartialEq, uniffi::Enum)]
pub enum EntryKind {
    Folder,
    Note,
    Todo,
    Base,
    Other,
}
#[derive(uniffi::Record)]
pub struct Entry {
    pub name: String,
    pub path: String,
    pub kind: EntryKind,
    pub child_count: i32,
}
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
    _mount: Mount,
}
static CACHE: OnceLock<PathBuf> = OnceLock::new();
impl Vault {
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
    #[uniffi::constructor]
    pub fn open(
        grant_id: String,
        provider: Box<dyn DocumentProvider>,
        cache_dir: String,
    ) -> Result<Arc<Self>> {
        CACHE.get_or_init(|| PathBuf::from(cache_dir));
        environment::init(environment::VaultEnvironment {
            embedded_vaults: &[],
            channel_directory: None,
            app_data_dir: || CACHE.get().cloned().unwrap_or_default(),
        });
        let key = datalith_vault::draft::storage_key(grant_id.as_bytes());
        let mount = Mount::new(&key, Arc::new(Adapter(provider))).map_err(FfiError::from_error)?;
        std::thread::Builder::new()
            .name("android-vault-open".into())
            .stack_size(16 * 1024 * 1024)
            .spawn(move || {
                let catalog = VaultCatalog::open(mount.root(), registered_file_types())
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

    pub fn tree(&self, folder: &str) -> Result<Vec<Entry>> {
        fn visible(path: &Path) -> bool {
            !path::display_name(path).starts_with('.')
        }
        let mut entries = Vec::new();
        for path in source::read_dir(&self.path(folder)?)
            .map_err(FfiError::from_error)?
            .into_iter()
            .filter(|p| visible(p))
        {
            let kind = if source::is_dir(&path) {
                EntryKind::Folder
            } else {
                match FileKind::for_path(&path) {
                    Some(FileKind::Markdown) => EntryKind::Note,
                    Some(FileKind::TodoTxt) => EntryKind::Todo,
                    Some(FileKind::Base) => EntryKind::Base,
                    _ => EntryKind::Other,
                }
            };
            let child_count = if kind == EntryKind::Folder {
                source::read_dir(&path)
                    .map_err(FfiError::from_error)?
                    .iter()
                    .filter(|p| visible(p))
                    .count() as i32
            } else {
                0
            };
            entries.push(Entry {
                name: path::display_name(&path).to_owned(),
                path: self.relative(&path),
                kind,
                child_count,
            });
        }
        entries.sort_by_cached_key(|e| (e.kind != EntryKind::Folder, e.name.to_lowercase()));
        Ok(entries)
    }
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
    pub fn create_note(&self, path: &str) -> Result<()> {
        let path = self.path(path)?;
        source::save_version(&path, None, b"").map_err(FfiError::from_error)?;
        self.catalog.refresh_paths(vec![path]);
        Ok(())
    }
    pub fn create_folder(&self, path: &str) -> Result<()> {
        let path = self.path(path)?;
        source::create_dir(&path).map_err(FfiError::from_error)?;
        self.catalog.refresh_paths(vec![path]);
        Ok(())
    }
    pub fn search(&self, query: &str) -> Vec<Hit> {
        hits(&self.catalog, query)
    }
    pub fn resolve(&self, target: &str) -> Option<String> {
        self.catalog.resolve(target).map(|p| self.relative(&p))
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
mod tests {
    use super::*;
    #[test]
    fn search_sample_vault() {
        let dir = tempfile::tempdir().unwrap();
        let sample = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../docs/vault");
        for entry in std::fs::read_dir(sample).unwrap().flatten() {
            if entry.path().is_file() {
                std::fs::copy(entry.path(), dir.path().join(entry.file_name())).unwrap();
            }
        }
        let catalog = VaultCatalog::open(dir.path(), registered_file_types()).unwrap();
        catalog.wait_until_ready(std::time::Duration::from_secs(30));
        let found = hits(&catalog, "search");
        assert!(found.windows(2).all(|p| p[0].score >= p[1].score));
        assert!(
            found.iter().any(|h| h.path == "Search.md"
                && !h.excerpt.is_empty()
                && !h.highlights.is_empty())
        );
        assert!(hits(&catalog, " ab ").is_empty());
    }
}
