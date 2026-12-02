//! The shell around the content of a touch screen: the sidebar drawer, the
//! search pulled down from the top, and the gestures that move them.
//!
//! - A pan to the right on content opens the sidebar, following the finger;
//!   a pan to the left or a tap on the dimmed content closes it. On iOS the
//!   swipe from the left edge does the same on content, and goes back in a
//!   page (Settings and its pages, a form), which follows the finger.
//! - A pan down at the top of the content reveals search, following the
//!   finger, unless the keyboard is up or text is being edited. Nothing in
//!   the sidebar does: a pan down in the open drawer scrolls its tree, and
//!   opening the drawer never focuses search or raises the keyboard.
//!
//! Views keep every other pan, and declare the ones they need through
//! `datalith_ui::gesture` regions.
use std::time::Duration;

use datalith_ui::gesture::{Direction, Pan};
use datalith_ui::touch::TouchSize as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Input;
use gpui_kit::component::{ActiveTheme as _, Icon, IconName, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    Animation, AnimationExt as _, AnyElement, BackGestureEvent, BackGesturePhase, Context,
    ScrollDelta, ScrollEvent, TouchPhase, Window, div, px,
};

use super::Workspace;
use super::drawer::Slide;
use super::navigation::{Fold, Panes, Surface};
use gpui_kit::Focusable as _;

/// How far search is pulled before it opens on a slow release.
const PULL: f32 = 64.;
/// A pan to the right that starts this close to the left edge is the edge
/// swipe. GPUI hears it from `UIKit`'s screen-edge recognizer, which never
/// begins for synthesized touches (the simulator's) and may not under the
/// navigation controller: the shell then delivers the pan itself as the same
/// `BackGestureEvent`s, so every listener (the drawer, a page that follows
/// the finger) works from either source. Android gets the same feel.
const EDGE: f32 = 24.;
/// A release faster than this, in points per second, commits an edge swipe
/// whatever its progress, as `UIKit`'s does.
const BACK_COMMIT_VELOCITY: f32 = 300.;
/// How many frames a new tree is drawn in the closed drawer, out of sight:
/// one per quarter pixel the finger can put it at.
pub(super) const WARM_FRAMES: u8 = 4;

thread_local! {
    /// Set while the shell dispatches an edge swipe of its own.
    static SYNTHESIZED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Delivers a step of an edge swipe the shell recognized, once the step of
/// the pan being dispatched is done.
fn send_back(
    window: &Window,
    cx: &mut gpui_kit::App,
    phase: BackGesturePhase,
    start: gpui_kit::Point<gpui_kit::Pixels>,
    progress: f32,
) {
    window.defer(cx, move |window, cx| {
        SYNTHESIZED.with(|s| s.set(true));
        window.dispatch_event(
            gpui_kit::PlatformInput::BackGesture(BackGestureEvent {
                phase,
                start_position: start,
                progress,
            }),
            cx,
        );
        SYNTHESIZED.with(|s| s.set(false));
    });
}

/// How the sidebar comes in from the left edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Sidebar {
    /// Over the content, which it dims: a phone.
    Drawer,
    /// Docked beside the content once open: a wide screen whose sidebar the
    /// person hid.
    Dock,
}

/// What the screen on display allows, recorded as it renders: gestures are
/// decided between frames, from the last one.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Facts {
    pub sidebar: Option<Sidebar>,
    pub sidebar_width: f32,
    pub width: f32,
    /// Search may be pulled down from the content.
    pub search: bool,
    /// A page or a form: the edge swipe goes back.
    pub menu: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Follow {
    None,
    Sidebar,
    Pull,
    Page,
    CloseSearch,
}

/// What the shell does with a pan that begins.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Claim {
    /// The content keeps it.
    None,
    /// It moves the sidebar.
    Sidebar,
    /// It is the swipe from the left edge.
    Edge,
    /// It pulls search down.
    Pull,
}

