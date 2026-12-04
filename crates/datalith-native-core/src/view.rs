//! The records the shells receive and send (architecture §2.2–2.5).
//!
//! Every view-model record holds plain values only, so `UniFFI` generates them as Swift structs
//! that are `Equatable` and `Hashable` and as Kotlin data classes (§4.1). Each slice grows with
//! its milestone: F4 only carries what the runtime itself decides.

use serde::{Deserialize, Serialize};

use crate::IconId;
use crate::catalog::{CommandId, SettingId, SurfaceView};
use crate::editor::KeyboardBarView;
use crate::reader::ReaderView;
use crate::search::SearchView;

/// The host the core runs in. Read in one place only, to derive capabilities (§12.6).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum PlatformKind {
    Ios,
    Android,
}

/// The width class of the window: the core knows this and nothing in points or pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum LayoutClass {
    #[default]
    Compact,
    Wide,
}

/// What the shell knows at launch.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct AppConfig {
    /// `prefs.json` and the editor's drafts: user data, never purged by the OS. On iOS, the App
    /// Group container; on Android, under `filesDir`.
    pub data_dir: String,
    /// The catalog and the search index: rebuilt when the OS purges it. Drafts an earlier build
    /// left in its `drafts` folder move to `data_dir` at launch.
    pub cache_dir: String,
    pub platform: PlatformKind,
    pub layout: LayoutClass,
    pub system_dark: bool,
    /// BCP 47, from the OS; picks the string table (§12.5).
    pub locale: String,
}

