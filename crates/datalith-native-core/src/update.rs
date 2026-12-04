//! The core as one pure function: `update(state, event, out)` (architecture §2.2).
//!
//! No IO, no clock, no threads: the runtime ([`crate::runtime`]) or the [`crate::testing::TestShell`]
//! executes the jobs and timers it asks for, and feeds their results back as events.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use crate::catalog::{Capabilities, Capability};
use crate::document;
use crate::editor::{self, EditorChange, Suggestion};
use crate::files::{self, OpenVault, Sheet};
use crate::prefs::Prefs;
use crate::toasts::{self, ToastEntry};
use crate::vault::{
    FileDone, FileError, FileOp, LinkOutcome, NoteContent, Opened, TreeEntry, VaultRef,
};
use crate::view::{
    Action, AppConfig, Effect, LayoutClass, LifecycleView, LinkVault, PrefsStatus, ShellView,
    ToastKind, Update, ViewPosition,
};

/// How long preference changes wait before they are written, so a burst is one write.
pub const PREFS_DEBOUNCE: Duration = Duration::from_millis(500);

/// Everything the core owns. Only the core thread touches it.
#[derive(Clone, Debug)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent flags of the state, not a mode"
)]
pub struct State {
    pub config: AppConfig,
    /// `None` until `prefs.json` was read at start.
    pub prefs: Option<Prefs>,
    /// Preferences changed since the last write was queued.
    pub prefs_dirty: bool,
    /// `prefs.json` exists but could not be read: it is never written this session.
    pub prefs_unreadable: Option<String>,
    /// The last error writing `prefs.json`, until a write succeeds.
    pub prefs_error: Option<String>,
    /// Where reading `prefs.json` at start stands.
    pub prefs_load: PrefsLoad,
    /// `SavePrefs` jobs queued whose results have not come back.
    pub prefs_saving: u32,
    /// `AppPaused` handled so far; `lifecycle.pauses_settled` catches up once the writes are done.
    pub pauses: u64,
    /// The app object is going away: everything that becomes dirty is written at once.
    pub stopping: bool,
    /// What the platform gives (§12.6): the only form in which the core knows the platform.
    pub capabilities: Capabilities,
    /// The parity walk state last shown, by its key.
    #[cfg(feature = "parity-walk")]
    pub walk_step: Option<&'static str>,
    /// A walk state waiting for its vault to open.
    #[cfg(feature = "parity-walk")]
    pub walk_pending: Option<&'static crate::catalog::WalkSpec>,
    /// The walk copy's row leads the switcher's recent vaults: its steps act on a recent row,
    /// which a fresh install has none of (§12.7). Never in the preferences.
    #[cfg(feature = "parity-walk")]
    pub walk_row: bool,
    pub layout: LayoutClass,
    /// True until the preferences are read.
    pub loading: bool,
    /// The open vault, from the moment its open job is queued.
    pub vault: Option<OpenVault>,
    /// The last vault session number handed out.
    pub sessions: u64,
    /// Recent vaults whose grant failed: muted in the switcher.
    pub stale: BTreeSet<String>,
    pub sheet: Option<Sheet>,
    pub drawer_open: bool,
    pub search_open: bool,
    /// Oldest first.
    pub toasts: Vec<ToastEntry>,
    pub next_toast: u64,
    /// The last undo token handed out.
    pub next_token: u64,
    /// The last write id handed out (`Job::File`).
    pub next_op: u64,
    /// The last visit number handed out (`DocumentView::visit`).
    pub next_visit: u64,
    /// The last editing session handed out (`EditorStart::generation`).
    pub next_generation: u64,
    /// The keyboard is up while a note is in editing: the content bar is hidden.
    pub keyboard_up: bool,
    /// Wide layouts: the docked sidebar is hidden.
    pub sidebar_hidden: bool,
    /// The search panel (S4C): its query and results.
    pub search: crate::search::Search,
    /// The note in editing (S3C): its text, its saves, its suggestions.
    pub editor: Option<editor::Editor>,
    /// A wiki link a walk step types into the editor it opens.
    #[cfg(feature = "parity-walk")]
    pub walk_typed: Option<&'static str>,
    /// What would leave the shown document (another file, reading, another vault) or share it,
    /// held while the note in editing is saved: it goes on once the text is saved and is dropped
    /// otherwise.
    pub held: Option<Held>,
    /// A link that came before the preferences were read: handled once they are.
    pub pending_link: Option<(LinkVault, String)>,
    /// The OS appearance, as the shell last reported it.
    pub system_dark: bool,
    /// The pages of Settings open, the root first.
    pub settings: Vec<crate::catalog::SettingsPageId>,
    /// The variant the Fonts page edits, when one was chosen there.
    pub fonts_variant: Option<datalith_core::theme::slots::ThemeKind>,
    /// The imported theme families of `prefs.json`, resolved.
    pub themes: Vec<crate::settings::Family>,
    pub lifecycle: LifecycleView,
}

impl State {
    #[must_use]
    pub fn new(config: AppConfig) -> Self {
        let system_dark = config.system_dark;
        Self {
            capabilities: Capabilities::of(&config),
            #[cfg(feature = "parity-walk")]
            walk_step: None,
            #[cfg(feature = "parity-walk")]
            walk_pending: None,
            #[cfg(feature = "parity-walk")]
            walk_row: false,
            layout: config.layout,
            loading: true,
            vault: None,
            sessions: 0,
            stale: BTreeSet::new(),
            sheet: None,
            drawer_open: false,
            search_open: false,
            toasts: Vec::new(),
            next_toast: 0,
            next_token: 0,
            next_op: 0,
            next_visit: 0,
            next_generation: 0,
            keyboard_up: false,
            sidebar_hidden: false,
            search: crate::search::Search::default(),
            editor: None,
            #[cfg(feature = "parity-walk")]
            walk_typed: None,
            held: None,
            pending_link: None,
            config,
            prefs: None,
            prefs_dirty: false,
            prefs_unreadable: None,
            prefs_error: None,
            prefs_load: PrefsLoad::NotStarted,
            prefs_saving: 0,
            pauses: 0,
            stopping: false,
            system_dark,
            settings: Vec::new(),
            fonts_variant: None,
            themes: Vec::new(),
            lifecycle: LifecycleView::default(),
        }
    }

