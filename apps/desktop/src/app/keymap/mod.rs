mod definitions;
mod document_shortcuts;
mod keystroke;
mod registry;

use gpui_kit::App;

use datalith_ui::contexts::{BASE_CONTEXT, NOTE_CONTEXT, TODO_LIST_CONTEXT};

pub use keystroke::{
    captured_binding, display_binding, display_binding_or_unbound, parse_keystroke,
};
pub use registry::ShortcutRegistry;

/// Key context of the main view. Shortcuts anchored here rank below the
/// bindings of a focused text field, so the field keeps its keys.
pub const WORKSPACE_CONTEXT: &str = "Workspace";
/// Key context of the file tree in the sidebar.
pub const FILE_TREE_CONTEXT: &str = "FileTree";

/// Where a shortcut applies.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ShortcutZone {
    /// Everywhere in the workspace.
    Global,
    /// In the sidebar's file tree, which has no text field except while
    /// renaming, so a key needs no modifier there.
    Sidebar,
    /// In a note, in edit and view modes.
    Note,
    /// In a todo list.
    TodoList,
    /// In a base, in edit and view modes.
    Base,
}

impl ShortcutZone {
    /// The key context predicate that enables a shortcut in this zone.
    /// Every zone sits above a text field in the context stack, so the
    /// field's own bindings win on a conflict.
    pub(super) const fn predicate(self) -> &'static str {
        match self {
            Self::Global => WORKSPACE_CONTEXT,
            Self::Sidebar => FILE_TREE_CONTEXT,
            Self::Note => NOTE_CONTEXT,
            Self::TodoList => TODO_LIST_CONTEXT,
            Self::Base => BASE_CONTEXT,
        }
    }

    /// The name stored in the settings.
    pub(super) const fn id(self) -> &'static str {
        match self {
            Self::Global => "global",
            Self::Sidebar => "sidebar",
            Self::Note => "note",
            Self::TodoList => "todo-list",
            Self::Base => "base",
        }
    }

    /// The name shown in the Shortcuts tab.
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Global => "Everywhere",
            Self::Sidebar => "Sidebar",
            Self::Note => "Notes",
            Self::TodoList => "Todo lists",
            Self::Base => "Bases",
        }
    }

    /// Whether `keys` can act in this zone. Focus is almost always in a text
    /// field of a note or a todo list, so a key needs a modifier there, or
    /// must be a function key.
    pub(crate) fn accepts(self, keys: &str) -> bool {
        if !matches!(self, Self::Note | Self::TodoList) {
            return true;
        }
        let Ok(keystroke) = parse_keystroke(keys) else {
            return false;
        };
        let modifiers = keystroke.modifiers;
        !keystroke::types_character(keys)
            && (modifiers.modified() || keystroke::is_function_key(&keystroke.key))
    }

    pub(super) fn from_id(id: &str) -> Option<Self> {
        [
            Self::Global,
            Self::Sidebar,
            Self::Note,
            Self::TodoList,
            Self::Base,
        ]
        .into_iter()
        .find(|zone| zone.id() == id)
    }
}

/// A shortcut with its effective binding after applying user overrides.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Shortcut {
    pub(super) id: &'static str,
    pub(super) category: &'static str,
    pub(super) description: &'static str,
    pub(super) binding: Option<String>,
    pub(super) zone: ShortcutZone,
    pub(super) zones: &'static [ShortcutZone],
}

impl Shortcut {
    pub(crate) const fn zone(&self) -> ShortcutZone {
        self.zone
    }

    /// The zones the user can choose from, starting with the default.
    pub(crate) const fn zones(&self) -> &'static [ShortcutZone] {
        self.zones
    }

    pub(crate) const fn id(&self) -> &'static str {
        self.id
    }

    pub(crate) const fn category(&self) -> &'static str {
        self.category
    }

    pub(crate) const fn description(&self) -> &'static str {
        self.description
    }

    pub(crate) fn binding(&self) -> Option<&str> {
        self.binding.as_deref()
    }
}

pub fn register(cx: &mut App) {
    ShortcutRegistry::new().install(cx);
}
