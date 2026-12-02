//! A board on a touch screen.
//!
//! A phone shows one column at a time under a row of tabs, one per column
//! with its card count. A sideways swipe, over the cards or the tabs, pages
//! to the next column: the columns follow the finger and settle on one when
//! it lifts. A tap on a tab jumps to its column.
//!
//! A long press lifts a card. Dropped on a tab, it moves to that column;
//! held at the edge of the screen it pages the board, and dropped on the
//! cards it lands in the column shown. A long press released in place opens
//! a sheet that moves the card to any column. Back closes the sheet.
//!
//! # The sidebar hand-off
//!
//! A one-finger swipe to the right opens the sidebar drawer of the app,
//! except where content scrolls sideways. The board takes every sideways
//! swipe until it shows its first column at rest (or, wide, is scrolled to
//! its left edge): only there does a swipe to the right leave it, as nested
//! scroll views hand off on iOS. A lifted card, the move sheet or the new
//! card field own every swipe. The board says so to the shell with one
//! `crate::gesture` region ([`BaseViewState::board_region`]), and pages
//! itself by the same rule (`yields_swipe`). A finger that catches the
//! sliding columns starts with no movement: the board and the shell both
//! decide on its first move.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::component::{ActiveTheme, Icon, IconName, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, Bounds, Context, DispatchPhase, ElementId, Entity, InteractiveElement as _,
    IntoElement, LongPressEvent, ParentElement as _, Pixels, Point, ScrollDelta, ScrollEvent,
    ScrollHandle, ScrollSource, StatefulInteractiveElement as _, Styled as _, TouchPhase, canvas,
    div, px, relative,
};

use datalith_core::base::{BaseView, CardImageFit, KanbanConfig};

use super::super::cards;
use super::super::cells::render_property_cell;
use super::super::snapshot::{BaseRow, BaseSnapshot, BaseStatus};
use super::super::table::table_cell_text;
use super::{
    BOARD_GAP, BaseViewState, Column, KanbanState, LONE_COLUMN_GROWTH, build_columns,
    card_draggable, is_folder_group, render_column,
};
use crate::touch::TouchSize as _;
use conv::ConvUtil as _;

/// The height of the band a phone shows of a card's cover.
const COVER_BAND: f32 = 120.;
/// How long the columns take to settle after a swipe.
const SLIDE: Duration = Duration::from_millis(260);
/// A swipe this fast pages even when it travelled little, in points a second.
const FLICK_SPEED: f32 = 400.;
/// How much of the screen width a slow swipe must travel to page.
const PAGE_DISTANCE: f32 = 0.3;
/// How far the first and last columns follow a finger pulling past them.
const RUBBER_BAND: f32 = 0.3;
/// How close to the side of the screen a lifted card pages the board.
const EDGE: f32 = 44.;
/// How long a lifted card waits at the edge before each page.
const EDGE_DWELL: Duration = Duration::from_millis(550);
/// How far a lifted card must travel before it is a drag rather than a hold.
const LIFT_SLOP: f32 = 12.;

/// Where each column's tab was last painted, clipped to what shows.
type TabBounds = Rc<RefCell<Vec<(usize, Bounds<Pixels>)>>>;

#[expect(
    clippy::struct_excessive_bools,
    reason = "independent facts about the swipe under way"
)]
pub(super) struct BoardTouch {
    /// The strip of column pills.
    strip: ScrollHandle,
    pan: Option<Pan>,
    /// The finger lifted from a swipe: its fling still sends scroll events,
    /// which must not scroll the column it ends on.
    settling: bool,
    /// The columns sliding into place: how far they started from it, and when.
    slide: Option<(f32, Instant)>,
    lift: Option<Lift>,
    /// The card whose move sheet is open.
    sheet: Option<PathBuf>,
    /// Changes whenever a lifted card reaches or leaves an edge, so a dwell
    /// timer armed before knows it is stale.
    edge_token: u64,
    /// Where each column's tab was last painted, clipped to what shows, for
    /// a lifted card dropped on one.
    tabs: TabBounds,
    /// The sideways swipe under way is swallowed: a sheet or a field is up.
    swallow: bool,
    /// A wide board owns the sideways swipe under way, and its fling.
    wide_pan: bool,
    /// A finger caught a fling: GPUI starts its swipe with no movement, so
    /// its first move decides whose it is.
    undecided: bool,
}

impl BoardTouch {
    pub(super) fn new() -> Self {
        Self {
            strip: ScrollHandle::new(),
            pan: None,
            settling: false,
            slide: None,
            lift: None,
            sheet: None,
            edge_token: 0,
            tabs: Rc::default(),
            swallow: false,
            wide_pan: false,
            undecided: false,
        }
    }

    /// Whether `event` begins a swipe: a start that moved, or the first move
    /// of a start that did not. Forgets the swipe before it on a start.
    fn begins(&mut self, event: &ScrollEvent, inside: bool) -> bool {
        match event.touch_phase {
            TouchPhase::Started => {
                self.settling = false;
                self.pan = None;
                self.swallow = false;
                self.wide_pan = false;
                let still = event.delta.pixel_delta(px(1.)) == Point::default();
                self.undecided = inside && still;
                inside && !still
            }
            TouchPhase::Moved => std::mem::take(&mut self.undecided),
            TouchPhase::Ended | TouchPhase::Cancelled => {
                self.undecided = false;
                false
            }
        }
    }

    pub(super) fn close_sheet(&mut self) {
        self.sheet = None;
    }