    /// Every slice, as `App::snapshot` returns it.
    #[must_use]
    pub fn snapshot(&self) -> Update {
        Update {
            shell: Some(self.shell_view()),
            sidebar: Some(files::sidebar_view(self)),
            document: Some(document::document_view(self)),
            bars: Some(document::bars_view(self)),
            keyboard: Some(editor::keyboard_view(self)),
            search: Some(crate::search::view(self)),
            settings: Some(crate::settings::view(self)),
            theme: Some(crate::settings::theme_view(self)),
            lifecycle: Some(self.lifecycle.clone()),
        }
    }

    /// Navigation chrome, from the state.
    #[must_use]
    pub fn shell_view(&self) -> ShellView {
        ShellView {
            layout: self.layout,
            loading: self.loading,
            route: files::route(self),
            drawer_open: self.drawer_open,
            search_open: self.search_open,
            sheet: files::sheet_view(self),
            toasts: self
                .toasts
                .iter()
                .map(|toast| toast.view(&self.config.locale))
                .collect(),
            drawer_swipe: self.drawer_swipe(),
            search_pull: self.search_pull(),
            vault_session: files::ready(self).map(|vault| vault.session),
            sidebar_hidden: self.layout == LayoutClass::Wide && self.sidebar_hidden,
            settings: self.settings.clone(),
            shortcuts: crate::shortcuts::active(self),
            vault_loading: self
                .vault
                .as_ref()
                .filter(|vault| vault.index == crate::search::Index::Building)
                .and_then(|vault| vault.loading)
                .map(|progress| progress.view(&self.config.locale)),
        }
    }

    /// A one-finger swipe right may open the drawer: on content, compact, with nothing over it,
    /// never while editing.
    #[must_use]
    pub fn drawer_swipe(&self) -> bool {
        self.vault.is_some()
            && self.layout == LayoutClass::Compact
            && self.sheet.is_none()
            && !self.search_open
            && !self.drawer_open
            && !document::editing(self)
    }

    /// A pull down may reveal search: on content, never from the drawer or under a sheet, and
    /// never while editing.
    #[must_use]
    pub fn search_pull(&self) -> bool {
        self.vault.is_some()
            && self.sheet.is_none()
            && !self.drawer_open
            && !self.search_open
            && !document::editing(self)
    }

    /// Whether `AppStarted` was handled.
    #[must_use]
    pub fn started(&self) -> bool {
        self.prefs_load != PrefsLoad::NotStarted
    }

    /// Whether a pause is waiting for writes to finish.
    #[must_use]
    pub const fn pause_pending(&self) -> bool {
        self.lifecycle.pauses_settled < self.pauses
    }
}

/// Reading `prefs.json`, once per process, after `AppStarted`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrefsLoad {
    NotStarted,
    /// `LoadPrefs` is queued or running.
    Loading,
    Done,
}

/// What enters the core thread's mailbox.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    Action(Action),
    Job(JobResult),
    Timer(TimerId),
    /// The open vault's catalog saw its tree change on disk.
    VaultChanged {
        session: u64,
    },
    /// The open vault's catalog saw these files (vault-relative) change or go: the note shown
    /// in reading is read again.
    FilesChanged {
        session: u64,
        paths: Vec<String>,
    },
    /// The editor session `generation` reported a change of the widget (`EditorSession`).
    Editor {
        generation: u64,
        change: EditorChange,
    },
    /// Where the shell left visit `visit` (`App::set_viewport`).
    Viewport {
        visit: u64,
        position: ViewPosition,
    },
    /// The app object is going away: write what is pending, and what the jobs still running make
    /// pending.
    Stopping,
}

/// Which worker runs a job (§6).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Lane {
    /// Ordered work for the vault and the preferences: FIFO.
    Serial,
    /// Latest-wins reads: a queued job of the same kind is replaced by a newer one.
    Query(QueryKind),
}

/// The kinds of latest-wins reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum QueryKind {
    /// The wiki link suggestions of the note in editing.
    Wikilink,
    /// The search panel's query.
    Search,
    /// Waits for the open vault's index: search is offered once it is built.
    Index,
    /// The Base shown: its definition and its view.
    Base,
}

