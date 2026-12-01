//! Kanban board: columns from the `groupBy` values, cards draggable by row.

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::scroll::{Scrollbar, ScrollbarMode};
use gpui_kit::component::{
    ActiveTheme, ElementExt, Sizable, WindowExt as _,
    button::{Button, ButtonVariants},
    h_flex, v_flex,
};
use gpui_kit::{
    AnyElement, AppContext, Context, ElementId, Entity, InteractiveElement, IntoElement,
    ParentElement, Pixels, Render, ScrollHandle, StatefulInteractiveElement, Styled, Subscription,
    Window, div, prelude::FluentBuilder, px,
};

use datalith_core::base::BaseView;
use datalith_vault::file_ops;
use datalith_vault::source;

use super::cards;
use super::cells::render_property_cell;
use super::snapshot::{BaseItem, BaseRow, BaseSnapshot, BaseStatus};
use super::{BaseViewState, centered_message};
use crate::notifications::card_creation_failed;

use std::path::{Path, PathBuf};

mod gestures;

/// How much wider than its configured width a column may grow when it is
/// the only one shown.
const LONE_COLUMN_GROWTH: f32 = 1.4;
/// The space around and between the columns of a board.
const BOARD_GAP: f32 = 12.;

pub(super) struct KanbanState {
    pub(super) h_scroll_handle: ScrollHandle,
    column_scroll_handles: Vec<ScrollHandle>,
    viewport_width: Pixels,
    /// Where the board sits in the window, for what a finger drags over it.
    viewport_origin: gpui_kit::Point<Pixels>,
    active_column: Option<serde_json::Value>,
    /// Swipes, lifted cards and the move sheet of a touch screen.
    touch: gestures::BoardTouch,
    /// The card being named at the top of a column, on a touch screen.
    new_card: Option<NewCard>,
}

/// A card typed into its column before it exists: Return or leaving the
/// field creates the note, an empty field or Back drops it.
struct NewCard {
    /// The group value of the column it goes in.
    raw: serde_json::Value,
    input: Entity<InputState>,
    _subscription: Subscription,
}

impl KanbanState {
    pub(super) fn new() -> Self {
        Self {
            h_scroll_handle: ScrollHandle::new(),
            column_scroll_handles: Vec::new(),
            viewport_width: px(0.),
            viewport_origin: gpui_kit::Point::default(),
            active_column: None,
            touch: gestures::BoardTouch::new(),
            new_card: None,
        }
    }

    pub(super) fn ensure_columns(&mut self, count: usize) {
        while self.column_scroll_handles.len() < count {
            self.column_scroll_handles.push(ScrollHandle::new());
        }
        self.column_scroll_handles.truncate(count);
    }
}

/// Drag payload for a card: the catalog-relative path of the dragged row.
#[derive(Clone)]
pub(super) struct DragCard {
    path: PathBuf,
}

impl Render for DragCard {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let name = self
            .path
            .file_name()
            .map_or_default(|name| name.to_string_lossy().to_string());
        div()
            .px_2()
            .py_1()
            .bg(cx.theme().accent)
            .text_color(cx.theme().accent_foreground)
            .rounded_sm()
            .text_sm()
            .border_1()
            .border_color(cx.theme().border)
            .child(name)
    }
}

struct Column {
    label: String,
    count: usize,
    ordinal: usize,
    rows: Vec<usize>,
    /// Typed group value used when creating or moving cards.
    raw: serde_json::Value,
}

fn build_columns(snapshot: &BaseSnapshot, view: &BaseView) -> Vec<Column> {
    let group_source = view
        .as_kanban()
        .map_or_default(|config| config.group.property.source.clone());
    let mut columns: Vec<Column> = Vec::new();
    for item in &snapshot.items {
        match item {
            BaseItem::Header {
                label,
                count,
                ordinal,
                ..
            } => {
                columns.push(Column {
                    label: label.clone(),
                    count: *count,
                    ordinal: *ordinal,
                    rows: Vec::new(),
                    raw: serde_json::Value::Null,
                });
            }
            BaseItem::Row { index, .. } => {
                if let Some(column) = columns.last_mut() {
                    column.rows.push(*index);
                }
            }
        }
    }
    // Each column's raw group value comes from its own first row.
    for column in &mut columns {
        let Some(row) = column
            .rows
            .first()
            .and_then(|index| snapshot.rows.get(*index))
        else {
            continue;
        };
        let value = snapshot.projection_value(row, &group_source);
        column.raw = value.cloned().unwrap_or_default();
    }
    columns
}