    /// The column whose tab is under `position`.
    fn tab_at(&self, position: Point<Pixels>) -> Option<usize> {
        self.tabs
            .borrow()
            .iter()
            .find(|(_, bounds)| bounds.contains(&position))
            .map(|(ordinal, _)| *ordinal)
    }

    /// How far the shown column sits from its place, positive to the right.
    fn offset(&self, back: bool, forward: bool) -> f32 {
        if let Some(pan) = &self.pan {
            return rubber_band(pan.dx, back, forward);
        }
        match self.slide {
            Some((from, start)) => {
                let progress = start.elapsed().as_secs_f32() / SLIDE.as_secs_f32();
                if progress < 1. {
                    from * (1. - ease_out(progress))
                } else {
                    0.
                }
            }
            None => 0.,
        }
    }

    fn sliding(&self) -> bool {
        self.slide.is_some_and(|(_, start)| start.elapsed() < SLIDE)
    }
}

/// A horizontal swipe in progress.
struct Pan {
    dx: f32,
    /// The latest movements, for the speed of the finger when it lifts.
    samples: Vec<(Instant, f32)>,
}

impl Pan {
    fn new(dx: f32) -> Self {
        Self {
            dx,
            samples: vec![(Instant::now(), dx)],
        }
    }

    fn push(&mut self, delta: f32) {
        self.dx += delta;
        self.samples.push((Instant::now(), delta));
        if self.samples.len() > 8 {
            self.samples.remove(0);
        }
    }

    /// Points a second over the last tenth of a second.
    fn velocity(&self) -> f32 {
        let now = Instant::now();
        let window = Duration::from_millis(100);
        let recent: Vec<_> = self
            .samples
            .iter()
            .filter(|(at, _)| now.duration_since(*at) <= window)
            .collect();
        let Some((first, _)) = recent.first() else {
            return 0.;
        };
        let span = now
            .duration_since(*first)
            .max(Duration::from_millis(16))
            .as_secs_f32();
        recent.iter().map(|(_, delta)| delta).sum::<f32>() / span
    }
}

/// A card held under a finger.
struct Lift {
    path: PathBuf,
    /// The column it was lifted from.
    origin: usize,
    start: Point<Pixels>,
    position: Point<Pixels>,
    moved: bool,
    /// The edge it is held at: -1 for the left, 1 for the right.
    edge: Option<isize>,
}

/// Which way a released swipe pages: -1 back, 1 forward, 0 not at all.
fn settle(dx: f32, velocity: f32, width: f32, back: bool, forward: bool) -> isize {
    let far = width * PAGE_DISTANCE;
    if forward && dx < 0. && (dx < -far || velocity < -FLICK_SPEED) {
        1
    } else if back && dx > 0. && (dx > far || velocity > FLICK_SPEED) {
        -1
    } else {
        0
    }
}

/// What a board says of a pan starting now (`crate::gesture`): `busy` while
/// a card is lifted or a sheet or field is up, `at_left` when a swipe right
/// leaves it for the sidebar, `at_top` when its column shows its top.
const fn board_claim(
    direction: crate::gesture::Direction,
    busy: bool,
    at_left: bool,
    at_top: bool,
) -> crate::gesture::Claim {
    use crate::gesture::{Claim, Direction};
    match direction {
        _ if busy => Claim::Mine,
        Direction::Right if at_left => Claim::Free,
        Direction::Down if at_top => Claim::Free,
        _ => Claim::Mine,
    }
}

/// Whether a swipe starting with `dx` leaves a board for the sidebar: it goes
/// right, from the first column (`back` is false), with the columns at rest.
fn yields_swipe(dx: f32, back: bool, offset: f32) -> bool {
    dx > 0. && !back && offset.abs() < 0.5
}

/// A swipe past the first or last column moves the board less than the finger.
fn rubber_band(dx: f32, back: bool, forward: bool) -> f32 {
    if (dx > 0. && !back) || (dx < 0. && !forward) {
        dx * RUBBER_BAND
    } else {
        dx
    }
}

/// The edge of `left..right` that `x` is held at, if any.
fn edge_at(x: f32, left: f32, right: f32) -> Option<isize> {
    if x < left + EDGE {
        Some(-1)
    } else if x > right - EDGE {
        Some(1)
    } else {
        None
    }
}

/// The column of a board of several under `x`, from the board's left.
fn column_at(x: f32, scrolled: f32, column_width: f32, count: usize) -> Option<usize> {
    let along = x - BOARD_GAP + scrolled;
    if along < 0. {
        return None;
    }
    let index = (along / (column_width + BOARD_GAP))
        .floor()
        .approx_as::<usize>()
        .ok()?;
    (index < count).then_some(index)
}

/// The direction of a step of columns.
const fn sign(step: isize) -> f32 {
    match step.signum() {
        1 => 1.,
        -1 => -1.,
        _ => 0.,
    }
}

fn ease_out(progress: f32) -> f32 {
    1. - (1. - progress).powi(3)
}

/// The title of a card: its first property, or the file name.
fn card_title(snapshot: &BaseSnapshot, view: &BaseView, row: &BaseRow) -> String {
    view.order
        .first()
        .map(|property| table_cell_text(snapshot, property, row))
        .filter(|title| !title.is_empty())
        .or_else(|| super::super::file_name(&row.path).map(str::to_owned))
        .unwrap_or_default()
}

impl BaseViewState {
    fn board_columns(&self) -> Option<Vec<Column>> {
        let BaseStatus::Ready(snapshot) = &self.status else {
            return None;
        };
        let view = snapshot.definition.views.get(snapshot.view_index)?;
        Some(build_columns(snapshot, view))
    }