/// Which pan the shell takes, from the facts of the last frame. Search is
/// pulled from the content only: with the sidebar on screen, sideways pans
/// move it and every other pan, a pull down at the top of its tree among
/// them, stays with what it lists.
fn claim(facts: Facts, sidebar_shown: bool, search_open: bool, edge: bool, pan: &Pan) -> Claim {
    if facts.sidebar.is_some() && sidebar_shown {
        return if pan.direction.axis() == gpui_kit::Axis::Horizontal {
            Claim::Sidebar
        } else {
            Claim::None
        };
    }
    if pan.direction == Direction::Right && f32::from(pan.position.x) <= EDGE && edge {
        return Claim::Edge;
    }
    if search_open || facts.menu {
        return Claim::None;
    }
    match pan.direction {
        Direction::Right if facts.sidebar.is_some() && !pan.mine => Claim::Sidebar,
        Direction::Down if facts.search && pan.free => Claim::Pull,
        _ => Claim::None,
    }
}

/// What puts search away on a frame, so that only a pull down on the
/// content, or a touch on the docked sidebar's own field, turns it on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct SearchFix {
    /// Search pulled down leaves the whole window.
    close: bool,
    /// The field gives up the focus, and the keyboard goes.
    blur: bool,
    /// The query left in the field goes.
    clear: bool,
}

/// `split`: the sidebar sits beside the content; `open`: search pulled
/// down; `focused` and `query`: the state of the one search field.
#[expect(
    clippy::fn_params_excessive_bools,
    reason = "independent facts about one frame"
)]
const fn search_fix(split: bool, open: bool, focused: bool, query: bool) -> SearchFix {
    if split {
        // Unfolded or turned wide while search was pulled down: the docked
        // sidebar shows the query in its own field, but does not take the
        // focus and the keyboard by itself.
        SearchFix {
            close: open,
            blur: open && focused,
            clear: false,
        }
    } else if open {
        SearchFix {
            close: false,
            blur: false,
            clear: false,
        }
    } else {
        // A phone holds a query and the focus in the field only while
        // search is pulled down: a wide layout folded back, or a stray
        // focus, leaves the drawer on its tree, with the keyboard down.
        SearchFix {
            close: false,
            blur: focused,
            clear: query,
        }
    }
}

pub(super) struct Shell {
    pub sidebar: Slide,
    pull: Slide,
    page: Slide,
    follow: Follow,
    /// The edge swipe has the finger: the pan it interrupted is cancelled.
    edge: bool,
    /// An edge swipe the shell recognized from a pan: where it started and
    /// how it moves.
    edge_pan: Option<(gpui_kit::Point<gpui_kit::Pixels>, Slide)>,
    /// `UIKit`'s own edge recognizer began: it carries the swipe on.
    native_edge: bool,
    pub search_open: bool,
    /// Counts the times search opened, to animate each opening.
    search_count: usize,
    pub facts: Facts,
    /// Frames left to draw the closed drawer out of sight: see
    /// [`Workspace::sidebar_layer`].
    pub warm: u8,
}

impl Default for Shell {
    fn default() -> Self {
        Self {
            sidebar: Slide::default(),
            pull: Slide::default(),
            page: Slide::default(),
            follow: Follow::None,
            edge: false,
            edge_pan: None,
            native_edge: false,
            search_open: false,
            search_count: 0,
            facts: Facts::default(),
            warm: 0,
        }
    }
}

impl Shell {
    /// Whether frames must keep coming for something settling.
    pub fn animating(&self) -> bool {
        self.sidebar.animating() || self.pull.animating() || self.page.animating()
    }

    /// Whether the edge swipe has a meaning on the screen on display.
    /// An edge swipe under way keeps it until it ends.
    pub fn claims_edge(&self) -> bool {
        self.edge
            || self.edge_pan.is_some()
            || self.follow == Follow::Page
            || self.facts.menu
            || self.search_open
            || (self.facts.sidebar.is_some() && !self.sidebar.open())
    }

    /// How far a page swiped back has moved right.
    pub fn page_offset(&self) -> Option<f32> {
        self.page.shown().then(|| self.page.position())
    }
}

/// The system's Reduce Motion, which the hosts keep in GPUI's flag.
pub fn reduce_motion(cx: &gpui_kit::App) -> bool {
    cx.reduce_motion()
}

