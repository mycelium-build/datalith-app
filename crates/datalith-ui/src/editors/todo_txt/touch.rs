//! A task list on a touch screen, after the task apps people know: a large
//! box a tap checks off, its text a tap opens in a sheet at the bottom to
//! retype it and set its details, and its priority, projects and contexts
//! as tags a tap filters by. The field under the list adds tasks, and the
//! bar of the screen holds Filter and Sort.
//!
//! No swipe of a task's own: a swipe to the right opens the sidebar
//! everywhere, and the box already completes a task in one tap.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::{ActiveTheme, Disableable, Icon, IconName, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::{
    AnyElement, Context, Focusable as _, FontWeight, Hsla, InteractiveElement, IntoElement,
    ParentElement, StatefulInteractiveElement, Styled, Window, div, px, relative,
};

use txtodo::Task;

use gpui_kit::component::input::Position;

use crate::icons::DatalithIcon;
use crate::todo_txt::title_without_tags;
use crate::touch::TouchSize as _;

use super::TodoTxtState;
use super::priority::PRIORITY_VALUES;
use super::task_row::element_id;

impl TodoTxtState {
    /// The width of the column of check boxes: a finger's width, and more
    /// once the box grows with the text.
    pub(super) const fn check_column(&self) -> f32 {
        24f32
            .mul_add(self.touch_scale, 16.)
            .max(crate::touch::MINIMUM)
    }

