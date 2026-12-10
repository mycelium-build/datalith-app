//! Shortcut reference and remapping controls in a dedicated workspace tab.

use std::cell::OnceCell;

use gpui_kit::component::{
    ActiveTheme, ChildElement, Disableable, Icon, IconName, Sizable,
    button::{Button, ButtonVariants as _},
    h_flex,
    menu::{DropdownMenu as _, PopupMenuItem},
    scroll::Scrollbar,
    table::{TableCell, TableHead, TableRow},
    tooltip::Tooltip,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, Context, FocusHandle, Focusable, FontWeight, InteractiveElement as _, IntoElement,
    Keystroke, KeystrokeEvent, ListAlignment, ListState, ParentElement, Render, SharedString,
    StatefulInteractiveElement as _, Styled, Subscription, Window, canvas, div, list, px, rems,
};

use crate::app::keymap::{self, Shortcut, ShortcutRegistry, ShortcutZone};

enum ShortcutListRow {
    Category(&'static str),
    ColumnHeaders,
    Shortcut {
        shortcut: Shortcut,
        shadowed: OnceCell<Vec<&'static str>>,
    },
}

fn shortcut_rows(shortcuts: Vec<Shortcut>) -> Vec<ShortcutListRow> {
    let mut rows = Vec::new();
    let mut category = None;
    for shortcut in shortcuts {
        if category != Some(shortcut.category()) {
            category = Some(shortcut.category());
            rows.push(ShortcutListRow::Category(shortcut.category()));
            rows.push(ShortcutListRow::ColumnHeaders);
        }
        rows.push(ShortcutListRow::Shortcut {
            shortcut,
            shadowed: OnceCell::new(),
        });
    }
    rows
}

struct ShortcutCapture {
    id: &'static str,
    zone: ShortcutZone,
    phase: CapturePhase,
}

enum CapturePhase {
    Listening,
    Proposed(String),
    Invalid(String),
}

pub struct ShortcutsView {
    focus: FocusHandle,
    scroll: ListState,
    registry: ShortcutRegistry,
    rows: Vec<ShortcutListRow>,
    capture: Option<ShortcutCapture>,
    settings_error: Option<String>,
    _capture_subscription: Subscription,
}

impl ShortcutsView {
    pub(crate) fn new(cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        let registry = ShortcutRegistry::new();
        let rows = shortcut_rows(registry.shortcuts());
        let weak_view = cx.weak_entity();
        let capture_subscription = cx.intercept_keystrokes(move |event, window, cx| {
            if let Some(view) = weak_view.upgrade() {
                view.update(cx, |view, cx| view.intercept_keystroke(event, window, cx));
            }
        });

        Self {
            focus,
            scroll: ListState::new(rows.len(), ListAlignment::Top, px(0.)),
            registry,
            rows,
            capture: None,
            settings_error: None,
            _capture_subscription: capture_subscription,
        }
    }