/// How the sidebar comes in on a screen, if it is not already on it.
pub(super) const fn sidebar_kind(fold: Fold, panes: Panes, surface: Surface) -> Option<Sidebar> {
    let content = matches!(
        surface,
        Surface::Folder | Surface::Document | Surface::Deleted
    );
    if !content || !matches!(fold, Fold::Flat) {
        // A page or a form is left with Back; half open, the sidebar keeps
        // its own half.
        None
    } else if !panes.split {
        Some(Sidebar::Drawer)
    } else if panes.hideable && !panes.browser {
        Some(Sidebar::Dock)
    } else {
        None
    }
}

impl Workspace {
    /// What gestures may do on the screen being drawn.
    pub(super) fn gesture_facts(
        &mut self,
        fold: Fold,
        panes: Panes,
        width: gpui_kit::Pixels,
        keyboard: bool,
        w: &Window,
        cx: &Context<Self>,
    ) -> Facts {
        let surface = self.surface();
        let sidebar = if surface == Surface::Document && self.document_sheet_open(cx) {
            None
        } else {
            sidebar_kind(fold, panes, surface)
        };
        let width = f32::from(width);
        let sidebar_width = match sidebar {
            Some(Sidebar::Dock) => {
                f32::from(gpui_kit::rems(17.).to_pixels(w.rem_size())).min(width * 0.4)
            }
            _ => (width * 0.85).min(360.),
        };
        if sidebar.is_none() {
            self.shell.sidebar.reset(0.);
        } else if (sidebar_width - self.shell.facts.sidebar_width).abs() > f32::EPSILON {
            self.shell
                .sidebar
                .resize(self.shell.facts.sidebar_width, sidebar_width);
        }
        // A task list is always "edited", with no reading mode: only text
        // being typed, or a note or definition in Edit, holds search back.
        let editing = self.current().is_some_and(|d| {
            let h = d.handler.read(cx);
            h.is_editing() && h.can_toggle_mode()
        });
        Facts {
            sidebar,
            sidebar_width,
            width,
            // Beside the browser of a wide screen, its own field searches.
            search: sidebar.is_some()
                && (!panes.browser || !panes.split)
                && self.root.is_some()
                && !keyboard
                && !editing,
            menu: surface == Surface::Page,
        }
    }

    /// Adds `content` to `panel`, over the place it returns to while a
    /// page is swiped back from the edge.
    pub(super) fn with_page_swipe(
        &self,
        panel: gpui_kit::Div,
        content: AnyElement,
        cx: &Context<Self>,
    ) -> gpui_kit::Div {
        let Some(offset) = self.shell.page_offset() else {
            return panel.child(content);
        };
        panel.child(
            div()
                .flex_1()
                .min_h_0()
                .relative()
                .child(
                    v_flex()
                        .absolute()
                        .size_full()
                        .opacity(0.6)
                        .child(self.beneath_page(cx)),
                )
                .child(
                    v_flex()
                        .absolute()
                        .top_0()
                        .left(px(offset))
                        .size_full()
                        .bg(cx.theme().background)
                        .border_l_1()
                        .border_color(cx.theme().border)
                        .child(content),
                ),
        )
    }

