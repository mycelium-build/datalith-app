use gpui_kit::base::FocusTrapElement as _;
use gpui_kit::base::actions::Cancel;
use gpui_kit::component::{
    ActiveTheme, IconName, Sizable, Size,
    button::{Button, ButtonVariants as _},
    h_flex,
    setting::{SelectIndex, SettingPage, Settings},
    slider::SliderState,
    v_flex,
};
use gpui_kit::{
    App, AppContext, Context, Entity, FocusHandle, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder as _, px, rems,
};

use conv::{ConvUtil, UnwrapOrInf};

use super::{DatalithView, modal};
use crate::app::settings;

pub const DOCS_URL: &str = "https://datalith.work/docs/";

mod about;
mod ai;
mod appearance;
mod general;
mod server;
pub mod theme;

use about::about_page_index;

pub struct SettingsView {
    pub(crate) open: bool,
    theme_open: bool,
    focus_handle: FocusHandle,
    return_focus: Option<FocusHandle>,
    page_index: usize,
    navigation_revision: u64,
    has_updater: bool,
    pub(crate) font_size_slider_state: Entity<SliderState>,
    theme_page: Entity<theme::ThemePage>,
    provider_edit_target: Option<ai::ProviderTarget>,
    provider_edit: Option<ai::ProviderEdit>,
    model_edit_target: Option<ai::ModelTarget>,
    model_edit: Option<ai::ModelEdit>,
}

/// The settings pages, in render order; shortcuts have their own surface.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum SettingsPage {
    General,
    Appearance,
    Ai,
    Server,
    About,
}

pub(super) const SETTINGS_PAGES: [SettingsPage; 5] = [
    SettingsPage::General,
    SettingsPage::Appearance,
    SettingsPage::Ai,
    SettingsPage::Server,
    SettingsPage::About,
];

impl SettingsPage {
    const fn title(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Appearance => "Appearance",
            Self::Ai => "AI",
            Self::Server => "Local Server",
            Self::About => "About",
        }
    }
}

impl SettingsView {
    pub(crate) fn new(window: &mut Window, cx: &mut App) -> Self {
        let font_size_multiplier = settings::snapshot().font_scale;
        let font_size_slider_state = cx.new(|_| {
            SliderState::new()
                .min(0.5)
                .max(3.0)
                .default_value(font_size_multiplier.approx_as::<f32>().unwrap_or_inf())
                .step(0.1)
        });
        Self {
            open: false,
            theme_open: false,
            focus_handle: cx.focus_handle(),
            return_focus: None,
            page_index: 0,
            navigation_revision: 0,
            has_updater: crate::app::update::Updater::get(cx).is_some(),
            font_size_slider_state,
            theme_page: cx.new(|cx| theme::ThemePage::new(window, cx)),
            provider_edit_target: None,
            provider_edit: None,
            model_edit_target: None,
            model_edit: None,
        }
    }

    pub(crate) const fn open(&mut self) {
        self.open = true;
        self.theme_open = false;
        self.page_index = 0;
        self.navigation_revision = self.navigation_revision.saturating_add(1);
    }

    pub(crate) const fn open_theme(&mut self) {
        self.open = true;
        self.theme_open = true;
        self.navigation_revision = self.navigation_revision.saturating_add(1);
    }

    pub(crate) fn open_about(&mut self) {
        self.open = true;
        self.theme_open = false;
        self.page_index = about_page_index();
        self.navigation_revision = self.navigation_revision.saturating_add(1);
    }

    pub(crate) fn focus(&mut self, window: &mut Window, cx: &mut App) {
        if !self.focus_handle.contains_focused(window, cx) {
            self.return_focus = window.focused(cx);
        }
        self.focus_handle.focus(window, cx);
    }

    fn dismiss(&mut self, window: &mut Window, cx: &mut App) {
        self.close();
        if let Some(focus) = self.return_focus.take() {
            focus.focus(window, cx);
        }
    }

    pub(crate) const fn close(&mut self) {
        self.open = false;
    }

