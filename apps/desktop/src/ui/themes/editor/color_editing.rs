use gpui_kit::component::{
    Colorize as _,
    color_picker::{ColorPickerEvent, ColorPickerState},
};
use gpui_kit::{App, AppContext as _, Context, Focusable, Hsla, Window};

use super::state::{Category, ColorControls, ColorRow, PropertyRow, color_hex};
use super::{ThemeEditor, color_list, colors};
use crate::app::themes::{ResolvedAppearance, ThemeLibrary};

impl ThemeEditor {
    pub(super) fn is_active_color(&self, token: &str) -> bool {
        self.active_color.as_deref() == Some(token)
    }

    /// Close the open picker, if any, and return its token.
    pub(super) fn close_active_picker(&mut self, cx: &mut Context<Self>) -> Option<String> {
        let token = self.active_color.take()?;
        if let Some(picker) = self
            .controls
            .colors
            .get(&token)
            .and_then(|row| row.controls.as_ref())
            .map(|controls| controls.picker.clone())
        {
            picker.update(cx, |picker, cx| picker.set_open(false, cx));
        }
        Some(token)
    }

    pub(super) fn edit_color(
        &mut self,
        id: u64,
        token: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_active_picker(cx);
        let Some(row) = self.controls.colors.get_mut(token) else {
            return;
        };
        if row.controls.is_none() {
            let picker = cx.new(|cx| ColorPickerState::new(window, cx));
            if let Ok(color) = gpui_kit::component::try_parse_color(&row.display) {
                picker.update(cx, |picker, cx| picker.set_value(color, window, cx));
            }
            let key = token.to_owned();
            let observer = cx.observe_in(&picker, window, move |this, picker, _, cx| {
                if !picker.read(cx).is_open() {
                    this.finish_color_edit(id, &key, cx);
                }
            });
            let key = token.to_owned();
            let subscription =
                cx.subscribe_in(&picker, window, move |this, _, event, window, cx| {
                    if let ColorPickerEvent::Change(Some(color)) = event
                        && this.edited == id
                    {
                        this.change_color(id, &key, *color, window, cx);
                    }
                });
            row.controls = Some(ColorControls {
                picker,
                _subscriptions: vec![subscription, observer],
            });
        }
        if let Some(controls) = &row.controls {
            window.focus(&controls.picker.focus_handle(cx), cx);
            controls
                .picker
                .update(cx, |picker, cx| picker.set_open(true, cx));
        }
        self.active_color = Some(token.to_owned());
        self.color_list.remeasure();
        cx.notify();
    }

    fn change_color(
        &mut self,
        id: u64,
        token: &str,
        color: Hsla,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let value = color_hex(color);
        let result = cx
            .global_mut::<ThemeLibrary>()
            .update_token(id, token, Some(value.clone()));
        if result.is_ok()
            && let Some(row) = self.controls.colors.get_mut(token)
        {
            row.valid = Some(value.clone());
            row.display = value;
        }
        self.handle_change(result, id, cx);
        self.refresh_inherited_colors(window, cx);
    }

    fn finish_color_edit(&mut self, id: u64, token: &str, cx: &mut Context<Self>) {
        if self.edited == id && self.is_active_color(token) {
            self.active_color = None;
            self.refresh_color_list(cx);
            self.color_list.remeasure();
            cx.notify();
        }
    }

    pub(super) fn reset_color(
        &mut self,
        id: u64,
        token: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select(id, window, cx);
        let result = cx
            .global_mut::<ThemeLibrary>()
            .update_token(id, token, None);
        if result.is_ok()
            && let Some(row) = self.controls.colors.get_mut(token)
        {
            row.valid = None;
        }
        self.handle_change(result, id, cx);
        self.refresh_inherited_colors(window, cx);
        if self.edited == id && self.is_active_color(token) {
            self.active_color = None;
        }
        self.refresh_color_list(cx);
        self.color_list.remeasure();
    }

    fn sync_color_display(
        row: &mut ColorRow,
        display: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(controls) = &row.controls
            && let Ok(color) = gpui_kit::component::try_parse_color(&display)
        {
            controls
                .picker
                .update(cx, |picker, cx| picker.set_value(color, window, cx));
        }
        row.display = display;
    }

    pub(super) fn refresh_inherited_colors(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(appearance) = &self.preview {
            for (token, row) in &mut self.controls.colors {
                if row.valid.is_none() {
                    let display = resolved_color(appearance, token).unwrap_or_default();
                    Self::sync_color_display(row, display, window, cx);
                }
            }
        }
    }

    pub(super) fn refresh_color_list(&mut self, cx: &App) {
        let query = self.color_query.read(cx).value().trim().to_lowercase();
        let advanced = self.category == Category::AllColors;
        let all_groups = self.category.all_groups();
        let group = self
            .color_group
            .read(cx)
            .selected_value()
            .map_or(all_groups, |value| value.as_str());
        let origins = self.color_origins;
        let preview = self.preview.as_ref();
        let property_rows = {
            let variant = &self.controls;
            let mut visible = Vec::new();
            if advanced {
                for category in colors::GROUPS {
                    let tokens = variant
                        .colors
                        .keys()
                        .filter(|token| {
                            let active = self.is_active_color(token);
                            let origin = colors::origin(
                                preview
                                    .is_some_and(|appearance| appearance.color_is_defined(token)),
                            );
                            colors::group(token) == *category
                                && (group == all_groups || colors::family(token) == group)
                                && (origins.includes(origin) || active)
                                && (query.is_empty()
                                    || token.to_lowercase().contains(&query)
                                    || colors::color_label(token).to_lowercase().contains(&query)
                                    || colors::description(token).to_lowercase().contains(&query))
                        })
                        .cloned()
                        .collect::<Vec<_>>();
                    if !tokens.is_empty() {
                        visible.push(PropertyRow::GroupHeading(category));
                        visible.extend(tokens.into_iter().map(PropertyRow::Color));
                    }
                }
            }
            visible
        };
        if self.property_rows != property_rows {
            self.property_rows = property_rows;
            self.reset_color_list_layout();
        }
    }

    pub(super) fn reset_color_list_layout(&self) {
        // The native list measures lazily, so seed plausible row heights for
        // its scrollbar to reach schema rows that have not been rendered yet.
        self.color_list.reset_with_uniform_height(
            self.property_rows.len(),
            color_list::COLOR_ROW_HEIGHT.to_pixels(self.rem_size),
        );
    }

    pub(super) fn set_color_origin(
        &mut self,
        origin: colors::ColorOrigin,
        selected: bool,
        cx: &mut Context<Self>,
    ) {
        if self.close_active_picker(cx).is_some() {
            self.color_list.remeasure();
        }
        self.color_origins.set(origin, selected);
        self.refresh_color_list(cx);
        cx.notify();
    }
}

pub(super) fn resolved_color(appearance: &ResolvedAppearance, token: &str) -> Option<String> {
    appearance.color(token).map(|color| color.to_hex())
}