/// Work for an IO lane.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Job {
    LoadPrefs,
    SavePrefs(Prefs),
    /// Replaces the open session with `target`.
    OpenVault {
        session: u64,
        target: VaultRef,
    },
    /// Drops the session, if it is still open.
    CloseVault {
        session: u64,
    },
    ReadTree {
        session: u64,
    },
    /// Reconciles the session's index with its provider, then reads its tree: the provider
    /// reported an outside change.
    RefreshTree {
        session: u64,
    },
    /// `id` names this write: its result reaches the name sheet that submitted it, and no other.
    File {
        session: u64,
        id: u64,
        op: FileOp,
    },
    /// Drops a delete's undo token: its toast ended.
    ForgetUndo {
        token: u64,
    },
    /// Reads and renders the note `path` for visit `visit`.
    ReadNote {
        session: u64,
        visit: u64,
        path: String,
    },
    /// Toggles the task of `path` whose mark sits at byte `mark`, if the file still holds
    /// `expected`.
    ToggleTask {
        session: u64,
        visit: u64,
        path: String,
        mark: usize,
        checked: bool,
        expected: String,
    },
    /// Reads the todo list `path` for visit `visit`, as its `edits`-th edit left it.
    ReadTodo {
        session: u64,
        visit: u64,
        path: String,
        edits: u64,
    },
    /// Writes `text` over the todo list `path`, if the file still holds `base`.
    WriteTodo {
        session: u64,
        visit: u64,
        path: String,
        base: Arc<str>,
        text: Arc<str>,
    },
    /// Resolves `url`, followed in `from`.
    FollowLink {
        session: u64,
        visit: u64,
        from: String,
        url: String,
    },
    /// Saves `text` over the note `path`, read as `base`, through its draft (`EditorSession`'s
    /// generation `generation`).
    SaveNote {
        session: u64,
        generation: u64,
        path: String,
        base: Arc<str>,
        text: Arc<str>,
    },
    /// Stages `text` as the draft of the note `path`, without writing it: typing that never pauses.
    /// `base`: the version the editor last read or wrote, which a new draft is typed over.
    StageDraft {
        session: u64,
        generation: u64,
        path: String,
        base: Arc<str>,
        text: Arc<str>,
    },
    /// The note in editing `path` left the tree with `text` unsaved: stage it, then look for the
    /// note among `candidates` (renamed outside), by its file identity, else by `base` or `text`.
    FindNote {
        session: u64,
        generation: u64,
        path: String,
        candidates: Vec<String>,
        base: Arc<str>,
        text: Arc<str>,
    },
    /// Reads the note in editing again: the catalog saw it change.
    CheckNote {
        session: u64,
        generation: u64,
        path: String,
    },
    /// Where the first build of the session's index stands; never waits for it.
    CheckIndex {
        session: u64,
    },
    /// Searches `query` (trimmed, long enough), for the search panel's query `seq`.
    Search {
        session: u64,
        seq: u64,
        query: String,
    },
    /// The notes to suggest for the wiki link `query` typed in `path`.
    Suggest {
        session: u64,
        generation: u64,
        seq: u64,
        query: String,
        path: String,
    },
    /// Reads the Base `path` and its view `view` (else its first), as the visit's `seq`-th query.
    QueryBase {
        session: u64,
        visit: u64,
        path: String,
        view: Option<String>,
        seq: u64,
        /// The words of a graph view.
        locale: String,
    },
    /// A write of the Base shown: a cell, a card's column, a new card.
    WriteBase {
        session: u64,
        visit: u64,
        write: crate::base::BaseWrite,
        purpose: crate::base::WriteFor,
    },
}

impl Job {
    #[must_use]
    pub const fn lane(&self) -> Lane {
        match self {
            Self::LoadPrefs
            | Self::SavePrefs(_)
            | Self::OpenVault { .. }
            | Self::CloseVault { .. }
            | Self::ReadTree { .. }
            | Self::RefreshTree { .. }
            | Self::File { .. }
            | Self::ForgetUndo { .. }
            | Self::ReadNote { .. }
            | Self::ToggleTask { .. }
            | Self::ReadTodo { .. }
            | Self::WriteTodo { .. }
            | Self::FollowLink { .. }
            | Self::SaveNote { .. }
            | Self::StageDraft { .. }
            | Self::FindNote { .. }
            | Self::CheckNote { .. }
            | Self::WriteBase { .. } => Lane::Serial,
            Self::QueryBase { .. } => Lane::Query(QueryKind::Base),
            Self::Suggest { .. } => Lane::Query(QueryKind::Wikilink),
            Self::Search { .. } => Lane::Query(QueryKind::Search),
            Self::CheckIndex { .. } => Lane::Query(QueryKind::Index),
        }
    }
}

/// What a job reports back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum JobResult {
    /// `Ok(None)`: there is no `prefs.json` yet.
    PrefsLoaded(Result<Option<Prefs>, String>),
    PrefsSaved(Result<(), String>),
    VaultOpened {
        session: u64,
        result: Result<Opened, String>,
    },
    VaultClosed,
    TreeRead {
        session: u64,
        result: Result<Vec<TreeEntry>, String>,
    },
    TreeRefreshed {
        session: u64,
        result: Result<Vec<TreeEntry>, String>,
    },
    /// `tree`: read after a write that was done (`None` otherwise), reported apart from it.
    FileDone {
        session: u64,
        id: u64,
        op: FileOp,
        result: Result<FileDone, FileError>,
        tree: Option<Result<Vec<TreeEntry>, String>>,
    },
    UndoForgotten,
    NoteRead {
        session: u64,
        visit: u64,
        result: Result<NoteContent, String>,
    },
    TaskToggled {
        session: u64,
        visit: u64,
        result: Result<NoteContent, String>,
    },
    /// The list's text, and whether the file can be written.
    TodoRead {
        session: u64,
        visit: u64,
        edits: u64,
        result: Result<(String, bool), String>,
    },
    TodoWritten {
        session: u64,
        visit: u64,
        result: Result<(), String>,
    },
    LinkFollowed {
        session: u64,
        visit: u64,
        url: String,
        outcome: Option<LinkOutcome>,
    },
    /// `Ok(true)`: saved over a file another app had changed.
    NoteSaved {
        session: u64,
        generation: u64,
        text: Arc<str>,
        result: Result<bool, String>,
    },
    NoteChecked {
        session: u64,
        generation: u64,
        result: Result<String, String>,
    },
    DraftStaged {
        session: u64,
        generation: u64,
        result: Result<(), String>,
    },
    /// Where the note `path` in editing went: `None` when it is not in the tree any more.
    NoteFound {
        session: u64,
        generation: u64,
        path: String,
        found: Option<String>,
    },
    Suggested {
        session: u64,
        generation: u64,
        seq: u64,
        query: String,
        suggestions: Vec<Suggestion>,
    },
    /// The index of `session` is built (`Some(true)`), could not be (`Some(false)`), or is still
    /// being built (`None`: checked again after [`crate::search::INDEX_POLL`]).
    Indexed {
        session: u64,
        state: Option<bool>,
        /// The step it is at while `state` is `None`: downloading while it opens, then indexing.
        progress: Option<crate::loading::LoadProgress>,
    },
    Searched {
        session: u64,
        seq: u64,
        query: String,
        hits: Vec<crate::search::Found>,
    },
    BaseQueried {
        session: u64,
        visit: u64,
        seq: u64,
        queried: crate::base::BaseQueried,
    },
    /// `Ok(Some(path))`: the note a new card created.
    BaseWritten {
        session: u64,
        visit: u64,
        purpose: crate::base::WriteFor,
        result: Result<Option<String>, String>,
    },
}

