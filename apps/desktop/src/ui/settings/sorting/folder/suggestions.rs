use std::ops::Range;

use gpui_kit::base::actions::Cancel;
use gpui_kit::component::{
    ActiveTheme as _, Icon, IconName, Sizable, h_flex,
    input::{Input, InputEvent, InputState},
    v_flex,
};
use gpui_kit::{
    Anchor, Context, Entity, HighlightStyle, InteractiveElement as _, IntoElement, KeyDownEvent,
    MouseButton, ParentElement, SharedString, Styled, StyledText, Subscription, Window, anchored,
    deferred, div, prelude::FluentBuilder as _, px, rems,
};

use super::{FolderEdit, FolderTarget};
use crate::ui::DatalithView;

/// Minimum characters typed before opening the folder suggest window.
const MIN_SUGGEST_CHARS: usize = 3;

/// Maximum ranked folder suggestions kept for one query.
const MAX_SUGGESTIONS: usize = 16;

/// Maximum rows shown at once inside the suggest window.
const MAX_VISIBLE_SUGGESTIONS: usize = 6;

const SUGGEST_WIDTH_REMS: f32 = 38.0;

/// Autocomplete suggestion state for the folder input.
pub(super) struct FolderSuggestions {
    available: Vec<String>,
    items: Vec<String>,
    selected: usize,
    open: bool,
    suppress_next_change: bool,
}

impl FolderSuggestions {
    pub(super) const fn new(available: Vec<String>) -> Self {
        Self {
            available,
            items: Vec::new(),
            selected: 0,
            open: false,
            suppress_next_change: false,
        }
    }

    fn refresh(&mut self, raw_query: &str) {
        let query = raw_query.trim();
        if query.chars().count() < MIN_SUGGEST_CHARS {
            self.close();
            return;
        }
        let matches = match_folders(&self.available, query);
        if matches.is_empty() {
            self.close();
            return;
        }
        let previous = self.items.get(self.selected).cloned();
        self.selected = previous
            .and_then(|item| matches.iter().position(|candidate| candidate == &item))
            .unwrap_or(0);
        self.items = matches;
        self.open = true;
    }

    fn close(&mut self) {
        self.open = false;
        self.items.clear();
        self.selected = 0;
    }

    fn move_selection(&mut self, delta: isize) -> bool {
        if !self.open || self.items.is_empty() {
            return false;
        }
        let len = self.items.len();
        self.selected = if delta < 0 {
            self.selected
                .checked_sub(1)
                .unwrap_or_else(|| len.saturating_sub(1))
        } else {
            self.selected
                .saturating_add(1)
                .checked_rem(len)
                .unwrap_or(0)
        };
        true
    }

    fn accept(&mut self, index: usize) -> Option<String> {
        let chosen = self.items.get(index)?.clone();
        self.suppress_next_change = true;
        self.close();
        Some(chosen)
    }
}

pub(super) fn subscribe_folder_input(
    folder: &Entity<InputState>,
    window: &Window,
    cx: &mut Context<DatalithView>,
) -> Subscription {
    cx.subscribe_in(
        folder,
        window,
        |view: &mut DatalithView,
         input: &Entity<InputState>,
         event: &InputEvent,
         window: &mut Window,
         cx: &mut Context<DatalithView>| match event {
            InputEvent::Change => {
                let Some(edit) = view.settings.sorting.folder_edit.as_mut() else {
                    return;
                };
                if edit.suggestions.suppress_next_change {
                    edit.suggestions.suppress_next_change = false;
                    return;
                }
                if matches!(edit.target, FolderTarget::EditPurpose(_)) {
                    return;
                }
                let query = input.read(cx).value();
                edit.suggestions.refresh(&query);
                cx.notify();
            }
            InputEvent::PressEnter { .. } => {
                let accepted = view.settings.sorting.folder_edit.as_mut().and_then(|edit| {
                    if !edit.suggestions.open {
                        return None;
                    }
                    edit.suggestions.accept(edit.suggestions.selected)
                });
                if let Some(chosen) = accepted {
                    input.update(cx, |state, cx| {
                        state.set_value(chosen, window, cx);
                    });
                    cx.notify();
                }
            }
            InputEvent::Blur => {
                if let Some(edit) = view.settings.sorting.folder_edit.as_mut()
                    && edit.suggestions.open
                {
                    edit.suggestions.close();
                    cx.notify();
                }
            }
            InputEvent::Focus => {}
        },
    )
}

pub(super) fn folder_input_with_suggestions(
    edit: &FolderEdit,
    locked: bool,
    cx: &Context<DatalithView>,
) -> impl IntoElement {
    let show_suggestions = !locked && edit.suggestions.open && !edit.suggestions.items.is_empty();
    let query = edit.folder.read(cx).value();

    v_flex()
        .w_full()
        .capture_action(cx.listener(|view, _: &Cancel, _, cx| {
            if let Some(edit) = view.settings.sorting.folder_edit.as_mut()
                && edit.suggestions.open
            {
                edit.suggestions.close();
                cx.stop_propagation();
                cx.notify();
            }
        }))
        .on_key_down(cx.listener(|view, event: &KeyDownEvent, _, cx| {
            let Some(edit) = view.settings.sorting.folder_edit.as_mut() else {
                return;
            };
            let moved = match event.keystroke.key.as_str() {
                "up" => edit.suggestions.move_selection(-1),
                "down" => edit.suggestions.move_selection(1),
                _ => false,
            };
            if moved {
                cx.stop_propagation();
                cx.notify();
            }
        }))
        .child(Input::new(&edit.folder).small().disabled(locked))
        .when(show_suggestions, |this| {
            this.child(
                div().relative().w_full().h_0().child(
                    deferred(
                        anchored()
                            .anchor(Anchor::TopLeft)
                            .snap_to_window_with_margin(px(8.))
                            .child(
                                div()
                                    .pt_1()
                                    .w(rems(SUGGEST_WIDTH_REMS))
                                    .child(render_suggest_popup(&edit.suggestions, &query, cx)),
                            ),
                    )
                    .with_priority(1),
                ),
            )
        })
}

