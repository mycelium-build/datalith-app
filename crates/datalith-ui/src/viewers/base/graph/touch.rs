//! The graph under the fingers.
//!
//! - One finger on a note moves it; a tap on a note opens it, as a link.
//! - Two fingers pan and pinch. The native hosts report both as a pinch
//!   whose center moves (`UIPinchGestureRecognizer` and a two-finger
//!   `UIPanGestureRecognizer` on iOS, `android-pinch.patch` on Android), and
//!   a pan thrown with two fingers glides on.
//! - One finger on empty space is not the graph's: its pans go on to the
//!   screen, which opens the sidebar with a swipe right and reveals search
//!   with a pull down. The graph never stops their propagation.
//! - Find, in the screen's bar, lists the notes by name as you type; a note
//!   chosen there is flown to and lit up with its links.

use super::{GraphState, PointerInteraction};
use crate::handler::FileHandlerEvent;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{ActiveTheme, ElementExt as _, Icon, IconName, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, AppContext as _, Context, Div, Entity, Focusable as _, InteractiveElement as _,
    IntoElement, ParentElement as _, ScrollSource, Stateful, StatefulInteractiveElement as _,
    Styled, Subscription, Window, div, px,
};
use std::path::{Path, PathBuf};

/// How far a touch travels, in pixels, before it moves a node instead of
/// opening it.
const DRAG_SLOP: f32 = 8.;
/// A tap opens the nearest node this far from its center, however small it
/// is drawn.
const TOUCH_RADIUS: f32 = 24.;
/// A finger takes hold of a node only this close to its edge: anywhere else
/// the touch is the screen's.
const GRAB_SLACK: f32 = 6.;
const GRAB_RADIUS: f32 = 12.;
/// The least zoom a note found in the list is shown at: its neighbours are named.
const FOUND_ZOOM: f32 = 1.5;
/// The most rows the list of notes shows before it scrolls.
const FIND_ROWS: f32 = 6.;

/// The list that finds a note. Its input is made when the list is first
/// drawn, which is when there is a window to focus it in.
#[derive(Default)]
pub(super) struct Find {
    input: Option<(Entity<InputState>, Subscription)>,
}

pub(super) fn canvas_events(canvas: Stateful<Div>, cx: &Context<GraphState>) -> Stateful<Div> {
    canvas
        // A finger's pan belongs to the screen; a trackpad or a mouse wheel,
        // on an iPad, pans the graph.
        .on_scroll(cx.listener(|state, event: &gpui_kit::ScrollEvent, _, cx| {
            if event.source == ScrollSource::Touch {
                return;
            }
            let delta = event.delta.pixel_delta(px(24.));
            state.hold_camera();
            state.pan_by(delta.x.into(), delta.y.into(), cx);
            cx.stop_propagation();
        }))
        .on_pinch(cx.listener(|state, event: &gpui_kit::PinchEvent, _, cx| {
            state.pinch(event, cx);
        }))
        // A touch on a node is claimed by `node_drag`; a tap beside one opens
        // it all the same, and a tap on empty space puts out the found note.
        .on_click(cx.listener(|state, event: &gpui_kit::ClickEvent, _, cx| {
            let near = state
                .local_position(event.position())
                .and_then(|local| state.node_near(local, |_| TOUCH_RADIUS))
                .and_then(|ix| {
                    Some(
                        state
                            .snapshot
                            .as_ref()?
                            .nodes
                            .get(ix)?
                            .relative_path
                            .clone(),
                    )
                });
            if let Some(path) = near {
                state.open_note(path, cx);
            } else {
                state.selected = None;
                cx.notify();
            }
        }))
        .child(node_drag(cx))
        // The canvas does not scroll: a pull down on empty space reveals
        // search as at the top of any content. A drag on a node is claimed
        // before it becomes a pan, so it never reaches the shell.
        .child(crate::gesture::region(|direction| match direction {
            crate::gesture::Direction::Down => crate::gesture::Claim::Free,
            _ => crate::gesture::Claim::Pass,
        }))
}