    fn shown_column_index(&self, columns: &[Column]) -> usize {
        let active = self.kanban.as_ref().and_then(|b| b.active_column.as_ref());
        columns
            .iter()
            .position(|col| Some(&col.raw) == active)
            .unwrap_or_default()
    }

    /// Shows the column `step` columns away, sliding in from the side it is on.
    pub(super) fn page_board(&mut self, step: isize, cx: &mut Context<Self>) -> bool {
        let width = self
            .kanban
            .as_ref()
            .map_or(0., |board| f32::from(board.viewport_width));
        let from = sign(step) * width;
        self.page_board_from(step, from, cx)
    }

    fn page_board_from(&mut self, step: isize, from: f32, _cx: &mut Context<Self>) -> bool {
        let Some(columns) = self.board_columns() else {
            return false;
        };
        let shown = self.shown_column_index(&columns);
        let Some((index, target)) = shown
            .checked_add_signed(step)
            .and_then(|index| Some((index, columns.get(index)?)))
        else {
            return false;
        };
        let Some(board) = self.kanban.as_mut() else {
            return false;
        };
        board.touch.sheet = None;
        if step == 0 {
            return false;
        }
        board.active_column = Some(target.raw.clone());
        board.touch.slide = Some((from, Instant::now()));
        board.touch.strip.scroll_to_item(index);
        true
    }

    /// Follows a sideways swipe over the shown column. Returns whether the
    /// event was the board's, so the column under the finger does not
    /// scroll with it.
    fn board_scroll(
        &mut self,
        event: &ScrollEvent,
        inside: bool,
        width: f32,
        cx: &mut Context<Self>,
    ) -> bool {
        let ScrollDelta::Pixels(delta) = event.delta else {
            return false;
        };
        let (dx, dy) = (f32::from(delta.x), f32::from(delta.y));
        let sideways = dy == 0.;
        let Some(columns) = self.board_columns() else {
            return false;
        };
        let shown = self.shown_column_index(&columns);
        let (back, forward) = (shown > 0, shown.saturating_add(1) < columns.len());
        let Some(board) = self.kanban.as_mut() else {
            return false;
        };
        let busy = board.new_card.is_some();
        let touch = &mut board.touch;
        if touch.begins(event, inside) {
            if !sideways || dx == 0. {
                return false;
            }
            if busy || touch.lift.is_some() || touch.sheet.is_some() {
                touch.swallow = true;
                return true;
            }
            // A finger that catches the columns while they slide carries on
            // from where they are.
            let carried = touch.offset(back, forward);
            if yields_swipe(dx, back, carried) {
                // The first column, at rest: the swipe is the sidebar's.
                return false;
            }
            touch.slide = None;
            touch.pan = Some(Pan::new(carried + dx));
            return true;
        }
        match event.touch_phase {
            TouchPhase::Started => false,
            TouchPhase::Moved => {
                if let Some(pan) = touch.pan.as_mut() {
                    pan.push(dx);
                    true
                } else {
                    touch.swallow || (touch.settling && sideways)
                }
            }
            TouchPhase::Ended | TouchPhase::Cancelled => {
                if std::mem::take(&mut touch.swallow) {
                    return true;
                }
                let Some(mut pan) = touch.pan.take() else {
                    let settling = touch.settling;
                    touch.settling = false;
                    return settling;
                };
                pan.push(dx);
                touch.settling = true;
                let shown_offset = rubber_band(pan.dx, back, forward);
                let step = if event.touch_phase == TouchPhase::Cancelled {
                    0
                } else {
                    settle(pan.dx, pan.velocity(), width, back, forward)
                };
                let from = sign(step).mul_add(width, shown_offset);
                touch.slide = Some((shown_offset, Instant::now()));
                if step != 0 {
                    self.page_board_from(step, from, cx);
                }
                true
            }
        }
    }

