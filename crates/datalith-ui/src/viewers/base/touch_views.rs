//! The selected Base view opens the platform's picker on a touch screen.
use super::BaseViewState;
use crate::handler::FileHandlerEvent;
use crate::touch::TouchSize as _;
use datalith_core::base::BaseDefinition;
use gpui_kit::component::{ActiveTheme, Icon, IconName, Sizable as _, h_flex};
use gpui_kit::{
    AnyElement, Context, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, div,
};

impl BaseViewState {
    /// The line that names the view shown, or nothing for a single view.
    pub(super) fn touch_view_line(
        &self,
        definition: &BaseDefinition,
        active: Option<&str>,
        cx: &Context<Self>,
    ) -> AnyElement {
        if definition.views.len() < 2 {
            return div().into_any_element();
        }
        let theme = cx.theme();
        let name = active.unwrap_or_default().to_owned();

        let line = h_flex()
            .id("base-views")
            .flex_shrink_0()
            .w_full()
            .touch_h(48.)
            .px_3()
            .gap_1()
            .items_center()
            .border_b_1()
            .border_color(theme.border)
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .font_weight(gpui_kit::FontWeight::MEDIUM)
                    .child(name),
            )
            .child(
                Icon::new(IconName::ChevronDown)
                    .small()
                    .flex_none()
                    .text_color(theme.muted_foreground),
            );
        if self.row_detail_open() || self.board_sheet_open() {
            return line
                .relative()
                .child(
                    div()
                        .id("base-sheet-header")
                        .absolute()
                        .inset_0()
                        .occlude()
                        .bg(gpui_kit::black().opacity(crate::touch::SCRIM))
                        .on_click(cx.listener(|state, _, _, cx| {
                            state.dismiss_board_control();
                            if let Some(rows) = state
                                .selected_view
                                .as_ref()
                                .and_then(|name| state.touch_rows.get_mut(name))
                            {
                                rows.detail = None;
                            }
                            cx.notify();
                        })),
                )
                .into_any_element();
        }
        line.on_click(cx.listener(|state, _, _, cx| {
            let Some(definition) = &state.definition else {
                return;
            };
            let views = definition
                .views
                .iter()
                .map(|view| (view.name.clone(), view.view_type))
                .collect();
            let active = state
                .selected_view
                .clone()
                .or_else(|| definition.views.first().map(|view| view.name.clone()));
            let _ = state.handler.update(cx, |_, cx| {
                cx.emit(FileHandlerEvent::ChooseBaseView { views, active });
            });
        }))
        .into_any_element()
    }
}
