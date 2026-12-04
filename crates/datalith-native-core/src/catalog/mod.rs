//! The parity catalog (architecture §12.2–12.6): every function the apps offer, where it sits,
//! every setting and every screen, as plain data both shells draw from.
//!
//! The shells hold no list of their own. A command, a setting or a row added here appears on both
//! apps with no shell change; a new variant of a closed kind ([`CLOSED_KINDS`]) fails both app
//! builds until both registries draw it. `fixtures/parity/manifest.json` is [`manifest`], written
//! by `parity_manifest_is_current`, so every change to what the apps offer is one diff in review.
//!
//! Each slice's `C` milestone adds its entries; F5 lays the types and the first entries.

pub mod capabilities;
mod table;
#[cfg(any(feature = "parity-walk", feature = "test-support"))]
pub mod walk;

#[cfg(any(feature = "parity-walk", feature = "test-support"))]
use serde_json::{Value, json};

pub use capabilities::{ASYMMETRIC, Capabilities, Capability, UndoOwner};
#[cfg(any(feature = "parity-walk", feature = "test-support"))]
pub use table::WALK;
pub use table::{
    COMMAND_PLACEMENTS, LONG_PRESSES, PRIVACY_POLICY_URL, RELEASE_SOURCE_URL, SETTINGS,
    TERMS_OF_SERVICE_URL,
};
#[cfg(any(feature = "parity-walk", feature = "test-support"))]
pub use walk::{WalkItem, WalkSpec, WalkStep, WalkSurface, WalkVault};

use crate::IconId;
use crate::editor::EditorReply;
use crate::macros::Variants;
use crate::reader::{ReaderBlockKind, ReaderValue, SpanRole};
use crate::strings::{self, TextId};
use crate::view::{DocumentBody, Effect, LayoutClass, SheetView, ShellRoute, ToastKind};

flat_enum! {
    /// A function the user can trigger, from any surface: a bar, a toolbar, a sheet row, a
    /// settings row or a shortcut. Shells pass it back in `Action::Command` without looking at it.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, uniffi::Enum)]
    pub enum CommandId {
        SettingsOpen,
        FileNewNote,
        FileNewTodo,
        FileNewBase,
        FileNewFolder,
        FileRename,
        FileMove,
        FileDuplicate,
        /// The system share sheet with a file (iOS §4.11): its row's, never a folder's.
        FileShare,
        FileCopyPath,
        FileDelete,
        VaultSwitch,
        VaultOpenFolder,
        VaultOpenDocumentation,
        /// Removes a recent vault from the switcher (its row's action).
        VaultRemove,
        /// ← : back in the link history of the open vault.
        NavBack,
        /// → : forward again, after ←.
        NavForward,
        /// Wide layouts: hides or shows the docked sidebar.
        SidebarToggle,
        /// The pen: a note in reading goes to editing.
        NoteEdit,
        /// The eye: a note in editing goes back to reading, saved.
        NoteRead,
        /// The system share sheet with the file the content shows.
        Share,
        /// The long-pressed link's sheet: follows the link, as a tap does.
        LinkOpen,
        /// The long-pressed link's sheet: copies the link as written.
        LinkCopy,
        /// The keyboard bar (§11, decision 4): undoes the last edit. The shell sends every
        /// keyboard bar item to `EditorSession::command`, never to `App::dispatch`.
        EditorUndo,
        /// Wraps the selection in `[[` `]]`, or starts a wiki link at the caret.
        EditorWikilink,
        /// Turns the line into a task, a list item into a task, a task back into a list item.
        EditorTask,
        /// Cycles the line's heading: none, `#`, `##`, `###`, none.
        EditorHeading,
        /// Toggles `**` around the selection or the word; inside a bold run, removes it.
        EditorBold,
        /// Toggles `*` around the selection or the word; inside an italic run, removes it.
        EditorItalic,
        EditorIndent,
        EditorOutdent,
        EditorRedo,
        /// ✓, pinned: the same toggle as Read, back to reading, saved (spec §5.13).
        EditorDone,
        /// Closes the search panel.
        SearchClose,
        /// The todo list's Filter sheet (§11, decision 8).
        TodoFilter,
        /// The todo list's Sort sheet.
        TodoSort,
        /// The Filter sheet's choices: the desktop's filters.
        TodoShowAll,
        TodoShowIncomplete,
        TodoShowCompleted,
        TodoShowPriorityA,
        TodoShowPriorityB,
        TodoShowPriorityC,
        /// The Sort sheet's choices: the desktop's sorts, then the direction.
        TodoSortPriority,
        TodoSortDate,
        TodoSortDescription,
        TodoSortProject,
        TodoSortContext,
        TodoSortAscending,
        TodoSortDescending,
        /// The task sheet: "New subtask" first under the task, shown with the keyboard up.
        TodoAddSubtask,
        /// The task sheet: deletes the task and its subtasks; the toast offers Undo.
        TodoDelete,
        /// A Base's header: the sheet of its views.
        BaseViews,
        /// A Base's YAML definition in the editor (decision 9: on every Base view).
        BaseEditDefinition,
        /// A board: a new note in the column shown, asked for its title (decision 12).
        KanbanNewCard,
        /// A graph: the camera flies back to every node (decision 9).
        GraphFit,
        /// A graph: the sheet that finds a node by name, then centres and selects it.
        GraphFind,
        /// Settings, Theme: a theme file from the system picker joins the Custom themes.
        ThemeImport,
        /// Settings, Fonts: the variant being edited takes its theme's families again.
        FontsReset,
    }
}

