use std::collections::HashMap;
use std::rc::Rc;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::select::SelectState;
use gpui_kit::component::{Theme, VirtualListScrollHandle, WindowExt};
use gpui_kit::{
    App, AppContext, Context, Entity, EventEmitter, FocusHandle, Focusable, Pixels, Size,
    Subscription, Window, px,
};

use crate::handler::ReloadOutcome;
use crate::notifications;
use crate::todo_txt::{FocusTarget, TodoTxtWorkspace, parse_date};

use super::constants::{TODO_ROW_HEIGHT, TODO_TAGS_HEIGHT};

pub struct TodoTxtState {
    pub(super) appearance: Option<Rc<Theme>>,
    pub(super) workspace: TodoTxtWorkspace,
    pub(super) priority_picker_open: Option<usize>,
    /// The task a touch screen edits: the last one whose text or date had
    /// the focus.
    pub(super) touch_active: Option<usize>,
    /// The task whose details sheet a touch screen shows.
    pub(super) touch_sheet: Option<usize>,
    /// Whether the software keyboard was up at the last render.
    pub(super) touch_keyboard: bool,
    /// How much taller than at 16 pt text the rows of a touch screen are.
    pub(super) touch_scale: f32,
    pub(super) pending_focus_desc: Option<usize>,
    pub(super) pending_focus_search: bool,
    /// The task to bring into sight once the list has its new rows.
    pub(super) pending_reveal: Option<usize>,
    pub(super) editor_focus: FocusHandle,
    pub(super) search_input: Entity<InputState>,
    pub(super) filter_select: Entity<SelectState<Vec<String>>>,
    pub(super) sort_select: Entity<SelectState<Vec<String>>>,
    pub(super) new_task_input: Entity<InputState>,
    pub(super) desc_inputs: HashMap<usize, Entity<InputState>>,
    pub(super) date_inputs: HashMap<usize, Entity<InputState>>,
    pub(super) desc_subs: HashMap<usize, Subscription>,
    pub(super) date_subs: HashMap<usize, Subscription>,
    pub(super) scroll_handle: VirtualListScrollHandle,
    pub(super) item_sizes: Rc<Vec<Size<Pixels>>>,
    pub(super) _subscriptions: Vec<Subscription>,
}

impl EventEmitter<()> for TodoTxtState {}

impl Focusable for TodoTxtState {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.search_input.focus_handle(cx)
    }
}

impl TodoTxtState {
    pub fn set_preview_appearance(&mut self, appearance: Rc<Theme>, cx: &mut Context<Self>) {
        self.appearance = Some(appearance);
        cx.notify();
    }

