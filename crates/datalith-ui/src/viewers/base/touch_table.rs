//! A Base table on a touch screen.
//!
//! A real table, as in Obsidian: every column of the view in its own place,
//! the table scrolling sideways under a heading row that stays at the top and
//! a name column that stays at the left, so a row is never read without its
//! name. Group headings and summaries sit in the rows of the table, each
//! summary under its column, instead of lines of text that grow with their
//! number.
//!
//! A tap on a name opens its note, as a link does; a tap on a value edits it
//! in place, or, where it cannot be edited, opens the sheet of its row,
//! which shows every value whole. A long press on a row opens its sheet too.
//!
//! The name column is drawn over the cells it pins: GPUI has no sticky
//! position, so the column follows the sideways scroll offset, which a scroll
//! notifies the view of.

use super::snapshot::SummaryDisplay;
use super::touch::Rows;
use super::{BaseItem, BaseRow, BaseSnapshot, BaseStatus, BaseViewState, table::table_cell_text};
use crate::handler::FileHandlerEvent;
use crate::touch::TouchSize as _;
use datalith_core::base::{BaseView, DisplayProperty};
use gpui_kit::component::{ActiveTheme, Theme, h_flex, v_flex};
use gpui_kit::{
    AnyElement, Context, Div, FontWeight, Hsla, InteractiveElement as _, IntoElement,
    ParentElement, Pixels, ScrollStrategy, StatefulInteractiveElement as _, Styled, Window, div,
    px, rems, uniform_list,
};

/// The height of every item of the list, rows and group headings alike: a
/// uniform list measures its first item for all. It holds two lines of text,
/// so a long name wraps instead of losing its end.
pub(super) const ROW_HEIGHT: f32 = 56.;
/// The share of the screen the name column may take.
const NAME_SHARE: f32 = 0.45;
const NAME_MIN: f32 = 120.;
const COLUMN_MIN: f32 = 88.;
const COLUMN_MAX: f32 = 220.;
/// The horizontal padding of a cell, both sides, with room for the measured
/// font to differ a little from the one drawn.
const CELL_PADDING: f32 = 32.;

/// The measured widths of the shown columns, for one snapshot at one text size.
pub(super) struct Columns {
    key: (u64, Pixels),
    /// The widest name, unpadded.
    name: f32,
    /// The index in the view's order of each shown column, and its width.
    values: Vec<(usize, Pixels)>,
}

/// The name column's width: the widest name, capped to a share of the screen.
fn name_width(measured: f32, viewport: f32) -> f32 {
    (measured + CELL_PADDING).clamp(NAME_MIN, (viewport * NAME_SHARE).max(NAME_MIN))
}

/// A column's width: its widest value or its heading, within bounds that keep
/// a few columns on screen.
fn column_width(measured: f32) -> f32 {
    (measured + CELL_PADDING).clamp(COLUMN_MIN, COLUMN_MAX)
}

/// Where the pinned column sits in the scrolled table: as far right as the
/// table has scrolled left, within the scroll's range.
fn pinned_left(offset_x: f32, max_x: f32) -> f32 {
    (-offset_x).clamp(0., max_x.max(0.))
}

/// The columns the table shows beside the name: every column of the view but
/// those with nothing to add to it (see [`Rows`]).
pub(super) fn shown_columns<'a>(
    view: &'a BaseView,
    repeats_name: &'a [usize],
) -> impl Iterator<Item = (usize, &'a DisplayProperty)> + 'a {
    view.order
        .iter()
        .enumerate()
        .filter(|(ix, _)| !repeats_name.contains(ix))
}

/// What one row of the grid puts where: the width of the pinned column, its
/// offset in the scrolled table, and the cells after it.
struct Grid {
    name: Pixels,
    left: Pixels,
}

impl Grid {
    fn row(
        &self,
        pinned: impl IntoElement,
        pinned_bg: Hsla,
        cells: impl IntoIterator<Item = (Pixels, AnyElement)>,
        theme: &Theme,
    ) -> Div {
        h_flex()
            .relative()
            .w_full()
            .h_full()
            .child(div().flex_none().w(self.name))
            .children(cells.into_iter().map(|(width, cell)| {
                div()
                    .w(width)
                    .flex_grow(1.)
                    .flex_shrink_0()
                    .h_full()
                    .px_3()
                    .flex()
                    .items_center()
                    .border_r_1()
                    .border_color(theme.border)
                    .child(cell)
            }))
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(self.left)
                    .w(self.name)
                    .px_3()
                    .flex()
                    .items_center()
                    .bg(pinned_bg)
                    .border_r_1()
                    .border_color(theme.border)
                    .child(pinned),
            )
    }
}