flat_enum! {
    /// A place that holds entries. Each shell's surface host draws every one (a closed kind).
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, uniffi::Enum)]
    pub enum SurfaceId {
        /// The toolbar of the sidebar: file and vault actions and Settings (handbook).
        SidebarToolbar,
        /// Beside the vault name at the top of the sidebar: the vault switcher.
        SidebarHeader,
        /// The sheet of a file row's long press.
        FileActions,
        /// The sheet of a folder row's long press.
        FolderActions,
        /// The sheet of a long press on the tree's empty space: new items at the root.
        TreeActions,
        /// The sheet of a long press on New note: the other new items.
        NewItem,
        /// The vault switcher's actions, under the recent vaults.
        VaultSwitcher,
        /// The actions of each recent vault row, inside the vault switcher: iOS draws them as the
        /// row's swipe actions, Android as its long-press menu.
        VaultRow,
        /// The first-run screen's actions.
        NoVault,
        /// The content's bottom bar: ← → first, then actions on what the content shows.
        ContentBar,
        /// The sheet of a long press on a link in reading.
        LinkActions,
        /// Over the keyboard while a note is edited: the editing keys, or the wiki link
        /// suggestions in their place, and ✓ pinned. It replaces the content bar while the
        /// keyboard is up.
        KeyboardBar,
        /// Beside the search field: Cancel.
        SearchBar,
        /// The todo list's Filter sheet.
        TodoFilter,
        /// The todo list's Sort sheet.
        TodoSort,
        /// The actions of a task's sheet, under its fields.
        TodoTask,
        /// The header of a Base: its views.
        BaseHeader,
        /// The rows of the Settings page.
        SettingsRoot,
        /// The rows of the Theme page, above and between its galleries.
        SettingsTheme,
        /// The rows of the Fonts page.
        SettingsFonts,
        /// The Licences page: its list is content, not entries.
        SettingsLicences,
    }
}

flat_enum! {
    /// How a surface holds its entries, which sets how an `Item` is drawn there (a closed kind).
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, uniffi::Enum)]
    pub enum SurfaceKind {
        /// A toolbar, the bottom bar or the keyboard bar: glyphs keep a fixed size, as system bar
        /// buttons do.
        Bar,
        /// Rows of a sheet or a menu: glyphs follow the system text size.
        ActionList,
        /// A form inside a sheet: glyphs follow the system text size.
        Form,
        /// A settings page: glyphs follow the system text size.
        SettingsPage,
    }
}

flat_enum! {
    /// A screen. Each shell's screen host draws every one (a closed kind).
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, uniffi::Enum)]
    pub enum ScreenId {
        /// The file tree, as a drawer or docked.
        Sidebar,
        /// No vault open yet: the first run.
        NoVault,
        /// A vault is open and no file is.
        Empty,
        NoteReading,
        NoteEditing,
        Image,
        /// The search panel, over the content.
        Search,
        /// A todo.txt list.
        Todo,
        /// A Base's table view.
        BaseTable,
        BaseList,
        BaseCards,
        BaseKanban,
        /// A Base's graph view, drawn from `App::graph()`.
        BaseGraph,
        /// A Base's YAML definition in editing.
        BaseDefinition,
        /// Settings: its pages, one screen each.
        SettingsRoot,
        SettingsTheme,
        SettingsFonts,
        SettingsLicences,
    }
}

flat_enum! {
    /// A setting of the schema (§12.4).
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, uniffi::Enum)]
    pub enum SettingId {
        GeneralOpenMode,
        AppearanceTheme,
        AppearanceFonts,
        AboutVersion,
        AboutLicences,
        AboutPrivacy,
        AboutTerms,
        AboutSource,
        ThemeMode,
        ThemeImport,
        ThemeCustom,
        ThemeBuiltIn,
        FontsVariant,
        FontsInterface,
        FontsReading,
        FontsHeadings,
        FontsCode,
        FontsReset,
        LicencesList,
    }
}

flat_enum! {
    /// A page of Settings.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, uniffi::Enum)]
    pub enum SettingsPageId {
        Root,
        Theme,
        Fonts,
        Licences,
    }
}

flat_enum! {
    /// The text a font family setting applies to.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
    pub enum FontRole {
        Interface,
        Reading,
        Headings,
        Code,
    }
}

/// The kinds each shell handles in one exhaustive `switch` or `when`.
///
/// Each lives in its registry folder (`apps/native-ios/Datalith/Parity/<Kind>.swift`,
/// `…/parity/<Kind>.kt`), which names every variant. Slices add `BaseBody` and `SettingControl` as
/// they define them.
pub const CLOSED_KINDS: &[ClosedKind] = &[
    ClosedKind::of::<Effect>(),
    ClosedKind::of::<ShellRoute>(),
    ClosedKind::of::<SheetView>(),
    ClosedKind::of::<ToastKind>(),
    ClosedKind::of::<SurfaceId>(),
    ClosedKind::of::<SurfaceKind>(),
    ClosedKind::of::<ScreenId>(),
    ClosedKind::of::<DocumentBody>(),
    ClosedKind::of::<ReaderBlockKind>(),
    ClosedKind::of::<SpanRole>(),
    ClosedKind::of::<ReaderValue>(),
    ClosedKind::of::<EditorReply>(),
    ClosedKind::of::<crate::editor::EditorStyleRole>(),
    ClosedKind::of::<crate::search::SearchBody>(),
    ClosedKind::of::<crate::base::BaseBody>(),
    ClosedKind::of::<crate::settings::SettingControl>(),
    ClosedKind::of::<crate::loading::VaultLoadStep>(),
];

/// The generic renderers each registry folder also holds, besides one file per closed kind.
///
/// A catalog `Item`, a settings page, the share-in form (`Clip`, outside the app's core) and the
/// shortcut table (`Shortcut`, as key commands).
pub const GENERIC_RENDERERS: &[&str] = &["Item", "SettingsPage", "Clip", "Shortcut"];

/// A closed kind as the parity checks see it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClosedKind {
    pub name: &'static str,
    pub variants: &'static [&'static str],
    pub flat: bool,
}

impl ClosedKind {
    #[must_use]
    pub const fn of<T: Variants>() -> Self {
        Self {
            name: T::NAME,
            variants: T::VARIANTS,
            flat: T::FLAT,
        }
    }
}

/// When an entry is offered. It can never name a platform, only a [`Capability`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Availability {
    Always,
    /// The vault can be written.
    Writable,
    Layout(LayoutClass),
    On(ScreenId),
    KeyboardUp,
    /// The keyboard bar shows its keys: no wiki link suggestion takes their place.
    NoSuggestions,
    Has(Capability),
    All(&'static [Self]),
    Any(&'static [Self]),
}

/// What an [`Availability`] is evaluated against.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Context {
    pub capabilities: Capabilities,
    pub writable: bool,
    pub layout: LayoutClass,
    pub screen: Option<ScreenId>,
    pub keyboard_up: bool,
    /// Wiki link suggestions replace the keyboard bar's keys.
    pub suggesting: bool,
}

