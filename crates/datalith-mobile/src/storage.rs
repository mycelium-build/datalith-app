//! Native grants stay with the host. A vault never accepts an absolute document path.
use crate::{Entry, TextKey, child_name, file_tree, text};
use std::sync::{Mutex, MutexGuard, Weak};

#[derive(Debug, uniffi::Error)]
pub enum VaultError {
    Conflict,
    ReadOnly,
    Unavailable,
    UnlistedChildren,
    Indexing,
    /// Deletion refused: the volume could not put the item back. Nothing was removed.
    CannotRestore,
    CacheBusy,
}

impl std::fmt::Display for VaultError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&text(match self {
            Self::Conflict => TextKey::Conflict,
            Self::ReadOnly => TextKey::ReadOnly,
            Self::Indexing | Self::CacheBusy => TextKey::StillLoading,
            Self::UnlistedChildren => TextKey::UnlistedChildren,
            Self::CannotRestore => TextKey::CannotRestore,
            Self::Unavailable => TextKey::Unavailable,
        }))
    }
}

impl std::error::Error for VaultError {}

impl From<uniffi::UnexpectedUniFFICallbackError> for VaultError {
    fn from(_: uniffi::UnexpectedUniFFICallbackError) -> Self {
        Self::Unavailable
    }
}

#[derive(uniffi::Record)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "Independent provider capabilities in the native API"
)]
pub struct DocumentInfo {
    pub path: String,
    pub folder: bool,
    #[uniffi(default = None)]
    pub size_bytes: Option<u64>,
    #[uniffi(default = None)]
    pub modified_ns: Option<i64>,
    /// A provider version that changes even on same-size replacement with restored mtime.
    /// Omit when the provider cannot make that guarantee.
    #[uniffi(default = None)]
    pub revision: Option<String>,
    /// False for a placeholder that must not trigger a download during indexing.
    #[uniffi(default = true)]
    pub available: bool,
    /// False if the provider cannot recreate and exclusively publish this exact name.
    /// Omit when the capability cannot be determined without attempting the operation.
    #[uniffi(default = None)]
    pub can_recreate: Option<bool>,
    /// Opt in only when both exclusive sibling moves preserve exact spelling.
    #[uniffi(default = false)]
    pub can_rename_case: bool,
    /// Opt in to reuse by size and exact modification time when there is no
    /// revision. Recent timestamps require a byte check. An older replacement
    /// preserving both fields is discovered when opened. False forces a read.
    #[uniffi(default = false)]
    pub weak_metadata: bool,
    /// Creation time in nanoseconds since the Unix epoch, if the provider reports it.
    #[uniffi(default = None)]
    pub created_ns: Option<i64>,
}

/// Paths are relative to one grant. Implementations must reject occupied destinations,
/// recheck expected bytes at replacement and propagate failures to the caller.
/// Implementations must accept overlapping calls from different threads. Reads
/// and listings can overlap any callback. Mutations are serialized per session.
#[uniffi::export(callback_interface)]
pub trait DocumentProvider: Send + Sync {
    /// # Errors
    /// Include dot paths or a .unlisted marker under each parent with omitted children.
    /// Fails for an incomplete or ambiguous listing.
    fn list(&self) -> Result<Vec<DocumentInfo>, VaultError>;
    /// # Errors
    /// The same guarantees as list, for direct children only. Empty parent means root.
    fn list_children(&self, parent: String) -> Result<Vec<DocumentInfo>, VaultError>;
    /// # Errors
    /// Fails if the document cannot be read in full.
    fn read(&self, path: String) -> Result<Vec<u8>, VaultError>;
    /// # Errors
    /// Rejects stale bytes and incomplete writes.
    fn write(&self, path: String, expected: Vec<u8>, data: Vec<u8>) -> Result<(), VaultError>;
    /// # Errors
    /// Fails if the name exists or cannot be created exactly.
    fn create(&self, path: String, folder: bool, data: Vec<u8>) -> Result<(), VaultError>;
    /// # Errors
    /// Fails if the destination exists or the move is unsupported.
    fn rename(&self, from: String, to: String) -> Result<(), VaultError>;
    /// # Errors
    /// Remove only the expected file or, for None, an empty directory.
    fn delete(&self, path: String, expected: Option<Vec<u8>>) -> Result<(), VaultError>;
}

pub fn parent_of(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(parent, _)| parent)
}

pub fn validate(path: &str) -> Result<(), VaultError> {
    if datalith_vault::path::is_visible_relative_path(path) {
        Ok(())
    } else {
        Err(VaultError::Unavailable)
    }
}

