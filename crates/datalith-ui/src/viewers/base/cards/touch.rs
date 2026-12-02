//! The cards of a phone or tablet: a gallery, like Photos or a Notion gallery.
//!
//! Every card of a view has the same height, so rows line up and scrolling
//! never jumps while bodies are measured. Where the view has covers, a card
//! is its cover with the name and one muted line under it, on the page
//! itself: the cover is the shape, no box around it. Without covers, a card is
//! a quiet tinted tile. Where a phone has room for one card per row (the
//! largest text sizes), a card turns into a row: the cover as a thumbnail
//! beside the name, so a screen still shows several. A tap opens the note; a
//! long press opens the sheet of every property, where they can be edited.

use gpui_kit::component::{ActiveTheme as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ElementId, FontWeight, Hsla, InteractiveElement as _, IntoElement, ObjectFit,
    ParentElement as _, SharedString, SharedUri, StatefulInteractiveElement as _, Styled, div, img,
    prelude::StyledImage as _, px,
};

use datalith_core::base::{BaseView, CardImageFit};

use super::super::table::table_cell_text;
use super::super::{BaseRow, BaseSnapshot};
use super::{CARD_GAP, CARD_RADIUS, CardImage, CardItem, CardRenderContext};

/// The most properties a card names under its title, on one line. The rest
/// are a long press away, in the sheet.
const KEY_PROPERTIES: usize = 2;

/// A long name wraps on two lines, then ends with an ellipsis.
const TITLE_LINES: usize = 2;

/// A row card has the height to spare: its name wraps on up to three.
const ROW_TITLE_LINES: usize = 3;

/// The narrowest card of a touch gallery: a name of a few words still fits on
/// two lines, so a phone shows at most two cards abreast.
const MIN_CARD_WIDTH: f32 = 150.0;

/// Between a cover and the name under or beside it.
const COVER_GAP: f32 = 8.0;

/// The widest a thumbnail grows in a row card, as a share of the row, so the
/// name keeps most of the width at large text sizes.
const THUMBNAIL_SHARE: f32 = 0.22;

/// Between a row card's thumbnail and its name.
const THUMBNAIL_GAP: f32 = 12.0;

/// Joins the properties of a card's line.
const SEPARATOR: &str = " · ";

/// Sizes that follow the system text size, so the virtual list knows each
/// row's height before drawing it.
#[derive(Clone)]
pub(super) struct Metrics {
    font: f32,
    /// The body font, in which names are measured to know their lines.
    family: SharedString,
    large: bool,
    /// The view shows covers: a card is its cover and the text under it.
    covers: bool,
    aspect: f32,
    /// One card per row: a card is a row, its cover a thumbnail.
    single: bool,
    /// Indices in `view.order` of the properties on the card's line.
    keys: Vec<usize>,
}

impl Metrics {
    pub(super) fn new(snapshot: &BaseSnapshot, view: &BaseView, cx: &App) -> Self {
        let cards = view.as_cards();
        Self {
            font: f32::from(cx.theme().font_size),
            family: cx.theme().font_family.clone(),
            large: crate::touch::accessibility_text(cx),
            covers: cards.is_some_and(|cards| cards.image.is_some()),
            aspect: cards.map_or(1.0, |cards| cards.image_aspect_ratio),
            single: false,
            // At accessibility sizes the line has room for one property.
            keys: key_properties(
                snapshot,
                view,
                if crate::touch::accessibility_text(cx) {
                    1
                } else {
                    KEY_PROPERTIES
                },
            ),
        }
    }

    /// Lays the cards out for this many columns.
    pub(super) const fn set_columns(&mut self, columns: usize) {
        self.single = columns <= 1;
    }

    /// Inside a tinted tile; a card with a cover has no tile.
    const fn padding(&self) -> f32 {
        if self.covers {
            0.0
        } else if self.large {
            16.0
        } else {
            12.0
        }
    }

    fn title_line(&self) -> f32 {
        (self.font * 1.25).ceil()
    }

