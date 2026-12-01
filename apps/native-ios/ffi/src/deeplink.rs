//! Parsing and path containment ported from apps/desktop/src/app/deeplink.rs.
use std::path::{Component, Path};

#[derive(Debug, PartialEq, Eq, uniffi::Enum)]
pub enum DeepLink {
    Launch,
    Open { vault: String, path: String },
}

#[must_use]
#[uniffi::export]
pub fn parse_deep_link(url: &str) -> Option<DeepLink> {
    let remainder = url.strip_prefix("datalith://")?;
    let (route, query) = remainder.split_once('?').unwrap_or((remainder, ""));
    match route {
        "launch" => Some(DeepLink::Launch),
        "open" => {
            let mut vault = None;
            let mut path = None;
            for (key, value) in query.split('&').filter_map(|pair| pair.split_once('=')) {
                let field = match key {
                    "vault" => &mut vault,
                    "path" => &mut path,
                    _ => continue,
                };
                *field = Some(
                    percent_encoding::percent_decode_str(value)
                        .decode_utf8_lossy()
                        .into_owned(),
                );
            }
            Some(DeepLink::Open {
                vault: vault?,
                path: path?,
            })
        }
        _ => None,
    }
}

#[must_use]
#[uniffi::export]
pub fn resolve_link_vault(id: &str, paths: Vec<String>) -> Option<String> {
    datalith_vault::path::resolve_vault_id(id, paths)
        .and_then(|path| path.to_str().map(str::to_owned))
}

#[must_use]
#[uniffi::export]
pub fn relative_link_path(path: &str) -> Option<String> {
    let portable = path.replace('\\', "/");
    let mut parts = Vec::new();
    for component in Path::new(&portable).components() {
        match component {
            Component::Normal(part) => parts.push(part.to_str()?),
            Component::CurDir => {}
            _ => return None,
        }
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_routes_and_decoding() {
        assert_eq!(
            parse_deep_link("datalith://launch?ignored"),
            Some(DeepLink::Launch)
        );
        assert_eq!(
            parse_deep_link(
                "datalith://open?vault=A&path=old&ignored&line=4&vault=My%20Vault&path=Clips%2FA+B.md"
            ),
            Some(DeepLink::Open {
                vault: "My Vault".into(),
                path: "Clips/A+B.md".into()
            })
        );
        for invalid in [
            "https://open",
            "datalith://other",
            "datalith://open?path=p",
            "datalith://open?vault=v",
        ] {
            assert_eq!(parse_deep_link(invalid), None);
        }
        let paths = vec!["/one/Notes".into(), "/two/Notes".into()];
        assert_eq!(
            resolve_link_vault("Notes", paths.clone()).as_deref(),
            Some("/one/Notes")
        );
        assert_eq!(
            resolve_link_vault("/two/Notes", paths).as_deref(),
            Some("/two/Notes")
        );
        assert_eq!(
            relative_link_path("./Clips\\Note.md").as_deref(),
            Some("Clips/Note.md")
        );
        for invalid in ["/outside.md", "Clips/../Note.md", "..\\x"] {
            assert_eq!(relative_link_path(invalid), None);
        }
    }
}
