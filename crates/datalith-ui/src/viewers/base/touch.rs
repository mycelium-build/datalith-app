use super::{
    BaseItem, BaseRow, BaseSnapshot, BaseStatus, BaseViewState, snapshot::SummaryDisplay,
    snapshot::summary_inline_line, table::table_cell_text, touch_table::ROW_HEIGHT,
};
use crate::touch::TouchSize as _;
use datalith_core::base::{BaseView, ViewType};
use gpui_kit::component::{
    ActiveTheme, ElementExt, IconName,
    button::{Button, ButtonVariants},
    h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, Context, FontWeight, InteractiveElement as _, IntoElement, ParentElement, Pixels,
    ScrollHandle, StatefulInteractiveElement as _, Styled, UniformListScrollHandle, Window, div,
    uniform_list,
};
use std::cell::RefCell;
use std::path::PathBuf;

#[derive(Default)]
pub(super) struct Rows {
    pub(super) scroll: UniformListScrollHandle,
    /// The sideways scroll of a table.
    pub(super) h_scroll: ScrollHandle,
    /// The width of the screen the rows are shown on, once measured.
    pub(super) width: Option<Pixels>,
    /// The height of the rows on screen, once measured.
    height: Option<Pixels>,
    pub(super) detail: Option<PathBuf>,
    /// The columns with nothing to add to the name: the name itself, and
    /// those that are empty or repeat it on every row.
    pub(super) repeats_name: Vec<usize>,
    pub(super) columns: RefCell<Option<super::touch_table::Columns>>,
}

#[derive(Default)]
pub(super) struct SavedView {
    cards: Option<super::cards::CardsState>,
    board: Option<super::kanban::KanbanState>,
    graph: Option<gpui_kit::Entity<super::graph::GraphState>>,
}

impl Rows {
    /// A title property often repeats the file name on every row: a narrow
    /// screen has no room to show it twice.
    pub(super) fn new(snapshot: &BaseSnapshot, view: &BaseView) -> Self {
        let repeats_name: Vec<usize> = view
            .order
            .iter()
            .enumerate()
            .filter(|(_, p)| {
                p.source == "file.name"
                    || snapshot.rows.iter().all(|row| {
                        let value = table_cell_text(snapshot, p, row);
                        value.is_empty() || Some(value.as_str()) == super::file_name(&row.path)
                    })
            })
            .map(|(ix, _)| ix)
            .collect();
        Self {
            repeats_name,
            ..Self::default()
        }
    }

    fn resized(&mut self, height: Pixels, reveal: Option<usize>) {
        self.height = Some(height);
        if let Some(item) = reveal {
            self.scroll
                .scroll_to_item(item, gpui_kit::ScrollStrategy::Nearest);
        }
    }
}

impl BaseViewState {
    pub(super) fn restore_mobile_view(&mut self, snapshot: &BaseSnapshot) {
        if !cfg!(any(target_os = "android", target_os = "ios")) {
            return;
        }
        let Some(view) = snapshot.definition.views.get(snapshot.view_index) else {
            return;
        };
        if self.active_state.as_ref() == Some(&view.name) {
            return;
        }
        if let Some(previous) = self.active_state.replace(view.name.clone()) {
            self.view_states.insert(
                previous,
                SavedView {
                    cards: self.cards.take(),
                    board: self.kanban.take(),
                    graph: self.graph.take(),
                },
            );
        }
        self.view_states
            .retain(|name, _| snapshot.definition.views.iter().any(|v| v.name == *name));
        self.touch_rows
            .retain(|name, _| snapshot.definition.views.iter().any(|v| v.name == *name));
        let saved = self.view_states.remove(&view.name).unwrap_or_default();
        self.cards = saved.cards;
        self.kanban = saved.board;
        self.graph = saved.graph;
    }