impl Availability {
    #[must_use]
    pub fn holds(self, context: &Context) -> bool {
        match self {
            Self::Always => true,
            Self::Writable => context.writable,
            Self::Layout(layout) => context.layout == layout,
            Self::On(screen) => context.screen == Some(screen),
            Self::KeyboardUp => context.keyboard_up,
            Self::NoSuggestions => !context.suggesting,
            Self::Has(capability) => context.capabilities.has(capability),
            Self::All(all) => all.iter().all(|each| each.holds(context)),
            Self::Any(any) => any.iter().any(|each| each.holds(context)),
        }
    }

    /// The capabilities this expression names.
    #[must_use]
    pub fn capabilities(self) -> Vec<Capability> {
        match self {
            Self::Has(capability) => vec![capability],
            Self::All(each) | Self::Any(each) => {
                each.iter().flat_map(|each| each.capabilities()).collect()
            }
            Self::Always
            | Self::Writable
            | Self::Layout(_)
            | Self::On(_)
            | Self::KeyboardUp
            | Self::NoSuggestions => Vec::new(),
        }
    }

    #[cfg(any(feature = "parity-walk", feature = "test-support"))]
    fn to_json(self) -> Value {
        match self {
            Self::Always => json!("Always"),
            Self::Writable => json!("Writable"),
            Self::Layout(layout) => json!({ "Layout": layout_name(layout) }),
            Self::On(screen) => json!({ "On": screen.name() }),
            Self::KeyboardUp => json!("KeyboardUp"),
            Self::NoSuggestions => json!("NoSuggestions"),
            Self::Has(capability) => json!({ "Has": capability.name() }),
            Self::All(all) => {
                json!({ "All": all.iter().map(|each| each.to_json()).collect::<Vec<_>>() })
            }
            Self::Any(any) => {
                json!({ "Any": any.iter().map(|each| each.to_json()).collect::<Vec<_>>() })
            }
        }
    }
}

#[cfg(any(feature = "parity-walk", feature = "test-support"))]
const fn layout_name(layout: LayoutClass) -> &'static str {
    match layout {
        LayoutClass::Compact => "Compact",
        LayoutClass::Wide => "Wide",
    }
}

/// A command's fixed fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CommandSpec {
    /// Stable: never reused, and renamed only with a migration of `prefs.json` and the walk
    /// reports. The shells set it as the accessibility identifier or test tag.
    pub key: &'static str,
    pub label: TextId,
    pub icon: IconId,
    pub availability: Availability,
    /// The key of its hardware shortcut, without the modifier, which is the platform's.
    pub shortcut: Option<&'static str>,
    /// It destroys something (Delete): drawn in the error colour, last in its sheet.
    pub destructive: bool,
}

impl CommandSpec {
    const fn new(key: &'static str, label: TextId, icon: IconId) -> Self {
        Self {
            key,
            label,
            icon,
            availability: Availability::Always,
            shortcut: None,
            destructive: false,
        }
    }
}