/// Lets a finger take hold of a node: a touch that starts on one is claimed
/// before it can become a pan, then moves the node, or opens it when it
/// lifts without moving.
fn node_drag(cx: &Context<GraphState>) -> impl IntoElement + use<> {
    use gpui_kit::{DispatchPhase, TouchDragEvent};
    let entity = cx.weak_entity();
    gpui_kit::canvas(
        |_, _, _| {},
        move |_, (), window, _| {
            window.on_mouse_event(move |event: &TouchDragEvent, phase, window, cx| {
                if phase != DispatchPhase::Bubble {
                    return;
                }
                let claimed = entity
                    .update(cx, |state, cx| state.touch_drag(event, cx))
                    .unwrap_or(false);
                if claimed {
                    window.prevent_default();
                    cx.stop_propagation();
                }
            });
        },
    )
    .absolute()
    .size_full()
}

/// The notes of `entries` whose name holds `query`, ignoring case: names
/// that start with it first, then by name.
fn matching<'a>(entries: &'a [(String, PathBuf)], query: &str) -> Vec<&'a (String, PathBuf)> {
    let query = query.trim().to_lowercase();
    let mut found: Vec<_> = entries
        .iter()
        .filter_map(|entry| {
            let name = entry.0.to_lowercase();
            let at = name.find(&query)?;
            Some((at != 0, entry))
        })
        .collect();
    // `entries` is sorted by name, and the sort is stable.
    found.sort_by_key(|(later, _)| *later);
    found.into_iter().map(|(_, entry)| entry).collect()
}

impl GraphState {
    /// The node drawn nearest to `local`, within `reach` of the node's drawn
    /// radius, or within the drawn radius itself.
    fn node_near(&self, local: gpui_kit::Point<f32>, reach: impl Fn(f32) -> f32) -> Option<usize> {
        let viewport = self.viewport()?;
        self.snapshot
            .as_ref()?
            .nodes
            .iter()
            .enumerate()
            .filter_map(|(ix, node)| {
                let point = self.camera.world_to_screen(node.position, viewport);
                let distance = (point.x - local.x).hypot(point.y - local.y);
                let radius = node.radius * self.camera.zoom;
                (distance <= radius.max(reach(radius))).then_some((ix, distance))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(ix, _)| ix)
    }

    /// Opens a note of the graph, as a link from it: Back returns here.
    fn open_note(&self, path: PathBuf, cx: &mut Context<Self>) {
        if self.preview {
            return;
        }
        let _ = self.handler.update(cx, |_, cx| {
            cx.emit(FileHandlerEvent::VaultFileRequested(path, false));
        });
    }

    /// Follows one step of a touch. Returns whether the touch belongs to a node.
    fn touch_drag(&mut self, event: &gpui_kit::TouchDragEvent, cx: &mut Context<Self>) -> bool {
        use gpui_kit::TouchPhase;
        if event.phase == TouchPhase::Started {
            if self
                .sheet_bounds
                .is_some_and(|sheet| self.find.is_some() && sheet.contains(&event.start_position))
            {
                return false;
            }
            let Some(local) = self.local_position(event.start_position) else {
                return false;
            };
            let Some(node) = self.node_near(local, |radius| (radius + GRAB_SLACK).max(GRAB_RADIUS))
            else {
                return false;
            };
            self.hold_camera();
            self.interaction = Some(PointerInteraction {
                start: local,
                last: local,
                node: Some(node),
                moved: false,
            });
            cx.notify();
            return true;
        }
        let Some(mut interaction) = self.interaction else {
            return false;
        };
        let Some((bounds, viewport)) = self.canvas_bounds.zip(self.viewport()) else {
            return false;
        };
        // The finger may leave the canvas while it holds the node.
        let local = gpui_kit::point(
            f32::from(event.position.x) - f32::from(bounds.origin.x),
            f32::from(event.position.y) - f32::from(bounds.origin.y),
        );
        interaction.moved |=
            (local.x - interaction.start.x).hypot(local.y - interaction.start.y) > DRAG_SLOP;
        interaction.last = local;
        let world = self.camera.screen_to_world(local, viewport);
        let node = interaction
            .node
            .zip(self.snapshot.as_mut())
            .and_then(|(ix, snapshot)| snapshot.nodes.get_mut(ix));
        let mut tapped = None;
        if let Some(node) = node {
            if interaction.moved {
                node.position = world;
                node.velocity = gpui_kit::Point::default();
                self.simulation.reheat();
            }
            if event.phase == TouchPhase::Ended && !interaction.moved {
                tapped = Some(node.relative_path.clone());
            }
        }
        self.interaction = (event.phase == TouchPhase::Moved).then_some(interaction);
        if let Some(path) = tapped {
            self.open_note(path, cx);
        }
        cx.notify();
        true
    }

    /// Makes the input of the list when it opens, and puts the keyboard
    /// away when it closes.
    pub(super) fn prepare_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(find) = &mut self.find else {
            if std::mem::take(&mut self.found) {
                window.dismiss_virtual_keyboard();
            }
            return;
        };
        self.found = true;
        if find.input.is_some() {
            return;
        }
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Find a note"));
        let subscription = cx.subscribe(&input, |state, input, event, cx| match event {
            InputEvent::PressEnter { .. } => {
                let query = input.read(cx).value().to_string();
                let first = matching(&state.note_entries(), &query)
                    .first()
                    .map(|(_, path)| path.clone());
                if let Some(path) = first {
                    state.find_note(&path, cx);
                }
            }
            InputEvent::Change => cx.notify(),
            _ => {}
        });
        input.focus_handle(cx).focus(window, cx);
        find.input = Some((input, subscription));
    }

