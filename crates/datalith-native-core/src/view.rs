//! The records the shells receive and send (architecture §2.2–2.5).
//!
//! Every view-model record holds plain values only, so `UniFFI` generates them as Swift structs
//! that are `Equatable` and `Hashable` and as Kotlin data classes (§4.1). Each slice grows with
//! its milestone: F4 only carries what the runtime itself decides.

use crate::IconId;
use crate::catalog::{CommandId, SurfaceView};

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
    /// `prefs.json` and drafts. On iOS, the App Group container.
    pub data_dir: String,
    /// The catalog and the search index.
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
    /// A tap on a tree row: opens the file, with no history (§11, decision 1). The shell shows it
    /// when `ShellView::open_requests` rises, even if it was the current file already.
    FileOpened {
        path: String,
    },
    /// The shell showed `path` on its own (a followed link, ← →, a search hit): the core makes it
    /// the current file without asking the shell to open it again. A file the core does not open
    /// (a folder, a plain file) changes nothing.
    FileShown {
        path: String,
    },
    /// Whether the shell holds document text it has not saved yet (an edit before its autosave,
    /// or one whose save failed). While it does, leaving the vault waits for the shell to save.
    DocumentUnsaved {
        unsaved: bool,
    },
    /// The answer to `Effect::FlushDocument`: the shell saved its text (`saved`), or could not
    /// and keeps it. Only then does the vault switch that asked go on; a failure cancels it.
    DocumentFlushed {
        saved: bool,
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
    /// A vault is open (or opening): the sidebar and the content. S2C adds the document.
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
    /// The current file, vault-relative: what the content shows, whether or not its row is
    /// visible in the tree (a folder above it may be collapsed).
    pub current_file: Option<String>,
    /// Rises each time the current file must open in editing with the keyboard up (a note just
    /// created, spec §5.12): a shell that sees it rise starts editing `current_file` once it shows
    /// it, once. Its value at launch or after an Activity is recreated asks for nothing.
    pub edit_requests: u64,
    /// Rises each time the core asks the shell to show `current_file` (a tree row tapped, a link's
    /// file), whether or not it changed: a shell that sees it rise shows `current_file` again, as
    /// a sidebar open does (no history). Its value at launch or after an Activity is recreated
    /// asks for nothing.
    pub open_requests: u64,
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
}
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

/// Resolved appearance (§2.3). S8C adds the colour tokens, fonts and tints.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, uniffi::Record)]
pub struct ThemeView {
    pub dark: bool,
}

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
    pub theme: Option<ThemeView>,
    pub lifecycle: Option<LifecycleView>,
}

impl Update {
    /// Whether no slice changed.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.shell.is_none()
            && self.sidebar.is_none()
            && self.theme.is_none()
            && self.lifecycle.is_none()
    }

    /// Lays `newer` over `self`, slice by slice, as a shell's store does.
    pub fn apply(&mut self, newer: Self) {
        let Self {
            shell,
            sidebar,
            theme,
            lifecycle,
        } = newer;
        if shell.is_some() {
            self.shell = shell;
        }
        if sidebar.is_some() {
            self.sidebar = sidebar;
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
    /// under a folder went with it. The screens not moved to the core yet (link history, recent
    /// files) follow it. Sent before the update that shows it. Gone when S2C owns the history.
    PathChanged {
        from: String,
        to: Option<String>,
    },
    /// Android `moveTaskToBack(true)`; unused on iOS.
    LeaveApp,
    /// Save the document text now, then answer `Action::DocumentFlushed`: the user is leaving the
    /// vault while the shell reported unsaved text (`Action::DocumentUnsaved`).
    FlushDocument,
}
}
