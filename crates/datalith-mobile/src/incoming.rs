//! Incoming URLs describe navigation only. Saving a share is a separate, explicit action.
use crate::{MobileVault, TextKey, VaultError, child_name, storage::validate};
use percent_encoding::{NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};

#[derive(Debug, PartialEq, Eq, uniffi::Enum)]
pub enum IncomingLink {
    Launch,
    OpenNote { vault: String, path: String },
    UnknownVault,
    Invalid,
}

fn safe_relative(path: &str) -> bool {
    validate(path).is_ok()
        && !path.contains(char::is_control)
        && !path
            .split('/')
            .next()
            .is_some_and(|first| first.contains(':'))
}

fn usable_id(vault: &str) -> bool {
    !vault.trim().is_empty() && !vault.contains(char::is_control)
}

#[uniffi::export]
#[must_use]
pub fn datalith_link(vault: &str, path: &str) -> Option<String> {
    if !usable_id(vault) || !safe_relative(path) {
        return None;
    }
    let encode = |s: &str| utf8_percent_encode(s, NON_ALPHANUMERIC).to_string();
    Some(format!(
        "datalith://open?vault={}&path={}",
        encode(vault),
        encode(path)
    ))
}

#[uniffi::export]
#[must_use]
pub fn incoming_link(url: &str, known_vaults: &[String]) -> IncomingLink {
    let Some(rest) = url.strip_prefix("datalith://") else {
        return IncomingLink::Invalid;
    };
    let (route, query) = rest.split_once('?').unwrap_or((rest, ""));
    match route {
        "launch" => return IncomingLink::Launch,
        "open" => {}
        _ => return IncomingLink::Invalid,
    }
    let field = |key: &str| {
        let (_, v) = query
            .split('&')
            .rev()
            .filter_map(|s| s.split_once('='))
            .find(|(k, _)| *k == key)?;
        percent_decode_str(v)
            .decode_utf8()
            .ok()
            .map(std::borrow::Cow::into_owned)
    };
    let (Some(vault), Some(path)) = (field("vault"), field("path")) else {
        return IncomingLink::Invalid;
    };
    let path = path.replace('\\', "/");
    if !usable_id(&vault) || !safe_relative(&path) {
        return IncomingLink::Invalid;
    }
    let Some(known) = datalith_vault::path::resolve_vault_id(&vault, known_vaults) else {
        return IncomingLink::UnknownVault;
    };
    IncomingLink::OpenNote {
        vault: known.to_string_lossy().into_owned(),
        path,
    }
}

#[uniffi::export]
#[must_use]
pub fn shared_note_title(title: &str, content: &str) -> String {
    let source = [title, content]
        .into_iter()
        .map(str::trim)
        .find(|s| !s.is_empty())
        .unwrap_or_default();
    let mut name = String::new();
    for c in source.lines().next().unwrap_or_default().chars() {
        if name.len().saturating_add(c.len_utf8()) > 200 {
            break;
        }
        if crate::files::refused_name_character(c) {
            name.push(' ');
        } else {
            name.push(c);
        }
    }
    let cleaned = name.trim_matches(|c: char| c == '.' || c.is_whitespace());
    if cleaned.is_empty() {
        crate::text(TextKey::SharedNote)
    } else {
        cleaned.to_owned()
    }
}