    /// The arbiter of pans, last so it hears each pan after the views'
    /// regions and before the views: see `datalith_ui::gesture`.
    ///
    /// The swipe from the left edge is claimed here too, wherever it starts,
    /// while it means something on the screen.
    pub(super) fn with_arbiter(&self, panel: gpui_kit::Div, cx: &Context<Self>) -> gpui_kit::Div {
        let take = cx.entity().downgrade();
        let follow = take.clone();
        let edge = take.clone();
        let claims_edge = self.shell.claims_edge();
        let panel = panel.child(
            gpui_kit::canvas(
                |_, _, _| {},
                move |_, (), window, _| {
                    window.on_mouse_event(move |event: &BackGestureEvent, phase, window, cx| {
                        if phase != gpui_kit::DispatchPhase::Bubble {
                            return;
                        }
                        #[cfg(target_os = "ios")]
                        if event.phase == BackGesturePhase::Started && crate::ios::starting_pinch()
                        {
                            // GPUI returns prevent_default to UIKit as permission
                            // to begin. This request belongs to the pinch.
                            window.prevent_default();
                            cx.stop_propagation();
                            return;
                        }
                        if !claims_edge {
                            return;
                        }
                        let native = !SYNTHESIZED.with(std::cell::Cell::get);
                        let _ = edge.update(cx, |s, cx| {
                            if native {
                                s.shell.native_edge = event.phase == BackGesturePhase::Started
                                    || event.phase == BackGesturePhase::Progressed;
                            }
                            s.back_gesture(event, window, cx);
                        });
                        window.prevent_default();
                        cx.stop_propagation();
                    });
                },
            )
            .absolute()
            .size_full(),
        );
        panel.child(datalith_ui::gesture::arbiter(
            move |pan, w, cx| {
                take.update(cx, |s, cx| s.take_pan(pan, w, cx))
                    .unwrap_or(false)
            },
            move |event, w, cx| {
                let _ = follow.update(cx, |s, cx| s.follow_pan(event, w, cx));
            },
        ))
    }

    /// What a page swiped back reveals as it moves.
    pub(super) fn beneath_page(&self, cx: &Context<Self>) -> AnyElement {
        if let Some(page) = self.page_trail.last() {
            return self.render_page(*page, cx);
        }
        self.detail(None, false, cx).into_any_element()
    }

    /// Takes a pan for the shell, or leaves it to the content.
    pub(super) fn take_pan(&mut self, pan: &Pan, w: &Window, cx: &mut Context<Self>) -> bool {
        let shell = &self.shell;
        let claimed = claim(
            shell.facts,
            shell.sidebar.shown(),
            shell.search_open,
            shell.claims_edge(),
            pan,
        );
        // A finger held still past a long press before it moved is a long
        // press drag, even when the busy main thread made GPUI's timer late:
        // it never opens the sidebar.
        let opens = matches!(claimed, Claim::Sidebar | Claim::Edge) && !shell.sidebar.shown();
        if opens && crate::commands::held_as_long_press() {
            return false;
        }
        match claimed {
            Claim::None => false,
            Claim::Sidebar => {
                self.grab_sidebar(w);
                true
            }
            Claim::Edge => {
                let mut slide = Slide::default();
                slide.grab();
                self.shell.edge_pan = Some((pan.position, slide));
                self.shell.native_edge = false;
                send_back(w, cx, BackGesturePhase::Started, pan.position, 0.);
                true
            }
            Claim::Pull => {
                self.shell.pull.grab();
                self.shell.follow = Follow::Pull;
                cx.notify();
                true
            }
        }
    }

    fn grab_sidebar(&mut self, w: &Window) {
        w.dismiss_virtual_keyboard();
        // A sidebar coming in shows where the document on screen is: its
        // folders open and its row, highlighted, in sight.
        if !self.shell.sidebar.shown()
            && let Some(path) = self.active.clone()
            && let Some(tree) = self.folders.first_mut()
        {
            tree.expand_to(&path);
            tree.reveal(&path);
        }
        self.shell.sidebar.grab();
        self.shell.follow = Follow::Sidebar;
    }