    pub(super) fn touch_layout(
        &self,
        canvas: AnyElement,
        rem: gpui_kit::Pixels,
        cx: &Context<Self>,
    ) -> AnyElement {
        let mut layout = div().relative().size_full().child(canvas);
        if let Some(sheet) = self.find_sheet(rem, cx) {
            // The sheet lies over the graph, which keeps its size: opening it
            // never moves the nodes under the finger. A touch on it stays on
            // it: it neither pans nor clears the graph.
            let entity = cx.weak_entity();
            let known = self.sheet_bounds;
            layout = layout.child(
                v_flex()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .occlude()
                    .on_prepaint(move |bounds, window, cx| {
                        if known != Some(bounds) {
                            window.defer(cx, move |_, cx| {
                                let _ =
                                    entity.update(cx, |state, _| state.sheet_bounds = Some(bounds));
                            });
                        }
                    })
                    .child(sheet),
            );
        }
        layout.into_any_element()
    }

    /// Back puts out the found note before leaving the Base.
    pub(crate) fn clear_selection(&mut self, cx: &mut Context<Self>) -> bool {
        let cleared = self.selected.take().is_some();
        if cleared {
            cx.notify();
        }
        cleared
    }

    /// Lights up a note and flies to it, close enough to read the names
    /// around it.
    fn find_note(&mut self, path: &Path, cx: &mut Context<Self>) {
        self.find = None;
        self.selected = Some(path.to_owned());
        let node = self
            .snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.nodes.iter().find(|n| n.relative_path == path));
        if let Some(position) = node.map(|node| node.position) {
            let zoom = self.camera.zoom.max(FOUND_ZOOM);
            let to = super::camera::Camera {
                pan: gpui_kit::point(-position.x * zoom, -position.y * zoom),
                zoom,
            };
            self.fly_to(to, false, cx);
        }
        cx.notify();
    }

    /// Opens the list that finds a note, or closes it.
    pub(crate) fn toggle_note_list(&mut self, cx: &mut Context<Self>) {
        self.find = match self.find {
            Some(_) => None,
            None => Some(Find::default()),
        };
        cx.notify();
    }

    /// Back closes the list before putting out the found note.
    pub(crate) fn close_note_choice(&mut self, cx: &mut Context<Self>) -> bool {
        let closed = self.find.take().is_some();
        if closed {
            cx.notify();
        }
        closed
    }

    /// Follows two fingers: their spread zooms around the point between
    /// them, and that point moving pans, so what is under the fingers stays
    /// under them. A pan thrown as they lift glides on.
    fn pinch(&mut self, event: &gpui_kit::PinchEvent, cx: &mut Context<Self>) {
        use gpui_kit::TouchPhase;
        let now = std::time::Instant::now();
        let Some((local, viewport)) = self.local_position(event.position).zip(self.viewport())
        else {
            self.pinch_center = None;
            return;
        };
        match event.phase {
            TouchPhase::Started => {
                self.hold_camera();
                self.throw.reset();
            }
            TouchPhase::Moved => {
                // On iOS a pinch and a pan of two fingers report together:
                // one may end, and throw, while the other goes on.
                self.hold_camera();
                if let Some(last) = self.pinch_center {
                    let (x, y) = (local.x - last.x, local.y - last.y);
                    self.camera.pan.x += x;
                    self.camera.pan.y += y;
                    self.throw.record(x, y, now);
                }
            }
            TouchPhase::Ended | TouchPhase::Cancelled => {
                let glide = self.throw.release(now);
                if let Some(glide) = glide.filter(|_| !cx.reduce_motion()) {
                    self.motion = Some(glide);
                    cx.notify();
                }
                self.pinch_center = None;
                return;
            }
        }
        self.pinch_center = Some(local);
        self.camera
            .zoom_at(self.camera.zoom * (1. + event.delta), local, viewport);
        cx.notify();
    }

    /// Every note of the graph, by name: a name that several notes share
    /// carries its folder.
    fn note_entries(&self) -> Vec<(String, PathBuf)> {
        let Some(snapshot) = self.snapshot.as_ref() else {
            return Vec::new();
        };
        let mut nodes: Vec<_> = snapshot.nodes.iter().collect();
        nodes.sort_by(|a, b| {
            a.label
                .cmp(&b.label)
                .then_with(|| a.relative_path.cmp(&b.relative_path))
        });
        let mut labels = std::collections::HashSet::new();
        let duplicates: std::collections::HashSet<_> = nodes
            .iter()
            .filter_map(|n| (!labels.insert(&n.label)).then_some(n.label.clone()))
            .collect();
        nodes
            .into_iter()
            .map(|node| {
                let path = node.relative_path.clone();
                let label = if duplicates.contains(&node.label) {
                    format!(
                        "{} · {}",
                        node.label,
                        path.parent()
                            .and_then(|p| p.to_str())
                            .filter(|p| !p.is_empty())
                            .unwrap_or("Vault")
                    )
                } else {
                    node.label.clone()
                };
                (label, path)
            })
            .collect()
    }

    /// The input, then the notes that match it, built only for the rows on
    /// screen: a graph of thousands of notes lists them without laying out
    /// thousands of rows.
    fn find_sheet(&self, rem: gpui_kit::Pixels, cx: &Context<Self>) -> Option<impl IntoElement> {
        let (input, _) = self.find.as_ref()?.input.as_ref()?;
        // Rows grow with the system's text size, from the 48 px minimum.
        let row = f32::from(rem).mul_add(1.75, 12.).max(48.);
        let query = input.read(cx).value().to_string();
        let count = matching(&self.note_entries(), &query).len();
        // Above the keyboard, the list takes what the input leaves, but for a
        // strip of the graph.
        let room = self
            .viewport()
            .map_or(FIND_ROWS * row, |viewport| 2.5f32.mul_add(-row, viewport.y))
            .min(FIND_ROWS * row);
        #[allow(clippy::cast_precision_loss, clippy::as_conversions)]
        let height = (count as f32 * row).min(room.max(row));
        let theme = cx.theme().clone();
        let field = Input::new(input)
            .cleanable(true)
            .bg(theme.background)
            .text_color(theme.foreground);
        #[cfg(any(target_os = "ios", target_os = "android"))]
        let field = div()
            .child(field)
            .child(crate::text_input::registration(input));
        let list = (count > 0).then(|| {
            let query = query.clone();
            gpui_kit::uniform_list(
                "graph-note-options",
                count,
                cx.processor(move |state, range: std::ops::Range<usize>, _, cx| {
                    let entries = state.note_entries();
                    matching(&entries, &query)
                        .into_iter()
                        .skip(range.start)
                        .take(range.len())
                        .map(|(label, path)| {
                            let path = path.clone();
                            h_flex()
                                .id(gpui_kit::SharedString::from(format!(
                                    "graph-note:{}",
                                    path.display()
                                )))
                                .w_full()
                                .h(px(row))
                                .px_4()
                                .gap_2()
                                .items_center()
                                .border_b_1()
                                .border_color(theme.border)
                                .active(|row| row.bg(theme.accent))
                                .child(div().flex_1().min_w_0().truncate().child(label.clone()))
                                .on_click(cx.listener(move |s, _, _, cx| s.find_note(&path, cx)))
                        })
                        .collect()
                }),
            )
            .h(px(height))
        });
        Some(
            v_flex()
                .border_t_1()
                .border_color(cx.theme().border)
                .bg(cx.theme().popover)
                .children(list)
                .when(count == 0, |sheet| {
                    sheet.child(
                        h_flex()
                            .h(px(row))
                            .px_4()
                            .gap_2()
                            .items_center()
                            .text_color(cx.theme().muted_foreground)
                            .child(Icon::new(IconName::Search))
                            .child("No note"),
                    )
                })
                .child(div().px_2().py_2().child(field)),
        )
    }
}