fn folder_drop_destination(note: &Path, folder: &Path) -> Option<PathBuf> {
    if note.parent() == Some(folder) {
        return None;
    }
    Some(datalith_vault::path::unique_path(
        folder,
        &note.file_name()?.to_string_lossy(),
    ))
}

fn is_folder_group(view: &BaseView) -> bool {
    view.as_kanban()
        .is_some_and(|config| config.group.property.source == "file.folder")
}

fn card_draggable(state: &BaseViewState, view: &BaseView, row: &BaseRow) -> bool {
    if state.preview {
        return false;
    }
    let Some(catalog) = state.catalog.as_ref() else {
        return false;
    };
    if source::is_read_only(&catalog.root().join(&row.path)) {
        return false;
    }
    if is_folder_group(view) {
        return true;
    }
    let Some(config) = view.as_kanban() else {
        return false;
    };
    let group_source = &config.group.property.source;
    if group_source.starts_with("file.") || group_source.starts_with("formula.") {
        return false;
    }
    catalog.has_yaml_frontmatter(&row.path)
}

impl BaseViewState {
    /// Whether a touch screen is too narrow for two columns and shows one.
    pub(super) fn shows_one_column(&self, view: &BaseView) -> bool {
        cfg!(any(target_os = "ios", target_os = "android"))
            && !self.preview
            && self
                .kanban
                .as_ref()
                .zip(view.as_kanban())
                .is_some_and(|(board, config)| {
                    board.viewport_width < px(config.column_width.mul_add(2., 36.))
                })
    }

    /// Whether a card can be added to a column of this board.
    pub(super) fn can_create_card(&self, view: &BaseView) -> bool {
        if self.preview {
            return false;
        }
        let writable = self
            .catalog
            .as_ref()
            .is_some_and(|catalog| !source::is_read_only(&catalog.root()));
        let grouped = is_folder_group(view)
            || view.as_kanban().is_some_and(|config| {
                let source = &config.group.property.source;
                !source.starts_with("file.") && !source.starts_with("formula.")
            });
        writable && grouped
    }

    pub(super) fn new_card_columns(&self) -> Vec<(String, serde_json::Value)> {
        let BaseStatus::Ready(snapshot) = &self.status else {
            return Vec::new();
        };
        let Some(view) = snapshot.definition.views.get(snapshot.view_index) else {
            return Vec::new();
        };
        if self.shows_one_column(view) || !self.can_create_card(view) {
            return Vec::new();
        }
        build_columns(snapshot, view)
            .into_iter()
            .map(|column| (column.label, column.raw))
            .collect()
    }

    pub(super) fn begin_card_in_column(
        &mut self,
        chosen: Option<&serde_json::Value>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let BaseStatus::Ready(snapshot) = &self.status else {
            return;
        };
        let Some(view) = snapshot.definition.views.get(snapshot.view_index) else {
            return;
        };
        if !self.can_create_card(view) {
            return;
        }
        let columns = build_columns(snapshot, view);
        let Some(board) = &self.kanban else { return };
        let column = chosen.map_or_else(
            || {
                columns
                    .iter()
                    .find(|col| Some(&col.raw) == board.active_column.as_ref())
                    .or_else(|| columns.first())
            },
            |raw| columns.iter().find(|col| &col.raw == raw),
        );
        let Some(column) = column else { return };
        let (raw, ordinal) = (column.raw.clone(), column.ordinal);
        if chosen.is_some()
            && let Some(config) = view.as_kanban()
        {
            let index = f32::from(u16::try_from(ordinal).unwrap_or(u16::MAX));
            let x = px(index * (config.column_width + BOARD_GAP))
                .min(board.h_scroll_handle.max_offset().x);
            board
                .h_scroll_handle
                .set_offset(gpui_kit::point(px(-f32::from(x)), px(0.)));
        }
        self.begin_new_card(raw, ordinal, window, cx);
    }

