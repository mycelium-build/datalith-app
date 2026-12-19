//! The Fonts category: one specimen per role, at its real size and in the
//! edited variant's colors, above the role's font choice.
use gpui_kit::component::{
    ActiveTheme as _, Icon, IconName, Sizable as _, Theme, button::Button, h_flex,
    searchable_list::SearchableVec, select::Select, v_flex,
};
use gpui_kit::{
    AnyElement, App, Context, FontWeight, IntoElement, ParentElement, SharedString, Styled, Window,
    div,
};

use super::ThemeEditor;
use super::state::Choice;
use crate::app::{
    fonts::FontCatalog,
    settings::FontRole,
    themes::{self, ThemeLibrary, ThemeVariant},
};

fn specimen(role: FontRole, theme: &Theme, font: SharedString) -> AnyElement {
    match role {
        FontRole::Headings => div()
            .text_2xl()
            .font_weight(FontWeight::SEMIBOLD)
            .font_family(font)
            .child("A place for your ideas")
            .into_any_element(),
        FontRole::Reading => div()
            .text_base()
            .font_family(font)
            .child(
                "A quiet place to capture the details that matter. Follow the thread, \
                 then turn it into a plan.",
            )
            .into_any_element(),
        FontRole::Code => v_flex()
            .p_3()
            .rounded(theme.radius)
            .bg(theme.muted)
            .text_sm()
            .font_family(font)
            .font_features(datalith_ui::fonts::code_font_features())
            .child("let plan = build(\"Atlas\", 3);")
            .child(
                div()
                    .text_color(theme.muted_foreground)
                    .child("// Aa Bb Il1 O0 {} => 0123456789"),
            )
            .into_any_element(),
        FontRole::Interface => h_flex()
            .gap_3()
            .text_sm()
            .font_family(font)
            .child(
                div()
                    .px_3()
                    .py_1()
                    .rounded(theme.radius)
                    .bg(theme.secondary)
                    .text_color(theme.secondary_foreground)
                    .child("Open note"),
            )
            .child("Search notes")
            .child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child("Edited today"),
            )
            .into_any_element(),
    }
}

impl ThemeEditor {
    pub(super) fn render_fonts(&self, id: u64, cx: &Context<Self>) -> impl IntoElement {
        let document = cx
            .global::<ThemeLibrary>()
            .variant_by_id(id)
            .map(ThemeVariant::document);
        let catalog = cx.global::<FontCatalog>();
        v_flex()
            .w_full()
            .p_4()
            .gap_6()
            .children(self.controls.fonts.iter().map(|(role, state)| {
                let unavailable = document
                    .and_then(|document| document.font(role))
                    .filter(|name| !catalog.contains(name));
                v_flex()
                    .w_full()
                    .gap_2()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .child(role.label()),
                    )
                    .children(self.preview.as_ref().map(|appearance| {
                        let theme = appearance.theme();
                        let font = match role {
                            FontRole::Interface => appearance.fonts().interface(),
                            FontRole::Reading => appearance.fonts().reading(),
                            FontRole::Headings => appearance.fonts().headings(),
                            FontRole::Code => appearance.fonts().code(),
                        };
                        div()
                            .p_4()
                            .rounded(cx.theme().radius_lg)
                            .border_1()
                            .border_color(cx.theme().border)
                            .bg(theme.background)
                            .text_color(theme.foreground)
                            .child(specimen(role, theme, font.clone()))
                    }))
                    .child(
                        Select::new(state)
                            .small()
                            .w_full()
                            .search_placeholder("Search fonts")
                            .accessibility_label(role.label()),
                    )
                    .children(unavailable.map(|font| {
                        h_flex()
                            .gap_2()
                            .text_sm()
                            .text_color(cx.theme().muted_foreground)
                            .child(
                                Icon::new(IconName::TriangleAlert)
                                    .small()
                                    .text_color(cx.theme().warning),
                            )
                            .child(format!(
                                "{font} is unavailable; samples use the fallback font."
                            ))
                    }))
            }))
            .child(
                h_flex().child(
                    Button::new(("apply-family-fonts", id))
                        .small()
                        .label("Apply fonts to all variants")
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.apply_fonts_to_all(id, window, cx);
                        })),
                ),
            )
    }

    pub(super) fn apply_fonts_to_all(
        &mut self,
        from: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let result = cx.global_mut::<ThemeLibrary>().apply_fonts_to_all(from);
        let applied = result.is_ok();
        if applied {
            self.refresh_font_choices(from, window, cx);
        }
        self.handle_change(result, from, cx);
        if applied {
            self.refresh_variant_appearances(cx);
            themes::refresh_current(cx);
        }
    }

    pub(super) fn refresh_font_choices(
        &self,
        id: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(document) = cx
            .global::<ThemeLibrary>()
            .variant_by_id(id)
            .map(|variant| variant.document().clone())
        else {
            return;
        };
        for (role, state) in self.controls.fonts.iter() {
            state.update(cx, |state, cx| {
                state.set_items(
                    SearchableVec::new(font_choices(&document, role, cx)),
                    window,
                    cx,
                );
                state.set_selected_value(&document.font(role).map(SharedString::from), window, cx);
            });
        }
    }
}

pub(super) fn font_choices(
    document: &themes::ThemeDocument,
    role: FontRole,
    cx: &App,
) -> Vec<Choice<Option<SharedString>>> {
    let selected = document.font(role);
    let catalog = cx.global::<FontCatalog>();
    let mut default = document.clone();
    default.set_font(role, None);
    let resolved = catalog.resolve_roles(&default);
    let fallback = match role {
        FontRole::Interface => resolved.interface(),
        FontRole::Reading => resolved.reading(),
        FontRole::Headings => resolved.headings(),
        FontRole::Code => resolved.code(),
    };
    let mut choices = vec![Choice::new(None, format!("Default ({fallback})"))];
    choices.extend(
        catalog
            .families()
            .iter()
            .map(|family| Choice::new(Some(family.clone()), family.clone())),
    );
    if let Some(selected) = selected
        && !catalog.contains(selected)
    {
        choices.push(Choice::new(
            Some(SharedString::from(selected)),
            format!("{selected} (unavailable)"),
        ));
    }
    choices
}
