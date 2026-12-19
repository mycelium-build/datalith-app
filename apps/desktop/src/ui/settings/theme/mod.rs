//! Theme selection in its own modal: one card per family, previewed in its own colors.

mod actions;
mod card;

use std::{cell::RefCell, collections::HashMap, rc::Rc};

use gpui_kit::component::{
    ActiveTheme as _, Icon, IconName, Sizable as _,
    button::{Button, Toggle, ToggleGroup, ToggleVariants as _},
    h_flex,
    input::{Input, InputEvent, InputState},
    scroll::ScrollableElement as _,
    v_flex,
};
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, FontWeight, InteractiveElement as _,
    IntoElement, ParentElement, Render, ScrollHandle, StatefulInteractiveElement as _, Styled as _,
    Subscription, Window, div,
};

use crate::app::{
    fonts::FontCatalog,
    settings::{self, ThemeKind, ThemePreference},
    themes::{ResolvedAppearance, ThemeFamily, ThemeLibrary, ThemeVariant},
};
use crate::ui::{icons::DatalithIcon, themes as ui_themes};

pub use actions::{close_deleted_editor, show_undo};

/// Appearance modes in display order; each also filters the variants on offer.
const PREFERENCES: [ThemePreference; 3] = [
    ThemePreference::System,
    ThemePreference::Light,
    ThemePreference::Dark,
];

const fn preference_label(preference: ThemePreference) -> &'static str {
    match preference {
        ThemePreference::System => "System",
        ThemePreference::Light => "Light",
        ThemePreference::Dark => "Dark",
    }
}

fn preference_icon(preference: ThemePreference) -> Icon {
    match preference {
        ThemePreference::System => Icon::new(DatalithIcon::Contrast),
        ThemePreference::Light => Icon::new(IconName::Sun),
        ThemePreference::Dark => Icon::new(IconName::Moon),
    }
}

fn kind_icon(kind: ThemeKind) -> Icon {
    match kind {
        ThemeKind::Light => Icon::new(IconName::Sun),
        ThemeKind::Dark => Icon::new(IconName::Moon),
    }
}

pub(super) const fn kind_name(kind: ThemeKind) -> &'static str {
    match kind {
        ThemeKind::Light => "light",
        ThemeKind::Dark => "dark",
    }
}

/// The kinds whose current theme the appearance mode shows and lets you choose.
const fn offered_kinds(preference: ThemePreference) -> &'static [ThemeKind] {
    match preference {
        ThemePreference::System => &ThemeKind::ALL,
        ThemePreference::Light => &[ThemeKind::Light],
        ThemePreference::Dark => &[ThemeKind::Dark],
    }
}

pub(super) struct ThemePage {
    query: Entity<InputState>,
    /// The variant each family card previews, chosen with its variant buttons.
    pub(super) shown: HashMap<u64, u64>,
    // Resolving a variant is costly, so cache it until the library changes.
    appearances: RefCell<HashMap<u64, Option<Rc<ResolvedAppearance>>>>,
    scroll: ScrollHandle,
    _library_subscription: Subscription,
    _query_subscription: Subscription,
}