impl BaseViewState {
    /// The table with its heading row and its summaries, scrolling sideways
    /// as one; the rows scroll down under the heading.
    pub(super) fn render_touch_table(
        snap: &BaseSnapshot,
        view: &BaseView,
        rows: &Rows,
        edited: Option<usize>,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        Self::measure_columns(snap, view, rows, window);
        let Some(grid) = Self::grid(rows) else {
            return div().into_any_element();
        };
        let columns = rows.columns.borrow();
        let Some(columns) = columns.as_ref() else {
            return div().into_any_element();
        };
        let theme = cx.theme();
        let table_width = px(f32::from(grid.name)
            + columns
                .values
                .iter()
                .map(|(_, w)| f32::from(*w))
                .sum::<f32>());
        let heading = |label: String| {
            div()
                .min_w_0()
                .truncate()
                .text_sm()
                .text_color(theme.muted_foreground)
                .child(label)
                .into_any_element()
        };
        // The name column is there whether the view orders it or not; the
        // Base may still name it.
        let name_label = snap
            .definition
            .properties
            .get("file.name")
            .and_then(|config| config.display_name.clone())
            .unwrap_or_else(|| "Name".to_owned());
        let header = grid
            .row(
                heading(name_label),
                theme.background,
                columns.values.iter().filter_map(|(ix, width)| {
                    let p = view.order.get(*ix)?;
                    Some((
                        *width,
                        heading(snap.definition.display_label(p).to_string()),
                    ))
                }),
                theme,
            )
            .flex_none()
            .h(rems(2.5))
            .border_b_1()
            .border_color(theme.border);
        let footer = footer(&grid, columns, snap, view, theme);
        let mut list = uniform_list(
            format!("base-table-{}", view.name),
            snap.items.len(),
            cx.processor(|state, range: std::ops::Range<usize>, _, cx| {
                let BaseStatus::Ready(snapshot) = &state.status else {
                    return Vec::new();
                };
                let Some(view) = snapshot.definition.views.get(snapshot.view_index) else {
                    return Vec::new();
                };
                range
                    .filter_map(|ix| state.touch_table_item(snapshot, view, ix, cx))
                    .collect()
            }),
        )
        .track_scroll(&rows.scroll)
        .w_full()
        .flex_1();
        // A sideways swipe moves the table, not the rows: a vertical list
        // otherwise turns a horizontal movement into a vertical one.
        list.interactivity().base_style.restrict_scroll_to_axis = Some(true);
        let sideways = div()
            .id(gpui_kit::SharedString::from(format!(
                "base-table-x-{}",
                view.name
            )))
            .size_full()
            .overflow_x_scroll()
            .restrict_scroll_to_axis()
            .track_scroll(&rows.h_scroll)
            .child(
                v_flex()
                    .h_full()
                    .w_full()
                    .min_w(table_width)
                    .child(header)
                    .child(Self::reveal_on_resize(snap, view, rows, edited, cx).child(list))
                    .children(footer),
            );
        // The sidebar hand-off: a swipe right scrolls the table back until
        // it shows its left edge, and only then may it open the sidebar, as
        // nested scrolls do on iOS. The region beside the scrolling element,
        // over its visible part, answers the shell's gesture arbitration
        // from `rows.h_scroll`.
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .child(sideways)
            .child(crate::gesture::scroll_region(
                &rows.h_scroll,
                gpui_kit::Axis::Horizontal,
            ))
            .into_any_element()
    }