    #[allow(
        clippy::arithmetic_side_effects,
        reason = "floating-point pixel arithmetic; scroll offsets are clamped to bounds"
    )]
    fn intercept_keystroke(
        &mut self,
        event: &KeystrokeEvent,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if self.capture.is_none() || !self.focus.contains_focused(window, cx) {
            return;
        }

        let key = event.keystroke.key.as_str();
        if is_modifier_key(key) {
            return;
        }
        if key == "tab" {
            if self
                .capture
                .as_ref()
                .is_some_and(|capture| !matches!(capture.phase, CapturePhase::Proposed(_)))
            {
                self.capture = None;
                cx.notify();
            }
            return;
        }
        if key == "escape" {
            self.capture = None;
            cx.stop_propagation();
            cx.notify();
            return;
        }

        let Some(capture) = self.capture.as_mut() else {
            return;
        };
        match capture.phase {
            CapturePhase::Listening | CapturePhase::Invalid(_) => {
                capture.phase = match capture_binding(&event.keystroke) {
                    Some(binding) if capture.zone.accepts(&binding) => {
                        CapturePhase::Proposed(binding)
                    }
                    Some(_) => CapturePhase::Invalid(MODIFIER_NEEDED_IN_NOTES.into()),
                    None => CapturePhase::Invalid("That key cannot be used. Try another.".into()),
                };
            }
            CapturePhase::Proposed(_)
                if key == "enter" && event.keystroke.modifiers == gpui_kit::Modifiers::none() =>
            {
                return;
            }
            CapturePhase::Proposed(_) => {}
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn start_capture(
        &mut self,
        id: &'static str,
        zone: ShortcutZone,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.capture = Some(ShortcutCapture {
            id,
            zone,
            phase: CapturePhase::Listening,
        });
        self.focus.focus(window, cx);
        cx.notify();
    }

    fn cancel_capture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.capture = None;
        self.focus.focus(window, cx);
        cx.notify();
    }

    fn save_capture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ShortcutCapture {
            id,
            phase: CapturePhase::Proposed(binding),
            ..
        }) = self.capture.take()
        else {
            return;
        };
        self.apply_change(|registry, cx| registry.set(id, &binding, cx), window, cx);
    }

    fn remove_binding(&mut self, id: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        self.apply_change(|registry, cx| registry.remove(id, cx), window, cx);
    }

    fn reset_binding(&mut self, id: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        self.apply_change(|registry, cx| registry.reset(id, cx), window, cx);
    }

    fn set_zone(
        &mut self,
        id: &'static str,
        zone: ShortcutZone,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.apply_change(|registry, cx| registry.set_zone(id, zone, cx), window, cx);
    }

    fn reset_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.apply_change(ShortcutRegistry::reset_all, window, cx);
    }

    fn apply_change(
        &mut self,
        change: impl FnOnce(&mut ShortcutRegistry, &mut App) -> anyhow::Result<()>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.settings_error = change(&mut self.registry, cx).err().map(|error| {
            format!("Couldn’t save shortcuts. Changes apply for this session. {error}")
        });
        self.rows = shortcut_rows(self.registry.shortcuts());
        self.capture = None;
        self.focus.focus(window, cx);
        cx.notify();
    }

    fn render_list(&self, cx: &Context<Self>) -> impl IntoElement {
        let list_state = self.scroll.clone();
        let width = list_state.viewport_bounds().size.width;
        div()
            .size_full()
            .relative()
            .child(
                list(
                    self.scroll.clone(),
                    cx.processor(|view, ix, _, cx| {
                        view.rows.get(ix).map_or_else(
                            || div().into_any_element(),
                            |row| view.render_list_row(ix, row, cx).into_any_element(),
                        )
                    }),
                )
                .size_full(),
            )
            .child(
                canvas(
                    move |_, window, _| {
                        // GPUI clears offscreen height estimates when the viewport width changes.
                        if list_state.viewport_bounds().size.width != width {
                            list_state
                                .with_uniform_item_height(rems(2.).to_pixels(window.rem_size()));
                        }
                    },
                    |_, (), _, _| {},
                )
                .absolute()
                .size_full(),
            )
    }

    fn render_list_row(
        &self,
        ix: usize,
        row: &ShortcutListRow,
        cx: &Context<Self>,
    ) -> gpui_kit::Div {
        let outer = div().w_full().max_w(rems(80.)).mx_auto().px_6();
        let content = match row {
            ShortcutListRow::Category(category) => outer
                .when(ix == 0, Styled::pt_6)
                .when(ix > 0, Styled::pt_5)
                .pb_2()
                .child(
                    gpui_kit::base::TableRow::new(("shortcuts-category", ix), ix.saturating_add(1))
                        .child(
                            gpui_kit::base::TableHead::new(
                                format!("shortcuts-category-{category}"),
                                1,
                            )
                            .aria_label(*category)
                            .text_base()
                            .font_weight(FontWeight::BOLD)
                            .text_color(cx.theme().foreground)
                            .child(*category),
                        ),
                ),
            ShortcutListRow::ColumnHeaders => outer.child(
                div()
                    .rounded_t_lg()
                    .overflow_hidden()
                    .border_x_1()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .bg(cx.theme().background)
                    .text_color(cx.theme().muted_foreground)
                    .font_weight(FontWeight::MEDIUM)
                    .child(
                        gpui_kit::base::TableRow::new(
                            ("shortcut-column-headers", ix),
                            ix.saturating_add(1),
                        )
                        .w_full()
                        .flex()
                        .bg(cx.theme().muted)
                        .children(
                            ["Action", "Shortcut", "Active in"]
                                .into_iter()
                                .enumerate()
                                .map(|(col, label)| TableHead::new().with_ix(col).child(label)),
                        ),
                    ),
            ),
            ShortcutListRow::Shortcut { shortcut, shadowed } => {
                let next = self.rows.get(ix.saturating_add(1));
                let last_in_group = !matches!(next, Some(ShortcutListRow::Shortcut { .. }));
                let places =
                    shadowed.get_or_init(|| self.registry.shadowed_places(shortcut.id(), cx));
                outer.when(next.is_none(), Styled::pb_6).child(
                    div()
                        .border_x_1()
                        .border_color(cx.theme().border)
                        .bg(cx.theme().background)
                        .when(last_in_group, |el| {
                            el.border_b_1().rounded_b_lg().overflow_hidden()
                        })
                        .child(self.render_shortcut_row(ix, shortcut, places, cx)),
                )
            }
        };
        // A virtual row is laid out as a root. Give its auto margins the full viewport width.
        div().w_full().child(content)
    }

    fn render_shortcut_row(
        &self,
        ix: usize,
        shortcut: &Shortcut,
        places: &[&str],
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let id = shortcut.id();
        let row_id: SharedString = format!("shortcut-row-{id}").into();
        let row = TableRow::new().with_ix(ix).child(
            TableCell::new().child(
                div()
                    .id(format!("shortcut-action-{id}"))
                    .aria_label(shortcut.description())
                    .text_color(cx.theme().foreground)
                    .child(shortcut.description()),
            ),
        );
        let controls = self
            .capture
            .as_ref()
            .filter(|capture| capture.id == id)
            .map_or_else(
                || Self::render_shortcut_controls(shortcut, &row_id, cx),
                |capture| Self::render_capture_controls(capture, cx),
            );
        let binding_cell = h_flex()
            .items_center()
            .justify_between()
            .gap_3()
            .child(
                h_flex()
                    .items_center()
                    .gap_2()
                    .child(Self::render_binding_button(shortcut, cx))
                    .children(Self::render_shadowed(shortcut, places, cx)),
            )
            .child(controls);
        let row = row
            .child(TableCell::new().child(binding_cell))
            .child(TableCell::new().child(Self::render_zone(shortcut, cx)));
        div().id(row_id.clone()).group(row_id).w_full().child(row)
    }

    /// An icon whose tooltip lists where another binding wins the keys.
    fn render_shadowed(
        shortcut: &Shortcut,
        places: &[&str],
        cx: &Context<Self>,
    ) -> Option<impl IntoElement> {
        if places.is_empty() {
            return None;
        }
        let description = format!("Inactive {}", places.join(", "));
        Some(
            div()
                .id(format!("shortcut-shadowed-{}", shortcut.id()))
                .aria_label(description.clone())
                .tooltip(move |window, cx| Tooltip::new(description.clone()).build(window, cx))
                .child(
                    Icon::new(IconName::Info)
                        .size_4()
                        .text_color(cx.theme().muted_foreground),
                ),
        )
    }

    /// The zone, as plain text when the action can act in only one.
    fn render_zone(shortcut: &Shortcut, cx: &Context<Self>) -> gpui_kit::AnyElement {
        let id = shortcut.id();
        let current = shortcut.zone();
        if let [only] = shortcut.zones() {
            return div()
                .id(format!("shortcut-zone-{id}"))
                .aria_label(only.label())
                .text_color(cx.theme().muted_foreground)
                .child(only.label())
                .into_any_element();
        }
        let zones = shortcut.zones();
        let keys = shortcut.binding().map(str::to_owned);
        let view = cx.weak_entity();
        // Pull the ghost button back by its padding so its label lines up
        // with the header and the plain-text zones.
        Button::new(format!("shortcut-zone-{id}"))
            .ghost()
            .small()
            .ml_neg_2()
            .label(current.label())
            .dropdown_caret(true)
            .accessibility_label(format!(
                "{} is active in {}",
                shortcut.description(),
                current.label()
            ))
            .dropdown_menu(move |mut menu, _, _| {
                for &zone in zones {
                    let view = view.clone();
                    let accepted = keys.as_deref().is_none_or(|keys| zone.accepts(keys));
                    menu = menu.item(
                        PopupMenuItem::new(zone.label())
                            .checked(zone == current)
                            .disabled(!accepted)
                            .on_click(move |_, window, cx| {
                                let _ = view.update(cx, |this, cx| {
                                    this.set_zone(id, zone, window, cx);
                                });
                            }),
                    );
                }
                menu
            })
            .into_any_element()
    }

    fn render_binding_button(shortcut: &Shortcut, cx: &Context<Self>) -> Button {
        let id = shortcut.id();
        let zone = shortcut.zone();
        let current_binding = keymap::display_binding_or_unbound(shortcut.binding());
        let mut binding_label = Button::new(format!("shortcut-binding-{id}"))
            .small()
            .rounded_sm()
            .bg(cx.theme().muted)
            .font_family(cx.theme().mono_font_family.clone())
            .font_features(datalith_ui::fonts::code_font_features())
            .accessibility_label(current_binding)
            .tooltip(format!("Change shortcut for {}", shortcut.description()))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.start_capture(id, zone, window, cx);
            }));
        if let Some(binding) = shortcut.binding() {
            binding_label = binding_label
                .text_color(cx.theme().foreground)
                .label(keymap::display_binding(binding));
        } else {
            binding_label = binding_label.child(
                h_flex()
                    .items_center()
                    .gap_2()
                    .child(
                        Icon::new(IconName::TriangleAlert)
                            .size_4()
                            .text_color(cx.theme().warning),
                    )
                    .child(
                        div()
                            .id(format!("shortcut-unbound-warning-{}", shortcut.id()))
                            .aria_label("No shortcut")
                            .text_color(cx.theme().warning)
                            .child("No shortcut"),
                    ),
            );
        }
        binding_label
    }

    fn render_shortcut_controls(
        shortcut: &Shortcut,
        row_id: &SharedString,
        cx: &Context<Self>,
    ) -> gpui_kit::Div {
        let id = shortcut.id();
        h_flex()
            .items_center()
            .gap_2()
            .invisible()
            .group_hover(row_id.clone(), Styled::visible)
            .child(
                Button::new(format!("reset-shortcut-{id}"))
                    .ghost()
                    .small()
                    .icon(IconName::Undo)
                    .tooltip("Reset shortcut")
                    .accessibility_label(format!("Reset shortcut for {}", shortcut.description()))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.reset_binding(id, window, cx);
                    })),
            )
            .child(
                Button::new(format!("remove-shortcut-{id}"))
                    .ghost()
                    .small()
                    .icon(IconName::Close)
                    .tooltip("Remove shortcut")
                    .accessibility_label(format!("Remove shortcut for {}", shortcut.description()))
                    .disabled(shortcut.binding().is_none())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.remove_binding(id, window, cx);
                    })),
            )
    }

    fn render_capture_controls(capture: &ShortcutCapture, cx: &Context<Self>) -> gpui_kit::Div {
        let id = capture.id;
        let zone = capture.zone;
        let mut controls = h_flex().items_center().gap_2();
        match &capture.phase {
            CapturePhase::Listening => {
                controls = controls.child(
                    div()
                        .id(format!("shortcut-capture-status-{id}"))
                        .aria_label("Press a shortcut")
                        .text_color(cx.theme().muted_foreground)
                        .child("Press a shortcut"),
                );
            }
            CapturePhase::Proposed(binding) => {
                controls = controls
                    .child(
                        div()
                            .id(format!("shortcut-proposed-{id}"))
                            .aria_label(keymap::display_binding(binding))
                            .font_family(cx.theme().mono_font_family.clone())
                            .font_features(datalith_ui::fonts::code_font_features())
                            .child(keymap::display_binding(binding)),
                    )
                    .child(
                        Button::new(format!("save-shortcut-{id}"))
                            .small()
                            .label("Save")
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.save_capture(window, cx);
                            })),
                    )
                    .child(
                        Button::new(format!("cancel-shortcut-{id}"))
                            .ghost()
                            .small()
                            .label("Cancel")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.cancel_capture(window, cx);
                            })),
                    );
            }
            CapturePhase::Invalid(message) => {
                controls = controls
                    .child(
                        div()
                            .id(format!("shortcut-capture-error-{id}"))
                            .aria_label(message.clone())
                            .text_color(cx.theme().danger)
                            .child(message.clone()),
                    )
                    .child(
                        Button::new(format!("capture-again-{id}"))
                            .ghost()
                            .small()
                            .label("Try again")
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.start_capture(id, zone, window, cx);
                            })),
                    )
                    .child(
                        Button::new(format!("cancel-shortcut-{id}"))
                            .ghost()
                            .small()
                            .label("Cancel")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.cancel_capture(window, cx);
                            })),
                    );
            }
        }
        controls
    }
}

