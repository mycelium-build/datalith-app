use std::path::Path;

use gpui_kit::component::input::{EditorState, RopeExt as _};
use gpui_kit::{
    App, Context, Entity, EventEmitter, FocusHandle, Focusable, InteractiveElement as _,
    IntoElement, ParentElement, Render, Styled, Window, div, prelude::FluentBuilder as _,
};
use serde::{Deserialize, Serialize};

use crate::contexts::{BASE_CONTEXT, NOTE_CONTEXT, TODO_LIST_CONTEXT};
use crate::editors::EditorKind;
use crate::viewers::ViewerKind;
use datalith_vault::VaultCatalog;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReloadOutcome {
    Reloaded,
    Unchanged,
    Unsupported,
}

pub type ReloadAdapter = fn(
    &Path,
    &mut FileHandler,
    &mut Window,
    &mut Context<FileHandler>,
) -> anyhow::Result<ReloadOutcome>;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ViewMode {
    Edit,
    #[default]
    View,
}

pub use crate::todo_txt::TaskDeletion;

pub enum FileHandlerEvent {
    TaskDeleted(TaskDeletion),
    PickTaskDate {
        index: usize,
        description: String,
        date: String,
    },
    ChooseBaseView {
        views: Vec<(String, datalith_core::base::ViewType)>,
        active: Option<String>,
    },
    LinkClicked(String, bool),
    VaultFileRequested(std::path::PathBuf, bool),
    /// A tap on a note being read, on a touch screen: edit it with the
    /// cursor at byte `offset` of its text, whose line was tapped `top`
    /// below the top of the note.
    EditRequested {
        offset: usize,
        top: gpui_kit::Pixels,
    },
}

pub struct FileHandler {
    pub(crate) mode: ViewMode,
    pub(crate) editor: Option<EditorKind>,
    pub(crate) viewer: Option<ViewerKind>,
    read_only: bool,
    reload_adapter: Option<ReloadAdapter>,
}

impl EventEmitter<FileHandlerEvent> for FileHandler {}

impl FileHandler {
    pub fn markdown_link_at_cursor(&self, cx: &App) -> Option<String> {
        let input = self.editor.as_ref()?.as_markdown()?.input().read(cx);
        datalith_core::markdown::find_link_at_offset(&input.value(), input.cursor())
    }

    #[must_use]
    pub fn new(mode: ViewMode, editor: Option<EditorKind>, viewer: Option<ViewerKind>) -> Self {
        Self {
            mode,
            editor,
            viewer,
            read_only: false,
            reload_adapter: None,
        }
    }

    #[must_use]
    pub const fn with_read_only(mut self, read_only: bool) -> Self {
        self.read_only = read_only;
        if read_only {
            self.mode = ViewMode::View;
        }
        self
    }

    pub(crate) fn with_reload_adapter(mut self, reload_adapter: Option<ReloadAdapter>) -> Self {
        self.reload_adapter = reload_adapter;
        self
    }

    /// Reloads the open document using its registered adapter.
    ///
    /// # Errors
    /// Returns an error if the adapter cannot read or parse the updated file.
    pub fn reload_from_disk(
        &mut self,
        path: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<ReloadOutcome> {
        let Some(reload) = self.reload_adapter else {
            return Ok(ReloadOutcome::Unsupported);
        };
        let outcome = reload(path, self, window, cx)?;
        if outcome == ReloadOutcome::Reloaded {
            if let Some(viewer) = &self.viewer {
                viewer.refresh(cx);
            }
            cx.notify();
        }
        Ok(outcome)
    }

    pub fn dismiss_view_control(&self, window: &mut Window, cx: &mut App) -> bool {
        if let Some(EditorKind::TodoTxt(tasks)) = &self.editor {
            return tasks.dismiss_sheet(window, cx);
        }
        self.mode == ViewMode::View
            && matches!(&self.viewer, Some(ViewerKind::Base(base)) if base.dismiss_control(cx))
    }

    #[must_use]
    pub fn is_editing(&self) -> bool {
        self.mode == ViewMode::Edit
    }

    #[must_use]
    pub const fn mode(&self) -> ViewMode {
        self.mode
    }

    #[must_use]
    pub const fn can_toggle_mode(&self) -> bool {
        !self.read_only && self.editor.is_some() && self.viewer.is_some()
    }

    #[must_use]
    pub const fn is_read_only(&self) -> bool {
        self.read_only
    }

    pub fn set_mode(&mut self, mode: ViewMode, cx: &mut Context<Self>) {
        let mode = if self.read_only {
            ViewMode::View
        } else {
            match (self.editor.is_some(), self.viewer.is_some()) {
                (true, true) | (false, false) => mode,
                (true, false) => ViewMode::Edit,
                (false, true) => ViewMode::View,
            }
        };
        if self.mode == mode {
            return;
        }
        if mode == ViewMode::View
            && let Some(viewer) = &self.viewer
        {
            viewer.refresh(cx);
        }
        self.keep_place(mode, cx);
        self.mode = mode;
        cx.notify();
    }

    /// Edits the note with the cursor at byte `offset`, its line kept `top`
    /// below the top of the view: where the reader tapped. Does nothing when
    /// the document cannot be edited.
    pub fn edit_at(&mut self, offset: usize, top: gpui_kit::Pixels, cx: &mut Context<Self>) {
        if !self.can_toggle_mode() || self.mode == ViewMode::Edit {
            return;
        }
        let Some(input) = self.input().cloned() else {
            return;
        };
        self.mode = ViewMode::Edit;
        let laid_out = input.update(cx, |state, cx| {
            let text = state.value();
            let mut offset = offset.min(text.len());
            while !text.is_char_boundary(offset) {
                offset = offset.saturating_sub(1);
            }
            state.set_selected_range(offset..offset, cx);
            scroll_line_to(state, offset, top, cx)
        });
        if !laid_out {
            cx.spawn(async move |_, cx| {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(50))
                    .await;
                input.update(cx, |state, cx| {
                    let offset = state.cursor();
                    scroll_line_to(state, offset, top, cx);
                });
            })
            .detach();
        }
        cx.notify();
    }

