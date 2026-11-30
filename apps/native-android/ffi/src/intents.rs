use crate::{DocumentProvider, FfiError, Result, provider::Adapter};
use datalith_core::{deeplink, markdown::build_note_document};
use datalith_vault::{path::unique_path, source, source::provider::Mount};
use std::{
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

#[derive(Debug, PartialEq, uniffi::Record)]
pub struct OpenTarget {
    pub vault: String,
    pub path: String,
}

#[uniffi::export]
pub fn parse_open_target(url: &str) -> Option<OpenTarget> {
    let deeplink::DeepLink::OpenNote { vault, path } = deeplink::parse(url)? else {
        return None;
    };
    if vault.trim().is_empty() || path.trim().is_empty() {
        return None;
    }
    let path = deeplink::resolve_in_vault(Path::new(""), &path)?;
    Some(OpenTarget {
        vault,
        path: path.to_str()?.to_owned(),
    })
}

#[uniffi::export]
pub fn clip_document(source_url: Option<String>, created: String, body: &str) -> String {
    let mut fields = vec![("created".to_owned(), created)];
    if let Some(url) = source_url {
        fields.push(("source".to_owned(), url));
    }
    build_note_document(&fields, body)
}

// A short-lived provider mount lets a share save while the workspace has its own live catalog.
// SAF publishes a change notification to the workspace after exclusive creation.
#[uniffi::export]
pub fn save_clip(
    provider: Box<dyn DocumentProvider>,
    folder: &str,
    title: &str,
    document: &str,
) -> Result<String> {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let mount = Mount::new(
        &format!("clip-{}", NEXT.fetch_add(1, Ordering::Relaxed)),
        Arc::new(Adapter(provider)),
    )
    .map_err(FfiError::from_error)?;
    let clean: String = title
        .trim()
        .chars()
        .map(|c| {
            if c.is_control() || r#"<>:"/\|?*"#.contains(c) {
                ' '
            } else {
                c
            }
        })
        .collect();
    let clean = clean.trim_matches([' ', '.']);
    if clean.is_empty() {
        return Err(FfiError::from_error("Enter a note title"));
    }
    let name = if clean.to_lowercase().ends_with(".md") {
        clean.to_owned()
    } else {
        format!("{clean}.md")
    };
    let mut dir = mount.root().to_owned();
    for segment in folder.split('/').filter(|s| !s.is_empty()) {
        if segment.starts_with('.') || segment.contains('\\') {
            return Err(FfiError::from_error("Invalid destination"));
        }
        dir.push(segment);
        if !source::is_dir(&dir) {
            source::create_dir(&dir)
                .or_else(|e| if source::is_dir(&dir) { Ok(()) } else { Err(e) })
                .map_err(FfiError::from_error)?;
        }
    }
    let path = loop {
        let path = unique_path(&dir, &name);
        match source::save_version(&path, None, document.as_bytes()) {
            Ok(()) => break path,
            Err(_) if source::exists(&path) => continue,
            Err(error) => return Err(FfiError::from_error(error)),
        }
    };
    Ok(path
        .strip_prefix(mount.root())
        .map_err(FfiError::from_error)?
        .to_string_lossy()
        .into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mobile_routes_require_named_vault_and_contained_file() {
        assert_eq!(
            parse_open_target("datalith://open?vault=A%20B&path=Clips%2FC.md")
                .unwrap()
                .path,
            "Clips/C.md"
        );
        for url in [
            "datalith://launch",
            "datalith://open?vault=&path=A",
            "datalith://open?vault=A&path=%2E%2E%2Fsecret",
        ] {
            assert!(parse_open_target(url).is_none());
        }
    }
    #[test]
    fn clip_uses_shared_frontmatter_serializer() {
        let doc = clip_document(
            Some("https://example.com".into()),
            "2026-12-01".into(),
            "Body",
        );
        assert!(doc.contains("source:") && doc.contains("created:") && doc.ends_with("Body"));
    }
}