    /// Scrolls a wide board with a sideways swipe it owns. Returns whether
    /// the event was the board's.
    #[allow(
        clippy::arithmetic_side_effects,
        reason = "floating-point pixel arithmetic"
    )]
    fn wide_board_scroll(&mut self, event: &ScrollEvent, inside: bool) -> bool {
        let ScrollDelta::Pixels(delta) = event.delta else {
            return false;
        };
        let sideways = delta.y == px(0.) && delta.x != px(0.);
        let Some(board) = self.kanban.as_mut() else {
            return false;
        };
        let handle = &board.h_scroll_handle;
        let mut offset = handle.offset();
        if board.touch.begins(event, inside) {
            let busy = board.new_card.is_some()
                || board.touch.lift.is_some()
                || board.touch.sheet.is_some();
            let at_left = offset.x >= px(0.);
            board.touch.wide_pan = inside && sideways && (busy || !(delta.x > px(0.) && at_left));
            board.touch.swallow = board.touch.wide_pan && busy;
        }
        if !board.touch.wide_pan {
            return false;
        }
        if !board.touch.swallow && sideways {
            offset.x = (offset.x + delta.x).clamp(-handle.max_offset().x, px(0.));
            handle.set_offset(offset);
        }
        true
    }

    /// The board's answer to the shell's pans (`crate::gesture`), read
    /// when a pan starts: a swipe right is the sidebar's only from the first
    /// column at rest (or, wide, at the left edge); every sideways swipe is
    /// the board's while a card is lifted, the move sheet or the new card
    /// field is up; a pull down reveals search from the top of the column.
    pub(super) fn board_region(
        &self,
        columns: &[Column],
        board: &KanbanState,
        one_column: bool,
    ) -> impl IntoElement + use<> {
        let busy =
            board.new_card.is_some() || board.touch.lift.is_some() || board.touch.sheet.is_some();
        let shown = self.shown_column_index(columns);
        let back = shown > 0;
        let slide = board.touch.slide;
        let h_scroll = board.h_scroll_handle.clone();
        // The column whose top a pull down starts from: the one shown, or
        // every column of a wide board.
        let tops: Vec<ScrollHandle> = if one_column {
            columns
                .get(shown)
                .and_then(|c| board.column_scroll_handles.get(c.ordinal))
                .cloned()
                .into_iter()
                .collect()
        } else {
            board.column_scroll_handles.clone()
        };
        crate::gesture::region(move |direction| {
            let at_left = if one_column {
                let offset = match slide {
                    Some((from, start)) if start.elapsed() < SLIDE => from,
                    _ => 0.,
                };
                yields_swipe(1., back, offset)
            } else {
                h_scroll.offset().x >= px(0.)
            };
            let at_top = tops.iter().all(|h| h.offset().y >= px(-0.5));
            board_claim(direction, busy, at_left, at_top)
        })
    }

    fn lift_card(&mut self, path: PathBuf, origin: usize, at: Point<Pixels>) {
        if let Some(board) = self.kanban.as_mut() {
            board.touch.pan = None;
            board.touch.sheet = None;
            board.touch.lift = Some(Lift {
                path,
                origin,
                start: at,
                position: at,
                moved: false,
                edge: None,
            });
        }
    }

    /// Moves, pages or drops the lifted card.
    #[allow(
        clippy::arithmetic_side_effects,
        reason = "floating-point pixel arithmetic"
    )]
    fn board_long_press(
        &mut self,
        event: &LongPressEvent,
        bounds: Bounds<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let Some(board) = self.kanban.as_mut() else {
            return;
        };
        match event.phase {
            TouchPhase::Started => {}
            TouchPhase::Moved => {
                let over_tab = board.touch.tab_at(event.position).is_some();
                let Some(lift) = board.touch.lift.as_mut() else {
                    return;
                };
                lift.position = event.position;
                let travel = event.position - lift.start;
                lift.moved |= f32::from(travel.x).hypot(f32::from(travel.y)) > LIFT_SLOP;
                let edge = edge_at(
                    f32::from(event.position.x),
                    f32::from(bounds.left()),
                    f32::from(bounds.right()),
                )
                .filter(|_| lift.moved && !over_tab);
                if edge != lift.edge {
                    lift.edge = edge;
                    board.touch.edge_token = board.touch.edge_token.wrapping_add(1);
                    if edge.is_some() {
                        Self::arm_board_edge(board_token(self), cx);
                    }
                }
                cx.notify();
            }
            TouchPhase::Ended => {
                let Some(lift) = board.touch.lift.take() else {
                    return;
                };
                board.touch.edge_token = board.touch.edge_token.wrapping_add(1);
                if !lift.moved {
                    board.touch.sheet = Some(lift.path);
                    cx.notify();
                    return;
                }
                let tab = board.touch.tab_at(event.position);
                let Some(columns) = self.board_columns() else {
                    return;
                };
                let target = tab.map_or_else(
                    || self.drop_column(&columns, event.position),
                    |ordinal| columns.iter().find(|column| column.ordinal == ordinal),
                );
                match target {
                    Some(column) if column.ordinal != lift.origin => {
                        let raw = column.raw.clone();
                        self.drop_card_on_column(&lift.path, &raw, cx);
                    }
                    _ => cx.notify(),
                }
            }
            TouchPhase::Cancelled => {
                board.touch.lift = None;
                board.touch.edge_token = board.touch.edge_token.wrapping_add(1);
                cx.notify();
            }
        }
    }

    /// The column a lifted card dropped at `position` lands in.
    #[allow(
        clippy::arithmetic_side_effects,
        reason = "floating-point pixel arithmetic"
    )]
    fn drop_column<'a>(
        &self,
        columns: &'a [Column],
        position: Point<Pixels>,
    ) -> Option<&'a Column> {
        let board = self.kanban.as_ref()?;
        let BaseStatus::Ready(snapshot) = &self.status else {
            return None;
        };
        let view = snapshot.definition.views.get(snapshot.view_index)?;
        if self.shows_one_column(view) {
            return columns.get(self.shown_column_index(columns));
        }
        let config = view.as_kanban()?;
        column_at(
            f32::from(position.x - board.viewport_origin.x),
            -f32::from(board.h_scroll_handle.offset().x),
            config.column_width,
            columns.len(),
        )
        .and_then(|index| columns.get(index))
    }

    /// Pages the board while a lifted card stays at an edge.
    fn arm_board_edge(token: u64, cx: &Context<Self>) {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(EDGE_DWELL).await;
            let _ = this.update(cx, |state, cx| {
                let Some(board) = state.kanban.as_ref() else {
                    return;
                };
                let Some(edge) = board.touch.lift.as_ref().and_then(|lift| lift.edge) else {
                    return;
                };
                if board.touch.edge_token != token {
                    return;
                }
                if state.board_edge_step(edge, cx) {
                    cx.notify();
                }
                Self::arm_board_edge(token, cx);
            });
        })
        .detach();
    }

    #[allow(
        clippy::arithmetic_side_effects,
        reason = "floating-point pixel arithmetic"
    )]
    fn board_edge_step(&mut self, edge: isize, cx: &mut Context<Self>) -> bool {
        let BaseStatus::Ready(snapshot) = &self.status else {
            return false;
        };
        let Some(view) = snapshot.definition.views.get(snapshot.view_index) else {
            return false;
        };
        if self.shows_one_column(view) {
            return self.page_board(edge, cx);
        }
        let (Some(config), Some(board)) = (view.as_kanban(), self.kanban.as_ref()) else {
            return false;
        };
        let handle = &board.h_scroll_handle;
        let mut offset = handle.offset();
        let step = px((config.column_width + BOARD_GAP) * sign(edge));
        offset.x = (offset.x - step).clamp(-handle.max_offset().x, px(0.));
        let changed = offset != handle.offset();
        handle.set_offset(offset);
        changed
    }

    pub(in super::super) fn board_sheet_open(&self) -> bool {
        self.kanban
            .as_ref()
            .is_some_and(|board| board.touch.sheet.is_some())
    }

    /// Closes the move sheet or the new card field, or puts back a lifted card.
    pub(in super::super) fn dismiss_board_control(&mut self) -> bool {
        self.cancel_new_card()
            || self.kanban.as_mut().is_some_and(|board| {
                board.touch.sheet.take().is_some() || board.touch.lift.take().is_some()
            })
    }

    /// The board of a phone: the strip of columns over the one shown, with
    /// its neighbours beside it while a swipe moves them.
    pub(super) fn render_touch_board(
        &self,
        snapshot: &BaseSnapshot,
        view: &BaseView,
        config: &KanbanConfig,
        columns: &[Column],
        board: &KanbanState,
        cx: &Context<Self>,
    ) -> AnyElement {
        let shown = self.shown_column_index(columns);
        let Some(current) = columns.get(shown) else {
            return div().into_any_element();
        };
        let width = f32::from(board.viewport_width);
        let (back, forward) = (shown > 0, shown.saturating_add(1) < columns.len());
        let offset = board.touch.offset(back, forward);
        let moving = offset != 0.;
        // Centered and capped: on the widest screens that still show one
        // column, a card as wide as the screen would be mostly cover image.
        let column_width = width.min(config.column_width * LONE_COLUMN_GROWTH);
        let lifted_from = board.touch.lift.as_ref().map(|lift| lift.origin);
        let page = |index: Option<usize>| {
            let page = h_flex()
                .w(px(width))
                .h_full()
                .flex_shrink_0()
                .justify_center();
            let Some(column) = index.and_then(|index| columns.get(index)) else {
                return page;
            };
            page.when(
                lifted_from.is_some_and(|origin| origin != column.ordinal),
                |page| page.bg(cx.theme().drop_target),
            )
            .child(render_column(
                column,
                snapshot,
                view,
                config,
                column_width,
                board.column_scroll_handles.get(column.ordinal),
                true,
                self,
                cx,
            ))
        };
        // The neighbours are drawn only while they can be seen.
        let pages = h_flex()
            .absolute()
            .top_0()
            .bottom_0()
            .left(px(offset - width))
            .w(px(width * 3.))
            .child(page(shown.checked_sub(1).filter(|_| moving)))
            .child(page(Some(shown)))
            .child(page(shown.checked_add(1).filter(|_| moving && forward)));
        let viewport = div()
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_hidden()
            .child(pages);
        let hovered = board
            .touch
            .lift
            .as_ref()
            .filter(|lift| lift.moved)
            .and_then(|lift| board.touch.tab_at(lift.position));
        // The swipe layer covers the tabs too: they page the board rather
        // than scroll by themselves, so the tabs and the cards answer a
        // swipe the same way, and hand it to the sidebar at the same place.
        v_flex()
            .relative()
            .size_full()
            .child(column_tabs(columns, current, board, hovered, cx))
            .child(viewport)
            .child(swipe_layer(cx.entity(), board.touch.sliding()))
            .into_any_element()
    }

    /// What floats over a touch board: the lifted card under the finger, and
    /// the move sheet.
    #[allow(
        clippy::arithmetic_side_effects,
        reason = "floating-point pixel arithmetic"
    )]
    pub(super) fn board_overlays(
        snapshot: &BaseSnapshot,
        view: &BaseView,
        columns: &[Column],
        board: &KanbanState,
        one_column: bool,
        cx: &Context<Self>,
    ) -> Vec<AnyElement> {
        let mut overlays = vec![lift_layer(cx.entity()).into_any_element()];
        if !one_column {
            overlays.push(wide_swipe_layer(cx.entity()).into_any_element());
        }
        if let Some(lift) = &board.touch.lift
            && let Some(row) = snapshot.rows.iter().find(|row| row.path == lift.path)
        {
            let width = (f32::from(board.viewport_width) * 0.7).min(280.);
            let local = lift.position - board.viewport_origin;
            // Over a tab the card hangs below the finger, leaving the tab
            // it is dropped on in sight.
            let top = if board.touch.tab_at(lift.position).is_some() {
                px(28.)
            } else {
                px(-28.)
            };
            overlays.push(
                div()
                    .absolute()
                    .left(local.x - px(width / 2.))
                    .top(local.y + top)
                    .w(px(width))
                    .p_3()
                    .rounded(px(6.))
                    .border_1()
                    .border_color(cx.theme().primary)
                    .bg(cx.theme().background)
                    .shadow_lg()
                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                    .line_clamp(2)
                    .child(card_title(snapshot, view, row))
                    .into_any_element(),
            );
        }
        if let Some(path) = &board.touch.sheet
            && let Some(row) = snapshot.rows.iter().find(|row| row.path == *path)
        {
            overlays.push(Self::move_sheet(snapshot, view, columns, row, cx));
        }
        overlays
    }

    /// The bottom sheet a held card opens: every column, the card's own checked.
    fn move_sheet(
        snapshot: &BaseSnapshot,
        view: &BaseView,
        columns: &[Column],
        row: &BaseRow,
        cx: &Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        // Moving the last card of a column takes the column away: the board
        // then follows the card.
        let last = columns
            .iter()
            .find(|column| {
                column
                    .rows
                    .iter()
                    .any(|&index| snapshot.rows.get(index).is_some_and(|r| r.path == row.path))
            })
            .is_some_and(|column| column.rows.len() == 1);
        let rows = columns.iter().map(|column| {
            let here = column
                .rows
                .iter()
                .any(|&index| snapshot.rows.get(index).is_some_and(|r| r.path == row.path));
            let path = row.path.clone();
            let raw = column.raw.clone();
            h_flex()
                .id(("board-move", column.ordinal))
                .w_full()
                .touch_h(48.)
                .flex_shrink_0()
                .px(px(16.))
                .gap(px(12.))
                .child(
                    Icon::new(if here {
                        IconName::Check
                    } else {
                        IconName::ArrowRight
                    })
                    .text_color(theme.muted_foreground),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(column.label.clone()),
                )
                .child(
                    div()
                        .text_color(theme.muted_foreground)
                        .child(column.count.to_string()),
                )
                .when(!here, |row| {
                    row.active(|style| style.bg(theme.accent))
                        .on_click(cx.listener(move |state, _, _, cx| {
                            state.dismiss_board_control();
                            if last && let Some(board) = state.kanban.as_mut() {
                                board.active_column = Some(raw.clone());
                            }
                            state.drop_card_on_column(&path, &raw, cx);
                        }))
                })
        });
        let scrim = div()
            .id("board-move-scrim")
            .absolute()
            .inset_0()
            .bg(gpui_kit::black().opacity(crate::touch::SCRIM))
            .on_click(cx.listener(|state, _, _, cx| {
                if state.dismiss_board_control() {
                    cx.notify();
                }
            }));
        let header = sheet_header(card_title(snapshot, view, row), theme);
        // At accessibility text sizes the heading alone can fill the sheet:
        // it scrolls with the columns.
        let large = crate::touch::accessibility_text(cx);
        let (fixed, scrolled) = if large {
            (None, Some(header))
        } else {
            (Some(header), None)
        };
        let sheet = sheet_frame(theme).children(fixed).child(
            v_flex()
                .id("board-move-columns")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .pb_2()
                .children(scrolled)
                .children(rows),
        );
        div()
            .absolute()
            .inset_0()
            .child(scrim)
            .child(sheet)
            // Open, the sheet keeps every pan: no sidebar or search comes
            // over it.
            .child(crate::gesture::region(|_| crate::gesture::Claim::Mine))
            .into_any_element()
    }
}