    /// A table or a list on a touch screen, with the sheet of the row touched
    /// under it. The table stays visible and scrollable above the sheet.
    pub(super) fn render_touch_rows(
        &self,
        snap: &BaseSnapshot,
        view: &BaseView,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let Some(rows) = self.touch_rows.get(&view.name) else {
            return div().into_any_element();
        };
        let selected = rows
            .detail
            .as_ref()
            .and_then(|p| snap.rows.iter().find(|r| r.path == *p));
        // At accessibility text sizes there is no room for columns: a table
        // lists its rows like a list does, the name over the values, and
        // still opens the sheet of the row touched.
        let large = crate::touch::accessibility_text(cx);
        let table = view.view_type == ViewType::Table && !large;
        let layout =
            Self::measure_width(v_flex().size_full().min_h_0(), &view.name, rows.width, cx);
        let edited = self
            .table
            .as_ref()
            .and_then(|table| table.edit.as_ref())
            .map(|edit| edit.row);
        let body = if table {
            Self::render_touch_table(snap, view, rows, edited, window, cx)
        } else {
            let list = uniform_list(
                format!("base-rows-{}", view.name),
                snap.items.len(),
                cx.processor(|state, range: std::ops::Range<usize>, _, cx| {
                    let BaseStatus::Ready(snapshot) = &state.status else {
                        return Vec::new();
                    };
                    let Some(view) = snapshot.definition.views.get(snapshot.view_index) else {
                        return Vec::new();
                    };
                    range
                        .filter_map(|ix| state.touch_result(snapshot, view, ix, cx))
                        .collect()
                }),
            )
            .track_scroll(&rows.scroll)
            .flex_1();
            v_flex()
                .flex_1()
                .min_h_0()
                .child(Self::reveal_on_resize(snap, view, rows, edited, cx).child(list))
                // A table shows its summaries under their columns.
                .when(!(large && selected.is_some()), |el| {
                    el.children(Self::summary_strip(&snap.summaries, &view.name, cx))
                })
                .into_any_element()
        };
        // A pull down with the rows at their top reveals search; not over
        // the sheet of a row, which scrolls on its own.
        let pull = selected.is_none().then(|| {
            let handle = rows.scroll.0.borrow().base_handle.clone();
            crate::gesture::scroll_region(&handle, gpui_kit::Axis::Vertical).into_any_element()
        });
        layout
            .relative()
            .child(body)
            .children(selected.map(|row| self.touch_detail(snap, view, row, cx)))
            .children(pull)
            .into_any_element()
    }

    /// Holds the rows, and brings the row whose sheet is open, or whose cell
    /// is edited (`edited`, an index in the snapshot's rows), back into sight
    /// when they lose height: the sheet opens, then the keyboard pushes it up.
    pub(super) fn reveal_on_resize(
        snap: &BaseSnapshot,
        view: &BaseView,
        rows: &Rows,
        edited: Option<usize>,
        cx: &Context<Self>,
    ) -> gpui_kit::Div {
        let reveal = snap.items.iter().position(|item| {
            matches!(item, BaseItem::Row { index, .. }
                if Some(*index) == edited
                    || snap.rows.get(*index).is_some_and(|row| rows.detail.as_ref() == Some(&row.path)))
        });
        let previous = rows.height;
        let key = view.name.clone();
        let entity = cx.weak_entity();
        v_flex()
            .flex_1()
            .min_h_0()
            .w_full()
            .on_prepaint(move |bounds, w, cx| {
                let height = bounds.size.height;
                if previous == Some(height) {
                    return;
                }
                w.defer(cx, move |_, cx| {
                    let _ = entity.update(cx, |s, cx| {
                        if let Some(rows) = s.touch_rows.get_mut(&key) {
                            rows.resized(height, reveal);
                            cx.notify();
                        }
                    });
                });
            })
    }

    /// Keeps the width of the screen, from which a table sizes its name column.
    fn measure_width(
        layout: gpui_kit::Div,
        name: &str,
        previous: Option<Pixels>,
        cx: &Context<Self>,
    ) -> gpui_kit::Div {
        let key = name.to_owned();
        let entity = cx.weak_entity();
        layout.on_prepaint(move |bounds, w, cx| {
            let width = bounds.size.width;
            if previous.is_some_and(|p| (f32::from(p) - f32::from(width)).abs() < 1.) {
                return;
            }
            w.defer(cx, move |_, cx| {
                let _ = entity.update(cx, |s, cx| {
                    if let Some(rows) = s.touch_rows.get_mut(&key) {
                        rows.width = Some(width);
                        cx.notify();
                    }
                });
            });
        })
    }