    /// Puts a field at the top of a column, focused, where the title of a new
    /// card is typed. The card is created when the title is entered.
    fn begin_new_card(
        &mut self,
        raw: serde_json::Value,
        ordinal: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.preview {
            return;
        }
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Card title"));
        let subscription = cx.subscribe_in(&input, window, |state, _, event, window, cx| {
            if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                state.commit_new_card(window, cx);
            }
        });
        gpui_kit::Focusable::focus_handle(input.read(cx), cx).focus(window, cx);
        window.request_virtual_keyboard();
        let Some(board) = self.kanban.as_mut() else {
            return;
        };
        board.touch.close_sheet();
        if let Some(handle) = board.column_scroll_handles.get(ordinal) {
            handle.set_offset(gpui_kit::Point::default());
        }
        board.new_card = Some(NewCard {
            raw,
            input,
            _subscription: subscription,
        });
        cx.notify();
    }

    /// Creates the card typed in the new card field, if it has a title.
    fn commit_new_card(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(new_card) = self.kanban.as_mut().and_then(|board| board.new_card.take()) else {
            return;
        };
        let title = new_card.input.read(cx).value().trim().to_owned();
        if !title.is_empty()
            && let Err(error) = self.create_kanban_card(&new_card.raw, Some(&title), cx)
        {
            if let Some(board) = self.kanban.as_mut() {
                board.new_card = Some(new_card);
            }
            window.push_notification(card_creation_failed(&error), cx);
        } else {
            window.dismiss_virtual_keyboard();
        }
        cx.notify();
    }

    /// Drops the new card field without creating anything.
    pub(super) fn cancel_new_card(&mut self) -> bool {
        self.kanban
            .as_mut()
            .is_some_and(|board| board.new_card.take().is_some())
    }

    pub(super) fn render_kanban(
        &self,
        snapshot: &BaseSnapshot,
        view: &BaseView,
        cx: &Context<Self>,
    ) -> AnyElement {
        let Some(kanban_state) = self.kanban.as_ref() else {
            return centered_message("Kanban view state is missing", cx);
        };
        let Some(config) = view.as_kanban().cloned() else {
            return centered_message("Kanban view config is missing", cx);
        };
        let column_width = config.column_width;
        let columns = build_columns(snapshot, view);
        if cfg!(any(target_os = "ios", target_os = "android")) && !self.preview {
            let width = kanban_state.viewport_width;
            let viewport = kanban_viewport(width, kanban_state.viewport_origin, cx);
            let one_column = width < px(column_width.mul_add(2., 36.)) && !columns.is_empty();
            let content = if one_column {
                self.render_touch_board(snapshot, view, &config, &columns, kanban_state, cx)
            } else {
                self.kanban_board(snapshot, view, &config, &columns, kanban_state, cx)
            };
            return viewport
                .child(content)
                .child(self.board_region(&columns, kanban_state, one_column))
                .children(Self::board_overlays(
                    snapshot,
                    view,
                    &columns,
                    kanban_state,
                    one_column,
                    cx,
                ))
                .into_any_element();
        }
        self.kanban_board(snapshot, view, &config, &columns, kanban_state, cx)
    }

    fn kanban_board(
        &self,
        snapshot: &BaseSnapshot,
        view: &BaseView,
        config: &datalith_core::base::KanbanConfig,
        columns: &[Column],
        kanban_state: &KanbanState,
        cx: &Context<Self>,
    ) -> AnyElement {
        let column_width = config.column_width;
        let column_handles = &kanban_state.column_scroll_handles;
        // As wide as its columns, so the scroll reaches the last of them.
        let count = f32::from(u16::try_from(columns.len()).unwrap_or(u16::MAX));
        let board = h_flex()
            .gap(px(BOARD_GAP))
            .p(px(BOARD_GAP))
            .flex_shrink_0()
            .min_w(px(count.mul_add(column_width + BOARD_GAP, BOARD_GAP)))
            .h_full()
            .children(columns.iter().map(|column| {
                render_column(
                    column,
                    snapshot,
                    view,
                    config,
                    column_width,
                    column_handles.get(column.ordinal),
                    false,
                    self,
                    cx,
                )
            }))
            .into_any_element();
        div()
            .relative()
            .size_full()
            .flex_1()
            .min_h_0()
            .child(
                div()
                    .id("base-kanban-scroll")
                    .size_full()
                    .overflow_x_scroll()
                    .track_scroll(&kanban_state.h_scroll_handle)
                    .child(board),
            )
            .child(
                div().absolute().inset_0().child(
                    Scrollbar::horizontal(&kanban_state.h_scroll_handle)
                        .mode(ScrollbarMode::Always)
                        .viewport_from_layout(),
                ),
            )
            .into_any_element()
    }

    fn drop_card_on_column(
        &mut self,
        dragged_path: &Path,
        raw: &serde_json::Value,
        cx: &mut Context<Self>,
    ) {
        if self.preview {
            return;
        }
        let snapshot = match &self.status {
            BaseStatus::Ready(snapshot) | BaseStatus::Empty(snapshot) => snapshot.clone(),
            _ => return,
        };
        let Some(row_index) = snapshot
            .rows
            .iter()
            .position(|row| row.path == dragged_path)
        else {
            return;
        };
        let Some(row) = snapshot.rows.get(row_index) else {
            return;
        };
        let Some(view) = snapshot.definition.views.get(snapshot.view_index).cloned() else {
            return;
        };
        let Some(catalog) = self.catalog.clone() else {
            return;
        };
        if source::is_read_only(&catalog.root().join(&row.path)) {
            return;
        }
        let result = if is_folder_group(&view) {
            let old_absolute = catalog.root().join(&row.path);
            let destination_dir = catalog.root().join(raw.as_str().unwrap_or_default());
            let Some(destination) = folder_drop_destination(&old_absolute, &destination_dir) else {
                return;
            };
            datalith_vault::file_ops::rename(&catalog, &old_absolute, &destination).map(|_result| {
                catalog.refresh_paths(vec![old_absolute, destination]);
            })
        } else {
            if !catalog.has_yaml_frontmatter(&row.path) {
                return;
            }
            let Some(config) = view.as_kanban() else {
                return;
            };
            let group_source = &config.group.property.source;
            if group_source.starts_with("file.") || group_source.starts_with("formula.") {
                return;
            }
            let new_value = (!raw.is_null()).then_some(raw);
            let absolute = catalog.root().join(&row.path);
            file_ops::update_frontmatter(&absolute, group_source, new_value).map(|()| {
                catalog.refresh_paths(vec![absolute]);
            })
        };
        if result.is_ok() {
            self.rebuild(cx);
        } else {
            cx.notify();
        }
    }

    /// Creates a note in the column `raw`, named `title` or "New Note".
    ///
    /// A board grouped by folder puts it in that folder. Otherwise it goes
    /// beside the column's cards (or the board's), where the Base's folder
    /// filters still find it.
    fn create_kanban_card(
        &mut self,
        raw: &serde_json::Value,
        title: Option<&str>,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<()> {
        if self.preview {
            return Ok(());
        }
        let snapshot = match &self.status {
            BaseStatus::Ready(snapshot) | BaseStatus::Empty(snapshot) => snapshot.clone(),
            _ => return Ok(()),
        };
        let Some(view) = snapshot.definition.views.get(snapshot.view_index).cloned() else {
            return Ok(());
        };
        let Some(catalog) = self.catalog.clone() else {
            return Ok(());
        };
        let target_dir = if is_folder_group(&view) {
            catalog.root().join(raw.as_str().unwrap_or_default())
        } else {
            let Some(config) = view.as_kanban() else {
                return Ok(());
            };
            let group_source = &config.group.property.source;
            if group_source.starts_with("file.") || group_source.starts_with("formula.") {
                return Ok(());
            }
            card_folder(&snapshot, &view, raw)
                .map_or_else(|| catalog.root(), |folder| catalog.root().join(folder))
        };
        let name = title.map_or_else(|| "New Note.md".to_owned(), card_file_name);
        let group = view
            .as_kanban()
            .filter(|_| !is_folder_group(&view))
            .map(|cfg| {
                let property = &cfg.group.property;
                let key = match &property.path {
                    datalith_core::filter::PropertyPath::Note(parts) => match parts.as_slice() {
                        [key] => key,
                        _ => &property.source,
                    },
                    _ => &property.source,
                };
                (key.as_str(), raw)
            });
        let content = card_content(title, group)?;
        let created = file_ops::create(&target_dir.join(&name), &name, &content)?;
        catalog.refresh_paths(vec![created]);
        self.rebuild(cx);
        Ok(())
    }
}

