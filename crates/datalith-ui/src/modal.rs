use std::rc::Rc;

use gpui_kit::base::FocusTrapElement as _;
use gpui_kit::base::actions::Cancel;
use gpui_kit::component::{
    ActiveTheme as _, IconName, Sizable,
    button::{Button, ButtonVariants as _},
    h_flex, v_flex,
};
use gpui_kit::{
    AnyElement, App, Context, DefiniteLength, FocusHandle, InteractiveElement, IntoElement,
    KeyBinding, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window, div, px,
};

/// The key context of a modal panel.
pub const MODAL_CONTEXT: &str = "Modal";

/// Binds Escape to `Cancel` in [`MODAL_CONTEXT`].
pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("escape", Cancel, Some(MODAL_CONTEXT))]);
}

/// What the dialog calls on the view that opened it.
type Handler<V> = Rc<dyn Fn(&mut V, &mut Window, &mut Context<V>)>;

/// How the dialog's header is styled.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TitleMode {
    /// A title row inside the dialog's padding.
    #[default]
    Normal,
    /// A window-style header: tight padding, a bottom border, and an edge-to-edge body.
    Window,
}

/// A modal dialog above the whole window.
///
/// Clicking the backdrop, pressing Escape or the header's close button calls `close`.
/// Optional footer adds Cancel, which calls `close` too, and Save, which calls `save`.
///
/// The view keeps the dialog's state and inputs, the dialog only renders.
/// Build one during render and call [`Dialog::render`] with the view's context.
pub struct Dialog<V: 'static> {
    /// The dialog's name; the backdrop, panel and buttons derive their ids.
    id: SharedString,
    /// Focus scope of the panel, also the focus trap's handle.
    focus_handle: FocusHandle,
    close: Handler<V>,
    title: Option<SharedString>,
    title_mode: TitleMode,
    subtitle: Option<SharedString>,
    save: Option<Handler<V>>,
    padded: bool,
    width: Option<DefiniteLength>,
    height: Option<DefiniteLength>,
    children: Vec<AnyElement>,
}