/// The core's timers: one of each at most, re-arming replaces the deadline.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum TimerId {
    PrefsFlush,
    /// A toast's end.
    Toast(u64),
    /// The note in editing saves ([`editor::AUTOSAVE`] after the last change).
    Autosave,
    /// The wiki link suggestions are asked (their debounce).
    Suggest,
    /// The text typed since the last save or draft is staged as a draft ([`editor::DRAFT_EVERY`]
    /// after the first change), however fast the typing goes on.
    Draft,
    /// The note in editing saves ([`editor::SAVE_EVERY`] after the first unsaved change), however
    /// fast the typing goes on.
    SaveMax,
    /// The search query is searched (its debounce, [`crate::search::DEBOUNCE`]).
    Search,
    /// The open vault's index is checked again ([`crate::search::INDEX_POLL`]).
    Index,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimerOp {
    Arm {
        id: TimerId,
        after: Duration,
    },
    Cancel {
        id: TimerId,
    },
    /// Stops the clock of an armed timer, keeping the time it has left.
    Pause {
        id: TimerId,
    },
    /// Restarts a paused timer with the time it had left.
    Resume {
        id: TimerId,
    },
}

/// What one event asks of the runtime.
#[derive(Debug, Default)]
pub struct Outbox {
    pub effects: Vec<Effect>,
    pub jobs: Vec<Job>,
    pub timers: Vec<TimerOp>,
}

pub fn update(state: &mut State, event: Event, out: &mut Outbox) {
    match event {
        Event::Action(action) => action_event(state, &action, out),
        Event::Job(result) => job_result(state, result, out),
        Event::Timer(TimerId::PrefsFlush) => flush_prefs(state, out),
        Event::Timer(TimerId::Toast(id)) => toasts::end(state, id, out),
        Event::Timer(TimerId::Autosave) => editor::autosave_due(state, out),
        Event::Timer(TimerId::Suggest) => editor::suggest_due(state, out),
        Event::Timer(TimerId::Draft) => editor::draft_due(state, out),
        Event::Timer(TimerId::SaveMax) => editor::save_max_due(state, out),
        Event::Timer(TimerId::Search) => crate::search::due(state, out),
        Event::Timer(TimerId::Index) => crate::search::check_index(state, out),
        Event::VaultChanged { session } => {
            files::vault_changed(state, session, out);
            crate::base::vault_changed(state, session, out);
            if state
                .vault
                .as_ref()
                .is_some_and(|vault| vault.session == session)
            {
                crate::search::refresh(state, out);
            }
        }
        Event::FilesChanged { session, paths } => {
            document::files_changed(state, session, &paths, out);
            if state
                .vault
                .as_ref()
                .is_some_and(|vault| vault.session == session)
            {
                crate::search::refresh(state, out);
            }
        }
        Event::Viewport { visit, position } => document::set_viewport(state, visit, position),
        Event::Stopping => {
            state.stopping = true;
            editor::flush(state, out);
            flush_now(state, out);
        }
        Event::Editor { generation, change } => {
            if change == EditorChange::Done {
                if state.editor.as_ref().map(|editor| editor.generation) == Some(generation) {
                    action_event(state, &Action::EditorKeyboardDone, out);
                }
            } else {
                editor::changed(state, generation, change, out);
            }
        }
    }
    editor::reconcile(state, out);
    settle_pause(state);
    state.lifecycle.prefs = prefs_status(state);
}

/// A change of the shown document that waits for the note in editing to be saved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Held {
    /// An action of the user.
    Action(Action),
    /// A file a write reported done (a note just created, a delete undone), to show.
    Show { path: String, how: document::How },
}

/// Leaving a note never drops text not saved yet (architecture §2.7, §9.1): while the note in
/// editing holds unsaved text, an action that would leave it (another file, reading, another vault)
/// or share it is held, and the note is saved at once. It goes on once the text is saved; a failed
/// save keeps the note in editing (and the vault), the text with it, and says so.
pub(crate) fn action_event(state: &mut State, action: &Action, out: &mut Outbox) {
    // A walk state replaces whatever is shown, unsaved text included: it is a debug tool.
    #[cfg(feature = "parity-walk")]
    if matches!(action, Action::ParityShow { .. }) {
        apply_action(state, action, out);
        return;
    }
    let held = Held::Action(action.clone());
    write_task_draft(state, &held, out);
    let shares = matches!(
        action,
        Action::Command {
            id: crate::catalog::CommandId::Share
        }
    );
    if editor::unsaved(state) && (shares || leaves_document(state, &held)) {
        hold(state, held, out);
        return;
    }
    apply_action(state, action, out);
}

