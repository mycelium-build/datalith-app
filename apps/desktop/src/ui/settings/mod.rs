use gpui_kit::component::{
    Sizable, Size,
    setting::{SelectIndex, SettingPage, Settings},
    slider::SliderState,
};
use gpui_kit::{
    AnyElement, App, AppContext, Context, Entity, FocusHandle, IntoElement, ParentElement, Styled,
    Window, div, prelude::FluentBuilder as _, rems,
};

use conv::{ConvUtil, UnwrapOrInf};

use datalith_ui::modal::{Dialog, TitleMode};

use super::DatalithView;
use crate::app::settings;

pub const DOCS_URL: &str = "https://datalith.work/docs/";

mod about;
mod ai;
mod ai_config;
mod appearance;
mod cli;
mod form;
mod general;
mod search;
mod server;
mod sorting;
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
    ai: ai::AiSettingsState,
    search: search::SearchSettingsState,
    sorting: sorting::SortingSettingsState,
}

/// The settings pages, in render order; shortcuts have their own surface.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum SettingsPage {
    General,
    Appearance,
    Search,
    Sorting,
    Ai,
    Server,
    Cli,
    About,
}

pub(super) const SETTINGS_PAGES: [SettingsPage; 8] = [
    SettingsPage::General,
    SettingsPage::Appearance,
    SettingsPage::Search,
    SettingsPage::Sorting,
    SettingsPage::Ai,
    SettingsPage::Server,
    SettingsPage::Cli,
    SettingsPage::About,
];

impl SettingsPage {
    const fn title(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Appearance => "Appearance",
            Self::Search => "Search",
            Self::Sorting => "Sorting",
            Self::Ai => "AI",
            Self::Server => "Local Server",
            Self::Cli => "Command Line",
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
            ai: ai::AiSettingsState::default(),
            search: search::SearchSettingsState::default(),
            sorting: sorting::SortingSettingsState::default(),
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
                Dialog::new(
                    "settings",
                    &self.focus_handle,
                    |view: &mut DatalithView, window, cx| view.settings.dismiss(window, cx),
                )
                .title(if self.theme_open { "Theme" } else { "Settings" })
                .title_mode(TitleMode::Window)
                .padded(false)
                .w(rems(60.))
                .h(rems(42.))
                .child(self.settings_body(cx))
                .render(cx),
            )
            .when(self.has_edit_overlay(), |overlay| {
                overlay.child(self.render_edit_overlay(cx))
            })
    }

    const fn has_edit_overlay(&self) -> bool {
        self.ai.has_overlay() || self.search.has_overlay() || self.sorting.has_overlay()
    }

    fn render_edit_overlay(&self, cx: &Context<DatalithView>) -> AnyElement {
        if self.ai.has_overlay() {
            return self.ai.render_overlay(cx);
        }
        if self.search.has_overlay() {
            return self.search.render_overlay(cx);
        }
        if self.sorting.has_overlay() {
            return self.sorting.render_overlay(cx);
        }
        div().into_any_element()
    }

    /// The page the settings panel shows: the theme editor or the pages.
    fn settings_body(&self, cx: &Context<DatalithView>) -> AnyElement {
        let page = if self.theme_open {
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
        };
        div().flex_1().min_h_0().child(page).into_any_element()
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
                SettingsPage::Search => {
                    SettingPage::new(page.title()).groups(Self::search_groups(cx))
                }
                SettingsPage::Sorting => {
                    SettingPage::new(page.title()).groups(Self::sorting_groups(cx))
                }
                SettingsPage::Ai => SettingPage::new(page.title()).groups(Self::ai_groups(cx)),
                SettingsPage::Server => {
                    SettingPage::new(page.title()).groups(vec![Self::server_group()])
                }
                SettingsPage::Cli => SettingPage::new(page.title()).groups(vec![Self::cli_group()]),
                SettingsPage::About => {
                    SettingPage::new(page.title()).groups(vec![Self::about_group()])
                }
            })
            .collect()
    }

    /// Build any pending settings edit dialogs across AI, Search, and Sorting pages.
    pub(crate) fn ensure_edits(
        &mut self,
        vault_root: Option<&std::path::Path>,
        window: &mut Window,
        cx: &mut Context<DatalithView>,
    ) {
        self.ai.ensure_edits(window, cx);
        self.search.ensure_edits(vault_root, window, cx);
        self.sorting.ensure_edits(vault_root, window, cx);
    }
}
