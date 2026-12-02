mod blocks;

use blocks::{adjacent_image_run_end, inline_highlight};
mod constants;
mod frontmatter;
mod selection;
mod tap;

use tap::{TapRun, Tapper, Target};

use std::ops::Range;
use std::path::PathBuf;

use gpui_kit::component::input::EditorState;
use gpui_kit::component::scroll::{ScrollableElement, Scrollbar};
use gpui_kit::component::{ActiveTheme, Theme};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ElementId, Entity, FocusHandle, Focusable, FontWeight, HighlightStyle,
    InteractiveElement, InteractiveText, IntoElement, MouseButton, ParentElement, ScrollHandle,
    SharedString, SharedUri, StatefulInteractiveElement, Styled, StyledText, UnderlineStyle,
    Window, div, img, px, relative,
};
use percent_encoding::percent_decode_str;

use crate::BASE_FONT_SIZE;
use crate::fonts::ResolvedFonts;
use crate::handler::{FileHandler, FileHandlerEvent};
use crate::scroll::scroll_with_keys;
use datalith_core::markdown::{MarkdownInline, parse_markdown, source};
use datalith_vault::path::display_name;

use constants::{
    MD_HEADING_SIZES, MD_LINE_HEIGHT, MD_TITLE_MARGIN, MD_TITLE_SIZE, MD_TOUCH_LINE_HEIGHT,
};
use frontmatter::render_frontmatter;

/// Whether the note is read on a touch screen.
const TOUCH: bool = cfg!(any(target_os = "ios", target_os = "android"));

pub struct MarkdownViewer {
    input: Entity<EditorState>,
    file_path: PathBuf,
    /// Focus and scroll position for reading with the keyboard; theme
    /// previews, rebuilt on every render, go without.
    keyboard: Option<(FocusHandle, ScrollHandle)>,
    /// Whether a tap on a task or a boolean property writes to the note.
    writable: bool,
}

#[derive(Clone, Copy, Default)]
struct InlineStyle {
    bold: bool,
    italic: bool,
    code: bool,
}

struct BlockContext<'a> {
    element_id: &'a mut usize,
    handler: Option<Entity<FileHandler>>,
    appearance: &'a Theme,
    code_font: &'a SharedString,
    headings_font: &'a SharedString,
    /// The body text size.
    font_size: f32,
    /// The body line height, as a multiple of the text size.
    line_height: f32,
    /// The note's text, when a tap may change it.
    input: Option<Entity<EditorState>>,
    /// The tasks rendered so far: the next one's index in the source.
    tasks: usize,
    /// The top-level block being rendered.
    block: usize,
    /// The runs of text laid out, when a tap edits where it lands.
    taps: Option<std::rc::Rc<std::cell::RefCell<Vec<TapRun>>>>,
}

/// Text that flows on, with its styles, code spans and links, until an
/// image or a block ends it.
#[derive(Default)]
struct InlineRun {
    text: String,
    highlights: Vec<(Range<usize>, HighlightStyle)>,
    code: Vec<Range<usize>>,
    links: Vec<(Range<usize>, String)>,
}

impl MarkdownViewer {
    #[must_use]
    pub const fn new(input: Entity<EditorState>, file_path: PathBuf) -> Self {
        Self {
            input,
            file_path,
            keyboard: None,
            writable: false,
        }
    }

    /// Lets the note take focus and scroll with the arrow and page keys.
    #[must_use]
    pub fn with_keyboard(mut self, cx: &App) -> Self {
        self.keyboard = Some((cx.focus_handle(), ScrollHandle::new()));
        self
    }

    /// Lets a tap check a task off or flip a boolean property while reading.
    #[must_use]
    pub const fn writable(mut self, writable: bool) -> Self {
        self.writable = writable;
        self
    }