impl CommandId {
    #[must_use]
    #[expect(clippy::too_many_lines, reason = "one arm per command")]
    pub const fn spec(self) -> CommandSpec {
        match self {
            // The desktop's gear (architecture §11).
            Self::SettingsOpen => {
                CommandSpec::new("settings.open", TextId::CommandSettingsOpen, IconId::Gear)
            }
            Self::FileNewNote => CommandSpec::new(
                "file.new_note",
                TextId::CommandFileNewNote,
                IconId::NotePlus,
            ),
            Self::FileNewTodo => {
                CommandSpec::new("file.new_todo", TextId::CommandFileNewTodo, IconId::Todo)
            }
            Self::FileNewBase => {
                CommandSpec::new("file.new_base", TextId::CommandFileNewBase, IconId::Base)
            }
            Self::FileNewFolder => CommandSpec::new(
                "file.new_folder",
                TextId::CommandFileNewFolder,
                IconId::FolderPlus,
            ),
            Self::FileRename => {
                CommandSpec::new("file.rename", TextId::CommandFileRename, IconId::Pen)
            }
            Self::FileMove => {
                CommandSpec::new("file.move", TextId::CommandFileMove, IconId::FolderOpen)
            }
            Self::FileDuplicate => {
                CommandSpec::new("file.duplicate", TextId::CommandFileDuplicate, IconId::Copy)
            }
            Self::FileShare => {
                CommandSpec::new("file.share", TextId::CommandFileShare, IconId::Share)
            }
            Self::FileCopyPath => {
                CommandSpec::new("file.copy_path", TextId::CommandFileCopyPath, IconId::Link)
            }
            Self::FileDelete => CommandSpec {
                destructive: true,
                ..CommandSpec::new("file.delete", TextId::CommandFileDelete, IconId::Trash)
            },
            Self::VaultSwitch => CommandSpec::new(
                "vault.switch",
                TextId::CommandVaultSwitch,
                IconId::ChevronDown,
            ),
            Self::VaultOpenFolder => CommandSpec::new(
                "vault.open_folder",
                TextId::CommandVaultOpenFolder,
                IconId::Folder,
            ),
            Self::VaultOpenDocumentation => CommandSpec::new(
                "vault.documentation",
                TextId::CommandVaultDocumentation,
                IconId::Book,
            ),
            Self::VaultRemove => CommandSpec {
                destructive: true,
                ..CommandSpec::new("vault.remove", TextId::CommandVaultRemove, IconId::Trash)
            },
            Self::NavBack => {
                CommandSpec::new("nav.back", TextId::CommandNavBack, IconId::ArrowLeft)
            }
            Self::NavForward => {
                CommandSpec::new("nav.forward", TextId::CommandNavForward, IconId::ArrowRight)
            }
            Self::SidebarToggle => CommandSpec::new(
                "sidebar.toggle",
                TextId::CommandSidebarToggle,
                IconId::Sidebar,
            ),
            Self::NoteEdit => CommandSpec::new("note.edit", TextId::CommandNoteEdit, IconId::Pen),
            Self::NoteRead => CommandSpec::new("note.read", TextId::CommandNoteRead, IconId::Eye),
            Self::Share => CommandSpec::new("content.share", TextId::CommandShare, IconId::Share),
            Self::LinkOpen => {
                CommandSpec::new("link.open", TextId::CommandLinkOpen, IconId::ArrowRight)
            }
            Self::LinkCopy => CommandSpec::new("link.copy", TextId::CommandLinkCopy, IconId::Copy),
            Self::EditorUndo => {
                CommandSpec::new("editor.undo", TextId::CommandEditorUndo, IconId::Undo)
            }
            // Cmd+K on the desktop: one link key (§11, decision 4).
            Self::EditorWikilink => CommandSpec {
                shortcut: Some("k"),
                ..CommandSpec::new(
                    "editor.wikilink",
                    TextId::CommandEditorWikilink,
                    IconId::Link,
                )
            },
            Self::EditorTask => {
                CommandSpec::new("editor.task", TextId::CommandEditorTask, IconId::Checkbox)
            }
            Self::EditorHeading => CommandSpec::new(
                "editor.heading",
                TextId::CommandEditorHeading,
                IconId::Heading,
            ),
            Self::EditorBold => CommandSpec {
                shortcut: Some("b"),
                ..CommandSpec::new("editor.bold", TextId::CommandEditorBold, IconId::Bold)
            },
            Self::EditorItalic => CommandSpec {
                shortcut: Some("i"),
                ..CommandSpec::new("editor.italic", TextId::CommandEditorItalic, IconId::Italic)
            },
            Self::EditorIndent => {
                CommandSpec::new("editor.indent", TextId::CommandEditorIndent, IconId::Indent)
            }
            Self::EditorOutdent => CommandSpec::new(
                "editor.outdent",
                TextId::CommandEditorOutdent,
                IconId::Outdent,
            ),
            Self::EditorRedo => {
                CommandSpec::new("editor.redo", TextId::CommandEditorRedo, IconId::Redo)
            }
            Self::EditorDone => {
                CommandSpec::new("editor.done", TextId::CommandEditorDone, IconId::Check)
            }
            Self::SearchClose => {
                CommandSpec::new("search.close", TextId::CommandSearchClose, IconId::Close)
            }
            Self::TodoFilter => {
                CommandSpec::new("todo.filter", TextId::CommandTodoFilter, IconId::Funnel)
            }
            Self::TodoSort => {
                CommandSpec::new("todo.sort", TextId::CommandTodoSort, IconId::ArrowUpAz)
            }
            Self::TodoShowAll => {
                CommandSpec::new("todo.show.all", TextId::CommandTodoShowAll, IconId::Todo)
            }
            Self::TodoShowIncomplete => CommandSpec::new(
                "todo.show.incomplete",
                TextId::CommandTodoShowIncomplete,
                IconId::Checkbox,
            ),
            Self::TodoShowCompleted => CommandSpec::new(
                "todo.show.completed",
                TextId::CommandTodoShowCompleted,
                IconId::Check,
            ),
            Self::TodoShowPriorityA => CommandSpec::new(
                "todo.show.priority_a",
                TextId::CommandTodoShowPriorityA,
                IconId::Funnel,
            ),
            Self::TodoShowPriorityB => CommandSpec::new(
                "todo.show.priority_b",
                TextId::CommandTodoShowPriorityB,
                IconId::Funnel,
            ),
            Self::TodoShowPriorityC => CommandSpec::new(
                "todo.show.priority_c",
                TextId::CommandTodoShowPriorityC,
                IconId::Funnel,
            ),
            Self::TodoSortPriority => CommandSpec::new(
                "todo.sort.priority",
                TextId::CommandTodoSortPriority,
                IconId::ArrowUpAz,
            ),
            Self::TodoSortDate => CommandSpec::new(
                "todo.sort.date",
                TextId::CommandTodoSortDate,
                IconId::ArrowUpAz,
            ),
            Self::TodoSortDescription => CommandSpec::new(
                "todo.sort.description",
                TextId::CommandTodoSortDescription,
                IconId::ArrowUpAz,
            ),
            Self::TodoSortProject => CommandSpec::new(
                "todo.sort.project",
                TextId::CommandTodoSortProject,
                IconId::ArrowUpAz,
            ),
            Self::TodoSortContext => CommandSpec::new(
                "todo.sort.context",
                TextId::CommandTodoSortContext,
                IconId::ArrowUpAz,
            ),
            Self::TodoSortAscending => CommandSpec::new(
                "todo.sort.ascending",
                TextId::CommandTodoSortAscending,
                IconId::ArrowUp,
            ),
            Self::TodoSortDescending => CommandSpec::new(
                "todo.sort.descending",
                TextId::CommandTodoSortDescending,
                IconId::ArrowDown,
            ),
            Self::TodoAddSubtask => CommandSpec::new(
                "todo.add_subtask",
                TextId::CommandTodoAddSubtask,
                IconId::Plus,
            ),
            Self::TodoDelete => CommandSpec {
                destructive: true,
                ..CommandSpec::new("todo.delete", TextId::CommandTodoDelete, IconId::Trash)
            },
            Self::BaseViews => {
                CommandSpec::new("base.views", TextId::CommandBaseViews, IconId::ChevronDown)
            }
            Self::BaseEditDefinition => CommandSpec::new(
                "base.edit_definition",
                TextId::CommandBaseEditDefinition,
                IconId::Pen,
            ),
            Self::KanbanNewCard => CommandSpec::new(
                "kanban.new_card",
                TextId::CommandKanbanNewCard,
                IconId::NotePlus,
            ),
            Self::GraphFit => {
                CommandSpec::new("graph.fit", TextId::CommandGraphFit, IconId::Maximize)
            }
            Self::GraphFind => {
                CommandSpec::new("graph.find", TextId::CommandGraphFind, IconId::Target)
            }
            Self::ThemeImport => CommandSpec::new(
                "theme.import_file",
                TextId::CommandThemeImport,
                IconId::Download,
            ),
            Self::FontsReset => {
                CommandSpec::new("fonts.reset_all", TextId::CommandFontsReset, IconId::Undo)
            }
        }
    }
}

