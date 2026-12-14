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
mod appearance;
mod cli;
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
    folder_edit_target: Option<ai::FolderTarget>,
    folder_edit: Option<ai::FolderEdit>,
    instructions_edit_target: Option<ai::InstructionsTarget>,
    instructions_edit: Option<ai::InstructionsEdit>,
}

/// The settings pages, in render order; shortcuts have their own surface.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum SettingsPage {
    General,
    Appearance,
    Ai,
    Server,
    Cli,
    About,
}

pub(super) const SETTINGS_PAGES: [SettingsPage; 6] = [
    SettingsPage::General,
    SettingsPage::Appearance,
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
            provider_edit_target: None,
            provider_edit: None,
            model_edit_target: None,
            model_edit: None,
            folder_edit_target: None,
            folder_edit: None,
            instructions_edit_target: None,
            instructions_edit: None,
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
            .when(
                self.provider_edit.is_some()
                    || self.model_edit.is_some()
                    || self.folder_edit.is_some()
                    || self.instructions_edit.is_some(),
                |overlay| overlay.child(self.render_ai_edit_overlay(cx)),
            )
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

    /// Build the pending AI edit dialogs, like the rename and purpose flows.
    pub(crate) fn ensure_ai_edits(
        &mut self,
        vault_root: Option<&std::path::Path>,
        window: &mut Window,
        cx: &mut Context<DatalithView>,
    ) {
        self.ensure_provider_edit(window, cx);
        self.ensure_model_edit(window, cx);
        self.ensure_folder_edit(vault_root, window, cx);
        self.ensure_instructions_edit(vault_root, window, cx);
    }
}