impl<V: 'static> Dialog<V> {
    /// The dialog `id` names, `close` runs on backdrop click, Escape, the header's close button and the footer's Cancel.
    #[must_use]
    pub fn new(
        id: impl Into<SharedString>,
        focus_handle: &FocusHandle,
        close: impl Fn(&mut V, &mut Window, &mut Context<V>) + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            focus_handle: focus_handle.clone(),
            close: Rc::new(close),
            title: None,
            title_mode: TitleMode::default(),
            subtitle: None,
            save: None,
            padded: true,
            width: None,
            height: None,
            children: Vec::new(),
        }
    }

    /// The header's title.
    #[must_use]
    pub fn title(mut self, title: impl Into<SharedString>) -> Self {
        self.title = Some(title.into());
        self
    }

    /// The header's style: [`TitleMode::Window`] fits panels that mimic windows, like a settings surface.
    #[must_use]
    pub const fn title_mode(mut self, mode: TitleMode) -> Self {
        self.title_mode = mode;
        self
    }

    /// The muted line under the header.
    #[must_use]
    pub fn subtitle(mut self, subtitle: impl Into<SharedString>) -> Self {
        self.subtitle = Some(subtitle.into());
        self
    }

    /// Whether the body is padded.
    #[must_use]
    pub const fn padded(mut self, padded: bool) -> Self {
        self.padded = padded;
        self
    }

    /// Adds the footer and its Save button, which runs `save`.
    #[must_use]
    pub fn save(mut self, save: impl Fn(&mut V, &mut Window, &mut Context<V>) + 'static) -> Self {
        self.save = Some(Rc::new(save));
        self
    }

    /// The panel's width.
    #[must_use]
    pub fn w(mut self, width: impl Into<DefiniteLength>) -> Self {
        self.width = Some(width.into());
        self
    }

    /// The panel's height, with one the body can flex to fill the panel.
    #[must_use]
    pub fn h(mut self, height: impl Into<DefiniteLength>) -> Self {
        self.height = Some(height.into());
        self
    }

    /// A body element between the header and the footer.
    #[must_use]
    pub fn child(mut self, child: impl IntoElement) -> Self {
        self.children.push(child.into_any_element());
        self
    }

    /// The dialog overlay, ready to add to the window's layout.
    #[must_use]
    pub fn render(self, cx: &Context<V>) -> AnyElement {
        let close = self.close.clone();
        let backdrop = div()
            .absolute()
            .inset_0()
            .bg(cx.theme().overlay)
            .flex()
            .items_center()
            .justify_center()
            .id(SharedString::from(format!("{}-backdrop", self.id)))
            // Keep wheel and pointer events on the dialog, including at its scroll boundaries.
            .occlude()
            .p(px(32.))
            .on_click(cx.listener(move |view: &mut V, _, window, cx| {
                (close)(view, window, cx);
                cx.notify();
            }));

        let close = self.close.clone();
        let mut panel = div()
            .key_context(MODAL_CONTEXT)
            .bg(cx.theme().background)
            .border(px(1.))
            .border_color(cx.theme().border)
            .rounded_md()
            .shadow_lg()
            .id(SharedString::from(format!("{}-panel", self.id)))
            // Clicks inside the panel do not reach the backdrop.
            .on_click(|_, _, cx| cx.stop_propagation())
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(move |view: &mut V, _: &Cancel, window, cx| {
                (close)(view, window, cx);
                cx.notify();
            }));
        if let Some(width) = self.width {
            panel = panel.w(width).max_w_full();
        }
        if let Some(height) = self.height {
            panel = panel.h(height).max_h_full();
        }

        let mut column = v_flex().w_full();
        if self.padded {
            column = column.p_4().gap_3();
        }
        if self.height.is_some() {
            // A fixed-height panel fills its body, which then flexes inside.
            column = column.size_full().overflow_hidden();
        }
        if self.title.is_some() {
            column = column.child(self.header(cx));
        }
        if let Some(subtitle) = &self.subtitle {
            column = column.child(
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(subtitle.clone()),
            );
        }
        // The footer is built before the children move out of the dialog.
        let footer = self.save.is_some().then(|| self.footer(cx));
        for child in self.children {
            column = column.child(child);
        }
        if let Some(footer) = footer {
            column = column.child(footer);
        }

        let panel = panel.child(column).focus_trap(
            SharedString::from(format!("{}-focus", self.id)),
            &self.focus_handle,
        );
        backdrop.child(panel).into_any_element()
    }

    /// The header: the title and its close button.
    fn header(&self, cx: &Context<V>) -> AnyElement {
        let close = self.close.clone();
        let mut row = h_flex()
            .w_full()
            .justify_between()
            .items_center()
            .child(
                div()
                    .text_sm()
                    .child(self.title.clone().unwrap_or_default()),
            )
            .child(
                Button::new(SharedString::from(format!("{}-close", self.id)))
                    .ghost()
                    .small()
                    .icon(IconName::Close)
                    .accessibility_label("Close")
                    .on_click(cx.listener(move |view: &mut V, _, window, cx| {
                        (close)(view, window, cx);
                        cx.notify();
                    })),
            );
        if self.title_mode == TitleMode::Window {
            row = row
                .px_2()
                .py_1()
                .border_b(px(1.))
                .border_color(cx.theme().border);
        }
        row.into_any_element()
    }

    /// The footer: Cancel, which closes, and Save.
    fn footer(&self, cx: &Context<V>) -> AnyElement {
        let close = self.close.clone();
        let save = self.save.clone().unwrap_or_else(|| Rc::new(|_, _, _| {}));
        h_flex()
            .w_full()
            .justify_end()
            .gap_2()
            .child(
                Button::new(SharedString::from(format!("{}-cancel", self.id)))
                    .ghost()
                    .small()
                    .label("Cancel")
                    .on_click(cx.listener(move |view: &mut V, _, window, cx| {
                        (close)(view, window, cx);
                        cx.notify();
                    })),
            )
            .child(
                Button::new(SharedString::from(format!("{}-save", self.id)))
                    .primary()
                    .small()
                    .label("Save")
                    .on_click(cx.listener(move |view: &mut V, _, window, cx| {
                        (save)(view, window, cx);
                        cx.notify();
                    })),
            )
            .into_any_element()
    }
}
