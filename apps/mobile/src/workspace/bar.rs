//! GPUI bars for hosts without native bars (Android). They render the same
//! `ScreenControls` that `UIKit` receives on iOS, placed the Android way.
//!
//! Android has a Back of its own, the system gesture or button: it closes
//! the sidebar, search or a sheet, leaves a form or a page, then returns
//! along the links followed, then leaves the app. A page or a form therefore
//! has no bar at all.
//!
//! - A screen that shows the vault, at every width: "←" and "→" in a small
//!   square bar floating at the bottom left, greyed while they lead nowhere,
//!   after the sidebar's toggle on a wide screen; the commands in another at
//!   the bottom right, as the iOS toolbar groups them. Both are quiet: a
//!   tinted, slightly translucent surface, a hairline edge, muted icons.
//! - A document adds a top bar with its title and its primary action (Edit
//!   or Done); a folder names itself in its own header.
use super::{Command, ScreenControls, Workspace};
use datalith_ui::icons::DatalithIcon;
use datalith_ui::touch::TouchSize as _;
use gpui_kit::component::Size;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, IconName, Sizable as _, h_flex,
};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, DefiniteLength, div, px, rems};

/// The visible height of a floating bar, in rems so it grows with the text.
/// Its buttons keep 48 dp targets, which reach past its edges.
const BAR_HEIGHT: f32 = 2.25;
/// How far a floating bar sits above the bottom of the window, itself above
/// the system's navigation bar.
const BAR_MARGIN: f32 = 0.75;

/// At the accessibility text sizes the floating bars stop growing, so the
/// arrows and three commands still fit a phone's width: 48 dp targets
/// holding 24 dp icons, larger than at the default size.
fn fixed(cx: &gpui_kit::App) -> bool {
    datalith_ui::touch::accessibility_text(cx)
}

fn bar_height(cx: &gpui_kit::App) -> DefiniteLength {
    if fixed(cx) {
        px(40.).into()
    } else {
        rems(BAR_HEIGHT).into()
    }
}

fn bar_margin(cx: &gpui_kit::App) -> DefiniteLength {
    if fixed(cx) {
        px(12.).into()
    } else {
        rems(BAR_MARGIN).into()
    }
}

/// The height the floating bars cover at the bottom of the content, so what
/// ends a document (the field that adds a task) stays clear of them.
pub(super) fn clearance(cx: &gpui_kit::App) -> DefiniteLength {
    if fixed(cx) {
        px(60.).into()
    } else {
        rems(BAR_HEIGHT + BAR_MARGIN + 0.5).into()
    }
}

/// [`clearance`] in points: where a toast floats, above the bars.
pub(super) fn clearance_points(cx: &gpui_kit::App) -> f32 {
    if fixed(cx) {
        60.
    } else {
        f32::from(cx.theme().font_size) * (BAR_HEIGHT + BAR_MARGIN + 0.5)
    }
}

/// Material's 48 dp targets, at every text size.
fn icon_button(id: &'static str, label: &str) -> Button {
    Button::new(id)
        .ghost()
        .large()
        .touch_size(48.)
        .accessibility_label(label.to_owned())
}

/// A button of a floating bar: a smaller icon, muted as the iOS toolbar's
/// are next to the content, on a 48 dp target taller than the bar.
fn bar_button(command: Command, label: &str, cx: &Context<Workspace>) -> Button {
    let color = if command.destructive() {
        cx.theme().danger
    } else {
        cx.theme().foreground.opacity(0.62)
    };
    let button = Button::new(command.id()).ghost();
    let button = if fixed(cx) {
        button.with_size(Size::Size(px(32.))).w(px(48.)).h(px(48.))
    } else {
        button.touch_size(48.)
    };
    button
        .accessibility_label(label.to_owned())
        .icon(icon(command))
        .text_color(color)
        .on_click(cx.listener(move |v, _, w, cx| v.run(command, None, w, cx)))
}

/// The pixel icon of a command.
fn icon(command: Command) -> Icon {
    match command {
        Command::NewNote => Icon::new(DatalithIcon::Note),
        Command::NewFolder => Icon::new(DatalithIcon::FolderPlus),
        // The desktop's tool icon blurs into a blot at bar size: a cog reads.
        Command::Settings => Icon::new(DatalithIcon::Cog),
        Command::EditDefinition => Icon::new(DatalithIcon::Braces),
        Command::Rename => Icon::new(DatalithIcon::Rename),
        Command::Delete => Icon::new(DatalithIcon::Trash),
        Command::ToggleSidebar => Icon::new(IconName::Menu),
        Command::ToggleMode => Icon::new(DatalithIcon::Pen),
        Command::NewCard | Command::GraphZoomIn => Icon::new(IconName::Plus),
        Command::GraphZoomOut => Icon::new(IconName::Minus),
        Command::TaskFilter => Icon::new(DatalithIcon::Funnel),
        Command::TaskSort => Icon::new(DatalithIcon::ArrowUpAz),
        Command::GraphFit => Icon::new(DatalithIcon::Fit),
        Command::GraphFind => Icon::new(IconName::Search),
        Command::Back => Icon::new(IconName::ArrowLeft),
        Command::Forward => Icon::new(IconName::ArrowRight),
        Command::NewTodo => Icon::new(DatalithIcon::Todo),
        Command::NewBase => Icon::new(DatalithIcon::Base),
        Command::CopyPath => Icon::new(DatalithIcon::Copy),
        Command::Move | Command::Duplicate | Command::RemoveRecent => Icon::new(DatalithIcon::File),
    }
}

