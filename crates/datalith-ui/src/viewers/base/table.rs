use std::cell::RefCell;

use gpui_kit::component::{
    ActiveTheme, Theme, VirtualListScrollHandle, h_flex, v_flex, v_virtual_list,
};
use gpui_kit::component::{scroll::Scrollbar, scroll::ScrollbarMode};
use gpui_kit::{
    AnyElement, Context, ElementId, Font, Hsla, InteractiveElement, IntoElement, ParentElement,
    Pixels, ScrollHandle, Size, StatefulInteractiveElement, Styled, TextRun, Window, div, px, size,
};

use datalith_core::base::{BaseView, TableRowHeight};

use super::{BaseItem, BaseRow, BaseSnapshot, BaseStatus, BaseViewState};

const TABLE_HEADER_HEIGHT: f32 = 32.0;
const TABLE_GROUP_HEADER_WITH_SUMMARIES_HEIGHT: f32 = TABLE_HEADER_HEIGHT + TABLE_FOOTER_HEIGHT;
const TABLE_FOOTER_HEIGHT: f32 = 44.0;
const TABLE_COLUMN_MIN_WIDTH: f32 = 128.0;
const TABLE_COLUMN_MAX_WIDTH: f32 = 512.0;
const TABLE_COLUMN_HORIZONTAL_PADDING: f32 = 32.0;
const TABLE_SHORT_HEIGHT: f32 = 24.0;
const TABLE_MEDIUM_HEIGHT: f32 = 32.0;
const TABLE_TALL_HEIGHT: f32 = 48.0;
const TABLE_EXTRA_TALL_HEIGHT: f32 = 72.0;

#[derive(Default)]
struct ColumnWidths {
    key: Option<(u64, f32, Font)>,
    widths: Vec<Pixels>,
}

pub(super) struct TableState {
    pub(super) scroll_handle: VirtualListScrollHandle,
    pub(super) h_scroll_handle: ScrollHandle,
    pub(super) item_sizes: Vec<Size<Pixels>>,
    pub(super) edit: Option<super::cells::CellEdit>,
    column_widths: RefCell<ColumnWidths>,
}

impl TableState {
    pub(super) fn new() -> Self {
        Self {
            scroll_handle: VirtualListScrollHandle::new(),
            h_scroll_handle: ScrollHandle::new(),
            item_sizes: Vec::new(),
            edit: None,
            column_widths: RefCell::default(),
        }
    }
}

fn build_table_header(
    snapshot: &BaseSnapshot,
    view: &BaseView,
    column_widths: &[Pixels],
    table_min_width: Pixels,
    theme: &Theme,
) -> AnyElement {
    h_flex()
        .w_full()
        .min_w(table_min_width)
        .h(px(TABLE_HEADER_HEIGHT))
        .bg(theme.table_head)
        .border_b_1()
        .border_color(theme.border)
        .children(
            view.order
                .iter()
                .zip(column_widths.iter())
                .map(|(property, width)| {
                    div()
                        .w(*width)
                        .min_w(*width)
                        .max_w(px(TABLE_COLUMN_MAX_WIDTH))
                        .flex_shrink_0()
                        .px_2()
                        .items_center()
                        .text_color(theme.table_head_foreground)
                        .child(snapshot.definition.display_label(property).to_string())
                }),
        )
        .into_any_element()
}

fn render_summary_column(
    display: Option<&super::snapshot::SummaryDisplay>,
    width: Pixels,
    title_color: Hsla,
    text_color: Hsla,
) -> AnyElement {
    let title = display.map_or(String::new(), |display| display.title.clone());
    let text = display.map_or(String::new(), |display| display.text.clone());
    v_flex()
        .w(width)
        .min_w(width)
        .max_w(px(TABLE_COLUMN_MAX_WIDTH))
        .flex_shrink_0()
        .px_2()
        .justify_center()
        .child(div().text_xs().text_color(title_color).child(title))
        .child(div().text_sm().text_color(text_color).child(text))
        .into_any_element()
}