    pub fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.keyboard
            .as_ref()
            .map_or_else(|| self.input.focus_handle(cx), |(focus, _)| focus.clone())
    }

    /// How many children come before the first block: the title on a
    /// desktop and the properties.
    fn blocks_offset(text: &str) -> usize {
        usize::from(!TOUCH).saturating_add(usize::from(source::body_start(text) > 0))
    }

    /// Where in the source the reader is: the start of the first block in
    /// view, so editing opens at the place being read.
    pub fn reading_offset(&self, cx: &App) -> Option<usize> {
        let (_, scroll) = self.keyboard.as_ref()?;
        let text = self.input.read(cx).value();
        // A block that shows less than a line at the top has been read.
        let mut top = scroll.top_item();
        let view_top = f32::from(scroll.bounds().top()) - f32::from(scroll.offset().y);
        if scroll
            .bounds_for_item(top)
            .is_some_and(|block| f32::from(block.bottom()) < BASE_FONT_SIZE.mul_add(2., view_top))
        {
            top = top.saturating_add(1);
        }
        let block = top.checked_sub(Self::blocks_offset(&text));
        let starts = source::block_starts(&text);
        Some(
            starts
                .get(block.unwrap_or_default())
                .copied()
                .unwrap_or(text.len()),
        )
    }

    /// Brings the block holding source `offset` to the top, so reading
    /// opens at the place being edited.
    pub fn show_offset(&self, offset: usize, cx: &App) {
        let Some((_, scroll)) = &self.keyboard else {
            return;
        };
        let text = self.input.read(cx).value();
        let Some(block) = source::block_at(&text, offset) else {
            return;
        };
        if block == 0 {
            scroll.set_offset(gpui_kit::Point::default());
        } else {
            scroll.scroll_to_top_of_item(block.saturating_add(Self::blocks_offset(&text)));
        }
    }

    fn render_image(&self, url: &str, alt: &str, grouped: bool, ctx: &BlockContext) -> AnyElement {
        let container = if grouped {
            div().min_w_0().flex_shrink_1().my_2()
        } else {
            div().w_full().my_2()
        };
        if url.starts_with("http://") || url.starts_with("https://") {
            return container
                .child(img(SharedUri::from(url.to_string())).max_w(relative(1.)))
                .into_any_element();
        }
        let decoded = percent_decode_str(url).decode_utf8_lossy().to_string();
        let path = self
            .file_path
            .parent()
            .map_or_else(|| PathBuf::from(&decoded), |parent| parent.join(&decoded));
        if datalith_vault::source::is_file(&path) {
            return container
                .child(img(crate::viewers::image::image_source(&path)).max_w(relative(1.)))
                .into_any_element();
        }

        container
            .p_2()
            .rounded(px(4.))
            .border_1()
            .border_color(ctx.appearance.border)
            .text_color(ctx.appearance.muted_foreground)
            .text_size(px(ctx.font_size * 0.9))
            .child(if alt.is_empty() {
                format!("[image: {url}]")
            } else {
                format!("[{alt}]")
            })
            .into_any_element()
    }

    pub fn render(&self, handler: Entity<FileHandler>, cx: &App) -> AnyElement {
        let content = self.input.read(cx).value().to_string();
        let appearance = cx.theme();
        let fonts = cx.global::<ResolvedFonts>();
        self.render_document(&content, Some(handler), appearance, fonts, cx)
    }

    /// The same Markdown document renderer used by the workspace, with a
    /// caller-supplied resolved palette and fonts for isolated theme previews.
    pub fn render_document(
        &self,
        content: &str,
        handler: Option<Entity<FileHandler>>,
        appearance: &Theme,
        fonts: &ResolvedFonts,
        cx: &App,
    ) -> AnyElement {
        let tapper = self.tapper(content, handler.as_ref());
        if content.is_empty() {
            return Self::render_empty(tapper, appearance);
        }

        let document = parse_markdown(content);
        let mut elements = Vec::new();
        let mut element_id = 0usize;
        let font_size = if TOUCH {
            f32::from(appearance.font_size)
        } else {
            BASE_FONT_SIZE
        };
        let line_height = if TOUCH {
            MD_TOUCH_LINE_HEIGHT
        } else {
            MD_LINE_HEIGHT
        };
        let input = (self.writable && handler.is_some()).then(|| self.input.clone());
        // A touch screen names what it shows once, in its top bar: the
        // note's name is not repeated above its text.
        if !TOUCH {
            elements.push(self.render_title(fonts.headings(), font_size));
        }
        if let (Some(frontmatter), Some(handler)) = (&document.frontmatter, &handler) {
            elements.push(render_frontmatter(
                frontmatter,
                font_size,
                if TOUCH { 0. } else { MD_TITLE_MARGIN },
                handler,
                input.as_ref(),
                cx,
            ));
        }
        let paint_background =
            !TOUCH || handler.is_none() || appearance.background != cx.theme().background;
        let mut ctx = BlockContext {
            element_id: &mut element_id,
            handler,
            appearance,
            code_font: fonts.code(),
            headings_font: fonts.headings(),
            font_size,
            line_height,
            input,
            tasks: 0,
            block: 0,
            taps: tapper.as_ref().map(|tapper| tapper.runs.clone()),
        };
        let first_block = elements.len();
        for (index, block) in document.blocks.iter().enumerate() {
            ctx.block = index;
            elements.extend(self.render_blocks(std::slice::from_ref(block), 0, false, &mut ctx));
        }

        // The blocks are the scrolled element's own children, so the block
        // at the top of the view is known when switching to Edit.
        let page = div()
            .id("markdown-preview")
            .size_full()
            .min_h_0()
            .overflow_x_hidden()
            .p_4()
            // A phone keeps its 16 pt gutter at any text size, and the last
            // lines can scroll up from under a floating bar.
            .when_touch(|page| page.p(px(16.)).pb(px(font_size * 6.)))
            .whitespace_normal()
            // The mobile workspace already paints this background. Drawing it
            // again shades every pixel of the page on every pan and fling.
            .when(paint_background, |page| page.bg(appearance.background))
            .text_color(appearance.foreground)
            .font_family(fonts.reading().clone())
            .text_size(px(font_size))
            .line_height(px(font_size * line_height))
            // Each in a box of its own height: a block that fills its parent,
            // like a code block with its own scrollbar, would fill the view.
            .children(
                elements
                    .into_iter()
                    .map(|block| div().w_full().child(block)),
            );
        let Some((focus, scroll)) = &self.keyboard else {
            return page.overflow_y_scrollbar().into_any_element();
        };
        let focus_on_click = focus.clone();
        // A swipe sideways belongs to the sidebar: without the restriction
        // a vertical scroller turns it into a scroll down, and the note is
        // no longer at its top for the pull that reveals search.
        let page = page
            .overflow_y_scroll()
            .restrict_scroll_to_axis()
            .track_scroll(scroll)
            .track_focus(focus)
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                focus_on_click.focus(window, cx);
            })
            .when_some(tapper, |page, tapper| {
                let tapper = Tapper {
                    first_block,
                    ..tapper
                };
                page.on_click(move |event, _, cx| tapper.tap(event.position(), cx))
            });
        div()
            .relative()
            .size_full()
            .min_h_0()
            .child(scroll_with_keys(page, scroll))
            .child(Scrollbar::vertical(scroll))
            // At its top, a pull down reveals search.
            .child(crate::gesture::scroll_region(
                scroll,
                gpui_kit::Axis::Vertical,
            ))
            .into_any_element()
    }

    /// What a tap needs to edit the note where it lands, on a touch screen.
    fn tapper(&self, content: &str, handler: Option<&Entity<FileHandler>>) -> Option<Tapper> {
        handler
            .filter(|_| TOUCH && self.writable)
            .zip(self.keyboard.as_ref())
            .map(|(handler, (_, scroll))| Tapper {
                handler: handler.clone(),
                runs: std::rc::Rc::default(),
                content: SharedString::from(content.to_owned()),
                starts: tap::starts(content),
                scroll: scroll.clone(),
                first_block: 0,
            })
    }

    /// An empty note, which a tap starts writing.
    fn render_empty(tapper: Option<Tapper>, appearance: &Theme) -> AnyElement {
        div()
            .id("markdown-empty")
            .when_some(tapper, |el, tapper| {
                el.on_click(move |event, _, cx| {
                    tapper.tap_on(Target::End, event.position(), cx);
                })
            })
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .text_color(appearance.muted_foreground)
            .child("Empty markdown")
            .into_any_element()
    }

    fn render_title(&self, headings: &SharedString, font_size: f32) -> AnyElement {
        let name = self
            .file_path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .map_or_else(|| display_name(&self.file_path).to_owned(), str::to_owned);
        let title = div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_wrap()
            .font_family(headings.clone())
            .font_weight(FontWeight::BOLD)
            .text_size(px(heading_px(font_size, MD_TITLE_SIZE)))
            .line_height(px(heading_px(font_size, MD_TITLE_SIZE) * MD_LINE_HEIGHT))
            .child(div().w_full().whitespace_normal().child(name));
        title.into_any_element()
    }

    fn heading_size(level: u32) -> f32 {
        MD_HEADING_SIZES
            .get(
                usize::try_from(level)
                    .unwrap_or_default()
                    .saturating_sub(1)
                    .min(MD_HEADING_SIZES.len().saturating_sub(1)),
            )
            .copied()
            .unwrap_or(1.0)
    }

    fn render_heading(
        &self,
        level: u32,
        content: &[MarkdownInline],
        margin_top: f32,
        ctx: &mut BlockContext,
    ) -> AnyElement {
        let size = heading_px(ctx.font_size, Self::heading_size(level));
        div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_wrap()
            .font_family(ctx.headings_font.clone())
            .text_size(px(size))
            .mt(px(margin_top))
            .line_height(px(size * MD_LINE_HEIGHT))
            .children(self.render_inlines(content, InlineStyle::default(), ctx))
            .into_any_element()
    }

    fn render_paragraph(
        &self,
        content: &[MarkdownInline],
        margin_top: f32,
        ctx: &mut BlockContext,
    ) -> AnyElement {
        div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_wrap()
            .mt(px(margin_top))
            .children(self.render_inlines(content, InlineStyle::default(), ctx))
            .into_any_element()
    }

    /// The inlines of a block: text that flows with its links and code
    /// spans, broken only by images.
    fn render_inlines(
        &self,
        inlines: &[MarkdownInline],
        style: InlineStyle,
        ctx: &mut BlockContext,
    ) -> Vec<AnyElement> {
        let mut elements = Vec::new();
        let mut run = InlineRun::default();
        let mut index = 0;

        while index < inlines.len() {
            if let Some(end) = adjacent_image_run_end(inlines, index) {
                Self::flush(&mut elements, &mut run, ctx);
                if let Some(images) = inlines.get(index..end) {
                    elements.push(self.render_image_run(images, ctx));
                }
                index = end;
                continue;
            }
            match inlines.get(index) {
                Some(MarkdownInline::Image { url, alt }) => {
                    Self::flush(&mut elements, &mut run, ctx);
                    elements.push(self.render_image(url, alt, false, ctx));
                }
                Some(inline) => Self::append_inline(inline, style, None, &mut run, ctx.appearance),
                None => break,
            }
            index = index.saturating_add(1);
        }
        Self::flush(&mut elements, &mut run, ctx);
        elements
    }

    /// Adds `inline` to the flowing text, inside the link to `link` if any.
    fn append_inline(
        inline: &MarkdownInline,
        style: InlineStyle,
        link: Option<&str>,
        run: &mut InlineRun,
        appearance: &Theme,
    ) {
        let push = |run: &mut InlineRun, value: &str, style: InlineStyle| {
            let start = run.text.len();
            run.text.push_str(value);
            let range = start..run.text.len();
            let mut highlight = inline_highlight(style, appearance);
            if link.is_some() {
                highlight.color = Some(appearance.link);
                highlight.underline = Some(UnderlineStyle {
                    thickness: px(1.),
                    color: Some(appearance.link),
                    wavy: false,
                });
            }
            if style.code {
                run.code.push(range.clone());
            }
            run.highlights.push((range, highlight));
        };
        match inline {
            MarkdownInline::Text(value) => push(run, value, style),
            MarkdownInline::Code(value) => push(
                run,
                value,
                InlineStyle {
                    code: true,
                    ..style
                },
            ),
            MarkdownInline::Break => push(run, "\n", style),
            // An image inside a link or an emphasis shows its description.
            MarkdownInline::Image { alt, .. } => push(run, alt, style),
            MarkdownInline::Strong(children) | MarkdownInline::Emphasis(children) => {
                let style = if matches!(inline, MarkdownInline::Strong(_)) {
                    InlineStyle {
                        bold: true,
                        ..style
                    }
                } else {
                    InlineStyle {
                        italic: true,
                        ..style
                    }
                };
                for child in children {
                    Self::append_inline(child, style, link, run, appearance);
                }
            }
            MarkdownInline::Link { url, content } => {
                let start = run.text.len();
                for child in content {
                    Self::append_inline(child, style, Some(url), run, appearance);
                }
                if link.is_none() && run.text.len() > start {
                    run.links.push((start..run.text.len(), url.clone()));
                }
            }
        }
    }

    /// Ends the flowing text: one paragraph of styled text whose links
    /// open on a tap.
    fn flush(elements: &mut Vec<AnyElement>, run: &mut InlineRun, ctx: &mut BlockContext) {
        if run.text.is_empty() {
            return;
        }
        let run = std::mem::take(run);
        let code = run
            .code
            .into_iter()
            .map(|range| (range, ctx.code_font.clone()));
        let content = SharedString::from(run.text);
        let text = StyledText::new(content.clone())
            .with_highlights(run.highlights)
            .with_font_family_overrides(code);
        if let Some(taps) = &ctx.taps {
            taps.borrow_mut().push(TapRun {
                block: ctx.block,
                layout: text.layout().clone(),
                text: content.clone(),
                links: run.links.clone(),
            });
        }
        let container = div().min_w_0().max_w(relative(1.)).whitespace_normal();
        let id = *ctx.element_id;
        *ctx.element_id = id.saturating_add(1);
        let container = container.when(TOUCH && ctx.handler.is_some(), |el| {
            el.relative()
                .child(selection::underlay(id, content, text.layout().clone()))
        });
        let element = match (&ctx.handler, run.links.is_empty()) {
            (Some(handler), false) => {
                let handler = handler.clone();
                let (ranges, urls): (Vec<_>, Vec<_>) = run.links.into_iter().unzip();
                container.child(
                    InteractiveText::new(
                        ElementId::NamedInteger(
                            "md-text".into(),
                            u64::try_from(id).unwrap_or_default(),
                        ),
                        text,
                    )
                    .on_click(ranges, move |ix, window: &mut Window, cx| {
                        let Some(url) = urls.get(ix).cloned() else {
                            return;
                        };
                        // A link opens; the tap does not also edit the note.
                        cx.stop_propagation();
                        let secondary = window.modifiers().secondary(cx);
                        handler.update(cx, move |_, cx| {
                            cx.emit(FileHandlerEvent::LinkClicked(url, secondary));
                        });
                    }),
                )
            }
            _ => container.child(text),
        };
        elements.push(element.into_any_element());
    }

    fn render_image_run(&self, run: &[MarkdownInline], ctx: &BlockContext) -> AnyElement {
        let images = run.iter().filter_map(|inline| {
            let MarkdownInline::Image { url, alt } = inline else {
                return None;
            };
            Some(self.render_image(url, alt, true, ctx))
        });
        div()
            .w_full()
            .min_w_0()
            .flex()
            .gap_2()
            .children(images)
            .into_any_element()
    }
}

