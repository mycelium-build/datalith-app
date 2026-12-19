use gpui_kit::component::{
    ActiveTheme as _, Icon, Sizable as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    input::Input,
    resizable::{h_resizable, resizable_panel},
    scroll::ScrollableElement as _,
    tab::{Tab, TabBar},
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, AnyView, Context, InteractiveElement as _, IntoElement, ParentElement, Render,
    StatefulInteractiveElement as _, StyleRefinement, Styled, Window, div, list, rems,
};

use super::state::{Category, PropertyRow, RenameTarget};
use super::{ThemeEditor, regions::EditorRegions, variants::VARIANT_RAIL_WIDTH};
use crate::{
    app::themes::{SaveStatus, ThemeFamily, ThemeLibrary, ThemeVariant},
    ui::icons::DatalithIcon,
};

pub(super) fn variant_label(family: &ThemeFamily, variant: &ThemeVariant) -> String {
    family
        .suffix(variant.id())
        .filter(|suffix| !suffix.is_empty())
        .unwrap_or_else(|| {
            if variant.mode().is_dark() {
                "Dark"
            } else {
                "Light"
            }
        })
        .to_owned()
}

impl ThemeEditor {
    pub(super) fn render_category_tabs(&self, cx: &Context<Self>) -> impl IntoElement {
        let selected = Category::ALL
            .iter()
            .position(|category| *category == self.category)
            .unwrap_or_default();
        h_flex()
            .px_4()
            .py_3()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(
                TabBar::new("theme-editor-categories")
                    .segmented()
                    .small()
                    .selected_index(selected)
                    .children(Category::ALL.map(|category| Tab::new().label(category.label())))
                    .on_click(cx.listener(|this, ix: &usize, window, cx| {
                        if let Some(category) = Category::ALL.get(*ix) {
                            this.set_category(*category, window, cx);
                        }
                    })),
            )
    }

    pub(super) fn render_properties(&self, cx: &Context<Self>) -> AnyElement {
        let id = self.edited;
        if self.category == Category::Colors {
            return self.render_roles_list(cx).into_any_element();
        }
        if self.category == Category::Fonts {
            return div()
                .relative()
                .flex_1()
                .min_h_0()
                .child(
                    div()
                        .id("theme-controls-scroll")
                        .absolute()
                        .inset_0()
                        .overflow_y_scroll()
                        .track_scroll(&self.scroll)
                        .child(self.render_fonts(id, cx)),
                )
                .vertical_scrollbar(&self.scroll)
                .into_any_element();
        }
        let visible_color_count = self
            .property_rows
            .iter()
            .filter(|row| matches!(row, PropertyRow::Color(_)))
            .count();
        v_flex()
            .w_full()
            .flex_1()
            .min_h_0()
            .child(self.render_color_header(visible_color_count, cx))
            .child(self.render_color_list(cx))
            .when(visible_color_count == 0, |view| {
                view.child(div().p_4().text_sm().child("No colors match these filters"))
            })
            .into_any_element()
    }

    fn render_roles_list(&self, cx: &Context<Self>) -> impl IntoElement {
        let id = self.edited;
        let editor = cx.entity();
        div()
            .id("theme-controls-scroll")
            .relative()
            .flex_1()
            .min_h_0()
            .child(
                list(self.roles_list.clone(), move |ix, _, cx| {
                    editor.update(cx, |editor, cx| editor.render_role_item(id, ix, cx))
                })
                .size_full(),
            )
            .vertical_scrollbar(&self.roles_list)
    }

    fn render_editor_body(
        &self,
        regions: &EditorRegions,
        narrow: bool,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let controls = AnyView::from(regions.controls.clone());
        let preview = v_flex()
            .id("theme-preview-pane")
            .size_full()
            .min_w_0()
            .min_h_0()
            .when(!narrow, |pane| {
                pane.border_l_1().border_color(cx.theme().border)
            })
            // Reuse the preview's last frame unless it changed itself, so
            // hovering or editing controls does not re-render its documents.
            .child(
                AnyView::from(self.preview_pane.clone())
                    .cached(StyleRefinement::default().size_full()),
            );
        if narrow {
            if self.show_preview {
                preview.into_any_element()
            } else {
                controls
                    .cached(StyleRefinement::default().w_full().flex_1().min_h_0())
                    .into_any_element()
            }
        } else {
            div()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .child(
                    h_resizable("theme-editor-layout")
                        .child(
                            resizable_panel()
                                .child(controls.cached(StyleRefinement::default().size_full())),
                        )
                        .child(
                            resizable_panel()
                                .size(rems(28.).to_pixels(window.rem_size()))
                                .size_range(
                                    rems(20.).to_pixels(window.rem_size())
                                        ..rems(55.).to_pixels(window.rem_size()),
                                )
                                .flex_none()
                                .child(preview),
                        ),
                )
                .into_any_element()
        }
    }