/// Every user intent and system event a shell reports (§2.4). Slices add their variants.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum Action {
    AppStarted,
    AppPaused,
    AppResumed,
    LayoutChanged {
        class: LayoutClass,
    },
    SystemAppearanceChanged {
        dark: bool,
    },
    /// The Android Back button or gesture (capability `SystemBack`; ignored on iOS). In order: close
    /// the sheet, search or drawer; leave editing; go back in history; leave the app.
    SystemBack,
    /// Escape on a hardware keyboard: closes the sheet, search or drawer, or leaves editing. Never
    /// leaves the app.
    Dismiss,
    /// The open vault's document provider reported a change made outside the app (Android SAF
    /// content observers; a provider vault has no file watcher). The core reconciles the index and
    /// reads the tree again; changes reported while that runs are coalesced into one more pass.
    ProviderChanged,
    /// Any catalog `Item` the user triggered: a bar, a toolbar, a sheet row (§12.2).
    Command {
        id: CommandId,
    },
    /// A long press on a catalog `Item`. On New note it offers the other new items.
    CommandLongPressed {
        id: CommandId,
    },
    /// The drawer gesture settled (compact layouts); opening is refused when `drawer_swipe` is off.
    DrawerSettled {
        open: bool,
    },
    /// The search pull settled; opening is refused when `search_pull` is off.
    SearchSettled {
        open: bool,
    },
    /// The sheet was swiped away or its scrim tapped.
    SheetDismissed,
    /// Return in the name sheet's field, with its text.
    SheetSubmit {
        text: String,
    },
    ToastAction {
        id: u64,
    },
    /// Swiped away.
    ToastDismissed {
        id: u64,
    },
    /// Accessibility focus is on the toast: its timer waits while `held`.
    ToastHeld {
        id: u64,
        held: bool,
    },
    /// The folder picker returned a grant the shell persisted, and the folder's name.
    VaultPicked {
        grant: String,
        name: String,
    },
    /// A recent vault row of the vault switcher.
    VaultSelected {
        grant: String,
    },
    /// An item of a recent vault row's `row_actions` (Remove), on the row of `grant`.
    VaultRowCommand {
        grant: String,
        id: CommandId,
    },
    /// A folder row's disclosure: expands or collapses it.
    FolderToggled {
        path: String,
    },
    /// A tap on a tree row: opens the file in a new visit and clears ← → (§11, decision 1). A
    /// folder toggles; a plain file gives its action sheet.
    FileOpened {
        path: String,
    },
    /// The text of the search field changed. Ignored while search is closed.
    SearchQueryChanged {
        query: String,
    },
    /// A search result: search closes and the file opens in a new trail (§11, decision 1).
    SearchHitOpened {
        path: String,
    },
    /// A recent file of the empty search: as `SearchHitOpened`.
    RecentOpened {
        path: String,
    },
    /// A long press on a tree row: its action sheet.
    RowLongPressed {
        path: String,
    },
    /// A long press on the tree's empty space: the new items, at the root.
    EmptyTreeLongPressed,
    /// Moves `path` into `folder` (`""` is the root): a drop on a folder row, or a row of the
    /// Move to… sheet.
    RowDropped {
        path: String,
        folder: String,
    },
    /// An item of `SidebarView::file_actions` on a file shown outside the tree (a kanban card's
    /// long press): acts on `path` as the file's own action sheet would.
    RowCommand {
        path: String,
        id: CommandId,
    },
    /// An incoming link (a `datalith://open` URL, a file another app shows with Datalith): opens
    /// `path` in `vault`, opening the vault first. Waits for the preferences at launch. A vault or
    /// file it cannot find gives a toast, whose action asks for the folder.
    OpenLink {
        vault: LinkVault,
        path: String,
    },
    /// A `datalith://` URL the app was opened with (capability `DeepLink`): the core parses it
    /// with the desktop's rules and opens what it names, as `OpenLink`; a URL it cannot read
    /// gives a toast.
    DeepLink {
        url: String,
    },
    /// An `App` shortcut of `ShellView::shortcuts` (capability `Shortcuts`).
    Shortcut {
        id: crate::shortcuts::ShortcutId,
    },
    /// A row's title, a card or a graph node of the shown Base: `path` opens as a followed link,
    /// so ← comes back to the Base. Ignored unless a Base is shown.
    BaseRowOpened {
        path: String,
    },
    /// A view of the Views sheet: the Base shows it, and shows it again next time.
    BaseViewSelected {
        name: String,
    },
    /// The next view of the Base, or the previous one, wrapping around (⌘⌥→ ⌘⌥←).
    BaseViewStep {
        forward: bool,
    },
    /// A long press on a row or a card: the file's action sheet (§11, decision 13); on a kanban
    /// card, the columns it can move to as well.
    BaseRowLongPressed {
        path: String,
    },
    /// A tap on a cell (`BaseCellView::editable`): a boolean toggles, any other value is edited in
    /// place (`BaseView::cell`).
    BaseCellTapped {
        row: String,
        column: String,
    },
    /// Return in the cell's field, or the field lost focus: the text is checked and written.
    BaseCellCommitted {
        text: String,
    },
    /// Escape: the cell's editor closes, nothing written.
    BaseCellCancelled,
    /// A card dropped on a column, or a row of its Move to… sheet: `column` is the column's key.
    KanbanCardMoved {
        row: String,
        column: String,
    },
    /// The board's column the shell shows settled: New card creates there.
    KanbanColumnShown {
        column: String,
    },
    /// The graph's Find field changed.
    GraphFindQueryChanged {
        query: String,
    },
    /// A row of the graph's Find: the graph selects the node and flies to it (or, for a node's
    /// neighbours, its note opens).
    GraphFindChosen {
        path: String,
    },
    /// A screen reader's Find neighbors on a graph node: the Find sheet with its neighbours.
    GraphNeighboursShown {
        path: String,
    },
    /// A tap on the note in reading (spec §5.13), where the shell's text layout put it: `block` and
    /// `span` are the row ids of `ReaderView`, `source_offset` the UTF-16 offset in the note's
    /// source under the finger, `count` 1 or 2. One tap follows a link and does nothing else; two
    /// taps edit with the caret at `source_offset`, in a writable vault.
    ReaderTapped {
        block: u32,
        span: Option<u32>,
        source_offset: u32,
        count: u32,
    },
    /// A long press on the note in reading, reported like `ReaderTapped`: `span` the span under
    /// the finger, if the shell knows it, `source_offset` the UTF-16 offset there. On a link the
    /// core opens its sheet (Open, Copy link). A shell reports the long presses on spans whose
    /// role is a link and leaves the others to its text selection; the core ignores any other.
    ReaderLongPressed {
        block: u32,
        span: Option<u32>,
        source_offset: u32,
    },
    /// A tap on a task's checkbox in reading: toggles it in the file, in a writable vault.
    ReaderCheckboxTapped {
        block: u32,
    },
    /// A tap on the properties card: `value` is the value under the finger, if any. One tap
    /// follows a link value; two taps edit at the property's line, in a writable vault.
    PropertyTapped {
        property: u32,
        value: Option<u32>,
        count: u32,
    },
    /// ✓: the same toggle as Read, back to reading once the text is saved (spec §5.13). The
    /// keyboard bar's ✓ goes to `EditorSession::command`, which sends this.
    EditorKeyboardDone,
    /// The add field's Return, with its text: a task at the end of the list.
    TodoAdded {
        text: String,
    },
    /// A task's checkbox.
    TodoToggled {
        id: u32,
    },
    /// A tap on a task: its sheet.
    TodoOpened {
        id: u32,
    },
    /// A parent's disclosure: collapses or expands its subtasks.
    TodoCollapsed {
        id: u32,
    },
    /// A `+project` or `@context` pill: the list shows only the tasks that carry it.
    TodoTagTapped {
        tag: String,
    },
    /// The text of the "Search tasks…" field changed.
    TodoQueryChanged {
        query: String,
    },
    /// A filter chip: clears that filter (`TodoChip::key`).
    TodoChipCleared {
        key: String,
    },
    /// A field of the task sheet.
    TodoTaskEdited {
        edit: crate::todo::TodoEdit,
    },
    /// Any setting of the schema (§12.4): `value` is a choice's key. A value the schema does not
    /// offer changes nothing.
    SettingSet {
        id: SettingId,
        value: String,
    },
    /// A settings row opened its page.
    SettingsPagePushed {
        page: crate::catalog::SettingsPageId,
    },
    /// The top settings page closed (the back button, an edge swipe).
    SettingsPopped,
    /// A gallery card: the variant takes its slot (light or dark).
    ThemeVariantApplied {
        variant: String,
    },
    /// The theme file the system picker gave (`Effect::PickThemeFile`).
    ThemeFilePicked {
        name: String,
        bytes: Vec<u8>,
    },
    /// An imported family is removed.
    ThemeRemoved {
        family: String,
    },
    /// Puts the core in a state of the parity walk (§12.7), by its key in `parity_walk()`. Debug
    /// builds only: the walk tests dispatch it, never the app.
    #[cfg(feature = "parity-walk")]
    ParityShow {
        step: String,
    },
}