    /// The pinned column's width and offset, once the screen is measured.
    fn grid(rows: &Rows) -> Option<Grid> {
        let columns = rows.columns.borrow();
        let columns = columns.as_ref()?;
        let viewport = rows.width.map_or(390., f32::from);
        let max = rows.h_scroll.max_offset();
        Some(Grid {
            name: px(name_width(columns.name, viewport)),
            left: px(pinned_left(
                f32::from(rows.h_scroll.offset().x),
                f32::from(max.x),
            )),
        })
    }

    /// Measures the names and the columns once per snapshot and text size.
    fn measure_columns(snap: &BaseSnapshot, view: &BaseView, rows: &Rows, window: &Window) {
        let style = window.text_style();
        let font_size = style.font_size.to_pixels(window.rem_size());
        let key = (snap.id, font_size);
        if rows.columns.borrow().as_ref().is_some_and(|c| c.key == key) {
            return;
        }
        let measure = |text: &str| super::table::measure_text(text, window, &style, font_size);
        let small = px(f32::from(font_size) * 0.875);
        let measure_heading = |text: &str| super::table::measure_text(text, window, &style, small);
        // A name longer than its share of the screen wraps to a second line.
        let name = snap
            .rows
            .iter()
            .map(|row| measure(super::file_name(&row.path).unwrap_or_default()))
            .fold(0., f32::max);
        let values = shown_columns(view, &rows.repeats_name)
            .filter(|(_, p)| p.source != "file.name")
            .map(|(ix, p)| {
                let widest = snap
                    .rows
                    .iter()
                    .map(|row| measure(&table_cell_text(snap, p, row)))
                    .fold(measure_heading(&snap.definition.display_label(p)), f32::max);
                (ix, px(column_width(widest)))
            })
            .collect();
        *rows.columns.borrow_mut() = Some(Columns { key, name, values });
    }