impl SurfaceId {
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::SidebarToolbar => "sidebar.toolbar",
            Self::SidebarHeader => "sidebar.header",
            Self::FileActions => "sheet.file_actions",
            Self::FolderActions => "sheet.folder_actions",
            Self::TreeActions => "sheet.tree_actions",
            Self::NewItem => "sheet.new_item",
            Self::VaultSwitcher => "sheet.vaults",
            Self::VaultRow => "sheet.vaults.row",
            Self::NoVault => "no_vault.actions",
            Self::ContentBar => "content.bar",
            Self::LinkActions => "sheet.link_actions",
            Self::KeyboardBar => "keyboard.bar",
            Self::SearchBar => "search.bar",
            Self::TodoFilter => "sheet.todo_filter",
            Self::TodoSort => "sheet.todo_sort",
            Self::TodoTask => "sheet.todo_task",
            Self::BaseHeader => "base.header",
            Self::SettingsRoot => "settings.root",
            Self::SettingsTheme => "settings.theme",
            Self::SettingsFonts => "settings.fonts",
            Self::SettingsLicences => "settings.licences",
        }
    }

    /// The surfaces drawn inside this one's sheet: the switcher's row actions.
    #[must_use]
    pub const fn inside(self) -> &'static [Self] {
        match self {
            Self::VaultSwitcher => &[Self::VaultRow],
            Self::SidebarToolbar
            | Self::SidebarHeader
            | Self::FileActions
            | Self::FolderActions
            | Self::TreeActions
            | Self::NewItem
            | Self::VaultRow
            | Self::NoVault
            | Self::ContentBar
            | Self::LinkActions
            | Self::KeyboardBar
            | Self::SearchBar
            | Self::TodoFilter
            | Self::TodoSort
            | Self::TodoTask
            | Self::BaseHeader
            | Self::SettingsRoot
            | Self::SettingsTheme
            | Self::SettingsFonts
            | Self::SettingsLicences => &[],
        }
    }

    #[must_use]
    pub const fn kind(self) -> SurfaceKind {
        match self {
            Self::SidebarToolbar
            | Self::SidebarHeader
            | Self::ContentBar
            | Self::KeyboardBar
            | Self::SearchBar
            | Self::BaseHeader => SurfaceKind::Bar,
            Self::FileActions
            | Self::FolderActions
            | Self::TreeActions
            | Self::NewItem
            | Self::VaultSwitcher
            | Self::VaultRow
            | Self::NoVault
            | Self::LinkActions
            | Self::TodoFilter
            | Self::TodoSort
            | Self::TodoTask => SurfaceKind::ActionList,
            Self::SettingsRoot
            | Self::SettingsTheme
            | Self::SettingsFonts
            | Self::SettingsLicences => SurfaceKind::SettingsPage,
        }
    }

    /// Whether a surface of the screen shows in `context`: the keyboard bar replaces the content bar
    /// while a note is edited with the keyboard up. Both apps, the walk and the view models follow
    /// this one rule.
    #[must_use]
    pub const fn shown(self, context: &Context) -> bool {
        let typing = matches!(
            context.screen,
            Some(ScreenId::NoteEditing | ScreenId::BaseDefinition)
        ) && context.keyboard_up;
        match self {
            Self::ContentBar => !typing,
            Self::KeyboardBar => typing,
            _ => true,
        }
    }
}

/// How a screen's title is made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TitleRule {
    Text(TextId),
    /// The open vault's name.
    VaultName,
    /// The open document's title.
    DocumentTitle,
}

impl TitleRule {
    #[cfg(any(feature = "parity-walk", feature = "test-support"))]
    fn to_json(self) -> Value {
        match self {
            Self::Text(text) => json!({ "Text": text.key() }),
            Self::VaultName => json!("VaultName"),
            Self::DocumentTitle => json!("DocumentTitle"),
        }
    }
}

impl ScreenId {
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Sidebar => "sidebar",
            Self::NoVault => "no_vault",
            Self::Empty => "empty",
            Self::NoteReading => "note.reading",
            Self::NoteEditing => "note.editing",
            Self::Image => "image",
            Self::Search => "search",
            Self::Todo => "todo",
            Self::BaseTable => "base.table",
            Self::BaseList => "base.list",
            Self::BaseCards => "base.cards",
            Self::BaseKanban => "base.kanban",
            Self::BaseGraph => "base.graph",
            Self::BaseDefinition => "base.definition",
            Self::SettingsRoot => "settings.page.root",
            Self::SettingsTheme => "settings.page.theme",
            Self::SettingsFonts => "settings.page.fonts",
            Self::SettingsLicences => "settings.page.licences",
        }
    }

    #[must_use]
    pub const fn title(self) -> TitleRule {
        match self {
            Self::Sidebar | Self::Empty => TitleRule::VaultName,
            Self::NoVault => TitleRule::Text(TextId::ScreenNoVaultTitle),
            Self::NoteReading
            | Self::NoteEditing
            | Self::Image
            | Self::Todo
            | Self::BaseTable
            | Self::BaseList
            | Self::BaseCards
            | Self::BaseKanban
            | Self::BaseGraph
            | Self::BaseDefinition => TitleRule::DocumentTitle,
            Self::Search => TitleRule::Text(TextId::ScreenSearchTitle),
            Self::SettingsRoot => TitleRule::Text(TextId::SettingsRootTitle),
            Self::SettingsTheme => TitleRule::Text(TextId::SettingsThemeTitle),
            Self::SettingsFonts => TitleRule::Text(TextId::SettingsFontsTitle),
            Self::SettingsLicences => TitleRule::Text(TextId::SettingsLicencesTitle),
        }
    }

    /// The surfaces the screen shows, which each shell draws on it.
    #[must_use]
    pub const fn surfaces(self) -> &'static [SurfaceId] {
        match self {
            Self::Sidebar => &[SurfaceId::SidebarHeader, SurfaceId::SidebarToolbar],
            Self::NoVault => &[SurfaceId::NoVault],
            Self::Empty | Self::NoteReading | Self::Image | Self::Todo => &[SurfaceId::ContentBar],
            Self::NoteEditing | Self::BaseDefinition => {
                &[SurfaceId::ContentBar, SurfaceId::KeyboardBar]
            }
            Self::Search => &[SurfaceId::SearchBar],
            Self::BaseTable
            | Self::BaseList
            | Self::BaseCards
            | Self::BaseKanban
            | Self::BaseGraph => &[SurfaceId::BaseHeader, SurfaceId::ContentBar],
            Self::SettingsRoot => &[SurfaceId::SettingsRoot],
            Self::SettingsTheme => &[SurfaceId::SettingsTheme],
            Self::SettingsFonts => &[SurfaceId::SettingsFonts],
            Self::SettingsLicences => &[SurfaceId::SettingsLicences],
        }
    }

    /// The sheets presented over the screen, each a surface shown only while its sheet is open.
    /// `VaultRow` is drawn inside the `VaultSwitcher` sheet, on its rows (`SurfaceId::inside`).
    #[must_use]
    pub const fn sheets(self) -> &'static [SurfaceId] {
        match self {
            Self::Sidebar => &[
                SurfaceId::FileActions,
                SurfaceId::FolderActions,
                SurfaceId::TreeActions,
                SurfaceId::NewItem,
                SurfaceId::VaultSwitcher,
                SurfaceId::VaultRow,
            ],
            Self::NoteReading => &[SurfaceId::LinkActions],
            Self::Todo => &[
                SurfaceId::TodoFilter,
                SurfaceId::TodoSort,
                SurfaceId::TodoTask,
            ],
            Self::NoVault
            | Self::Empty
            | Self::NoteEditing
            | Self::Image
            | Self::Search
            | Self::BaseTable
            | Self::BaseList
            | Self::BaseCards
            | Self::BaseKanban
            | Self::BaseGraph
            | Self::BaseDefinition
            | Self::SettingsRoot
            | Self::SettingsTheme
            | Self::SettingsFonts
            | Self::SettingsLicences => &[],
        }
    }

    /// A screen of a Base.
    #[must_use]
    pub const fn is_base(self) -> bool {
        matches!(
            self,
            Self::BaseTable
                | Self::BaseList
                | Self::BaseCards
                | Self::BaseKanban
                | Self::BaseGraph
                | Self::BaseDefinition
        )
    }
}