    /// Keeps a note's place across a switch to `mode`: editing opens at the
    /// block being read, and reading at the block being edited.
    fn keep_place(&self, mode: ViewMode, cx: &mut Context<Self>) {
        let (Some(ViewerKind::Markdown(viewer)), Some(input)) = (&self.viewer, self.input()) else {
            return;
        };
        match mode {
            ViewMode::Edit => {
                let Some(offset) = viewer.reading_offset(cx) else {
                    return;
                };
                let laid_out = input.update(cx, |state, cx| {
                    state.set_selected_range(offset..offset, cx);
                    scroll_line_to_top(state, offset, cx)
                });
                // An editor never shown yet has no lines to measure: it
                // puts the line at the top after its first frame.
                if !laid_out {
                    let input = input.clone();
                    cx.spawn(async move |_, cx| {
                        cx.background_executor()
                            .timer(std::time::Duration::from_millis(50))
                            .await;
                        input.update(cx, |state, cx| {
                            scroll_line_to_top(state, offset, cx);
                        });
                    })
                    .detach();
                }
            }
            ViewMode::View => viewer.show_offset(input.read(cx).cursor(), cx),
        }
    }

    pub fn set_vault_catalog(&mut self, catalog: VaultCatalog, cx: &mut Context<Self>) {
        if let Some(editor) = &mut self.editor {
            editor.set_vault_catalog(catalog.clone(), cx);
        }
        if let Some(viewer) = &self.viewer {
            viewer.set_vault_catalog(catalog, cx);
        }
    }

    /// The shortcut zone of this document, in both modes.
    const fn key_context(&self) -> Option<&'static str> {
        match (&self.editor, &self.viewer) {
            (Some(EditorKind::TodoTxt(_)), _) => Some(TODO_LIST_CONTEXT),
            (Some(EditorKind::Base(_)), _) | (_, Some(ViewerKind::Base(_))) => Some(BASE_CONTEXT),
            (Some(EditorKind::Markdown(_) | EditorKind::PlainText(_)), _)
            | (_, Some(ViewerKind::Markdown(_))) => Some(NOTE_CONTEXT),
            _ => None,
        }
    }

    #[must_use]
    pub fn input(&self) -> Option<&Entity<EditorState>> {
        self.editor.as_ref().and_then(|e| e.input())
    }

    pub(crate) fn focus_handle(&self, cx: &App) -> FocusHandle {
        match self.mode {
            ViewMode::Edit => self
                .editor
                .as_ref()
                .map_or_else(|| cx.focus_handle(), |e| e.focus_handle(cx)),
            ViewMode::View => self
                .viewer
                .as_ref()
                .map(|viewer| viewer.focus_handle(cx))
                .or_else(|| self.editor.as_ref().map(|editor| editor.focus_handle(cx)))
                .unwrap_or_else(|| cx.focus_handle()),
        }
    }
}

impl Focusable for FileHandler {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        // Delegates to the inherent method above (inherent methods shadow trait methods)
        self.focus_handle(cx)
    }
}

impl Render for FileHandler {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let entity = cx.entity();
        let content = match self.mode {
            ViewMode::Edit => {
                if let Some(ref editor) = self.editor {
                    editor.render(cx)
                } else if let Some(ref viewer) = self.viewer {
                    viewer.render(entity, cx)
                } else {
                    div().flex_1().into_any_element()
                }
            }
            ViewMode::View => {
                if let Some(ref viewer) = self.viewer {
                    viewer.render(entity, cx)
                } else if let Some(ref editor) = self.editor {
                    editor.render(cx)
                } else {
                    div().flex_1().into_any_element()
                }
            }
        };

        div()
            .when_some(self.key_context(), |element, context| {
                element.key_context(context)
            })
            .size_full()
            .min_h_0()
            .overflow_hidden()
            .child(content)
    }
}

