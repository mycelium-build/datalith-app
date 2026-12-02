//! The appearance pages: a theme chosen where its colors show, and a font
//! chosen where each family is drawn in itself.
use super::{Page, Workspace, group, section};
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

/// A preview of the sidebar and note using the variant's own colors.
fn miniature(config: &ThemeConfig, cx: &Context<Workspace>) -> gpui_kit::Div {
    let c = &config.colors;
    let bg = color(c.background.as_ref()).unwrap_or(cx.theme().background);
    let fg = color(c.foreground.as_ref()).unwrap_or(cx.theme().foreground);
    let accent = color(c.accent.as_ref())
        .or_else(|| color(c.primary.as_ref()))
        .unwrap_or(fg);
    let rail = color(c.sidebar.as_ref()).unwrap_or_else(|| bg.blend(fg.opacity(0.08)));
    let line = |width, tint| {
        div()
            .w(gpui_kit::relative(width))
            .h(px(3.))
            .rounded_sm()
            .bg(tint)
    };
    h_flex()
        .w_full()
        .h(px(54.))
        .overflow_hidden()
        .rounded(cx.theme().radius)
        .border_1()
        .border_color(fg.opacity(0.18))
        .bg(bg)
        .child(
            v_flex()
                .justify_center()
                .w(gpui_kit::relative(0.27))
                .h_full()
                .bg(rail)
                .px_1()
                .gap(px(4.))
                .child(line(0.8, fg.opacity(0.55)))
                .child(line(0.6, accent))
                .child(line(0.7, fg.opacity(0.45))),
        )
        .child(
            v_flex()
                .justify_center()
                .flex_1()
                .h_full()
                .px_2()
                .gap(px(4.))
                .child(line(0.54, fg))
                .child(line(0.90, fg.opacity(0.5)))
                .child(line(0.73, fg.opacity(0.5)))
                .child(line(0.42, accent)),
        )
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
        for set in p.themes() {
            let selected = p.theme == set.name.as_ref();
            let variant = selected.then_some(p.variant.as_deref()).flatten();
            let Some(config) = variant_of(set, variant, mode) else {
                continue;
            };
            let name = set.name.clone();
            let frame = if selected {
                cx.theme().primary
            } else {
                cx.theme().border
            };
            let card = v_flex()
                .id(SharedString::from(format!("theme:{name}")))
                .min_w_0()
                .p_2()
                .gap_1()
                .rounded(cx.theme().radius_lg)
                .border_1()
                .border_color(frame)
                .child(miniature(config, cx))
                .child(
                    h_flex()
                        .gap_1()
                        .child(div().min_w_0().flex_1().child(name.clone()))
                        .when(selected, |row| {
                            row.child(Icon::new(IconName::Check).size_4().text_color(frame))
                        }),
                )
                .on_click(cx.listener(move |s, _, w, cx| {
                    if s.preferences.theme != name.as_ref() {
                        s.preferences.theme = name.to_string();
                        s.preferences.variant = None;
                        s.preferences.apply_theme(w, cx);
                        s.save_preferences(cx);
                    }
                }));
            themes.push(card);
        }
        let current = p.themes().find(|s| s.name.as_ref() == p.theme);
        let variant = p
            .variant
            .as_deref()
            .map_or(AUTOMATIC, |v| short_variant(&p.theme, v));
        let mut options = Vec::new();
        if current.is_some_and(|set| set.themes.len() > 1) {
            options.push(
                super::value_row(
                    "theme-variant",
                    "Variant",
                    Some((variant.to_owned(), None)),
                    cx,
                )
                .on_click(cx.listener(|s, _, _, cx| s.show_variants(cx))),
            );
        }
        options.push(
            super::row("import-theme", "Import theme…", None, None, cx).on_click(cx.listener(
                |s, _, _, cx| {
                    if let Err(error) = crate::commands::pick_theme() {
                        s.message = Some(error.to_string());
                        cx.notify();
                    }
                },
            )),
        );
        v_flex()
            .pt_2()
            .child(group(options, cx))
            .child(section("Themes", cx))
            .child(
                div()
                    .grid()
                    .grid_cols(if self.shell.facts.width >= 720. { 4 } else { 2 })
                    .gap_2()
                    .children(themes),
            )
    }

    pub(in crate::workspace) fn set_variant(
        &mut self,
        variant: Option<String>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.preferences.variant != variant {
            self.preferences.variant = variant;
            self.preferences.apply_theme(w, cx);
            self.save_preferences(cx);
        }
    }

    fn show_variants(&mut self, cx: &mut Context<Self>) {
        use crate::workspace::sheet::{Open, Pick, Purpose, Row, Sheet};
        let p = &self.preferences;
        let Some(set) = p.themes().find(|set| set.name.as_ref() == p.theme) else {
            return;
        };
        let mut rows = vec![Row {
            label: AUTOMATIC.into(),
            checked: p.variant.is_none(),
            ..Row::default()
        }];
        let mut picks = vec![Pick::ThemeVariant(None)];
        for v in &set.themes {
            rows.push(Row {
                label: short_variant(&p.theme, &v.name).into(),
                checked: p.variant.as_deref() == Some(&v.name),
                ..Row::default()
            });
            picks.push(Pick::ThemeVariant(Some(v.name.to_string())));
        }
        let sheet = Sheet {
            title: Some("Variant".into()),
            sections: vec![rows],
            ..Sheet::default()
        };
        self.present_sheet(Open::new(Purpose::Variant, sheet, picks), cx);
    }

    pub(crate) fn import_theme(&mut self, json: anyhow::Result<String>, cx: &mut Context<Self>) {
        match json
            .and_then(|text| self.preferences.read_import(&text))
            .and_then(|theme| self.preferences.store_import(theme))
        {
            Ok(()) => {
                self.show_toast("Theme imported".into(), None, cx);
                cx.notify();
            }
            Err(error) => {
                self.message = Some(format!("Could not import theme. {error}"));
                cx.notify();
            }
        }
    }

    /// The family chosen for `role` in the current theme, if any.
    fn chosen_font(&self, role: &str, cx: &Context<Self>) -> Option<String> {
        self.preferences
            .fonts
            .get(cx.theme().theme_name().as_str())
            .and_then(|m| m.get(role))
            .filter(|name| cx.global::<super::FontCatalog>().usable(name))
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
            .families()
            .len()
            .saturating_add(1);
        let list = gpui_kit::uniform_list(
            SharedString::from(format!("fonts-{role}")),
            count,
            cx.processor(move |s, range: std::ops::Range<usize>, _, cx| {
                let chosen = s.chosen_font(role, cx);
                let families = cx.global::<super::FontCatalog>().families();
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
    use super::super::THEMES;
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