    /// One task: its box, its text, and a line of tags when it has any.
    pub(super) fn touch_task(
        &self,
        index: usize,
        task: &Task,
        indent: f32,
        cx: &Context<Self>,
    ) -> AnyElement {
        let tags = (task.priority.is_some() || !self.workspace.tags_at(index).is_empty())
            .then(|| self.touch_tags(index, task, cx));
        let mut line = h_flex()
            .min_h(px(crate::touch::MINIMUM))
            .items_start()
            .gap_1()
            .child(self.touch_toggle(index, task, cx))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .py_2()
                    .gap_1()
                    .child(self.touch_title(index, task, cx))
                    .children(tags),
            );
        if !task.subtasks.is_empty() {
            line = line.child(
                Button::new(element_id("touch-expand", index))
                    .ghost()
                    .icon(if self.workspace.is_expanded(index) {
                        IconName::ChevronDown
                    } else {
                        IconName::ChevronRight
                    })
                    .accessibility_label("Toggle subtasks")
                    .w(px(44.))
                    .h(px(44.))
                    .on_click(cx.listener(move |s, _, _, cx| s.toggle_expand(index, cx))),
            );
        }
        div()
            .w_full()
            .pl(px(indent))
            .pr_2()
            .border_b_1()
            .border_color(cx.theme().border)
            // The task the sheet details stays marked above it.
            .bg(if self.touch_sheet == Some(index) {
                cx.theme().list_active
            } else {
                cx.theme().background
            })
            .child(line)
            .into_any_element()
    }

    /// The task's box. It is small; the touch target around it is not.
    fn touch_toggle(&self, index: usize, task: &Task, cx: &Context<Self>) -> AnyElement {
        let read_only = self.workspace.is_read_only();
        div()
            .id(element_id("touch-check", index))
            .flex_none()
            .w(px(self.check_column()))
            .h(px(crate::touch::MINIMUM))
            .flex()
            .items_center()
            .justify_center()
            .child(
                Checkbox::new(element_id("touch-box", index))
                    .large()
                    .checked(task.completed)
                    .disabled(read_only),
            )
            .when(!read_only, |el| {
                el.on_click(cx.listener(move |s, _, w, cx| s.toggle_complete(index, w, cx)))
            })
            .into_any_element()
    }

    /// The task's text without its tags, struck through once done. A tap
    /// opens its details, ready to retype it.
    fn touch_title(&self, index: usize, task: &Task, cx: &Context<Self>) -> AnyElement {
        let title = title_without_tags(&task.description);
        let title = if title.is_empty() {
            task.description.clone()
        } else {
            title
        };
        div()
            .id(element_id("touch-title", index))
            .w_full()
            .min_w_0()
            .whitespace_normal()
            .child(title)
            .when(task.completed, |el| {
                el.line_through().text_color(cx.theme().muted_foreground)
            })
            .when(!self.workspace.is_read_only(), |el| {
                el.on_click(cx.listener(move |s, _, w, cx| s.open_sheet(index, w, cx)))
            })
            .into_any_element()
    }

    /// The priority, projects and contexts of a task. A tap on one shows
    /// only the tasks that carry it, and a tap on it again shows them all:
    /// the tag the list is filtered by is filled in, wherever it shows.
    fn touch_tags(&self, index: usize, task: &Task, cx: &Context<Self>) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let mut tags = h_flex().flex_wrap().gap_1();
        let mut ordinal = 0_usize;
        let mut tag =
            |label: String, command: crate::handler::TouchCommand, chosen: bool, color: Hsla| {
                let id = element_id(
                    "touch-tag",
                    index.saturating_mul(64).saturating_add(ordinal),
                );
                ordinal = ordinal.saturating_add(1);
                div()
                    .id(id)
                    .flex_none()
                    .max_w_full()
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .px_1p5()
                            .rounded(px(4.))
                            .text_sm()
                            .map(|chip| {
                                if chosen {
                                    chip.bg(cx.theme().primary)
                                        .text_color(cx.theme().primary_foreground)
                                } else {
                                    chip.bg(color.opacity(0.12)).text_color(color)
                                }
                            })
                            .child(label),
                    )
                    .on_click(
                        cx.listener(move |s, _, _, cx| s.toggle_touch_filter(command.clone(), cx)),
                    )
            };
        if let Some(priority) = task.priority {
            let letter = priority.as_char();
            let color = if task.completed {
                muted
            } else {
                super::priority_color(letter)
            };
            tags = tags.child(tag(
                letter.to_string(),
                crate::handler::TouchCommand::TaskPriority(letter),
                self.workspace.touch_priority() == Some(letter),
                color,
            ));
        }
        for token in self.workspace.tags_at(index) {
            tags = tags.child(tag(
                token.clone(),
                crate::handler::TouchCommand::TaskTag(token.clone()),
                self.workspace.tag_filters().contains(token),
                muted,
            ));
        }
        tags.into_any_element()
    }

    pub(super) fn toggle_touch_filter(
        &mut self,
        command: crate::handler::TouchCommand,
        cx: &mut Context<Self>,
    ) {
        use crate::handler::TouchCommand;
        match command {
            TouchCommand::TaskTag(tag) => self.workspace.toggle_tag(tag),
            TouchCommand::TaskPriority(letter) => self.workspace.toggle_priority(letter),
            _ => return,
        }
        self.refresh_touch_filters(cx);
    }

    fn refresh_touch_filters(&mut self, cx: &mut Context<Self>) {
        self.refresh_item_sizes();
        self.touch_list.scroll_to(gpui_kit::ListOffset::default());
        cx.notify();
    }

    pub(super) fn active_filter_chips(&self, cx: &Context<Self>) -> Option<AnyElement> {
        use crate::handler::TouchCommand;
        let priority = self
            .workspace
            .touch_priority()
            .map(|p| (format!("Priority {p}"), TouchCommand::TaskPriority(p)));
        let tags = self.workspace.tag_filters();
        if priority.is_none() && tags.is_empty() {
            return None;
        }
        let choices = priority.into_iter().chain(
            tags.iter()
                .map(|t| (t.clone(), TouchCommand::TaskTag(t.clone()))),
        );
        Some(
            h_flex()
                .flex_wrap()
                .gap_1()
                .py_1()
                .children(choices.enumerate().map(|(index, (label, command))| {
                    Button::new(element_id("remove-task-filter", index))
                        .small()
                        .label(label)
                        .icon(IconName::Close)
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.toggle_touch_filter(command.clone(), cx);
                        }))
                }))
                .into_any_element(),
        )
    }

    /// Opens the details of a task, its text ready to retype: the cursor
    /// at its end and the keyboard up.
    pub(super) fn open_sheet(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.workspace.is_read_only() || self.workspace.task(index).is_none() {
            return;
        }
        self.prepare_task_inputs(std::iter::once(index), window, cx);
        self.sheet_drag = None;
        self.touch_sheet = Some(index);
        // The task stays in sight above its sheet.
        self.pending_reveal = Some(index);
        if let Some(input) = self.desc_inputs.get(&index) {
            input.focus_handle(cx).focus(window, cx);
            input.update(cx, |input, cx| {
                let end = u32::try_from(input.value().encode_utf16().count()).unwrap_or(u32::MAX);
                input.set_cursor_position(Position::new(0, end), window, cx);
            });
            // The keyboard comes up for a field that is on screen: the
            // sheet draws it in the next frame.
            window.on_next_frame(|window, _| {
                window.on_next_frame(|window, _| window.request_virtual_keyboard());
            });
        }
        cx.notify();
    }

    /// Closes the details of a task, and puts the keyboard away. Returns
    /// whether they were open.
    pub(super) fn close_sheet(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.touch_sheet.take().is_none() {
            return false;
        }
        self.sheet_drag = None;
        self.editor_focus.focus(window, cx);
        window.dismiss_virtual_keyboard();
        cx.notify();
        true
    }

    #[cfg_attr(target_os = "android", allow(clippy::unused_self))]
    fn sheet_date(&self, index: usize, task: &Task, cx: &Context<Self>) -> AnyElement {
        #[cfg(not(target_os = "android"))]
        let field = div()
            .px_2()
            .rounded(cx.theme().radius)
            .border_1()
            .border_color(cx.theme().border)
            .child(self.render_date_cell(index, task, cx));
        #[cfg(target_os = "android")]
        let field = {
            let date = task
                .creation_date
                .map_or_else(String::new, |d| d.to_string());
            let description = task.description.clone();
            Button::new("pick-task-date")
                .label(if date.is_empty() {
                    "Set date".into()
                } else {
                    date.clone()
                })
                .on_click(cx.listener(move |s, _, w, cx| {
                    w.dismiss_virtual_keyboard();
                    if let Some(handler) = &s.handler {
                        let _ = handler.update(cx, |_, cx| {
                            cx.emit(crate::handler::FileHandlerEvent::PickTaskDate {
                                index,
                                description: description.clone(),
                                date: date.clone(),
                            });
                        });
                    }
                }))
        };
        h_flex()
            .gap_2()
            .items_center()
            .touch_h(44.)
            .child(
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child("Created"),
            )
            .child(field)
            .into_any_element()
    }

    /// The details of a task, at the bottom of the screen: its text, whole
    /// with its tags and ready to retype, its priority and date, and
    /// Delete, away from the box that checks it off.
    pub(super) fn render_sheet(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let index = self.touch_sheet?;
        let task = self.workspace.task(index)?;
        let large = crate::touch::accessibility_text(cx);
        let header = self.sheet_header(index, task, cx);
        let date = self.sheet_date(index, task, cx);
        let scrim = div()
            .id("task-sheet-scrim")
            .absolute()
            .inset_0()
            .occlude()
            .bg(gpui_kit::black().opacity(crate::touch::SCRIM))
            .on_click(cx.listener(|s, _, w, cx| {
                s.close_sheet(w, cx);
            }));
        let body = v_flex()
            .id("task-sheet-body")
            .min_h_0()
            .overflow_y_scroll()
            .child(header)
            .child(
                v_flex()
                    .px_3()
                    .pb_3()
                    .gap_2()
                    .child(Self::sheet_priorities(index, task, cx))
                    .child(date)
                    .child(Self::sheet_actions(index, large, cx)),
            );
        let drag = self.sheet_drag.unwrap_or_default();
        let sheet = v_flex()
            .id("task-sheet")
            .occlude()
            .absolute()
            .left_0()
            .right_0()
            .bottom(px(-drag))
            .max_h(relative(0.9))
            .rounded_t(cx.theme().radius_lg)
            .border_t_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().popover)
            .shadow_lg()
            .child(Self::sheet_grabber(cx))
            .child(body);
        let sheet = if cx.reduce_motion() {
            sheet.into_any_element()
        } else {
            gpui_kit::AnimationExt::with_animation(
                sheet,
                element_id("task-sheet-enter", index),
                crate::motion::appear(),
                move |el, progress| el.bottom(px((progress - 1.).mul_add(24., -drag))),
            )
            .into_any_element()
        };
        Some(
            div()
                .absolute()
                .inset_0()
                .child(crate::gesture::occluder())
                .child(scrim)
                .child(sheet)
                .child(crate::gesture::region(|_| crate::gesture::Claim::Mine))
                .into_any_element(),
        )
    }

    fn sheet_header(&self, index: usize, task: &Task, cx: &Context<Self>) -> AnyElement {
        h_flex()
            .gap_1()
            .pl_3()
            .pr_1()
            .pt_1()
            .items_center()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .min_h(px(44.))
                    .flex()
                    .items_center()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.render_description_cell(index, task, cx)),
            )
            .child(
                Button::new("task-sheet-close")
                    .ghost()
                    .touch_size(44.)
                    .icon(IconName::Close)
                    .accessibility_label("Close")
                    .on_click(cx.listener(|s, _, w, cx| {
                        s.close_sheet(w, cx);
                    })),
            )
            .into_any_element()
    }

    fn sheet_grabber(cx: &Context<Self>) -> impl IntoElement + use<> {
        use gpui_kit::{DispatchPhase, TouchDragEvent};
        let entity = cx.weak_entity();
        div()
            .relative()
            .flex_none()
            .w_full()
            .h(px(28.))
            .flex()
            .justify_center()
            .items_center()
            .child(
                div()
                    .w(px(36.))
                    .h(px(4.))
                    .rounded_full()
                    .bg(cx.theme().border),
            )
            .child(
                gpui_kit::canvas(
                    |_, _, _| {},
                    move |bounds, (), window, _| {
                        window.on_mouse_event(move |event: &TouchDragEvent, phase, window, cx| {
                            if phase != DispatchPhase::Bubble {
                                return;
                            }
                            let claimed = entity
                                .update(cx, |state, cx| state.drag_sheet(event, bounds, window, cx))
                                .unwrap_or(false);
                            if claimed {
                                window.prevent_default();
                                cx.stop_propagation();
                            }
                        });
                    },
                )
                .absolute()
                .inset_0(),
            )
    }

    fn drag_sheet(
        &mut self,
        event: &gpui_kit::TouchDragEvent,
        bounds: gpui_kit::Bounds<gpui_kit::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        use gpui_kit::TouchPhase;
        match event.phase {
            TouchPhase::Started if bounds.contains(&event.start_position) => {
                self.sheet_drag = Some(0.);
            }
            TouchPhase::Moved if self.sheet_drag.is_some() => {
                self.sheet_drag =
                    Some((f32::from(event.position.y) - f32::from(event.start_position.y)).max(0.));
            }
            TouchPhase::Ended | TouchPhase::Cancelled if self.sheet_drag.is_some() => {
                if self.sheet_drag.take().unwrap_or_default() >= 48.
                    && event.phase == TouchPhase::Ended
                {
                    self.close_sheet(window, cx);
                }
            }
            _ => return false,
        }
        cx.notify();
        true
    }

    /// One button per priority, the task's own chosen.
    fn sheet_priorities(index: usize, task: &Task, cx: &Context<Self>) -> AnyElement {
        let current = task.priority.map(txtodo::Priority::as_char);
        let mut priorities = h_flex().flex_wrap().gap_1();
        for (ordinal, value) in PRIORITY_VALUES.into_iter().enumerate() {
            let chosen = value == current;
            let button = Button::new(element_id("task-sheet-priority", ordinal))
                .touch_h(44.)
                .min_w(px(44.))
                .label(value.map_or_else(|| "None".to_string(), |c| c.to_string()))
                .accessibility_label(
                    value.map_or_else(|| "No priority".to_string(), |c| format!("Priority {c}")),
                )
                .on_click(cx.listener(move |s, _, _, cx| {
                    let token = value.map_or_else(String::new, |c| format!("({c})"));
                    s.commit_priority(index, &token, cx);
                }));
            // Each letter in its own color, as on the task's line.
            let color = value.map_or(cx.theme().muted_foreground, super::priority_color);
            priorities = priorities.child(if chosen {
                button.primary()
            } else {
                button.ghost().text_color(color)
            });
        }
        priorities.into_any_element()
    }

    /// Add subtask, and Delete: away from the box that checks the task off.
    fn sheet_actions(index: usize, large: bool, cx: &Context<Self>) -> AnyElement {
        h_flex()
            .gap_2()
            .when(large, gpui_kit::Styled::flex_wrap)
            .child(
                Button::new("task-sheet-subtask")
                    .outline()
                    .map(|b| if large { b.w_full() } else { b.flex_1() })
                    .touch_h(44.)
                    .when(!large, |b| b.icon(Icon::new(DatalithIcon::Subtask)))
                    .label("Add subtask")
                    .on_click(cx.listener(move |s, _, w, cx| {
                        s.add_subtask(index, cx);
                        w.request_virtual_keyboard();
                    })),
            )
            .child(
                Button::new("task-sheet-delete")
                    .danger()
                    .map(|b| if large { b.w_full() } else { b.flex_1() })
                    .touch_h(44.)
                    .when(!large, |b| b.icon(Icon::new(DatalithIcon::Trash)))
                    .label("Delete")
                    .on_click(cx.listener(move |s, _, w, cx| s.delete_task(index, w, cx))),
            )
            .into_any_element()
    }
}
