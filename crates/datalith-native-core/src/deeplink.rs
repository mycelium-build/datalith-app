//! `datalith://` links (capability `DeepLink`): the desktop's routes and parsing
//! (`datalith_core::deeplink`), and its vault rule where a vault has a path (§11).
//!
//! The Datalith Core apps also register `datalith-core://`, so they install beside Datalith
//! Native, which keeps `datalith://` too; both schemes carry the same routes.
//!
//! `launch` only brings the app forward. `open?vault=…&path=…` opens `path` in the vault `vault`
//! names: the recent vault whose folder is that path, else the one of that name (the
//! documentation's included), as the desktop's `resolve_vault_id`; mobile vaults are grants, so
//! a vault with no path on this device is found by its name only.

use std::path::{Component, Path};

use datalith_core::deeplink::{self, DeepLink};

use crate::IconId;
use crate::strings::{self, TextId};
use crate::update::{Outbox, State};
use crate::view::{LinkVault, ToastKind};

/// A vault-relative path from a link, with `/` separators: `None` for one that leaves the vault
/// or names nothing.
#[must_use]
pub fn relative_path(path: &str) -> Option<String> {
    let portable = path.replace('\\', "/");
    deeplink::resolve_in_vault(Path::new(""), &portable)?;
    let mut parts = Vec::new();
    for component in Path::new(&portable).components() {
        match component {
            Component::Normal(part) => parts.push(part.to_str()?),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

/// What a `datalith://` URL asks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Link {
    /// Bring the app forward: nothing to do.
    Launch,
    /// Open `path` in the vault `vault` names.
    Open { vault: String, path: String },
    /// Not a `datalith://` route, or an `open` route without a vault or a usable path.
    Invalid,
}

/// The apps' own scheme, read as `datalith://`.
const APP_SCHEME_PREFIX: &str = "datalith-core://";

/// Reads a `datalith://` or `datalith-core://` URL.
#[must_use]
pub fn parse(url: &str) -> Link {
    let url = url
        .strip_prefix(APP_SCHEME_PREFIX)
        .map_or_else(|| url.to_owned(), |rest| format!("datalith://{rest}"));
    match deeplink::parse(&url) {
        Some(DeepLink::Launch) => Link::Launch,
        Some(DeepLink::OpenNote { vault, path }) => match relative_path(&path) {
            Some(path) if !vault.trim().is_empty() => Link::Open { vault, path },
            _ => Link::Invalid,
        },
        None => Link::Invalid,
    }
}

/// `Action::DeepLink`.
pub fn open(state: &mut State, url: &str, out: &mut Outbox) {
    match parse(url) {
        Link::Launch => {}
        Link::Open { vault, path } => {
            // A link leaves Settings for what it opens.
            state.settings.clear();
            crate::files::open_link(state, LinkVault::Named { name: vault }, path, out);
        }
        Link::Invalid => {
            let text = strings::text(TextId::ToastLinkInvalid, &state.config.locale).to_owned();
            crate::toasts::push(
                state,
                ToastKind::Error,
                IconId::TriangleAlert,
                text,
                None,
                out,
            );
        }
    }
}
