use std::sync::LazyLock;

use gpui_kit::component::{
    ActiveTheme,
    scroll::{Scrollbar, ScrollbarMode},
};
use gpui_kit::{
    App, Context, FocusHandle, IntoElement, ParentElement, Styled, UniformListScrollHandle, Window,
    div, px, uniform_list,
};

use datalith_ui::modal::{Dialog, TitleMode};

use super::DatalithView;

const MIT_LICENSE: &str = include_str!("../../../../LICENSE");
const LICENSING: &str = include_str!("../../../../LICENSING.md");
const THIRD_PARTY_NOTICES: &str = include_str!("../../../../THIRD-PARTY-NOTICES.md");

const RELEASE_REPO: &str = "https://github.com/mycelium-build/datalith-app";

const ROW_HEIGHT: f32 = 20.0;

/// Approximate character width the licenses panel's content area can fit on one monospace line,
/// used to pre-wrap paragraphs once
/// instead of relying on GPUI to reflow the entire multi-megabyte notices text on every frame.
const WRAP_WIDTH: usize = 100; // chars

enum Row {
    Header(String),
    Line(String),
}

static ROWS: LazyLock<Vec<Row>> = LazyLock::new(|| {
    let sections = [
        ("MIT License (original Datalith source)", MIT_LICENSE),
        ("Licensing overview", LICENSING),
        ("Third-party notices", THIRD_PARTY_NOTICES),
    ];

    let mut rows = Vec::new();
    for (title, content) in sections {
        if !rows.is_empty() {
            rows.push(Row::Line(String::new()));
        }
        rows.push(Row::Header(title.to_string()));
        for line in content.lines() {
            rows.extend(wrap_line(line, WRAP_WIDTH).into_iter().map(Row::Line));
        }
    }
    rows
});

fn wrap_line(line: &str, width: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut current = String::new();
    for word in line.split_whitespace() {
        let fits_current = current.len().saturating_add(1).saturating_add(word.len()) <= width;
        if !current.is_empty() {
            if fits_current {
                current.push(' ');
            } else {
                lines.push(std::mem::take(&mut current));
            }
        }
        current.push_str(word);
    }
    if !current.is_empty() {
        lines.push(current);
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

#[must_use]
pub fn corresponding_source_url() -> String {
    let tag = crate::app::version::release_tag();
    format!("{RELEASE_REPO}/releases/tag/{tag}")
}

pub struct LicensesView {
    open: bool,
    focus_handle: FocusHandle,
    return_focus: Option<FocusHandle>,
    scroll_handle: UniformListScrollHandle,
}

impl LicensesView {
    pub fn new(cx: &App) -> Self {
        Self {
            open: false,
            return_focus: None,
            focus_handle: cx.focus_handle(),
            scroll_handle: UniformListScrollHandle::new(),
        }
    }

    pub fn open(&mut self, window: &mut Window, cx: &mut App) {
        if !self.open {
            self.return_focus = window.focused(cx);
        }
        self.focus_handle.focus(window, cx);
        self.open = true;
    }

    fn close(&mut self, window: &mut Window, cx: &mut App) {
        self.open = false;
        if let Some(focus) = self.return_focus.take() {
            focus.focus(window, cx);
        }
    }

    pub(crate) const fn is_open(&self) -> bool {
        self.open
    }

    pub fn render_overlay(&self, cx: &Context<DatalithView>) -> impl IntoElement {
        Dialog::new(
            "licenses",
            &self.focus_handle,
            |view: &mut DatalithView, window, cx| view.licenses.close(window, cx),
        )
        .title("Licenses")
        .title_mode(TitleMode::Window)
        .padded(false)
        .w(px(760.))
        .h(px(620.))
        .child(
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .child(
                    uniform_list("licenses-scroll", ROWS.len(), |range, _, cx| {
                        range
                            .filter_map(|ix| ROWS.get(ix).map(|row| render_row(row, cx)))
                            .collect()
                    })
                    .track_scroll(&self.scroll_handle)
                    .size_full()
                    .px_4()
                    .py_2(),
                )
                .child(
                    div().absolute().inset_0().child(
                        Scrollbar::vertical(&self.scroll_handle).mode(ScrollbarMode::Always),
                    ),
                ),
        )
        .render(cx)
    }
}

fn render_row(row: &Row, cx: &gpui_kit::App) -> gpui_kit::Div {
    let (text, is_header) = match row {
        Row::Header(title) => (title.as_str(), true),
        Row::Line(line) => (line.as_str(), false),
    };

    let row = div()
        .h(px(ROW_HEIGHT))
        .flex()
        .items_center()
        .font_family(cx.theme().mono_font_family.clone())
        .font_features(datalith_ui::fonts::code_font_features())
        .text_xs()
        .child(text.to_string());

    if is_header {
        row.font_weight(gpui_kit::FontWeight::BOLD).text_sm()
    } else {
        row
    }
}