/// Checks task `index` off, or back on, in the note's text when it is still
/// `checked` as rendered.
fn toggle_task(
    input: &Entity<EditorState>,
    index: usize,
    checked: bool,
    window: &mut Window,
    cx: &mut App,
) {
    // The tap checks the task; it does not also edit the note.
    cx.stop_propagation();
    input.update(cx, |state, cx| {
        let text = state.value();
        if let Some(edit) = source::toggle_task(&text, index, checked) {
            replace_keeping_selection(state, edit, window, cx);
        }
    });
}

/// Replaces a range of the note, then puts the editor's cursor and
/// selection back where they were.
fn replace_keeping_selection(
    state: &mut EditorState,
    (range, replacement): (Range<usize>, &'static str),
    window: &mut Window,
    cx: &mut gpui_kit::Context<EditorState>,
) {
    let selection = state.selected_range();
    state.set_selected_range(range, cx);
    state.replace(replacement, window, cx);
    state.set_selected_range(selection, cx);
}

/// Applies `f` on a touch screen only.
trait WhenTouch: Sized {
    fn when_touch(self, f: impl FnOnce(Self) -> Self) -> Self {
        if TOUCH { f(self) } else { self }
    }
}

impl<E: Styled> WhenTouch for E {}

/// The largest a heading grows on a touch screen, in points, unless the body
/// text itself is larger.
const TOUCH_HEADING_LIMIT: f32 = 60.;

/// The size of a heading `scale` times the body text.
///
/// On a touch screen the body follows the system text size up to the largest
/// accessibility sizes. A heading scaled from 53 pt text would hold a few
/// letters per line, so there it stops growing at a limit and stays just
/// above the body.
fn heading_px(font_size: f32, scale: f32) -> f32 {
    let size = font_size * scale;
    if TOUCH {
        size.min(TOUCH_HEADING_LIMIT.max(font_size * 1.15))
    } else {
        size
    }
}
