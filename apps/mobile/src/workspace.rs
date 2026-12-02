use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
#[cfg(not(target_os = "ios"))]
mod bar;
mod controls;
mod drawer;
mod keyboard_bar;
mod navigation;
mod panels;
pub mod search;
mod session;
#[cfg(any(target_os = "ios", target_os = "android"))]
mod share;
pub mod sheet;
mod shell;
pub use controls::{Command, ScreenControls};
use datalith_core::file_types::FileKind;
use datalith_vault::source;
use navigation::{Fold, Panes, Surface};
pub use panels::{Choice, FontCatalog};
use panels::{Page, Preferences};
pub use shell::reduce_motion;

mod files;
use datalith_ui::handler::{FileHandler, FileHandlerEvent, TouchCommand, TouchContext, ViewMode};
use datalith_ui::registry::{FileRegistry, ViewerDependencies, default_registry};
use datalith_vault::{VaultCatalog, file_ops};
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::InputEvent;
use gpui_kit::component::{ActiveTheme, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{Context, Entity, Focusable, Render, Subscription, Window, div, px};

struct Document {
    path: PathBuf,
    handler: Entity<FileHandler>,
    edit: Option<crate::draft::Edit>,
    saving: bool,
    _subscriptions: Vec<Subscription>,
}

pub struct Workspace {
    pub(super) root: Option<PathBuf>,
    folders: Vec<super::browser::Folder>,
    focus: gpui_kit::FocusHandle,
    pub(super) catalog: Option<VaultCatalog>,
    pub(super) registry: FileRegistry,
    documents: BTreeMap<PathBuf, Document>,
    active: Option<PathBuf>,
    history: navigation::History<session::Route>,
    restoring: bool,
    session_save: Option<gpui_kit::Task<()>>,
    page: Option<Page>,
    /// Pages under the current one, most recent last: Back returns to them
    /// in the order they were opened.
    page_trail: Vec<Page>,
    preferences: Preferences,
    /// The native sheet on screen, and what its answer needs.
    sheet: Option<sheet::Open>,
    /// The id of the latest sheet shown.
    sheet_id: u64,
    /// A file a name sheet created, opened once the sheet has gone (in
    /// Edit when true).
    after_sheet: Option<(PathBuf, bool)>,
    /// The id of the latest toast, and of the one that can undo a delete.
    toast_id: u64,
    toast_undo: Option<files::ToastUndo>,
    /// The row a finger is on, which shows it is pressed.
    pub(super) press: Option<Press>,
    /// A row just created, moved or restored, which flashes once.
    pub(super) flash: Option<(PathBuf, std::time::Instant)>,
    /// The grants of recent vaults whose access went stale, as last checked.
    #[cfg(any(target_os = "ios", target_os = "android"))]
    stale_vaults: std::collections::HashSet<String>,
    #[cfg(any(target_os = "ios", target_os = "android"))]
    external: Option<crate::external_folder::Folder>,
    pub(super) search: search::SearchState,
    navigation_step: usize,
    /// The fold, the split, the width and the text size of the last frame.
    layout: Option<(Fold, bool, u32, u32)>,
    returning: bool,
    deleted: Option<file_ops::Deleted>,
    message: Option<String>,
    deleted_document: Option<PathBuf>,
    shell: shell::Shell,
}

impl Workspace {
    /// Opens the vault used last, else the documentation, read only, as
    /// the desktop app opens on its first launch.
    pub(super) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let first_launch = Preferences::first_launch();
        cx.observe_window_appearance(window, |state: &mut Self, window, cx| {
            state.preferences.apply_theme(window, cx);
            cx.notify();
        })
        .detach();
        cx.observe_window_activation(window, |state: &mut Self, w, cx| {
            if w.is_window_active() {
                // The system text size is changed outside the app.
                Self::system_text_size_changed(cx);
            } else {
                state.persist_session(cx);
            }
            if w.is_window_active() && state.root.as_deref().is_some_and(source::is_provider) {
                state.refresh_folder();
                if let Some(p) = state.active.clone() {
                    state.refresh_document(&p, w, cx);
                }
                if let Some(c) = &state.catalog {
                    let catalog = c.clone();
                    cx.background_spawn(async move {
                        catalog.refresh_paths(vec![catalog.root()]);
                    })
                    .detach();
                }
                cx.notify();
            }
        })
        .detach();
        let search = search::SearchState::new(window, cx);
        let mut view = Self {
            root: None,
            folders: Vec::new(),
            focus: cx.focus_handle(),
            catalog: None,
            registry: default_registry(),
            active: None,
            history: navigation::History::default(),
            restoring: false,
            session_save: None,
            documents: BTreeMap::new(),
            page: None,
            page_trail: Vec::new(),
            sheet: None,
            sheet_id: 0,
            after_sheet: None,
            toast_id: 0,
            toast_undo: None,
            press: None,
            flash: None,
            preferences: Preferences::load(),
            #[cfg(any(target_os = "ios", target_os = "android"))]
            stale_vaults: std::collections::HashSet::new(),
            #[cfg(any(target_os = "ios", target_os = "android"))]
            external: None,
            search,
            navigation_step: 0,
            layout: None,
            returning: false,
            deleted: None,
            message: None,
            deleted_document: None,
            shell: shell::Shell::default(),
        };
        view.preferences.apply_theme(window, cx);
        #[cfg(any(target_os = "ios", target_os = "android"))]
        let restored = view.restore_external(window, cx);
        #[cfg(not(any(target_os = "ios", target_os = "android")))]
        let restored: anyhow::Result<bool> = Ok(false);
        if !matches!(restored, Ok(true)) {
            view.switch_vault(super::DOCS.root(), true, window, cx);
            if let Err(err) = restored {
                view.message = Some(err.to_string());
            }
        }
        view.focus.focus(window, cx);
        if view.folders.is_empty() {
            view.page = Some(Page::Library);
        } else if first_launch {
            view.open_welcome(window, cx);
        }
        view
    }

    pub(super) fn folder_name(&self, path: &Path) -> String {
        #[cfg(any(target_os = "android", target_os = "ios"))]
        if let Some(folder) = &self.external
            && folder.path == path
        {
            return folder.label.clone();
        }
        if self.root.as_deref() == Some(path)
            && let Some(vault) = source::embedded_vault(path)
        {
            return vault.name().into();
        }
        name(path)
    }
    fn current(&self) -> Option<&Document> {
        self.active
            .as_ref()
            .and_then(|path| self.documents.get(path))
            .filter(|_| self.deleted_document.is_none())
    }

    fn in_vault(&self, path: &Path) -> bool {
        let Some(root) = &self.root else { return false };
        let Ok(relative) = path.strip_prefix(root) else {
            return false;
        };
        if !relative
            .components()
            .all(|part| matches!(part, std::path::Component::Normal(n) if n != ".datalith"))
        {
            return false;
        }
        if source::is_read_only(root) || source::is_provider(root) {
            return source::is_file(path);
        }
        path.is_file()
            && path
                .canonicalize()
                .ok()
                .zip(root.canonicalize().ok())
                .is_some_and(|(file, root)| file.starts_with(root))
    }

    fn schedule_session_save(&mut self, cx: &Context<Self>) {
        if self.restoring {
            return;
        }
        self.session_save = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(180))
                .await;
            let _ = this.update(cx, |s, cx| s.persist_session(cx));
        }));
    }
    /// Opens `path` in place of what is shown, as the sidebar, search and
    /// the commands do: a new start, with no way back.
    pub(super) fn open(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.open_with(path, false, window, cx);
    }

    /// Opens a file chosen in the sidebar (its tree or its search): it
    /// replaces what the screen shows, with the keyboard down.
    pub(crate) fn open_from_sidebar(
        &mut self,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.dismiss_virtual_keyboard();
        self.focus.focus(window, cx);
        self.open(path, window, cx);
    }

    /// Opens `path` from a link in the content: Back returns.
    pub(super) fn follow_link(
        &mut self,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The link's document leaves the screen with its focus: without
        // this, keys reach nothing and Android's Back does not return.
        self.focus.focus(window, cx);
        self.open_with(path, true, window, cx);
    }

    /// Opens or closes a folder of the tree: its rows unfold, or fold away
    /// before it closes.
    pub(crate) fn toggle_folder(&mut self, dir: &Path, cx: &mut Context<Self>) {
        let animate = !reduce_motion(cx);
        let Some(tree) = self.folders.first_mut() else {
            return;
        };
        match tree.toggle(dir, animate) {
            Ok(true) => {
                let dir = dir.to_owned();
                cx.spawn(async move |this, cx| {
                    cx.background_executor()
                        .timer(datalith_ui::motion::EXPAND)
                        .await;
                    let _ = this.update(cx, |s, cx| {
                        if let Some(tree) = s.folders.first_mut() {
                            tree.finish_closing(&dir);
                        }
                        s.persist_session(cx);
                        cx.notify();
                    });
                })
                .detach();
            }
            Ok(false) => {}
            Err(error) => self.message = Some(error.to_string()),
        }
        self.persist_session(cx);
        cx.notify();
    }

    /// Tells one sheet from the next, so each lifts its row afresh.
    pub(crate) const fn sheet_serial(&self) -> u64 {
        self.sheet_id
    }

    /// Following a link records where it left from; opening from anywhere
    /// else starts afresh and forgets the links followed so far.
    fn record_or_forget(
        &mut self,
        previous: Option<session::Route>,
        link: bool,
        cx: &Context<Self>,
    ) {
        if link {
            self.record_route(previous, cx);
        } else if !self.restoring {
            self.history.clear();
        }
    }

    fn note_open_mode(&self, path: &std::path::Path, h: &FileHandler) -> ViewMode {
        if self.preferences.edit_notes
            && !h.is_read_only()
            && h.input().is_some()
            && path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("md"))
        {
            ViewMode::Edit
        } else {
            ViewMode::View
        }
    }

    fn open_with(
        &mut self,
        path: PathBuf,
        link: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.in_vault(&path) {
            return;
        }
        // The tree shows where the document is: its folders open and its
        // row in full sight, in a docked sidebar as in the drawer.
        if let Some(tree) = self.folders.first_mut() {
            tree.expand_to(&path);
            tree.reveal(&path);
        }
        let previous = self.route(cx);
        if !self.restoring {
            self.close_sidebar(cx);
            self.close_search(window, cx);
        }
        self.message = None;
        self.advance(false);
        self.deleted_document = None;
        self.close_pages();
        if !self.restoring {
            search::remember(&mut self.search.recent, path.clone());
        }
        if self.documents.contains_key(&path) {
            self.active = Some(path.clone());
            self.record_or_forget(previous, link, cx);
            self.refresh_document(&path, window, cx);
            self.persist_session(cx);
            cx.notify();
            return;
        }
        let deps = ViewerDependencies::new(self.catalog.clone());
        let handler = cx.new(|cx| self.registry.create_handler(&path, &deps, window, cx));
        handler.update(cx, |h, cx| {
            let mode = self.note_open_mode(&path, h);
            h.set_mode(mode, cx);
        });
        let mut subscriptions = Vec::new();
        let mut edit = None;
        if !handler.read(cx).is_read_only()
            && let Some(input) = handler.read(cx).input().cloned()
        {
            subscriptions.push(cx.observe(&input, |s, _, cx| {
                s.schedule_session_save(cx);
            }));
            let path = path.clone();
            if source::is_provider(&path) {
                match crate::draft::Edit::open(&path, input.read(cx).value().to_string()) {
                    Ok(state) => {
                        if let Some(pending) = &state.pending {
                            input.update(cx, |i, cx| i.set_value(pending, window, cx));
                            self.message = Some("Recovered local edits awaiting save".into());
                        }
                        edit = Some(state);
                    }
                    Err(e) => {
                        self.message = Some(e.to_string());
                        cx.notify();
                        return;
                    }
                }
            }
            subscriptions.push(cx.subscribe(&input, move |view, input, event, cx| {
                if !matches!(event, InputEvent::Change) {
                    return;
                }
                let text = input.read(cx).value();
                let result = if source::is_provider(&path) {
                    let Some(edit) = view.documents.get_mut(&path).and_then(|d| d.edit.as_mut())
                    else {
                        return;
                    };
                    edit.stage(&text)
                } else {
                    file_ops::update(&path, &text)
                };
                if let Err(e) = result {
                    view.message = Some(format!("Unsaved edits in {}. {e}", name(&path)));
                    cx.notify();
                } else if source::is_provider(&path) {
                    view.schedule_save(&path, cx);
                }
            }));
        }
        subscriptions.push(Self::observe_links(path.clone(), &handler, window, cx));
        self.active = Some(path.clone());
        self.record_or_forget(previous, link, cx);
        self.documents.insert(
            path.clone(),
            Document {
                path,
                handler,
                edit,
                saving: false,
                _subscriptions: subscriptions,
            },
        );
        self.persist_session(cx);
        cx.notify();
    }

    fn schedule_save(&mut self, path: &Path, cx: &Context<Self>) {
        let Some(doc) = self.documents.get_mut(path) else {
            return;
        };
        if doc.saving || doc.edit.as_ref().is_none_or(|e| e.pending.is_none()) {
            return;
        }
        doc.saving = true;
        let path = path.to_owned();
        let handler = doc.handler.entity_id();
        let catalog = self.catalog.clone();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(350))
                .await;
            let request = this
                .update(cx, |s, _| {
                    s.documents
                        .get(&path)
                        .filter(|d| d.handler.entity_id() == handler)?
                        .edit
                        .as_ref()?
                        .write_request()
                })
                .ok()
                .flatten();
            let Some(request) = request else {
                return;
            };
            let changed = path.clone();
            let result = cx
                .background_spawn(async move {
                    let saved = request.commit()?;
                    if let Some(c) = catalog {
                        c.refresh_paths(vec![changed]);
                    }
                    anyhow::Ok(saved)
                })
                .await;
            let _ = this.update(cx, |s, cx| {
                let Some(doc) = s
                    .documents
                    .get_mut(&path)
                    .filter(|d| d.handler.entity_id() == handler)
                else {
                    return;
                };
                doc.saving = false;
                let Some(edit) = &mut doc.edit else {
                    return;
                };
                match result.and_then(|saved| edit.accept(saved)) {
                    Ok(()) => s.schedule_save(&path, cx),
                    Err(e) => s.message = Some(format!("Unsaved edits in {}. {e}", name(&path))),
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn observe_links(
        from: PathBuf,
        handler: &Entity<FileHandler>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Subscription {
        cx.subscribe_in(handler, window, move |view, _, event, window, cx| {
            let url = match event {
                FileHandlerEvent::VaultFileRequested(relative, _) => {
                    if let Some(path) = view.root.as_ref().map(|root| root.join(relative)) {
                        if view.in_vault(&path) {
                            view.follow_link(path, window, cx);
                        } else {
                            view.show_toast(
                                format!("Cannot open {}", relative.display()),
                                None,
                                cx,
                            );
                        }
                    }
                    return;
                }
                FileHandlerEvent::PickTaskDate {
                    index,
                    description,
                    date,
                } => {
                    let purpose = sheet::Purpose::TaskDate {
                        path: from.clone(),
                        index: *index,
                        description: description.clone(),
                    };
                    let model = sheet::Sheet {
                        calendar: Some(date.clone()),
                        ..sheet::Sheet::default()
                    };
                    view.present_sheet(sheet::Open::new(purpose, model, Vec::new()), cx);
                    return;
                }
                FileHandlerEvent::TaskDeleted(deletion) => {
                    view.show_toast(
                        "Task deleted".into(),
                        Some(files::ToastUndo::Task(deletion.clone())),
                        cx,
                    );
                    return;
                }
                FileHandlerEvent::ChooseBaseView { views, active } => {
                    view.show_base_views(&from, views, active.as_deref(), window, cx);
                    return;
                }
                FileHandlerEvent::EditRequested { offset, top } => {
                    view.edit_at(*offset, *top, window, cx);
                    return;
                }
                FileHandlerEvent::LinkClicked(url, _) => url,
            };
            let raw = url.split(['#', '?']).next().unwrap_or_default();
            let target = percent_encoding::percent_decode_str(raw).decode_utf8_lossy();
            let resolved = view
                .root
                .as_ref()
                .and_then(|root| datalith_vault::path::resolve_relative_link(&from, &target, root))
                .and_then(|path| {
                    if view.in_vault(&path) {
                        Some(path)
                    } else if path.extension().is_none()
                        && view.in_vault(&path.with_extension("md"))
                    {
                        Some(path.with_extension("md"))
                    } else {
                        None
                    }
                })
                .or_else(|| view.catalog.as_ref()?.resolve(&target));
            if let Some(path) = resolved {
                view.follow_link(path, window, cx);
            } else if !target.is_empty() {
                view.show_toast(format!("Cannot open {target}"), None, cx);
            }
        })
    }
    /// Edits the note being read with the cursor at byte `offset`, its line
    /// `top` below the top of the view: where the reader tapped.
    fn edit_at(
        &mut self,
        offset: usize,
        top: gpui_kit::Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(handler) = self.current().map(|doc| doc.handler.clone()) else {
            return;
        };
        let editing = handler.update(cx, |h, cx| {
            h.edit_at(offset, top, cx);
            h.focus_handle(cx).focus(window, cx);
            h.is_editing()
        });
        if editing {
            window.request_virtual_keyboard();
        }
        self.persist_session(cx);
        cx.notify();
    }

    fn refresh_document(&mut self, path: &Path, w: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.documents.get_mut(path) else {
            return;
        };
        if let Some(edit) = &mut doc.edit {
            match edit.refresh() {
                Ok(Some(text)) => {
                    if let Some(input) = doc.handler.read(cx).input().cloned() {
                        input.update(cx, |i, cx| i.set_value(text, w, cx));
                    }
                }
                Ok(None) => {}
                Err(e) => self.message = Some(e.to_string()),
            }
        } else if let Err(e) = doc
            .handler
            .update(cx, |h, cx| h.reload_from_disk(path, w, cx))
        {
            self.message = Some(e.to_string());
        }
    }
    fn resolve_draft(&mut self, copy: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.active.clone() else {
            return;
        };
        let Some(edit) = self.documents.get_mut(&path).and_then(|d| d.edit.as_mut()) else {
            return;
        };
        let result = if copy {
            edit.keep_both().map(Some)
        } else if let Some(text) = edit.pending.clone() {
            edit.save(&text).map(|()| None)
        } else {
            return;
        };
        match result {
            Ok(new) => {
                self.message = None;
                if let Some(new) = new {
                    self.documents.remove(&path);
                    if let Some(c) = &self.catalog {
                        c.refresh_paths(vec![new.clone()]);
                    }
                    self.open(new, w, cx);
                }
            }
            Err(e) => self.message = Some(e.to_string()),
        }
        cx.notify();
    }

    pub(super) fn select(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        window.dismiss_virtual_keyboard();
        self.focus.focus(window, cx);
        // A folder inside the vault opens in the tree, which always starts
        // at the root.
        if let Some(tree) = self
            .folders
            .first_mut()
            .filter(|t| path != t.path && path.starts_with(&t.path) && source::is_dir(&path))
        {
            tree.expand_to(&path);
            self.persist_session(cx);
        } else if source::is_dir(&path) {
            match super::browser::Folder::new(path) {
                Ok(folder) => {
                    // The root of a vault: the tree.
                    self.folders = vec![folder];
                    // A new tree: the drawer draws it out of sight first.
                    self.shell.warm = shell::WARM_FRAMES;
                    if !self.search.query(cx).is_empty() {
                        self.search
                            .input
                            .update(cx, |i, cx| i.set_value("", window, cx));
                    }

                    self.remember_folder(cx);
                    // A folder opened in the sidebar drawer leaves the
                    // document under it; elsewhere the folder takes its place.
                    if !self.shell.sidebar.open() {
                        self.active = None;
                    }
                    self.persist_session(cx);
                    self.deleted_document = None;
                }
                Err(error) => self.message = Some(error.to_string()),
            }
        } else if self.in_vault(&path) {
            self.open(path, window, cx);
        }
        cx.notify();
    }

    const fn advance(&mut self, returning: bool) {
        self.navigation_step = self.navigation_step.wrapping_add(1);
        self.returning = returning;
    }

    fn refresh_folder(&mut self) {
        if let Some(folder) = self.folders.last_mut()
            && let Err(error) = folder.reload()
        {
            self.message = Some(error.to_string());
        }
    }

    /// Steps back, in order: out of a form or a page (the menus), then
    /// closing the sidebar, search or a sheet over the content, then back
    /// through the links followed. Returns whether anything changed: with
    /// nothing left, the system Back leaves the app.
    pub(super) fn back(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        window.dismiss_virtual_keyboard();
        self.message = None;
        if self.page.take().is_some() {
            self.advance(true);
            self.page = self.page_trail.pop();
            cx.notify();
            return true;
        }
        if self.close_cover(window, cx) {
            return true;
        }
        let dismissed = self.current().is_some_and(|doc| {
            doc.handler
                .update(cx, |h, cx| h.dismiss_view_control(window, cx))
        });
        self.focus.focus(window, cx);
        if dismissed {
            return true;
        }
        if self.history_reaches(false, cx) {
            self.travel(false, window, cx);
            return true;
        }
        if self.deleted_document.take().is_some() {
            self.persist_session(cx);
            cx.notify();
            return true;
        }
        false
    }

    /// Redoes the last step Back took along the links followed.
    fn forward(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.dismiss_virtual_keyboard();
        self.message = None;
        if self.history_reaches(true, cx) {
            self.focus.focus(window, cx);
            self.travel(true, window, cx);
        }
    }

    pub(super) fn toggle_mode(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(doc) = self.current() {
            doc.handler.update(cx, |handler, cx| {
                if handler.can_toggle_mode() {
                    let mode = if handler.is_editing() {
                        ViewMode::View
                    } else {
                        ViewMode::Edit
                    };
                    handler.set_mode(mode, cx);
                    handler.focus_handle(cx).focus(window, cx);
                    if mode == ViewMode::Edit && handler.input().is_some() {
                        window.request_virtual_keyboard();
                    } else {
                        window.dismiss_virtual_keyboard();
                    }
                }
            });
            self.persist_session(cx);
            cx.notify();
        }
    }

    fn undo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(deleted) = &self.deleted else { return };
        match file_ops::restore(deleted) {
            Ok(()) => {
                let path = deleted.original.clone();
                self.deleted = None;
                if let Some(tree) = self.folders.first_mut() {
                    tree.expand_to(&path);
                }
                self.flash = Some((path.clone(), std::time::Instant::now()));
                self.changed_files(vec![path], cx);
                if let Some(document) = self.deleted_document.take() {
                    self.open(document, window, cx);
                }
            }
            Err(error) => self.message = Some(error.to_string()),
        }
        cx.notify();
    }
}

/// A finger on a row of the tree: since when, and since when it lifted.
#[derive(Clone, Debug)]
pub struct Press {
    pub path: PathBuf,
    pub down: std::time::Instant,
    pub up: Option<std::time::Instant>,
}

impl Workspace {
    /// A finger landed on the row of `path`: it shows pressed at once.
    pub(crate) fn press_row(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.press = Some(Press {
            path,
            down: std::time::Instant::now(),
            up: None,
        });
        cx.notify();
    }

    /// The finger lifted or left to pan: the pressed row fades.
    pub(crate) fn release_row(&mut self, cx: &mut Context<Self>) {
        if let Some(press) = self.press.as_mut()
            && press.up.is_none()
        {
            press.up = Some(std::time::Instant::now());
            cx.notify();
        }
    }

    /// How pressed the row of `path` looks, from 0 to 1.
    pub(crate) fn pressed(&self, path: &Path, reduce: bool) -> f32 {
        let Some(press) = self.press.as_ref().filter(|p| p.path == path) else {
            return 0.;
        };
        // A touch the recognizer dropped without a word lets go.
        if press.up.is_none() && press.down.elapsed() > std::time::Duration::from_secs(2) {
            return 0.;
        }
        press.up.map_or(1., |up| {
            1. - datalith_ui::motion::progress(
                up.elapsed(),
                datalith_ui::motion::PRESS_FADE,
                reduce,
            )
        })
    }

    /// How strongly the row of `path` flashes the selection tint: up and
    /// back down once.
    pub(crate) fn flashing(&self, path: &Path, reduce: bool) -> f32 {
        let Some((_, since)) = self.flash.as_ref().filter(|(p, _)| p == path) else {
            return 0.;
        };
        let t = datalith_ui::motion::progress(since.elapsed(), datalith_ui::motion::FLASH, reduce);
        (t * std::f32::consts::PI).sin()
    }

    /// Whether a row of the tree is still moving, so frames must keep coming.
    fn tree_moving(&self) -> bool {
        use datalith_ui::motion::{FLASH, PRESS_FADE};
        let pressing = self
            .press
            .as_ref()
            .and_then(|p| p.up)
            .is_some_and(|up| up.elapsed() < PRESS_FADE);
        let flashing = self
            .flash
            .as_ref()
            .is_some_and(|(_, since)| since.elapsed() < FLASH);
        pressing
            || flashing
            || self
                .folders
                .first()
                .is_some_and(super::browser::Folder::moving)
    }
}

pub fn name(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

/// The name people read for a document: Markdown notes drop `.md`, as wiki
/// links do; other files keep their extension so their type stays visible.
pub fn title(path: &Path) -> String {
    let name = name(path);
    let cut = name.len().saturating_sub(3);
    match (name.get(..cut), name.get(cut..)) {
        (Some(stem), Some(ext)) if !stem.is_empty() && ext.eq_ignore_ascii_case(".md") => {
            stem.to_owned()
        }
        _ => name,
    }
}

impl Workspace {
    fn feedback(&self, mut panel: gpui_kit::Div, cx: &Context<Self>) -> gpui_kit::Div {
        if let Some(error) = &self.message {
            panel = panel.child(
                h_flex()
                    .px_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .whitespace_normal()
                            .child(error.clone()),
                    )
                    .child(
                        Button::new("dismiss-error")
                            .ghost()
                            .icon(gpui_kit::component::IconName::Close)
                            .accessibility_label("Dismiss error")
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.message = None;
                                cx.notify();
                            })),
                    ),
            );
        }
        if self
            .current()
            .filter(|doc| !doc.saving)
            .and_then(|doc| doc.edit.as_ref())
            .is_some_and(|edit| edit.pending.is_some())
        {
            panel = panel.child(
                h_flex()
                    .child(
                        Button::new("retry-write")
                            .label("Retry save")
                            .on_click(cx.listener(|s, _, w, cx| s.resolve_draft(false, w, cx))),
                    )
                    .child(
                        Button::new("keep-both")
                            .label("Keep both")
                            .on_click(cx.listener(|s, _, w, cx| s.resolve_draft(true, w, cx))),
                    ),
            );
        }
        panel
    }
    fn navigation_content(
        &self,
        content: gpui_kit::Div,
        wide: bool,
        cx: &Context<Self>,
    ) -> gpui_kit::AnyElement {
        if !wide && self.navigation_step > 0 && !cx.reduce_motion() {
            use gpui_kit::{Animation, AnimationExt as _};
            let offset = if self.returning { -24.0 } else { 24.0 };
            let transition = Animation::new(std::time::Duration::from_millis(190))
                .with_easing(gpui_kit::ease_out_quint());
            content
                .relative()
                .with_animation(
                    ("navigation-step", self.navigation_step),
                    transition,
                    move |el, progress| el.left(px((1.0 - progress) * offset)).opacity(progress),
                )
                .into_any_element()
        } else {
            content.into_any_element()
        }
    }

    pub(super) fn surface(&self) -> Surface {
        if self.page.is_some() {
            Surface::Page
        } else if self.deleted_document.is_some() {
            Surface::Deleted
        } else if self.current().is_some() {
            Surface::Document
        } else {
            Surface::Folder
        }
    }

    /// Whether the bar offers Back: to leave a form or a page, or to return
    /// along the links followed, while there is a place to return to.
    fn can_back(&self, cx: &gpui_kit::App) -> bool {
        self.surface() == Surface::Page || self.history_reaches(false, cx)
    }

    pub(super) fn screen_controls(
        &self,
        keyboard: bool,
        regular: bool,
        sidebar: Option<bool>,
        cx: &gpui_kit::App,
    ) -> ScreenControls {
        let surface = self.surface();
        let document = self.current().map(|doc| {
            let h = doc.handler.read(cx);
            controls::DocumentControls {
                writable: !h.is_read_only(),
                can_toggle: h.can_toggle_mode(),
                editing: h.is_editing(),
                definition: FileKind::for_path(&doc.path) == Some(FileKind::Base),
                view: match h.touch_context(cx) {
                    TouchContext::Document => controls::View::Note,
                    TouchContext::Tasks { .. } => controls::View::Tasks,
                    TouchContext::Rows { .. } => controls::View::Rows,
                    TouchContext::Board { create, .. } => controls::View::Board { create },
                    TouchContext::Graph => controls::View::Graph,
                },
                tap_to_edit: Self::markdown_note(doc, cx),
            }
        });
        ScreenControls::new(&controls::Screen {
            surface,
            // One title per screen, in the top bar: the document's name or
            // the page's. A folder names itself in the browser's header.
            title: match surface {
                Surface::Document => self.current().map(|doc| title(&doc.path)),
                Surface::Page => self.page.map(|page| page.title().to_owned()),
                _ => None,
            },
            title_font: cx
                .global::<datalith_ui::fonts::ResolvedFonts>()
                .headings
                .to_string(),
            can_back: self.can_back(cx),
            can_forward: self.history_reaches(true, cx),
            vault_writable: self.root.as_ref().is_some_and(|r| !source::is_read_only(r)),
            document,
            keyboard,
            regular,
            sidebar,
            sidebar_open: self.shell.sidebar.shown(),
        })
    }

    /// Runs a command chosen in a native bar, a GPUI bar or an action sheet.
    /// File commands act on `target`, or on the open document without one.
    pub fn run(
        &mut self,
        command: Command,
        target: Option<PathBuf>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A command chosen while the sidebar or search covers the content
        // closes it first, unless it only asks something in a sheet: the
        // tree beneath then shows what it did.
        if !matches!(
            command,
            Command::ToggleSidebar
                | Command::NewNote
                | Command::NewTodo
                | Command::NewBase
                | Command::NewFolder
                | Command::NewFileTypes
                | Command::Rename
        ) {
            self.close_cover(w, cx);
        }
        match command {
            Command::Back => {
                self.back(w, cx);
            }
            Command::Forward => self.forward(w, cx),
            Command::ToggleMode | Command::EditDefinition => self.toggle_mode(w, cx),
            Command::NewNote | Command::NewTodo | Command::NewBase | Command::NewFolder => {
                self.begin_creation(command, target, cx);
            }
            Command::Rename
            | Command::Move
            | Command::Duplicate
            | Command::Delete
            | Command::CopyPath => {
                if let Some(path) = target.or_else(|| self.current().map(|d| d.path.clone())) {
                    self.perform_file_action(path, command, cx);
                }
            }
            Command::Share => {
                #[cfg(any(target_os = "ios", target_os = "android"))]
                self.share_document(cx);
            }
            Command::Settings => self.open_page(Page::Settings, w, cx),
            Command::NewCard => self.new_card(w, cx),
            Command::GraphFit => self.touch_command(TouchCommand::GraphFit, w, cx),
            Command::GraphFind => self.touch_command(TouchCommand::GraphFind, w, cx),
            Command::NewFileTypes => self.show_new_file_types(w, cx),
            Command::TaskFilter => self.choose(Choice::TaskFilter, w, cx),
            Command::TaskSort => self.choose(Choice::TaskSort, w, cx),
            Command::ToggleSidebar => {
                self.preferences.sidebar_hidden = !self.preferences.sidebar_hidden;
                // The dock comes back showing the document on screen.
                if !self.preferences.sidebar_hidden
                    && let Some(path) = self.active.clone()
                    && let Some(tree) = self.folders.first_mut()
                {
                    tree.expand_to(&path);
                    tree.reveal(&path);
                }
                self.save_preferences(cx);
                cx.notify();
            }
            Command::RemoveRecent =>
            {
                #[cfg(any(target_os = "ios", target_os = "android"))]
                if let Some(id) = target {
                    self.forget_folder(&id, w, cx);
                }
            }
        }
    }

    fn new_card(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.current() else { return };
        let columns = doc.handler.read(cx).new_card_columns(cx);
        if columns.len() <= 1 {
            self.touch_command(TouchCommand::NewCard(None), w, cx);
            return;
        }
        let (rows, picks) = columns
            .into_iter()
            .map(|(label, value)| {
                (
                    sheet::Row {
                        label,
                        ..sheet::Row::default()
                    },
                    sheet::Pick::DocumentCommand(TouchCommand::NewCard(Some(value))),
                )
            })
            .unzip();
        let model = sheet::Sheet {
            title: Some("Add card to column".into()),
            sections: vec![rows],
            ..sheet::Sheet::default()
        };
        self.present_sheet(
            sheet::Open::new(
                sheet::Purpose::DocumentOptions(doc.path.clone()),
                model,
                picks,
            ),
            cx,
        );
    }

    /// Sends a command of the bar to the document shown.
    pub(crate) fn touch_command(
        &self,
        command: TouchCommand,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(handler) = self.current().map(|doc| doc.handler.clone()) {
            handler.update(cx, |h, cx| h.touch_command(command, w, cx));
            cx.notify();
        }
    }

    /// What the document shown is being used for, when it has a bar of
    /// editing commands of its own.
    fn editing(&self, cx: &gpui_kit::App) -> Option<keyboard_bar::Editing> {
        self.editing_note(cx).map(|_| keyboard_bar::Editing::Note)
    }

    /// Whether the bar of commands steps aside: for the keyboard, for the
    /// editing bar that replaces it, for a search being typed, or for a
    /// sheet that has its own actions.
    fn bar_aside(&self, keyboard: bool, searching: bool, cx: &gpui_kit::App) -> bool {
        keyboard || searching || self.editing(cx).is_some() || self.document_sheet_open(cx)
    }

    #[cfg(target_os = "android")]
    fn android_chrome(cx: &mut Context<Self>) {
        crate::android_folder::set_system_bars(cx.theme().background, !cx.theme().is_dark());
        // The Activity registers after native startup, so the first read of
        // the system text size can miss it: read it once more when it answers.
        if crate::android_folder::text_size_first_available() {
            Self::system_text_size_changed(cx);
        }
    }

    fn document_sheet_open(&self, cx: &gpui_kit::App) -> bool {
        self.current().is_some_and(|doc| {
            matches!(
                doc.handler.read(cx).touch_context(cx),
                TouchContext::Rows { sheet: true }
                    | TouchContext::Tasks { sheet: true, .. }
                    | TouchContext::Board { sheet: true, .. }
            )
        })
    }

    /// The document pane. With `bar`, the editing bar closes the pane;
    /// `keyboard` tells it the software keyboard is up.
    fn detail(
        &self,
        bar: Option<keyboard_bar::Editing>,
        keyboard: bool,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let detail = v_flex().flex_1().min_w_0().min_h_0().overflow_hidden();
        if let Some(doc) = self.current() {
            // While the drawer slides, reuse the stationary document's scene.
            let body = div().flex_1().min_h_0().map(|body| {
                if self.shell.sidebar.shown() {
                    body.child(
                        doc.handler
                            .clone()
                            .cached(gpui_kit::StyleRefinement::default().size_full()),
                    )
                } else {
                    body.child(doc.handler.clone())
                }
            });
            #[cfg(any(target_os = "ios", target_os = "android"))]
            let body = {
                let h = doc.handler.read(cx);
                body.when(h.is_editing() && !h.is_read_only(), |el| {
                    el.children(h.input().map(super::text_input::registration))
                })
            };
            // Android's bars float over the content: what ends the document,
            // such as the field that adds a task, stays clear of them.
            #[cfg(not(target_os = "ios"))]
            let body = body.when(!self.bar_aside(keyboard, false, cx), |el| {
                el.pb(bar::clearance(cx))
            });
            detail
                .child(body)
                .children(bar.map(|editing| keyboard_bar::render(editing, keyboard, cx)))
        } else {
            detail.child(
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(cx.theme().muted_foreground)
                    .child(if self.deleted_document.is_some() {
                        "File deleted"
                    } else {
                        "Open a file from the sidebar"
                    }),
            )
        }
    }

    /// Whether `doc` is a Markdown note that can be edited: a tap edits
    /// it, and the editing bar serves it.
    fn markdown_note(doc: &Document, cx: &gpui_kit::App) -> bool {
        let h = doc.handler.read(cx);
        !h.is_read_only()
            && h.input().is_some()
            && FileKind::for_path(&doc.path) == Some(FileKind::Markdown)
    }

    /// The open Markdown note while it is in Edit, which the editing bar
    /// serves.
    fn editing_note(&self, cx: &gpui_kit::App) -> Option<&Document> {
        self.current()
            .filter(|doc| doc.handler.read(cx).is_editing() && Self::markdown_note(doc, cx))
    }

    /// Returns focus to the editor, which a touch on the bar may have taken,
    /// then sends it the action.
    fn editor_action(
        &self,
        action: Box<dyn gpui_kit::Action>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(handler) = self.editing_note(cx).map(|d| d.handler.clone()) else {
            return;
        };
        handler.focus_handle(cx).focus(w, cx);
        w.dispatch_action(action, cx);
    }

    /// Whether a foldable is half open, where the host can tell.
    #[cfg_attr(not(target_os = "ios"), allow(clippy::missing_const_for_fn))]
    fn half_open() -> bool {
        #[cfg(target_os = "ios")]
        {
            super::ios::half_open()
        }
        #[cfg(not(target_os = "ios"))]
        {
            false
        }
    }

    /// Where the fold crosses the window, in its coordinates: the middle of
    /// the screen, which the host knows when it draws bars around the window.
    #[cfg_attr(target_os = "ios", allow(unused_variables))]
    fn fold_center(viewport: gpui_kit::Size<gpui_kit::Pixels>) -> (f32, f32) {
        #[cfg(target_os = "ios")]
        {
            super::ios::fold_center()
        }
        #[cfg(not(target_os = "ios"))]
        {
            (
                f32::from(viewport.width) / 2.,
                f32::from(viewport.height) / 2.,
            )
        }
    }

    /// Escape closes a sheet first, then leaves the editor, then steps back.
    fn escape(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.surface() == Surface::Document
            && let Some(doc) = self.current()
            && doc
                .handler
                .update(cx, |h, cx| h.dismiss_view_control(w, cx))
        {
            cx.notify();
            return;
        }
        // A task list is always edited: it has no reading mode to go back to.
        let editing = self.surface() == Surface::Document
            && self.current().is_some_and(|d| {
                let h = d.handler.read(cx);
                h.is_editing() && h.can_toggle_mode()
            });
        if editing && !self.shell.sidebar.open() {
            self.toggle_mode(w, cx);
        } else if !self.back(w, cx) {
            // Nothing left to step back to: the system Back leaves the app.
            #[cfg(target_os = "android")]
            if let Err(error) = crate::android_folder::leave_app() {
                eprintln!("Cannot leave the app: {error:#}");
            }
        }
    }
}