    /// One step of a pan the shell took.
    pub(super) fn follow_pan(
        &mut self,
        event: &ScrollEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ScrollDelta::Pixels(delta) = event.delta else {
            return;
        };
        let lifted = matches!(event.touch_phase, TouchPhase::Ended | TouchPhase::Cancelled);
        if let Some((start, slide)) = &mut self.shell.edge_pan {
            let (start, width) = (*start, self.shell.facts.width.max(1.));
            slide.drag(delta.x.into(), width);
            let progress = slide.position() / width;
            let velocity = datalith_ui::fling::release_velocity()
                .filter(|_| lifted)
                .map_or_else(|| slide.velocity(), |v| v.x);
            if self.shell.native_edge {
                // UIKit's recognizer took the touch over and carries it on.
                if lifted {
                    self.shell.edge_pan = None;
                }
                return;
            }
            let phase = if !lifted {
                BackGesturePhase::Progressed
            } else if event.touch_phase == TouchPhase::Ended
                && (velocity > BACK_COMMIT_VELOCITY
                    || (progress > 0.5 && velocity > -BACK_COMMIT_VELOCITY))
            {
                BackGesturePhase::Committed
            } else {
                BackGesturePhase::Cancelled
            };
            if lifted {
                self.shell.edge_pan = None;
            }
            send_back(w, cx, phase, start, progress);
            return;
        }
        match self.shell.follow {
            Follow::Sidebar => {
                // The edge swipe took over the touch and goes on with it.
                if self.shell.edge {
                    return;
                }
                let width = self.shell.facts.sidebar_width;
                self.shell.sidebar.drag(delta.x.into(), width);
                if lifted {
                    self.release_sidebar(datalith_ui::fling::release_velocity().map(|v| v.x), cx);
                }
            }
            Follow::Pull => {
                self.shell.pull.drag(delta.y.into(), PULL * 3.);
                if lifted {
                    self.shell.follow = Follow::None;
                    let reduce = reduce_motion(cx);
                    let open = if event.touch_phase == TouchPhase::Ended {
                        self.shell.pull.release(
                            PULL * 1.5,
                            datalith_ui::fling::release_velocity().map(|v| v.y),
                            reduce,
                        )
                    } else {
                        self.shell.pull.settle_to(0., PULL * 1.5, reduce);
                        false
                    };
                    // Search takes the place of the field drawn so far; a
                    // short pull slides back from where the finger left it.
                    if open {
                        self.shell.pull.reset(0.);
                        self.open_search(w, cx);
                    }
                }
            }
            _ => {}
        }
        cx.notify();
    }

    fn release_sidebar(&mut self, velocity: Option<f32>, cx: &mut Context<Self>) {
        self.shell.follow = Follow::None;
        let width = self.shell.facts.sidebar_width;
        let open = self
            .shell
            .sidebar
            .release(width, velocity, reduce_motion(cx));
        if open && self.shell.facts.sidebar == Some(Sidebar::Dock) {
            // A wide screen docks the sidebar it revealed, as its toggle does.
            self.shell.sidebar.reset(0.);
            self.preferences.sidebar_hidden = false;
            self.save_preferences(cx);
        }
    }

    /// A step of the swipe from the left edge of the screen.
    pub(super) fn back_gesture(
        &mut self,
        event: &BackGestureEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let facts = self.shell.facts;
        match event.phase {
            BackGesturePhase::Started => {
                self.shell.follow = if facts.menu {
                    self.shell.page.grab();
                    self.shell.edge = true;
                    Follow::Page
                } else if self.shell.search_open {
                    Follow::CloseSearch
                } else if facts.sidebar.is_some() {
                    self.grab_sidebar(w);
                    self.shell.edge = true;
                    Follow::Sidebar
                } else {
                    Follow::None
                };
            }
            BackGesturePhase::Progressed => {
                let travel = event.progress * facts.width;
                match self.shell.follow {
                    Follow::Sidebar => self.shell.sidebar.drag_to(travel, facts.sidebar_width),
                    Follow::Page => self.shell.page.drag_to(travel, facts.width),
                    _ => {}
                }
            }
            BackGesturePhase::Committed | BackGesturePhase::Cancelled => {
                self.shell.edge = false;
                match self.shell.follow {
                    Follow::Sidebar => self.release_sidebar(None, cx),
                    Follow::Page => {
                        self.release_page(event.phase == BackGesturePhase::Committed, w, cx);
                    }
                    Follow::CloseSearch => {
                        self.shell.follow = Follow::None;
                        if event.phase == BackGesturePhase::Committed {
                            self.close_search(w, cx);
                        }
                    }
                    Follow::None | Follow::Pull => {}
                }
            }
        }
        cx.notify();
    }