/// Shows `path`, a file a write reported done, once the note in editing is saved: the same
/// rule as an action that leaves the document.
pub fn show_or_hold(state: &mut State, path: &str, how: document::How, out: &mut Outbox) {
    let held = Held::Show {
        path: path.to_owned(),
        how,
    };
    write_task_draft(state, &held, out);
    if editor::unsaved(state) && leaves_document(state, &held) {
        hold(state, held, out);
        return;
    }
    apply_held(state, held, out);
}

/// The task description typed in the task sheet is written before anything that would take the
/// sheet away (another file, a link, another vault), tried on a copy of the state.
fn write_task_draft(state: &mut State, held: &Held, out: &mut Outbox) {
    if !matches!(state.sheet, Some(Sheet::TodoTask { draft: Some(_), .. })) {
        return;
    }
    let mut trial = state.clone();
    apply_held(&mut trial, held.clone(), &mut Outbox::default());
    let stays = matches!(trial.sheet, Some(Sheet::TodoTask { .. }))
        && document_key(&trial) == document_key(state);
    if !stays {
        crate::todo::sheet_closing(state, out);
    }
}

/// Keeps `held` until the note in editing is saved, which starts now.
fn hold(state: &mut State, held: Held, out: &mut Outbox) {
    if state.held.replace(held).is_none() {
        editor::flush(state, out);
    }
}

fn apply_held(state: &mut State, held: Held, out: &mut Outbox) {
    match held {
        Held::Action(action) => apply_action(state, &action, out),
        Held::Show { path, how } => document::show(state, &path, how, out),
    }
}

/// What the editor's unsaved text belongs to: the vault, the visit, and editing.
fn document_key(state: &State) -> (Option<u64>, Option<u64>, bool) {
    (
        state.vault.as_ref().map(|vault| vault.session),
        document::visit(state).map(|visit| visit.id),
        document::editing(state),
    )
}

/// Whether `held` would leave the shown document (another vault, another visit, reading): it is
/// tried on a copy of the state.
fn leaves_document(state: &State, held: &Held) -> bool {
    let mut trial = state.clone();
    apply_held(&mut trial, held.clone(), &mut Outbox::default());
    document_key(&trial) != document_key(state)
}

/// The save a held change waited for reported back: `saved`, or not.
fn document_flushed(state: &mut State, saved: bool, out: &mut Outbox) {
    let Some(held) = state.held.take() else {
        return;
    };
    if saved {
        match held {
            Held::Action(action) => action_event(state, &action, out),
            Held::Show { path, how } => show_or_hold(state, &path, how, out),
        }
        return;
    }
    // The sheet that asked (the switcher) goes, so the text and the save error show.
    let mut trial = state.clone();
    apply_held(&mut trial, held, &mut Outbox::default());
    let session = |state: &State| state.vault.as_ref().map(|vault| vault.session);
    let left_vault = session(&trial) != session(state);
    state.sheet = None;
    let name = state
        .vault
        .as_ref()
        .map_or_default(|vault| vault.name.clone());
    let text = if left_vault {
        crate::strings::format(
            crate::strings::TextId::ToastVaultKept,
            &state.config.locale,
            &[("name", &name)],
        )
    } else {
        crate::strings::text(
            crate::strings::TextId::ToastDocumentKept,
            &state.config.locale,
        )
        .to_owned()
    };
    toasts::push(
        state,
        ToastKind::Warning,
        crate::IconId::TriangleAlert,
        text,
        None,
        out,
    );
}