#[allow(clippy::too_many_arguments)]
fn render_column(
    column: &Column,
    snapshot: &BaseSnapshot,
    view: &BaseView,
    config: &datalith_core::base::KanbanConfig,
    column_width: f32,
    scroll_handle: Option<&ScrollHandle>,
    // The column fills a narrow touch screen by itself, under a strip that
    // already names it.
    alone: bool,
    state: &BaseViewState,
    cx: &Context<BaseViewState>,
) -> AnyElement {
    let entity = cx.entity();
    let cards = column.rows.iter().map(|index| {
        render_card(
            *index,
            column.ordinal,
            snapshot,
            view,
            config,
            column_width,
            &entity,
            state,
            cx,
        )
    });
    // Alone on a phone, the margins are points: they must not grow with the
    // text and squeeze the cards.
    let new_card = state
        .kanban
        .as_ref()
        .and_then(|board| board.new_card.as_ref())
        .filter(|new_card| new_card.raw == column.raw)
        .map(|new_card| new_card_field(&new_card.input, cx));
    let adding = new_card.is_some();
    let cards_list = v_flex()
        .gap_2()
        .map(|list| if alone { list.p(px(8.)) } else { list.p_2() })
        .children(new_card)
        .children(cards);
    let body = match scroll_handle {
        Some(handle) => div()
            .id(ElementId::Name(
                format!("base-kanban-scroll-{}", column.ordinal).into(),
            ))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            // A sideways swipe the board leaves alone (to the sidebar) must
            // not scroll the column instead.
            .restrict_scroll_to_axis()
            .track_scroll(handle)
            .child(cards_list)
            .into_any_element(),
        None => cards_list.flex_1().min_h_0().into_any_element(),
    };
    let raw = column.raw.clone();
    let drop_raw = raw.clone();
    v_flex()
        .id(ElementId::Name(
            format!("base-kanban-column-{}", column.ordinal).into(),
        ))
        .w(px(column_width))
        .flex_shrink_0()
        .h_full()
        .when(!alone, |column| {
            column
                .rounded(px(6.))
                .border_1()
                .border_color(cx.theme().border)
        })
        // Alone, the column is the screen: the cards sit on its background.
        .when(!alone, |column| column.bg(cx.theme().secondary))
        .drag_over::<DragCard>(|style, _drag, _window, cx| style.bg(cx.theme().drop_target))
        .on_drop(cx.listener(move |state, drag: &DragCard, _window, cx| {
            state.drop_card_on_column(&drag.path, &drop_raw, cx);
        }))
        .when(!alone, |el| {
            if cfg!(any(target_os = "ios", target_os = "android")) {
                el.child(gestures::column_heading(column, cx))
            } else {
                el.child(
                    div()
                        .px_3()
                        .py_2()
                        .text_color(cx.theme().muted_foreground)
                        .child(format!("{} ({})", column.label, column.count)),
                )
            }
        })
        .child(body)
        // Mobile has one New card button in the content bar at every width.
        .when(
            !cfg!(any(target_os = "ios", target_os = "android")) && !adding,
            |el| {
                el.child(
                    Button::new(ElementId::Name(
                        format!("base-kanban-new-{}", column.ordinal).into(),
                    ))
                    .ghost()
                    .small()
                    .label("+ New")
                    .on_click(cx.listener(move |state, _, window, cx| {
                        if let Err(error) = state.create_kanban_card(&raw, None, cx) {
                            window.push_notification(card_creation_failed(&error), cx);
                        }
                    }))
                    .into_any_element(),
                )
            },
        )
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn render_card(
    index: usize,
    ordinal: usize,
    snapshot: &BaseSnapshot,
    view: &BaseView,
    config: &datalith_core::base::KanbanConfig,
    column_width: f32,
    entity: &Entity<BaseViewState>,
    state: &BaseViewState,
    cx: &Context<BaseViewState>,
) -> AnyElement {
    let Some(row) = snapshot.rows.get(index) else {
        return div().into_any_element();
    };
    if cfg!(any(target_os = "ios", target_os = "android")) && !state.preview {
        return gestures::render_touch_card(
            index,
            ordinal,
            row,
            snapshot,
            view,
            config,
            column_width,
            state,
            cx,
        );
    }
    let card_width = (column_width - 16.0).max(120.0);
    let image = row
        .image
        .clone()
        .map(|image| cards::render_card_image(image, card_width, view, entity.clone(), cx));
    let image_source = config
        .image
        .as_ref()
        .map(|property| property.source.as_str());
    let mut properties = view
        .order
        .iter()
        .enumerate()
        .filter(|(_, property)| image_source != Some(property.source.as_str()))
        .map(|(column, property)| {
            let cell = render_property_cell(
                snapshot,
                row,
                property,
                &state.handler,
                ElementId::Name(format!("base-kanban-cell-{index}-{column}").into()),
                false,
                cx.theme(),
            );
            if column == 0 {
                div().w_full().text_lg().child(cell).into_any_element()
            } else {
                v_flex()
                    .w_full()
                    .min_w_0()
                    .gap_0p5()
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(snapshot.definition.display_label(property).to_string()),
                    )
                    .child(div().w_full().text_base().child(cell))
                    .into_any_element()
            }
        })
        .peekable();
    let has_properties = properties.peek().is_some();
    let card = v_flex()
        .id(ElementId::Name(format!("base-kanban-card-{index}").into()))
        .w_full()
        .flex_shrink_0()
        .overflow_hidden()
        .rounded(px(6.))
        .border_1()
        .border_color(cx.theme().border)
        .bg(cx.theme().background)
        .children(image);
    // The drag source is the card body only:
    // pressing on the image must open it fullscreen.
    let mut body = v_flex()
        .id(ElementId::Name(
            format!("base-kanban-card-body-{index}").into(),
        ))
        .whitespace_normal()
        .gap_1()
        .p_3()
        .when(has_properties, |flex| flex.children(properties));
    if card_draggable(state, view, row) {
        body = body.on_drag(
            DragCard {
                path: row.path.clone(),
            },
            |drag, _offset, _window, cx| {
                cx.stop_propagation();
                cx.new(|_| drag.clone())
            },
        );
    }
    card.child(body).into_any_element()
}

