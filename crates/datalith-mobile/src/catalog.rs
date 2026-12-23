//! Provider documents have logical paths below an app-private root. A grant is never a disk path.
use crate::documentation::{DATA_DIR, DOCUMENTATION};
use crate::{MobileVault, VaultError};
use datalith_core::file_types::{FileKind, registered_file_types};
use datalith_vault::{CatalogState, VaultCatalog, source::Snapshot};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

#[derive(Debug, Eq, PartialEq, uniffi::Enum)]
pub enum IndexState {
    Loading,
    Ready,
    Empty,
    Error,
}

#[derive(uniffi::Object)]
pub struct MobileCatalog {
    pub(crate) index: VaultCatalog,
    empty: Arc<AtomicBool>,
    skipped: Arc<Mutex<BTreeSet<String>>>,
    pub(crate) session: Option<Arc<MobileVault>>,
    pub(crate) undo: std::sync::Mutex<Vec<crate::operations::Deleted>>,
}

impl MobileVault {
    fn snapshot(&self, skipped: &Mutex<BTreeSet<String>>) -> Result<Snapshot, VaultError> {
        let mut files = Snapshot::new();
        let (entries, excluded) = self.listing()?;
        let mut missed: BTreeSet<_> = excluded
            .into_iter()
            .filter(|p| !p.split('/').any(|part| part.starts_with('.')))
            .collect();
        for entry in entries {
            let path = Path::new(&entry.path);
            if entry.folder {
                continue;
            }
            let Some(kind) = FileKind::for_path(path) else {
                continue;
            };
            let text = if kind.capabilities().text_search {
                self.read_text(entry.path.clone())
                    .map_err(|_| {
                        missed.insert(entry.path.clone());
                    })
                    .ok()
            } else {
                None
            };
            if files.insert(path.to_owned(), text).is_some() {
                return Err(VaultError::Conflict);
            }
        }
        *skipped.lock().map_err(|_| VaultError::Unavailable)? = missed;
        Ok(files)
    }
}

#[uniffi::export]
impl MobileVault {
    /// # Errors
    /// Requires startup with an absolute app data directory and a stable grant identity.
    pub fn open_catalog(self: Arc<Self>, identity: &str) -> Result<MobileCatalog, VaultError> {
        let data = DATA_DIR
            .get()
            .filter(|dir| dir.is_absolute() && !identity.is_empty())
            .ok_or(VaultError::Unavailable)?;
        let mut key = String::new();
        for byte in Sha256::digest(identity) {
            write!(key, "{byte:02x}").map_err(|_| VaultError::Unavailable)?;
        }
        let root = data.join("mobile-vaults").join(key);
        let empty = Arc::new(AtomicBool::new(true));
        let flag = empty.clone();
        let skipped = Arc::new(Mutex::default());
        let missed = skipped.clone();
        let session = self.clone();
        let scan = Arc::new(move || {
            let files = self.snapshot(&missed).map_err(io::Error::other)?;
            flag.store(files.is_empty(), Ordering::Release);
            Ok(files)
        });
        let index = VaultCatalog::open_provider(root, scan, registered_file_types())
            .map_err(|_| VaultError::Unavailable)?;
        Ok(MobileCatalog {
            index,
            empty,
            skipped,
            session: Some(session),
            undo: std::sync::Mutex::default(),
        })
    }
}

/// # Errors
/// Returns an error if the embedded documentation cache cannot be opened.
#[uniffi::export]
pub fn documentation_catalog() -> Result<MobileCatalog, VaultError> {
    let index = std::thread::Builder::new()
        .stack_size(16 * 1024 * 1024)
        .spawn(|| VaultCatalog::open(&DOCUMENTATION.root(), registered_file_types()))
        .map_err(|_| VaultError::Unavailable)?
        .join()
        .map_err(|_| VaultError::Unavailable)?
        .map_err(|_| VaultError::Unavailable)?;
    Ok(MobileCatalog {
        index,
        empty: Arc::new(AtomicBool::new(false)),
        skipped: Arc::default(),
        session: None,
        undo: std::sync::Mutex::default(),
    })
}

#[uniffi::export]
impl MobileCatalog {
    #[must_use]
    pub fn skipped_files(&self) -> Vec<String> {
        self.skipped
            .lock()
            .map_or_default(|paths| paths.iter().cloned().collect())
    }

    #[must_use]
    pub fn state(&self) -> IndexState {
        match self.index.state() {
            CatalogState::Syncing => IndexState::Loading,
            CatalogState::Failed => IndexState::Error,
            CatalogState::Ready if self.empty.load(Ordering::Acquire) => IndexState::Empty,
            CatalogState::Ready => IndexState::Ready,
        }
    }

    /// # Errors
    /// A failed provider scan leaves the previous index unavailable until a successful retry.
    pub fn refresh(&self) -> Result<(), VaultError> {
        self.index.rescan().map_err(|_| VaultError::Unavailable)
    }
}