struct PaneLayout {
    fold: Fold,
    panes: Panes,
    to_fold: gpui_kit::Pixels,
    keyboard: bool,
    searching: bool,
}

impl Workspace {
    fn reveal_after_layout(
        &mut self,
        fold: Fold,
        panes: Panes,
        width: gpui_kit::Pixels,
        window: &Window,
    ) {
        let layout = (
            fold,
            panes.split,
            f32::from(width).round().to_bits(),
            f32::from(window.rem_size()).round().to_bits(),
        );
        if self.layout != Some(layout) {
            self.layout = Some(layout);
            if let Some(path) = self.active.clone()
                && let Some(tree) = self.folders.first_mut()
            {
                tree.reveal(&path);
            }
        }
    }

    fn sidebar_panel(
        &self,
        folder: &crate::browser::Folder,
        controls: &ScreenControls,
        cx: &Context<Self>,
    ) -> gpui_kit::Div {
        let selected = self.current().map(|d| d.path.as_path());
        let tree = folder.render(self, selected, cx);
        #[cfg(target_os = "ios")]
        let toolbar = crate::ios::toolbar_slot(crate::ios::Bar::Sidebar);
        #[cfg(not(target_os = "ios"))]
        let toolbar = bar::sidebar(controls, cx);
        #[cfg(target_os = "ios")]
        let _ = controls; // UIKit receives both sets of commands in ios::update.
        v_flex()
            .size_full()
            .child(div().flex_1().min_h_0().child(tree))
            .child(toolbar)
    }