    fn property_font(&self) -> f32 {
        self.font * 0.875
    }

    fn property_line(&self) -> f32 {
        (self.property_font() * 1.3).ceil()
    }

    fn lines(count: usize) -> f32 {
        f32::from(u16::try_from(count).unwrap_or(u16::MAX))
    }

    /// The name, then the line of properties where a card of the row has
    /// one.
    fn text_height(&self, text: RowText) -> f32 {
        let properties = if text.line {
            self.property_line() + 2.0
        } else {
            0.0
        };
        Self::lines(text.lines).mul_add(self.title_line(), properties)
    }

    /// The width the name wraps in.
    fn text_width(&self, card_width: f32) -> f32 {
        let inner = self.padding().mul_add(-2.0, card_width - 2.0);
        match self.thumbnail(card_width) {
            Some((width, _)) => inner - width - THUMBNAIL_GAP,
            None => inner,
        }
    }

    /// The most lines a name takes.
    const fn max_title_lines(&self) -> usize {
        if self.single {
            ROW_TITLE_LINES
        } else {
            TITLE_LINES
        }
    }

    /// The lines a name takes on a card, at most [`Self::max_title_lines`].
    fn title_lines(&self, name: &str, width: f32, cx: &App) -> usize {
        let most = self.max_title_lines();
        let font = gpui_kit::Font {
            weight: FontWeight::MEDIUM,
            ..gpui_kit::font(self.family.clone())
        };
        let mut wrapper = cx.text_system().line_wrapper(font, px(self.font));
        let fragments = [gpui_kit::LineFragment::text(name)];
        let breaks = wrapper
            .wrap_line(&fragments, px(width), gpui_kit::IndentAdjustment::NoIndent)
            .take(most)
            .count();
        breaks.saturating_add(1).min(most)
    }

    /// The text of a gallery row: as many lines as its longest name needs,
    /// and a line of properties if any card has one, so short names and
    /// empty values leave no gap under them.
    pub(super) fn row_text(
        &self,
        snapshot: &BaseSnapshot,
        view: &BaseView,
        indices: &[usize],
        card_width: f32,
        cx: &App,
    ) -> RowText {
        let width = self.text_width(card_width);
        indices.iter().filter_map(|ix| snapshot.rows.get(*ix)).fold(
            RowText {
                lines: 1,
                line: false,
            },
            |text, row| {
                let name = super::super::file_name(&row.path).unwrap_or_default();
                RowText {
                    lines: text.lines.max(self.title_lines(name, width, cx)),
                    line: text.line || !property_line(snapshot, view, &self.keys, row).is_empty(),
                }
            },
        )
    }

    /// The cover over a gallery card, as wide as the card.
    fn cover_height(&self, card_width: f32) -> Option<f32> {
        (self.covers && !self.single).then(|| (card_width - 2.0) / self.aspect)
    }

    /// The thumbnail beside the name of a row card, in the cover's shape: a
    /// share of the row wide, at most as tall as the longest text.
    fn thumbnail(&self, card_width: f32) -> Option<(f32, f32)> {
        (self.covers && self.single).then(|| {
            let width = (card_width * THUMBNAIL_SHARE)
                .min(
                    self.text_height(RowText {
                        lines: TITLE_LINES,
                        line: !self.keys.is_empty(),
                    }) * self.aspect,
                )
                .floor();
            (width, (width / self.aspect).floor())
        })
    }

    /// A whole card of a row with this text: its transparent border, which
    /// shows when it is selected, then the cover, the name and the line.
    pub(super) fn card_height(&self, card_width: f32, text: RowText) -> f32 {
        let text = self.text_height(text);
        let inner = match (self.cover_height(card_width), self.thumbnail(card_width)) {
            (Some(cover), _) => (cover.floor() + COVER_GAP + text).floor(),
            (None, Some((_, thumbnail))) => text.max(thumbnail),
            (None, None) => self.padding().mul_add(2.0, text),
        };
        inner + 2.0
    }