    fn touch_table_item(
        &self,
        snapshot: &BaseSnapshot,
        view: &BaseView,
        ix: usize,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let rows = self.touch_rows.get(&view.name)?;
        let grid = Self::grid(rows)?;
        let columns = rows.columns.borrow();
        let columns = columns.as_ref()?;
        let theme = cx.theme();
        Some(match snapshot.items.get(ix)? {
            BaseItem::Header { label, count, .. } => {
                let title = h_flex()
                    .min_w_0()
                    .gap_2()
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(label.clone()),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_sm()
                            .text_color(theme.muted_foreground)
                            .child(count.to_string()),
                    );
                grid.row(
                    title,
                    theme.secondary,
                    summary_cells(columns, view, snapshot.group_summaries_for(label), theme),
                    theme,
                )
                .touch_h(ROW_HEIGHT)
                .bg(theme.secondary)
                .border_b_1()
                .border_color(theme.border)
                .into_any_element()
            }
            BaseItem::Row { index, .. } => {
                let row = snapshot.rows.get(*index)?;
                let selected = rows.detail.as_ref() == Some(&row.path);
                // Opaque, as the pinned name covers the cells scrolled under it.
                let bg = if selected {
                    theme.background.blend(theme.selection)
                } else {
                    theme.background
                };
                // A cell is edited in place, unless the sheet of its row is
                // open and edits it there.
                let edit = self
                    .table
                    .as_ref()
                    .and_then(|table| table.edit.as_ref())
                    .filter(|edit| edit.row == *index && rows.detail.is_none());
                let name = div()
                    .id(("base-table-name", ix))
                    .size_full()
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .w_full()
                            .line_clamp(2)
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme.link)
                            .child(super::file_name(&row.path).unwrap_or_default().to_string()),
                    )
                    .on_click(self.open_row(&row.path));
                let cells = columns.values.iter().filter_map(|(column, width)| {
                    let p = view.order.get(*column)?;
                    let cell = edit.filter(|edit| edit.column == *column).map_or_else(
                        || {
                            div()
                                .id(gpui_kit::SharedString::from(format!(
                                    "base-table-cell-{ix}-{column}"
                                )))
                                .size_full()
                                .flex()
                                .items_center()
                                .child(
                                    div()
                                        .w_full()
                                        .line_clamp(2)
                                        .child(table_cell_text(snapshot, p, row)),
                                )
                                .on_click(Self::cell_listener(view, row, *index, ix, *column, cx))
                                .into_any_element()
                        },
                        |edit| self.inline_editor(snapshot, row, *index, *column, p, edit, cx),
                    );
                    Some((*width, cell))
                });
                grid.row(name, bg, cells, theme)
                    .touch_h(ROW_HEIGHT)
                    .bg(bg)
                    .border_b_1()
                    .border_color(theme.border)
                    .child(Self::row_sheet_on_long_press(view, row, cx))
                    .into_any_element()
            }
        })
    }

    /// Opens the note of a row, as following a link does: Back returns to
    /// the Base.
    pub(super) fn open_row(
        &self,
        path: &std::path::Path,
    ) -> impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut gpui_kit::App) + 'static {
        let handler = self.handler.clone();
        let path = path.to_path_buf();
        move |_, _, cx| {
            let _ = handler.update(cx, |_, cx| {
                cx.emit(FileHandlerEvent::VaultFileRequested(path.clone(), false));
            });
        }
    }

    /// A long press on a row opens its sheet: every property of the row,
    /// whole, editable where the cells are.
    pub(super) fn row_sheet_on_long_press(
        view: &BaseView,
        row: &BaseRow,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let key = view.name.clone();
        let path = row.path.clone();
        let state = cx.weak_entity();
        crate::touch::long_press_area(move |_, _, cx| {
            let _ = state.update(cx, |state, cx| {
                state.clear_edits();
                state.touch_rows.entry(key.clone()).or_default().detail = Some(path.clone());
                cx.notify();
            });
        })
    }

    /// The field of a cell being edited in place, in a ring that says so.
    #[allow(clippy::too_many_arguments)]
    fn inline_editor(
        &self,
        snapshot: &BaseSnapshot,
        row: &BaseRow,
        row_index: usize,
        column: usize,
        property: &DisplayProperty,
        edit: &super::cells::CellEdit,
        cx: &Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        div()
            .size_full()
            .flex()
            .items_center()
            .child(
                div()
                    .w_full()
                    .px_1()
                    .border_1()
                    .border_color(if edit.error.is_some() {
                        theme.danger
                    } else {
                        theme.ring
                    })
                    .rounded(theme.radius)
                    .child(super::cells::render_editable_cell(
                        snapshot,
                        row,
                        row_index,
                        column,
                        property,
                        &self.handler,
                        ("base-table-edit", column).into(),
                        true,
                        theme,
                        Some(edit),
                        &cx.entity(),
                        false,
                        true,
                    )),
            )
            .child(crate::text_input::registration(&edit.input))
            .into_any_element()
    }

    /// A touch on a value edits it in place when it can be edited, and
    /// otherwise opens the sheet of its row, which shows it whole.
    fn cell_listener(
        view: &BaseView,
        row: &BaseRow,
        row_index: usize,
        item: usize,
        column: usize,
        cx: &Context<Self>,
    ) -> impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut gpui_kit::App) + 'static {
        let key = view.name.clone();
        let path = row.path.clone();
        cx.listener(move |state, _, window, cx| {
            let editable = state.editable_text(row_index, column);
            let Some(rows) = state.touch_rows.get_mut(&key) else {
                return;
            };
            // The keyboard takes the bottom of the screen: the row stays in sight.
            rows.scroll.scroll_to_item(item, ScrollStrategy::Nearest);
            rows.detail = editable.is_none().then(|| path.clone());
            if let Some((column, initial)) = editable {
                state.begin_cell_edit(false, row_index, column, &initial, window, cx);
            } else {
                state.clear_edits();
                cx.notify();
            }
        })
    }

    /// The text of a cell that can be edited, with its column.
    fn editable_text(&self, row_index: usize, column: usize) -> Option<(usize, String)> {
        let BaseStatus::Ready(snapshot) = &self.status else {
            return None;
        };
        let row = snapshot.rows.get(row_index)?;
        let property = snapshot
            .definition
            .views
            .get(snapshot.view_index)?
            .order
            .get(column)?;
        let catalog = self.catalog.as_ref()?;
        let editable = !datalith_vault::source::is_read_only(&catalog.root().join(&row.path))
            && super::cells::editable_source(
                &property.source,
                catalog.has_yaml_frontmatter(&row.path),
            )
            && !matches!(
                snapshot.projection_value(row, &property.source),
                Some(serde_json::Value::Array(_) | serde_json::Value::Object(_))
            );
        editable.then(|| {
            (
                column,
                super::cells::cell_display_text(snapshot, row, property),
            )
        })
    }
}

