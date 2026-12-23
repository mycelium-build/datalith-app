use std::rc::Rc;

use datalith_ui::contexts::{
    BASE_CONTEXT, BASE_GRAPH_CONTEXT, BASE_VIEWER_CONTEXT, NOTE_CONTEXT, TODO_LIST_CONTEXT,
};
use datalith_ui::modal::MODAL_CONTEXT;
use gpui_kit::{App, KeyBinding, KeyBindingContextPredicate};

use super::keystroke::{same_binding, types_character};
use super::registry::Binding;
use super::{FILE_TREE_CONTEXT, ShortcutZone, WORKSPACE_CONTEXT};
use crate::app::actions::{
    CloseTab, CopyPath, Delete, Duplicate, FocusSidebar, GoBack, GoForward, NewBase, NewFile,
    NewFolder, NewTab, NewTodoList, NextTab, OpenDocumentation, OpenInExplorer, OpenLink,
    OpenSettings, OpenShortcuts, OpenThemes, OpenVault, OpenVaultSelector, PreviousTab, Quit,
    Rename, SelectLastTab, SelectTab1, SelectTab2, SelectTab3, SelectTab4, SelectTab5, SelectTab6,
    SelectTab7, SelectTab8, SortNote, ToggleEditorMode, ToggleQuickSwitcher, ToggleSearch,
    ToggleTheme,
};

/// Representative context stacks, to find where another binding takes a
/// shortcut's keys: a text field's own keys, or a more specific zone.
pub(super) const PLACES: &[(&str, &[&str])] = &[
    ("while typing", &[WORKSPACE_CONTEXT, NOTE_CONTEXT, "Input"]),
    ("in notes", &[WORKSPACE_CONTEXT, NOTE_CONTEXT]),
    (
        "in todo lists",
        &[WORKSPACE_CONTEXT, TODO_LIST_CONTEXT, "Input"],
    ),
    ("in bases", &[WORKSPACE_CONTEXT, BASE_CONTEXT]),
    (
        "in base graphs",
        &[
            WORKSPACE_CONTEXT,
            BASE_CONTEXT,
            BASE_VIEWER_CONTEXT,
            BASE_GRAPH_CONTEXT,
        ],
    ),
    ("in the sidebar", &[WORKSPACE_CONTEXT, FILE_TREE_CONTEXT]),
];

/// Shortcuts whose default keys take precedence over a focused text field,
/// e.g. Open link over the editor's own Cmd/Ctrl+Enter.
const DEFAULTS_OVER_FIELDS: &[&str] = &[
    "open-link",
    "toggle-task",
    "add-subtask",
    "delete-task",
    "search-tasks",
    "search-files",
    "new-task",
    "raise-priority",
    "lower-priority",
    "edit-task-date",
    "collapse-task",
    "expand-task",
];

/// Application-wide shortcuts that stay active in a modal. Every other
/// workspace shortcut is suspended there, so it can't act behind the panel.
const ACTIVE_IN_MODALS: &[&str] = &[
    "quit",
    "open-settings",
    "toggle-theme",
    "quick-switcher",
    "search-files",
];

/// Static shortcut metadata, default binding, and action constructors.
#[derive(Clone, Copy)]
pub(super) struct ShortcutDefinition {
    pub(super) id: &'static str,
    pub(super) category: &'static str,
    pub(super) binding: &'static str, // a string because GPUI represents it like this
    pub(super) zone: ShortcutZone,
    /// The zones the action can act in, starting with `zone`.
    pub(super) zones: &'static [ShortcutZone],
    pub(super) description: &'static str,
    pub(super) action_name: &'static str,
    pub(super) make_binding: fn(&str, &str, &App) -> Option<KeyBinding>,
}