    /// A group heading and its count.
    pub(super) fn header_height(&self) -> f32 {
        (self.property_line() + 20.0).max(crate::touch::MINIMUM)
    }
}

/// What the text of a gallery row takes, the same for each of its cards.
#[derive(Clone, Copy)]
pub(super) struct RowText {
    /// The lines of its longest name.
    lines: usize,
    /// A card of the row has a line of properties.
    line: bool,
}

/// Up to [`KEY_PROPERTIES`] properties: the first of the view's order that
/// are neither the cover, nor the group's heading, nor the name again (a
/// title property often repeats the file name on every note).
fn key_properties(snapshot: &BaseSnapshot, view: &BaseView, count: usize) -> Vec<usize> {
    let cover = view
        .as_cards()
        .and_then(|cards| cards.image.as_ref())
        .map(|property| property.source.as_str());
    view.order
        .iter()
        .enumerate()
        .filter(|(_, property)| {
            property.source != "file.name"
                && Some(property.source.as_str()) != cover
                && Some(&property.source) != view.group_by.as_ref().map(|g| &g.property.source)
        })
        .filter(|(_, property)| {
            !snapshot.rows.iter().all(|row| {
                let value = table_cell_text(snapshot, property, row);
                value.is_empty() || Some(value.as_str()) == super::super::file_name(&row.path)
            })
        })
        .map(|(ix, _)| ix)
        .take(count)
        .collect()
}

/// The line under a card's name: its key properties that have a value.
fn property_line(
    snapshot: &BaseSnapshot,
    view: &BaseView,
    keys: &[usize],
    row: &BaseRow,
) -> String {
    keys.iter()
        .filter_map(|ix| {
            let value = table_cell_text(snapshot, view.order.get(*ix)?, row);
            let value = value.trim();
            (!value.is_empty()).then(|| value.to_owned())
        })
        .collect::<Vec<_>>()
        .join(SEPARATOR)
}

/// One column at accessibility text sizes, where a name needs the width.
/// Otherwise two abreast on a phone, more where a tablet has room.
pub(super) fn columns(card_size: f32, viewport_width: gpui_kit::Pixels, large: bool) -> usize {
    if large {
        return 1;
    }
    let half = (f32::from(viewport_width) - CARD_GAP) / 2.0;
    let size = if half >= MIN_CARD_WIDTH {
        card_size.min(half)
    } else {
        card_size
    };
    super::columns_for(size.max(MIN_CARD_WIDTH), viewport_width)
}

/// The visible lines of the gallery, built one at a time. A view's summaries
/// stay in the table: a gallery is for scanning and opening.
pub(super) fn render_items(
    items: &[CardItem],
    visible: std::ops::Range<usize>,
    card_width: f32,
    metrics: &Metrics,
    selected: Option<&std::path::Path>,
    context: &CardRenderContext<'_>,
) -> Vec<AnyElement> {
    visible
        .filter_map(|ix| {
            Some(match items.get(ix)? {
                CardItem::GlobalSummary => div().into_any_element(),
                CardItem::Header { label, count } => {
                    render_header(label, *count, metrics, context.cx)
                }
                CardItem::GridRow(indices) => {
                    render_row(indices, card_width, metrics, selected, context)
                }
            })
        })
        .collect()
}

/// A group's value and count, small and muted, so the cards lead.
fn render_header(label: &str, count: usize, metrics: &Metrics, cx: &App) -> AnyElement {
    h_flex()
        .id(ElementId::Name(format!("base-cards-group:{label}").into()))
        .w_full()
        .h(px(metrics.header_height()))
        .items_end()
        .pb(px(8.0))
        .gap_2()
        .text_size(px(metrics.property_font()))
        .line_height(px(metrics.property_line()))
        .text_color(cx.theme().muted_foreground)
        .child(
            div()
                .min_w_0()
                .truncate()
                .font_weight(FontWeight::SEMIBOLD)
                .child(label.to_owned()),
        )
        .child(div().flex_none().child(count.to_string()))
        .into_any_element()
}