fn build_table_footer(
    snapshot: &BaseSnapshot,
    view: &BaseView,
    column_widths: &[Pixels],
    table_min_width: Pixels,
    theme: &Theme,
) -> Option<AnyElement> {
    if snapshot.summaries.is_empty() {
        return None;
    }
    Some(
        h_flex()
            .w_full()
            .min_w(table_min_width)
            .h(px(TABLE_FOOTER_HEIGHT))
            .bg(theme.table_foot)
            .border_t_1()
            .border_color(theme.border)
            .children(
                view.order
                    .iter()
                    .zip(column_widths.iter())
                    .map(|(property, width)| {
                        render_summary_column(
                            snapshot.summary_for(&property.source),
                            *width,
                            theme.table_foot_foreground,
                            theme.table_foot_foreground,
                        )
                    }),
            )
            .into_any_element(),
    )
}

impl BaseViewState {
    pub(super) fn render_table(
        &self,
        snapshot: &BaseSnapshot,
        view: &BaseView,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let Some(table_state) = self.table.as_ref() else {
            return super::centered_message("Table view state is missing", cx);
        };
        let entity = cx.entity();
        let item_sizes = table_state.item_sizes.clone();
        let handler = self.handler.clone();
        let font_size = f32::from(window.text_style().font_size.to_pixels(window.rem_size()));
        let width_key = (snapshot.id, font_size, window.text_style().font());
        {
            let mut cache = table_state.column_widths.borrow_mut();
            if cache.key.as_ref() != Some(&width_key) {
                cache.widths = column_widths(snapshot, view, window);
                cache.key = Some(width_key);
            }
        }
        let column_widths = table_state.column_widths.borrow().widths.clone();
        let table_min_width = table_width(&column_widths);
        let row_column_widths = column_widths.clone();
        let edit_entity = entity.clone();
        let footer =
            build_table_footer(snapshot, view, &column_widths, table_min_width, cx.theme());
        let header =
            build_table_header(snapshot, view, &column_widths, table_min_width, cx.theme());
        let list = v_virtual_list(
            entity,
            "base-table",
            item_sizes.into(),
            move |state, visible_range, _, cx| {
                let (BaseStatus::Ready(snapshot) | BaseStatus::Empty(snapshot)) = &state.status
                else {
                    return Vec::new();
                };
                let Some(view) = snapshot.definition.views.get(snapshot.view_index) else {
                    return Vec::new();
                };
                visible_range
                    .map(|index| {
                        let edit = state
                            .table
                            .as_ref()
                            .and_then(|table_state| table_state.edit.as_ref());
                        render_table_item(
                            index,
                            snapshot,
                            view,
                            table_min_width,
                            &row_column_widths,
                            &handler,
                            &edit_entity,
                            edit,
                            state.catalog.as_ref(),
                            cx.theme(),
                        )
                    })
                    .collect()
            },
        )
        .track_scroll(&table_state.scroll_handle)
        .size_full();
        let body = div().relative().w_full().flex_1().min_h_0().child(list);
        div()
            .relative()
            .size_full()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .child(
                div()
                    .id("base-table-scroll")
                    .size_full()
                    .overflow_x_scroll()
                    .track_scroll(&table_state.h_scroll_handle)
                    .child(
                        v_flex()
                            .size_full()
                            .min_w(table_min_width)
                            .child(header)
                            .child(body)
                            .children(footer),
                    ),
            )
            .child(
                div().absolute().inset_0().child(
                    Scrollbar::vertical(&table_state.scroll_handle)
                        .mode(ScrollbarMode::Always)
                        .viewport_from_layout(),
                ),
            )
            .child(
                div().absolute().inset_0().child(
                    Scrollbar::horizontal(&table_state.h_scroll_handle)
                        .mode(ScrollbarMode::Always)
                        .viewport_from_layout(),
                ),
            )
            .into_any_element()
    }
}

