//! The appearance pages: a theme chosen where its colors show, and a font
//! chosen where each family is drawn in itself.
use super::{Page, THEMES, Workspace, group, section};
use gpui_kit::component::{
    ActiveTheme as _, Icon, IconName, ThemeConfig, ThemeMode, h_flex, list::ListItem,
    theme::ThemeSet, try_parse_color, v_flex,
};
use gpui_kit::{
    AnyElement, Context, Hsla, IntoElement, ParentElement, SharedString, Styled, Window, div,
    prelude::*, px,
};

/// The roles a font can be chosen for, in the order the Fonts page lists them.
pub(super) const ROLES: [&str; 4] = ["Interface", "Reading", "Headings", "Code"];
/// What a role uses when no family is chosen for it.
const DEFAULT_FONT: &str = "Default";
/// The variant that follows the system's light or dark appearance.
const AUTOMATIC: &str = "Automatic";

/// The name a variant shows under its theme: "Mocha" for "Catppuccin Mocha".
fn short_variant<'a>(set: &str, variant: &'a str) -> &'a str {
    variant
        .strip_prefix(set)
        .map(str::trim_start)
        .filter(|rest| !rest.is_empty())
        .unwrap_or(variant)
}

/// The variant of `set` named `variant`, or the one of the system's appearance.
fn variant_of<'a>(
    set: &'a ThemeSet,
    variant: Option<&str>,
    mode: ThemeMode,
) -> Option<&'a ThemeConfig> {
    set.themes
        .iter()
        .find(|v| Some(v.name.as_ref()) == variant)
        .or_else(|| set.themes.iter().find(|v| v.mode == mode))
        .or_else(|| set.themes.first())
}

fn color(value: Option<&SharedString>) -> Option<Hsla> {
    value.and_then(|v| try_parse_color(v).ok())
}

/// A small card in a variant's own colors: its background, its text and its accent.
fn swatch(config: &ThemeConfig, cx: &Context<Workspace>) -> gpui_kit::Div {
    let colors = &config.colors;
    let background = color(colors.background.as_ref()).unwrap_or(cx.theme().background);
    let foreground = color(colors.foreground.as_ref()).unwrap_or(cx.theme().foreground);
    let accent = color(colors.primary.as_ref())
        .or_else(|| color(colors.accent.as_ref()))
        .unwrap_or(cx.theme().primary);
    h_flex()
        .flex_none()
        .w(px(28.))
        .h(px(28.))
        .rounded(px(7.))
        .border_1()
        .border_color(cx.theme().border)
        .bg(background)
        .justify_center()
        .gap(px(3.))
        .child(div().w(px(6.)).h(px(14.)).rounded(px(2.)).bg(foreground))
        .child(div().w(px(6.)).h(px(14.)).rounded(px(2.)).bg(accent))
}

/// A row of a choice list: a leading preview, the name, and a check on the chosen one.
/// A name wraps at large text, unless `one_line`: rows of a virtual list share one height.
fn choice_row(
    id: impl Into<gpui_kit::ElementId>,
    leading: Option<AnyElement>,
    label: impl Into<SharedString>,
    selected: bool,
    one_line: bool,
    cx: &Context<Workspace>,
) -> ListItem {
    let label = label.into();
    let spoken: SharedString = if selected {
        format!("{label}, selected").into()
    } else {
        label.clone()
    };
    ListItem::new(id)
        .min_h(px(48.))
        .px(px(12.))
        .accessibility_label(spoken)
        .child(
            h_flex()
                .w_full()
                .gap(px(12.))
                .children(leading)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .when(one_line, gpui_kit::Styled::truncate)
                        .when(!one_line, gpui_kit::Styled::whitespace_normal)
                        .child(label),
                )
                .when(selected, |row| {
                    row.child(
                        Icon::new(IconName::Check)
                            .size(super::icon_size(cx))
                            .text_color(cx.theme().primary),
                    )
                }),
        )
}

impl Workspace {
    /// What the Theme row of Settings shows: the theme, or its chosen variant.
    pub(super) fn theme_summary(&self) -> String {
        let p = &self.preferences;
        p.variant.as_deref().map_or_else(
            || p.theme.clone(),
            |v| format!("{} {}", p.theme, short_variant(&p.theme, v)),
        )
    }

