//! The hardware keyboard's shortcuts (capability `Shortcuts`): one table for both apps.
//!
//! The modifier `primary` is the platform's: ⌘ on iOS, Ctrl on Android, as `secondary` is on the
//! desktop. Shortcuts of the `App` scope go back to the core as `Action::Shortcut`, which decides
//! what they do; `ShellView::shortcuts` lists the ones that apply now, so a shell catches a key
//! only when it does something. The other scopes belong to a focused control (the note's text
//! view, the search field, the task sheet, a Base cell) and act on it: the editor's go to
//! `EditorSession::command`, the others are the control's own moves.

use crate::catalog::{CommandId, ScreenId};
use crate::strings::{self, TextId};
use crate::update::{Outbox, State};
use crate::view::Action;

/// What a shortcut does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum ShortcutId {
    NoteNew,
    FolderNew,
    /// Opens search, from anywhere but a note in editing.
    Search,
    /// Edit, or back to reading (a note, a Base's definition).
    EditToggle,
    NavBack,
    NavForward,
    SettingsOpen,
    /// Closes search or the drawer.
    Dismiss,
    BaseViewPrevious,
    BaseViewNext,
    /// Focuses the todo list's "Search tasks…" field (the shell's).
    TodoSearch,
    /// Focuses the todo list's add field (the shell's).
    TodoAdd,
    EditorBold,
    EditorItalic,
    EditorWikilink,
    EditorUndo,
    EditorRedo,
    EditorDone,
    SearchUp,
    SearchDown,
    /// Opens the selected result, or lowers the keyboard when none is selected.
    SearchOpen,
    SearchClose,
    PriorityUp,
    PriorityDown,
    CellCommit,
    CellCancel,
}

/// Where a shortcut is caught.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum ShortcutScope {
    /// The window: `ShellView::shortcuts`, sent back as `Action::Shortcut`.
    App,
    /// The note's (or a Base definition's) text view: `EditorSession::command(command)`.
    Editor,
    /// The search field.
    Search,
    /// The task sheet.
    TodoTask,
    /// A Base cell's field.
    Cell,
}

/// A key, without its modifiers.
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum ShortcutKey {
    /// A character key, lowercase: `"n"`, `","`.
    Character {
        character: String,
    },
    Escape,
    Return,
    Up,
    Down,
    Left,
    Right,
}

/// One key binding.
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Record)]
pub struct Shortcut {
    pub id: ShortcutId,
    pub scope: ShortcutScope,
    pub key: ShortcutKey,
    /// ⌘ on iOS, Ctrl on Android.
    pub primary: bool,
    pub shift: bool,
    pub alt: bool,
    /// The editor command it runs (`Editor` scope).
    pub command: Option<CommandId>,
    /// Its name in the system's shortcut list.
    pub label: String,
}

struct Binding {
    id: ShortcutId,
    scope: ShortcutScope,
    key: Key,
    primary: bool,
    shift: bool,
    alt: bool,
}

