use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::EditorState;
use gpui_kit::component::{ActiveTheme, Disableable};
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, Entity, FontWeight, InteractiveElement, IntoElement,
    ParentElement, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder as _,
    px,
};

use conv::{ConvUtil, UnwrapOrInf};

use crate::handler::{FileHandler, FileHandlerEvent};
use datalith_core::markdown::{Frontmatter, FrontmatterValue, source};

use super::constants::{
    MD_FRONTMATTER_FONT_SCALE, MD_FRONTMATTER_PADDING, MD_FRONTMATTER_RADIUS, MD_LINE_HEIGHT,
};

pub(super) fn render_frontmatter(
    frontmatter: &Frontmatter,
    base_font_size: f32,
    margin_top: f32,
    handler: &Entity<FileHandler>,
    input: Option<&Entity<EditorState>>,
    cx: &App,
) -> AnyElement {
    let handler = handler.clone();
    let max_key_len = frontmatter
        .properties
        .iter()
        .map(|property| property.key.len())
        .max()
        .unwrap_or(0);
    // On a phone the properties are read at arm's length: near body size, one
    // spaced row each, with the value in the main text color.
    let touch = cfg!(any(target_os = "ios", target_os = "android"));
    let font_size = base_font_size
        * if touch {
            0.9
        } else {
            MD_FRONTMATTER_FONT_SCALE
        };
    let line_h = px(font_size * MD_LINE_HEIGHT);
    let (key_color, key_weight, value_color) = if touch {
        (
            cx.theme().muted_foreground,
            FontWeight::NORMAL,
            cx.theme().foreground,
        )
    } else {
        (
            cx.theme().foreground,
            FontWeight::BOLD,
            cx.theme().muted_foreground,
        )
    };
    let key_width = px(font_size * max_key_len.approx_as::<f32>().unwrap_or_inf() * 0.6);
    let stacked = touch && crate::touch::accessibility_text(cx);
    let mut rows: Vec<AnyElement> = Vec::new();

    if let Some(error) = &frontmatter.error {
        rows.push(
            div()
                .border_1()
                .border_color(cx.theme().danger)
                .bg(cx.theme().danger.opacity(0.08))
                .text_color(cx.theme().danger)
                .rounded(px(4.0))
                .p_2()
                .text_size(px(font_size))
                .child(error.clone())
                .into_any_element(),
        );
    }

    for (property_index, property) in frontmatter.properties.iter().enumerate() {
        // A single true or false is flipped where it is read.
        let flip = input
            .filter(|_| property.values.len() == 1)
            .map(|input| (input.clone(), property.key.clone()));
        let values = render_values(
            property_index,
            &property.values,
            &handler,
            flip.as_ref(),
            cx,
        );

        rows.push(
            div()
                .flex()
                .items_start()
                .gap_1()
                .when(touch, |row| row.py(px(3.)))
                // At accessibility text sizes a key and its value no longer
                // fit side by side: the value goes under its key.
                .when(stacked, gpui_kit::Styled::flex_col)
                .child(
                    div()
                        .when(!stacked, |key| key.w(key_width))
                        .flex_shrink_0()
                        .text_size(px(font_size))
                        .line_height(line_h)
                        .text_color(key_color)
                        .font_weight(key_weight)
                        .child(property.key.clone()),
                )
                .child(
                    div()
                        .flex_1()
                        .when(!stacked, gpui_kit::Styled::ml_2)
                        .flex()
                        .flex_col()
                        .text_size(px(font_size))
                        .line_height(line_h)
                        .text_color(value_color)
                        .children(values),
                )
                .into_any_element(),
        );
    }

    div()
        .bg(cx.theme().muted)
        .rounded(px(MD_FRONTMATTER_RADIUS))
        .p(px(MD_FRONTMATTER_PADDING))
        .mt(px(margin_top))
        .children(rows)
        .into_any_element()
}

fn render_values(
    property_index: usize,
    property_values: &[FrontmatterValue],
    handler: &Entity<FileHandler>,
    flip: Option<&(Entity<EditorState>, String)>,
    cx: &App,
) -> Vec<AnyElement> {
    let mut values: Vec<AnyElement> = Vec::new();
    for (value_index, value) in property_values.iter().enumerate() {
        let id = u64::try_from(property_index)
            .unwrap_or_default()
            .saturating_mul(1000)
            .saturating_add(u64::try_from(value_index).unwrap_or_default());
        let element = match value {
            FrontmatterValue::Boolean(value) => {
                Checkbox::new(ElementId::NamedInteger("frontmatter-bool".into(), id))
                    .checked(*value)
                    .disabled(flip.is_none())
                    .tab_stop(false)
                    .when_some(flip.cloned(), |checkbox, (input, key)| {
                        checkbox
                            .on_click(move |_, window, cx| flip_property(&input, &key, window, cx))
                    })
                    .into_any_element()
            }
            FrontmatterValue::Link { label, target } => {
                render_link(label, target, id, handler.clone(), cx)
            }
            FrontmatterValue::Text(value) => div().child(value.clone()).into_any_element(),
        };
        values.push(element);
    }
    values
}

/// Flips the boolean property `key` in the note's text.
fn flip_property(input: &Entity<EditorState>, key: &str, window: &mut Window, cx: &mut App) {
    // The tap flips the property; it does not also edit the note.
    cx.stop_propagation();
    input.update(cx, |state, cx| {
        let text = state.value();
        if let Some(edit) = source::toggle_boolean_property(&text, key) {
            super::replace_keeping_selection(state, edit, window, cx);
        }
    });
}

fn render_link(
    label: &str,
    target: &str,
    id: u64,
    handler: Entity<FileHandler>,
    cx: &App,
) -> AnyElement {
    let target = target.to_string();
    div()
        .id(ElementId::NamedInteger("frontmatter-link".into(), id))
        .text_color(cx.theme().link)
        .hover(|style| style.text_color(cx.theme().link_hover))
        .active(|style| style.text_color(cx.theme().link_active))
        .underline()
        .cursor_pointer()
        .on_click(move |event: &ClickEvent, _window, cx| {
            cx.stop_propagation();
            handler.update(cx, |_, cx| {
                cx.emit(FileHandlerEvent::LinkClicked(
                    target.clone(),
                    event.modifiers().secondary(cx),
                ));
            });
        })
        .child(label.to_string())
        .into_any_element()
}