/// The heading of the move sheet: the card, then what the sheet does.
fn sheet_header(title: String, theme: &gpui_kit::component::Theme) -> gpui_kit::Div {
    v_flex()
        .flex_shrink_0()
        .px_4()
        .pt_2()
        .pb_1()
        .child(
            div()
                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                .line_clamp(2)
                .child(title),
        )
        .child(
            div()
                .text_sm()
                .text_color(theme.muted_foreground)
                .child("Move to"),
        )
}

/// A bottom sheet with its grabber.
fn sheet_frame(theme: &gpui_kit::component::Theme) -> gpui_kit::Stateful<gpui_kit::Div> {
    v_flex()
        .id("board-move-sheet")
        .occlude()
        .absolute()
        .left_0()
        .right_0()
        .bottom_0()
        .max_h(relative(0.75))
        .bg(theme.popover)
        .rounded_t(theme.radius_lg)
        .border_t_1()
        .border_color(theme.border)
        .shadow_lg()
        .child(
            div()
                .flex_shrink_0()
                .mx_auto()
                .mt_2()
                .w(px(36.))
                .h(px(4.))
                .rounded_full()
                .bg(theme.border),
        )
}

fn board_token(state: &BaseViewState) -> u64 {
    state
        .kanban
        .as_ref()
        .map_or(0, |board| board.touch.edge_token)
}

