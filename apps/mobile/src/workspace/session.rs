//! Store vault-relative routes so sandbox relocation does not invalidate a session.
use super::{ViewMode, Workspace};
use datalith_vault::source;
use gpui_kit::{Context, Window, point, px};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    path::{Component, Path, PathBuf},
};

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub(super) struct Route {
    folder: PathBuf,
    document: Option<PathBuf>,
    /// Remembered for earlier builds, never restored: a query left from
    /// before would turn the sidebar into search results by itself.
    query: String,
    /// Written for earlier builds, which could search one folder only.
    whole: bool,
    scroll: f32,
}
impl Route {
    /// The same folder and document: only the scroll may differ.
    fn same_place(&self, other: &Self) -> bool {
        self.folder == other.folder && self.document == other.document
    }
}
#[derive(Default, Clone, Serialize, Deserialize)]
struct DocumentState {
    editing: bool,
    selection: std::ops::Range<usize>,
    reversed: bool,
    scroll: [f32; 2],
}
#[derive(Default, Clone, Serialize, Deserialize)]
pub(super) struct Session {
    current: Route,
    back: Vec<Route>,
    forward: Vec<Route>,
    documents: BTreeMap<PathBuf, DocumentState>,
    /// Vault-relative, most recently used first.
    #[serde(default)]
    recent: Vec<PathBuf>,
    /// The folders open in the sidebar's tree, vault-relative.
    #[serde(default)]
    expanded: Vec<PathBuf>,
}

fn inside(root: &Path, relative: &Path) -> Option<PathBuf> {
    relative
        .components()
        .all(|part| matches!(part,Component::Normal(n) if n!=".datalith"))
        .then(|| root.join(relative))
}
impl Workspace {
    fn session_key(&self) -> Option<String> {
        let root = self.root.as_ref()?;
        Some(if self.local_root.as_ref() == Some(root) {
            "local".into()
        } else {
            root.to_string_lossy().into_owned()
        })
    }
    pub(super) fn route(&self, cx: &Context<Self>) -> Option<Route> {
        self.route_in(cx)
    }
    fn route_in(&self, cx: &gpui_kit::App) -> Option<Route> {
        let root = self.root.as_ref()?;
        let folder = self.folders.last()?;
        Some(Route {
            folder: folder.path.strip_prefix(root).ok()?.into(),
            document: self
                .active
                .as_ref()
                .and_then(|p| p.strip_prefix(root).ok())
                .map(Path::to_owned),
            query: self.search.query(cx),
            whole: true,
            scroll: folder.scroll_y(),
        })
    }
    pub(super) fn record_route(&mut self, previous: Option<Route>, cx: &Context<Self>) {
        if self.restoring {
            return;
        }
        let current = self.route(cx);
        self.history.record(previous, current.as_ref());
    }
    pub(super) fn persist_session(&mut self, cx: &Context<Self>) {
        if self.restoring {
            return;
        }
        let Some((key, current)) = self.session_key().zip(self.route(cx)) else {
            return;
        };
        let Some(root) = &self.root else {
            return;
        };
        let documents = self
            .documents
            .iter()
            .filter_map(|(p, d)| {
                let h = d.handler.read(cx);
                let mut state = DocumentState {
                    editing: h.is_editing(),
                    ..Default::default()
                };
                if let Some(i) = h.input() {
                    let i = i.read(cx);
                    state.selection = i.selected_range();
                    state.reversed = i.is_selection_reversed();
                    let offset = i.scroll_offset();
                    state.scroll = [offset.x.into(), offset.y.into()];
                }
                Some((p.strip_prefix(root).ok()?.to_owned(), state))
            })
            .collect();
        self.preferences.sessions.insert(
            key,
            Session {
                current,
                documents,
                recent: self
                    .search
                    .recent
                    .iter()
                    .filter_map(|p| p.strip_prefix(root).ok().map(Path::to_owned))
                    .collect(),
                back: self.history.backward.clone(),
                forward: self.history.forward.clone(),
                expanded: self
                    .folders
                    .first()
                    .map_or_else(Vec::new, crate::browser::Folder::expanded),
            },
        );
        if let Err(e) = self.preferences.save() {
            self.message = Some(e.to_string());
        }
    }
    pub(super) fn restore_session(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = self
            .session_key()
            .and_then(|key| self.preferences.sessions.get(&key))
            .cloned()
        else {
            return;
        };
        let Some(root) = self.root.clone() else {
            return;
        };
        self.restoring = true;
        self.search.recent = session
            .recent
            .iter()
            .filter_map(|relative| inside(&root, relative))
            .filter(|p| self.in_vault(p))
            .collect();
        for (relative, state) in session.documents {
            let Some(path) = inside(&root, &relative) else {
                continue;
            };
            self.open(path.clone(), w, cx);
            self.restore_document(&path, state, cx);
        }
        self.history = super::navigation::History {
            backward: links_only(session.back),
            forward: links_only(session.forward),
        };
        if let Some(tree) = self.folders.first_mut() {
            tree.restore_expanded(&session.expanded);
        }
        self.active = None;
        if !self.visit(&session.current, w, cx) {
            let mut fallback = session.current;
            fallback.document = None;
            while !self.visit(&fallback, w, cx) && fallback.folder.pop() {}
        }
        self.restoring = false;
    }
    fn restore_document(&self, path: &Path, state: DocumentState, cx: &mut Context<Self>) {
        let Some(doc) = self.documents.get(path) else {
            return;
        };
        let mode = if state.editing {
            ViewMode::Edit
        } else {
            ViewMode::View
        };
        let input = doc.handler.update(cx, |h, cx| {
            if h.can_toggle_mode() {
                h.set_mode(mode, cx);
            }
            h.input().cloned()
        });
        if let Some(input) = input {
            input.update(cx, |i, cx| {
                i.set_selected_range_with_direction(state.selection, state.reversed, cx);
                i.set_scroll_offset(point(px(state.scroll[0]), px(state.scroll[1])), cx);
            });
        }
    }
    /// Whether `route` still exists to be visited and is somewhere other
    /// than `current`: a step to it would change what the screen shows.
    fn reachable(&self, route: &Route, current: Option<&Route>) -> bool {
        let Some(root) = &self.root else {
            return false;
        };
        let Some(folder) = inside(root, &route.folder) else {
            return false;
        };
        let doc = route.document.as_deref().and_then(|p| inside(root, p));
        source::is_dir(&folder)
            && (route.document.is_none() || doc.as_ref().is_some_and(|p| self.in_vault(p)))
            && current.is_none_or(|current| !route.same_place(current))
    }