    pub(super) fn reload_from_disk(
        &mut self,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<ReloadOutcome> {
        let outcome = self.workspace.reload_from_disk()?;
        if outcome == ReloadOutcome::Reloaded {
            self.clear_row_inputs();
            self.refresh_item_sizes();
            cx.notify();
        }
        Ok(outcome)
    }

    pub(super) fn add_task(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.workspace.is_read_only() {
            return;
        }
        let value = self.new_task_input.read(cx).value();
        if !value.trim().is_empty() {
            self.workspace.add_task(&value);
            self.clear_row_inputs();
            self.refresh_item_sizes();
            // The new task is the last line of the file: keep it in sight,
            // above the field that stays ready for the next one.
            self.pending_reveal = Some(self.workspace.task_count().saturating_sub(1));
            cx.notify();
        }
        self.new_task_input
            .update(cx, |state, cx| state.set_value("", window, cx));
    }

    pub(super) fn refresh_item_sizes(&mut self) {
        // necessary because row count change and v_virtual_list GPUI components need a size for each rows (that can be different)
        let tasks = self.workspace.visible_tasks();
        let touch = cfg!(any(target_os = "ios", target_os = "android"));
        self.item_sizes = Rc::new(
            tasks
                .iter()
                .map(|&(index, _)| {
                    let tags = touch && self.workspace.task(index).is_some_and(has_tags);
                    Size {
                        width: px(0.0),
                        height: px(if tags {
                            self.touch_row_height() + self.touch_tags_height()
                        } else {
                            self.touch_row_height()
                        }),
                    }
                })
                .collect(),
        );
    }

    pub(super) fn toggle_complete(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.workspace.is_read_only() {
            return;
        }
        if let Err(error) = self.workspace.toggle_complete(index) {
            window.push_notification(notifications::todo_task_failed("complete task", &error), cx);
            return;
        }
        self.refresh_item_sizes();
        cx.notify();
    }

    pub(super) fn toggle_expand(&mut self, index: usize, cx: &mut Context<Self>) {
        self.workspace.toggle_expanded(index);
        self.refresh_item_sizes();
        cx.notify();
    }

    pub(super) fn add_subtask(&mut self, parent_index: usize, cx: &mut Context<Self>) {
        if self.workspace.is_read_only() {
            return;
        }
        let outcome = self.workspace.add_subtask(parent_index);
        if let Some(FocusTarget::Task(index)) = outcome.focus {
            self.clear_row_inputs();
            self.pending_focus_desc = Some(index);
            // A touch screen names the new subtask in its own sheet.
            if cfg!(any(target_os = "ios", target_os = "android")) {
                self.touch_sheet = Some(index);
                self.touch_active = Some(index);
                self.pending_reveal = Some(index);
            }
        }
        self.refresh_item_sizes();
        cx.notify();
    }

    pub(super) fn delete_task(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.workspace.is_read_only() {
            return;
        }
        let outcome = match self.workspace.delete_task(index) {
            Ok(outcome) => outcome,
            Err(error) => {
                window
                    .push_notification(notifications::todo_task_failed("delete task", &error), cx);
                return;
            }
        };
        self.clear_row_inputs();
        // A touch screen deletes from the details sheet, which closes with
        // the keyboard: the next task is not to be edited.
        match outcome.focus {
            _ if cfg!(any(target_os = "ios", target_os = "android")) => {
                self.editor_focus.focus(window, cx);
                window.dismiss_virtual_keyboard();
            }
            Some(FocusTarget::Task(index)) => self.pending_focus_desc = Some(index),
            Some(FocusTarget::Search) => self.pending_focus_search = true,
            None => {}
        }
        self.refresh_item_sizes();
        cx.notify();
    }

    fn clear_row_inputs(&mut self) {
        // Task indices shift with the list.
        self.touch_active = None;
        self.touch_sheet = None;
        self.desc_inputs.clear();
        self.date_inputs.clear();
        self.desc_subs.clear();
        self.date_subs.clear();
    }

    pub(super) fn commit_description(&mut self, index: usize, value: &str, cx: &mut Context<Self>) {
        if self.workspace.is_read_only() {
            return;
        }
        self.workspace.update_description(index, value);
        self.refresh_after_update(cx);
    }

    pub(super) fn commit_date(&mut self, index: usize, value: &str, cx: &mut Context<Self>) {
        if self.workspace.is_read_only() {
            return;
        }
        self.workspace.update_date(index, value);
        self.refresh_after_update(cx);
    }

    pub(super) fn commit_priority(&mut self, index: usize, value: &str, cx: &mut Context<Self>) {
        if self.workspace.is_read_only() {
            return;
        }
        self.workspace.update_priority(index, value);
        self.refresh_after_update(cx);
    }

    fn refresh_after_update(&mut self, cx: &mut Context<Self>) {
        self.priority_picker_open = None;
        self.refresh_item_sizes();
        cx.notify();
    }

    pub(super) fn ensure_row_inputs(
        &mut self,
        flat_index: usize,
        desc: &str,
        date_str: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.desc_inputs.contains_key(&flat_index) {
            let entity = cx.new(|cx| InputState::new(window, cx).default_value(desc.to_string()));
            let idx = flat_index;
            let sub = cx.subscribe_in(
                &entity,
                window,
                move |this, input, event: &InputEvent, window, cx| {
                    if matches!(event, InputEvent::Change) {
                        let value = input.read(cx).value().to_string();
                        this.commit_description(idx, &value, cx);
                    }
                    // Return is done with the task: its sheet closes.
                    if cfg!(any(target_os = "ios", target_os = "android"))
                        && matches!(event, InputEvent::PressEnter { .. })
                    {
                        this.close_sheet(window, cx);
                    }
                    put_keyboard_away_on_return(event, window);
                },
            );
            self.desc_subs.insert(flat_index, sub);
            self.desc_inputs.insert(flat_index, entity);
        }

        if !self.date_inputs.contains_key(&flat_index) {
            let entity = cx.new(|cx| {
                InputState::new(window, cx)
                    .default_value(date_str.to_string())
                    .placeholder("yyyy-mm-dd")
            });
            let idx = flat_index;
            let sub = cx.subscribe_in(
                &entity,
                window,
                move |this, input, event: &InputEvent, window, cx| {
                    if matches!(event, InputEvent::Change) {
                        let value = input.read(cx).value().to_string();
                        if value.is_empty() || parse_date(&value).is_some() {
                            this.commit_date(idx, &value, cx);
                        }
                    }
                    put_keyboard_away_on_return(event, window);
                },
            );
            self.date_subs.insert(flat_index, sub);
            self.date_inputs.insert(flat_index, entity);
        }
    }
}

impl TodoTxtState {
    /// On a touch screen, the task whose text or date has the focus shows
    /// its details, and keeps them until another task takes the focus.
    pub(super) fn follow_touch_focus(
        &mut self,
        visible: &[(usize, bool)],
        window: &Window,
        cx: &App,
    ) {
        if !cfg!(any(target_os = "ios", target_os = "android")) {
            return;
        }
        // Rows are sized in pixels for the list: they follow the text size.
        let scale =
            (f32::from(gpui_kit::component::ActiveTheme::theme(cx).font_size) / 16.).max(1.);
        if (scale - self.touch_scale).abs() > f32::EPSILON {
            self.touch_scale = scale;
            self.refresh_item_sizes();
        }
        if self.workspace.is_read_only() {
            return;
        }
        let focused = |inputs: &HashMap<usize, Entity<InputState>>, index: &usize| {
            inputs
                .get(index)
                .is_some_and(|input| input.focus_handle(cx).is_focused(window))
        };
        let active = visible
            .iter()
            .map(|&(index, _)| index)
            .find(|index| focused(&self.desc_inputs, index) || focused(&self.date_inputs, index));
        let keyboard = crate::touch::keyboard_visible(window);
        let keyboard_changed = std::mem::replace(&mut self.touch_keyboard, keyboard) != keyboard;
        // The keyboard rising for a new task keeps the last tasks in sight,
        // just above the field.
        if keyboard
            && keyboard_changed
            && self.new_task_input.focus_handle(cx).is_focused(window)
            && let Some(last) = visible.len().checked_sub(1)
        {
            self.scroll_handle
                .scroll_to_item(last, gpui_kit::ScrollStrategy::Center);
        }
        if active.is_some() && active != self.touch_active {
            self.touch_active = active;
            self.refresh_item_sizes();
        } else if !keyboard_changed {
            return;
        }
        // Centered, the focused task and its details stay clear of the
        // keyboard. A task the shrinking list scrolled out of sight would
        // lose its input, and the keyboard with it.
        if let Some(row) = visible.iter().position(|&(index, _)| Some(index) == active) {
            self.scroll_handle
                .scroll_to_item(row, gpui_kit::ScrollStrategy::Center);
        }
    }
}

impl TodoTxtState {
    /// The height of a task's line: a desktop row, or a touch row that grows
    /// with the text.
    pub(super) fn touch_row_height(&self) -> f32 {
        TODO_ROW_HEIGHT * self.touch_scale
    }

    /// The height of the line of tags under a task's text.
    pub(super) fn touch_tags_height(&self) -> f32 {
        TODO_TAGS_HEIGHT * self.touch_scale
    }
}

/// Whether a touch screen shows a line of tags under the task: its
/// priority, projects and contexts.
pub(super) const fn has_tags(task: &txtodo::Task) -> bool {
    task.priority.is_some() || !task.projects.is_empty() || !task.contexts.is_empty()
}

/// A task edits as it is typed, so Return has nothing to confirm. On a
/// touch screen it is the way to put the keyboard away, which otherwise
/// covers the bar that leaves the file.
pub(super) fn put_keyboard_away_on_return(event: &InputEvent, window: &Window) {
    if cfg!(any(target_os = "ios", target_os = "android"))
        && matches!(event, InputEvent::PressEnter { .. })
    {
        window.dismiss_virtual_keyboard();
    }
}