/// The vault an incoming link names, as far as the shell could resolve it: only the shell holds
/// grants, so it matches the folders it can open; the core settles the rest.
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum LinkVault {
    /// A folder the shell holds a grant to.
    Folder { grant: String, name: String },
    /// The bundled documentation.
    Documentation,
    /// The vault the link names, matching no folder the shell holds: the documentation's name, a
    /// recent vault's, or a vault that is not on this device.
    Named { name: String },
    /// A file that lies in no vault the app knows.
    Unresolved,
}

listed_enum! {
/// What the content area holds (a closed kind).
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum ShellRoute {
    /// No vault is open: the first run. `title` is the screen's title; `actions` its surface.
    NoVault {
        title: String,
        actions: SurfaceView,
    },
    /// A vault is open (or opening): the sidebar, and the content `DocumentView` describes.
    #[default]
    Vault,
}
}

/// Navigation chrome (§2.3): route, drawer, search, the sheet, the toasts and the gesture gates.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, uniffi::Record)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent flags the shells read"
)]
pub struct ShellView {
    pub layout: LayoutClass,
    /// True from launch until the preferences are read, after `AppStarted`. Shells must not rely
    /// on ever seeing `true` (§2.3, §6): on a fast read the first full `Update` already says
    /// `false`, so a launch screen keyed on it may never show.
    pub loading: bool,
    pub route: ShellRoute,
    /// The drawer is open (compact layouts only: on wide layouts the sidebar is docked).
    pub drawer_open: bool,
    pub search_open: bool,
    /// The one sheet shown, if any.
    pub sheet: Option<SheetView>,
    /// Oldest first, at most 3.
    pub toasts: Vec<Toast>,
    /// A one-finger swipe right may open the drawer now.
    pub drawer_swipe: bool,
    /// A pull down at the top of the content may reveal search now.
    pub search_pull: bool,
    /// The open vault's session, once it is open: the generation `App::legacy_ios_vault` and
    /// `App::legacy_android_vault` take, so an old screen only ever gets the vault this view shows.
    /// A new number each time a vault opens, the same vault again included.
    pub vault_session: Option<u64>,
    /// Wide layouts: the docked sidebar is hidden (the content bar's sidebar toggle).
    pub sidebar_hidden: bool,
    /// The pages of Settings open, the root first; empty when Settings is closed. The shell
    /// reports a page it pushes (`SettingsPagePushed`) or pops (`SettingsPopped`).
    pub settings: Vec<crate::catalog::SettingsPageId>,
    /// The window's shortcuts that do something now (`Action::Shortcut`); a key not listed goes
    /// on to the focused control.
    pub shortcuts: Vec<crate::shortcuts::Shortcut>,
}