#[derive(Clone, Copy)]
enum Key {
    Character(&'static str),
    Escape,
    Return,
    Up,
    Down,
    Left,
    Right,
}

/// Modifiers: (primary, Shift, Alt).
type Modifiers = (bool, bool, bool);
const NONE: Modifiers = (false, false, false);
const P: Modifiers = (true, false, false);
const PS: Modifiers = (true, true, false);
const PA: Modifiers = (true, false, true);
const A: Modifiers = (false, false, true);

const fn bind(id: ShortcutId, scope: ShortcutScope, key: Key, modifiers: Modifiers) -> Binding {
    Binding {
        id,
        scope,
        key,
        primary: modifiers.0,
        shift: modifiers.1,
        alt: modifiers.2,
    }
}

use Key::{Character as C, Down, Escape, Left, Return, Right, Up};
use ShortcutId as I;
use ShortcutScope as S;

/// The table, in the order of the system's shortcut list.
/// The keys are both apps' (iOS ⌘K, Android Ctrl+F and Ctrl+P all open search) and the
/// desktop's where they agree.
const TABLE: &[Binding] = &[
    bind(I::NoteNew, S::App, C("n"), P),
    bind(I::FolderNew, S::App, C("n"), PS),
    bind(I::Search, S::App, C("f"), PS),
    bind(I::Search, S::App, C("k"), P),
    bind(I::Search, S::App, C("p"), P),
    bind(I::Search, S::App, C("f"), P),
    bind(I::EditToggle, S::App, C("e"), P),
    bind(I::NavBack, S::App, Left, A),
    bind(I::NavForward, S::App, Right, A),
    bind(I::SettingsOpen, S::App, C(","), P),
    bind(I::Dismiss, S::App, Escape, NONE),
    bind(I::BaseViewPrevious, S::App, Left, PA),
    bind(I::BaseViewNext, S::App, Right, PA),
    bind(I::TodoSearch, S::App, C("f"), P),
    bind(I::TodoAdd, S::App, C("n"), P),
    bind(I::EditorBold, S::Editor, C("b"), P),
    bind(I::EditorItalic, S::Editor, C("i"), P),
    bind(I::EditorWikilink, S::Editor, C("k"), P),
    bind(I::EditorUndo, S::Editor, C("z"), P),
    bind(I::EditorRedo, S::Editor, C("z"), PS),
    bind(I::EditorRedo, S::Editor, C("y"), P),
    bind(I::EditorDone, S::Editor, C("e"), P),
    bind(I::EditorDone, S::Editor, Escape, NONE),
    bind(I::SearchUp, S::Search, Up, NONE),
    bind(I::SearchDown, S::Search, Down, NONE),
    bind(I::SearchOpen, S::Search, Return, NONE),
    bind(I::SearchClose, S::Search, Escape, NONE),
    bind(I::PriorityUp, S::TodoTask, Up, A),
    bind(I::PriorityDown, S::TodoTask, Down, A),
    bind(I::CellCommit, S::Cell, Return, NONE),
    bind(I::CellCancel, S::Cell, Escape, NONE),
];

impl ShortcutId {
    /// Its name in the system's shortcut list.
    #[must_use]
    pub const fn label(self) -> TextId {
        match self {
            Self::NoteNew => TextId::ShortcutNoteNew,
            Self::FolderNew => TextId::ShortcutFolderNew,
            Self::Search => TextId::ShortcutSearch,
            Self::EditToggle => TextId::ShortcutEditToggle,
            Self::NavBack => TextId::ShortcutNavBack,
            Self::NavForward => TextId::ShortcutNavForward,
            Self::SettingsOpen => TextId::ShortcutSettingsOpen,
            Self::Dismiss => TextId::ShortcutDismiss,
            Self::BaseViewPrevious => TextId::ShortcutBaseViewPrevious,
            Self::BaseViewNext => TextId::ShortcutBaseViewNext,
            Self::TodoSearch => TextId::ShortcutTodoSearch,
            Self::TodoAdd => TextId::ShortcutTodoAdd,
            Self::EditorBold => TextId::CommandEditorBold,
            Self::EditorItalic => TextId::CommandEditorItalic,
            Self::EditorWikilink => TextId::CommandEditorWikilink,
            Self::EditorUndo => TextId::CommandEditorUndo,
            Self::EditorRedo => TextId::CommandEditorRedo,
            Self::EditorDone => TextId::CommandEditorDone,
            Self::SearchUp => TextId::ShortcutSearchUp,
            Self::SearchDown => TextId::ShortcutSearchDown,
            Self::SearchOpen => TextId::ShortcutSearchOpen,
            Self::SearchClose => TextId::ShortcutSearchClose,
            Self::PriorityUp => TextId::ShortcutPriorityUp,
            Self::PriorityDown => TextId::ShortcutPriorityDown,
            Self::CellCommit => TextId::ShortcutCellCommit,
            Self::CellCancel => TextId::ShortcutCellCancel,
        }
    }