impl ShortcutDefinition {
    /// The context predicate for `keys`. Datalith's own defaults may also
    /// match inside a text field of the zone, at the field's depth, where
    /// they win because they're registered after the component bindings.
    /// Keys that type a character never match inside a text field.
    /// Workspace zones are suspended in modals, except for a few app actions.
    pub(super) fn predicate(&self, binding: &Binding) -> Option<String> {
        let keys = binding.keys.as_deref()?;
        let zone = binding.zone.predicate();
        let zone = if binding.zone == ShortcutZone::Global && !ACTIVE_IN_MODALS.contains(&self.id) {
            format!("{zone} && !{MODAL_CONTEXT}")
        } else {
            zone.to_owned()
        };
        Some(
            if self.is_default(binding) && DEFAULTS_OVER_FIELDS.contains(&self.id) {
                format!("({zone} > Input) || {zone}")
            } else if types_character(keys) {
                format!("{zone} && !Input")
            } else {
                zone
            },
        )
    }

    pub(super) fn default_binding(&self) -> Binding {
        Binding {
            keys: Some(self.binding.to_owned()),
            zone: self.zone,
        }
    }

    pub(super) fn is_default(&self, binding: &Binding) -> bool {
        binding.zone == self.zone
            && binding
                .keys
                .as_deref()
                .is_some_and(|keys| same_binding(keys, self.binding))
    }
}

pub(super) fn all() -> impl Iterator<Item = &'static ShortcutDefinition> + Clone {
    WORKSPACE_SHORTCUTS
        .iter()
        .chain(super::document_shortcuts::DOCUMENT_SHORTCUTS.iter())
}

macro_rules! shortcut_table {
    ($vis:vis const $name:ident: $(($id:literal, $category:literal, $keys:expr, [$zone:ident $(, $zones:ident)*], $description:literal, $action:ident)),* $(,)?) => {
        $vis const $name: &[ShortcutDefinition] = &[
            $(ShortcutDefinition {
                id: $id,
                category: $category,
                binding: $keys,
                zone: ShortcutZone::$zone,
                zones: &[ShortcutZone::$zone $(, ShortcutZone::$zones)*],
                description: $description,
                action_name: concat!("datalith::", stringify!($action)),
                make_binding: |keys, predicate, cx| {
                    let predicate = KeyBindingContextPredicate::parse(predicate).ok()?;
                    KeyBinding::load(keys, Box::new($action), Some(Rc::new(predicate)), false, None, cx).ok()
                },
            }),*
        ];
    };
}

pub(super) use shortcut_table;

