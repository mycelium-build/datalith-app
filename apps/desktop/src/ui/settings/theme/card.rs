use gpui_kit::component::{
    ActiveTheme as _, Icon, IconName, Selectable as _, Sizable as _, Theme,
    button::{Button, ButtonVariants as _},
    h_flex,
    menu::{DropdownMenu as _, PopupMenuItem},
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, Context, FontWeight, Hsla, InteractiveElement as _, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement as _, Styled as _, div, px, rems,
};

use super::{ThemePage, actions, kind_name};
use crate::app::{
    settings::{ThemeKind, ThemePreference},
    themes::{ResolvedAppearance, ThemeFamily, ThemeLibrary, ThemeVariant},
};
use crate::ui::{icons::DatalithIcon, themes as ui_themes};

const CARD_WIDTH: f32 = 16.5;
const PREVIEW_HEIGHT: f32 = 6.5;
const CARD_HEIGHT: f32 = 11.75;

/// Whether the appearance mode offers this variant: System offers both kinds.
fn offered(preference: ThemePreference, variant: &ThemeVariant) -> bool {
    match preference {
        ThemePreference::System => true,
        ThemePreference::Light => !variant.mode().is_dark(),
        ThemePreference::Dark => variant.mode().is_dark(),
    }
}

/// A variant's short name in its family: its suffix, or its mode for a single-variant family.
fn variant_label(family: &ThemeFamily, variant: &ThemeVariant) -> SharedString {
    family
        .suffix(variant.id())
        .filter(|suffix| !suffix.is_empty())
        .map_or_else(
            || {
                if variant.mode().is_dark() {
                    "Dark".into()
                } else {
                    "Light".into()
                }
            },
            |suffix| suffix.to_owned().into(),
        )
}

impl ThemePage {
    pub(super) fn render_card(
        &self,
        family: &ThemeFamily,
        preference: ThemePreference,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let variants: Vec<_> = family
            .variants()
            .iter()
            .filter(|variant| offered(preference, variant))
            .collect();
        let shown = self.shown_variant(family, &variants, cx)?;
        let id = family.id();
        let name = family.name().to_owned();
        let count = if variants.len() == family.variants().len() {
            format!("{} variants", family.variants().len())
        } else {
            format!("{} / {} variants", variants.len(), family.variants().len())
        };
        Some(
            v_flex()
                .id(("theme-family", id))
                .w(rems(CARD_WIDTH))
                .h(rems(CARD_HEIGHT))
                .p_2()
                .gap_2()
                .rounded_lg()
                .border_1()
                .border_color(cx.theme().border)
                .bg(cx.theme().background)
                .children(self.render_preview(family, shown, cx))
                .child(
                    h_flex()
                        .justify_between()
                        .gap_2()
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .text_sm()
                                .font_weight(FontWeight::MEDIUM)
                                .child(name.clone()),
                        )
                        .child(
                            div()
                                .flex_none()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(count),
                        ),
                )
                .child(
                    h_flex()
                        .items_start()
                        .gap_1()
                        .child(h_flex().flex_1().min_w_0().flex_wrap().gap_1().children(
                            variants.iter().map(|variant| {
                                let variant_id = variant.id();
                                let label = variant_label(family, variant);
                                let active = variant_id == shown.id();
                                Button::new(("theme-variant", variant_id))
                                    .xsmall()
                                    .ghost()
                                    .selected(active)
                                    .when(active, |button| button.text_color(cx.theme().primary))
                                    .label(label.clone())
                                    .accessibility_label(format!("Preview {label}"))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.shown.insert(id, variant_id);
                                        cx.notify();
                                    }))
                            }),
                        ))
                        .child(Self::render_family_action(family, &name)),
                )
                .into_any_element(),
        )
    }

    /// A miniature window drawn in the variant's own colors and fonts. Clicking it
    /// makes the variant the current theme of its kind.
    fn render_preview(
        &self,
        family: &ThemeFamily,
        variant: &ThemeVariant,
        cx: &Context<Self>,
    ) -> Option<impl IntoElement> {
        let appearance = self.appearance(variant.id(), cx)?;
        let id = variant.id();
        let kind = ThemeKind::from(variant.mode());
        let current = cx.global::<ThemeLibrary>().current(kind) == variant.name();
        let label = variant_label(family, variant);
        let group: SharedString = format!("theme-preview-{id}").into();
        let ring = cx.theme().ring;
        Some(
            div()
                .id(("theme-preview", id))
                .group(group.clone())
                .relative()
                .p(px(2.))
                .rounded_lg()
                .border_2()
                .border_color(if current {
                    cx.theme().primary
                } else {
                    gpui_kit::transparent_black()
                })
                .cursor_pointer()
                .tab_index(0)
                .focus_visible(move |style| style.border_color(ring))
                .role(gpui_kit::Role::RadioButton)
                .aria_toggled(if current {
                    gpui_kit::accesskit::Toggled::True
                } else {
                    gpui_kit::accesskit::Toggled::False
                })
                .aria_label(if current {
                    format!("{}, current {} theme", variant.name(), kind_name(kind))
                } else {
                    format!("Use {} as the {} theme", variant.name(), kind_name(kind))
                })
                .on_click(move |_, _, cx| {
                    if !current {
                        ui_themes::set_current(id, kind, cx);
                    }
                })
                .child(miniature(&appearance))
                .child(if current {
                    h_flex()
                        .absolute()
                        .top_2()
                        .right_2()
                        .gap_1()
                        .px_1p5()
                        .rounded_md()
                        .bg(cx.theme().primary)
                        .text_color(cx.theme().primary_foreground)
                        .text_xs()
                        .child(Icon::new(IconName::Check).xsmall())
                        .child(if kind == ThemeKind::Dark {
                            "Dark"
                        } else {
                            "Light"
                        })
                        .into_any_element()
                } else {
                    div()
                        .absolute()
                        .inset(px(2.))
                        .rounded_md()
                        .flex()
                        .items_center()
                        .justify_center()
                        .px_2()
                        .text_xs()
                        .text_center()
                        .bg(cx.theme().background.opacity(0.85))
                        .text_color(cx.theme().foreground)
                        .opacity(0.)
                        .group_hover(group, |style| style.opacity(1.))
                        .child(format!("Use {label} as {} theme", kind_name(kind)))
                        .into_any_element()
                }),
        )
    }

    fn render_family_action(family: &ThemeFamily, name: &str) -> AnyElement {
        let id = family.id();
        if !family.is_custom() {
            return Button::new(("customize-theme", id))
                .xsmall()
                .ghost()
                .icon(Icon::new(DatalithIcon::Pen))
                .tooltip("Customize")
                .accessibility_label(format!("Customize {name}"))
                .on_click(move |_, window, cx| actions::customize_bundled(id, window, cx))
                .into_any_element();
        }
        Button::new(("theme-actions", id))
            .xsmall()
            .ghost()
            .icon(IconName::Ellipsis)
            .tooltip("Actions")
            .accessibility_label(format!("Actions for {name}"))
            .dropdown_menu(move |menu, _, _| {
                menu.item(
                    PopupMenuItem::new("Customize")
                        .on_click(move |_, window, cx| actions::open_editor(id, window, cx)),
                )
                .item(
                    PopupMenuItem::new("Export")
                        .on_click(move |_, _, cx| actions::export_family(id, cx)),
                )
                .separator()
                .item(
                    PopupMenuItem::element(|_, cx| {
                        div().text_color(cx.theme().danger).child("Delete")
                    })
                    .on_click(move |_, window, cx| actions::delete_family(id, window, cx)),
                )
            })
            .into_any_element()
    }

    pub(super) fn render_create_custom() -> impl IntoElement {
        Button::new("create-theme")
            .outline()
            .w(rems(CARD_WIDTH))
            .h(rems(CARD_HEIGHT))
            .border_dashed()
            .child(
                v_flex()
                    .items_center()
                    .justify_center()
                    .gap_2()
                    .child(Icon::new(IconName::Plus))
                    .child("Create a theme"),
            )
            .on_click(|_, window, cx| actions::create_theme(window, cx))
    }
}