    /// The finger let go of a page swiped from the edge: committed, it
    /// slides off and the place beneath stays; otherwise it slides back.
    fn release_page(&mut self, commit: bool, w: &Window, cx: &Context<Self>) {
        self.shell.follow = Follow::None;
        let reduce = reduce_motion(cx);
        let width = self.shell.facts.width;
        self.shell
            .page
            .settle_to(if commit { width } else { 0. }, width, reduce);
        if commit {
            let delay = if reduce { 0 } else { 200 };
            cx.spawn_in(w, async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(delay))
                    .await;
                let _ = this.update_in(cx, Self::finish_page_swipe);
            })
            .detach();
        }
    }

    /// The page swiped off: the one beneath stays, already in place.
    fn finish_page_swipe(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.shell.page.reset(0.);
        let step = self.navigation_step;
        self.back(w, cx);
        self.navigation_step = step;
        cx.notify();
    }

    pub(super) fn close_sidebar(&mut self, cx: &mut Context<Self>) {
        if self.shell.sidebar.open() || self.shell.sidebar.shown() {
            let width = self.shell.facts.sidebar_width;
            self.shell.sidebar.settle_to(0., width, reduce_motion(cx));
            self.shell.follow = Follow::None;
            cx.notify();
        }
    }

    /// Whether search is pulled down from the top of the screen, as on a
    /// phone, rather than typed in the browser's own field.
    pub(crate) fn pulls_search(&self) -> bool {
        self.shell.facts.sidebar == Some(Sidebar::Drawer)
    }

    /// Puts away whatever turned search on other than a pull down on the
    /// content or a touch on the docked field: see [`search_fix`].
    pub(super) fn settle_search(&mut self, panes: Panes, w: &mut Window, cx: &mut Context<Self>) {
        let fix = search_fix(
            panes.split,
            self.shell.search_open,
            self.search.input.focus_handle(cx).is_focused(w),
            !self.search.query(cx).is_empty(),
        );
        if fix.close {
            self.shell.search_open = false;
        }
        if fix.blur {
            self.focus.focus(w, cx);
            w.dismiss_virtual_keyboard();
        }
        if fix.clear {
            self.search.input.update(cx, |i, cx| i.set_value("", w, cx));
            self.search.task = None;
            self.search.hits.clear();
        }
    }

    pub(super) fn open_search(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.shell.search_open = true;
        self.shell.search_count = self.shell.search_count.wrapping_add(1);
        if !self.search.query(cx).is_empty() {
            self.search.input.update(cx, |i, cx| i.set_value("", w, cx));
        }
        self.search.input.read(cx).focus_handle(cx).focus(w, cx);
        w.request_virtual_keyboard();
        cx.notify();
    }

    pub(super) fn close_search(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.shell.search_open {
            return;
        }
        self.shell.search_open = false;
        w.dismiss_virtual_keyboard();
        if !self.search.query(cx).is_empty() {
            self.search.input.update(cx, |i, cx| i.set_value("", w, cx));
        }
        self.focus.focus(w, cx);
        cx.notify();
    }

    /// Closes what covers the content, the sidebar or search, first.
    /// Returns whether there was one.
    pub(super) fn close_cover(&mut self, w: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.shell.sidebar.open() {
            self.close_sidebar(cx);
            true
        } else if self.shell.search_open {
            self.close_search(w, cx);
            true
        } else {
            false
        }
    }

    /// The content with search pulled over its top while the finger draws it.
    pub(super) fn pulled(&self, content: gpui_kit::Div, cx: &Context<Self>) -> gpui_kit::Div {
        if !self.shell.pull.shown() {
            return content;
        }
        let pulled = self.shell.pull.position();
        // Past the field, the pull resists.
        let shown = if pulled <= PULL {
            pulled
        } else {
            (pulled - PULL).mul_add(0.35, PULL)
        };
        let progress = (shown / PULL).clamp(0., 1.);
        v_flex()
            .flex_1()
            .min_h_0()
            .relative()
            .overflow_hidden()
            .child(
                h_flex()
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .h(px(shown))
                    .items_end()
                    .px_3()
                    .pb_2()
                    .opacity(progress)
                    .child(Self::search_field_look(cx)),
            )
            .child(content.relative().top(px(shown)))
    }

    /// What the search field looks like before it takes the keyboard.
    fn search_field_look(cx: &Context<Self>) -> impl IntoElement + use<> {
        h_flex()
            .w_full()
            .h(px(40.))
            .px_3()
            .gap_2()
            .border_1()
            .border_color(cx.theme().input)
            .rounded(cx.theme().radius)
            .text_color(cx.theme().muted_foreground)
            .child(Icon::new(IconName::Search).size_4())
            .child("Search")
    }

    /// The sidebar over the content, while it is anywhere but closed.
    ///
    /// Closed, it is still drawn for a few frames after its tree is built,
    /// out of sight past the left edge (`browser`: unless the tree is on
    /// screen already): the glyphs and icons of its rows are then rendered
    /// before the first swipe, which moves it at once instead of stalling a
    /// frame to draw them. Each of those frames sits a quarter pixel further,
    /// as the finger will move it.
    pub(super) fn sidebar_layer(
        &mut self,
        browser: bool,
        controls: &super::ScreenControls,
        w: &Window,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        self.shell.facts.sidebar?;
        if !self.shell.sidebar.shown() {
            if browser || self.shell.warm == 0 {
                return None;
            }
            self.shell.warm = self.shell.warm.saturating_sub(1);
            w.request_animation_frame();
            let width = self.shell.facts.sidebar_width;
            let selected = self.current().map(|d| d.path.as_path());
            let contents = self
                .folders
                .last()
                .map(|folder| folder.render(self, selected, cx));
            let shift = f32::from(self.shell.warm) * 0.25;
            return Some(
                v_flex()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(px(-width - 4. + shift))
                    .w(px(width))
                    .bg(cx.theme().background)
                    .children(contents)
                    .into_any_element(),
            );
        }
        let width = self.shell.facts.sidebar_width;
        let position = self.shell.sidebar.position();
        let share = if width > 0. {
            (position / width).clamp(0., 1.)
        } else {
            0.
        };
        let contents = self
            .folders
            .last()
            .map(|folder| self.sidebar_panel(folder, controls, cx));
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .child(
                    div()
                        .id("sidebar-scrim")
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .left(px(position))
                        .right_0()
                        .bg(gpui_kit::black().opacity(datalith_ui::touch::SCRIM * share))
                        .occlude()
                        .on_click(cx.listener(|s, _, _, cx| s.close_sidebar(cx))),
                )
                .child(
                    v_flex()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .left(px(position - width))
                        .w(px(width))
                        .bg(cx.theme().background)
                        .border_r_1()
                        .border_color(cx.theme().border)
                        .occlude()
                        // Pans in the drawer are its own: none reaches the
                        // note beneath, whose top would pull search down.
                        .child(datalith_ui::gesture::occluder())
                        .children(contents),
                )
                .into_any_element(),
        )
    }

    /// The search screen: the field at the top, where it was pulled from,
    /// and what it finds below, within reach above the keyboard.
    pub(super) fn search_screen(&self, cx: &Context<Self>) -> AnyElement {
        let input = &self.search.input;
        let large = datalith_ui::touch::accessibility_text(cx);
        let field = Input::new(input).cleanable(true).prefix(
            Icon::new(IconName::Search)
                .map(|icon| {
                    if large {
                        icon.size(px(24.))
                    } else {
                        icon.size_4()
                    }
                })
                .text_color(cx.theme().muted_foreground),
        );
        // At accessibility sizes Cancel would leave the field no width: it
        // goes under the field instead.
        let header = h_flex()
            .px_3()
            .py_2()
            .gap_2()
            .when(large, |h| h.flex_wrap().justify_end())
            .child(
                div()
                    .flex_1()
                    .min_w(if large {
                        gpui_kit::relative(1.)
                    } else {
                        px(0.).into()
                    })
                    .child(field),
            )
            .child(
                Button::new("search-cancel")
                    .ghost()
                    .label("Cancel")
                    .touch_h(44.)
                    .on_click(cx.listener(|s, _, w, cx| s.close_search(w, cx))),
            );
        #[cfg(any(target_os = "ios", target_os = "android"))]
        let header = header.child(crate::text_input::registration(input));
        let screen = v_flex()
            .flex_1()
            .min_h_0()
            .bg(cx.theme().background)
            .child(header)
            .child(self.search_results(cx));
        if reduce_motion(cx) {
            return screen.into_any_element();
        }
        screen
            .relative()
            .with_animation(
                ("search-open", self.shell.search_count),
                Animation::new(Duration::from_millis(180)).with_easing(gpui_kit::ease_out_quint()),
                |el, t| {
                    el.top(px((1. - t) * -PULL * 0.5))
                        .opacity(0.6f32.mul_add(t, 0.4))
                },
            )
            .into_any_element()
    }

    fn search_results(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let rows = v_flex()
            .id("search-results")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .restrict_scroll_to_axis()
            .px_2()
            .pb_2();
        let search = &self.search;
        let query = search.query(cx);
        let query = query.trim();
        if query.is_empty() && !search.recent.is_empty() {
            let title = div()
                .flex_none()
                .px_2()
                .pt_3()
                .pb_1()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child("Recent");
            return rows.child(title).children(
                search
                    .recent
                    .iter()
                    .map(|path| self.result_row(path, None, cx)),
            );
        }
        rows.children(self.search_rows(query, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::{Claim, EDGE, Facts, SearchFix, Sidebar, claim, search_fix};
    use datalith_ui::gesture::{Direction, Pan};
    use gpui_kit::{point, px};

    fn pan(direction: Direction, x: f32) -> Pan {
        Pan {
            direction,
            position: point(px(x), px(200.)),
            mine: false,
            free: true,
        }
    }

    fn phone() -> Facts {
        Facts {
            sidebar: Some(Sidebar::Drawer),
            sidebar_width: 330.,
            width: 390.,
            search: true,
            menu: false,
        }
    }

    #[test]
    fn a_pull_down_in_the_open_drawer_scrolls_its_tree_and_never_searches() {
        for direction in [Direction::Down, Direction::Up] {
            for edge in [false, true] {
                assert_eq!(
                    claim(phone(), true, false, edge, &pan(direction, 120.)),
                    Claim::None,
                    "{direction:?}"
                );
            }
        }
        // Sideways, the open drawer follows the finger.
        for direction in [Direction::Left, Direction::Right] {
            assert_eq!(
                claim(phone(), true, false, false, &pan(direction, 120.)),
                Claim::Sidebar
            );
        }
    }

    #[test]
    fn a_pull_down_on_the_content_still_searches() {
        assert_eq!(
            claim(phone(), false, false, true, &pan(Direction::Down, 120.)),
            Claim::Pull
        );
        // Not where a view keeps the pan, nor while text is being edited.
        let mut kept = pan(Direction::Down, 120.);
        kept.free = false;
        assert_eq!(claim(phone(), false, false, true, &kept), Claim::None);
        let editing = Facts {
            search: false,
            ..phone()
        };
        assert_eq!(
            claim(editing, false, false, true, &pan(Direction::Down, 120.)),
            Claim::None
        );
        // A swipe right opens the drawer, from the edge or anywhere else.
        assert_eq!(
            claim(
                phone(),
                false,
                false,
                true,
                &pan(Direction::Right, EDGE / 2.)
            ),
            Claim::Edge
        );
        assert_eq!(
            claim(phone(), false, false, true, &pan(Direction::Right, 200.)),
            Claim::Sidebar
        );
    }

    #[test]
    fn opening_the_drawer_never_focuses_search_or_keeps_a_query() {
        // A phone, search not pulled down: a focus or a query left in the
        // field goes, so the drawer opens on its tree without the keyboard.
        assert_eq!(
            search_fix(false, false, true, true),
            SearchFix {
                close: false,
                blur: true,
                clear: true
            }
        );
        assert_eq!(search_fix(false, false, false, false), SearchFix::default());
        // Search pulled down from the content keeps what is typed in it.
        assert_eq!(search_fix(false, true, true, true), SearchFix::default());
    }

    #[test]
    fn the_docked_sidebar_never_takes_the_focus_by_itself() {
        // Unfolded while search was pulled down: the query stays in the
        // docked field, the focus and the keyboard go.
        assert_eq!(
            search_fix(true, true, true, true),
            SearchFix {
                close: true,
                blur: true,
                clear: false
            }
        );
        // A field the person touched keeps the focus they gave it.
        assert_eq!(search_fix(true, false, true, true), SearchFix::default());
    }
}