listed_enum! {
/// A sheet, drawn natively (a closed kind). Text typed in a sheet stays in the native field and
/// comes back in `SheetSubmit`; a validation error comes back in the next `SheetView`.
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum SheetView {
    /// Rows of direct actions: a tree row's, the tree's empty space's, or New note's long press.
    /// `title` and `icon` head it (the item's name and kind); `actions` holds the rows.
    Actions {
        title: Option<String>,
        icon: Option<IconId>,
        actions: SurfaceView,
    },
    /// One name field, keyboard up. `selection_start` and `selection_end` are UTF-16 offsets into
    /// `text`, the part to select; `error` is shown under the field.
    Name {
        title: String,
        text: String,
        selection_start: u32,
        selection_end: u32,
        error: Option<String>,
    },
    /// The folders an item can move to, the vault root first. A tap sends `RowDropped`.
    MoveTo {
        title: String,
        path: String,
        folders: Vec<FolderChoice>,
    },
    /// The vault switcher: the recent vaults, then `actions` (the documentation, Open folder…).
    /// `row_actions` are each recent row's actions (Remove): iOS draws them as the row's swipe
    /// actions, Android as its long-press menu; an item is sent as `VaultRowCommand` with the
    /// row's grant.
    Vaults {
        rows: Vec<VaultRow>,
        row_actions: SurfaceView,
        actions: SurfaceView,
    },
    /// The todo list's Filter: its choices are `actions`, the one shown marked.
    TodoFilter {
        title: String,
        actions: SurfaceView,
    },
    /// The todo list's Sort: the orders, then ascending or descending, the ones shown marked.
    TodoSort {
        title: String,
        actions: SurfaceView,
    },
    /// A task's sheet.
    TodoTask {
        task: crate::todo::TodoTaskView,
    },
    /// The graph's Find: a field (`query`, sent as typed with `GraphFindQueryChanged`) over
    /// the nodes that match. A tap sends `GraphFindChosen`. `empty` when none does.
    GraphFind {
        title: String,
        query: String,
        rows: Vec<GraphFindRow>,
        empty: Option<String>,
    },
    /// The views of the Base shown: a tap sends `BaseViewSelected`.
    BaseViews {
        title: String,
        views: Vec<crate::base::BaseViewChoice>,
    },
    /// A kanban card's long press: the columns it can move to (`KanbanCardMoved`), under
    /// `move_title`, then the card file's actions, sent as `RowCommand` with `path`.
    KanbanMove {
        title: String,
        path: String,
        move_title: String,
        columns: Vec<crate::base::KanbanChoice>,
        actions: SurfaceView,
    },
}
}

/// A row of the graph's Find.
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Record)]
pub struct GraphFindRow {
    /// Vault-relative: the row id.
    pub path: String,
    pub label: String,
}

/// A destination of the Move to… sheet.
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Record)]
pub struct FolderChoice {
    /// Vault-relative; `""` is the root.
    pub path: String,
    pub name: String,
    pub depth: u32,
    /// The item's own folder, the item itself and its subfolders are greyed.
    pub enabled: bool,
}

/// A recent vault of the vault switcher.
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Record)]
pub struct VaultRow {
    /// The shell's opaque grant: the row id, sent back in `VaultSelected` and `VaultRowCommand`.
    pub grant: String,
    pub name: String,
    /// The open vault: drawn checked.
    pub current: bool,
    /// The grant failed last time: drawn muted; selecting it asks for the folder again.
    pub stale: bool,
}

listed_enum! {
/// The tone of a toast (a closed kind): its tint.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum ToastKind {
    #[default]
    Info,
    Success,
    Warning,
    Error,
}
}

/// A toast (§11: a stack of 3; 5 s, or 8 s with an action or an error). The core times it.
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Record)]
pub struct Toast {
    pub id: u64,
    pub kind: ToastKind,
    pub icon: IconId,
    pub text: String,
    /// The label of its action ("Undo"), sent as `ToastAction`.
    pub action: Option<String>,
}