    fn render_family_title(&self, family: &ThemeFamily, cx: &Context<Self>) -> AnyElement {
        self.rename
            .as_ref()
            .filter(|session| session.target == RenameTarget::Family)
            .map_or_else(
                || {
                    h_flex()
                        .min_w_0()
                        .gap_1()
                        .child(div().text_lg().truncate().child(family.name().to_owned()))
                        .child(
                            Button::new("rename-theme")
                                .small()
                                .ghost()
                                .icon(Icon::new(DatalithIcon::Pen))
                                .tooltip("Rename theme")
                                .accessibility_label("Rename theme")
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.start_family_rename(window, cx);
                                })),
                        )
                        .into_any_element()
                },
                |session| {
                    Input::new(&session.input)
                        .id("theme-name-input")
                        .small()
                        .w_64()
                        .max_w_full()
                        .aria_label("Theme name")
                        .into_any_element()
                },
            )
    }

    fn render_editor_header(
        &self,
        family: &ThemeFamily,
        narrow: bool,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let status = match family.status() {
            SaveStatus::Saving => "Saving…".to_owned(),
            SaveStatus::Autosaved => "All changes saved".to_owned(),
            SaveStatus::Failed(error) => format!("Couldn’t save: {error}"),
        };
        h_flex()
            .gap_2()
            .p_3()
            .border_b_1()
            .border_color(cx.theme().border)
            .flex_wrap()
            .child(self.render_family_title(family, cx))
            .child(div().flex_1())
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(status),
            )
            .children(matches!(family.status(), SaveStatus::Failed(_)).then(|| {
                Button::new("retry-theme-save")
                    .small()
                    .label("Retry")
                    .on_click(cx.listener(|this, _, _, cx| {
                        match cx.global_mut::<ThemeLibrary>().flush_family(this.family_id) {
                            Ok(()) => this.error = None,
                            Err(error) => this.error = Some(error.to_string()),
                        }
                        cx.notify();
                    }))
            }))
            .children(narrow.then(|| {
                Button::new("toggle-theme-preview")
                    .small()
                    .label(if self.show_preview {
                        "Back to editing"
                    } else {
                        "Preview"
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.show_preview = !this.show_preview;
                        cx.notify();
                    }))
            }))
    }
}

impl Render for ThemeEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.rem_size != window.rem_size() {
            self.rem_size = window.rem_size();
            let scroll_top = self.color_list.logical_scroll_top();
            self.reset_color_list_layout();
            self.color_list.scroll_to(scroll_top);
            self.roles_list.remeasure();
        }
        let Some(family) = cx.global::<ThemeLibrary>().family(self.family_id) else {
            return div()
                .p_4()
                .child("This theme was deleted")
                .into_any_element();
        };
        let Some(regions) = &self.regions else {
            return div().into_any_element();
        };
        let narrow = Self::is_narrow(window);
        v_flex()
            .id("theme-editor")
            .size_full()
            .min_h_0()
            .min_w_0()
            .bg(cx.theme().background)
            .track_focus(&self.focus)
            .child(self.render_editor_header(family, narrow, cx))
            .children(self.error.as_ref().map(|error| {
                div()
                    .px_4()
                    .text_sm()
                    .text_color(cx.theme().danger)
                    .child(error.clone())
            }))
            .map(|editor| {
                if narrow {
                    editor
                        .child(regions.variants.clone())
                        .child(self.render_editor_body(regions, narrow, window, cx))
                } else {
                    editor.child(
                        h_flex()
                            .items_stretch()
                            .flex_1()
                            .min_h_0()
                            .min_w_0()
                            .child(
                                AnyView::from(regions.variants.clone()).cached(
                                    StyleRefinement::default()
                                        .w(VARIANT_RAIL_WIDTH)
                                        .h_full()
                                        .flex_none(),
                                ),
                            )
                            .child(self.render_editor_body(regions, narrow, window, cx)),
                    )
                }
            })
            .into_any_element()
    }
}