#[derive(uniffi::Object)]
pub struct MobileVault {
    pub(crate) provider: Box<dyn DocumentProvider>,
    pub(crate) active: Mutex<Vec<Weak<crate::MobileCatalog>>>,
    pub(crate) read_only: bool,
    pub(crate) mutation: Mutex<()>,
    pub(crate) pending_attachment: Mutex<Option<(String, String)>>,
    pub(crate) read_finished: std::sync::Condvar,
    pub(crate) reading: Mutex<std::collections::BTreeSet<std::path::PathBuf>>,
}

impl MobileVault {
    pub(crate) fn listing(
        &self,
        deleting: Option<&str>,
    ) -> Result<(Vec<Entry>, Vec<String>), VaultError> {
        Self::listed_entries(self.provider.list()?, deleting)
    }

    pub(crate) fn children_of(&self, parent: &str) -> Result<Vec<DocumentInfo>, VaultError> {
        if !parent.is_empty() {
            validate(parent)?;
        }
        let children = self.provider.list_children(parent.to_owned())?;
        if children
            .iter()
            .any(|child| parent_of(&child.path) != parent || child.path.is_empty())
        {
            return Err(VaultError::Unavailable);
        }
        Ok(children)
    }

    pub(crate) fn siblings(&self, path: &str) -> Result<Vec<Entry>, VaultError> {
        Ok(Self::listed_entries(self.children_of(parent_of(path))?, None)?.0)
    }

    pub(crate) fn operation_listing(
        &self,
        path: &str,
        destination: Option<&str>,
        deleting: bool,
    ) -> Result<(Vec<Entry>, Vec<String>), VaultError> {
        validate(path)?;
        let mut items = self.children_of(parent_of(path))?;
        let mut pending = Vec::new();
        if items.iter().any(|e| e.path == path && e.folder) {
            pending.push(path.to_owned());
        }
        while let Some(dir) = pending.pop() {
            for item in self.children_of(&dir)? {
                if item.folder && item.available && validate(&item.path).is_ok() {
                    pending.push(item.path.clone());
                }
                items.push(item);
            }
        }
        if let Some(parent) = destination.filter(|p| *p != parent_of(path)) {
            items.extend(self.children_of(parent)?);
        }
        Self::listed_entries(items, deleting.then_some(path))
    }

    pub(crate) fn listed_entries(
        listing: Vec<DocumentInfo>,
        deleting: Option<&str>,
    ) -> Result<(Vec<Entry>, Vec<String>), VaultError> {
        let mut files = Vec::new();
        let mut folders = Vec::new();
        let mut excluded = Vec::new();
        for item in listing {
            if validate(&item.path).is_err() {
                excluded.push(item.path);
                continue;
            }
            if item.can_recreate == Some(false)
                && deleting.is_some_and(|root| std::path::Path::new(&item.path).starts_with(root))
            {
                return Err(VaultError::CannotRestore);
            }
            if item.folder {
                folders.push(item.path);
            } else {
                files.push(item.path);
            }
        }
        Ok((file_tree(files, folders), excluded))
    }

    pub(crate) fn replace(
        &self,
        path: String,
        expected: String,
        data: &str,
    ) -> Result<(), VaultError> {
        if self.provider.read(path.clone())? != expected.as_bytes() {
            return Err(VaultError::Conflict);
        }
        self.provider.write(
            path.clone(),
            expected.into_bytes(),
            data.as_bytes().to_vec(),
        )?;
        if self.provider.read(path)? != data.as_bytes() {
            return Err(VaultError::Conflict);
        }
        Ok(())
    }

    pub(crate) fn writable(&self) -> Result<MutexGuard<'_, ()>, VaultError> {
        self.user_activity();
        if self.read_only {
            return Err(VaultError::ReadOnly);
        }
        self.mutation.lock().map_err(|_| VaultError::Unavailable)
    }
}

#[uniffi::export]
impl MobileVault {
    #[uniffi::constructor]
    #[must_use]
    pub fn new(provider: Box<dyn DocumentProvider>, read_only: bool) -> Self {
        Self {
            provider,
            active: Mutex::default(),
            read_only,
            mutation: Mutex::new(()),
            pending_attachment: Mutex::default(),
            reading: Mutex::default(),
            read_finished: std::sync::Condvar::default(),
        }
    }

    /// # Errors
    /// Returns an error if enumeration fails.
    pub fn entries(&self) -> Result<Vec<Entry>, VaultError> {
        Ok(self.listing(None)?.0)
    }

