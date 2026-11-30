//! One bar model for both hosts. Rust decides which commands a screen offers
//! and the two facts that place them: whether the window is wide enough for
//! the browser beside the document, and whether the software keyboard is up.
//!
//! A bar holds its commands directly, each as its own button: there is no
//! overflow menu. A screen therefore offers the few commands people use on
//! it every day, and none that another control on the same screen already
//! offers. Moving and duplicating a file are rarer: they stay in the menu
//! of its row in the folder.
//!
//! - The title and the primary action (Edit or Done) at the top; Back,
//!   Forward and the commands in a bottom bar within thumb reach, at every
//!   width. The keyboard covers that bar, so it steps aside while the
//!   keyboard is up.
//! - Regular (a tablet, an open foldable): the toggle of the browser beside
//!   the document leads that bar, next to Back and Forward.
//!
//! The sidebar is where places start: opening a file from it or from search
//! leaves no way back. Back returns along the links followed from inside the
//! content; Forward redoes a step Back undid, and following a new link
//! forgets it, as a browser does. On a screen that shows the vault both keep
//! their place in the bar, greyed while they lead nowhere, so the bar never
//! shifts. A page or a form has no bottom bar: the platform's Back leaves it.
//!
//! `UIKit` draws the bars natively (on the iPhone Duo the system moves them
//! into its vertical bar); Android draws them in GPUI: see `bar.rs`. Hosts
//! reply with stable ids, so a translated label can never select the wrong
//! action.
use super::navigation::Surface;
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Back,
    Forward,
    ToggleMode,
    EditDefinition,
    NewNote,
    NewTodo,
    NewBase,
    NewFolder,
    Rename,
    Move,
    Duplicate,
    Delete,
    CopyPath,
    Settings,
    RemoveRecent,
    ToggleSidebar,
    TaskFilter,
    TaskSort,
    NewCard,
    GraphFit,
    GraphFind,
    GraphZoomOut,
    GraphZoomIn,
}

