//! Incoming URLs describe navigation only. Saving a share is a separate, explicit action.
use crate::{MobileVault, TextKey, VaultError, child_name};
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};

pub use datalith_vault::incoming::IncomingLink;
use datalith_vault::incoming::{self, safe_relative};

#[uniffi::remote(Enum)]
pub enum IncomingLink {
    Launch,
    OpenNote { vault: String, path: String },
    UnknownVault,
    Invalid,
}

#[uniffi::export]
#[must_use]
pub fn datalith_link(vault: &str, path: &str) -> Option<String> {
    incoming::datalith_link(vault, path)
}

#[uniffi::export]
#[must_use]
pub fn incoming_link(url: &str, known_vaults: &[String]) -> IncomingLink {
    incoming::incoming_link(url, known_vaults)
}

#[uniffi::export]
#[must_use]
pub fn shared_note_title(title: &str, content: &str) -> String {
    datalith_core::file_names::shared_note_title(title, content)
        .unwrap_or_else(|| crate::text(TextKey::SharedNote))
}

fn document_path(folder: &str, title: &str, kind: TextKey) -> Result<String, VaultError> {
    if !folder.is_empty() && !safe_relative(folder) {
        return Err(VaultError::Unavailable);
    }
    let name = child_name(kind, title)
        .filter(|n| n.len() <= 240)
        .ok_or(VaultError::Unavailable)?;
    Ok(if folder.is_empty() {
        name
    } else {
        format!("{folder}/{name}")
    })
}

#[uniffi::export]
#[must_use]
pub const fn shared_file_limit_bytes() -> u64 {
    20_000_000
}

#[uniffi::export]
#[must_use]
pub fn safe_shared_filename(filename: &str) -> String {
    datalith_core::file_names::safe_shared_filename(filename)
        .unwrap_or_else(|| crate::text(TextKey::SharedNote))
}

#[uniffi::export]
#[must_use]
pub fn shared_attachment_markdown(filename: &str) -> String {
    use datalith_core::file_types::FileKind;
    let prefix = if matches!(
        FileKind::for_path(std::path::Path::new(filename)),
        Some(FileKind::Image)
    ) {
        "!"
    } else {
        ""
    };
    let label = filename.replace('[', r"\[").replace(']', r"\]");
    let target = utf8_percent_encode(filename, NON_ALPHANUMERIC);
    format!("{prefix}[{label}](./{target})")
}

#[uniffi::export]
impl MobileVault {
    /// Proposes a destination for an exclusive, streamed provider creation.
    /// # Errors
    /// Refuses read-only grants, unsafe paths and missing folders.
    pub fn available_shared_path(
        &self,
        folder: &str,
        filename: &str,
    ) -> Result<String, VaultError> {
        if filename.contains(['/', '\\']) || (!folder.is_empty() && !safe_relative(folder)) {
            return Err(VaultError::Unavailable);
        }
        let name = safe_shared_filename(filename);
        let path = if folder.is_empty() {
            name
        } else {
            format!("{folder}/{name}")
        };
        let _guard = self.writable()?;
        self.available_path(&path, false)
    }

    /// Import text verbatim or keep an attachment beside a new Markdown note.
    /// Both creations are exclusive. A failed second write never removes a file.
    /// # Errors
    /// Refuses invalid names, a missing folder or a read-only grant.
    #[expect(
        clippy::needless_pass_by_value,
        reason = "UniFFI maps owned bytes to Kotlin ByteArray like DocumentProvider.read"
    )]
    pub fn save_shared_file(
        &self,
        folder: &str,
        title: &str,
        filename: &str,
        data: Vec<u8>,
        is_text: bool,
        caption: &str,
    ) -> Result<String, VaultError> {
        if caption.contains('\0') {
            return Err(VaultError::Unavailable);
        }
        let length = u64::try_from(data.len()).map_err(|_| VaultError::Unavailable)?;
        if filename.contains(['/', '\\']) || length > shared_file_limit_bytes() {
            return Err(VaultError::Unavailable);
        }
        let filename = safe_shared_filename(filename);
        let extension = std::path::Path::new(&filename)
            .extension()
            .and_then(std::ffi::OsStr::to_str)
            .unwrap_or_default();
        if extension.eq_ignore_ascii_case("todotxt") {
            let path = document_path(folder, title, TextKey::NewTasks)?;
            return self.create_available_bytes(&path, &data, false);
        }
        let note = document_path(folder, title, TextKey::NewNote)?;
        if extension.eq_ignore_ascii_case("md") || extension.eq_ignore_ascii_case("markdown") {
            return self.create_available_bytes(&note, &data, false);
        }
        if is_text
            && let Ok(body) = std::str::from_utf8(&data)
            && !body.trim().is_empty()
            && !body.contains('\0')
        {
            return self.save_shared_note(folder, title, body);
        }
        let path = if folder.is_empty() {
            filename
        } else {
            format!("{folder}/{filename}")
        };
        // A failed note write may have reached disk. Never delete its attachment.
        let mut pending = self
            .pending_attachment
            .lock()
            .map_err(|_| VaultError::Unavailable)?;
        let saved = if let Some((original, saved)) = pending.as_ref()
            && *original == path
            && self.provider.list()?.iter().any(|entry| {
                entry.path == *saved
                    && !entry.folder
                    && entry.size_bytes.is_none_or(|size| size == length)
            })
            && self.provider.read(saved.clone())? == data
        {
            saved.clone()
        } else {
            self.create_available_bytes(&path, &data, false)?
        };
        *pending = Some((path, saved.clone()));
        let leaf = saved.rsplit('/').next().ok_or(VaultError::Unavailable)?;
        let mut content = shared_attachment_markdown(leaf);
        if !caption.trim().is_empty() {
            content.push_str("\n\n");
            content.push_str(caption);
        }
        let result = self.save_shared_note(folder, title, &content)?;
        *pending = None;
        drop(pending);
        Ok(result)
    }

    /// Save a rendered clip with the same property order and YAML writer as the desktop server.
    /// # Errors
    /// Rejects invalid names, empty clips, missing folders and read-only grants.
    pub fn save_web_clip(
        &self,
        folder: &str,
        title: &str,
        properties: std::collections::HashMap<String, String>,
        content: &str,
    ) -> Result<String, VaultError> {
        if content.trim().is_empty() || content.contains('\0') {
            return Err(VaultError::Unavailable);
        }
        let path = document_path(folder, title, TextKey::NewNote)?;
        let mut properties: Vec<_> = properties.into_iter().collect();
        properties.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        let document = datalith_core::markdown::build_note_document(&properties, content);
        self.create_available(&path, &document, false)
    }

    /// Invoke only after the user confirms the destination and title.
    /// # Errors
    /// Rejects missing folders, invalid titles, empty content and read-only grants.
    pub fn save_shared_note(
        &self,
        folder: &str,
        title: &str,
        content: &str,
    ) -> Result<String, VaultError> {
        if content.trim().is_empty() || content.contains('\0') {
            return Err(VaultError::Unavailable);
        }
        let path = document_path(folder, title, TextKey::NewNote)?;
        let mut properties = vec![("title".to_owned(), title.trim().to_owned())];
        let value = content.trim();
        if (value.starts_with("https://") || value.starts_with("http://"))
            && !value.contains(char::is_whitespace)
        {
            properties.push(("source".to_owned(), value.to_owned()));
        }
        let document = datalith_core::markdown::build_note_document(&properties, content);
        self.create_available(&path, &document, false)
    }
}