impl ThemePage {
    pub(super) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let query = cx.new(|cx| InputState::new(window, cx).placeholder("Search themes"));
        let query_subscription = cx.subscribe_in(&query, window, |_, _, event, _, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });
        let library_subscription = cx.observe_global::<ThemeLibrary>(|this, cx| {
            this.appearances.get_mut().clear();
            cx.notify();
        });
        Self {
            query,
            shown: HashMap::new(),
            appearances: RefCell::default(),
            scroll: ScrollHandle::default(),
            _library_subscription: library_subscription,
            _query_subscription: query_subscription,
        }
    }

    pub(super) fn appearance(&self, id: u64, cx: &App) -> Option<Rc<ResolvedAppearance>> {
        self.appearances
            .borrow_mut()
            .entry(id)
            .or_insert_with(|| {
                cx.global::<ThemeLibrary>()
                    .resolved(id, cx.global::<FontCatalog>())
                    .ok()
                    .map(Rc::new)
            })
            .clone()
    }

    fn matches(family: &ThemeFamily, query: &str) -> bool {
        query.is_empty()
            || family.name().to_lowercase().contains(query)
            || family
                .variants()
                .iter()
                .any(|variant| variant.name().to_lowercase().contains(query))
    }

    /// The variant a card previews: the one picked on the card, else a current one, else the first.
    pub(super) fn shown_variant<'a>(
        &self,
        family: &ThemeFamily,
        variants: &[&'a ThemeVariant],
        cx: &App,
    ) -> Option<&'a ThemeVariant> {
        let library = cx.global::<ThemeLibrary>();
        let is_current = |variant: &ThemeVariant| {
            library.current(ThemeKind::from(variant.mode())) == variant.name()
        };
        self.shown
            .get(&family.id())
            .and_then(|id| variants.iter().find(|variant| variant.id() == *id))
            .or_else(|| variants.iter().find(|variant| is_current(variant)))
            .or_else(|| variants.first())
            .copied()
    }

    fn render_header(preference: ThemePreference, cx: &Context<Self>) -> impl IntoElement {
        h_flex()
            .w_full()
            .flex_wrap()
            .justify_between()
            .gap_4()
            .child(
                h_flex()
                    .gap_3()
                    .child(
                        div()
                            .text_sm()
                            .text_color(cx.theme().muted_foreground)
                            .child("Appearance"),
                    )
                    .child(
                        ToggleGroup::new("theme-appearance")
                            .segmented()
                            .outline()
                            .small()
                            .children(PREFERENCES.iter().enumerate().map(|(ix, &item)| {
                                Toggle::new(("theme-appearance", ix))
                                    .gap_1p5()
                                    .px_2()
                                    .icon(preference_icon(item))
                                    .label(preference_label(item))
                                    .checked(item == preference)
                            }))
                            .on_click(move |checked, _, cx| {
                                if let Some(item) =
                                    PREFERENCES.iter().zip(checked).find_map(|(item, on)| {
                                        (*on && *item != preference).then_some(*item)
                                    })
                                {
                                    ui_themes::change_mode(item, cx);
                                }
                            }),
                    ),
            )
            .child(
                h_flex().gap_4().flex_wrap().children(
                    offered_kinds(preference)
                        .iter()
                        .map(|kind| Self::render_current(*kind, cx)),
                ),
            )
    }

    fn render_current(kind: ThemeKind, cx: &Context<Self>) -> impl IntoElement {
        let library = cx.global::<ThemeLibrary>();
        let name = library.current(kind).to_owned();
        let appearance = library.variant(&name).and_then(|variant| {
            library
                .resolved(variant.id(), cx.global::<FontCatalog>())
                .ok()
        });
        h_flex()
            .id(("current-theme", usize::from(kind == ThemeKind::Dark)))
            .gap_2()
            .text_sm()
            .aria_label(format!("Current {} theme: {name}", kind_name(kind)))
            .child(
                kind_icon(kind)
                    .small()
                    .text_color(cx.theme().muted_foreground),
            )
            .children(appearance.map(|appearance| {
                let theme = appearance.theme();
                div()
                    .px_1()
                    .rounded_sm()
                    .border_1()
                    .border_color(theme.primary)
                    .bg(theme.background)
                    .text_color(theme.foreground)
                    .text_xs()
                    .font_family(appearance.fonts().headings().clone())
                    .child("Aa")
            }))
            .child(name)
    }

    fn render_section_heading(title: &'static str, cx: &Context<Self>) -> gpui_kit::Div {
        h_flex().w_full().justify_between().pt_4().pb_2().child(
            div()
                .text_sm()
                .font_weight(FontWeight::MEDIUM)
                .text_color(cx.theme().foreground)
                .child(title),
        )
    }

    fn render_cards(
        &self,
        custom: bool,
        preference: ThemePreference,
        query: &str,
        cx: &Context<Self>,
    ) -> Vec<AnyElement> {
        cx.global::<ThemeLibrary>()
            .families()
            .filter(|family| family.is_custom() == custom && Self::matches(family, query))
            .filter_map(|family| self.render_card(family, preference, cx))
            .collect()
    }

    fn render_cards_section(cards: Vec<AnyElement>, empty: impl IntoElement) -> AnyElement {
        if cards.is_empty() {
            return empty.into_any_element();
        }
        h_flex()
            .w_full()
            .flex_wrap()
            .items_start()
            .gap_4()
            .children(cards)
            .into_any_element()
    }

    fn render_no_match(text: &'static str, cx: &Context<Self>) -> impl IntoElement {
        div()
            .text_sm()
            .text_color(cx.theme().muted_foreground)
            .child(text)
    }
}

impl Render for ThemePage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let preference = settings::snapshot().theme_preference;
        let query = self.query.read(cx).value().to_lowercase();
        let custom = self.render_cards(true, preference, &query, cx);
        let bundled = self.render_cards(false, preference, &query, cx);
        let custom_section = h_flex()
            .w_full()
            .flex_wrap()
            .items_start()
            .gap_4()
            .child(Self::render_create_custom())
            .children(custom);
        v_flex()
            .id("theme-settings-page")
            .size_full()
            .min_w_0()
            .min_h_0()
            .gap_4()
            .child(Self::render_header(preference, cx))
            .child(
                Input::new(&self.query)
                    .id("theme-search")
                    .small()
                    .aria_label("Search themes"),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(
                        v_flex()
                            .id("theme-cards")
                            .absolute()
                            .inset_0()
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll)
                            // Keep focus rings inside the scroll clip.
                            .px_1()
                            .pb_4()
                            .child(
                                Self::render_section_heading("Custom", cx).child(
                                    Button::new("import-theme")
                                        .small()
                                        .label("Import…")
                                        .on_click(|_, _, cx| actions::import_theme(cx)),
                                ),
                            )
                            .child(custom_section)
                            .child(Self::render_section_heading("Built-in", cx))
                            .child(Self::render_cards_section(
                                bundled,
                                Self::render_no_match("No themes match your search", cx),
                            )),
                    )
                    .vertical_scrollbar(&self.scroll),
            )
    }
}