    /// The panes of the screen. `to_fold` is how far into the content the
    /// fold of a half-open foldable lies: the browser keeps one side of it
    /// and the document, page or form the other.
    fn content(
        &self,
        layout: &PaneLayout,
        controls: &ScreenControls,
        cx: &Context<Self>,
    ) -> gpui_kit::Div {
        let PaneLayout {
            fold,
            panes,
            to_fold,
            keyboard,
            searching,
        } = *layout;
        let body = self.page.map_or_else(
            || {
                self.detail(self.editing(cx), keyboard, cx)
                    .into_any_element()
            },
            |page| self.render_page(page, cx),
        );
        let main = v_flex().relative().flex_1().min_w_0().min_h_0();
        #[cfg(not(target_os = "ios"))]
        let main = main.children(bar::top(controls, self.document_sheet_open(cx), cx));
        let main = main.child(body);
        #[cfg(not(target_os = "ios"))]
        let main = main.children(bar::floating(controls, cx));
        #[cfg(target_os = "ios")]
        let main = main.when(controls.browsing && !controls.keyboard, |pane| {
            pane.child(crate::ios::toolbar_slot(crate::ios::Bar::Content))
        });
        let browser = self
            .folders
            .last()
            .filter(|_| panes.browser)
            .map(|folder| self.sidebar_panel(folder, controls, cx));
        match fold {
            // The keyboard of a tabletop fills the lower half. What is left,
            // the upper half, goes to the pane being typed in: the browser
            // while its search has the focus, the document otherwise.
            Fold::Tabletop if keyboard => v_flex()
                .flex_1()
                .min_h_0()
                .children(if searching { browser } else { None })
                .when(!searching, |pane| pane.child(main)),
            Fold::Tabletop => v_flex()
                .flex_1()
                .min_h_0()
                .child(
                    v_flex()
                        .flex_none()
                        .h(to_fold)
                        .max_h_full()
                        .border_b_1()
                        .border_color(cx.theme().border)
                        .child(main),
                )
                .child(div().flex_1().min_h_0().children(browser)),
            Fold::Book | Fold::Flat => {
                let browser = browser.map(|browser| {
                    v_flex()
                        .min_w_0()
                        .map(|el| match fold {
                            Fold::Book => el.flex_none().w(to_fold),
                            _ if panes.split => {
                                el.w(gpui_kit::rems(17.)).max_w(gpui_kit::relative(0.4))
                            }
                            _ => el.flex_1(),
                        })
                        .when(panes.split, |el| {
                            el.border_r_1().border_color(cx.theme().border)
                        })
                        .child(browser)
                });
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .items_stretch()
                    .children(browser)
                    .child(main)
            }
        }
    }
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let bounds = window.fully_visible_bounds();
        let mut panel = v_flex()
            .absolute()
            .top(bounds.origin.y)
            .left(bounds.origin.x)
            .w(bounds.size.width)
            .h(bounds.size.height)
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground);
        let viewport = window.viewport_size();
        let wide = if cfg!(target_os = "android") {
            bounds.size.width >= px(600.)
        } else {
            wide_layout(
                f32::from(bounds.size.width),
                f32::from(viewport.width.min(viewport.height)),
                f32::from(window.rem_size()),
            )
        };
        let keyboard = datalith_ui::touch::keyboard_visible(window);
        let surface = self.surface();
        let fold = Fold::of(
            Self::half_open(),
            viewport.width.into(),
            viewport.height.into(),
        );
        let shown = Panes::new(fold, wide, surface, self.preferences.sidebar_hidden);
        // The tree laid out anew, by a fold, a turn or another text size,
        // shows the document on screen again: its row in full sight.
        self.reveal_after_layout(fold, shown, bounds.size.width, window);
        self.shell.facts = self.gesture_facts(fold, shown, bounds.size.width, keyboard, window, cx);
        self.settle_search(shown, window, cx);
        let tree_shown = shown.browser || self.shell.sidebar.shown();
        if self.shell.animating()
            || self.tree_moving()
            || (tree_shown
                && self
                    .folders
                    .first()
                    .is_some_and(super::browser::Folder::revealing))
        {
            window.request_animation_frame();
        }
        let searching =
            self.search.input.focus_handle(cx).is_focused(window) || self.shell.search_open;
        let controls = self.screen_controls(
            self.bar_aside(keyboard, searching, cx),
            shown.split,
            shown.hideable.then_some(!self.preferences.sidebar_hidden),
            cx,
        );
        #[cfg(target_os = "ios")]
        super::ios::update(&controls, cx.theme().background);
        #[cfg(target_os = "android")]
        Self::android_chrome(cx);
        let (fold_x, fold_y) = Self::fold_center(viewport);
        let to_fold = match fold {
            Fold::Flat => 0.,
            Fold::Book => fold_x - f32::from(bounds.origin.x),
            Fold::Tabletop => fold_y - f32::from(bounds.origin.y),
        };
        let to_fold = px(to_fold).clamp(px(0.), bounds.size.height.max(bounds.size.width));
        let content = if self.shell.search_open {
            v_flex().flex_1().min_h_0().child(self.search_screen(cx))
        } else {
            let content = self.content(
                &PaneLayout {
                    fold,
                    panes: shown,
                    to_fold,
                    keyboard,
                    searching,
                },
                &controls,
                cx,
            );
            self.pulled(content, cx)
        };
        let content = self.navigation_content(content, shown.split, cx);
        panel = self.with_page_swipe(panel.overflow_hidden(), content, cx);
        panel = panel.track_focus(&self.focus);
        panel = self.feedback(panel, cx);
        panel = panel.children(self.sidebar_layer(shown.browser, &controls, window, cx));
        #[cfg(target_os = "ios")]
        {
            panel = panel.child(crate::ios::place_toolbars(controls.arrows));
        }
        self.with_arbiter(panel, cx).on_key_down(cx.listener(
            |v, event: &gpui_kit::KeyDownEvent, w, cx| {
                if event.keystroke.key == "escape" {
                    v.escape(w, cx);
                }
            },
        ))
    }
}

