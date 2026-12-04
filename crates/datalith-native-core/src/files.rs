//! The vault session as state, the sidebar, the file actions and their sheets (S1C; spec §5.1,
//! §5.12; iOS §4.1, §4.11). Pure: the IO is `crate::vault`, run on io-serial through jobs.
//!
//! Rules written once for both apps:
//! - Opening a file from the sidebar creates no history and clears ← → (§11, decision 1).
//! - A plain file (`.txt`, `.json`…) is listed and not opened: a tap gives its action sheet
//!   (§11, decision 14).
//! - The sidebar toolbar greys a write action it cannot run; the sheets hide them in a read-only
//!   vault (placement availability in the catalog). No write job ever leaves a read-only vault.
//! - New note and New folder act in the current file's folder, else at the root; Rename acts on
//!   the current file. A sheet's actions act on its row.
//! - A name is validated before any write; a collision comes back as the sheet's error and the
//!   sheet stays open, never a silent numbered suffix.
//! - Delete has no confirmation: its toast's Undo restores the item, and the file again becomes
//!   current if it was.

use std::collections::BTreeSet;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::IconId;
use crate::catalog::{self, CommandId, Context, ScreenId, SurfaceId, SurfaceView};
use crate::document::{self, History, How, Visit};
use crate::strings::{self, TextId};
use crate::toasts::{self, UndoRef};
use crate::update::{Job, Outbox, State, TimerId, TimerOp, mark_prefs_dirty};
use crate::vault::{
    FileDone, FileError, FileOp, NewKind, Opened, TreeEntry, VaultRef, kind_of, valid_name,
};
use crate::view::{
    Effect, FileRow, FileRowKind, FolderChoice, LayoutClass, LinkVault, SheetView, ShellRoute,
    SidebarView, ToastKind, VaultRow, ViewPosition,
};

/// How many recent vaults the switcher keeps.
pub const MAX_RECENT_VAULTS: usize = 10;

/// A vault the user opened, as `prefs.json` remembers it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecentVault {
    pub grant: String,
    pub name: String,
    /// Where the vault resolved when it last opened (`Opened::root`): two grants of one folder are
    /// one recent vault.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root: Option<String>,
}

/// The documentation's page a first visit opens.
pub const DOCUMENTATION_HOME: &str = "Welcome.md";

/// What `prefs.json` remembers per vault: expanded folders, the current file and where it was
/// left, and the trail of ← → (§11, decisions 2 and 3).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct VaultMemory {
    pub expanded: BTreeSet<String>,
    pub current: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub position: Option<ViewPosition>,
    #[serde(skip_serializing_if = "History::is_empty")]
    pub history: History,
    /// The files shown last, most recent first: the empty search lists them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub recent_files: Vec<String>,
    /// The view each Base showed last, by the Base's path.
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub base_views: std::collections::BTreeMap<String, String>,
}

/// The open vault as `update` knows it.
#[derive(Clone, Debug, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent flags of the session, not a mode"
)]
pub struct OpenVault {
    /// Results of jobs for another session are dropped.
    pub session: u64,
    pub target: VaultRef,
    pub name: String,
    /// The open job reported back.
    pub ready: bool,
    pub writable: bool,
    pub entries: Vec<TreeEntry>,
    pub expanded: BTreeSet<String>,
    /// The current file: the highlighted row, the file the content shows.
    pub current: Option<String>,
    /// The current file as shown: `Some` exactly when `current` is, once the vault is ready.
    pub visit: Option<Visit>,
    /// The trail of ← →.
    pub history: History,
    /// Where the current file was left at the last launch, handed back once the vault is open.
    pub restore: Option<ViewPosition>,
    /// A tree read is queued.
    pub tree_queued: bool,
    /// The tree changed while a read was queued or running, or while the vault opened: one more
    /// read follows.
    pub tree_dirty: bool,
    /// A provider refresh is queued or running (`Action::ProviderChanged`).
    pub refresh_queued: bool,
    /// The provider reported another change meanwhile: one more refresh follows.
    pub refresh_dirty: bool,
    /// The file an incoming link asked for, opened once the vault is.
    pub link: Option<String>,
    /// A link's file the tree did not hold (written by another app, as the share extension's
    /// clip): looked for again once the provider refresh reports back.
    pub link_retry: Option<String>,
    /// The files shown last, most recent first (at most `search::MAX_RECENT_FILES`).
    pub recent_files: Vec<String>,
    /// Where building the search index stands.
    pub index: crate::search::Index,
    /// The step opening it is at, while `index` is building: last reported by an index check.
    pub loading: Option<crate::loading::LoadProgress>,
    /// The view each Base showed last, by the Base's path.
    pub base_views: std::collections::BTreeMap<String, String>,
}

impl OpenVault {
    #[must_use]
    pub fn entry(&self, path: &str) -> Option<&TreeEntry> {
        self.entries.iter().find(|entry| entry.path == path)
    }

    fn is_folder(&self, path: &str) -> bool {
        path.is_empty() || self.entry(path).is_some_and(TreeEntry::is_folder)
    }

    /// Drops what no longer exists: a current file gone or no longer openable, a folder gone, a
    /// step of the trail gone.
    fn prune(&mut self) {
        let folders: BTreeSet<&str> = self
            .entries
            .iter()
            .filter(|entry| entry.is_folder())
            .map(|entry| entry.path.as_str())
            .collect();
        self.expanded.retain(|path| folders.contains(path.as_str()));
        if self
            .current
            .as_deref()
            .is_some_and(|path| self.entry(path).is_none_or(|entry| !openable(entry.kind)))
        {
            self.current = None;
            self.visit = None;
        }
        let files: BTreeSet<String> = self
            .entries
            .iter()
            .filter(|entry| openable(entry.kind))
            .map(|entry| entry.path.clone())
            .collect();
        self.history
            .map(|path| files.contains(path).then(|| path.to_owned()));
        self.recent_files.retain(|path| files.contains(path));
    }

    /// Follows a rename or a move: `from` and what is under it now live at `to`.
    pub(crate) fn rewrite(&mut self, from: &str, to: &str) {
        let map = |path: &str| -> String {
            if path == from {
                to.to_owned()
            } else if let Some(rest) = path.strip_prefix(&format!("{from}/")) {
                format!("{to}/{rest}")
            } else {
                path.to_owned()
            }
        };
        self.expanded = self.expanded.iter().map(|path| map(path)).collect();
        self.current = self.current.as_deref().map(map);
        self.history.map(|path| Some(map(path)));
        self.recent_files = self.recent_files.iter().map(|path| map(path)).collect();
    }

    /// Drops the current file, as shown: it was deleted, or no longer opens.
    fn drop_current(&mut self) -> Option<String> {
        self.visit = None;
        self.current.take()
    }

    /// Expands every folder above `path`.
    pub fn reveal(&mut self, path: &str) {
        let mut folder = parent(path);
        while !folder.is_empty() {
            self.expanded.insert(folder.clone());
            folder = parent(&folder);
        }
    }
}