impl Command {
    const ALL: [Self; 23] = [
        Self::Back,
        Self::Forward,
        Self::ToggleMode,
        Self::EditDefinition,
        Self::NewNote,
        Self::NewTodo,
        Self::NewBase,
        Self::NewFolder,
        Self::Rename,
        Self::Move,
        Self::Duplicate,
        Self::Delete,
        Self::CopyPath,
        Self::Settings,
        Self::RemoveRecent,
        Self::ToggleSidebar,
        Self::TaskFilter,
        Self::TaskSort,
        Self::NewCard,
        Self::GraphFit,
        Self::GraphFind,
        Self::GraphZoomOut,
        Self::GraphZoomIn,
    ];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Back => "back",
            Self::Forward => "forward",
            Self::ToggleMode => "toggle-mode",
            Self::EditDefinition => "edit-definition",
            Self::NewNote => "new-note",
            Self::NewTodo => "new-todo",
            Self::NewBase => "new-base",
            Self::NewFolder => "new-folder",
            Self::Rename => "rename",
            Self::Move => "move",
            Self::Duplicate => "duplicate",
            Self::Delete => "delete",
            Self::CopyPath => "copy-path",
            Self::Settings => "settings",
            Self::RemoveRecent => "remove-recent",
            Self::ToggleSidebar => "toggle-sidebar",
            Self::TaskFilter => "task-filter",
            Self::TaskSort => "task-sort",
            Self::NewCard => "new-card",
            Self::GraphFit => "graph-fit",
            Self::GraphFind => "graph-find",
            Self::GraphZoomOut => "graph-zoom-out",
            Self::GraphZoomIn => "graph-zoom-in",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.id() == id)
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Back => "Back",
            Self::Forward => "Forward",
            Self::ToggleMode => "Edit",
            Self::EditDefinition => "Edit definition…",
            Self::NewNote => "New note",
            Self::NewTodo => "New todo list",
            Self::NewBase => "New base",
            Self::NewFolder => "New folder",
            Self::Rename => "Rename…",
            Self::Move => "Move…",
            Self::Duplicate => "Duplicate",
            Self::Delete => "Delete",
            Self::CopyPath => "Copy vault-relative path",
            Self::Settings => "Settings",
            Self::RemoveRecent => "Remove from recents",
            Self::ToggleSidebar => "Hide sidebar",
            Self::TaskFilter => "Filter tasks",
            Self::TaskSort => "Sort tasks",
            Self::NewCard => "New card",
            Self::GraphFit => "Fit graph",
            Self::GraphFind => "Find note",
            Self::GraphZoomOut => "Zoom out",
            Self::GraphZoomIn => "Zoom in",
        }
    }

    /// SF Symbol drawn by `UIKit`. Android uses the Datalith pixel icons.
    pub const fn symbol(self) -> &'static str {
        match self {
            Self::Back => "chevron.backward",
            Self::Forward => "chevron.forward",
            Self::ToggleMode => "pencil",
            Self::EditDefinition => "curlybraces",
            Self::NewNote => "square.and.pencil",
            Self::NewTodo => "checklist",
            Self::NewBase => "tablecells",
            Self::NewFolder => "folder.badge.plus",
            Self::Rename => "character.cursor.ibeam",
            Self::Move => "folder",
            Self::Duplicate => "plus.square.on.square",
            Self::Delete => "trash",
            Self::CopyPath => "doc.on.doc",
            Self::Settings => "gearshape",
            Self::RemoveRecent => "minus.circle",
            Self::ToggleSidebar => "sidebar.left",
            Self::TaskFilter => "line.3.horizontal.decrease",
            Self::TaskSort => "arrow.up.arrow.down",
            Self::NewCard => "plus.rectangle",
            Self::GraphFit => "arrow.up.left.and.arrow.down.right",
            Self::GraphFind => "magnifyingglass",
            Self::GraphZoomOut => "minus.magnifyingglass",
            Self::GraphZoomIn => "plus.magnifyingglass",
        }
    }

    pub const fn destructive(self) -> bool {
        matches!(self, Self::Delete)
    }

    pub const fn item(self) -> Item {
        Item {
            id: self.id(),
            label: self.label(),
            symbol: self.symbol(),
            destructive: self.destructive(),
        }
    }

    /// The pixel icon Android draws beside the command in a sheet, from
    /// `assets/icons`.
    pub const fn pixel_icon(self) -> Option<&'static str> {
        Some(match self {
            Self::NewNote => "note",
            Self::NewTodo => "todo",
            Self::NewBase => "base",
            Self::NewFolder => "folder-plus",
            Self::Rename => "rename",
            Self::Move => "folder",
            Self::Duplicate => "documents",
            Self::CopyPath => "copy",
            Self::Delete => "trash",
            Self::RemoveRecent => "minus",
            _ => return None,
        })
    }

    /// The sections of the sheet a long press opens, in the desktop's order:
    /// create, then edit, then the path, then Delete apart and last, where a
    /// thumb does not land on it by chance. A read-only vault offers only the
    /// path; the top of a vault, only what creates.
    pub fn for_target(target: Target, read_only: bool) -> Vec<Vec<Self>> {
        const CREATE: [Command; 4] = [
            Command::NewNote,
            Command::NewTodo,
            Command::NewBase,
            Command::NewFolder,
        ];
        let edit = vec![Self::Rename, Self::Move, Self::Duplicate];
        match (target, read_only) {
            (Target::Root, true) => Vec::new(),
            (_, true) => vec![vec![Self::CopyPath]],
            (Target::Root, false) => vec![CREATE.to_vec()],
            (Target::Folder, false) => vec![
                CREATE.to_vec(),
                edit,
                vec![Self::CopyPath],
                vec![Self::Delete],
            ],
            (Target::File, false) => vec![edit, vec![Self::CopyPath], vec![Self::Delete]],
        }
    }
}

/// What a long press acts on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// The top of the vault: its name, or the space under the tree.
    Root,
    Folder,
    File,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Item {
    pub id: &'static str,
    pub label: &'static str,
    pub symbol: &'static str,
    pub destructive: bool,
}

