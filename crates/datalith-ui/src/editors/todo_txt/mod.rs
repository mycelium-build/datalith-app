mod constants;
mod priority;
mod render;
mod state;
mod task_row;
mod touch;

use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::select::{SelectEvent, SelectState};
use gpui_kit::component::{IndexPath, VirtualListScrollHandle};
use gpui_kit::{
    AnyElement, App, AppContext, Context, Entity, FocusHandle, Focusable, Hsla, IntoElement,
    ParentElement, Size, Styled, Subscription, Window, div, px, rgb,
};

use crate::handler::{FileHandler, ReloadOutcome};
use crate::todo_txt::{FilterKind, SortKind, TodoTxtWorkspace};

use constants::TODO_ROW_HEIGHT;

pub use state::TodoTxtState;

fn priority_color(c: char) -> Hsla {
    match c {
        'A' => rgb(0x00EF_4444).into(),
        'B' => rgb(0x00F9_7316).into(),
        'C' => rgb(0x00EA_B308).into(),
        'D' => rgb(0x0022_C55E).into(),
        'E' => rgb(0x003B_82F6).into(),
        _ => rgb(0x009C_A3AF).into(),
    }
}

fn render_pill(label: &str, color: Hsla) -> AnyElement {
    div()
        .h(px(constants::TODO_COL_CHECK))
        .flex()
        .items_center()
        .px(px(constants::TODO_PILL_PADDING_H))
        .rounded(px(constants::TODO_PILL_RADIUS))
        .bg(color.opacity(0.1))
        .text_color(color)
        .text_sm()
        .child(label.to_string())
        .into_any_element()
}

pub(crate) fn reload_todo_txt(
    _path: &Path,
    handler: &mut FileHandler,
    _window: &mut Window,
    cx: &mut Context<FileHandler>,
) -> anyhow::Result<ReloadOutcome> {
    let Some(crate::editors::EditorKind::TodoTxt(editor)) = handler.editor.as_ref() else {
        return Ok(ReloadOutcome::Unsupported);
    };
    editor.reload_from_disk(cx)
}

pub struct TodoTxtEditor {
    state: Entity<TodoTxtState>,
}

impl TodoTxtEditor {
    #[must_use]
    pub const fn new(state: Entity<TodoTxtState>) -> Self {
        Self { state }
    }

    pub fn new_state(path: &Path, window: &mut Window, cx: &mut App) -> Entity<TodoTxtState> {
        Self::from_workspace(TodoTxtWorkspace::open(path), None, window, cx)
    }

    pub(crate) fn for_document(
        path: &Path,
        window: &mut Window,
        cx: &mut Context<FileHandler>,
    ) -> Self {
        Self::new(Self::from_workspace(
            TodoTxtWorkspace::open(path),
            Some(cx.entity().downgrade()),
            window,
            cx,
        ))
    }

    /// Builds an in-memory task list for the theme preview.
    ///
    /// # Errors
    /// Returns an error if the supplied task list cannot be parsed.
    pub fn preview_state(
        content: &str,
        window: &mut Window,
        cx: &mut App,
    ) -> anyhow::Result<Entity<TodoTxtState>> {
        Ok(Self::from_workspace(
            TodoTxtWorkspace::from_content(content)?,
            None,
            window,
            cx,
        ))
    }

    fn from_workspace(
        workspace: TodoTxtWorkspace,
        handler: Option<gpui_kit::WeakEntity<FileHandler>>,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<TodoTxtState> {
        let total = workspace.task_count();

        cx.new(|cx| {
            let editor_focus = cx.focus_handle();
            let search_input =
                cx.new(|cx| InputState::new(window, cx).placeholder("Search tasks..."));
            let filter_select = cx.new(|cx| {
                SelectState::new(
                    FilterKind::ALL
                        .iter()
                        .map(|f| f.label().to_string())
                        .collect::<Vec<_>>(),
                    Some(IndexPath::new(0)),
                    window,
                    cx,
                )
            });
            let sort_select = cx.new(|cx| {
                SelectState::new(
                    SortKind::ALL
                        .iter()
                        .map(|s| s.label().to_string())
                        .collect::<Vec<_>>(),
                    Some(IndexPath::new(1)),
                    window,
                    cx,
                )
            });
            let new_task_input =
                cx.new(|cx| InputState::new(window, cx).placeholder("Add a task..."));

            let item_sizes = Rc::new(vec![
                Size {
                    width: px(0.0),
                    height: px(TODO_ROW_HEIGHT)
                };
                total
            ]);

            let subscriptions = Self::create_subscriptions(
                &search_input,
                &filter_select,
                &sort_select,
                &new_task_input,
                window,
                cx,
            );

            let mut state = TodoTxtState {
                appearance: None,
                workspace,
                handler,
                priority_picker_open: None,
                touch_sheet: None,
                sheet_drag: None,
                touch_keyboard: false,
                touch_scale: 1.,
                pending_focus_desc: None,
                pending_focus_search: false,
                pending_reveal: None,
                editor_focus,
                search_input,
                filter_select,
                sort_select,
                new_task_input,
                desc_inputs: HashMap::new(),
                date_inputs: HashMap::new(),
                desc_subs: HashMap::new(),
                date_subs: HashMap::new(),
                scroll_handle: VirtualListScrollHandle::new(),
                touch_list: gpui_kit::ListState::new(total, gpui_kit::ListAlignment::Top, px(120.)),
                item_sizes,
                _subscriptions: subscriptions,
            };
            // Sized for their line of tags from the first frame: otherwise a
            // touch screen at the default text size, which never changes the
            // scale, clips every tag until something else resizes the rows.
            state.refresh_item_sizes();
            state
        })
    }

    fn create_subscriptions(
        search_input: &Entity<InputState>,
        filter_select: &Entity<SelectState<Vec<String>>>,
        sort_select: &Entity<SelectState<Vec<String>>>,
        new_task_input: &Entity<InputState>,
        window: &Window,
        cx: &mut Context<TodoTxtState>,
    ) -> Vec<Subscription> {
        let mut subscriptions = Vec::new();

        subscriptions.push(cx.subscribe_in(
            search_input,
            window,
            |this: &mut TodoTxtState, _input, event, window, cx| {
                if matches!(event, InputEvent::Change) {
                    this.workspace
                        .set_search_query(this.search_input.read(cx).value().to_string());
                    this.refresh_item_sizes();
                    cx.notify();
                }
                state::put_keyboard_away_on_return(event, window);
            },
        ));

        subscriptions.push(cx.subscribe_in(
            filter_select,
            window,
            |this: &mut TodoTxtState, state, _event: &SelectEvent<Vec<String>>, _window, cx| {
                if let Some(index_path) = state.read(cx).selected_index(cx) {
                    this.workspace
                        .set_filter(FilterKind::from_index(index_path.row));
                    this.refresh_item_sizes();
                    cx.notify();
                }
            },
        ));

        subscriptions.push(cx.subscribe_in(
            sort_select,
            window,
            |this: &mut TodoTxtState, state, _event: &SelectEvent<Vec<String>>, _window, cx| {
                if let Some(index_path) = state.read(cx).selected_index(cx) {
                    this.workspace
                        .set_sort(SortKind::from_index(index_path.row));
                    this.refresh_item_sizes();
                    cx.notify();
                }
            },
        ));

        subscriptions.push(cx.subscribe_in(
            new_task_input,
            window,
            |this: &mut TodoTxtState, _input, event, window, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    // Return on an empty field ends the run of new tasks,
                    // as in the task apps of phones: the keyboard goes away.
                    if this.new_task_input.read(cx).value().trim().is_empty() {
                        state::put_keyboard_away_on_return(event, window);
                    }
                    this.add_task(window, cx);
                }
            },
        ));