/// Scrolls the editor so the line holding `offset` sits near its top, once
/// it has been laid out. Returns whether it had been.
fn scroll_line_to_top(
    state: &mut EditorState,
    offset: usize,
    cx: &mut Context<EditorState>,
) -> bool {
    let Some(line_height) = state.line_height() else {
        return false;
    };
    let line = state.text().offset_to_point(offset).row;
    let row = state.display_map().buffer_line_to_display_row(line);
    let rows = f32::from(u16::try_from(row.saturating_sub(1)).unwrap_or(u16::MAX));
    state.set_scroll_offset(
        gpui_kit::point(
            gpui_kit::px(0.),
            gpui_kit::px(-f32::from(line_height) * rows),
        ),
        cx,
    );
    true
}

/// Scrolls the editor so the display row holding `offset` sits `top` below
/// its top, as near as the text allows, once it has been laid out. Returns
/// whether it had been.
fn scroll_line_to(
    state: &mut EditorState,
    offset: usize,
    top: gpui_kit::Pixels,
    cx: &mut Context<EditorState>,
) -> bool {
    let Some(line_height) = state.line_height() else {
        return false;
    };
    let point = state.text().offset_to_point(offset);
    let row = state
        .display_map()
        .buffer_pos_to_display_pos(gpui_kit::component::input::BufferPoint {
            line: point.row,
            col: point.column,
        })
        .row;
    let rows = f32::from(u16::try_from(row).unwrap_or(u16::MAX));
    let line = f32::from(line_height);
    // The row the finger touched sits under it, its middle at `top`.
    let scroll = (rows.mul_add(line, line / 2.) - f32::from(top)).max(0.);
    state.set_scroll_offset(gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(-scroll)), cx);
    true
}

/// What a document shows, as far as the commands of a touch bar go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TouchContext {
    /// A note, an image, plain text: nothing of its own to command.
    Document,
    /// A task list. `sheet`: the details of a task cover the bottom of the
    /// screen.
    Tasks { writable: bool, sheet: bool },
    /// A Base showing rows: a table, a list or cards.
    Rows { sheet: bool },
    /// A Base showing one column of a board. `create`: a card can be added
    /// to it.
    Board { create: bool, sheet: bool },
    /// A Base showing a graph.
    Graph,
}

/// A command a touch bar sends to the document shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TouchCommand {
    TaskFilter(usize),
    TaskPriority(char),
    SetTaskDate {
        index: usize,
        description: String,
        date: String,
    },
    TaskTag(String),
    TaskSort(usize),
    ReverseTaskSort,
    /// Adds a card to the chosen column, or the one shown in a narrow pane.
    NewCard(Option<serde_json::Value>),
    GraphFit,
    /// Opens or closes the list of the graph's notes.
    GraphFind,
}

/// The filters and sort orders of a task list, and which are chosen.
pub struct TaskChoices {
    pub filters: Vec<&'static str>,
    pub filter: usize,
    pub sorts: Vec<&'static str>,
    pub sort: usize,
    pub descending: bool,
    pub priority: Option<char>,
    pub tags: Vec<TaskTag>,
}

pub struct TaskTag {
    pub name: String,
    pub count: usize,
    pub selected: bool,
}

impl FileHandler {
    /// What the document shows, for the bar of a touch screen.
    #[must_use]
    pub fn touch_context(&self, cx: &App) -> TouchContext {
        if let Some(EditorKind::TodoTxt(tasks)) = &self.editor {
            return tasks.touch_context(cx);
        }
        match &self.viewer {
            Some(ViewerKind::Base(base)) if !self.is_editing() => base.touch_context(cx),
            _ => TouchContext::Document,
        }
    }

    /// Destinations for New card when the board shows several columns at once.
    pub fn new_card_columns(&self, cx: &App) -> Vec<(String, serde_json::Value)> {
        match &self.viewer {
            Some(ViewerKind::Base(base)) if !self.is_editing() => base.new_card_columns(cx),
            _ => Vec::new(),
        }
    }

    /// Runs a command of the touch bar on the document shown.
    pub fn touch_command(&self, command: TouchCommand, window: &mut Window, cx: &mut App) {
        if let Some(EditorKind::TodoTxt(tasks)) = &self.editor {
            tasks.touch_command(command, window, cx);
        } else if let Some(ViewerKind::Base(base)) = &self.viewer {
            base.touch_command(&command, window, cx);
        }
    }

    /// Selects the named view when the Base picker returns.
    pub fn pick_base_view(&self, name: String, cx: &mut App) {
        if let Some(ViewerKind::Base(base)) = &self.viewer {
            base.pick_view(name, cx);
        }
    }

    /// The filters and sort orders, when the document is a task list.
    #[must_use]
    pub fn task_choices(&self, cx: &App) -> Option<TaskChoices> {
        match &self.editor {
            Some(EditorKind::TodoTxt(tasks)) => Some(tasks.choices(cx)),
            _ => None,
        }
    }
}