fn render_row(
    indices: &[usize],
    card_width: f32,
    metrics: &Metrics,
    selected: Option<&std::path::Path>,
    context: &CardRenderContext<'_>,
) -> AnyElement {
    let text = metrics.row_text(
        context.snapshot,
        context.view,
        indices,
        card_width,
        context.cx,
    );
    let mut row = h_flex().w_full().items_start().gap(px(CARD_GAP));
    // One card at a time, so a wide tablet row never holds every card's
    // elements by value at once.
    for index in indices {
        row = row.child(context.snapshot.rows.get(*index).map_or_else(
            || div().w(px(card_width)).into_any_element(),
            |card| {
                let selected = selected == Some(card.path.as_path());
                render_card(card, card_width, text, metrics, selected, context)
            },
        ));
    }
    row.into_any_element()
}

fn render_card(
    row: &BaseRow,
    card_width: f32,
    row_text: RowText,
    metrics: &Metrics,
    selected: bool,
    context: &CardRenderContext<'_>,
) -> AnyElement {
    let theme = context.cx.theme();
    let name = super::super::file_name(&row.path)
        .unwrap_or_default()
        .to_string();
    let line = property_line(context.snapshot, context.view, &metrics.keys, row);
    let text = render_text(
        name.clone(),
        line,
        row_text,
        metrics,
        theme.muted_foreground,
    );
    let path = row.path.clone();
    let handler = context.handler.clone();
    let press = {
        let entity = context.fullscreen_entity.downgrade();
        let key = context.view.name.clone();
        let path = row.path.clone();
        crate::touch::long_press_area(move |_, _, cx| {
            let _ = entity.update(cx, |state, cx| {
                state.show_card_sheet(&key, path.clone());
                cx.notify();
            });
        })
    };
    let card = div()
        .id(ElementId::Name(
            format!("base-card:{}", row.path.display()).into(),
        ))
        .relative()
        .flex_shrink_0()
        .w(px(card_width))
        .h(px(metrics.card_height(card_width, row_text)))
        .rounded(px(CARD_RADIUS))
        .border_1()
        // A tile shows the card whose sheet is open by its border; a card
        // with a cover rings its cover instead, the text has no box to ring.
        .border_color(if selected && !metrics.covers {
            theme.primary
        } else {
            gpui_kit::transparent_black()
        })
        .when(!metrics.covers, |card| {
            card.bg(theme.secondary).p(px(metrics.padding()))
        });
    let cover = |width: f32, height: f32| {
        let mut placeholder = Placeholder::new(&name, width, height, context.cx);
        placeholder.ring = selected.then_some(theme.primary);
        match row.image.clone() {
            Some(image) => render_cover(image, context.view, placeholder),
            None => placeholder.render(),
        }
    };
    let card = if let Some((width, height)) = metrics.thumbnail(card_width) {
        card.child(
            h_flex()
                .size_full()
                .items_start()
                .gap(px(THUMBNAIL_GAP))
                .child(cover(width, height))
                .child(text),
        )
    } else if let Some(height) = metrics.cover_height(card_width) {
        card.child(
            v_flex()
                .size_full()
                .gap(px(COVER_GAP))
                .child(cover(card_width - 2.0, height.floor()))
                .child(text),
        )
    } else {
        card.child(text)
    };
    card.child(press)
        .on_click(move |_, _, cx| {
            // Opening a card's note goes through the viewer's link request,
            // which the workspace turns into navigation.
            let _ = handler.update(cx, |_, cx| {
                cx.emit(crate::handler::FileHandlerEvent::VaultFileRequested(
                    path.clone(),
                    false,
                ));
            });
            cx.stop_propagation();
        })
        .into_any_element()
}

