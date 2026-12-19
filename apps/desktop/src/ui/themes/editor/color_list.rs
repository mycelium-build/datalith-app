use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, IconName, Sizable as _,
    button::{Button, ButtonVariants as _},
    checkbox::Checkbox,
    color_picker::ColorPicker,
    h_flex,
    input::Input,
    scroll::ScrollableElement as _,
    select::Select,
    tooltip::Tooltip,
    try_parse_color, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, Context, FontWeight, InteractiveElement as _, IntoElement, ParentElement, Rems,
    StatefulInteractiveElement as _, Styled, canvas, div, list, rems,
};

use super::state::{Category, ColorRow, PropertyRow};
use super::{ThemeEditor, colors};

pub(super) const COLOR_ROW_HEIGHT: Rems = rems(2.25);

impl ThemeEditor {
    fn render_color_value(
        id: u64,
        token: &str,
        label: &str,
        row: &ColorRow,
        active: bool,
        cx: &Context<Self>,
    ) -> AnyElement {
        let value = if row.display.is_empty() {
            "Not set".to_owned()
        } else {
            row.display.clone()
        };
        if let Some(controls) = row.controls.as_ref().filter(|_| active) {
            return ColorPicker::new(&controls.picker)
                .small()
                .w_32()
                .label(value)
                .accessibility_label(format!("Pick {label} color"))
                .into_any_element();
        }
        Button::new(format!("color-value-{id}-{token}"))
            .small()
            .ghost()
            .w_32()
            .justify_start()
            .tooltip(format!("Choose {label} color…"))
            .accessibility_label(format!("Edit {label} color"))
            .child(
                h_flex()
                    .w_full()
                    .gap_2()
                    .child(
                        div()
                            .size_4()
                            .flex_none()
                            .rounded_sm()
                            .border_1()
                            .border_color(cx.theme().border)
                            .when_some(try_parse_color(&row.display).ok(), |swatch, color| {
                                swatch.bg(color)
                            }),
                    )
                    .child(div().min_w_0().truncate().child(value)),
            )
            .on_click(cx.listener({
                let token = token.to_owned();
                move |this, _, window, cx| this.edit_color(id, &token, window, cx)
            }))
            .into_any_element()
    }

    pub(super) fn render_color_reset(
        id: u64,
        token: &str,
        label: &str,
        row: &ColorRow,
        cx: &Context<Self>,
    ) -> Button {
        Button::new(format!("reset-color-{id}-{token}"))
            .small()
            .ghost()
            .icon(IconName::Undo)
            .tooltip("Use automatic color")
            .accessibility_label(format!("Reset {label} to automatic"))
            .disabled(row.valid.is_none())
            .on_click(cx.listener({
                let token = token.to_owned();
                move |this, _, window, cx| this.reset_color(id, &token, window, cx)
            }))
    }

