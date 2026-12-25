use std::rc::Rc;

use gpui_kit::{KeyBinding, KeyBindingContextPredicate};

use super::ShortcutZone;
use super::definitions::{ShortcutDefinition, shortcut_table};
use crate::app::actions::{
    AddSubtask, Bold, CollapseTask, DeleteTask, EditTaskDate, ExpandTask, InsertWikiLink, Italic,
    LowerPriority, NewTask, NextView, PreviousView, RaisePriority, ResetZoom, SearchTasks,
    ToggleTask, ZoomIn, ZoomOut,
};

shortcut_table!(
    pub(super) const DOCUMENT_SHORTCUTS:
    // Note
    ("bold", "Note", "secondary-b", [Note], "Bold", Bold),
    ("italic", "Note", "secondary-i", [Note], "Italic", Italic),
    (
        "insert-wiki-link",
        "Note",
        "secondary-k",
        [Note],
        "Insert wiki link",
        InsertWikiLink
    ),
    // Todo list
    (
        "toggle-task",
        "Todo list",
        "enter",
        [TodoList],
        "Complete task",
        ToggleTask
    ),
    (
        "add-subtask",
        "Todo list",
        "shift-enter",
        [TodoList],
        "Add subtask",
        AddSubtask
    ),
    (
        "delete-task",
        "Todo list",
        "secondary-shift-backspace",
        [TodoList],
        "Delete task",
        DeleteTask
    ),
    (
        "search-tasks",
        "Todo list",
        "secondary-f",
        [TodoList],
        "Search tasks",
        SearchTasks
    ),
    (
        "new-task",
        "Todo list",
        "secondary-n",
        [TodoList],
        "New task",
        NewTask
    ),
    (
        "raise-priority",
        "Todo list",
        "alt-up",
        [TodoList],
        "Raise priority",
        RaisePriority
    ),
    (
        "lower-priority",
        "Todo list",
        "alt-down",
        [TodoList],
        "Lower priority",
        LowerPriority
    ),
    (
        "edit-task-date",
        "Todo list",
        "secondary-d",
        [TodoList],
        "Edit date",
        EditTaskDate
    ),
    (
        "collapse-task",
        "Todo list",
        "secondary-alt-up",
        [TodoList],
        "Collapse subtasks",
        CollapseTask
    ),
    (
        "expand-task",
        "Todo list",
        "secondary-alt-down",
        [TodoList],
        "Expand subtasks",
        ExpandTask
    ),
    // Base
    (
        "next-view",
        "Base",
        "secondary-alt-right",
        [Base],
        "Next view",
        NextView
    ),
    (
        "previous-view",
        "Base",
        "secondary-alt-left",
        [Base],
        "Previous view",
        PreviousView
    ),
    (
        "zoom-in",
        "Base",
        "secondary-=",
        [Base],
        "Zoom in graph",
        ZoomIn
    ),
    (
        "zoom-out",
        "Base",
        "secondary--",
        [Base],
        "Zoom out graph",
        ZoomOut
    ),
    (
        "reset-zoom",
        "Base",
        "secondary-alt-0",
        [Base],
        "Reset graph zoom",
        ResetZoom
    ),
);