/// The name, then the line of properties under it. The text keeps room for
/// the longest name of the row: a shorter one leaves the space at the bottom.
fn render_text(
    name: String,
    line: String,
    row_text: RowText,
    metrics: &Metrics,
    muted: Hsla,
) -> gpui_kit::Div {
    v_flex()
        .flex_1()
        .min_w_0()
        .h(px(metrics.text_height(row_text)))
        .gap(px(2.0))
        .child(
            div()
                .w_full()
                .text_size(px(metrics.font))
                .line_height(px(metrics.title_line()))
                .font_weight(FontWeight::MEDIUM)
                .whitespace_normal()
                .line_clamp(row_text.lines)
                .text_ellipsis()
                .child(name),
        )
        .when(!line.is_empty(), |text| {
            text.child(
                div()
                    .w_full()
                    .h(px(metrics.property_line()))
                    .truncate()
                    .text_size(px(metrics.property_font()))
                    .line_height(px(metrics.property_line()))
                    .text_color(muted)
                    .child(line),
            )
        })
}

fn render_cover(image: CardImage, view: &BaseView, placeholder: Placeholder) -> AnyElement {
    let fit = match view.as_cards().map(|cards| cards.image_fit) {
        Some(CardImageFit::Contain) => ObjectFit::Contain,
        _ => ObjectFit::Cover,
    };
    let source = match image {
        CardImage::Local(path) => crate::viewers::image::image_source(&path),
        CardImage::External(url) => SharedUri::from(url).into(),
    };
    // Images decode off the main thread once their row scrolls into view, and
    // stay in the image cache: until then the card shows its tint, and a
    // cover that cannot be read shows the placeholder.
    placeholder
        .frame()
        .child(
            img(source)
                .size_full()
                .object_fit(fit)
                .rounded(px(CARD_RADIUS - 1.0))
                .with_loading(|| div().into_any_element())
                .with_fallback(move || placeholder.render()),
        )
        .into_any_element()
}

/// Stands in for a missing cover: the note's initial in the headings' pixel
/// font, on the muted tint, so a row of cards keeps its shape.
#[derive(Clone)]
struct Placeholder {
    initial: SharedString,
    width: f32,
    height: f32,
    background: Hsla,
    color: Hsla,
    font: Option<SharedString>,
    /// The ring of the card whose sheet is open.
    ring: Option<Hsla>,
}

impl Placeholder {
    fn new(name: &str, width: f32, height: f32, cx: &App) -> Self {
        Self {
            initial: name
                .chars()
                .find(|c| c.is_alphanumeric())
                .map_or_else(String::new, |c| c.to_uppercase().collect())
                .into(),
            width,
            height,
            background: cx.theme().muted,
            color: cx.theme().muted_foreground,
            font: cx
                .try_global::<crate::fonts::ResolvedFonts>()
                .map(|fonts| fonts.headings().clone()),
            ring: None,
        }
    }

    /// The cover's place, tinted while an image loads.
    fn frame(&self) -> gpui_kit::Div {
        div()
            .w(px(self.width))
            .h(px(self.height))
            .flex_none()
            .overflow_hidden()
            .rounded(px(CARD_RADIUS - 1.0))
            .bg(self.background)
            .when_some(self.ring, |frame, ring| frame.border_2().border_color(ring))
    }