        subscriptions
    }

    pub fn render(&self, _cx: &mut App) -> AnyElement {
        div()
            .size_full()
            .min_h_0()
            .child(self.state.clone())
            .into_any_element()
    }

    pub fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.state.read(cx).search_input.focus_handle(cx)
    }

    /// What the list shows, for the bar of a touch screen.
    pub(crate) fn touch_context(&self, cx: &App) -> crate::handler::TouchContext {
        let state = self.state.read(cx);
        crate::handler::TouchContext::Tasks {
            writable: !state.workspace.is_read_only(),
            sheet: state.touch_sheet.is_some(),
        }
    }

    /// The filters and sort orders, and which are chosen.
    pub(crate) fn choices(&self, cx: &App) -> crate::handler::TaskChoices {
        let state = self.state.read(cx);
        let chosen = |select: &Entity<SelectState<Vec<String>>>| {
            select
                .read(cx)
                .selected_index(cx)
                .map_or(0, |index| index.row)
        };
        crate::handler::TaskChoices {
            filters: FilterKind::ALL.iter().map(|kind| kind.label()).collect(),
            filter: chosen(&state.filter_select),
            sorts: SortKind::ALL.iter().map(|kind| kind.label()).collect(),
            sort: chosen(&state.sort_select),
            descending: state.workspace.sort_descending(),
            priority: state.workspace.touch_priority(),
            tags: state
                .workspace
                .tag_counts()
                .into_iter()
                .map(|(name, count)| crate::handler::TaskTag {
                    name: name.to_owned(),
                    count,
                    selected: state.workspace.tag_filters().contains(name),
                })
                .collect(),
        }
    }

    /// Runs a command of the touch bar.
    pub(crate) fn touch_command(
        &self,
        command: crate::handler::TouchCommand,
        window: &mut Window,
        cx: &mut App,
    ) {
        use crate::handler::TouchCommand;
        self.state.update(cx, |state, cx| match command {
            TouchCommand::TaskFilter(index) => state.choose_filter(index, window, cx),
            TouchCommand::TaskPriority(_) | TouchCommand::TaskTag(_) => {
                state.toggle_touch_filter(command, cx);
            }
            TouchCommand::TaskSort(index) => state.choose_sort(index, window, cx),
            TouchCommand::SetTaskDate {
                index,
                description,
                date,
            } => {
                if state.touch_sheet == Some(index)
                    && state
                        .workspace
                        .task(index)
                        .is_some_and(|task| task.description == description)
                    && (date.is_empty() || crate::todo_txt::parse_date(&date).is_some())
                {
                    state.commit_date(index, &date, cx);
                }
            }
            TouchCommand::ReverseTaskSort => {
                state.workspace.toggle_sort_direction();
                state.refresh_item_sizes();
                cx.notify();
            }
            _ => {}
        });
    }

    /// Closes the details of a task, for the system Back. Returns whether
    /// they were open.
    pub(crate) fn dismiss_sheet(&self, window: &mut Window, cx: &mut App) -> bool {
        self.state
            .update(cx, |state, cx| state.close_sheet(window, cx))
    }

    pub(crate) fn reload_from_disk(&self, cx: &mut App) -> anyhow::Result<ReloadOutcome> {
        self.state.update(cx, TodoTxtState::reload_from_disk)
    }
}