    pub(crate) fn render_overlay(&self, cx: &Context<DatalithView>) -> impl IntoElement {
        // The absolute wrapper keeps both layers out of the flex layout:
        // the settings panel first, the edit dialog above it.
        div()
            .absolute()
            .inset_0()
            .child(
                modal::backdrop("settings-backdrop", cx, |view, _, _| view.settings.close())
                    .p(px(32.))
                    .bg(cx.theme().overlay)
                    .on_click(cx.listener(|view: &mut DatalithView, _, window, cx| {
                        view.settings.dismiss(window, cx);
                        cx.notify();
                    }))
                    .child(
                        modal::panel("settings-panel", cx)
                            .w(rems(60.))
                            .max_w_full()
                            .h(rems(42.))
                            .max_h_full()
                            .track_focus(&self.focus_handle)
                            .on_action(cx.listener(
                                |view: &mut DatalithView, _: &Cancel, window, cx| {
                                    view.settings.dismiss(window, cx);
                                    cx.notify();
                                },
                            ))
                            .child(
                                v_flex()
                                    .size_full()
                                    .overflow_hidden()
                                    .child(
                                        h_flex()
                                            .w_full()
                                            .px_2()
                                            .py_1()
                                            .justify_between()
                                            .border_b(px(1.))
                                            .border_color(cx.theme().border)
                                            .child(div().text_sm().child(if self.theme_open {
                                                "Theme"
                                            } else {
                                                "Settings"
                                            }))
                                            .child(
                                                Button::new("close-settings")
                                                    .ghost()
                                                    .small()
                                                    .icon(IconName::Close)
                                                    .accessibility_label(if self.theme_open {
                                                        "Close themes"
                                                    } else {
                                                        "Close preferences"
                                                    })
                                                    .tooltip("Close")
                                                    .on_click(cx.listener(
                                                        |view, _, window, cx| {
                                                            view.settings.dismiss(window, cx);
                                                            cx.notify();
                                                        },
                                                    )),
                                            ),
                                    )
                                    .child(if self.theme_open {
                                        div()
                                            .size_full()
                                            .min_h_0()
                                            .p_4()
                                            .child(self.theme_page.clone())
                                            .into_any_element()
                                    } else {
                                        Settings::new(("app-settings", self.navigation_revision))
                                            .with_size(Size::Small)
                                            .default_selected_index(SelectIndex {
                                                page_ix: self.page_index,
                                                group_ix: None,
                                            })
                                            .pages(self.settings_pages(cx))
                                            .into_any_element()
                                    }),
                            )
                            .focus_trap("preferences-focus", &self.focus_handle),
                    ),
            )
            .when(
                self.provider_edit.is_some() || self.model_edit.is_some(),
                |overlay| overlay.child(self.render_ai_edit_overlay(cx)),
            )
    }

    fn settings_pages(&self, cx: &Context<DatalithView>) -> Vec<SettingPage> {
        SETTINGS_PAGES
            .iter()
            .map(|page| match page {
                SettingsPage::General => {
                    SettingPage::new(page.title()).groups(self.general_groups())
                }
                SettingsPage::Appearance => SettingPage::new(page.title())
                    .default_open(true)
                    .groups(vec![
                        Self::display_group(&self.font_size_slider_state),
                        Self::theme_navigation_group(),
                    ]),
                SettingsPage::Ai => SettingPage::new(page.title()).groups(Self::ai_groups(cx)),
                SettingsPage::Server => {
                    SettingPage::new(page.title()).groups(vec![Self::server_group()])
                }
                SettingsPage::About => {
                    SettingPage::new(page.title()).groups(vec![Self::about_group()])
                }
            })
            .collect()
    }

    /// Build the pending AI edit dialogs, like the rename and purpose flows.
    pub(crate) fn ensure_ai_edits(&mut self, window: &mut Window, cx: &mut Context<DatalithView>) {
        self.ensure_provider_edit(window, cx);
        self.ensure_model_edit(window, cx);
    }
}