fn kanban_viewport(
    width: Pixels,
    origin: gpui_kit::Point<Pixels>,
    cx: &Context<BaseViewState>,
) -> gpui_kit::Div {
    let entity = cx.entity();
    div()
        .relative()
        .size_full()
        .on_prepaint(move |bounds, window, cx| {
            let measured = bounds.size.width;
            if measured != width || bounds.origin != origin {
                window.defer(cx, move |_, cx| {
                    entity.update(cx, |state, cx| {
                        if let Some(board) = state.kanban.as_mut()
                            && (board.viewport_width != measured
                                || board.viewport_origin != bounds.origin)
                        {
                            board.viewport_width = measured;
                            board.viewport_origin = bounds.origin;
                            cx.notify();
                        }
                    });
                });
            }
        })
}

/// The field a new card's title is typed in, drawn as the card it becomes.
/// The keyboards of touch screens type into it through the app's text
/// input layer, which `UIKit` needs to show one at all.
fn new_card_field(input: &Entity<InputState>, cx: &Context<BaseViewState>) -> AnyElement {
    div()
        .relative()
        .w_full()
        .flex_shrink_0()
        .rounded(px(6.))
        .border_1()
        .border_color(cx.theme().ring)
        .bg(cx.theme().background)
        .p(px(4.))
        .child(Input::new(input).appearance(false).text_base())
        .child(crate::text_input::registration(input))
        .into_any_element()
}