/// What a tree row is. Not a closed kind: the row's `icon` already says it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, uniffi::Enum)]
pub enum FileRowKind {
    Folder,
    Note,
    Todo,
    Base,
    Image,
    /// Listed, never opened: a tap gives its action sheet (§11, decision 14).
    Other,
}

/// A visible row of the tree.
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Record)]
pub struct FileRow {
    /// Vault-relative: the row id.
    pub path: String,
    /// In full, extension included, as on the desktop.
    pub name: String,
    pub kind: FileRowKind,
    pub icon: IconId,
    pub depth: u32,
    pub expanded: bool,
    /// The current file.
    pub selected: bool,
}

/// The sidebar (§2.3).
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Record)]
pub struct SidebarView {
    /// The screen's title.
    pub vault_name: String,
    /// The chip beside the name of a read-only vault.
    pub read_only: Option<String>,
    /// The vault is being opened.
    pub loading: bool,
    /// Beside the name: the vault switcher.
    pub header: SurfaceView,
    pub rows: Vec<FileRow>,
    /// The name of a row's long press (its action sheet), for the `VoiceOver` and `TalkBack`
    /// action that does the same.
    pub row_long_press: String,
    /// Shown instead of rows in an empty vault.
    pub empty_hint: Option<String>,
    pub toolbar: SurfaceView,
    /// A file's actions where the file shows outside the tree (a kanban card's long press, beside
    /// the board's own actions), filtered as the file's action sheet is. An item is sent as
    /// `RowCommand` with the file's path.
    pub file_actions: SurfaceView,
}

pub use crate::settings::{SettingsView, ThemeView};

/// The health of `prefs.json`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum PrefsStatus {
    #[default]
    Ok,
    /// The file exists but cannot be read (damaged, from a newer build, or an IO error). It is
    /// left untouched and nothing is written for the rest of the session: the app runs on
    /// defaults in memory until a recovery or a migration deals with the file.
    Unreadable { reason: String },
    /// The last write failed; the next change or pause tries again.
    WriteFailed { reason: String },
}

/// The app's lifecycle as the shell needs it (§6).
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, uniffi::Record)]
pub struct LifecycleView {
    /// How many `AppPaused` the core handled whose writes are done (written or failed). It rises
    /// in an `Update` after each pause, even when there was nothing to write, so a shell that
    /// counts the pauses it dispatched holds its background-task assertion until this reaches
    /// its count.
    pub pauses_settled: u64,
    pub prefs: PrefsStatus,
}

/// A sparse snapshot: a slice is `Some` only when it changed since the last update delivered.
/// The first update, sent once `AppStarted` was handled, and `App::snapshot` fill every slice.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, uniffi::Record)]
pub struct Update {
    pub shell: Option<ShellView>,
    pub sidebar: Option<SidebarView>,
    pub document: Option<DocumentView>,
    pub bars: Option<BarsView>,
    pub keyboard: Option<KeyboardBarView>,
    pub search: Option<SearchView>,
    pub settings: Option<SettingsView>,
    pub theme: Option<ThemeView>,
    pub lifecycle: Option<LifecycleView>,
}

impl Update {
    /// Whether no slice changed.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.shell.is_none()
            && self.sidebar.is_none()
            && self.document.is_none()
            && self.bars.is_none()
            && self.keyboard.is_none()
            && self.search.is_none()
            && self.settings.is_none()
            && self.theme.is_none()
            && self.lifecycle.is_none()
    }

    /// Lays `newer` over `self`, slice by slice, as a shell's store does.
    pub fn apply(&mut self, newer: Self) {
        let Self {
            shell,
            sidebar,
            document,
            bars,
            keyboard,
            search,
            settings,
            theme,
            lifecycle,
        } = newer;
        if shell.is_some() {
            self.shell = shell;
        }
        if sidebar.is_some() {
            self.sidebar = sidebar;
        }
        if document.is_some() {
            self.document = document;
        }
        if bars.is_some() {
            self.bars = bars;
        }
        if keyboard.is_some() {
            self.keyboard = keyboard;
        }
        if search.is_some() {
            self.search = search;
        }
        if settings.is_some() {
            self.settings = settings;
        }
        if theme.is_some() {
            self.theme = theme;
        }
        if lifecycle.is_some() {
            self.lifecycle = lifecycle;
        }
    }
}