impl Focusable for ShortcutsView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for ShortcutsView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let root = v_flex().id("shortcuts-editor").track_focus(&self.focus);
        datalith_ui::scroll::scroll_with_keys(root, &self.scroll)
            .size_full()
            .min_h_0()
            .bg(cx.theme().background)
            .child(
                h_flex()
                    .justify_between()
                    .px_6()
                    .py_4()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child(
                        div()
                            .text_lg()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(cx.theme().foreground)
                            .child("Keyboard shortcuts"),
                    )
                    .child(
                        Button::new("reset-all-shortcuts")
                            .ghost()
                            .small()
                            .label("Reset all")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.reset_all(window, cx);
                            })),
                    ),
            )
            .when_some(self.settings_error.clone(), |this, error| {
                this.child(
                    div()
                        .px_6()
                        .py_2()
                        .text_sm()
                        .text_color(cx.theme().danger)
                        .child(error),
                )
            })
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(
                        gpui_kit::base::Table::new("shortcut-table")
                            .accessibility_label("Keyboard shortcuts")
                            .row_count(self.rows.len())
                            .column_count(3)
                            .text_sm()
                            .size_full()
                            .child(self.render_list(cx)),
                    )
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .child(Scrollbar::vertical(&self.scroll)),
                    ),
            )
    }
}

#[cfg(target_os = "macos")]
const MODIFIER_NEEDED_IN_NOTES: &str = "In notes, add Cmd or Ctrl.";
#[cfg(not(target_os = "macos"))]
const MODIFIER_NEEDED_IN_NOTES: &str = "In notes, add Ctrl or Alt.";

fn capture_binding(keystroke: &Keystroke) -> Option<String> {
    let key = keystroke.key.as_str();
    if key.is_empty() || is_modifier_key(key) {
        return None;
    }
    keymap::captured_binding(keystroke)
}

fn is_modifier_key(key: &str) -> bool {
    matches!(
        key,
        "shift" | "ctrl" | "control" | "cmd" | "super" | "alt" | "fn" | "win"
    )
}