    /// One line per token: label, value, origin and reset; the description
    /// is in the label's tooltip.
    pub(super) fn render_color_row(&self, id: u64, token: &str, cx: &Context<Self>) -> AnyElement {
        let Some(row) = self.controls.colors.get(token) else {
            return div().into_any_element();
        };
        let label = colors::color_label(token);
        let all_colors = self.category == Category::AllColors;
        let origin = colors::origin(
            self.preview
                .as_ref()
                .is_some_and(|appearance| appearance.color_is_defined(token)),
        );
        let description = if all_colors {
            colors::description(token)
        } else {
            colors::essential(token).map_or("", |(_, _, description, _)| description)
        };
        h_flex()
            .id(format!("theme-token-{id}-{token}"))
            .w_full()
            .gap_3()
            .px_4()
            .py_1()
            .child(
                h_flex()
                    .id(format!("theme-token-name-{id}-{token}"))
                    .flex_1()
                    .min_w_0()
                    .gap_2()
                    .child(div().min_w_0().truncate().text_sm().child(label.clone()))
                    .when(all_colors, |name| {
                        name.child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(token.to_owned()),
                        )
                    })
                    .when(!description.is_empty(), |name| {
                        name.tooltip(move |window, cx| Tooltip::new(description).build(window, cx))
                    }),
            )
            .child(Self::render_color_value(
                id,
                token,
                &label,
                row,
                self.is_active_color(token),
                cx,
            ))
            .child(
                div()
                    .w_8()
                    .flex_none()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(origin.short_label()),
            )
            .child(Self::render_color_reset(id, token, &label, row, cx))
            .into_any_element()
    }

    fn render_color_group_heading(id: u64, group: &str, cx: &Context<Self>) -> AnyElement {
        div()
            .id(format!("theme-color-group-{id}-{group}"))
            .w_full()
            .px_4()
            .pt_3()
            .pb_1()
            .text_sm()
            .font_weight(FontWeight::MEDIUM)
            .text_color(cx.theme().muted_foreground)
            .child(group.to_owned())
            .into_any_element()
    }

    fn render_color_origin_filter(
        origin: colors::ColorOrigin,
        selected: bool,
        cx: &Context<Self>,
    ) -> AnyElement {
        Checkbox::new(format!("color-origin-{}", origin.id()))
            .small()
            .checked(selected)
            .label(origin.label())
            .on_click(cx.listener(move |this, checked, _, cx| {
                this.set_color_origin(origin, *checked, cx);
            }))
            .into_any_element()
    }

    pub(super) fn render_color_header(
        &self,
        visible_color_count: usize,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let total = self.controls.colors.len();
        let all_groups = self.category.all_groups();
        let filtered = !self.color_query.read(cx).value().is_empty()
            || self
                .color_group
                .read(cx)
                .selected_value()
                .is_some_and(|group| group.as_str() != all_groups)
            || !self.color_origins.all_selected();
        v_flex()
            .w_full()
            .flex_none()
            .p_4()
            .gap_2()
            .child(
                h_flex()
                    .gap_2()
                    .child(div().flex_1().text_sm().child(format!(
                        "All theme colors · {visible_color_count} / {total}"
                    )))
                    .when(filtered, |row| {
                        row.child(
                            Button::new("clear-color-filters")
                                .small()
                                .ghost()
                                .label("Clear filters")
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.reset_color_filters(window, cx);
                                    cx.notify();
                                })),
                        )
                    }),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child("All color tokens in the theme schema"),
            )
            .child(self.render_color_filters(cx))
    }

    fn render_color_filters(&self, cx: &Context<Self>) -> impl IntoElement {
        v_flex()
            .gap_1()
            .child(
                h_flex()
                    .w_full()
                    .gap_2()
                    .child(
                        div().w(rems(12.)).flex_none().child(
                            Select::new(&self.color_group)
                                .small()
                                .w_full()
                                .accessibility_label("Component family"),
                        ),
                    )
                    .child(
                        div().flex_1().min_w_0().child(
                            Input::new(&self.color_query)
                                .id("theme-color-search")
                                .small()
                                .w_full()
                                .aria_label("Search all colors"),
                        ),
                    ),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child("Color origin"),
            )
            .child(h_flex().w_full().gap_4().flex_wrap().children(
                colors::ColorOrigin::ALL.into_iter().map(|origin| {
                    Self::render_color_origin_filter(
                        origin,
                        self.color_origins.includes(origin),
                        cx,
                    )
                }),
            ))
    }

    pub(super) fn render_color_list(&self, cx: &Context<Self>) -> impl IntoElement {
        let id = self.edited;
        let editor = cx.entity();
        let color_list = self.color_list.clone();
        let measured_width = color_list.viewport_bounds().size.width;
        let row_height = COLOR_ROW_HEIGHT.to_pixels(self.rem_size);
        div()
            .id("theme-controls-scroll")
            .relative()
            .flex_1()
            .min_h_0()
            .child(
                list(self.color_list.clone(), move |ix, _, cx| {
                    editor.update(cx, |editor, cx| {
                        editor.property_rows.get(ix).map_or_else(
                            || div().into_any_element(),
                            |row| match row {
                                PropertyRow::GroupHeading(group) => {
                                    Self::render_color_group_heading(id, group, cx)
                                }
                                PropertyRow::Color(token) => editor.render_color_row(id, token, cx),
                            },
                        )
                    })
                })
                .size_full(),
            )
            .child(
                canvas(
                    move |_, _, _| {
                        // GPUI clears all height hints on the first layout
                        // and width changes. Restore off-screen estimates
                        // after it measures the viewport, without resetting
                        // the scroll anchor or rendering the entire list.
                        if color_list.viewport_bounds().size.width != measured_width {
                            color_list.with_uniform_item_height(row_height);
                        }
                    },
                    |_, (), _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .vertical_scrollbar(&self.color_list)
    }
}