/// The classes' colours, in one quiet line across the top that scrolls
/// sideways when it does not fit: the graph keeps the screen, even at the
/// largest text sizes.
pub(super) fn legend(
    legend: &[super::LegendEntry],
    summaries: &[String],
    theme: &gpui_kit::component::Theme,
) -> Option<impl IntoElement + use<>> {
    if legend.is_empty() && summaries.is_empty() {
        return None;
    }
    let entries = legend.iter().map(|entry| {
        let color = entry.color.map_or(theme.info, super::paint::graph_color);
        h_flex()
            .flex_none()
            .items_center()
            .gap_1()
            .child(div().size_2().flex_none().rounded_full().bg(color))
            .child(entry.name.clone())
    });
    Some(
        h_flex()
            .id("graph-legend")
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .overflow_x_scroll()
            .whitespace_nowrap()
            .gap_x_3()
            .px_3()
            .py_1()
            .text_xs()
            .text_color(theme.muted_foreground)
            .bg(theme.background.opacity(0.85))
            .children(entries)
            .children(
                summaries
                    .iter()
                    .map(|line| div().flex_none().child(line.clone())),
            ),
    )
}

pub(super) fn selected_index(
    snapshot: &super::GraphSnapshot,
    path: Option<&std::path::Path>,
) -> Option<usize> {
    path.and_then(|path| snapshot.nodes.iter().position(|n| n.relative_path == path))
}

#[cfg(test)]
mod tests {
    use super::matching;
    use std::path::PathBuf;

    fn entries(names: &[&str]) -> Vec<(String, PathBuf)> {
        names
            .iter()
            .map(|name| ((*name).to_owned(), PathBuf::from(format!("{name}.md"))))
            .collect()
    }

    #[test]
    fn names_that_start_with_the_query_come_first() {
        let entries = entries(&["Atomic Habits", "Basics", "Deep Work", "Work log"]);
        let found: Vec<_> = matching(&entries, "work")
            .into_iter()
            .map(|(name, _)| name.as_str())
            .collect();
        assert_eq!(found, ["Work log", "Deep Work"]);
    }

    #[test]
    fn an_empty_query_lists_every_note() {
        let entries = entries(&["b", "a"]);
        assert_eq!(matching(&entries, "  ").len(), 2);
    }
}