/// The document shown by the screen, as far as commands are concerned.
#[derive(Clone, Copy, Debug, Default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent facts about one document"
)]
pub struct DocumentControls {
    pub writable: bool,
    pub can_toggle: bool,
    pub editing: bool,
    /// A Base: its YAML definition is edited from the bar, not a top-level
    /// pencil, so the views stay the primary use.
    pub definition: bool,
    /// What the document shows, which decides the commands of its own.
    pub view: View,
    /// A Markdown note, edited where it is tapped and put back to reading
    /// from its editing bar: its bars hold neither Edit nor Done.
    pub tap_to_edit: bool,
}

/// What a document shows, as far as its commands go.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum View {
    /// A note, an image, plain text.
    #[default]
    Note,
    /// A task list.
    Tasks,
    /// A Base as a table, a list or cards.
    Rows,
    /// A Base as one column of a board. `create`: a card can be added.
    Board { create: bool },
    /// A Base as a graph.
    Graph,
}

/// Facts about the visible screen from which the commands are derived.
#[derive(Clone, Debug)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent facts about one screen"
)]
pub struct Screen {
    pub surface: Surface,
    pub title: Option<String>,
    /// The family of the headings font, in which every title is set.
    pub title_font: String,
    /// Back would leave a page or a form, or return along a link followed.
    pub can_back: bool,
    /// Forward would redo a step Back undid along the links followed.
    pub can_forward: bool,
    pub vault_writable: bool,
    pub document: Option<DocumentControls>,
    /// The software keyboard is on screen.
    pub keyboard: bool,
    /// The browser sits beside the document.
    pub regular: bool,
    /// Whether the browser is shown, where it can be hidden: beside a
    /// document, unless the posture of a foldable keeps it on its own half.
    pub sidebar: Option<bool>,
    /// Two fingers zoom on this host: a graph needs no zoom buttons.
    pub pinch: bool,
    /// The sidebar drawer covers the content: the bar holds its commands.
    pub sidebar_open: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent facts about the bars"
)]
pub struct ScreenControls {
    pub title: Option<String>,
    /// The family of the headings font, in which the title is set.
    pub title_font: String,
    /// Back leads somewhere: it leaves a page or a form, or returns along a
    /// link followed.
    pub back: bool,
    /// Forward leads somewhere: it redoes a step Back undid, on a screen
    /// that shows the vault.
    pub forward: bool,
    /// Back and Forward lead the bottom bar, greyed while they lead nowhere:
    /// on a screen that shows the vault, not over the open sidebar.
    pub arrows: bool,
    pub editing: bool,
    /// The software keyboard is up: a bottom bar steps aside, as the
    /// keyboard would cover it.
    pub keyboard: bool,
    /// The browser can sit beside the document, whose toggle then leads the
    /// bottom bar.
    pub regular: bool,
    /// The screen shows the vault: a folder, a document, or where a deleted
    /// one was. A page or a form shows neither New nor More.
    pub browsing: bool,
    pub primary: Option<Item>,
    /// Shows or hides the browser beside the document.
    pub sidebar: Option<Item>,
    /// The commands of the screen, each a button of the bar, in order.
    pub actions: Vec<Item>,
}

#[cfg_attr(
    all(target_os = "ios", not(test)),
    expect(dead_code, reason = "UIKit reads the model as JSON")
)]
impl ScreenControls {
    pub fn new(screen: &Screen) -> Self {
        if screen.sidebar_open {
            return Self::sidebar(screen);
        }
        let document = screen
            .document
            .filter(|_| screen.surface == Surface::Document);
        let primary = document
            .filter(|d| {
                d.writable && d.can_toggle && !d.tap_to_edit && (d.editing || !d.definition)
            })
            .map(|d| {
                let mut item = Command::ToggleMode.item();
                if d.editing {
                    item.label = "Done";
                    item.symbol = "checkmark";
                }
                item
            });
        let browsing = matches!(
            screen.surface,
            Surface::Folder | Surface::Document | Surface::Deleted
        );
        let actions = if browsing {
            Self::actions(screen, document)
        } else {
            // A page or a form is left before going elsewhere.
            Vec::new()
        };
        let split = screen.regular && browsing;
        let sidebar = screen
            .sidebar
            .filter(|_| split && document.is_some())
            .map(|shown| {
                let mut item = Command::ToggleSidebar.item();
                if !shown {
                    item.label = "Show sidebar";
                }
                item
            });
        Self {
            title: screen.title.clone(),
            title_font: screen.title_font.clone(),
            back: screen.can_back,
            forward: screen.can_forward && browsing,
            arrows: browsing,
            sidebar,
            editing: document.is_some_and(|d| d.editing),
            keyboard: screen.keyboard,
            regular: screen.regular,
            browsing,
            primary,
            actions: actions.into_iter().map(Command::item).collect(),
        }
    }