impl SettingsPageId {
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Root => "root",
            Self::Theme => "theme",
            Self::Fonts => "fonts",
            Self::Licences => "licences",
        }
    }

    #[must_use]
    pub const fn title(self) -> TextId {
        match self {
            Self::Root => TextId::SettingsRootTitle,
            Self::Theme => TextId::SettingsThemeTitle,
            Self::Fonts => TextId::SettingsFontsTitle,
            Self::Licences => TextId::SettingsLicencesTitle,
        }
    }
}

/// Where a command sits: the information architecture (§12.3). The shells keep the groups
/// together and the order inside each group, and leave nothing out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placement {
    pub surface: SurfaceId,
    pub group: u8,
    pub order: u16,
    pub command: CommandId,
    /// When the entry is on this surface, besides its command's own availability: a sheet hides
    /// a write action in a read-only vault where a toolbar greys it.
    pub availability: Availability,
}

impl Placement {
    /// Whether the entry is shown in `context`.
    #[must_use]
    pub fn shown(&self, context: &Context) -> bool {
        self.availability.holds(context) && self.command.spec().availability.holds(context)
    }
}

/// One value of a `Choice` setting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChoiceSpec {
    /// Stored in `prefs.json`.
    pub key: &'static str,
    pub label: TextId,
}

/// How a setting is shown and changed. A new kind is a new `SettingControl` variant (S8C), which
/// both shells must draw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingKind {
    /// A picker or a segmented control, as the shell chooses.
    Choice {
        options: &'static [ChoiceSpec],
    },
    Navigate {
        page: SettingsPageId,
    },
    /// Opens outside the app.
    Link {
        url: &'static str,
    },
    /// A value, such as the version.
    Info {
        copyable: bool,
    },
    /// A row that triggers a catalog command.
    Run {
        command: CommandId,
    },
    ThemeGallery,
    FontFamily {
        role: FontRole,
    },
    LicenceList,
}

/// A setting's stored value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingValue {
    /// For kinds that store nothing: navigation, links, information, commands, lists.
    None,
    /// The key of one of a `Choice`'s options.
    Choice(&'static str),
}

/// A setting (§12.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SettingSpec {
    pub id: SettingId,
    /// Also its key in `prefs.json`.
    pub key: &'static str,
    pub page: SettingsPageId,
    pub group: Option<TextId>,
    pub order: u16,
    pub label: TextId,
    pub kind: SettingKind,
    pub default: SettingValue,
    pub availability: Availability,
}

impl SettingKind {
    #[cfg(any(feature = "parity-walk", feature = "test-support"))]
    fn to_json(self) -> Value {
        match self {
            Self::Choice { options } => json!({ "Choice": options
                .iter()
                .map(|option| json!({ "key": option.key, "label": option.label.key() }))
                .collect::<Vec<_>>() }),
            Self::Navigate { page } => json!({ "Navigate": page.key() }),
            Self::Link { url } => json!({ "Link": url }),
            Self::Info { copyable } => json!({ "Info": { "copyable": copyable } }),
            Self::Run { command } => json!({ "Run": command.spec().key }),
            Self::ThemeGallery => json!("ThemeGallery"),
            Self::FontFamily { role } => json!({ "FontFamily": role.name() }),
            Self::LicenceList => json!("LicenceList"),
        }
    }
}

impl SettingValue {
    #[cfg(any(feature = "parity-walk", feature = "test-support"))]
    fn to_json(self) -> Value {
        match self {
            Self::None => Value::Null,
            Self::Choice(key) => json!(key),
        }
    }
}

/// A surface's placements, in catalog order: by group, then by order.
#[must_use]
pub fn placements(surface: SurfaceId) -> Vec<Placement> {
    let mut rows: Vec<Placement> = COMMAND_PLACEMENTS
        .iter()
        .filter(|placement| placement.surface == surface)
        .copied()
        .collect();
    rows.sort_by_key(|placement| (placement.group, placement.order));
    rows
}