/// The top bar of a document: its title and its primary action. A folder
/// names itself in the browser header. Settings pages use their own title.
pub(super) fn top(
    controls: &ScreenControls,
    sheet_open: bool,
    cx: &Context<Workspace>,
) -> Option<impl IntoElement> {
    if controls.title.is_none() && controls.primary.is_none() {
        return None;
    }
    let title = controls.title.clone().unwrap_or_default();
    let mut bar = h_flex().gap_1().pl_3().pr_1().touch_h(48.);
    if controls.regular {
        bar = bar.border_b_1().border_color(cx.theme().border);
    }
    // Every title is set in the headings font, as a folder's is.
    bar = bar.child(
        div()
            .flex_1()
            .min_w_0()
            .truncate()
            .text_xl()
            .font_family(controls.title_font.clone())
            .child(title),
    );
    if let Some(primary) = &controls.primary {
        let editing = controls.editing;
        bar = bar.child(
            icon_button("primary", primary.label)
                .icon(if editing {
                    Icon::new(IconName::Check)
                } else {
                    icon(Command::ToggleMode)
                })
                .on_click(cx.listener(|v, _, w, cx| v.run(Command::ToggleMode, None, w, cx))),
        );
    }
    if sheet_open {
        bar = bar.relative().child(
            div()
                .id("document-sheet-header")
                .absolute()
                .inset_0()
                .occlude()
                .bg(gpui_kit::black().opacity(datalith_ui::touch::SCRIM))
                .on_click(cx.listener(|s, _, w, cx| {
                    s.back(w, cx);
                })),
        );
    }
    Some(bar)
}

/// One quiet square group of buttons. Occluding: a touch on it never
/// reaches the row under it.
fn group(buttons: Vec<AnyElement>, cx: &Context<Workspace>) -> impl IntoElement {
    let theme = cx.theme();
    // A tint of the content's own colour, a little translucent, as the iOS
    // toolbar's glass is, with a hairline edge instead of an outline.
    let surface = theme.background.blend(theme.foreground.opacity(0.05));
    h_flex()
        .occlude()
        .h(bar_height(cx))
        .items_center()
        .border_1()
        .border_color(theme.border)
        .bg(surface.opacity(0.92))
        .children(buttons)
}

/// The floating bars of a screen that shows the vault. The keyboard would
/// cover them, so they step aside while the keyboard is up.
pub(super) fn floating(
    controls: &ScreenControls,
    cx: &Context<Workspace>,
) -> Option<impl IntoElement> {
    if controls.keyboard || !controls.browsing {
        return None;
    }
    let mut leading: Vec<AnyElement> = Vec::new();
    // Wide, the sidebar's toggle leads, as on iOS, and ← → follow it.
    if let Some(sidebar) = &controls.sidebar {
        leading.push(bar_button(Command::ToggleSidebar, sidebar.label, cx).into_any_element());
    }
    if controls.arrows {
        for (enabled, command) in [
            (controls.back, Command::Back),
            (controls.forward, Command::Forward),
        ] {
            let button = bar_button(command, command.label(), cx);
            // Greyed and inert while it leads nowhere, never hidden: the bar
            // keeps its shape.
            let button = if enabled {
                button
            } else {
                button
                    .disabled(true)
                    .text_color(cx.theme().muted_foreground.opacity(0.4))
            };
            leading.push(button.into_any_element());
        }
    }
    let trailing: Vec<AnyElement> = controls
        .commands()
        .into_iter()
        .map(|command| bar_button(command, command.label(), cx).into_any_element())
        .collect();
    if leading.is_empty() && trailing.is_empty() {
        return None;
    }
    let arrows = !leading.is_empty();
    Some(
        h_flex()
            .absolute()
            .bottom(bar_margin(cx))
            .left_3()
            .right_3()
            .justify_between()
            .when(arrows, |el| el.child(group(leading, cx)))
            // Without arrows (over the open sidebar) the commands still keep
            // the trailing corner.
            .when(!arrows, |el| el.child(div()))
            .when(!trailing.is_empty(), |el| el.child(group(trailing, cx))),
    )
}