    /// Whether Back (or Forward) through the history would arrive somewhere.
    pub(super) fn history_reaches(&self, forward: bool, cx: &gpui_kit::App) -> bool {
        let current = self.route_in(cx);
        self.history
            .reaches(forward, |route| self.reachable(route, current.as_ref()))
    }

    fn visit(&mut self, route: &Route, w: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(root) = self.root.clone() else {
            return false;
        };
        let doc = route.document.as_deref().and_then(|p| inside(&root, p));
        if !self.reachable(route, None) {
            return false;
        }
        // One tree from the root; a remembered folder opens in it.
        if self.folders.first().is_none_or(|f| f.path != root) {
            match crate::browser::Folder::new(root.clone()) {
                Ok(f) => self.folders = vec![f],
                Err(e) => {
                    self.message = Some(e.to_string());
                    return false;
                }
            }
        }
        self.folders.truncate(1);
        let folder = root.join(&route.folder);
        if let Some(tree) = self.folders.first_mut()
            && folder != root
            && !folder.is_symlink()
        {
            tree.expand_to(&folder);
        }
        if let Some(f) = self.folders.last() {
            f.restore(route.scroll);
        }
        self.active = None;
        self.close_pages();
        self.file_form = None;
        self.deleted_document = None;
        if let Some(p) = doc {
            self.open(p, w, cx);
        }
        true
    }
    pub(super) fn travel(&mut self, forward: bool, w: &mut Window, cx: &mut Context<Self>) {
        let previous = self.route(cx);
        self.restoring = true;
        let mut history = std::mem::take(&mut self.history);
        // A remembered place that is where the screen already is would make
        // the step look like nothing happened: skip it like a vanished one.
        let here = previous.clone();
        history.step(forward, previous, |route| {
            here.as_ref().is_none_or(|here| !route.same_place(here)) && self.visit(route, w, cx)
        });
        self.history = history;
        self.restoring = false;
        self.advance(!forward);
        self.persist_session(cx);
        cx.notify();
    }
}

/// The places of a remembered history that a link was followed from or to.
///
/// A link is always followed from a document to a document: a place without
/// one comes from an earlier build, where opening from the sidebar left
/// history, and would bring back a Back that leads to an empty screen.
fn links_only(routes: Vec<Route>) -> Vec<Route> {
    routes
        .into_iter()
        .filter(|route| route.document.is_some())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_history_from_an_earlier_build_keeps_only_links() -> anyhow::Result<()> {
        let old = r#"{"current":{"folder":"","document":"b.md","query":"","whole":true,"scroll":0.0},
            "back":[{"folder":"","document":null,"query":"","whole":true,"scroll":0.0},
                    {"folder":"","document":"a.md","query":"","whole":true,"scroll":0.0}],
            "forward":[],"documents":{}}"#;
        let session: Session = serde_json::from_str(old)?;
        let back = links_only(session.back);
        let documents: Vec<_> = back.iter().map(|r| r.document.as_deref()).collect();
        anyhow::ensure!(documents == [Some(Path::new("a.md"))]);
        Ok(())
    }

    #[test]
    fn sessions_from_earlier_builds_still_restore() -> anyhow::Result<()> {
        let old = r#"{"current":{"folder":"Notes","document":"Notes/a.md","query":"x","whole":false,"scroll":12.0},
            "back":[{"folder":"","document":null,"query":"","whole":true,"scroll":0.0}],
            "forward":[],"documents":{}}"#;
        let session: Session = serde_json::from_str(old)?;
        anyhow::ensure!(session.recent.is_empty());
        anyhow::ensure!(session.back.len() == 1 && session.current.query == "x");
        Ok(())
    }

    #[test]
    fn a_place_differs_by_more_than_its_scroll() {
        let folder = Route {
            folder: "Notes".into(),
            ..Route::default()
        };
        let scrolled = Route {
            scroll: 240.,
            ..folder.clone()
        };
        let note = Route {
            document: Some("Notes/a.md".into()),
            ..folder.clone()
        };
        let searched = Route {
            query: "a".into(),
            ..folder.clone()
        };
        assert!(folder.same_place(&scrolled));
        assert!(!folder.same_place(&note));
        // A query is not a place: Back and Forward leave search alone.
        assert!(folder.same_place(&searched));
    }
}