    fn render(&self) -> AnyElement {
        let size = (self.height.min(self.width) * 0.4).clamp(16.0, 96.0);
        let letter = div()
            .text_size(px(size))
            .line_height(px(size))
            .text_color(self.color)
            .when_some(self.font.clone(), Styled::font_family)
            .child(self.initial.clone());
        self.frame()
            .flex()
            .items_center()
            .justify_center()
            .child(letter)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_phone_shows_two_cards_abreast() {
        // iPhone width less the gallery's margins.
        assert_eq!(columns(240.0, px(388.0), false), 2);
        assert_eq!(columns(120.0, px(388.0), false), 2);
    }

    #[test]
    fn accessibility_text_gets_one_card_per_row() {
        assert_eq!(columns(120.0, px(388.0), true), 1);
    }

    #[test]
    fn a_tablet_keeps_the_card_size() {
        assert_eq!(columns(240.0, px(1000.0), false), 3);
    }

    fn library() -> BaseSnapshot {
        let definition = datalith_core::base::BaseDefinition::parse(
            "views:\n  - type: cards\n    name: Covers\n    image: cover\n    imageAspectRatio: 1.5\n    order: [title, cover, author, status, rating]\n    groupBy:\n      property: status\n      direction: ASC\n",
        )
        .expect("valid Base");
        let rows = [("Deep Work", "Cal Newport"), ("Atomic Habits", "")]
            .into_iter()
            .map(|(title, author)| BaseRow {
                path: std::path::PathBuf::from(format!("{title}.md")),
                values: vec![
                    title.into(),
                    "c.png".into(),
                    author.into(),
                    "done".into(),
                    4.into(),
                ],
                links: Vec::new(),
                class_hits: Vec::new(),
                image: None,
            })
            .collect();
        BaseSnapshot {
            id: 1,
            definition,
            view_index: 0,
            rows,
            items: Vec::new(),
            list_items: Vec::new(),
            projection_index: ["title", "cover", "author", "status", "rating"]
                .into_iter()
                .enumerate()
                .map(|(ix, source)| (source.to_owned(), ix))
                .collect(),
            summaries: Vec::new(),
            group_summaries: std::collections::HashMap::new(),
            total: 2,
            omitted: 0,
        }
    }

    fn metrics(keys: Vec<usize>, single: bool) -> Metrics {
        Metrics {
            font: 16.0,
            family: SharedString::default(),
            large: false,
            covers: true,
            aspect: 1.5,
            single,
            keys,
        }
    }

    #[test]
    fn a_card_shows_what_the_name_cover_and_group_do_not() {
        let snapshot = library();
        let view = &snapshot.definition.views[0];
        assert_eq!(key_properties(&snapshot, view, KEY_PROPERTIES), vec![2, 4]);
    }

    #[test]
    fn a_card_names_its_properties_on_one_line_and_skips_empty_ones() {
        let snapshot = library();
        let view = &snapshot.definition.views[0];
        let keys = key_properties(&snapshot, view, KEY_PROPERTIES);
        assert_eq!(
            property_line(&snapshot, view, &keys, &snapshot.rows[0]),
            "Cal Newport · 4"
        );
        assert_eq!(
            property_line(&snapshot, view, &keys, &snapshot.rows[1]),
            "4"
        );
    }

    #[test]
    fn a_gallery_card_is_its_cover_then_its_text() {
        let metrics = metrics(vec![2], false);
        let text = RowText {
            lines: 1,
            line: true,
        };
        // 180 wide less the border: a 1.5 cover is 118 tall.
        assert_eq!(
            metrics.card_height(180.0, text),
            118.0 + COVER_GAP + metrics.text_height(text) + 2.0
        );
    }

    #[test]
    fn a_row_without_values_or_long_names_leaves_no_gap() {
        let metrics = metrics(vec![2], false);
        let short = RowText {
            lines: 1,
            line: false,
        };
        let long = RowText {
            lines: 2,
            line: true,
        };
        assert!(metrics.card_height(180.0, short) < metrics.card_height(180.0, long));
    }

    #[test]
    fn a_row_card_keeps_its_thumbnail_small_and_in_the_cover_shape() {
        let metrics = metrics(vec![2], true);
        let (width, height) = metrics.thumbnail(388.0).expect("covers");
        assert!(width <= 388.0 * THUMBNAIL_SHARE);
        assert!((width / height - 1.5).abs() < 0.05);
        assert!(metrics.cover_height(388.0).is_none(), "no cover above");
        let text = RowText {
            lines: 1,
            line: true,
        };
        assert_eq!(
            metrics.card_height(388.0, text),
            metrics.text_height(text).max(height) + 2.0
        );
    }

    #[test]
    fn a_narrow_phone_falls_back_to_one_column() {
        assert_eq!(columns(240.0, px(288.0), false), 1);
    }
}