    /// # Errors
    /// Rejects invalid paths and non-UTF-8 documents without lossy conversion.
    pub fn read_text(&self, path: String) -> Result<String, VaultError> {
        validate(&path)?;
        self.user_activity();
        let text = String::from_utf8(self.provider.read(path.clone())?)
            .map_err(|_| VaultError::Unavailable)?;
        if let Ok(_guard) = self.mutation.try_lock() {
            let path = std::path::PathBuf::from(path);
            for catalog in self.catalogs() {
                catalog.opened_text(&path, &text);
            }
        }
        Ok(text)
    }

    /// # Errors
    /// Rejects stale edits, read-only grants and incomplete writes.
    pub fn save(&self, path: String, expected: String, data: &str) -> Result<(), VaultError> {
        validate(&path)?;
        let _guard = self.writable()?;
        self.replace(path.clone(), expected, data)?;
        self.saved(path.into(), data.as_bytes());
        Ok(())
    }

    /// Keep a conflicting draft in the nearest existing folder, under a free name.
    /// # Errors
    /// Fails without touching any document. Keep the draft in that case.
    pub fn save_copy(&self, path: &str, data: &str) -> Result<String, VaultError> {
        self.create_available(path, data, true)
    }

    /// Save a conflict version without interpreting its bytes as a text document.
    /// # Errors
    /// Refuses read-only vaults, unsafe paths and unverifiable provider writes.
    #[expect(
        clippy::needless_pass_by_value,
        reason = "UniFFI maps owned bytes to Kotlin ByteArray like DocumentProvider.read"
    )]
    pub fn save_copy_bytes(&self, path: &str, data: Vec<u8>) -> Result<String, VaultError> {
        self.create_available_bytes(path, &data, true)
    }

    /// # Errors
    /// Rejects invalid names and occupied destinations.
    pub fn create_item(
        &self,
        parent: &str,
        kind: TextKey,
        name: &str,
    ) -> Result<String, VaultError> {
        let _guard = self.writable()?;
        let child = child_name(kind, name).ok_or(VaultError::Unavailable)?;
        let path = if parent.is_empty() {
            child
        } else {
            format!("{parent}/{child}")
        };
        validate(&path)?;
        crate::files::check_destination(&self.siblings(&path)?, &path)?;
        let content = if kind == TextKey::NewBase {
            datalith_vault::file_ops::NEW_BASE_CONTENT
        } else {
            ""
        };
        self.provider.create(
            path.clone(),
            kind == TextKey::NewFolder,
            content.as_bytes().to_vec(),
        )?;
        if kind != TextKey::NewFolder {
            self.saved((&path).into(), content.as_bytes());
        }
        Ok(path)
    }
}

impl MobileVault {
    pub(crate) fn create_available(
        &self,
        path: &str,
        data: &str,
        fallback: bool,
    ) -> Result<String, VaultError> {
        self.create_available_bytes(path, data.as_bytes(), fallback)
    }

    pub(crate) fn available_path(&self, path: &str, fallback: bool) -> Result<String, VaultError> {
        let (mut parent, name) = path.rsplit_once('/').unwrap_or(("", path));
        let entries = self.entries()?;
        while !parent.is_empty()
            && !entries
                .iter()
                .any(|entry| entry.folder && entry.path == parent)
        {
            if !fallback {
                return Err(VaultError::Unavailable);
            }
            parent = parent.rsplit_once('/').map_or("", |(folder, _)| folder);
        }
        let occupied: std::collections::HashSet<_> = entries
            .iter()
            .map(|entry| crate::files::name_key(&entry.path))
            .collect();
        let copy = datalith_vault::path::unique_path_with(
            std::path::Path::new(parent),
            name,
            |candidate| occupied.contains(&crate::files::name_key(&candidate.to_string_lossy())),
        )
        .to_string_lossy()
        .into_owned();
        crate::files::check_destination(&entries, &copy)?;
        Ok(copy)
    }

    pub(crate) fn create_available_bytes(
        &self,
        path: &str,
        data: &[u8],
        fallback: bool,
    ) -> Result<String, VaultError> {
        validate(path)?;
        let _guard = self.writable()?;
        let copy = self.available_path(path, fallback)?;
        self.provider.create(copy.clone(), false, data.to_vec())?;
        if self.provider.read(copy.clone())? != data {
            return Err(VaultError::Unavailable);
        }
        self.saved((&copy).into(), data);
        Ok(copy)
    }
}
