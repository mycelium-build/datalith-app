//! Navigation through datalith:// URLs, restricted to known vaults and visible relative paths.
use percent_encoding::{NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};

#[derive(Debug, PartialEq, Eq)]
pub enum IncomingLink {
    Launch,
    OpenNote { vault: String, path: String },
    UnknownVault,
    Invalid,
}

/// Also exclude control characters and drive or scheme prefixes from shared paths.
#[must_use]
pub fn safe_relative(path: &str) -> bool {
    crate::path::is_visible_relative_path(path)
        && !path.contains(char::is_control)
        && !path
            .split('/')
            .next()
            .is_some_and(|first| first.contains(':'))
}

fn usable_id(vault: &str) -> bool {
    !vault.trim().is_empty() && !vault.contains(char::is_control)
}

/// Encode a vault identifier and note path for navigation.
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

/// Decode a launch or open request and resolve the vault against known locations.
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
    let Some(known) = crate::path::resolve_vault_id(&vault, known_vaults) else {
        return IncomingLink::UnknownVault;
    };
    IncomingLink::OpenNote {
        vault: known.to_string_lossy().into_owned(),
        path,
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