pub(super) fn row_sizes(snapshot: &BaseSnapshot) -> Vec<Size<Pixels>> {
    let Some(view) = snapshot.definition.views.get(snapshot.view_index) else {
        return Vec::new();
    };
    let table = view.as_table().copied().unwrap_or_default();
    let height = table_row_height(table.row_height);
    snapshot
        .items
        .iter()
        .map(|item| match item {
            BaseItem::Header { label, .. } => size(
                px(1.),
                px(if snapshot.group_summaries_for(label).is_empty() {
                    TABLE_HEADER_HEIGHT
                } else {
                    TABLE_GROUP_HEADER_WITH_SUMMARIES_HEIGHT
                }),
            ),
            BaseItem::Row { .. } => size(px(1.), px(height)),
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
#[allow(clippy::type_complexity)]
fn render_table_item(
    index: usize,
    snapshot: &BaseSnapshot,
    view: &BaseView,
    min_width: Pixels,
    column_widths: &[Pixels],
    handler: &gpui_kit::WeakEntity<crate::handler::FileHandler>,
    view_entity: &gpui_kit::Entity<BaseViewState>,
    edit: Option<&super::cells::CellEdit>,
    catalog: Option<&datalith_vault::VaultCatalog>,
    theme: &Theme,
) -> AnyElement {
    let Some(item) = snapshot.items.get(index) else {
        return div().into_any_element();
    };
    match item {
        BaseItem::Header { label, count, .. } => render_group_header(
            format!("base-table-header-{index}"),
            label,
            *count,
            min_width,
            column_widths,
            view,
            snapshot.group_summaries_for(label),
            theme,
        ),
        BaseItem::Row {
            index: row_index, ..
        } => {
            let Some(row) = snapshot.rows.get(*row_index) else {
                return div().into_any_element();
            };
            render_table_row(
                *row_index,
                snapshot,
                row,
                view,
                min_width,
                column_widths,
                handler,
                view_entity,
                edit,
                catalog,
                theme,
            )
        }
    }
}

const fn table_row_height(height: TableRowHeight) -> f32 {
    match height {
        TableRowHeight::Short => TABLE_SHORT_HEIGHT,
        TableRowHeight::Medium => TABLE_MEDIUM_HEIGHT,
        TableRowHeight::Tall => TABLE_TALL_HEIGHT,
        TableRowHeight::ExtraTall => TABLE_EXTRA_TALL_HEIGHT,
    }
}

#[allow(clippy::too_many_arguments)]
fn render_group_header(
    id: String,
    label: &str,
    count: usize,
    min_width: Pixels,
    column_widths: &[Pixels],
    view: &BaseView,
    summaries: &[super::snapshot::SummaryDisplay],
    theme: &Theme,
) -> AnyElement {
    let mut header = div()
        .id(ElementId::Name(id.into()))
        .w_full()
        .min_w(min_width)
        .h(if summaries.is_empty() {
            px(TABLE_HEADER_HEIGHT)
        } else {
            px(TABLE_GROUP_HEADER_WITH_SUMMARIES_HEIGHT)
        })
        .flex()
        .flex_col()
        .bg(theme.secondary)
        .child(
            h_flex()
                .h(px(TABLE_HEADER_HEIGHT))
                .items_center()
                .px_2()
                .gap_2()
                .text_color(theme.muted_foreground)
                .child(format!("{label} ({count})")),
        );
    if !summaries.is_empty() {
        header =
            header.child(
                h_flex()
                    .h(px(TABLE_FOOTER_HEIGHT))
                    .border_t_1()
                    .border_color(theme.border)
                    .children(view.order.iter().zip(column_widths.iter()).map(
                        |(property, width)| {
                            let display = summaries
                                .iter()
                                .find(|display| display.source == property.source);
                            render_summary_column(
                                display,
                                *width,
                                theme.muted_foreground,
                                theme.foreground,
                            )
                        },
                    )),
            );
    }
    header.into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn render_table_row(
    index: usize,
    snapshot: &BaseSnapshot,
    row: &BaseRow,
    view: &BaseView,
    table_min_width: Pixels,
    column_widths: &[Pixels],
    handler: &gpui_kit::WeakEntity<crate::handler::FileHandler>,
    view_entity: &gpui_kit::Entity<BaseViewState>,
    edit: Option<&super::cells::CellEdit>,
    catalog: Option<&datalith_vault::VaultCatalog>,
    theme: &Theme,
) -> AnyElement {
    let table = view.as_table().copied().unwrap_or_default();
    let read_only = catalog.is_none_or(|catalog| {
        datalith_vault::source::is_read_only(&catalog.root().join(&row.path))
    });
    let has_frontmatter = catalog.is_some_and(|catalog| catalog.has_yaml_frontmatter(&row.path));
    div()
        .id(ElementId::Name(format!("base-table-row-{index}").into()))
        .w_full()
        .min_w(table_min_width)
        .h(px(table_row_height(table.row_height)))
        .flex()
        .items_center()
        .border_b_1()
        .border_color(theme.border)
        .children(
            view.order
                .iter()
                .enumerate()
                .filter_map(|(column, property)| {
                    let width = column_widths.get(column)?;
                    Some(
                        div()
                            .w(*width)
                            .min_w(*width)
                            .max_w(px(TABLE_COLUMN_MAX_WIDTH))
                            .flex_shrink_0()
                            .px_2()
                            .child(super::cells::render_editable_cell(
                                snapshot,
                                row,
                                index,
                                column,
                                property,
                                handler,
                                ElementId::Name(format!("base-cell-{index}-{column}").into()),
                                true,
                                theme,
                                edit,
                                view_entity,
                                read_only,
                                has_frontmatter,
                            )),
                    )
                }),
        )
        .into_any_element()
}

fn column_widths(snapshot: &BaseSnapshot, view: &BaseView, window: &Window) -> Vec<Pixels> {
    let text_style = window.text_style();
    let font_size = text_style.font_size.to_pixels(window.rem_size());
    view.order
        .iter()
        .map(|property| {
            let header_width = measure_text(
                &snapshot.definition.display_label(property),
                window,
                &text_style,
                font_size,
            );
            let content_width = snapshot
                .rows
                .iter()
                .map(|row| {
                    measure_text(
                        &table_cell_text(snapshot, property, row),
                        window,
                        &text_style,
                        font_size,
                    )
                })
                .fold(0.0, f32::max);
            px(
                (header_width.max(content_width) + TABLE_COLUMN_HORIZONTAL_PADDING)
                    .clamp(TABLE_COLUMN_MIN_WIDTH, TABLE_COLUMN_MAX_WIDTH),
            )
        })
        .collect()
}

fn table_width(column_widths: &[Pixels]) -> Pixels {
    px(column_widths.iter().map(|width| f32::from(*width)).sum())
}

pub(super) fn measure_text(
    text: &str,
    window: &Window,
    text_style: &gpui_kit::TextStyle,
    font_size: Pixels,
) -> f32 {
    text.split(['\r', '\n'])
        .map(|line| {
            f32::from(
                window
                    .text_system()
                    .layout_line(
                        line,
                        font_size,
                        &[TextRun {
                            len: line.len(),
                            font: text_style.font(),
                            color: text_style.color,
                            ..Default::default()
                        }],
                        None,
                    )
                    .width,
            )
        })
        .fold(0.0, f32::max)
}

pub(super) fn table_cell_text(
    snapshot: &BaseSnapshot,
    property: &datalith_core::base::DisplayProperty,
    row: &BaseRow,
) -> String {
    if property.source == "file.name" {
        return super::file_name(&row.path).unwrap_or_default().to_string();
    }
    if property.source == "file.links" {
        return row.links.join("  ");
    }
    snapshot
        .projection_value(row, &property.source)
        .map_or_default(super::format_scalar_text)
}