/// The sheet shown, as `update` knows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Sheet {
    FileActions {
        path: String,
    },
    FolderActions {
        path: String,
    },
    TreeActions,
    NewItem {
        folder: String,
    },
    Name {
        intent: NameIntent,
        /// The text the field starts with; the field keeps what the user types.
        initial: String,
        error: Option<TextId>,
        /// The write this sheet submitted and waits for (`Job::File`'s id): further submits
        /// wait, and only that write's result closes or annotates the sheet.
        pending: Option<u64>,
    },
    MoveTo {
        path: String,
    },
    Vaults,
    /// A long-pressed link of the note in reading: `url` is followed by Open; `text` (the link
    /// as written) is the title and what Copy link copies.
    LinkActions {
        url: String,
        text: String,
    },
    TodoFilter,
    TodoSort,
    /// The task `id` of the list shown; `draft`, its description as typed and not written yet;
    /// `focus`, the description takes the keyboard (a new subtask).
    TodoTask {
        id: u32,
        draft: Option<String>,
        focus: bool,
    },
    /// The Views of the Base shown.
    BaseViews,
    /// A kanban card's long press: Move to… and the file's actions.
    KanbanMove {
        path: String,
    },
    /// New card: a title for a note in the board's column `column` (its key); `error`, why the
    /// last one was refused; `pending`, its write is on its way.
    NewCard {
        column: String,
        error: Option<String>,
        pending: bool,
    },
    /// The graph's Find: the nodes whose label holds `query`. With `around`, a node's
    /// neighbours only, and a row opens its note (a screen reader's Find neighbors).
    GraphFind {
        query: String,
        around: Option<String>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NameIntent {
    Create { folder: String, kind: NewKind },
    Rename { path: String },
}

impl Sheet {
    /// The catalog surface the sheet shows, if it shows one.
    #[must_use]
    pub const fn surface(&self) -> Option<SurfaceId> {
        match self {
            Self::FileActions { .. } | Self::KanbanMove { .. } => Some(SurfaceId::FileActions),
            Self::FolderActions { .. } => Some(SurfaceId::FolderActions),
            Self::TreeActions => Some(SurfaceId::TreeActions),
            Self::NewItem { .. } => Some(SurfaceId::NewItem),
            Self::LinkActions { .. } => Some(SurfaceId::LinkActions),
            Self::Vaults => Some(SurfaceId::VaultSwitcher),
            Self::TodoFilter => Some(SurfaceId::TodoFilter),
            Self::TodoSort => Some(SurfaceId::TodoSort),
            Self::TodoTask { .. } => Some(SurfaceId::TodoTask),
            Self::Name { .. }
            | Self::MoveTo { .. }
            | Self::BaseViews
            | Self::NewCard { .. }
            | Self::GraphFind { .. } => None,
        }
    }
}

/// The folder of a vault-relative path; `""` is the root.
#[must_use]
pub fn parent(path: &str) -> String {
    path.rsplit_once('/')
        .map_or_else(String::new, |(folder, _)| folder.to_owned())
}

fn file_name(path: &str) -> &str {
    path.rsplit_once('/').map_or(path, |(_, name)| name)
}

fn join(folder: &str, name: &str) -> String {
    if folder.is_empty() {
        name.to_owned()
    } else {
        format!("{folder}/{name}")
    }
}

fn under(path: &str, ancestor: &str) -> bool {
    path == ancestor || path.starts_with(&format!("{ancestor}/"))
}

fn utf16(text: &str) -> u32 {
    u32::try_from(text.encode_utf16().count()).unwrap_or(u32::MAX)
}

/// The open vault, once its open job reported back.
#[must_use]
pub fn ready(state: &State) -> Option<&OpenVault> {
    state.vault.as_ref().filter(|vault| vault.ready)
}

/// Whether a write can run now.
#[must_use]
pub fn writable(state: &State) -> bool {
    ready(state).is_some_and(|vault| vault.writable)
}

/// The context a surface of `screen` is built in.
#[must_use]
pub fn context(state: &State, screen: ScreenId) -> Context {
    Context {
        capabilities: state.capabilities,
        writable: state.vault.as_ref().is_some_and(|vault| vault.writable),
        layout: state.layout,
        screen: Some(screen),
        keyboard_up: false,
        suggesting: false,
    }
}

/// The folder the toolbar's New note and New folder create in: the current file's, else the root.
fn toolbar_folder(state: &State) -> String {
    state
        .vault
        .as_ref()
        .and_then(|vault| vault.current.as_deref())
        .map_or_default(parent)
}

/// Whether the toolbar can run `command` now: greyed otherwise, never hidden.
fn toolbar_enabled(state: &State, command: CommandId) -> bool {
    match command {
        CommandId::FileNewNote | CommandId::FileNewFolder => writable(state),
        CommandId::FileRename => {
            writable(state) && ready(state).is_some_and(|vault| vault.current.is_some())
        }
        CommandId::SettingsOpen
        | CommandId::ThemeImport
        | CommandId::FontsReset
        | CommandId::FileNewTodo
        | CommandId::FileNewBase
        | CommandId::FileMove
        | CommandId::FileDuplicate
        | CommandId::FileShare
        | CommandId::FileCopyPath
        | CommandId::FileDelete
        | CommandId::VaultSwitch
        | CommandId::VaultOpenFolder
        | CommandId::VaultOpenDocumentation
        | CommandId::VaultRemove
        | CommandId::NavBack
        | CommandId::NavForward
        | CommandId::SidebarToggle
        | CommandId::NoteEdit
        | CommandId::NoteRead
        | CommandId::Share
        | CommandId::LinkOpen
        | CommandId::LinkCopy
        | CommandId::EditorUndo
        | CommandId::EditorWikilink
        | CommandId::EditorTask
        | CommandId::EditorHeading
        | CommandId::EditorBold
        | CommandId::EditorItalic
        | CommandId::EditorIndent
        | CommandId::EditorOutdent
        | CommandId::EditorRedo
        | CommandId::EditorDone
        | CommandId::SearchClose
        | CommandId::TodoFilter
        | CommandId::TodoSort
        | CommandId::TodoShowAll
        | CommandId::TodoShowIncomplete
        | CommandId::TodoShowCompleted
        | CommandId::TodoShowPriorityA
        | CommandId::TodoShowPriorityB
        | CommandId::TodoShowPriorityC
        | CommandId::TodoSortPriority
        | CommandId::TodoSortDate
        | CommandId::TodoSortDescription
        | CommandId::TodoSortProject
        | CommandId::TodoSortContext
        | CommandId::TodoSortAscending
        | CommandId::TodoSortDescending
        | CommandId::TodoAddSubtask
        | CommandId::TodoDelete
        | CommandId::BaseViews
        | CommandId::BaseEditDefinition
        | CommandId::KanbanNewCard
        | CommandId::GraphFit
        | CommandId::GraphFind => true,
    }
}

fn surface(state: &State, screen: ScreenId, surface: SurfaceId) -> SurfaceView {
    let context = context(state, screen);
    let documentation = state
        .vault
        .as_ref()
        .is_some_and(|vault| vault.target == VaultRef::Documentation);
    let items = catalog::item_models(surface, &context)
        .into_iter()
        .map(|mut model| {
            if surface == SurfaceId::SidebarToolbar {
                model.enabled = toolbar_enabled(state, model.command);
            }
            // The switcher checks the documentation when it is the open vault.
            model.marked = surface == SurfaceId::VaultSwitcher
                && model.command == CommandId::VaultOpenDocumentation
                && documentation;
            model.resolve_on(surface, &state.config.locale)
        })
        .collect();
    SurfaceView {
        surface,
        kind: surface.kind(),
        items,
    }
}

/// Where the command came from: a sheet it is shown on, the toolbars, or nowhere.
enum Origin {
    Sheet,
    Bar,
}

fn origin(state: &State, command: CommandId) -> Option<Origin> {
    let shown_on = |surface: SurfaceId, screen: ScreenId| {
        let context = context(state, screen);
        catalog::placements(surface)
            .iter()
            .any(|placement| placement.command == command && placement.shown(&context))
    };
    if let Some(sheet) = state.sheet.as_ref().and_then(Sheet::surface) {
        return shown_on(sheet, ScreenId::Sidebar).then_some(Origin::Sheet);
    }
    if state.vault.is_none() {
        return shown_on(SurfaceId::NoVault, ScreenId::NoVault).then_some(Origin::Bar);
    }
    let on_bar = [SurfaceId::SidebarHeader, SurfaceId::SidebarToolbar]
        .into_iter()
        .any(|bar| shown_on(bar, ScreenId::Sidebar));
    (on_bar && toolbar_enabled(state, command)).then_some(Origin::Bar)
}

/// The row a command acts on: its sheet's, else the current file.
fn target_path(state: &State, origin: &Origin) -> Option<String> {
    match (origin, &state.sheet) {
        (Origin::Sheet, Some(Sheet::FileActions { path } | Sheet::FolderActions { path })) => {
            Some(path.clone())
        }
        (Origin::Sheet, _) => None,
        (Origin::Bar, _) => ready(state).and_then(|vault| vault.current.clone()),
    }
}

/// The folder a new item goes in: its sheet's, else the toolbar's.
fn target_folder(state: &State, origin: &Origin) -> Option<String> {
    match (origin, &state.sheet) {
        (Origin::Sheet, Some(Sheet::FolderActions { path })) => Some(path.clone()),
        (Origin::Sheet, Some(Sheet::TreeActions)) => Some(String::new()),
        (Origin::Sheet, Some(Sheet::NewItem { folder })) => Some(folder.clone()),
        (Origin::Sheet, _) => None,
        (Origin::Bar, _) => Some(toolbar_folder(state)),
    }
}

const fn default_name(kind: NewKind) -> TextId {
    match kind {
        NewKind::Folder => TextId::NameNewFolder,
        NewKind::Note | NewKind::Todo | NewKind::Base => TextId::NameUntitled,
    }
}

/// A catalog command of S1.
#[expect(clippy::too_many_lines, reason = "one arm per command")]
pub fn command(state: &mut State, id: CommandId, out: &mut Outbox) {
    let Some(origin) = origin(state, id) else {
        return;
    };
    let kind = match id {
        CommandId::FileNewNote => Some(NewKind::Note),
        CommandId::FileNewTodo => Some(NewKind::Todo),
        CommandId::FileNewBase => Some(NewKind::Base),
        CommandId::FileNewFolder => Some(NewKind::Folder),
        _ => None,
    };
    match id {
        // Settings answers its own (`settings::command`). Remove is a row's action: `Action::VaultRowCommand` carries the row.
        // The content bar's are `document::command`'s; the keyboard bar's go to `EditorSession`.
        CommandId::SettingsOpen
        | CommandId::ThemeImport
        | CommandId::FontsReset
        | CommandId::VaultRemove
        | CommandId::NavBack
        | CommandId::NavForward
        | CommandId::SidebarToggle
        | CommandId::NoteEdit
        | CommandId::NoteRead
        | CommandId::Share
        | CommandId::LinkOpen
        | CommandId::LinkCopy
        | CommandId::EditorUndo
        | CommandId::EditorWikilink
        | CommandId::EditorTask
        | CommandId::EditorHeading
        | CommandId::EditorBold
        | CommandId::EditorItalic
        | CommandId::EditorIndent
        | CommandId::EditorOutdent
        | CommandId::EditorRedo
        | CommandId::EditorDone
        | CommandId::SearchClose
        | CommandId::TodoFilter
        | CommandId::TodoSort
        | CommandId::TodoShowAll
        | CommandId::TodoShowIncomplete
        | CommandId::TodoShowCompleted
        | CommandId::TodoShowPriorityA
        | CommandId::TodoShowPriorityB
        | CommandId::TodoShowPriorityC
        | CommandId::TodoSortPriority
        | CommandId::TodoSortDate
        | CommandId::TodoSortDescription
        | CommandId::TodoSortProject
        | CommandId::TodoSortContext
        | CommandId::TodoSortAscending
        | CommandId::TodoSortDescending
        | CommandId::TodoAddSubtask
        | CommandId::TodoDelete
        | CommandId::BaseViews
        | CommandId::BaseEditDefinition
        | CommandId::KanbanNewCard
        | CommandId::GraphFit
        | CommandId::GraphFind => {}
        CommandId::VaultSwitch => state.sheet = Some(Sheet::Vaults),
        CommandId::VaultOpenFolder => {
            state.sheet = None;
            out.effects.push(Effect::PickFolder);
        }
        CommandId::VaultOpenDocumentation => {
            state.sheet = None;
            if state.vault.as_ref().map(|vault| &vault.target) != Some(&VaultRef::Documentation) {
                open_vault(state, VaultRef::Documentation, out);
            }
        }
        CommandId::FileNewNote
        | CommandId::FileNewTodo
        | CommandId::FileNewBase
        | CommandId::FileNewFolder => {
            let (Some(kind), Some(folder), true) =
                (kind, target_folder(state, &origin), writable(state))
            else {
                return;
            };
            if ready(state).is_some_and(|vault| vault.is_folder(&folder)) {
                state.sheet = Some(Sheet::Name {
                    intent: NameIntent::Create { folder, kind },
                    initial: strings::text(default_name(kind), &state.config.locale).to_owned(),
                    error: None,
                    pending: None,
                });
            }
        }
        CommandId::FileRename
        | CommandId::FileMove
        | CommandId::FileDuplicate
        | CommandId::FileShare
        | CommandId::FileCopyPath
        | CommandId::FileDelete => {
            let Some(path) = target_path(state, &origin) else {
                return;
            };
            if path.is_empty() || ready(state).and_then(|vault| vault.entry(&path)).is_none() {
                return;
            }
            if id == CommandId::FileShare {
                // The system share sheet, with the pressed row's file (iOS §4.11).
                state.sheet = None;
                let title = file_name(&path).to_owned();
                out.effects.push(Effect::Share {
                    title,
                    text: String::new(),
                    file: Some(path),
                });
                return;
            }
            if id == CommandId::FileCopyPath {
                state.sheet = None;
                out.effects.push(Effect::CopyText { text: path });
                let text = strings::text(TextId::ToastPathCopied, &state.config.locale).to_owned();
                toasts::push(state, ToastKind::Success, IconId::Link, text, None, out);
                return;
            }
            if !writable(state) {
                return;
            }
            file_action(state, id, path, out);
        }
    }
}

fn file_action(state: &mut State, id: CommandId, path: String, out: &mut Outbox) {
    let Some(session) = ready(state).map(|vault| vault.session) else {
        return;
    };
    match id {
        CommandId::FileRename => {
            let initial = file_name(&path).to_owned();
            state.sheet = Some(Sheet::Name {
                intent: NameIntent::Rename { path },
                initial,
                error: None,
                pending: None,
            });
        }
        CommandId::FileMove => state.sheet = Some(Sheet::MoveTo { path }),
        CommandId::FileDuplicate => {
            state.sheet = None;
            file_job(state, session, FileOp::Duplicate { path }, out);
        }
        CommandId::FileDelete => {
            state.sheet = None;
            state.next_token = state.next_token.saturating_add(1);
            let token = state.next_token;
            file_job(state, session, FileOp::Delete { path, token }, out);
        }
        _ => {}
    }
}

/// Queues a write and returns its id, which its result carries back.
pub fn file_job(state: &mut State, session: u64, op: FileOp, out: &mut Outbox) -> u64 {
    state.next_op = state.next_op.saturating_add(1);
    let id = state.next_op;
    // Renaming or moving the note in editing (or a folder above it): its text is saved first,
    // and its saves wait for the write, then go to the new path.
    if let FileOp::Rename { path, .. } = &op {
        crate::editor::moving(state, path, id, out);
    }
    out.jobs.push(Job::File {
        session,
        id: state.next_op,
        op,
    });
    state.next_op
}

/// An item of a recent vault row's actions, on the row of `grant`.
pub fn vault_row_command(state: &mut State, grant: &str, id: CommandId, out: &mut Outbox) {
    let context = context(state, ScreenId::Sidebar);
    let shown = catalog::placements(SurfaceId::VaultRow)
        .iter()
        .any(|placement| placement.command == id && placement.shown(&context));
    if shown && id == CommandId::VaultRemove {
        vault_removed(state, grant, out);
    }
}

/// A long press on a catalog item: on New note, the other new items.
pub fn command_long_pressed(state: &mut State, id: CommandId) {
    if id == CommandId::FileNewNote && state.sheet.is_none() && writable(state) {
        state.sheet = Some(Sheet::NewItem {
            folder: toolbar_folder(state),
        });
    }
}

/// Opens `target`, replacing the open vault.
pub fn open_vault(state: &mut State, target: VaultRef, out: &mut Outbox) {
    toasts::end_undoable(state, out);
    // A sheet acts on the vault it was opened over.
    state.sheet = None;
    state.sessions = state.sessions.saturating_add(1);
    let memory = state
        .prefs
        .as_ref()
        .and_then(|prefs| prefs.vaults.get(&target.key()))
        .cloned()
        .unwrap_or_default();
    let name = match target.grant() {
        Some(grant) => state
            .prefs
            .as_ref()
            .and_then(|prefs| {
                prefs
                    .recent_vaults
                    .iter()
                    .find(|recent| recent.grant == grant)
            })
            .map_or_else(|| grant.to_owned(), |recent| recent.name.clone()),
        None => strings::text(TextId::CommandVaultDocumentation, &state.config.locale).to_owned(),
    };
    // The documentation opens on its welcome page when it remembers no other.
    let restore = memory.position.filter(|_| memory.current.is_some());
    let current = memory
        .current
        .or_else(|| (target == VaultRef::Documentation).then(|| DOCUMENTATION_HOME.to_owned()));
    state.keyboard_up = false;
    state.vault = Some(OpenVault {
        session: state.sessions,
        target: target.clone(),
        name,
        ready: false,
        writable: false,
        entries: Vec::new(),
        expanded: memory.expanded,
        current,
        visit: None,
        history: memory.history,
        restore,
        tree_queued: false,
        tree_dirty: false,
        refresh_queued: false,
        refresh_dirty: false,
        link: None,
        link_retry: None,
        recent_files: memory.recent_files,
        index: crate::search::Index::Building,
        loading: None,
        base_views: memory.base_views,
    });
    // Checked from the start: a download before the vault opens shows its progress.
    out.timers.push(TimerOp::Arm {
        id: TimerId::Index,
        after: crate::search::INDEX_POLL,
    });
    // Search belongs to the vault it was opened over.
    crate::search::close(state, out);
    if target.remembered()
        && let Some(prefs) = state.prefs.as_mut()
        && prefs.open_vault.as_ref() != Some(&target)
    {
        prefs.open_vault = Some(target.clone());
        mark_prefs_dirty(state, out);
    }
    out.jobs.push(Job::OpenVault {
        session: state.sessions,
        target,
    });
}

/// Closes the open vault: the first-run screen.
pub fn close_vault(state: &mut State, out: &mut Outbox) {
    toasts::end_undoable(state, out);
    state.keyboard_up = false;
    if let Some(vault) = state.vault.take() {
        out.jobs.push(Job::CloseVault {
            session: vault.session,
        });
    }
    state.sheet = None;
    state.drawer_open = false;
    state.search_open = false;
}

/// Writes the vault's memory into the preferences when it changed.
pub fn remember(state: &mut State, out: &mut Outbox) {
    let Some(vault) = state
        .vault
        .as_ref()
        .filter(|vault| vault.target.remembered())
    else {
        return;
    };
    let memory = VaultMemory {
        expanded: vault.expanded.clone(),
        current: vault.current.clone(),
        // Where the shell last reported the view, else where this visit was put back.
        position: vault.visit.as_ref().map_or_else(
            || vault.restore.clone(),
            |visit| visit.position.clone().or_else(|| visit.restore.clone()),
        ),
        history: vault.history.clone(),
        recent_files: vault.recent_files.clone(),
        base_views: vault.base_views.clone(),
    };
    let key = vault.target.key();
    if let Some(prefs) = state.prefs.as_mut()
        && prefs.vaults.get(&key) != Some(&memory)
    {
        prefs.vaults.insert(key, memory);
        mark_prefs_dirty(state, out);
    }
}

/// The open job reported back.
pub fn vault_opened(
    state: &mut State,
    session: u64,
    result: Result<Opened, String>,
    out: &mut Outbox,
) {
    let Some(vault) = state
        .vault
        .as_mut()
        .filter(|vault| vault.session == session)
    else {
        return;
    };
    let Ok(opened) = result else {
        open_failed(state, out);
        return;
    };
    vault.ready = true;
    // Its files are local now: the catalog indexes them.
    vault.loading = Some(crate::loading::LoadProgress {
        step: crate::loading::VaultLoadStep::Indexing,
        done: 0,
        total: 0,
    });
    out.jobs.push(Job::CheckIndex { session });
    // A change reported while it opened: the listing may predate it.
    let changed = std::mem::take(&mut vault.tree_dirty);
    vault.writable = opened.writable;
    vault.entries = opened.entries;
    let remembered = vault.current.clone();
    vault.prune();
    // The file the vault remembered is gone (deleted or moved outside the app): say which.
    let lost = remembered.filter(|_| vault.current.is_none());
    let link = vault.link.take();
    if let VaultRef::Folder { grant } = vault.target.clone() {
        let name = state
            .prefs
            .as_ref()
            .and_then(|prefs| prefs.recent_vaults.iter().find(|r| r.grant == grant))
            .map(|recent| recent.name.clone())
            .or(opened.name)
            .unwrap_or_else(|| grant.clone());
        vault.name.clone_from(&name);
        state.stale.remove(&grant);
        let recent = RecentVault {
            grant,
            name,
            root: Some(opened.root),
        };
        add_recent(state, recent, out);
    }
    if let Some(lost) = lost.filter(|_| link.is_none()) {
        let text = strings::format(
            TextId::ToastFileGone,
            &state.config.locale,
            &[("name", file_name(&lost))],
        );
        toasts::push(
            state,
            ToastKind::Warning,
            IconId::TriangleAlert,
            text,
            None,
            out,
        );
    }
    if let Some(path) = link {
        open_link_path(state, &path, false, out);
    }
    // The file the vault remembers shows again, where it was left, with its trail.
    let restore = state.vault.as_mut().and_then(|vault| {
        let restore = vault.restore.take();
        vault
            .current
            .clone()
            .filter(|_| vault.visit.is_none())
            .map(|path| (path, restore))
    });
    if let Some((path, restore)) = restore {
        document::show(state, &path, How::Restore(restore), out);
    }
    remember(state, out);
    if changed {
        read_tree(state, out);
    }
    #[cfg(feature = "parity-walk")]
    if let Some(spec) = state.walk_pending.take() {
        crate::update::apply_walk(state, spec, out);
    }
}

/// The open vault could not be opened: a toast, and a folder's grant is marked stale. The
/// documentation is embedded, so the app falls back to it: the switcher stays reachable from it,
/// with the failed vault muted.
fn open_failed(state: &mut State, out: &mut Outbox) {
    let failed = state.vault.take();
    let name = failed.as_ref().map_or_default(|vault| vault.name.clone());
    let text = strings::format(
        TextId::ToastVaultUnavailable,
        &state.config.locale,
        &[("name", &name)],
    );
    toasts::push(
        state,
        ToastKind::Error,
        IconId::TriangleAlert,
        text,
        None,
        out,
    );
    if let Some(VaultRef::Folder { grant }) = failed.map(|vault| vault.target) {
        state.stale.insert(grant);
        open_vault(state, VaultRef::Documentation, out);
    } else {
        if let Some(prefs) = state.prefs.as_mut() {
            prefs.open_vault = None;
        }
        mark_prefs_dirty(state, out);
    }
}

fn add_recent(state: &mut State, recent: RecentVault, out: &mut Outbox) {
    let Some(prefs) = state.prefs.as_mut() else {
        return;
    };
    // A pick knows no root yet: the one the grant had stays until the vault opens.
    let known_root = prefs
        .recent_vaults
        .iter()
        .find(|known| known.grant == recent.grant)
        .and_then(|known| known.root.clone());
    let recent = RecentVault {
        root: recent.root.or(known_root),
        ..recent
    };
    if prefs.recent_vaults.first() == Some(&recent) {
        return;
    }
    // One row per folder: another grant that resolved to the same root (the folder was deleted
    // and made again, then picked) is the same vault, and goes with what it remembered.
    let replaced: Vec<String> = prefs
        .recent_vaults
        .iter()
        .filter(|known| {
            known.grant != recent.grant && recent.root.is_some() && known.root == recent.root
        })
        .map(|known| known.grant.clone())
        .collect();
    prefs
        .recent_vaults
        .retain(|known| known.grant != recent.grant && !replaced.contains(&known.grant));
    for grant in &replaced {
        prefs.vaults.remove(
            &VaultRef::Folder {
                grant: grant.clone(),
            }
            .key(),
        );
    }
    prefs.recent_vaults.insert(0, recent);
    prefs.recent_vaults.truncate(MAX_RECENT_VAULTS);
    for grant in &replaced {
        state.stale.remove(grant);
    }
    mark_prefs_dirty(state, out);
}

/// The folder picker returned a grant.
pub fn vault_picked(state: &mut State, grant: String, name: String, out: &mut Outbox) {
    if state.prefs.is_none() {
        return;
    }
    state.sheet = None;
    state.stale.remove(&grant);
    add_recent(
        state,
        RecentVault {
            grant: grant.clone(),
            name,
            root: None,
        },
        out,
    );
    let target = VaultRef::Folder { grant };
    // Picking the open folder again keeps its session.
    if state.vault.as_ref().map(|vault| &vault.target) != Some(&target) {
        open_vault(state, target, out);
    }
}

/// A recent vault row.
pub fn vault_selected(state: &mut State, grant: String, out: &mut Outbox) {
    // The walk copy's row, shown by the walk's switcher steps: it opens the copy.
    #[cfg(feature = "parity-walk")]
    if state.walk_row && grant == crate::vault::WALK_GRANT {
        state.sheet = None;
        if state.vault.as_ref().map(|vault| &vault.target) != Some(&VaultRef::WalkCopy) {
            open_vault(state, VaultRef::WalkCopy, out);
        }
        return;
    }
    let known = state
        .prefs
        .as_ref()
        .is_some_and(|prefs| prefs.recent_vaults.iter().any(|r| r.grant == grant));
    if !known {
        return;
    }
    state.sheet = None;
    if state.stale.contains(&grant) {
        // A grant that failed: ask for the folder again.
        out.effects.push(Effect::PickFolder);
        return;
    }
    let target = VaultRef::Folder { grant };
    if state.vault.as_ref().map(|vault| &vault.target) != Some(&target) {
        open_vault(state, target, out);
    }
}

/// "Remove" on a recent vault row. Removing the open vault opens the next recent one, else the
/// documentation.
pub fn vault_removed(state: &mut State, grant: &str, out: &mut Outbox) {
    #[cfg(feature = "parity-walk")]
    if state.walk_row && grant == crate::vault::WALK_GRANT {
        state.walk_row = false;
        return;
    }
    let Some(prefs) = state.prefs.as_mut() else {
        return;
    };
    let before = prefs.recent_vaults.len();
    prefs.recent_vaults.retain(|recent| recent.grant != grant);
    if prefs.recent_vaults.len() == before {
        return;
    }
    let target = VaultRef::Folder {
        grant: grant.to_owned(),
    };
    prefs.vaults.remove(&target.key());
    let next = prefs.recent_vaults.first().map(|recent| VaultRef::Folder {
        grant: recent.grant.clone(),
    });
    state.stale.remove(grant);
    mark_prefs_dirty(state, out);
    if state.vault.as_ref().map(|vault| &vault.target) == Some(&target) {
        open_vault(state, next.unwrap_or(VaultRef::Documentation), out);
    }
}

pub fn folder_toggled(state: &mut State, path: &str, out: &mut Outbox) {
    let Some(vault) = state.vault.as_mut().filter(|vault| vault.ready) else {
        return;
    };
    if !vault.entry(path).is_some_and(TreeEntry::is_folder) {
        return;
    }
    if !vault.expanded.remove(path) {
        vault.expanded.insert(path.to_owned());
    }
    remember(state, out);
}

/// A tree row tapped, a search hit, or an incoming link's file: shown in a new visit, on a new
/// trail (§11, decision 1), even when it is current already.
pub fn file_opened(state: &mut State, path: &str, out: &mut Outbox) {
    let Some(entry) = ready(state).and_then(|vault| vault.entry(path)).cloned() else {
        return;
    };
    match entry.kind {
        FileRowKind::Folder => folder_toggled(state, path, out),
        FileRowKind::Other => {
            state.sheet = Some(Sheet::FileActions {
                path: path.to_owned(),
            });
        }
        FileRowKind::Note | FileRowKind::Todo | FileRowKind::Base | FileRowKind::Image => {
            document::show(state, path, How::Browse, out);
        }
    }
}

pub fn row_long_pressed(state: &mut State, path: &str) {
    let Some(entry) = ready(state).and_then(|vault| vault.entry(path)) else {
        return;
    };
    let path = path.to_owned();
    state.sheet = Some(if entry.is_folder() {
        Sheet::FolderActions { path }
    } else {
        Sheet::FileActions { path }
    });
}

/// An item of `SidebarView::file_actions` on `path`, a file shown outside the tree: the same as
/// that item on the file's action sheet, which it replaces for the command.
pub fn row_command(state: &mut State, path: &str, id: CommandId, out: &mut Outbox) {
    let Some(entry) = ready(state).and_then(|vault| vault.entry(path)) else {
        return;
    };
    let sheet = if entry.is_folder() {
        Sheet::FolderActions {
            path: path.to_owned(),
        }
    } else {
        Sheet::FileActions {
            path: path.to_owned(),
        }
    };
    let before = state.sheet.replace(sheet.clone());
    command(state, id, out);
    // A command its sheet does not show changed nothing.
    if state.sheet.as_ref() == Some(&sheet) {
        state.sheet = before;
    }
}

/// An incoming link: opens `path` in the vault it names, opening that vault first.
pub fn open_link(state: &mut State, vault: LinkVault, path: String, out: &mut Outbox) {
    if state.prefs.is_none() {
        state.pending_link = Some((vault, path));
        return;
    }
    let locale = state.config.locale.clone();
    let target = match vault {
        LinkVault::Folder { grant, name } => {
            state.stale.remove(&grant);
            let recent = RecentVault {
                grant: grant.clone(),
                name,
                root: None,
            };
            add_recent(state, recent, out);
            VaultRef::Folder { grant }
        }
        LinkVault::Documentation => VaultRef::Documentation,
        LinkVault::Named { name } => {
            let documentation = [locale.as_str(), strings::FALLBACK].iter().any(|locale| {
                strings::text(TextId::CommandVaultDocumentation, locale).to_lowercase()
                    == name.to_lowercase()
            });
            // The desktop's rule (`resolve_vault_id`): the vault whose folder is that path, else
            // the vault of that name.
            let recent = state.prefs.as_ref().and_then(|prefs| {
                prefs
                    .recent_vaults
                    .iter()
                    .find(|recent| recent.root.as_deref() == Some(name.as_str()))
                    .or_else(|| {
                        prefs
                            .recent_vaults
                            .iter()
                            .find(|recent| recent.name == name)
                    })
                    .map(|recent| recent.grant.clone())
            });
            match (documentation, recent) {
                (true, _) => VaultRef::Documentation,
                (false, Some(grant)) if !state.stale.contains(&grant) => VaultRef::Folder { grant },
                _ => {
                    let text =
                        strings::format(TextId::ToastLinkVaultMissing, &locale, &[("name", &name)]);
                    let label = TextId::CommandVaultOpenFolder;
                    toasts::push_effect(state, text, label, Effect::PickFolder, out);
                    return;
                }
            }
        }
        LinkVault::Unresolved => {
            let text = strings::text(TextId::ToastLinkOutsideVaults, &locale).to_owned();
            let label = TextId::CommandVaultOpenFolder;
            toasts::push_effect(state, text, label, Effect::PickFolder, out);
            return;
        }
    };
    // The link's file shows over whatever was open.
    state.sheet = None;
    state.search_open = false;
    if state.vault.as_ref().map(|vault| &vault.target) == Some(&target) {
        match state.vault.as_mut() {
            Some(vault) if !vault.ready => vault.link = Some(path),
            _ => open_link_path(state, &path, true, out),
        }
    } else {
        open_vault(state, target, out);
        if let Some(vault) = state.vault.as_mut() {
            vault.link = Some(path);
        }
    }
}

/// Opens a link's file in the open vault, or says it is not there. A file the tree does not
/// hold may be new (a clip the share extension just wrote): with `retry`, the provider is read
/// again first and the link looked for once more.
fn open_link_path(state: &mut State, path: &str, retry: bool, out: &mut Outbox) {
    let Some(vault) = ready(state) else {
        return;
    };
    match vault.entry(path).map(TreeEntry::is_folder) {
        // A folder's link shows the folder, open, in the drawer.
        Some(true) => {
            if let Some(vault) = state.vault.as_mut() {
                vault.reveal(path);
                vault.expanded.insert(path.to_owned());
            }
            state.drawer_open = state.layout == LayoutClass::Compact;
            remember(state, out);
            return;
        }
        Some(false) => {
            file_opened(state, path, out);
            return;
        }
        None if retry => {
            if let Some(vault) = state.vault.as_mut() {
                vault.link_retry = Some(path.to_owned());
            }
            provider_changed(state, out);
            return;
        }
        None => {}
    }
    let Some(vault) = ready(state) else {
        return;
    };
    let text = strings::format(
        TextId::ToastLinkFileMissing,
        &state.config.locale,
        &[("path", path), ("vault", &vault.name)],
    );
    toasts::push(
        state,
        ToastKind::Error,
        IconId::TriangleAlert,
        text,
        None,
        out,
    );
}

pub fn empty_tree_long_pressed(state: &mut State) {
    if writable(state) {
        state.sheet = Some(Sheet::TreeActions);
    }
}

/// Moves `path` into `folder`, rewriting links.
pub fn row_dropped(state: &mut State, path: &str, folder: &str, out: &mut Outbox) {
    if matches!(state.sheet, Some(Sheet::MoveTo { .. })) {
        state.sheet = None;
    }
    let Some(vault) = ready(state).filter(|vault| vault.writable) else {
        return;
    };
    if path.is_empty()
        || vault.entry(path).is_none()
        || !vault.is_folder(folder)
        || under(folder, path)
        || parent(path) == folder
    {
        return;
    }
    let session = vault.session;
    let op = FileOp::Rename {
        path: path.to_owned(),
        to: join(folder, file_name(path)),
    };
    file_job(state, session, op, out);
}

/// Return in the name sheet.
pub fn sheet_submitted(state: &mut State, text: &str, out: &mut Outbox) {
    let Some(Sheet::Name {
        intent, pending, ..
    }) = state.sheet.as_ref()
    else {
        return;
    };
    if pending.is_some() {
        return;
    }
    let intent = intent.clone();
    let Some(session) = state
        .vault
        .as_ref()
        .filter(|vault| vault.ready && vault.writable)
        .map(|vault| vault.session)
    else {
        state.sheet = None;
        return;
    };
    let name = text.trim();
    let invalid = if name.is_empty() {
        Some(TextId::ErrorNameEmpty)
    } else if valid_name(name) {
        None
    } else {
        Some(TextId::ErrorNameInvalid)
    };
    if let Some(invalid) = invalid {
        if let Some(Sheet::Name { error, .. }) = state.sheet.as_mut() {
            *error = Some(invalid);
        }
        return;
    }
    let op = match intent {
        NameIntent::Create { folder, kind } => {
            let extension = kind.extension();
            let full = if name.to_lowercase().ends_with(extension) {
                name.to_owned()
            } else {
                format!("{name}{extension}")
            };
            FileOp::Create {
                folder,
                name: full,
                kind,
            }
        }
        NameIntent::Rename { path } => {
            if file_name(&path) == name {
                state.sheet = None;
                return;
            }
            let to = join(&parent(&path), name);
            FileOp::Rename { path, to }
        }
    };
    let id = file_job(state, session, op, out);
    if let Some(Sheet::Name { pending, .. }) = state.sheet.as_mut() {
        *pending = Some(id);
    }
}

/// A catalog event: the tree changed on disk. While the vault opens, its first listing may have
/// missed the change: the tree is read again once it is open.
pub fn vault_changed(state: &mut State, session: u64, out: &mut Outbox) {
    let Some(vault) = state
        .vault
        .as_mut()
        .filter(|vault| vault.session == session)
    else {
        return;
    };
    if vault.ready {
        read_tree(state, out);
    } else {
        vault.tree_dirty = true;
    }
}

/// Reads the open vault's tree again: now, or once the read already queued reports back, since
/// that one may have listed a folder before the change.
pub(crate) fn read_tree(state: &mut State, out: &mut Outbox) {
    let Some(vault) = state.vault.as_mut() else {
        return;
    };
    if vault.tree_queued {
        vault.tree_dirty = true;
    } else {
        vault.tree_queued = true;
        out.jobs.push(Job::ReadTree {
            session: vault.session,
        });
    }
}

/// The provider of the open vault changed outside the app: reconcile and read the tree, once at a
/// time. While the vault opens, its first listing may predate the change: it is read again.
pub fn provider_changed(state: &mut State, out: &mut Outbox) {
    let Some(vault) = state.vault.as_mut() else {
        return;
    };
    if !vault.ready {
        vault.tree_dirty = true;
    } else if vault.refresh_queued {
        vault.refresh_dirty = true;
    } else {
        vault.refresh_queued = true;
        out.jobs.push(Job::RefreshTree {
            session: vault.session,
        });
    }
}

/// A provider refresh reported back.
pub fn tree_refreshed(
    state: &mut State,
    session: u64,
    result: Result<Vec<TreeEntry>, String>,
    out: &mut Outbox,
) {
    let Some(vault) = state
        .vault
        .as_mut()
        .filter(|vault| vault.session == session)
    else {
        return;
    };
    vault.refresh_queued = std::mem::take(&mut vault.refresh_dirty);
    if vault.refresh_queued {
        out.jobs.push(Job::RefreshTree { session });
    }
    let retry = vault.link_retry.take();
    if let Ok(entries) = result {
        set_entries(state, entries, out);
        remember(state, out);
    }
    if let Some(path) = retry {
        open_link_path(state, &path, false, out);
    }
}

pub fn tree_read(
    state: &mut State,
    session: u64,
    result: Result<Vec<TreeEntry>, String>,
    out: &mut Outbox,
) {
    let Some(vault) = state
        .vault
        .as_mut()
        .filter(|vault| vault.session == session)
    else {
        return;
    };
    vault.tree_queued = false;
    if std::mem::take(&mut vault.tree_dirty) {
        read_tree(state, out);
    }
    if let Ok(entries) = result {
        set_entries(state, entries, out);
        remember(state, out);
    }
}

/// A fresh tree: what no longer exists goes, and a sheet whose row went closes.
///
/// The note in editing stays while its text is not saved, even when the tree lost it (another
/// app renamed, moved or deleted it): the editor looks for it (`editor::vanished`).
fn set_entries(state: &mut State, entries: Vec<TreeEntry>, out: &mut Outbox) {
    let kept = crate::editor::vanished(state, &entries, out);
    if let Some(vault) = state.vault.as_mut() {
        vault.entries = entries;
        vault.prune();
        if let Some((current, visit)) = kept
            && vault.current.is_none()
        {
            vault.current = Some(current);
            vault.visit = Some(visit);
        }
    }
    sheet_target_gone(state);
}

/// Closes a sheet whose row no longer exists.
fn sheet_target_gone(state: &mut State) {
    let row = match &state.sheet {
        Some(
            Sheet::FileActions { path }
            | Sheet::FolderActions { path }
            | Sheet::MoveTo { path }
            | Sheet::KanbanMove { path }
            | Sheet::NewItem { folder: path }
            | Sheet::Name {
                intent: NameIntent::Rename { path } | NameIntent::Create { folder: path, .. },
                pending: None,
                ..
            },
        ) => Some(path.as_str()),
        Some(
            Sheet::Name {
                pending: Some(_), ..
            }
            | Sheet::TreeActions
            | Sheet::Vaults
            | Sheet::LinkActions { .. }
            | Sheet::TodoFilter
            | Sheet::TodoSort
            | Sheet::TodoTask { .. }
            | Sheet::BaseViews
            | Sheet::NewCard { .. }
            | Sheet::GraphFind { .. },
        )
        | None => None,
    };
    let gone = row.is_some_and(|path| {
        ready(state).is_none_or(|vault| !path.is_empty() && vault.entry(path).is_none())
    });
    if gone {
        state.sheet = None;
    }
}

/// Whether the name sheet shown waits for write `id`.
const fn sheet_waits_for(state: &State, id: u64) -> bool {
    matches!(state.sheet, Some(Sheet::Name { pending: Some(pending), .. }) if pending == id)
}

/// A write reported back. A write that was done is handled whether or not the tree could be read
/// after it: its toast (Undo), the file it opens. A tree that could not be read is read again.
pub fn file_done(
    state: &mut State,
    session: u64,
    id: u64,
    op: &FileOp,
    result: Result<FileDone, FileError>,
    tree: Option<Result<Vec<TreeEntry>, String>>,
    out: &mut Outbox,
) {
    if state.vault.as_ref().map(|vault| vault.session) != Some(session) {
        if let (FileOp::Delete { token, .. }, Ok(_)) = (op, &result) {
            out.jobs.push(Job::ForgetUndo { token: *token });
        }
        return;
    }
    let ours = sheet_waits_for(state, id);
    match result {
        Ok(done) => {
            let shown = file_succeeded(state, session, op, done, ours, out);
            match tree {
                Some(Ok(entries)) => set_entries(state, entries, out),
                Some(Err(_)) | None => read_tree(state, out),
            }
            // Shown once the tree lists it, and once the note in editing is saved.
            if let Some((path, how)) = shown {
                crate::update::show_or_hold(state, &path, how, out);
            }
            // A rename rewrites links, maybe in the note shown.
            if matches!(op, FileOp::Rename { .. }) {
                document::reload(state, out);
            }
            remember(state, out);
        }
        Err(error) => file_failed(state, op, error, ours, out),
    }
    // The note in editing waited for this write: its saves go on, to where it is now.
    crate::editor::moved(state, id, out);
}

/// Whether a file of this kind opens: a folder or a plain file never is current (§11, 14).
#[must_use]
pub const fn openable(kind: FileRowKind) -> bool {
    !matches!(kind, FileRowKind::Folder | FileRowKind::Other)
}

/// What a write that was done means. Returns the file to show once the tree lists it.
fn file_succeeded(
    state: &mut State,
    session: u64,
    op: &FileOp,
    done: FileDone,
    ours: bool,
    out: &mut Outbox,
) -> Option<(String, How)> {
    let locale = state.config.locale.clone();
    if ours {
        state.sheet = None;
    }
    match (op, done) {
        (FileOp::Create { kind, .. }, FileDone::Created { path }) => {
            if let Some(vault) = state.vault.as_mut() {
                vault.reveal(&path);
            }
            // A new file opens, a new note in editing, keyboard up (spec §5.12).
            if *kind != NewKind::Folder {
                return Some((path, How::Created));
            }
        }
        (FileOp::Rename { path, to }, FileDone::Renamed { links, complete }) => {
            crate::editor::renamed(state, path, to);
            if let Some(vault) = state.vault.as_mut() {
                vault.rewrite(path, to);
                vault.reveal(to);
                // Renamed to a plain file (`.txt`): it no longer opens.
                if vault
                    .current
                    .as_deref()
                    .is_some_and(|current| !openable(kind_of(Path::new(current))))
                {
                    vault.drop_current();
                }
            }
            if !complete {
                let text = strings::text(TextId::ToastLinksIncomplete, &locale).to_owned();
                toasts::push(
                    state,
                    ToastKind::Warning,
                    IconId::TriangleAlert,
                    text,
                    None,
                    out,
                );
            } else if links > 0 {
                let count = links.to_string();
                let text = strings::format(TextId::ToastRenamed, &locale, &[("count", &count)]);
                toasts::push(state, ToastKind::Success, IconId::Pen, text, None, out);
            }
        }
        (FileOp::Delete { path, token }, FileDone::Deleted) => {
            // The current file, the item or one inside it, is current again after Undo.
            let current = match state.vault.as_mut() {
                Some(vault)
                    if vault
                        .current
                        .as_deref()
                        .is_some_and(|current| under(current, path)) =>
                {
                    vault.drop_current()
                }
                _ => None,
            };
            if let Some(vault) = state.vault.as_mut() {
                vault
                    .history
                    .map(|step| (!under(step, path)).then(|| step.to_owned()));
                vault.recent_files.retain(|recent| !under(recent, path));
            }
            let text = strings::format(TextId::ToastDeleted, &locale, &[("name", file_name(path))]);
            let undo = UndoRef {
                session,
                token: *token,
                path: path.clone(),
                current,
            };
            toasts::push(state, ToastKind::Info, IconId::Trash, text, Some(undo), out);
        }
        (FileOp::Restore { path, current, .. }, FileDone::Restored) => {
            if let Some(vault) = state.vault.as_mut() {
                vault.reveal(path);
            }
            if let Some(current) = current {
                return Some((current.clone(), How::Restore(None)));
            }
        }
        _ => {}
    }
    None
}

fn file_failed(state: &mut State, op: &FileOp, error: FileError, ours: bool, out: &mut Outbox) {
    let locale = state.config.locale.clone();
    if ours {
        let inline = match (&error, op) {
            (FileError::NameTaken, FileOp::Create { .. } | FileOp::Rename { .. }) => {
                Some(TextId::ErrorNameTaken)
            }
            (FileError::Invalid, FileOp::Create { .. } | FileOp::Rename { .. }) => {
                Some(TextId::ErrorNameInvalid)
            }
            _ => None,
        };
        if let Some(Sheet::Name {
            error: shown,
            pending,
            ..
        }) = state.sheet.as_mut()
            && inline.is_some()
        {
            *shown = inline;
            *pending = None;
            return;
        }
        state.sheet = None;
    }
    let reason = match error {
        FileError::NameTaken => strings::text(TextId::ErrorNameTaken, &locale).to_owned(),
        FileError::Invalid => strings::text(TextId::ErrorNameInvalid, &locale).to_owned(),
        FileError::Failed { reason } => reason,
    };
    let text = strings::format(TextId::ToastFailed, &locale, &[("reason", &reason)]);
    toasts::push(
        state,
        ToastKind::Error,
        IconId::TriangleAlert,
        text,
        None,
        out,
    );
}

pub(crate) const fn row_icon(kind: FileRowKind, expanded: bool) -> IconId {
    match kind {
        FileRowKind::Folder if expanded => IconId::FolderOpen,
        FileRowKind::Folder => IconId::Folder,
        FileRowKind::Note => IconId::Note,
        FileRowKind::Todo => IconId::Todo,
        FileRowKind::Base => IconId::Base,
        FileRowKind::Image => IconId::Image,
        FileRowKind::Other => IconId::File,
    }
}

/// The switcher's recent vault rows, `current` checked.
fn recent_rows(state: &State, current: Option<&str>) -> Vec<VaultRow> {
    #[cfg(feature = "parity-walk")]
    let walk = state.walk_row.then(|| RecentVault {
        grant: crate::vault::WALK_GRANT.to_owned(),
        name: strings::text(TextId::CommandVaultDocumentation, &state.config.locale).to_owned(),
        root: None,
    });
    #[cfg(not(feature = "parity-walk"))]
    let walk: Option<RecentVault> = None;
    walk.iter()
        .chain(
            state
                .prefs
                .as_ref()
                .map_or_default(|prefs| prefs.recent_vaults.as_slice()),
        )
        .map(|recent| VaultRow {
            grant: recent.grant.clone(),
            name: recent.name.clone(),
            current: current == Some(recent.grant.as_str()),
            stale: state.stale.contains(&recent.grant),
        })
        .collect()
}

/// The rows a shell shows: every entry whose folders above are all expanded.
#[must_use]
pub fn visible_rows(vault: &OpenVault) -> Vec<FileRow> {
    let mut rows = Vec::new();
    let mut collapsed_at: Option<u32> = None;
    for entry in &vault.entries {
        if let Some(depth) = collapsed_at {
            if entry.depth > depth {
                continue;
            }
            collapsed_at = None;
        }
        let expanded = entry.is_folder() && vault.expanded.contains(&entry.path);
        if entry.is_folder() && !expanded {
            collapsed_at = Some(entry.depth);
        }
        rows.push(FileRow {
            path: entry.path.clone(),
            name: entry.name.clone(),
            kind: entry.kind,
            icon: row_icon(entry.kind, expanded),
            depth: entry.depth,
            expanded,
            selected: vault.current.as_deref() == Some(entry.path.as_str()),
        });
    }
    rows
}

#[must_use]
pub fn sidebar_view(state: &State) -> SidebarView {
    let locale = &state.config.locale;
    let vault = state.vault.as_ref();
    let rows = vault.map_or_default(visible_rows);
    let ready = vault.is_some_and(|vault| vault.ready);
    SidebarView {
        vault_name: vault.map_or_default(|vault| vault.name.clone()),
        read_only: vault
            .filter(|vault| vault.ready && !vault.writable)
            .map(|_| strings::text(TextId::SidebarReadOnly, locale).to_owned()),
        loading: vault.is_some() && !ready,
        header: surface(state, ScreenId::Sidebar, SurfaceId::SidebarHeader),
        empty_hint: (ready && rows.is_empty())
            .then(|| strings::text(TextId::SidebarEmpty, locale).to_owned()),
        rows,
        row_long_press: strings::text(TextId::LongPressRowActions, locale).to_owned(),
        toolbar: surface(state, ScreenId::Sidebar, SurfaceId::SidebarToolbar),
        file_actions: surface(state, ScreenId::Sidebar, SurfaceId::FileActions),
    }
}

#[must_use]
pub fn route(state: &State) -> ShellRoute {
    if state.vault.is_some() {
        ShellRoute::Vault
    } else {
        ShellRoute::NoVault {
            title: strings::text(TextId::ScreenNoVaultTitle, &state.config.locale).to_owned(),
            actions: surface(state, ScreenId::NoVault, SurfaceId::NoVault),
        }
    }
}

#[must_use]
pub fn sheet_view(state: &State) -> Option<SheetView> {
    let sheet = state.sheet.as_ref()?;
    let vault = state.vault.as_ref();
    let locale = &state.config.locale;
    Some(match sheet {
        Sheet::FileActions { path } | Sheet::FolderActions { path } => {
            let entry = vault.and_then(|vault| vault.entry(path));
            SheetView::Actions {
                title: entry.map(|entry| entry.name.clone()),
                icon: entry.map(|entry| row_icon(entry.kind, false)),
                actions: surface(state, ScreenId::Sidebar, sheet.surface()?),
            }
        }
        Sheet::LinkActions { text, .. } => SheetView::Actions {
            title: Some(text.clone()),
            icon: Some(IconId::Link),
            actions: surface(state, ScreenId::NoteReading, SurfaceId::LinkActions),
        },
        Sheet::TreeActions | Sheet::NewItem { .. } => SheetView::Actions {
            title: None,
            icon: None,
            actions: surface(state, ScreenId::Sidebar, sheet.surface()?),
        },
        Sheet::TodoFilter | Sheet::TodoSort | Sheet::TodoTask { .. } => {
            return crate::todo::sheet_view(state, sheet);
        }
        Sheet::BaseViews
        | Sheet::KanbanMove { .. }
        | Sheet::NewCard { .. }
        | Sheet::GraphFind { .. } => {
            return crate::base::sheet_view(state, sheet);
        }
        Sheet::Vaults => {
            let rows = recent_rows(state, vault.and_then(|vault| vault.target.row_grant()));
            SheetView::Vaults {
                rows,
                row_actions: surface(state, ScreenId::Sidebar, SurfaceId::VaultRow),
                actions: surface(state, ScreenId::Sidebar, SurfaceId::VaultSwitcher),
            }
        }
        Sheet::Name {
            intent,
            initial,
            error,
            ..
        } => {
            let (title, selected) = match intent {
                NameIntent::Create { kind, .. } => {
                    let command = match kind {
                        NewKind::Note => CommandId::FileNewNote,
                        NewKind::Todo => CommandId::FileNewTodo,
                        NewKind::Base => CommandId::FileNewBase,
                        NewKind::Folder => CommandId::FileNewFolder,
                    };
                    (command.spec().label, initial.as_str())
                }
                NameIntent::Rename { path } => {
                    let folder = vault.is_some_and(|vault| vault.is_folder(path));
                    // The base name is selected, without the extension.
                    let stem = match initial.rsplit_once('.') {
                        Some((stem, _)) if !folder && !stem.is_empty() => stem,
                        _ => initial.as_str(),
                    };
                    (TextId::CommandFileRename, stem)
                }
            };
            SheetView::Name {
                title: strings::text(title, locale).to_owned(),
                text: initial.clone(),
                selection_start: 0,
                selection_end: utf16(selected),
                error: error.map(|error| strings::text(error, locale).to_owned()),
            }
        }
        Sheet::MoveTo { path } => {
            let mut folders = vec![FolderChoice {
                path: String::new(),
                name: vault.map_or_default(|vault| vault.name.clone()),
                depth: 0,
                enabled: !parent(path).is_empty(),
            }];
            folders.extend(
                vault
                    .map_or_default(|vault| vault.entries.as_slice())
                    .iter()
                    .filter(|entry| entry.is_folder())
                    .map(|entry| FolderChoice {
                        path: entry.path.clone(),
                        name: entry.name.clone(),
                        depth: entry.depth.saturating_add(1),
                        enabled: entry.path != parent(path) && !under(&entry.path, path),
                    }),
            );
            SheetView::MoveTo {
                title: strings::text(TextId::CommandFileMove, locale).to_owned(),
                path: path.clone(),
                folders,
            }
        }
    })
}

/// A file's actions where it shows outside the tree (a kanban card's sheet), filtered as its
/// action sheet is. An item is sent as `RowCommand` with the file's path.
#[must_use]
pub fn file_actions(state: &State) -> SurfaceView {
    surface(state, ScreenId::Sidebar, SurfaceId::FileActions)
}