fn note_path(folder: &str, title: &str) -> Result<String, VaultError> {
    if !folder.is_empty() && !safe_relative(folder) {
        return Err(VaultError::Unavailable);
    }
    let name = child_name(TextKey::NewNote, title)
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
    let clean = filename.replace(crate::files::refused_name_character, "-");
    let name = clean.trim_matches(|c: char| c == '.' || c.is_whitespace());
    if name.is_empty() {
        return crate::text(TextKey::SharedNote);
    }
    if name.len() <= 240 {
        return name.to_owned();
    }
    let extension = name
        .rfind('.')
        .and_then(|i| name.get(i..))
        .filter(|ext| ext.len() < 236)
        .unwrap_or_default();
    let end = name.floor_char_boundary(240_usize.saturating_sub(extension.len()));
    let stem = name
        .split_at(end)
        .0
        .trim_end_matches(|c: char| c == '.' || c.is_whitespace());
    format!("{stem}{extension}")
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
    ) -> Result<String, VaultError> {
        let _ = note_path(folder, title)?;
        if crate::invalid_name_text(filename).is_some() || filename.len() > 240 {
            return Err(VaultError::Unavailable);
        }
        if is_text
            && let Ok(body) = std::str::from_utf8(&data)
            && !body.trim().is_empty()
            && !body.contains('\0')
        {
            return self.save_shared_note(folder, title, body);
        }
        let path = if folder.is_empty() {
            filename.to_owned()
        } else {
            format!("{folder}/{filename}")
        };
        let saved = self.create_available_bytes(&path, &data, false)?;
        let leaf = saved.rsplit('/').next().ok_or(VaultError::Unavailable)?;
        self.save_shared_note(folder, title, &shared_attachment_markdown(leaf))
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
        let path = note_path(folder, title)?;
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

#[cfg(test)]
mod tests {
    use super::*;
    use IncomingLink::{Invalid, Launch, OpenNote, UnknownVault};

    #[test]
    fn desktop_routes() {
        let known = ["/folder/My Vault".to_owned(), "Names".to_owned()];
        let note = |path: &str| OpenNote {
            vault: "/folder/My Vault".to_owned(),
            path: path.into(),
        };
        for (url, expected) in [
            ("datalith://launch", Launch),
            ("datalith://launch?path=ignored", Launch),
            (
                "datalith://open?vault=My%20Vault&path=Clips%2FMy%20Note.md",
                note("Clips/My Note.md"),
            ),
            (
                "datalith://open?vault=%2Ffolder%2FMy%20Vault&path=A%5CB.md",
                note("A/B.md"),
            ),
            (
                "datalith://open?vault=Names&vault=My%20Vault&path=X&ignored=Y&path=a+b%2520.md",
                note("a+b%20.md"),
            ),
            (
                "datalith://open?vault=My%20Vault&path=a%3Db%26c%23d.md",
                note("a=b&c#d.md"),
            ),
            ("datalith://open?vault=Other&path=Clips.md", UnknownVault),
            ("datalith://open", Invalid),
            ("datalith://open?path=note.md", Invalid),
            ("datalith://open?vault=Names", Invalid),
            ("datalith://open?vault=Names&path=..%2Fescape.md", Invalid),
            ("datalith://open?vault=Names&path=..%5Cescape.md", Invalid),
            ("datalith://open?vault=Names&path=%2Fetc%2Fpasswd", Invalid),
            ("datalith://create?vault=Names&path=x.md", Invalid),
            ("datalith://unknown", Invalid),
            ("https://example.com", Invalid),
        ] {
            assert_eq!(incoming_link(url, &known), expected, "{url}");
        }
    }

    #[test]
    #[allow(clippy::unwrap_used)]
    fn incoming_links_are_data_only() {
        let known = ["A+B & 🌲".to_owned()];
        let path = "Inbox/Réunion + %23.md";
        let url = datalith_link("A+B & 🌲", path).unwrap();
        assert_eq!(
            incoming_link(&url, &known),
            OpenNote {
                vault: "A+B & 🌲".into(),
                path: path.into()
            }
        );
        for p in [
            "",
            "%2E%2E/b",
            "a/%2E%2e/b",
            "C:%5Coutside",
            "\\server",
            "%FF",
            "a%00b",
            "a%0Ab",
            ".datalith/cache",
            "a//b",
        ] {
            assert_eq!(
                incoming_link(
                    &format!("datalith://open?vault=Names&path={p}"),
                    &["Names".into()]
                ),
                Invalid,
                "{p}"
            );
        }
        assert!(datalith_link("V", "../x").is_none());
        assert!(datalith_link("", "x").is_none());
    }
}