/// The least shorter side of a tablet's window, in points, its bars left
/// out: about 590 on a Duo open sideways, 669 upright, 744 on an iPad mini;
/// a phone's is at most about 440, a Duo closed's 466.
const TABLET: f32 = 500.;
/// The width two columns need, in rems of the text size.
const TWO_COLUMNS: f32 = 44.;

/// Whether the window docks the sidebar beside the content. `width` is the
/// window's, `shorter` the shorter side of the window, `rem` the text size.
///
/// A tablet's window (an iPad, a Duo open flat) always docks it, at every
/// text size: the dock narrows as the text grows, it never goes. A phone
/// turned sideways docks it while its text leaves room for two columns.
fn wide_layout(width: f32, shorter: f32, rem: f32) -> bool {
    width >= TABLET.min(shorter) && (shorter >= TABLET || width >= TWO_COLUMNS * rem)
}

#[cfg(test)]
mod layout_tests {
    use super::wide_layout;

    #[test]
    fn a_tablet_docks_the_sidebar_at_every_text_size() {
        for rem in [16., 24., 53.] {
            // An iPad and a Duo open flat, upright and sideways.
            for (width, shorter) in [(834., 834.), (1194., 780.), (669., 669.), (881., 587.)] {
                assert!(
                    wide_layout(width, shorter, rem),
                    "{width}×{shorter} at {rem}"
                );
            }
        }
        // A phone or a Duo closed upright never docks; sideways, while its
        // text fits.
        assert!(!wide_layout(466., 466., 16.));
        assert!(!wide_layout(402., 402., 16.));
        assert!(wide_layout(874., 402., 16.));
        assert!(!wide_layout(874., 402., 30.));
        // An iPad app in a narrow slice of the screen is a phone.
        assert!(!wide_layout(320., 834., 16.));
    }
}

#[cfg(test)]
mod title_tests {
    use super::title;
    use std::path::Path;

    #[test]
    fn notes_drop_md_and_other_files_keep_their_extension() {
        assert_eq!(title(Path::new("a/Deep Work.md")), "Deep Work");
        assert_eq!(title(Path::new("README.MD")), "README");
        assert_eq!(title(Path::new("Library.base")), "Library.base");
        assert_eq!(title(Path::new(".md")), ".md");
    }
}