/// Takes sideways swipes over the columns before the column under the finger
/// can scroll with them.
fn swipe_layer(entity: Entity<BaseViewState>, animating: bool) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, (), window, _| {
            if animating {
                window.request_animation_frame();
            }
            window.on_mouse_event(move |event: &ScrollEvent, phase, _, cx| {
                if phase != DispatchPhase::Capture || event.source != ScrollSource::Touch {
                    return;
                }
                let inside = bounds.contains(&event.position);
                let width = f32::from(bounds.size.width);
                let taken = entity.update(cx, |state, cx| {
                    let taken = state.board_scroll(event, inside, width, cx);
                    if taken {
                        cx.notify();
                    }
                    taken
                });
                if taken {
                    cx.stop_propagation();
                }
            });
        },
    )
    .absolute()
    .size_full()
}

/// Takes the sideways swipes a wide board owns before the columns under the
/// finger can scroll with them, and leaves the others to propagate.
fn wide_swipe_layer(entity: Entity<BaseViewState>) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, (), window, _| {
            window.on_mouse_event(move |event: &ScrollEvent, phase, _, cx| {
                if phase != DispatchPhase::Capture || event.source != ScrollSource::Touch {
                    return;
                }
                let inside = bounds.contains(&event.position);
                let taken = entity.update(cx, |state, cx| {
                    let taken = state.wide_board_scroll(event, inside);
                    if taken {
                        cx.notify();
                    }
                    taken
                });
                if taken {
                    cx.stop_propagation();
                }
            });
        },
    )
    .absolute()
    .size_full()
}