    /// The bar of the open sidebar drawer: what belongs to the vault, as on
    /// a folder. The title of the document beneath stays, so the bars keep
    /// their place; its own commands return with it.
    fn sidebar(screen: &Screen) -> Self {
        let folder = Screen {
            surface: Surface::Folder,
            document: None,
            can_back: false,
            can_forward: false,
            sidebar_open: false,
            ..screen.clone()
        };
        Self {
            title: screen.title.clone(),
            arrows: false,
            ..Self::new(&folder)
        }
    }

    /// The commands a screen that shows the vault offers, most used first.
    ///
    /// A bar is for what the screen is used for: a folder for the vault, a
    /// note for the note, a task list for its tasks, a Base for its view.
    /// Nothing another control of the screen already offers, and no Delete:
    /// that stays in the menu of the file's row, where it is asked for.
    fn actions(screen: &Screen, document: Option<DocumentControls>) -> Vec<Command> {
        let mut actions = Vec::new();
        // A folder, and any window that shows the folder beside the document,
        // holds what belongs to the vault. A document on a compact screen
        // leaves that one Back away, for what belongs to the document.
        let folder = document.is_none() || screen.regular;
        let note = document.is_none_or(|d| d.view == View::Note);
        if screen.vault_writable && (folder || note) {
            actions.push(Command::NewNote);
        }
        if folder && screen.vault_writable {
            actions.push(Command::NewFolder);
        }
        if let Some(d) = document {
            actions.extend(Self::view_actions(screen, d));
        }
        // The vaults are switched from the vault's name atop the sidebar.
        if folder {
            actions.push(Command::Settings);
        }
        if let Some(d) = document
            && d.writable
            && d.view == View::Note
            && !d.definition
        {
            actions.push(Command::Rename);
        }
        actions
    }

    /// The commands of what a document shows.
    fn view_actions(screen: &Screen, d: DocumentControls) -> Vec<Command> {
        let mut actions = Vec::new();
        match d.view {
            View::Note | View::Rows => {}
            // The field under the list adds a task in one tap: the bar
            // does not repeat it.
            View::Tasks => actions.extend([Command::TaskFilter, Command::TaskSort]),
            View::Board { create } => {
                if create {
                    actions.push(Command::NewCard);
                }
            }
            View::Graph => {
                if !screen.pinch {
                    actions.extend([Command::GraphZoomOut, Command::GraphZoomIn]);
                }
                actions.extend([Command::GraphFit, Command::GraphFind]);
            }
        }
        if d.writable && d.definition && d.can_toggle && !d.editing {
            actions.push(Command::EditDefinition);
        }
        actions
    }