#[expect(clippy::too_many_lines, reason = "one arm per action")]
fn apply_action(state: &mut State, action: &Action, out: &mut Outbox) {
    match *action {
        Action::AppStarted => {
            if !state.started() {
                state.prefs_load = PrefsLoad::Loading;
                out.jobs.push(Job::LoadPrefs);
            }
        }
        Action::AppPaused => {
            state.pauses = state.pauses.saturating_add(1);
            // Where the shown file was left is kept for the next launch; the note in editing saves.
            files::remember(state, out);
            editor::flush(state, out);
            // While loading, the load's result flushes at once (`job_result`).
            flush_now(state, out);
        }
        Action::AppResumed => {}
        Action::LayoutChanged { class } => {
            state.layout = class;
            // Wide layouts dock the sidebar: there is no drawer to keep open.
            if class == LayoutClass::Wide {
                state.drawer_open = false;
            }
        }
        Action::SystemAppearanceChanged { dark } => state.system_dark = dark,
        Action::SystemBack => {
            if state.capabilities.has(Capability::SystemBack)
                && !dismiss(state, out)
                && !document::go(state, false, out)
            {
                out.effects.push(Effect::LeaveApp);
            }
        }
        Action::Dismiss => {
            dismiss(state, out);
        }
        Action::ProviderChanged => files::provider_changed(state, out),
        Action::Command { id } => {
            if !crate::settings::command(state, id, out)
                && !crate::search::command(state, id, out)
                && !crate::todo::command(state, id, out)
                && !crate::base::command(state, id, out)
                && !document::command(state, id, out)
            {
                files::command(state, id, out);
            }
        }
        Action::CommandLongPressed { id } => files::command_long_pressed(state, id),
        Action::DrawerSettled { open } => {
            if !open {
                state.drawer_open = false;
            } else if state.drawer_swipe() {
                state.drawer_open = true;
            }
        }
        Action::SearchSettled { open } => {
            if !open {
                crate::search::close(state, out);
            } else if state.search_pull() {
                state.search_open = true;
                crate::search::reset(state, out);
            }
        }
        Action::SearchQueryChanged { ref query } => crate::search::query_changed(state, query, out),
        Action::SearchHitOpened { ref path } | Action::RecentOpened { ref path } => {
            crate::search::open(state, path, out);
        }
        Action::SheetDismissed => {
            // A write the name sheet started still reports back; the sheet just goes. The task
            // sheet's description is written first.
            crate::todo::sheet_closing(state, out);
            state.sheet = None;
        }
        Action::SheetSubmit { ref text } => {
            if !crate::base::sheet_submitted(state, text, out) {
                files::sheet_submitted(state, text, out);
            }
        }
        Action::ToastAction { id } => toasts::act(state, id, out),
        Action::ToastDismissed { id } => toasts::end(state, id, out),
        Action::ToastHeld { id, held } => toasts::hold(state, id, held, out),
        Action::VaultPicked {
            ref grant,
            ref name,
        } => files::vault_picked(state, grant.clone(), name.clone(), out),
        Action::VaultSelected { ref grant } => files::vault_selected(state, grant.clone(), out),
        Action::VaultRowCommand { ref grant, id } => {
            files::vault_row_command(state, grant, id, out);
        }
        Action::FolderToggled { ref path } => files::folder_toggled(state, path, out),
        Action::FileOpened { ref path } => files::file_opened(state, path, out),
        Action::BaseRowOpened { ref path } => document::base_row_opened(state, path, out),
        Action::ReaderTapped { .. }
        | Action::ReaderLongPressed { .. }
        | Action::ReaderCheckboxTapped { .. }
        | Action::PropertyTapped { .. }
        | Action::EditorKeyboardDone
        | Action::SettingSet { .. } => content_action(state, action, out),
        Action::SettingsPagePushed { page } => crate::settings::page_pushed(state, page),
        Action::SettingsPopped => {
            crate::settings::pop(state);
        }
        Action::ThemeVariantApplied { ref variant } => {
            crate::settings::variant_applied(state, variant, out);
        }
        Action::ThemeFilePicked { ref bytes, .. } => {
            crate::settings::file_picked(state, bytes, out);
        }
        Action::ThemeRemoved { ref family } => crate::settings::theme_removed(state, family, out),
        Action::PlatformFailed { ref reason } => {
            let text = crate::strings::format(
                crate::strings::TextId::ToastFailed,
                &state.config.locale,
                &[("reason", reason)],
            );
            toasts::push(
                state,
                ToastKind::Error,
                crate::IconId::TriangleAlert,
                text,
                None,
                out,
            );
        }
        Action::TodoAdded { .. }
        | Action::TodoToggled { .. }
        | Action::TodoOpened { .. }
        | Action::TodoCollapsed { .. }
        | Action::TodoTagTapped { .. }
        | Action::TodoQueryChanged { .. }
        | Action::TodoChipCleared { .. }
        | Action::TodoTaskEdited { .. } => crate::todo::action(state, action, out),
        Action::BaseViewSelected { .. }
        | Action::BaseViewStep { .. }
        | Action::BaseRowLongPressed { .. }
        | Action::BaseCellTapped { .. }
        | Action::BaseCellCommitted { .. }
        | Action::BaseCellCancelled
        | Action::KanbanCardMoved { .. }
        | Action::KanbanColumnShown { .. }
        | Action::GraphFindQueryChanged { .. }
        | Action::GraphFindChosen { .. }
        | Action::GraphNeighboursShown { .. } => crate::base::action(state, action, out),
        Action::RowLongPressed { ref path } => files::row_long_pressed(state, path),
        Action::EmptyTreeLongPressed => files::empty_tree_long_pressed(state),
        Action::RowDropped {
            ref path,
            ref folder,
        } => files::row_dropped(state, path, folder, out),
        Action::RowCommand { ref path, id } => files::row_command(state, path, id, out),
        Action::DeepLink { ref url } => crate::deeplink::open(state, url, out),
        Action::Shortcut { id } => crate::shortcuts::run(state, id, out),
        Action::OpenLink {
            ref vault,
            ref path,
        } => {
            // A link leaves Settings for what it opens.
            state.settings.clear();
            files::open_link(state, vault.clone(), path.clone(), out);
        }
        #[cfg(feature = "parity-walk")]
        Action::ParityShow { ref step } => show_walk_step(state, step, out),
    }
}

/// The content's actions (S2C): reader taps, the editor's keyboard, the open-mode setting.
fn content_action(state: &mut State, action: &Action, out: &mut Outbox) {
    match *action {
        Action::ReaderTapped {
            block,
            span,
            source_offset,
            count,
        } => document::reader_tapped(state, block, span, source_offset, count, out),
        Action::ReaderLongPressed {
            block,
            span,
            source_offset,
        } => document::reader_long_pressed(state, block, span, source_offset),
        Action::ReaderCheckboxTapped { block } => document::checkbox_tapped(state, block, out),
        Action::PropertyTapped {
            property,
            value,
            count,
        } => document::property_tapped(state, property, value, count, out),
        Action::EditorKeyboardDone => {
            document::leave_editing(state, out);
        }
        Action::SettingSet { id, ref value } => crate::settings::setting_set(state, id, value, out),
        _ => {}
    }
}

/// The first steps of the system Back order (handbook "Android system Back order"), shared with
/// Escape: close the sheet, else search, else the drawer, else leave editing. False when there
/// was nothing to close: Back then goes back in history, else leaves the app.
fn dismiss(state: &mut State, out: &mut Outbox) -> bool {
    crate::todo::sheet_closing(state, out);
    if state.sheet.take().is_some() {
        return true;
    }
    if crate::settings::pop(state) {
        return true;
    }
    if crate::base::cancel_cell(state) {
        return true;
    }
    if crate::search::close(state, out) {
        return true;
    }
    if state.drawer_open {
        state.drawer_open = false;
        return true;
    }
    document::leave_editing(state, out)
}