/// The tabs of a phone's board: each column's name and card count, the shown
/// one marked. A tap shows a column; a lifted card dropped on one moves there.
/// The row scrolls only to keep the shown tab in sight, never under a finger.
fn column_tabs(
    columns: &[Column],
    current: &Column,
    board: &KanbanState,
    hovered: Option<usize>,
    cx: &Context<BaseViewState>,
) -> impl IntoElement + use<> {
    let theme = cx.theme();
    let shown = columns
        .iter()
        .position(|col| col.ordinal == current.ordinal)
        .unwrap_or_default();
    // A long name gives way before the count does.
    let widest = px((f32::from(board.viewport_width) * 0.8).max(120.));
    let tabs = Rc::clone(&board.touch.tabs);
    tabs.borrow_mut().clear();
    h_flex()
        .id("kanban-columns")
        .w_full()
        .flex_shrink_0()
        .overflow_x_scroll()
        .track_scroll(&board.touch.strip)
        .px(px(4.))
        .border_b_1()
        .border_color(theme.border)
        .children(columns.iter().enumerate().map(|(index, col)| {
            let chosen = col.ordinal == current.ordinal;
            let ordinal = col.ordinal;
            let tabs = Rc::clone(&tabs);
            h_flex()
                .id(("kanban-column", col.ordinal))
                .relative()
                .flex_shrink_0()
                .max_w(widest)
                .touch_h(44.)
                .px(px(12.))
                .gap(px(6.))
                .when(hovered == Some(ordinal), |tab| {
                    tab.bg(theme.drop_target).rounded(px(6.))
                })
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_color(if chosen {
                            theme.foreground
                        } else {
                            theme.muted_foreground
                        })
                        .when(chosen, |label| {
                            label.font_weight(gpui_kit::FontWeight::SEMIBOLD)
                        })
                        .child(col.label.clone()),
                )
                .child(
                    div()
                        .flex_shrink_0()
                        .text_sm()
                        .text_color(theme.muted_foreground)
                        .child(col.count.to_string()),
                )
                .when(chosen, |tab| {
                    tab.child(
                        div()
                            .absolute()
                            .bottom_0()
                            .left(px(12.))
                            .right(px(12.))
                            .h(px(2.))
                            .bg(theme.foreground),
                    )
                })
                .child(
                    canvas(
                        move |bounds, window, _| {
                            let shown = bounds.intersect(&window.content_mask().bounds);
                            if !shown.is_empty() {
                                tabs.borrow_mut().push((ordinal, shown));
                            }
                        },
                        |_, (), _, _| {},
                    )
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
                )
                .on_click(cx.listener(move |state, _, _, cx| {
                    let step = index.cast_signed().saturating_sub(shown.cast_signed());
                    if state.page_board(step, cx) {
                        cx.notify();
                    }
                }))
        }))
}

/// The heading of a column of a wide touch board: its name, then its count.
pub(super) fn column_heading(column: &Column, cx: &Context<BaseViewState>) -> impl IntoElement {
    let theme = cx.theme();
    h_flex()
        .touch_h(44.)
        .px(px(12.))
        .gap(px(6.))
        .child(
            div()
                .min_w_0()
                .truncate()
                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                .child(column.label.clone()),
        )
        .child(
            div()
                .flex_shrink_0()
                .text_sm()
                .text_color(theme.muted_foreground)
                .child(column.count.to_string()),
        )
}

/// Follows a lifted card until the finger lifts.
fn lift_layer(entity: Entity<BaseViewState>) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, (), window, _| {
            window.on_mouse_event(move |event: &LongPressEvent, phase, _, cx| {
                if phase != DispatchPhase::Bubble || event.phase == TouchPhase::Started {
                    return;
                }
                entity.update(cx, |state, cx| state.board_long_press(event, bounds, cx));
            });
        },
    )
    .absolute()
    .size_full()
}

/// The image of a card. A cover as tall as a phone is wide would leave room
/// for one card a screen: it is cropped to a band. A contained image keeps
/// its shape. At accessibility text sizes the screen holds the words alone.
fn touch_card_image(
    row: &BaseRow,
    view: &BaseView,
    config: &KanbanConfig,
    column_width: f32,
    entity: &Entity<BaseViewState>,
    cx: &Context<BaseViewState>,
) -> Option<gpui_kit::Div> {
    if crate::touch::accessibility_text(cx) {
        return None;
    }
    let card_width = (column_width - 16.0).max(120.0);
    let image = cards::render_card_image(row.image.clone()?, card_width, view, entity.clone(), cx);
    Some(
        div()
            .when(config.image_fit == CardImageFit::Cover, |band| {
                band.max_h(px(COVER_BAND)).overflow_hidden()
            })
            .child(image),
    )
}