    /// The summaries of a list, side by side in one line that scrolls
    /// sideways: each says what it is in small muted text over its value, so
    /// however many there are they take one line.
    fn summary_strip(
        summaries: &[SummaryDisplay],
        name: &str,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        if summaries.is_empty() {
            return None;
        }
        let theme = cx.theme();
        // At accessibility text sizes two lines are a large part of the
        // screen: what a summary is goes beside its value.
        let large = crate::touch::accessibility_text(cx);
        Some(
            h_flex()
                .id(gpui_kit::SharedString::from(format!(
                    "base-summaries-{name}"
                )))
                .flex_none()
                .w_full()
                .overflow_x_scroll()
                .gap_5()
                .px_3()
                .py_2()
                .border_t_1()
                .border_color(theme.border)
                .bg(theme.table_foot)
                .children(summaries.iter().map(|s| {
                    div()
                        .flex()
                        .when(large, |el| el.flex_row().items_baseline().gap_2())
                        .when(!large, gpui_kit::Styled::flex_col)
                        .flex_none()
                        .child(
                            div()
                                .whitespace_nowrap()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(format!("{} · {}", s.label, s.title)),
                        )
                        .child(div().whitespace_nowrap().text_sm().child(s.text.clone()))
                }))
                .into_any_element(),
        )
    }