/// The folder, relative to the vault, a new card of the column `raw` goes in:
/// that of the column's first card, else of the board's.
fn card_folder(
    snapshot: &BaseSnapshot,
    view: &BaseView,
    raw: &serde_json::Value,
) -> Option<PathBuf> {
    let columns = build_columns(snapshot, view);
    let row = columns
        .iter()
        .find(|column| column.raw == *raw)
        .and_then(|column| column.rows.first())
        .or_else(|| columns.iter().find_map(|column| column.rows.first()))
        .and_then(|index| snapshot.rows.get(*index))?;
    row.path.parent().map(Path::to_path_buf)
}

/// Write the typed title and column value together, so title filters and the
/// board's grouping see the complete note on the first catalog refresh.
fn card_content(
    title: Option<&str>,
    group: Option<(&str, &serde_json::Value)>,
) -> anyhow::Result<String> {
    let mut fields = serde_json::Map::new();
    if let Some(title) = title.filter(|_| group.is_none_or(|(key, _)| key != "title")) {
        fields.insert("title".into(), title.into());
    }
    if let Some((key, value)) = group.filter(|(_, value)| !value.is_null()) {
        fields.insert(key.into(), value.clone());
    }
    if fields.is_empty() {
        return Ok(String::new());
    }
    let yaml = yaml_serde::to_string(&fields)?;
    Ok(format!("---\n{yaml}---\n"))
}