/// Puts the core in a state of the parity walk. An unknown step changes nothing. The vault is a
/// writable copy of the bundled docs vault (reused while it stays open) or the docs vault itself;
/// the step's file, sheet and row are set once it is open.
#[cfg(feature = "parity-walk")]
fn show_walk_step(state: &mut State, step: &str, out: &mut Outbox) {
    use crate::catalog::WalkVault;
    let Some(spec) = crate::catalog::WALK.iter().find(|spec| spec.key == step) else {
        return;
    };
    state.layout = spec.layout;
    state.walk_step = Some(spec.key);
    state.sheet = None;
    // The surfaces must be visible: on a compact layout the sidebar is the drawer, open; a wide
    // layout docks it.
    state.drawer_open =
        spec.screen == crate::catalog::ScreenId::Sidebar && spec.layout == LayoutClass::Compact;
    state.search_open = false;
    state.walk_pending = None;
    state.settings = Vec::new();
    let target = match spec.vault {
        WalkVault::None => {
            files::close_vault(state, out);
            return;
        }
        WalkVault::Copy => VaultRef::WalkCopy,
        WalkVault::Documentation => VaultRef::Documentation,
    };
    if state
        .vault
        .as_ref()
        .is_some_and(|vault| vault.ready && vault.target == target)
    {
        apply_walk(state, spec, out);
    } else {
        state.walk_pending = Some(spec);
        files::open_vault(state, target, out);
    }
}

/// Sets a walk state's current file and sheet on its open vault.
#[cfg(feature = "parity-walk")]
pub fn apply_walk(state: &mut State, spec: &crate::catalog::WalkSpec, out: &mut Outbox) {
    use crate::catalog::{ScreenId, SurfaceId};
    let Some(vault) = state.vault.as_mut() else {
        return;
    };
    // A fresh visit on a fresh trail: ← → greyed.
    vault.current = None;
    vault.visit = None;
    vault.history = document::History::default();
    // A Base's step names its view.
    if let (Some(path), Some(view), true) = (spec.current, spec.target, spec.screen.is_base()) {
        vault.base_views.insert(path.to_owned(), view.to_owned());
    }
    if let Some(path) = spec.current {
        document::show(state, path, document::How::Restore(None), out);
    }
    let Some(vault) = state.vault.as_mut() else {
        return;
    };
    // The step's screen sets the mode, whatever "Open notes in" says.
    if let Some(visit) = vault.visit.as_mut() {
        visit.mode = if matches!(
            spec.screen,
            ScreenId::NoteEditing | ScreenId::BaseDefinition
        ) {
            state.next_generation = state.next_generation.saturating_add(1);
            document::Mode::Editing {
                generation: state.next_generation,
                caret: None,
                focus: spec.keyboard_up,
            }
        } else {
            document::Mode::Reading
        };
    }
    // The keyboard is up only over a note in editing: the step's file may be gone (moved away in
    // the walk copy).
    state.keyboard_up =
        spec.keyboard_up && vault.visit.as_ref().is_some_and(document::Visit::editing);
    state.walk_typed = spec.typed;
    // Showing the file closed the drawer a compact sidebar step shows.
    state.drawer_open = spec.screen == ScreenId::Sidebar && spec.layout == LayoutClass::Compact;
    let target = spec.target.unwrap_or_default().to_owned();
    let folder = vault.current.as_deref().map_or_default(files::parent);
    // The switcher's steps show a recent row and its actions: the walk copy's.
    if spec.sheet == Some(SurfaceId::VaultSwitcher) {
        state.walk_row = true;
    }
    state.sheet = spec.sheet.map(|surface| match surface {
        SurfaceId::FileActions => Sheet::FileActions { path: target },
        SurfaceId::FolderActions => Sheet::FolderActions { path: target },
        SurfaceId::TreeActions => Sheet::TreeActions,
        SurfaceId::NewItem => Sheet::NewItem { folder },
        SurfaceId::LinkActions => Sheet::LinkActions {
            url: target.clone(),
            text: target,
        },
        SurfaceId::TodoFilter => Sheet::TodoFilter,
        SurfaceId::TodoSort => Sheet::TodoSort,
        SurfaceId::TodoTask => Sheet::TodoTask {
            id: spec
                .target
                .and_then(|id| id.parse().ok())
                .unwrap_or_default(),
            draft: None,
            focus: false,
        },
        SurfaceId::VaultSwitcher
        | SurfaceId::VaultRow
        | SurfaceId::SidebarToolbar
        | SurfaceId::SidebarHeader
        | SurfaceId::NoVault
        | SurfaceId::ContentBar
        | SurfaceId::KeyboardBar
        | SurfaceId::SearchBar
        | SurfaceId::BaseHeader
        | SurfaceId::SettingsRoot
        | SurfaceId::SettingsTheme
        | SurfaceId::SettingsFonts
        | SurfaceId::SettingsLicences => Sheet::Vaults,
    });
    state.search_open = spec.screen == ScreenId::Search;
    crate::search::reset(state, out);
    state.settings = crate::settings::stack_for(spec.screen);
}