    /// The editor command an `Editor` shortcut runs.
    #[must_use]
    pub const fn command(self) -> Option<CommandId> {
        match self {
            Self::EditorBold => Some(CommandId::EditorBold),
            Self::EditorItalic => Some(CommandId::EditorItalic),
            Self::EditorWikilink => Some(CommandId::EditorWikilink),
            Self::EditorUndo => Some(CommandId::EditorUndo),
            Self::EditorRedo => Some(CommandId::EditorRedo),
            Self::EditorDone => Some(CommandId::EditorDone),
            _ => None,
        }
    }
}

fn resolve(binding: &Binding, locale: &str) -> Shortcut {
    Shortcut {
        id: binding.id,
        scope: binding.scope,
        key: match binding.key {
            Key::Character(character) => ShortcutKey::Character {
                character: character.to_owned(),
            },
            Key::Escape => ShortcutKey::Escape,
            Key::Return => ShortcutKey::Return,
            Key::Up => ShortcutKey::Up,
            Key::Down => ShortcutKey::Down,
            Key::Left => ShortcutKey::Left,
            Key::Right => ShortcutKey::Right,
        },
        primary: binding.primary,
        shift: binding.shift,
        alt: binding.alt,
        command: binding.id.command(),
        label: strings::text(binding.id.label(), locale).to_owned(),
    }
}

/// The whole table: the scopes a focused control handles take theirs from it.
#[must_use]
pub fn table(locale: &str) -> Vec<Shortcut> {
    TABLE
        .iter()
        .map(|binding| resolve(binding, locale))
        .collect()
}

/// The `App` shortcuts that do something now, for `ShellView::shortcuts`.
#[must_use]
pub fn active(state: &State) -> Vec<Shortcut> {
    TABLE
        .iter()
        .filter(|binding| binding.scope == ShortcutScope::App && applies(state, binding))
        .map(|binding| resolve(binding, &state.config.locale))
        .collect()
}

fn enabled(state: &State, command: CommandId) -> bool {
    crate::document::bars_view(state)
        .bar
        .items
        .iter()
        .any(|item| item.command == command && item.enabled)
}

fn applies(state: &State, binding: &Binding) -> bool {
    if state.vault.is_none() || state.sheet.is_some() || !state.settings.is_empty() {
        return false;
    }
    if state.search_open || state.drawer_open {
        return binding.id == ShortcutId::Dismiss;
    }
    let screen = crate::document::screen(state);
    if matches!(
        screen,
        Some(ScreenId::NoteEditing | ScreenId::BaseDefinition)
    ) {
        return binding.id == ShortcutId::EditToggle;
    }
    let writable = crate::files::writable(state);
    let todo = crate::todo::shown(state);
    let base = crate::base::shown(state);
    let ctrl_f = matches!(binding.key, Key::Character("f")) && !binding.shift;
    let ctrl_n = matches!(binding.key, Key::Character("n")) && !binding.shift;
    match binding.id {
        // In a todo list, ⌘N adds a task and ⌘F searches the tasks.
        ShortcutId::NoteNew => writable && !(ctrl_n && todo.is_some()),
        ShortcutId::FolderNew => writable,
        ShortcutId::Search => !(ctrl_f && todo.is_some()),
        ShortcutId::EditToggle => {
            enabled(state, CommandId::NoteEdit)
                || (base.is_some_and(|base| base.cell.is_none())
                    && enabled(state, CommandId::BaseEditDefinition))
        }
        ShortcutId::NavBack | ShortcutId::NavForward | ShortcutId::SettingsOpen => true,
        ShortcutId::BaseViewPrevious | ShortcutId::BaseViewNext => {
            base.is_some_and(|base| base.cell.is_none())
        }
        ShortcutId::TodoSearch => todo.is_some(),
        ShortcutId::TodoAdd => todo.is_some() && writable,
        _ => false,
    }
}

/// `Action::Shortcut`: what an `App` shortcut does, when it applies.
pub fn run(state: &mut State, id: ShortcutId, out: &mut Outbox) {
    let applies = TABLE.iter().any(|binding| {
        binding.id == id && binding.scope == ShortcutScope::App && applies(state, binding)
    });
    if !applies {
        return;
    }
    let action = match id {
        ShortcutId::NoteNew => Action::Command {
            id: CommandId::FileNewNote,
        },
        ShortcutId::FolderNew => Action::Command {
            id: CommandId::FileNewFolder,
        },
        ShortcutId::Search => {
            state.search_open = true;
            crate::search::reset(state, out);
            return;
        }
        ShortcutId::EditToggle => match crate::document::screen(state) {
            Some(ScreenId::NoteEditing | ScreenId::BaseDefinition) => Action::EditorKeyboardDone,
            Some(ScreenId::NoteReading) => Action::Command {
                id: CommandId::NoteEdit,
            },
            _ => Action::Command {
                id: CommandId::BaseEditDefinition,
            },
        },
        ShortcutId::NavBack => Action::Command {
            id: CommandId::NavBack,
        },
        ShortcutId::NavForward => Action::Command {
            id: CommandId::NavForward,
        },
        ShortcutId::SettingsOpen => Action::Command {
            id: CommandId::SettingsOpen,
        },
        ShortcutId::Dismiss => Action::Dismiss,
        ShortcutId::BaseViewPrevious => Action::BaseViewStep { forward: false },
        ShortcutId::BaseViewNext => Action::BaseViewStep { forward: true },
        // The shell's own fields, and the focused controls' keys.
        _ => return,
    };
    crate::update::action_event(state, &action, out);
}