shortcut_table!(
    const WORKSPACE_SHORTCUTS:
    // `secondary` resolves to Command on macOS and Ctrl on Linux/Windows.
    // File
    ("quit", "File", "secondary-q", [Global], "Quit", Quit),
    (
        "new-note",
        "File",
        "secondary-n",
        [Global, Sidebar],
        "New note",
        NewFile
    ),
    (
        "new-todo-list",
        "File",
        "secondary-alt-t",
        [Global, Sidebar],
        "New todo list",
        NewTodoList
    ),
    (
        "new-base",
        "File",
        "secondary-alt-b",
        [Global, Sidebar],
        "New base",
        NewBase
    ),
    (
        "new-folder",
        "File",
        "secondary-shift-n",
        [Global, Sidebar],
        "New folder",
        NewFolder
    ),
    ("rename", "File", "f2", [Sidebar, Global], "Rename", Rename),
    (
        "delete",
        "File",
        // The file managers' key: Delete, or Cmd+Backspace in Finder.
        if cfg!(target_os = "macos") {
            "secondary-backspace"
        } else {
            "delete"
        },
        [Sidebar, Global],
        "Delete",
        Delete
    ),
    (
        "duplicate",
        "File",
        "secondary-d",
        [Sidebar, Global],
        "Duplicate",
        Duplicate
    ),
    (
        "sort-note",
        "File",
        "secondary-shift-s",
        [Sidebar, Global],
        "Sort with AI",
        SortNote
    ),
    (
        "open-in-explorer",
        "File",
        "secondary-shift-e",
        [Sidebar, Global],
        "Open in Explorer",
        OpenInExplorer
    ),
    (
        "copy-path",
        "File",
        "secondary-l",
        [Sidebar, Global],
        "Copy path",
        CopyPath
    ),
    // Navigation
    (
        "open-vault",
        "Navigation",
        "secondary-o",
        [Global],
        "Open vault",
        OpenVault
    ),
    (
        "open-vault-selector",
        "Navigation",
        "ctrl-alt-v",
        [Global],
        "Open vault selector",
        OpenVaultSelector
    ),
    (
        "quick-switcher",
        "Navigation",
        "secondary-p",
        [Global],
        "Quick switcher",
        ToggleQuickSwitcher
    ),
    (
        "focus-sidebar",
        "Navigation",
        "secondary-0",
        [Global],
        "Focus sidebar",
        FocusSidebar
    ),
    (
        "navigate-back",
        "Navigation",
        "secondary-[",
        [Global, Sidebar],
        "Navigate back",
        GoBack
    ),
    (
        "navigate-forward",
        "Navigation",
        "secondary-]",
        [Global, Sidebar],
        "Navigate forward",
        GoForward
    ),
    (
        "open-link",
        "Navigation",
        "secondary-enter",
        [Note],
        "Open link",
        OpenLink
    ),
    // Tabs
    (
        "new-tab",
        "Tabs",
        "secondary-t",
        [Global, Sidebar],
        "New tab",
        NewTab
    ),
    (
        "close-tab",
        "Tabs",
        "secondary-w",
        [Global, Sidebar],
        "Close tab",
        CloseTab
    ),
    // Ctrl, not Cmd, on every platform, like browsers.
    (
        "next-tab",
        "Tabs",
        "ctrl-tab",
        [Global, Sidebar],
        "Next tab",
        NextTab
    ),
    (
        "previous-tab",
        "Tabs",
        "ctrl-shift-tab",
        [Global, Sidebar],
        "Previous tab",
        PreviousTab
    ),
    (
        "select-tab-1",
        "Tabs",
        "secondary-1",
        [Global, Sidebar],
        "Select tab 1",
        SelectTab1
    ),
    (
        "select-tab-2",
        "Tabs",
        "secondary-2",
        [Global, Sidebar],
        "Select tab 2",
        SelectTab2
    ),
    (
        "select-tab-3",
        "Tabs",
        "secondary-3",
        [Global, Sidebar],
        "Select tab 3",
        SelectTab3
    ),
    (
        "select-tab-4",
        "Tabs",
        "secondary-4",
        [Global, Sidebar],
        "Select tab 4",
        SelectTab4
    ),
    (
        "select-tab-5",
        "Tabs",
        "secondary-5",
        [Global, Sidebar],
        "Select tab 5",
        SelectTab5
    ),
    (
        "select-tab-6",
        "Tabs",
        "secondary-6",
        [Global, Sidebar],
        "Select tab 6",
        SelectTab6
    ),
    (
        "select-tab-7",
        "Tabs",
        "secondary-7",
        [Global, Sidebar],
        "Select tab 7",
        SelectTab7
    ),
    (
        "select-tab-8",
        "Tabs",
        "secondary-8",
        [Global, Sidebar],
        "Select tab 8",
        SelectTab8
    ),
    (
        "select-last-tab",
        "Tabs",
        "secondary-9",
        [Global, Sidebar],
        "Select last tab",
        SelectLastTab
    ),
    // View
    (
        "search-files",
        "View",
        "secondary-shift-f",
        [Global, Sidebar],
        "Search files",
        ToggleSearch
    ),
    (
        "toggle-editor-mode",
        "View",
        "secondary-e",
        [Global],
        "Toggle edit / view",
        ToggleEditorMode
    ),
    (
        "toggle-theme",
        "View",
        "secondary-shift-d",
        [Global],
        "Toggle theme",
        ToggleTheme
    ),
    (
        "open-settings",
        "View",
        "secondary-,",
        [Global],
        "Open settings",
        OpenSettings
    ),
    (
        "open-themes",
        "View",
        "secondary-alt-,",
        [Global],
        "Open themes",
        OpenThemes
    ),
    (
        "show-shortcuts",
        "View",
        "secondary-/",
        [Global],
        "Open shortcuts",
        OpenShortcuts
    ),
    // Help
    (
        "documentation",
        "Help",
        "f1",
        [Global],
        "Documentation",
        OpenDocumentation
    ),
);
