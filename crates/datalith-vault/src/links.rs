//! Where a link followed in a document leads: one rule for the desktop and the mobile apps.
//!
//! A link is a Markdown link's URL or a wiki link's target, which the renderer turns into a
//! percent-encoded URL (`datalith_core::markdown`). [`resolve`] tries, in order: an explicitly
//! relative path (`./`, `../`) that exists, the same path resolved by the catalog (extensionless),
//! the catalog's vault-wide resolution, a plain relative path that exists, and finally an external
//! URL. Anything else is not found.

use std::path::{Path, PathBuf};

use datalith_core::markdown::is_external_url;
use percent_encoding::percent_decode_str;

use crate::VaultCatalog;
use crate::path::{path_to_vault_relative, resolve_relative_link};

/// Where a link leads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkTarget {
    /// A file of the vault, to open.
    File(PathBuf),
    /// A URL for the system to open, as authored.
    External,
    /// No file of the vault, and not a URL.
    NotFound,
}

/// Strips the fragment and query from `url` and percent-decodes the rest.
///
/// The delimiters are structural in the raw URL, so they are split off before decoding: a
/// percent-encoded `#` or `?` is part of the file name.
#[must_use]
pub fn link_target(url: &str) -> String {
    let raw_target = url.split_once(['#', '?']).map_or(url, |(target, _)| target);
    percent_decode_str(raw_target)
        .decode_utf8_lossy()
        .trim()
        .to_owned()
}

/// Where `url`, followed in the document at `source`, leads.
///
/// `None` for a link to a fragment of the same document. `root` and `catalog` are the open
/// vault's, when one is open; `openable` says whether the app opens a file that exists.
#[must_use]
pub fn resolve(
    url: &str,
    source: &Path,
    root: Option<&Path>,
    catalog: Option<&VaultCatalog>,
    openable: impl Fn(&Path) -> bool,
) -> Option<LinkTarget> {
    let target = link_target(url);
    let target = target.as_str();
    // A fragment-only link points inside the current document.
    if target.is_empty() {
        return None;
    }
    let explicitly_relative = target.starts_with("./") || target.starts_with("../");
    let relative = root.and_then(|root| resolve_relative_link(source, target, root));
    // ./ or ../ that exists on disk.
    if explicitly_relative && let Some(resolved) = relative.as_ref().filter(|path| openable(path)) {
        return Some(LinkTarget::File(resolved.clone()));
    }
    // ./ or ../ without an extension: the catalog, scoped by the relative folder.
    if explicitly_relative
        && let Some(relative_target) = root
            .zip(relative.as_deref())
            .and_then(|(root, path)| path_to_vault_relative(path, root).ok().flatten())
        && let Some(resolved) = catalog.and_then(|catalog| catalog.resolve(&relative_target))
    {
        return Some(LinkTarget::File(resolved));
    }
    // Vault-wide catalog resolution.
    if let Some(resolved) = catalog.and_then(|catalog| catalog.resolve(target)) {
        return Some(LinkTarget::File(resolved));
    }
    // A plain relative file the catalog does not know.
    if let Some(resolved) = relative.filter(|path| openable(path)) {
        return Some(LinkTarget::File(resolved));
    }
    Some(if is_external_url(target) {
        LinkTarget::External
    } else {
        LinkTarget::NotFound
    })
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use datalith_core::file_types::registered_file_types;

    use super::{LinkTarget, link_target, resolve};
    use crate::{VaultCatalog, source};

    #[test]
    fn link_targets_drop_the_fragment_then_decode() {
        assert_eq!(link_target("My%20Note#Part"), "My Note");
        assert_eq!(link_target("a%23b.md?x=1"), "a#b.md");
        assert_eq!(link_target("#Part"), "");
    }

    #[test]
    fn links_resolve_like_the_desktop() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        crate::testing::copy_docs_vault(&root).unwrap();
        std::fs::write(root.join("formats/notes.txt"), "plain").unwrap();
        let catalog = VaultCatalog::open(&root, registered_file_types()).unwrap();
        catalog.await_initial_sync().unwrap();
        let source = root.join("formats/Markdown.md");
        let openable =
            |path: &Path| source::is_file(path) && registered_file_types().kind(path).is_some();
        let follow = |url: &str| resolve(url, &source, Some(&root), Some(&catalog), openable);
        let file = |path: &str| Some(LinkTarget::File(root.join(path)));
        // The catalog, vault-wide, by name or qualified path.
        assert_eq!(follow("Basics"), file("Basics.md"));
        assert_eq!(
            follow("formats/bases/Graph"),
            file("formats/bases/Graph.md")
        );
        assert_eq!(follow("Tour.todotxt"), file("Tour.todotxt"));
        // Explicitly relative, with and without an extension.
        assert_eq!(follow("./Properties.md"), file("formats/Properties.md"));
        assert_eq!(follow("../Welcome"), file("Welcome.md"));
        assert_eq!(follow("Properties.md#Types"), file("formats/Properties.md"));
        // A file the app does not open, a URL, nothing, a fragment.
        assert_eq!(follow("notes.txt"), Some(LinkTarget::NotFound));
        assert_eq!(follow("https://example.com/a"), Some(LinkTarget::External));
        assert_eq!(
            follow("mailto:someone@example.com"),
            Some(LinkTarget::External)
        );
        assert_eq!(follow("Nowhere"), Some(LinkTarget::NotFound));
        assert_eq!(follow("#Top"), None);
        // Never outside the vault.
        assert_eq!(follow("../../outside.md"), Some(LinkTarget::NotFound));
    }
}