listed_enum! {
/// What only the host UI can do (§2.5). The core never waits for an effect; an answer comes back
/// as an action. A closed kind: each shell routes every variant in its `Parity/Effect` file.
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum Effect {
    /// The system folder picker; answered by a vault pick.
    PickFolder,
    /// The system file picker for a theme file; answered with its bytes.
    PickThemeFile,
    /// The system share sheet. `file` is vault-relative: the shell shares that file of the open
    /// vault (a note as its text too); `title` names it.
    Share {
        title: String,
        text: String,
        file: Option<String>,
    },
    CopyText {
        text: String,
    },
    OpenUrl {
        url: String,
        in_app: bool,
    },
    FocusEditor {
        keyboard: bool,
    },
    DismissKeyboard,
    /// A `VoiceOver` or `TalkBack` announcement.
    Announce {
        text: String,
    },
    /// An item was renamed or moved from `from` to `to`, or deleted (`to` is `None`); what was
    /// under a folder went with it. The core rewrites ← → and the recent files itself. Sent before the update that
    /// shows it.
    PathChanged {
        from: String,
        to: Option<String>,
    },
    /// Android `moveTaskToBack(true)`; unused on iOS.
    LeaveApp,
}
}

/// Where the shell left a visit: scroll offsets, list anchors, a page, a camera.
///
/// In the shell's own encoding: the core keeps it with the visit and in ← →, and hands it back in
/// `DocumentView::restore`, never reading it (§11, decision 3). Set with `App::set_viewport`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize, uniffi::Record)]
pub struct ViewPosition {
    pub encoded: String,
}

/// The editor's start, once per `generation` (architecture §2.7, rule 2): the shell loads `text`
/// into its editor when `generation` is new, and never again for the same one.
///
/// From then on the shell reports every change to `App::editor()`, the `EditorSession` of this generation.
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Record)]
pub struct EditorStart {
    pub generation: u64,
    pub text: String,
    /// The caret, as a UTF-16 offset into `text`: where a double tap landed. `None`: wherever
    /// the shell's editor puts it.
    pub caret: Option<u32>,
    /// Focus the editor and raise the keyboard (a double tap, Edit, a new note); otherwise the
    /// keyboard stays down (a note opened in editing by the open-mode setting).
    pub focus: bool,
    /// What a screen reader calls the text field.
    pub label: String,
}

listed_enum! {
/// What the content shows (a closed kind): each shell's document host draws every variant.
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum DocumentBody {
    /// No file is open. `hint` points to the sidebar, for the first three launches.
    Empty { hint: Option<String> },
    /// The file is being read.
    Loading,
    NoteReading { reader: ReaderView },
    NoteEditing { editor: EditorStart },
    /// A todo.txt list.
    Todo { todo: crate::todo::TodoView },
    /// A Base's view.
    Base { base: crate::base::BaseView },
    /// A Base's YAML definition in editing, through `App::editor()` as a note: no Markdown keys,
    /// no syntax tint.
    BaseDefinition { editor: EditorStart },
    /// An image: `DocumentView::path`'s bytes, through `App::file_bytes`. `unavailable` shows
    /// when they are no image.
    Image { unavailable: String },
    /// The file could not be read: `text` says why.
    Unavailable { text: String },
}
}

/// The content (§2.3). Not sent on keystrokes.
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Record)]
pub struct DocumentView {
    /// A new number each time a file is shown (opened, a link followed, ← →, a vault reopened),
    /// 0 when none is: a shell shows `body` afresh when it changes, at `restore`, and reports
    /// its position for this visit with `App::set_viewport`.
    pub visit: u64,
    /// The file, vault-relative.
    pub path: Option<String>,
    /// The screen's title: the file's name without its extension, or the vault's name.
    pub title: String,
    /// The folder the file is in, when it is not the root.
    pub caption: Option<String>,
    /// The chip of a read-only vault.
    pub read_only: Option<String>,
    pub body: DocumentBody,
    /// Where to put the view when this visit is first shown: where it was left (← →, a vault
    /// reopened); `None`, the top.
    pub restore: Option<ViewPosition>,
}

/// The content's bottom bar (§2.3; spec §5.12, §5.13; iOS §4.11, §4.12).
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Record)]
pub struct BarsView {
    /// ← → first, then the content's actions.
    pub bar: SurfaceView,
    /// False with no vault, and while editing with the keyboard up: the keyboard bar replaces it.
    pub visible: bool,
}