/// A card of a touch board: its title, then the properties that have a
/// value, each after its name. A tap opens the note; a long press lifts it.
#[allow(clippy::too_many_arguments)]
pub(super) fn render_touch_card(
    index: usize,
    ordinal: usize,
    row: &BaseRow,
    snapshot: &BaseSnapshot,
    view: &BaseView,
    config: &KanbanConfig,
    column_width: f32,
    state: &BaseViewState,
    cx: &Context<BaseViewState>,
) -> AnyElement {
    let entity = cx.entity();
    let theme = cx.theme();
    let image = touch_card_image(row, view, config, column_width, &entity, cx);
    let image_source = config.image.as_ref().map(|p| p.source.as_str());
    // The column already names the value cards are grouped by.
    let group_source = (!is_folder_group(view)).then_some(config.group.property.source.as_str());
    let large = crate::touch::accessibility_text(cx);
    let properties = view
        .order
        .iter()
        .enumerate()
        .skip(1)
        .filter(|(_, p)| {
            Some(p.source.as_str()) != image_source && Some(p.source.as_str()) != group_source
        })
        .filter(|(_, p)| !table_cell_text(snapshot, p, row).is_empty())
        .map(|(column, property)| {
            let label = div()
                .flex_shrink_0()
                .text_color(theme.muted_foreground)
                .child(snapshot.definition.display_label(property).to_string());
            let value = render_property_cell(
                snapshot,
                row,
                property,
                &state.handler,
                ElementId::Name(format!("base-kanban-cell-{index}-{column}").into()),
                false,
                theme,
            );
            // At accessibility sizes a name and its value no longer fit on
            // one line.
            if large {
                v_flex().w_full().child(label).child(value)
            } else {
                h_flex()
                    .w_full()
                    .min_w_0()
                    .gap_2()
                    .child(label)
                    .child(div().flex_1().min_w_0().child(value))
            }
        });
    let note = row.path.clone();
    let handler = state.handler.clone();
    let body = v_flex()
        .id(ElementId::Name(
            format!("base-kanban-card-body-{index}").into(),
        ))
        .whitespace_normal()
        .gap_1()
        // Points, not rems: at accessibility sizes the words need the room.
        .p(px(12.))
        .child(
            div()
                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                .line_clamp(3)
                .child(card_title(snapshot, view, row)),
        )
        .child(v_flex().gap_0p5().text_sm().children(properties))
        .on_click(move |_, _, cx| {
            let _ = handler.update(cx, |_, cx| {
                cx.emit(crate::handler::FileHandlerEvent::VaultFileRequested(
                    note.clone(),
                    false,
                ));
            });
        });
    let lifted = state
        .kanban
        .as_ref()
        .and_then(|board| board.touch.lift.as_ref())
        .is_some_and(|lift| lift.path == row.path);
    let movable = card_draggable(state, view, row);
    let path = row.path.clone();
    v_flex()
        .id(ElementId::Name(format!("base-kanban-card-{index}").into()))
        .relative()
        .w_full()
        .flex_shrink_0()
        .overflow_hidden()
        .rounded(px(6.))
        .border_1()
        .border_color(theme.border)
        .bg(theme.background)
        .when(lifted, |card| card.opacity(0.4))
        .children(image)
        .child(body)
        .when(movable, |card| {
            card.child(crate::touch::long_press_area(move |at, _, cx| {
                entity.update(cx, |state, cx| {
                    state.lift_card(path.clone(), ordinal, at);
                    cx.notify();
                });
            }))
        })
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{board_claim, column_at, edge_at, rubber_band, settle, yields_swipe};

    #[test]
    fn the_board_lets_the_shell_have_only_the_swipes_it_cannot_use() {
        use crate::gesture::{Claim, Direction};
        // The first column at rest, at its top: the sidebar and search.
        assert_eq!(
            board_claim(Direction::Right, false, true, true),
            Claim::Free
        );
        assert_eq!(board_claim(Direction::Down, false, true, true), Claim::Free);
        // A middle column pages back; a scrolled column scrolls up.
        assert_eq!(
            board_claim(Direction::Right, false, false, true),
            Claim::Mine
        );
        assert_eq!(
            board_claim(Direction::Down, false, true, false),
            Claim::Mine
        );
        assert_eq!(board_claim(Direction::Left, false, true, true), Claim::Mine);
        // A lifted card, the move sheet or the new card field keep it all.
        for direction in [Direction::Right, Direction::Down] {
            assert_eq!(board_claim(direction, true, true, true), Claim::Mine);
        }
    }

    #[test]
    fn only_a_swipe_right_from_the_first_column_at_rest_reaches_the_sidebar() {
        // First column, at rest: right leaves, left pages forward.
        assert!(yields_swipe(8., false, 0.));
        assert!(!yields_swipe(-8., false, 0.));
        // Any later column pages back.
        assert!(!yields_swipe(8., true, 0.));
        // Columns still sliding: the finger catches them.
        assert!(!yields_swipe(8., false, 120.));
    }

    #[test]
    fn a_long_or_fast_swipe_pages_and_a_short_slow_one_stays() {
        assert_eq!(settle(-200., 0., 400., true, true), 1);
        assert_eq!(settle(200., 0., 400., true, true), -1);
        assert_eq!(settle(-40., -900., 400., true, true), 1);
        assert_eq!(settle(-40., -100., 400., true, true), 0);
        // A flick back against the swipe cancels it.
        assert_eq!(settle(-40., 900., 400., true, true), 0);
    }

    #[test]
    fn the_first_and_last_columns_hold() {
        assert_eq!(settle(300., 900., 400., false, true), 0);
        assert_eq!(settle(-300., -900., 400., true, false), 0);
        assert!(rubber_band(100., false, true) < 100.);
        assert!((rubber_band(100., true, true) - 100.).abs() < f32::EPSILON);
    }

    #[test]
    fn a_card_held_near_a_side_pages_toward_it() {
        assert_eq!(edge_at(10., 0., 400.), Some(-1));
        assert_eq!(edge_at(390., 0., 400.), Some(1));
        assert_eq!(edge_at(200., 0., 400.), None);
    }

    #[test]
    fn a_card_dropped_on_a_wide_board_lands_in_the_column_under_it() {
        // Columns of 300 after a 12 pt margin, 12 pt apart.
        assert_eq!(column_at(5., 0., 300., 3), None);
        assert_eq!(column_at(100., 0., 300., 3), Some(0));
        assert_eq!(column_at(400., 0., 300., 3), Some(1));
        assert_eq!(column_at(100., 312., 300., 3), Some(1));
        assert_eq!(column_at(2000., 0., 300., 3), None);
    }
}