/// Anything the user can trigger from a list: a bar, a toolbar, the keyboard bar, a sheet row
/// (§2.3). The shell draws it with its generic `Item` renderer and sends `Action::Command`.
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Record)]
pub struct Item {
    /// The command's stable key: the accessibility identifier or test tag.
    pub key: String,
    pub command: CommandId,
    pub icon: IconId,
    pub label: String,
    /// Greyed, never hidden: a shell never filters.
    pub enabled: bool,
    /// The accent dot of an active filter, or the check of the current choice in a list.
    pub marked: bool,
    /// Drawn in the error colour (Delete).
    pub destructive: bool,
    /// The group of the surface it belongs to: the shell keeps a group together and may draw a
    /// separator between groups.
    pub group: u8,
    /// Its order in the group. Items come sorted by group, then order: the shell keeps that order.
    pub order: u16,
    /// A long press on it means something here, named so: the shell sends `CommandLongPressed`
    /// (New note's, on the sidebar toolbar, offers the other new items), and offers the same as a
    /// `VoiceOver` or `TalkBack` action of this name. A shell attaches no long press to any other
    /// item ([`LONG_PRESSES`]).
    pub long_press: Option<String>,
}

/// An [`Item`] before its label is resolved: what the parity walk compares, label by [`TextId`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ItemModel {
    pub command: CommandId,
    pub label: TextId,
    pub icon: IconId,
    pub enabled: bool,
    pub marked: bool,
    pub group: u8,
    pub order: u16,
}

impl ItemModel {
    /// The item as the shells get it, its label in the language of `locale`.
    #[must_use]
    pub fn resolve(self, locale: &str) -> Item {
        Item {
            key: self.command.spec().key.to_owned(),
            command: self.command,
            icon: self.icon,
            label: strings::text(self.label, locale).to_owned(),
            enabled: self.enabled,
            marked: self.marked,
            destructive: self.command.spec().destructive,
            group: self.group,
            order: self.order,
            long_press: None,
        }
    }

    /// The item as the shells get it on `surface`, where it may take a long press.
    #[must_use]
    pub fn resolve_on(self, surface: SurfaceId, locale: &str) -> Item {
        Item {
            long_press: long_press(surface, self.command)
                .map(|name| strings::text(name, locale).to_owned()),
            ..self.resolve(locale)
        }
    }
}

/// The name of a long press on `command` on `surface`, when it means something there
/// ([`LONG_PRESSES`]).
#[must_use]
pub fn long_press(surface: SurfaceId, command: CommandId) -> Option<TextId> {
    LONG_PRESSES
        .iter()
        .find(|(on, id, _)| *on == surface && *id == command)
        .map(|(_, _, name)| *name)
}

/// The item models of `surface` in `context`: its placements whose availability holds, in
/// catalog order.
///
/// They come enabled and unmarked. A view model starts from these and sets `enabled` and `marked`;
/// there is no second list of what a surface holds.
#[must_use]
pub fn item_models(surface: SurfaceId, context: &Context) -> Vec<ItemModel> {
    placements(surface)
        .into_iter()
        .filter(|placement| placement.shown(context))
        .map(|placement| {
            let spec = placement.command.spec();
            ItemModel {
                command: placement.command,
                label: spec.label,
                icon: spec.icon,
                enabled: true,
                marked: false,
                group: placement.group,
                order: placement.order,
            }
        })
        .collect()
}

/// The items of `surface` in `context`: its [`item_models`], resolved.
#[must_use]
pub fn items(surface: SurfaceId, context: &Context, locale: &str) -> Vec<Item> {
    item_models(surface, context)
        .into_iter()
        .map(|model| model.resolve_on(surface, locale))
        .collect()
}

/// A surface as a view model carries it: the shell's surface host draws it where the screen puts it,
/// and its kind sets how each `Item` is drawn there.
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Record)]
pub struct SurfaceView {
    pub surface: SurfaceId,
    pub kind: SurfaceKind,
    pub items: Vec<Item>,
}

/// The view of `surface` in `context`: its [`items`].
#[must_use]
pub fn surface_view(surface: SurfaceId, context: &Context, locale: &str) -> SurfaceView {
    SurfaceView {
        surface,
        kind: surface.kind(),
        items: items(surface, context, locale),
    }
}

/// A command as the shells see the catalog.
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Record)]
pub struct CommandEntry {
    pub id: CommandId,
    pub key: String,
    pub label: String,
    pub icon: IconId,
    pub shortcut: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Record)]
pub struct SurfaceEntry {
    pub id: SurfaceId,
    pub key: String,
    pub kind: SurfaceKind,
    /// Its commands, in catalog order.
    pub commands: Vec<CommandId>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Record)]
pub struct ScreenEntry {
    pub id: ScreenId,
    pub key: String,
    pub surfaces: Vec<SurfaceId>,
    /// The surfaces of the sheets presented over it.
    pub sheets: Vec<SurfaceId>,
}

/// One option of a choice setting, as the shells see the catalog.
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Record)]
pub struct SettingOption {
    /// Stored in `prefs.json` and sent back with `Action::SettingSet`.
    pub key: String,
    pub label: String,
}

/// A setting as the shells see the catalog (§12.4).
///
/// Its group's name, its own and its options', in the order Settings shows them. Until S8 moves
/// Settings into the core, each shell draws these rows itself, with these words and in this order,
/// so both apps put a setting in the same place.
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Record)]
pub struct SettingEntry {
    pub id: SettingId,
    pub key: String,
    /// The group it sits under on its page ("General"), first on the root page.
    pub group: Option<String>,
    pub label: String,
    /// A choice's options, in order; empty for the other kinds.
    pub options: Vec<SettingOption>,
    /// The option chosen when the user has chosen none.
    pub default: Option<String>,
}

/// The catalog as the shells get it.
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Record)]
pub struct Catalog {
    pub commands: Vec<CommandEntry>,
    pub surfaces: Vec<SurfaceEntry>,
    pub screens: Vec<ScreenEntry>,
    /// The settings of the schema, in page and group order.
    pub settings: Vec<SettingEntry>,
}

/// The catalog, with labels in the language of `locale` (English when it has no table).
#[must_use]
pub fn build(locale: &str) -> Catalog {
    Catalog {
        commands: CommandId::ALL
            .iter()
            .map(|id| {
                let spec = id.spec();
                CommandEntry {
                    id: *id,
                    key: spec.key.to_owned(),
                    label: strings::text(spec.label, locale).to_owned(),
                    icon: spec.icon,
                    shortcut: spec.shortcut.map(str::to_owned),
                }
            })
            .collect(),
        surfaces: SurfaceId::ALL
            .iter()
            .map(|id| SurfaceEntry {
                id: *id,
                key: id.key().to_owned(),
                kind: id.kind(),
                commands: placements(*id)
                    .iter()
                    .map(|placement| placement.command)
                    .collect(),
            })
            .collect(),
        screens: ScreenId::ALL
            .iter()
            .map(|id| ScreenEntry {
                id: *id,
                key: id.key().to_owned(),
                surfaces: id.surfaces().to_vec(),
                sheets: id.sheets().to_vec(),
            })
            .collect(),
        settings: setting_entries(locale),
    }
}