fn render_suggest_popup(
    suggestions: &FolderSuggestions,
    query: &str,
    cx: &Context<DatalithView>,
) -> impl IntoElement {
    let theme = cx.theme();
    let popover_background = theme.popover;
    let foreground = theme.foreground;
    let muted = theme.muted_foreground;
    let border = theme.border;
    let selected_background = theme.accent.opacity(0.25);
    let hover_background = theme.accent.opacity(0.10);
    let highlight_color = theme.primary;
    let radius = theme.radius;

    let visible = visible_range(suggestions.items.len(), suggestions.selected);
    let mut rows = Vec::with_capacity(visible.len());
    for index in visible {
        let Some(folder) = suggestions.items.get(index) else {
            continue;
        };
        let selected = index == suggestions.selected;
        let highlights = highlight_in(folder, query)
            .map_or_default(|range| vec![(range, highlight_style(highlight_color))]);
        let folder_id = SharedString::from(format!("ai-folder-suggest-{folder}"));
        let folder_label = folder.clone();
        rows.push(
            h_flex()
                .id(folder_id)
                .w_full()
                .min_w_0()
                .items_center()
                .gap_2()
                .px_2()
                .py_1()
                .rounded(radius)
                .text_sm()
                .when(selected, |this| this.bg(selected_background))
                .hover(move |this| this.bg(hover_background))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |view, _, window, cx| {
                        window.prevent_default();
                        cx.stop_propagation();
                        let picked = view.settings.sorting.folder_edit.as_mut().and_then(|edit| {
                            let chosen = edit.suggestions.accept(index)?;
                            Some((edit.folder.clone(), chosen))
                        });
                        if let Some((input, chosen)) = picked {
                            input.update(cx, |state, cx| {
                                state.set_value(chosen, window, cx);
                            });
                            cx.notify();
                        }
                    }),
                )
                .child(Icon::new(IconName::Folder).size_3p5().text_color(muted))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(StyledText::new(folder_label).with_highlights(highlights)),
                ),
        );
    }

    div()
        .id("ai-folder-suggest-popup")
        .w_full()
        .occlude()
        .overflow_hidden()
        .bg(popover_background)
        .text_color(foreground)
        .border_1()
        .border_color(border)
        .rounded(radius)
        .shadow_md()
        .p_1()
        .flex()
        .flex_col()
        .gap(px(1.))
        .on_mouse_down_out(cx.listener(|view, _, _, cx| {
            if let Some(edit) = view.settings.sorting.folder_edit.as_mut()
                && edit.suggestions.open
            {
                edit.suggestions.close();
                cx.notify();
            }
        }))
        .children(rows)
}

fn match_folders(folders: &[String], query: &str) -> Vec<String> {
    let needle = query.to_lowercase();
    let mut ranked: Vec<(u8, &String)> = folders
        .iter()
        .filter_map(|folder| {
            let folder_lower = folder.to_lowercase();
            let leaf_lower = folder_lower.rsplit('/').next().unwrap_or(&folder_lower);
            let rank = if leaf_lower == needle {
                0
            } else if leaf_lower.starts_with(&needle) {
                1
            } else if leaf_lower.contains(&needle) {
                2
            } else if folder_lower.contains(&needle) {
                3
            } else {
                return None;
            };
            Some((rank, folder))
        })
        .collect();
    ranked.sort_by(|(rank_a, path_a), (rank_b, path_b)| {
        rank_a.cmp(rank_b).then_with(|| path_a.cmp(path_b))
    });
    ranked
        .into_iter()
        .take(MAX_SUGGESTIONS)
        .map(|(_, path)| path.clone())
        .collect()
}

fn visible_range(total: usize, selected: usize) -> Range<usize> {
    if total <= MAX_VISIBLE_SUGGESTIONS {
        return 0..total;
    }
    let start = selected
        .saturating_sub(MAX_VISIBLE_SUGGESTIONS / 2)
        .min(total.saturating_sub(MAX_VISIBLE_SUGGESTIONS));
    start..start.saturating_add(MAX_VISIBLE_SUGGESTIONS)
}

fn highlight_style(color: gpui_kit::Hsla) -> HighlightStyle {
    HighlightStyle {
        color: Some(color),
        ..Default::default()
    }
}

fn highlight_in(text: &str, needle: &str) -> Option<Range<usize>> {
    let needle = needle.trim();
    if needle.is_empty() {
        return None;
    }
    let needle_folded = needle.to_lowercase();
    let needle_len = needle.chars().count();
    text.char_indices().find_map(|(start, _)| {
        let end = text
            .get(start..)?
            .char_indices()
            .nth(needle_len)
            .map_or(text.len(), |(offset, _)| start.saturating_add(offset));
        let candidate = text.get(start..end)?;
        (candidate.to_lowercase() == needle_folded).then_some(start..end)
    })
}