/// The file name of a note titled `title`: the characters a path cannot hold
/// become dashes, and `.md` is added.
fn card_file_name(title: &str) -> String {
    let stem: String = title
        .trim()
        .trim_start_matches('.')
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            c if c.is_control() => '-',
            c => c,
        })
        .collect();
    let stem = stem.trim();
    if stem.is_empty() {
        "New Note.md".to_owned()
    } else {
        format!("{stem}.md")
    }
}

#[cfg(test)]
mod tests {
    use super::{card_content, card_file_name, folder_drop_destination};

    #[test]
    fn new_cards_have_a_queryable_title_and_the_typed_group() -> anyhow::Result<()> {
        let group = serde_json::json!("reading");
        let text = card_content(Some("Book: one"), Some(("status", &group)))?;
        let yaml = text
            .strip_prefix("---\n")
            .and_then(|s| s.strip_suffix("---\n"))
            .unwrap_or_default();
        let fields: serde_json::Value = yaml_serde::from_str(yaml)?;
        anyhow::ensure!(fields == serde_json::json!({"title":"Book: one", "status":"reading"}));
        anyhow::ensure!(
            card_content(Some("Other"), Some(("title", &group)))? == "---\ntitle: reading\n---\n"
        );
        anyhow::ensure!(card_content(None, None)?.is_empty());
        Ok(())
    }

    use std::path::Path;

    #[test]
    fn a_card_title_becomes_a_safe_file_name() {
        assert_eq!(card_file_name("Buy milk"), "Buy milk.md");
        assert_eq!(card_file_name("  a/b: c?  "), "a-b- c-.md");
        assert_eq!(card_file_name(".hidden"), "hidden.md");
        assert_eq!(card_file_name("..."), "New Note.md");
    }

    #[test]
    fn dropping_in_current_folder_keeps_filename() {
        let folder = Path::new("Books");
        assert_eq!(
            folder_drop_destination(&folder.join("Note.md"), folder),
            None
        );
    }
}