#[expect(clippy::too_many_lines, reason = "one arm per job")]
fn job_result(state: &mut State, result: JobResult, out: &mut Outbox) {
    match result {
        JobResult::PrefsLoaded(loaded) => {
            state.prefs_load = PrefsLoad::Done;
            let mut prefs = match loaded {
                Ok(Some(prefs)) => prefs,
                Ok(None) => Prefs::new(),
                // The file stays as it is: defaults for this session, and no writes.
                Err(error) => {
                    state.prefs_unreadable = Some(error);
                    Prefs::new()
                }
            };
            prefs.launches = prefs.launches.saturating_add(1);
            let reopen = prefs.open_vault.clone();
            state.prefs = Some(prefs);
            crate::settings::prefs_loaded(state);
            state.loading = false;
            mark_prefs_dirty(state, out);
            // A link that came while the preferences were read opens its vault instead.
            if let Some((vault, path)) = state.pending_link.take() {
                files::open_link(state, vault, path, out);
            }
            // The vault open at the last launch, unless a walk state or a link opened one already.
            if let (Some(target), None) = (reopen, &state.vault) {
                files::open_vault(state, target, out);
            }
            if state.pause_pending() || state.stopping {
                flush_now(state, out);
            }
        }
        JobResult::PrefsSaved(saved) => {
            state.prefs_saving = state.prefs_saving.saturating_sub(1);
            match saved {
                Ok(()) => state.prefs_error = None,
                Err(error) => {
                    state.prefs_error = Some(error);
                    // Try again with the next change or pause.
                    state.prefs_dirty = true;
                }
            }
        }
        JobResult::VaultOpened { session, result } => {
            files::vault_opened(state, session, result, out);
        }
        JobResult::TreeRead { session, result } => files::tree_read(state, session, result, out),
        JobResult::TreeRefreshed { session, result } => {
            files::tree_refreshed(state, session, result, out);
        }
        JobResult::FileDone {
            session,
            id,
            op,
            result,
            tree,
        } => files::file_done(state, session, id, &op, result, tree, out),
        JobResult::NoteRead {
            session,
            visit,
            result,
        } => document::note_read(state, session, visit, result, out),
        JobResult::TaskToggled {
            session,
            visit,
            result,
        } => document::task_toggled(state, session, visit, result, out),
        JobResult::TodoRead {
            session,
            visit,
            edits,
            result,
        } => crate::todo::read_done(state, session, visit, edits, result),
        JobResult::TodoWritten {
            session,
            visit,
            result,
        } => crate::todo::written(state, session, visit, result, out),
        JobResult::LinkFollowed {
            session,
            visit,
            url,
            outcome,
        } => document::link_followed(state, session, visit, &url, outcome, out),
        result @ (JobResult::NoteSaved { .. }
        | JobResult::NoteChecked { .. }
        | JobResult::DraftStaged { .. }
        | JobResult::NoteFound { .. }
        | JobResult::Suggested { .. }) => editor_result(state, result, out),
        JobResult::Indexed {
            session,
            state: index,
            progress,
        } => crate::search::indexed(state, session, index, progress, out),
        JobResult::Searched {
            session,
            seq,
            query,
            hits,
        } => {
            if state.vault.as_ref().map(|vault| vault.session) == Some(session) {
                crate::search::searched(state, seq, query, hits);
            }
        }
        JobResult::BaseQueried {
            session,
            visit,
            seq,
            queried,
        } => {
            crate::base::queried(state, session, visit, seq, queried);
            // A definition left in a draft opens in editing with it, as a note's does.
            crate::editor::restore_draft(state, out);
        }
        JobResult::BaseWritten {
            session,
            visit,
            purpose,
            result,
        } => crate::base::written(state, session, visit, purpose, result, out),
        JobResult::VaultClosed | JobResult::UndoForgotten => {}
    }
}

/// The editor's jobs reported back, for the vault session they ran in.
fn editor_result(state: &mut State, result: JobResult, out: &mut Outbox) {
    let open = state.vault.as_ref().map(|vault| vault.session);
    match result {
        JobResult::NoteSaved {
            session,
            generation,
            text,
            result,
        } if open == Some(session) => {
            let held = state.held.is_some();
            if let Some(saved) = editor::saved(state, generation, &text, result, held, out) {
                document_flushed(state, saved, out);
            }
        }
        JobResult::NoteChecked {
            session,
            generation,
            result,
        } if open == Some(session) => editor::checked(state, generation, result),
        JobResult::NoteFound {
            session,
            generation,
            path,
            found,
        } if open == Some(session) => {
            editor::found(state, generation, &path, found.as_deref(), out);
        }
        JobResult::Suggested {
            session,
            generation,
            seq,
            query,
            suggestions,
        } if open == Some(session) => {
            editor::suggested(state, generation, seq, &query, suggestions);
        }
        _ => {}
    }
}

/// Queues a debounced write of `prefs.json`.
pub fn mark_prefs_dirty(state: &mut State, out: &mut Outbox) {
    if state.prefs_unreadable.is_some() {
        return;
    }
    state.prefs_dirty = true;
    out.timers.push(TimerOp::Arm {
        id: TimerId::PrefsFlush,
        after: PREFS_DEBOUNCE,
    });
}

/// Writes what is pending without waiting for the debounce.
fn flush_now(state: &mut State, out: &mut Outbox) {
    out.timers.push(TimerOp::Cancel {
        id: TimerId::PrefsFlush,
    });
    flush_prefs(state, out);
}

fn flush_prefs(state: &mut State, out: &mut Outbox) {
    if state.prefs_unreadable.is_some() {
        return;
    }
    if let (true, Some(prefs)) = (state.prefs_dirty, &state.prefs) {
        state.prefs_dirty = false;
        state.prefs_saving = state.prefs_saving.saturating_add(1);
        out.jobs.push(Job::SavePrefs(prefs.clone()));
    }
}

/// A pause is settled once no write it caused, and no load it waits for, is still running.
fn settle_pause(state: &mut State) {
    if state.pause_pending()
        && state.prefs_load != PrefsLoad::Loading
        && state.prefs_saving == 0
        && editor::settled(state)
    {
        state.lifecycle.pauses_settled = state.pauses;
    }
}

fn prefs_status(state: &State) -> PrefsStatus {
    match (&state.prefs_unreadable, &state.prefs_error) {
        (Some(reason), _) => PrefsStatus::Unreadable {
            reason: reason.clone(),
        },
        (None, Some(reason)) => PrefsStatus::WriteFailed {
            reason: reason.clone(),
        },
        (None, None) => PrefsStatus::Ok,
    }
}