/// The row of the table's summaries, when a shown column has one.
fn footer(
    grid: &Grid,
    columns: &Columns,
    snap: &BaseSnapshot,
    view: &BaseView,
    theme: &Theme,
) -> Option<Div> {
    columns
        .values
        .iter()
        .any(|(ix, _)| {
            view.order
                .get(*ix)
                .is_some_and(|p| snap.summary_for(&p.source).is_some())
        })
        .then(|| {
            grid.row(
                div(),
                theme.table_foot,
                summary_cells(columns, view, &snap.summaries, theme),
                theme,
            )
            .flex_none()
            .touch_h(48.)
            .bg(theme.table_foot)
            .border_t_1()
            .border_color(theme.border)
        })
}

/// The summaries of a table or of a group, each under its column: what it is
/// in small muted text over its value.
fn summary_cells(
    columns: &Columns,
    view: &BaseView,
    summaries: &[SummaryDisplay],
    theme: &Theme,
) -> Vec<(Pixels, AnyElement)> {
    columns
        .values
        .iter()
        .map(|(ix, width)| {
            let display = view
                .order
                .get(*ix)
                .and_then(|p| summaries.iter().find(|s| s.source == p.source));
            let cell = v_flex()
                .w_full()
                .min_w_0()
                .children(display.map(|s| {
                    div()
                        .truncate()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(s.title.clone())
                }))
                .children(display.map(|s| div().truncate().text_sm().child(s.text.clone())));
            (*width, cell.into_any_element())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_column_takes_at_most_its_share_of_the_screen() {
        assert!((name_width(1000., 400.) - 180.).abs() < f32::EPSILON);
        assert!((name_width(10., 400.) - NAME_MIN).abs() < f32::EPSILON);
        // A screen too narrow for the share still shows a readable name.
        assert!((name_width(1000., 200.) - NAME_MIN).abs() < f32::EPSILON);
    }

    #[test]
    fn a_column_keeps_a_few_others_on_screen() {
        assert!((column_width(0.) - COLUMN_MIN).abs() < f32::EPSILON);
        assert!((column_width(100.) - 132.).abs() < f32::EPSILON);
        assert!((column_width(900.) - COLUMN_MAX).abs() < f32::EPSILON);
    }

    #[test]
    fn the_name_column_follows_the_scroll_within_its_range() {
        assert!(pinned_left(0., 300.).abs() < f32::EPSILON);
        assert!((pinned_left(-120., 300.) - 120.).abs() < f32::EPSILON);
        // A scroll past the end, before layout clamps it, does not overshoot.
        assert!((pinned_left(-400., 300.) - 300.).abs() < f32::EPSILON);
        assert!(pinned_left(-50., 0.).abs() < f32::EPSILON);
    }
}