/// [`table::SETTINGS`] for the shells, by page and order, labels in `locale`.
fn setting_entries(locale: &str) -> Vec<SettingEntry> {
    let mut specs: Vec<&SettingSpec> = table::SETTINGS.iter().collect();
    specs.sort_by_key(|spec| (spec.page, spec.order));
    specs
        .into_iter()
        .map(|spec| SettingEntry {
            id: spec.id,
            key: spec.key.to_owned(),
            group: spec
                .group
                .map(|group| strings::text(group, locale).to_owned()),
            label: strings::text(spec.label, locale).to_owned(),
            options: match spec.kind {
                SettingKind::Choice { options } => options
                    .iter()
                    .map(|option| SettingOption {
                        key: option.key.to_owned(),
                        label: strings::text(option.label, locale).to_owned(),
                    })
                    .collect(),
                _ => Vec::new(),
            },
            default: match spec.default {
                SettingValue::Choice(key) => Some(key.to_owned()),
                SettingValue::None => None,
            },
        })
        .collect()
}

/// `fixtures/parity/manifest.json`: the whole catalog, English labels resolved, and the icon list
/// `tools/mobile-assets` generates the apps' resources from. Host tests only: it records the walk.
#[cfg(any(feature = "parity-walk", feature = "test-support"))]
#[must_use]
pub fn manifest() -> Value {
    canonical(manifest_unsorted())
}

/// `value` with every object's keys in sorted order, whether or not a crate of the build turns on
/// `serde_json`'s `preserve_order`: the committed manifest is the same from every build.
#[cfg(any(feature = "parity-walk", feature = "test-support"))]
fn canonical(value: Value) -> Value {
    match value {
        Value::Object(map) => {
            let sorted: std::collections::BTreeMap<String, Value> = map.into_iter().collect();
            Value::Object(
                sorted
                    .into_iter()
                    .map(|(key, value)| (key, canonical(value)))
                    .collect(),
            )
        }
        Value::Array(items) => Value::Array(items.into_iter().map(canonical).collect()),
        other => other,
    }
}

#[cfg(any(feature = "parity-walk", feature = "test-support"))]
fn manifest_unsorted() -> Value {
    let commands: Vec<Value> = CommandId::ALL
        .iter()
        .map(|id| {
            let spec = id.spec();
            json!({
                "id": id.name(),
                "key": spec.key,
                "label": strings::text(spec.label, strings::FALLBACK),
                "icon": spec.icon.name(),
                "availability": spec.availability.to_json(),
                "shortcut": spec.shortcut,
                "destructive": spec.destructive,
            })
        })
        .collect();
    let (settings, settings_pages) = manifest_settings();
    let surfaces: Vec<Value> = SurfaceId::ALL
        .iter()
        .map(|id| {
            let placements: Vec<Value> = placements(*id)
                .iter()
                .map(|placement| {
                    json!({
                        "group": placement.group,
                        "order": placement.order,
                        "command": placement.command.name(),
                        "availability": placement.availability.to_json(),
                    })
                })
                .collect();
            json!({
                "id": id.name(),
                "key": id.key(),
                "kind": id.kind().name(),
                "placements": placements,
            })
        })
        .collect();
    let screens: Vec<Value> = ScreenId::ALL
        .iter()
        .map(|id| {
            json!({
                "id": id.name(),
                "key": id.key(),
                "title": id.title().to_json(),
                "surfaces": id.surfaces().iter().map(|surface| surface.name()).collect::<Vec<_>>(),
                "sheets": id.sheets().iter().map(|surface| surface.name()).collect::<Vec<_>>(),
            })
        })
        .collect();
    let closed_kinds: serde_json::Map<String, Value> = CLOSED_KINDS
        .iter()
        .map(|kind| (kind.name.to_owned(), json!(kind.variants)))
        .collect();
    let capabilities: serde_json::Map<String, Value> = capabilities::PLATFORMS
        .iter()
        .map(|platform| {
            let has: Vec<&str> = Capability::ALL
                .iter()
                .filter(|capability| Capabilities::for_platform(*platform).has(**capability))
                .map(|capability| capability.name())
                .collect();
            (
                capabilities::platform_name(*platform).to_owned(),
                json!(has),
            )
        })
        .collect();
    let walk = walk::manifest();
    let strings: serde_json::Map<String, Value> = TextId::ALL
        .iter()
        .map(|id| {
            (
                id.key().to_owned(),
                json!(strings::text(*id, strings::FALLBACK)),
            )
        })
        .collect();
    let icons: Vec<Value> = IconId::ALL
        .iter()
        .map(|icon| json!({ "id": icon.name(), "stem": icon.stem() }))
        .collect();
    json!({
        "capabilities": capabilities,
        "closed_kinds": closed_kinds,
        "commands": commands,
        "icons": icons,
        "screens": screens,
        "settings": settings,
        "settings_pages": settings_pages,
        "strings": strings,
        "surfaces": surfaces,
        "walk": walk,
    })
}

/// The settings schema and its pages, as the manifest records them.
#[cfg(any(feature = "parity-walk", feature = "test-support"))]
fn manifest_settings() -> (Vec<Value>, Vec<Value>) {
    let settings = SETTINGS
        .iter()
        .map(|setting| {
            json!({
                "id": setting.id.name(),
                "key": setting.key,
                "page": setting.page.key(),
                "group": setting.group.map(TextId::key),
                "order": setting.order,
                "label": setting.label.key(),
                "kind": setting.kind.to_json(),
                "default": setting.default.to_json(),
                "availability": setting.availability.to_json(),
            })
        })
        .collect();
    let pages = SettingsPageId::ALL
        .iter()
        .map(|page| json!({ "key": page.key(), "title": page.title().key() }))
        .collect();
    (settings, pages)
}