    pub fn commands(&self) -> Vec<Command> {
        self.actions
            .iter()
            .filter_map(|item| Command::from_id(item.id))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(surface: Surface) -> Screen {
        Screen {
            surface,
            title: None,
            title_font: String::new(),
            can_back: false,
            can_forward: false,
            vault_writable: true,
            document: None,
            keyboard: false,
            regular: false,
            sidebar: None,
            pinch: true,
            sidebar_open: false,
        }
    }

    #[test]
    fn every_command_round_trips_through_its_id() {
        for command in Command::ALL {
            assert_eq!(Command::from_id(command.id()), Some(command));
        }
        assert_eq!(Command::from_id("Delete"), None);
    }

    const fn doc(writable: bool, definition: bool) -> DocumentControls {
        DocumentControls {
            writable,
            can_toggle: true,
            editing: false,
            definition,
            view: if definition { View::Rows } else { View::Note },
            tap_to_edit: false,
        }
    }

    const fn base(view: View) -> DocumentControls {
        DocumentControls {
            view,
            ..doc(true, true)
        }
    }

    fn commands(s: &Screen) -> Vec<Command> {
        ScreenControls::new(s).commands()
    }

    use Command::{
        EditDefinition, GraphFind, GraphFit, GraphZoomIn, GraphZoomOut, NewCard, NewFolder,
        NewNote, Rename, Settings, TaskFilter, TaskSort,
    };

    #[test]
    fn the_bars_follow_the_keyboard_and_the_width_not_the_mode() {
        let mut editing = screen(Surface::Document);
        editing.document = Some(DocumentControls {
            writable: true,
            can_toggle: true,
            editing: true,
            definition: false,
            view: View::Note,
            tap_to_edit: false,
        });
        // Editing with the keyboard put away keeps the bottom bar.
        let controls = ScreenControls::new(&editing);
        assert!(controls.editing && !controls.keyboard && !controls.regular);
        editing.keyboard = true;
        editing.regular = true;
        let controls = ScreenControls::new(&editing);
        assert!(controls.keyboard && controls.regular);
    }

    #[test]
    fn a_folder_holds_what_belongs_to_the_vault() {
        let controls = ScreenControls::new(&screen(Surface::Folder));
        assert!(!controls.back && controls.primary.is_none());
        assert_eq!(controls.commands(), [NewNote, NewFolder, Settings]);
        let mut read_only = screen(Surface::Folder);
        read_only.vault_writable = false;
        assert_eq!(ScreenControls::new(&read_only).commands(), [Settings]);
    }

    #[test]
    fn the_arrows_always_lead_the_bar_and_grey_where_they_lead_nowhere() {
        for regular in [false, true] {
            for surface in [Surface::Folder, Surface::Document, Surface::Deleted] {
                let mut s = screen(surface);
                s.regular = regular;
                s.sidebar = regular.then_some(true);
                s.document = (surface == Surface::Document).then_some(doc(true, false));
                // Opened from the sidebar or search: both shown, both greyed.
                let controls = ScreenControls::new(&s);
                assert!(controls.arrows, "{surface:?} regular: {regular}");
                assert!(!controls.back && !controls.forward);
                // Never among the commands: they keep their own place.
                assert!(!controls.commands().contains(&Command::Back));
                assert!(!controls.commands().contains(&Command::Forward));
                // A link followed: Back leads somewhere.
                s.can_back = true;
                let controls = ScreenControls::new(&s);
                assert!(controls.arrows && controls.back && !controls.forward);
                // A step back undone: Forward too.
                s.can_forward = true;
                let controls = ScreenControls::new(&s);
                assert!(controls.arrows && controls.back && controls.forward);
                // Back at the first place: Forward alone.
                s.can_back = false;
                let controls = ScreenControls::new(&s);
                assert!(controls.arrows && !controls.back && controls.forward);
            }
        }
        assert_eq!(Command::from_id("forward"), Some(Command::Forward));
    }

    #[test]
    fn a_wide_document_keeps_the_sidebar_toggle_beside_the_arrows() {
        let mut s = screen(Surface::Document);
        s.regular = true;
        s.sidebar = Some(true);
        s.document = Some(doc(true, false));
        let controls = ScreenControls::new(&s);
        assert!(controls.arrows && controls.sidebar.is_some());
        s.regular = false;
        s.sidebar = None;
        let controls = ScreenControls::new(&s);
        assert!(controls.arrows && controls.sidebar.is_none());
    }

    #[test]
    fn no_arrows_on_a_page_or_the_open_sidebar() {
        let mut s = screen(Surface::Page);
        s.can_back = true;
        s.can_forward = true;
        let controls = ScreenControls::new(&s);
        assert!(!controls.arrows && !controls.forward);
        // The platform's Back leaves it.
        assert!(controls.back);
        let mut s = screen(Surface::Document);
        s.document = Some(doc(true, false));
        s.can_back = true;
        s.can_forward = true;
        s.sidebar_open = true;
        let controls = ScreenControls::new(&s);
        assert!(!controls.arrows && !controls.back && !controls.forward);
    }

    #[test]
    fn a_note_being_read_holds_its_own_commands_and_never_delete() {
        let mut s = screen(Surface::Document);
        s.can_back = true;
        s.title = Some("Welcome.md".into());
        s.document = Some(doc(true, false));
        let controls = ScreenControls::new(&s);
        assert!(controls.back);
        assert_eq!(controls.primary.as_ref().map(|i| i.label), Some("Edit"));
        assert_eq!(controls.commands(), [NewNote, Rename]);
        // Edit is the primary action of the top bar: the bar does not repeat it.
        assert!(!controls.commands().contains(&Command::ToggleMode));
        assert!(!controls.commands().contains(&Command::Delete));
    }

    #[test]
    fn a_markdown_note_is_edited_where_it_is_tapped_without_edit_or_done() {
        let mut s = screen(Surface::Document);
        s.can_back = true;
        s.document = Some(DocumentControls {
            tap_to_edit: true,
            ..doc(true, false)
        });
        let reading = ScreenControls::new(&s);
        assert!(reading.primary.is_none(), "a tap edits the note");
        // The sidebar, a swipe away, shows where the note is.
        assert_eq!(reading.commands(), [NewNote, Rename]);
        s.document = s.document.map(|d| DocumentControls { editing: true, ..d });
        let editing = ScreenControls::new(&s);
        // Done is the last key of the editing bar, by the keyboard.
        assert!(editing.editing && editing.primary.is_none());
        s.regular = true;
        assert!(ScreenControls::new(&s).primary.is_none());
    }

    #[test]
    fn a_task_list_holds_the_commands_of_its_tasks() {
        let mut s = screen(Surface::Document);
        s.document = Some(DocumentControls {
            view: View::Tasks,
            ..doc(true, false)
        });
        assert_eq!(commands(&s), [TaskFilter, TaskSort]);
        // A read-only list can still be filtered and sorted.
        s.vault_writable = false;
        s.document = Some(DocumentControls {
            view: View::Tasks,
            ..doc(false, false)
        });
        assert_eq!(commands(&s), [TaskFilter, TaskSort]);
    }

    #[test]
    fn a_base_holds_the_commands_of_the_view_it_shows() {
        let mut s = screen(Surface::Document);
        s.document = Some(base(View::Rows));
        assert_eq!(commands(&s), [EditDefinition]);
        s.document = Some(base(View::Board { create: true }));
        assert_eq!(commands(&s), [NewCard, EditDefinition]);
        s.document = Some(base(View::Board { create: false }));
        assert!(!commands(&s).contains(&NewCard));
        s.document = Some(base(View::Graph));
        assert_eq!(commands(&s), [GraphFit, GraphFind, EditDefinition]);
        // Where two fingers cannot zoom, buttons do.
        s.pinch = false;
        assert_eq!(
            commands(&s),
            [
                GraphZoomOut,
                GraphZoomIn,
                GraphFit,
                GraphFind,
                EditDefinition
            ]
        );
    }

    #[test]
    fn an_iphone_bar_never_needs_more_than_five_places() {
        for view in [
            View::Note,
            View::Tasks,
            View::Rows,
            View::Board { create: true },
            View::Graph,
        ] {
            let mut s = screen(Surface::Document);
            s.document = Some(DocumentControls {
                view,
                ..doc(true, view != View::Note && view != View::Tasks)
            });
            assert!(commands(&s).len() <= 5, "{view:?}");
        }
        assert!(commands(&screen(Surface::Folder)).len() <= 5);
    }

    #[test]
    fn an_iphone_bar_holds_both_arrows_and_its_commands_in_five_places() {
        // UIKit folds what does not fit into an overflow menu, which the bars
        // never have: Back and Forward always hold two of the five places,
        // greyed or not, whatever else the screen offers.
        let places = |s: &Screen| {
            let controls = ScreenControls::new(s);
            controls.commands().len()
                + 2 * usize::from(controls.arrows)
                + usize::from(controls.sidebar.is_some())
        };
        for writable in [true, false] {
            for surface in [Surface::Folder, Surface::Deleted] {
                let mut s = screen(surface);
                s.vault_writable = writable;
                assert!(places(&s) <= 5, "{surface:?}: {}", places(&s));
            }
            for view in [
                View::Note,
                View::Tasks,
                View::Rows,
                View::Board { create: true },
                View::Graph,
            ] {
                for editing in [false, true] {
                    let mut s = screen(Surface::Document);
                    s.vault_writable = writable;
                    s.document = Some(DocumentControls {
                        editing,
                        view,
                        ..doc(writable, view != View::Note && view != View::Tasks)
                    });
                    let controls = ScreenControls::new(&s);
                    assert!(controls.arrows, "{view:?}");
                    assert!(places(&s) <= 5, "{view:?}: {}", places(&s));
                }
            }
        }
        // The open sidebar holds the vault's commands without the arrows.
        let mut s = screen(Surface::Document);
        s.document = Some(doc(true, false));
        s.sidebar_open = true;
        assert!(places(&s) <= 5);
    }

    #[test]
    fn editing_document_offers_done() {
        let mut s = screen(Surface::Document);
        s.document = Some(DocumentControls {
            writable: true,
            can_toggle: true,
            editing: true,
            definition: false,
            view: View::Note,
            tap_to_edit: false,
        });
        let primary = ScreenControls::new(&s).primary;
        assert!(primary.is_some_and(|i| i.label == "Done" && i.id == "toggle-mode"));
    }

    #[test]
    fn read_only_document_has_no_edit_rename_or_delete() {
        let mut s = screen(Surface::Document);
        s.vault_writable = false;
        s.document = Some(doc(false, false));
        let controls = ScreenControls::new(&s);
        assert!(controls.primary.is_none());
        assert_eq!(controls.commands(), []);
    }

    #[test]
    fn writable_base_edits_its_definition_from_the_bar() {
        let mut s = screen(Surface::Document);
        s.document = Some(doc(true, true));
        let controls = ScreenControls::new(&s);
        assert!(controls.primary.is_none(), "no pencil for a Base");
        assert!(controls.commands().contains(&EditDefinition));
        s.document = s.document.map(|d| DocumentControls { editing: true, ..d });
        let editing = ScreenControls::new(&s);
        assert!(editing.primary.as_ref().is_some_and(|i| i.label == "Done"));
        assert!(!editing.commands().contains(&EditDefinition));
        s.document = Some(doc(false, true));
        assert!(!commands(&s).contains(&EditDefinition));
    }

    #[test]
    fn beside_the_browser_a_document_can_hide_it() {
        let mut s = screen(Surface::Document);
        s.regular = true;
        s.sidebar = Some(true);
        s.document = Some(doc(true, false));
        let controls = ScreenControls::new(&s);
        assert!(!controls.back, "no link followed");
        // One bar for the folder beside the document and for the document;
        // the browser already shows where the document is.
        assert_eq!(controls.commands(), [NewNote, NewFolder, Settings, Rename]);
        assert_eq!(
            controls.sidebar.as_ref().map(|i| (i.id, i.label)),
            Some(("toggle-sidebar", "Hide sidebar"))
        );
        s.sidebar = Some(false);
        let hidden = ScreenControls::new(&s).sidebar;
        assert_eq!(hidden.map(|i| i.label), Some("Show sidebar"));
        // Nothing to hide the browser for without a document, and no toggle
        // where the posture pins the browser to its half.
        s.sidebar = None;
        assert!(ScreenControls::new(&s).sidebar.is_none());
        let mut folder = screen(Surface::Folder);
        folder.regular = true;
        folder.sidebar = Some(true);
        let controls = ScreenControls::new(&folder);
        assert!(!controls.back && controls.sidebar.is_none());
    }

    #[test]
    fn a_page_is_left_with_back_at_any_width() {
        let mut s = screen(Surface::Page);
        s.regular = true;
        s.can_back = true;
        s.sidebar = Some(true);
        let controls = ScreenControls::new(&s);
        assert!(controls.back && controls.sidebar.is_none());
        assert!(!controls.browsing && controls.actions.is_empty());
    }

    #[test]
    fn a_compact_screen_never_offers_the_sidebar() {
        let mut s = screen(Surface::Document);
        s.can_back = true;
        s.document = Some(doc(true, false));
        let controls = ScreenControls::new(&s);
        assert!(controls.back && controls.sidebar.is_none());
    }

    #[test]
    fn no_command_is_offered_twice_on_a_screen() {
        for (surface, doc) in [
            (Surface::Folder, None),
            (Surface::Document, Some(doc(true, false))),
            (Surface::Document, Some(doc(true, true))),
        ] {
            for regular in [false, true] {
                let mut s = screen(surface);
                s.regular = regular;
                s.can_back = true;
                s.document = doc;
                let controls = ScreenControls::new(&s);
                let mut ids: Vec<_> = controls.actions.iter().map(|i| i.id).collect();
                ids.extend(controls.primary.iter().map(|i| i.id));
                let count = ids.len();
                ids.sort_unstable();
                ids.dedup();
                assert_eq!(ids.len(), count);
            }
        }
    }

    #[test]
    fn controls_serialize_for_the_native_host() -> anyhow::Result<()> {
        let mut s = screen(Surface::Document);
        s.title = Some("Welcome.md".into());
        s.document = Some(doc(true, false));
        let json: serde_json::Value = serde_json::to_value(ScreenControls::new(&s))?;
        let at = |pointer| json.pointer(pointer).cloned();
        anyhow::ensure!(at("/title") == Some("Welcome.md".into()));
        anyhow::ensure!(at("/primary/id") == Some("toggle-mode".into()));
        anyhow::ensure!(at("/actions/0/symbol") == Some("square.and.pencil".into()));
        anyhow::ensure!(at("/actions/1/id") == Some("rename".into()));
        anyhow::ensure!(at("/arrows") == Some(true.into()));
        anyhow::ensure!(at("/back") == Some(false.into()));
        Ok(())
    }

    #[test]
    fn the_open_sidebar_holds_the_commands_of_the_vault() {
        let mut s = screen(Surface::Document);
        s.title = Some("Welcome".into());
        s.can_back = true;
        s.document = Some(DocumentControls {
            view: View::Tasks,
            ..doc(true, false)
        });
        s.sidebar_open = true;
        let controls = ScreenControls::new(&s);
        assert_eq!(controls.commands(), [NewNote, NewFolder, Settings]);
        // The title stays; the document's own Edit and Back wait beneath.
        assert_eq!(controls.title.as_deref(), Some("Welcome"));
        assert!(controls.primary.is_none() && !controls.back);
        assert!(controls.commands().len() <= 5);
    }

    #[test]
    fn a_long_press_offers_create_edit_path_then_delete_apart() {
        use Command::{CopyPath, Delete, Duplicate, Move, NewBase, NewTodo};
        let create = vec![NewNote, NewTodo, NewBase, NewFolder];
        assert_eq!(
            Command::for_target(Target::Folder, false),
            [
                create.clone(),
                vec![Rename, Move, Duplicate],
                vec![CopyPath],
                vec![Delete]
            ]
        );
        assert_eq!(
            Command::for_target(Target::File, false),
            [vec![Rename, Move, Duplicate], vec![CopyPath], vec![Delete]]
        );
        assert_eq!(Command::for_target(Target::Root, false), [create]);
    }

    #[test]
    fn a_read_only_vault_offers_only_the_path() {
        for target in [Target::Folder, Target::File] {
            assert_eq!(Command::for_target(target, true), [vec![Command::CopyPath]]);
        }
        assert_eq!(
            Command::for_target(Target::Root, true),
            Vec::<Vec<Command>>::new()
        );
    }

    #[test]
    fn every_sheet_command_has_a_pixel_icon() {
        for target in [Target::Root, Target::Folder, Target::File] {
            for command in Command::for_target(target, false).concat() {
                assert!(command.pixel_icon().is_some(), "{command:?}");
            }
        }
    }
}
