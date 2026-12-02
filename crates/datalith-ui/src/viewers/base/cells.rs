//! Cell rendering over projected snapshot values.

use gpui_kit::base::actions::Cancel;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::{ActiveTheme, StyledExt, Theme, h_flex, v_flex};
use gpui_kit::{
    AnyElement, ClickEvent, ElementId, Entity, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, Subscription, div, prelude::FluentBuilder,
};

use crate::handler::{FileHandler, FileHandlerEvent};
use datalith_core::base::DisplayProperty;

use super::snapshot::{
    BaseRow, BaseSnapshot, CellContent, cell_content, cell_display_text, cell_editable, file_name,
};

use crate::contexts::CELL_EDITOR_CONTEXT;

pub(super) struct CellEdit {
    pub(super) row: usize,
    pub(super) column: usize,
    pub(super) initial: String,
    pub(super) input: Entity<InputState>,
    #[allow(dead_code, reason = "for staying alive")]
    pub(super) subscription: Option<Subscription>,
    pub(super) error: Option<String>,
}

pub(super) fn render_property_cell(
    snapshot: &BaseSnapshot,
    row: &BaseRow,
    property: &DisplayProperty,
    handler: &gpui_kit::WeakEntity<FileHandler>,
    id: ElementId,
    truncate: bool,
    theme: &Theme,
) -> AnyElement {
    match cell_content(snapshot, row, property) {
        CellContent::Link(link) => render_link(
            id,
            &link.label,
            link.target,
            truncate,
            handler.clone(),
            theme,
        ),
        CellContent::Links(links) => {
            let links = links.into_iter().enumerate().map(|(index, link)| {
                render_link(
                    ElementId::NamedInteger(
                        "base-link".into(),
                        u64::try_from(index).unwrap_or_default(),
                    ),
                    &link.label,
                    link.target,
                    false,
                    handler.clone(),
                    theme,
                )
            });
            h_flex()
                .gap_1()
                .flex_wrap()
                .children(links)
                .into_any_element()
        }
        CellContent::Empty => div()
            .id(id)
            .when(truncate, Styled::text_ellipsis)
            .whitespace_normal()
            .into_any_element(),
        CellContent::Text(text) => div()
            .id(id)
            .when(truncate, Styled::text_ellipsis)
            .whitespace_normal()
            .child(text)
            .into_any_element(),
    }
}

/// Editable cell: single click swaps the static text for an inline input.
/// When `edit` matches this (row, column) the input renders instead.
/// `initial` is the current display text, captured for `begin_cell_edit`.
/// `view_entity` is `None` when the source is read-only (no edit affordance).
#[allow(clippy::too_many_arguments)]
pub(super) fn render_editable_cell(
    snapshot: &BaseSnapshot,
    row: &BaseRow,
    row_index: usize,
    column: usize,
    property: &DisplayProperty,
    handler: &gpui_kit::WeakEntity<FileHandler>,
    id: ElementId,
    truncate: bool,
    theme: &Theme,
    edit: Option<&CellEdit>,
    view_entity: &Entity<super::BaseViewState>,
    read_only: bool,
    has_frontmatter: bool,
) -> AnyElement {
    if let Some(active) = edit
        && active.row == row_index
        && active.column == column
    {
        let mut input = Input::new(&active.input)
            .appearance(false)
            .flex_1()
            .px_0()
            .py_0()
            .h_7()
            .h_flex()
            .text_base();
        if active.error.is_some() {
            input = input.border_color(theme.danger);
        }
        let entity = view_entity.clone();
        return v_flex()
            .id(id)
            .w_full()
            .key_context(CELL_EDITOR_CONTEXT)
            .on_action(move |_: &Cancel, _window, cx| {
                entity.update(cx, |state, cx| {
                    state.cancel_cell_edit(cx);
                });
            })
            .child(input)
            .when(active.error.is_some(), |flex| {
                flex.child(
                    div()
                        .text_xs()
                        .text_color(theme.danger)
                        .child(active.error.clone().unwrap_or_default()),
                )
            })
            .into_any_element();
    }
    if !cell_editable(snapshot, row, property, read_only, has_frontmatter) {
        return render_property_cell(snapshot, row, property, handler, id, truncate, theme);
    }
    let initial = cell_display_text(snapshot, row, property);
    let entity = view_entity.clone();
    let is_list = matches!(
        snapshot
            .definition
            .views
            .get(snapshot.view_index)
            .map(|view| view.view_type),
        Some(datalith_core::base::ViewType::List)
    );
    div()
        .id(id)
        .when(truncate, Styled::text_ellipsis)
        .whitespace_normal()
        .min_w(gpui_kit::px(80.))
        .cursor_pointer()
        .hover(|style| style.bg(theme.muted))
        .on_click(move |_: &ClickEvent, window, cx| {
            entity.update(cx, |state, cx| {
                state.begin_cell_edit(is_list, row_index, column, &initial, window, cx);
            });
        })
        .child(render_property_cell_text(snapshot, row, property, theme))
        .into_any_element()
}

/// Plain-text value for a cell, without link interactivity
/// (used as the click-to-edit affordance underneath the edit wrapper).
fn render_property_cell_text(
    snapshot: &BaseSnapshot,
    row: &BaseRow,
    property: &DisplayProperty,
    theme: &Theme,
) -> AnyElement {
    if property.source == "file.name" {
        return div()
            .text_color(theme.link)
            .child(file_name(&row.path).unwrap_or_default().to_string())
            .into_any_element();
    }
    let text = cell_display_text(snapshot, row, property);
    div().child(text).into_any_element()
}

/// Renders a scalar the way the compatibility matrix documents: lists as
/// comma-separated values, objects as compact YAML, nulls as empty cells.
pub(super) use datalith_vault::base::format_scalar_text;

fn render_link(
    id: ElementId,
    label: &str,
    target: String,
    truncate: bool,
    handler: gpui_kit::WeakEntity<FileHandler>,
    theme: &Theme,
) -> AnyElement {
    div()
        .id(id)
        .when(truncate, Styled::text_ellipsis)
        .text_color(theme.link)
        .hover(|style| style.text_decoration_1().text_color(theme.link_hover))
        .active(|style| style.text_color(theme.link_active))
        .cursor_pointer()
        .on_click(move |event: &ClickEvent, _window, cx| {
            if let Some(handler) = handler.upgrade() {
                handler.update(cx, |_, cx| {
                    cx.emit(FileHandlerEvent::LinkClicked(
                        target.clone(),
                        event.modifiers().secondary(cx),
                    ));
                });
            }
        })
        .child(label.to_string())
        .into_any_element()
}

pub(super) fn centered_message(
    message: &str,
    cx: &gpui_kit::Context<super::BaseViewState>,
) -> AnyElement {
    gpui_kit::component::v_flex()
        .size_full()
        .items_center()
        .justify_center()
        .text_color(cx.theme().muted_foreground)
        .child(message.to_string())
        .into_any_element()
}