    /// Every theme, then the variants of the chosen one. A tap applies it at
    /// once, so the page itself is the preview.
    pub(super) fn theme_page(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let mode = super::system_mode(cx.window_appearance());
        let p = &self.preferences;
        let mut themes = Vec::new();
        for set in THEMES.iter() {
            let name = set.name.to_string();
            // A theme shows its light and its dark side, where it has both.
            let light = set.themes.iter().find(|v| v.mode == ThemeMode::Light);
            let dark = set.themes.iter().find(|v| v.mode == ThemeMode::Dark);
            // Two places, filled or not, keep the names in one column.
            let slot = |config: Option<&ThemeConfig>| {
                config.map_or_else(
                    || div().flex_none().w(px(28.)).into_any_element(),
                    |v| swatch(v, cx).into_any_element(),
                )
            };
            let preview = h_flex().gap(px(4.)).child(slot(light)).child(slot(dark));
            let chosen = name.clone();
            themes.push(
                choice_row(
                    SharedString::from(format!("theme:{name}")),
                    Some(preview.into_any_element()),
                    name.clone(),
                    p.theme == name,
                    false,
                    cx,
                )
                .on_click(cx.listener(move |s, _, w, cx| {
                    if s.preferences.theme != chosen || s.preferences.variant.is_some() {
                        s.preferences.theme.clone_from(&chosen);
                        s.preferences.variant = None;
                        s.preferences.apply_theme(w, cx);
                        s.save_preferences(cx);
                    }
                })),
            );
        }
        let mut variants = Vec::new();
        if let Some(set) = THEMES.iter().find(|s| s.name.as_ref() == p.theme)
            && set.themes.len() > 1
        {
            let system = variant_of(set, None, mode);
            variants.push(
                choice_row(
                    "variant:automatic",
                    system.map(|v| swatch(v, cx).into_any_element()),
                    AUTOMATIC,
                    p.variant.is_none(),
                    false,
                    cx,
                )
                .on_click(cx.listener(|s, _, w, cx| {
                    if s.preferences.variant.take().is_some() {
                        s.preferences.apply_theme(w, cx);
                        s.save_preferences(cx);
                    }
                })),
            );
            for config in &set.themes {
                let name = config.name.to_string();
                let chosen = name.clone();
                variants.push(
                    choice_row(
                        SharedString::from(format!("variant:{name}")),
                        Some(swatch(config, cx).into_any_element()),
                        short_variant(&p.theme, &name).to_owned(),
                        p.variant.as_deref() == Some(name.as_str()),
                        false,
                        cx,
                    )
                    .on_click(cx.listener(move |s, _, w, cx| {
                        if s.preferences.variant.as_deref() != Some(chosen.as_str()) {
                            s.preferences.variant = Some(chosen.clone());
                            s.preferences.apply_theme(w, cx);
                            s.save_preferences(cx);
                        }
                    })),
                );
            }
        }
        v_flex()
            .when(!variants.is_empty(), |page| {
                page.child(section("Variant", cx))
                    .child(group(variants, cx))
            })
            .child(section("Themes", cx))
            .child(group(themes, cx))
    }

    /// The family chosen for `role` in the current theme, if any.
    fn chosen_font(&self, role: &str, cx: &Context<Self>) -> Option<String> {
        self.preferences
            .fonts
            .get(cx.theme().theme_name().as_str())
            .and_then(|m| m.get(role))
            .cloned()
    }

    /// One row per role, its family written in that family.
    pub(super) fn fonts_page(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let resolved = cx.global::<datalith_ui::fonts::ResolvedFonts>();
        let mut rows = Vec::new();
        for role in ROLES {
            let family = match role {
                "Interface" => resolved.interface.clone(),
                "Reading" => resolved.reading.clone(),
                "Headings" => resolved.headings.clone(),
                _ => resolved.code.clone(),
            };
            let value = self
                .chosen_font(role, cx)
                .unwrap_or_else(|| DEFAULT_FONT.into());
            rows.push(
                super::value_row(role, role, Some((value, Some(family))), cx)
                    .on_click(cx.listener(move |s, _, w, cx| s.open_page(Page::Font(role), w, cx))),
            );
        }
        v_flex().pt(px(12.)).child(group(rows, cx))
    }

    /// Every installed family for `role`, each drawn in itself. The list is
    /// long, so only the rows on screen are built.
    pub(super) fn font_list(role: &'static str, cx: &Context<Self>) -> AnyElement {
        let count = cx
            .global::<super::FontCatalog>()
            .families
            .len()
            .saturating_add(1);
        let list = gpui_kit::uniform_list(
            SharedString::from(format!("fonts-{role}")),
            count,
            cx.processor(move |s, range: std::ops::Range<usize>, _, cx| {
                let chosen = s.chosen_font(role, cx);
                let families = &cx.global::<super::FontCatalog>().families;
                range
                    .map(|ix| {
                        let family = ix.checked_sub(1).and_then(|i| families.get(i)).cloned();
                        let selected = family == chosen;
                        let label = family.clone().unwrap_or_else(|| DEFAULT_FONT.into());
                        choice_row(("font", ix), None, label, selected, true, cx)
                            .w_full()
                            .when_some(family.clone(), Styled::font_family)
                            .border_b_1()
                            .border_color(cx.theme().border)
                            .on_click(cx.listener(move |s, _, w, cx| {
                                s.choose_font(role, family.clone(), w, cx);
                            }))
                    })
                    .collect()
            }),
        )
        .size_full();
        v_flex()
            .id("mobile-page")
            .size_full()
            .min_h_0()
            .px(px(12.))
            .pt(px(8.))
            .child(list)
            .into_any_element()
    }

    fn choose_font(
        &mut self,
        role: &str,
        family: Option<String>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let map = self
            .preferences
            .fonts
            .entry(cx.theme().theme_name().to_string())
            .or_default();
        match family {
            Some(family) => map.insert(role.into(), family),
            None => map.remove(role),
        };
        self.preferences.apply_theme(w, cx);
        self.save_preferences(cx);
        // One tap chooses: back to the roles, the new family written in itself.
        self.back(w, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_variant_drops_its_theme_name_only_when_something_is_left() {
        assert_eq!(short_variant("Catppuccin", "Catppuccin Mocha"), "Mocha");
        assert_eq!(short_variant("Datalith", "Datalith Dark"), "Dark");
        assert_eq!(short_variant("Ayu", "Ayu"), "Ayu");
        assert_eq!(short_variant("Matrix", "Green screen"), "Green screen");
    }

    #[test]
    fn every_bundled_variant_has_a_swatch_color() {
        for set in THEMES.iter() {
            for config in &set.themes {
                assert!(
                    color(config.colors.background.as_ref()).is_some(),
                    "{} has no background",
                    config.name
                );
            }
        }
    }

    #[test]
    fn a_named_variant_wins_over_the_system_appearance() {
        for set in THEMES.iter() {
            for config in &set.themes {
                let found = variant_of(set, Some(config.name.as_ref()), ThemeMode::Light);
                assert_eq!(found.map(|v| v.name.as_ref()), Some(config.name.as_ref()));
            }
        }
    }
}