/// A miniature Datalith window: title bar, sidebar with a selected row, and a
/// note in the variant's headings, reading and code fonts.
fn miniature(appearance: &ResolvedAppearance) -> impl IntoElement {
    let theme: &Theme = appearance.theme();
    let dot = |color: Hsla| div().size(px(5.)).rounded_full().bg(color);
    let bar = |color: Hsla, width: f32| {
        div()
            .h(px(4.))
            .w(gpui_kit::relative(width))
            .rounded_sm()
            .bg(color)
    };
    v_flex()
        .w_full()
        .h(rems(PREVIEW_HEIGHT))
        .overflow_hidden()
        .rounded_md()
        .border_1()
        .border_color(theme.border)
        .bg(theme.background)
        .text_color(theme.foreground)
        .text_xs()
        .child(
            div()
                .h(px(8.))
                .flex_none()
                .bg(theme.title_bar)
                .border_b_1()
                .border_color(theme.title_bar_border),
        )
        .child(
            h_flex()
                .flex_1()
                .min_h_0()
                .items_stretch()
                .child(
                    v_flex()
                        .w(gpui_kit::relative(0.24))
                        .flex_none()
                        .gap_1()
                        .px_1()
                        .py_1p5()
                        .bg(theme.sidebar)
                        .border_r_1()
                        .border_color(theme.sidebar_border)
                        .child(div().h(px(6.)).rounded_sm().bg(theme.sidebar_accent))
                        .child(bar(theme.sidebar_border, 0.7))
                        .child(bar(theme.sidebar_border, 0.55)),
                )
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap_0p5()
                        .px_2()
                        .py_1p5()
                        .child(
                            div()
                                .truncate()
                                .text_sm()
                                .font_weight(FontWeight::MEDIUM)
                                .font_family(appearance.fonts().headings().clone())
                                .child("Field notes"),
                        )
                        .child(
                            div()
                                .truncate()
                                .text_color(theme.muted_foreground)
                                .font_family(appearance.fonts().reading().clone())
                                .child("Follow the thread…"),
                        )
                        .child(
                            div().flex().child(
                                div()
                                    .px_1()
                                    .rounded_sm()
                                    .bg(theme.muted)
                                    .font_family(appearance.fonts().code().clone())
                                    .font_features(datalith_ui::fonts::code_font_features())
                                    .child("build()"),
                            ),
                        )
                        .child(
                            h_flex()
                                .gap_1()
                                .child(
                                    div()
                                        .px_1p5()
                                        .rounded_sm()
                                        .bg(theme.primary)
                                        .text_color(theme.primary_foreground)
                                        .font_family(appearance.fonts().interface().clone())
                                        .child("Open"),
                                )
                                .child(div().text_color(theme.link).underline().child("Atlas"))
                                .child(dot(theme.success))
                                .child(dot(theme.warning))
                                .child(dot(theme.danger)),
                        ),
                ),
        )
}