    /// A group heading: its value in bold and its count, then its summaries
    /// on one muted line.
    fn touch_header(
        snapshot: &BaseSnapshot,
        label: &str,
        marker: &str,
        count: usize,
        cx: &Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        // At accessibility text sizes the line holds only the start of the
        // first summary: the list's own summaries stay at its foot.
        let summary = summary_inline_line(snapshot.group_summaries_for(label))
            .filter(|_| !crate::touch::accessibility_text(cx));
        v_flex()
            .w_full()
            .justify_center()
            .px_3()
            .touch_h(ROW_HEIGHT)
            .bg(theme.secondary)
            .border_b_1()
            .border_color(theme.border)
            .child(
                h_flex()
                    .gap_2()
                    .min_w_0()
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(format!("{marker}{label}")),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_sm()
                            .text_color(theme.muted_foreground)
                            .child(count.to_string()),
                    ),
            )
            .children(summary.map(|v| {
                div()
                    .w_full()
                    .truncate()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(v)
            }))
            .into_any_element()
    }

    /// One item of a list, or of a table shown as a list at accessibility
    /// text sizes: the name over its values in smaller muted text.
    fn touch_result(
        &self,
        snapshot: &BaseSnapshot,
        view: &BaseView,
        ix: usize,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let rows = self.touch_rows.get(&view.name)?;
        let marker = |ordinal| {
            view.as_list().map_or_else(String::new, |list| {
                super::list::list_marker(list.markers, ordinal)
            })
        };
        Some(match snapshot.items.get(ix)? {
            BaseItem::Header {
                label,
                count,
                ordinal,
            } => Self::touch_header(snapshot, label, &marker(*ordinal), *count, cx),
            BaseItem::Row { index, ordinal } => {
                let row = snapshot.rows.get(*index)?;
                let path = row.path.clone();
                let name = super::file_name(&path).unwrap_or_default().to_string();
                let value = view
                    .order
                    .iter()
                    .filter(|p| p.source != "file.name")
                    .map(|p| table_cell_text(snapshot, p, row))
                    .filter(|v| v != &name && !v.is_empty())
                    .collect::<Vec<_>>()
                    .join(" · ");
                let body = v_flex()
                    .w_full()
                    .min_w_0()
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .child(format!("{}{name}", marker(*ordinal))),
                    )
                    .when(!value.is_empty(), |el| {
                        el.child(
                            div()
                                .min_w_0()
                                .truncate()
                                .text_sm()
                                .text_color(cx.theme().muted_foreground)
                                .child(value),
                        )
                    });
                let selected = rows.detail.as_ref() == Some(&path);
                div()
                    .id(gpui_kit::SharedString::from(format!(
                        "base-result:{}",
                        path.display()
                    )))
                    .relative()
                    .w_full()
                    .touch_h(ROW_HEIGHT)
                    .px_3()
                    .flex()
                    .items_center()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .when(selected, |el| el.bg(cx.theme().selection))
                    .child(body)
                    .child(Self::row_sheet_on_long_press(view, row, cx))
                    .on_click(self.open_row(&path))
                    .into_any_element()
            }
        })
    }

    /// The bottom sheet for one row, from a long press or a value that
    /// cannot be edited in place: the note's name, which opens it, and Close,
    /// then every property of the view, whole, editable where the table's
    /// cells are. Back closes it first (see
    /// `dismiss_control`).
    pub(super) fn touch_detail(
        &self,
        snapshot: &BaseSnapshot,
        view: &BaseView,
        row: &BaseRow,
        cx: &Context<Self>,
    ) -> AnyElement {
        let row_index = snapshot
            .rows
            .iter()
            .position(|r| r.path == row.path)
            .unwrap_or_default();
        let edit = self.table.as_ref().and_then(|table| table.edit.as_ref());
        let entity = cx.entity();
        let catalog = self.catalog.as_ref();
        let read_only = catalog.is_none_or(|catalog| {
            datalith_vault::source::is_read_only(&catalog.root().join(&row.path))
        });
        let has_frontmatter =
            catalog.is_some_and(|catalog| catalog.has_yaml_frontmatter(&row.path));
        let large = crate::touch::accessibility_text(cx);
        let properties = view
            .order
            .iter()
            .enumerate()
            .filter(|(_, p)| p.source != "file.name")
            // The keyboard leaves room for one field: the one being edited.
            .filter(|(ix, _)| edit.is_none_or(|e| e.row != row_index || e.column == *ix))
            .map(|(ix, p)| {
                let editing = edit.is_some_and(|e| e.row == row_index && e.column == ix);
                v_flex()
                    .px_3()
                    .py_1()
                    .child(
                        div()
                            .text_sm()
                            .text_color(cx.theme().muted_foreground)
                            .child(snapshot.definition.display_label(p).to_string()),
                    )
                    // The field being edited reads as a field.
                    .child(
                        div()
                            .when(editing, |el| {
                                el.px_2()
                                    .py_1()
                                    .border_1()
                                    .border_color(cx.theme().ring)
                                    .rounded(cx.theme().radius)
                            })
                            .child(super::cells::render_editable_cell(
                                snapshot,
                                row,
                                row_index,
                                ix,
                                p,
                                &self.handler,
                                ("detail-property", ix).into(),
                                false,
                                cx.theme(),
                                edit,
                                &entity,
                                read_only,
                                has_frontmatter,
                            )),
                    )
                    .children(
                        edit.filter(|e| e.row == row_index && e.column == ix)
                            .map(|e| crate::text_input::registration(&e.input)),
                    )
            });
        v_flex()
            .id("row-sheet")
            .flex_shrink_0()
            .max_h(gpui_kit::relative(if large { 0.7 } else { 0.5 }))
            .border_t_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().popover)
            .rounded_t(cx.theme().radius_lg)
            .shadow_lg()
            // At accessibility text sizes the heading alone can fill the
            // sheet: it scrolls with the properties.
            .when(!large, |el| el.child(self.detail_header(view, row, cx)))
            .child(
                v_flex()
                    .id("row-properties")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .restrict_scroll_to_axis()
                    .pb_2()
                    .when(large, |el| el.child(self.detail_header(view, row, cx)))
                    .children(properties),
            )
            .into_any_element()
    }

    /// The name of the row's note, which opens it, its folder under it, and
    /// Close.
    fn detail_header(&self, view: &BaseView, row: &BaseRow, cx: &Context<Self>) -> gpui_kit::Div {
        let key = view.name.clone();
        let path = row.path.clone();
        let title = super::file_name(&path).unwrap_or_default().to_string();
        let folder = path
            .parent()
            .map(|p| p.display().to_string())
            .filter(|p| !p.is_empty());
        let theme = cx.theme();
        let large = crate::touch::accessibility_text(cx);
        h_flex()
            .gap_1()
            .pl_3()
            .pr_1()
            .pt_1()
            .items_start()
            .child(
                v_flex()
                    .id("open-row")
                    .flex_1()
                    .min_w_0()
                    .touch_h(44.)
                    .justify_center()
                    .h_auto()
                    // In the link colour: a tap on the name opens the note.
                    .child(
                        div()
                            .w_full()
                            .whitespace_normal()
                            .when(!large, |el| el.line_clamp(2))
                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                            .text_color(theme.link)
                            .child(title),
                    )
                    .children(folder.map(|f| {
                        div()
                            .text_sm()
                            .truncate()
                            .text_color(theme.muted_foreground)
                            .child(f)
                    }))
                    .on_click(self.open_row(&path)),
            )
            .child(
                Button::new("dismiss-row")
                    .ghost()
                    .touch_size(44.)
                    .icon(IconName::Close)
                    .accessibility_label("Close")
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.touch_rows.entry(key.clone()).or_default().detail = None;
                        cx.notify();
                    })),
            )
    }
}
