use std::path::{Component, PathBuf};
use std::sync::LazyLock;

use super::{Workspace, name};
use datalith_vault::{VaultCatalog, source};
use gpui_kit::component::{
    ActiveTheme as _, Icon, IconName, Theme, ThemeMode, h_flex, list::ListItem, theme::ThemeSet,
    v_flex,
};
use gpui_kit::{
    AnyElement, App, Context, IntoElement, ParentElement, Styled, Window, div, prelude::*, px,
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Page {
    Library,
    Drafts,
    Settings,
    Theme,
    Fonts,
    /// The families of one font role.
    Font(&'static str),
    License,
    Notices,
    /// One third-party notice, by its place in the file.
    Notice(usize),
}
impl Page {
    pub(super) fn title(self) -> &'static str {
        match self {
            Self::Library => "Vaults",
            Self::Drafts => "Recover local edits",
            Self::Settings => "Settings",
            Self::Theme => "Theme",
            Self::Fonts => "Fonts",
            Self::Font(role) => match role {
                "Interface" => "Interface font",
                "Reading" => "Reading font",
                "Headings" => "Headings font",
                _ => "Code font",
            },
            Self::License => "License",
            Self::Notices => "Third-party notices",
            Self::Notice(ix) => NOTICES.get(ix).map_or("Notice", |n| n.0),
        }
    }
}

/// The third-party notices, each a name and its text. The file's own
/// introduction says nothing a reader of the list needs.
static NOTICES: LazyLock<Vec<(&'static str, &'static str)>> =
    LazyLock::new(|| notices(include_str!("../../../../THIRD-PARTY-NOTICES.md")));

fn notices(file: &'static str) -> Vec<(&'static str, &'static str)> {
    file.split("\n### ")
        .skip(1)
        .map(|section| {
            let (name, text) = section.split_once('\n').unwrap_or((section, ""));
            (name.trim(), text.trim())
        })
        .collect()
}

#[derive(Serialize, Deserialize, Clone)]
struct RecentFolder {
    grant: String,
    id: PathBuf,
    label: String,
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Preferences {
    theme: String,
    #[serde(skip)]
    imports: Vec<imported_themes::Imported>,
    variant: Option<String>,
    fonts: std::collections::BTreeMap<String, std::collections::BTreeMap<String, String>>,
    /// The browser is hidden beside a document, where a window is wide
    /// enough to show both.
    pub(super) sidebar_hidden: bool,
    pub(super) edit_notes: bool,
    folder: PathBuf,
    pub(super) sessions: std::collections::BTreeMap<String, super::session::Session>,
    bookmark: Option<String>,
    external_active: bool,
    /// The folders opened as vaults, the last used first.
    recent: Vec<RecentFolder>,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            theme: "Datalith".into(),
            imports: Vec::new(),
            variant: None,
            fonts: std::collections::BTreeMap::new(),
            sidebar_hidden: false,
            edit_notes: false,
            folder: PathBuf::new(),
            sessions: std::collections::BTreeMap::new(),
            bookmark: None,
            external_active: false,
            recent: Vec::new(),
        }
    }
}

impl Preferences {
    /// A folder was opened as a vault: it goes first. A renewed grant for
    /// the same folder is the same vault.
    #[cfg_attr(
        not(any(target_os = "ios", target_os = "android")),
        allow(dead_code, reason = "folders are opened from a mobile host")
    )]
    fn used_recent(&mut self, recent: RecentFolder) {
        self.recent
            .retain(|r| r.id != recent.id && r.grant != recent.grant);
        self.recent.insert(0, recent);
    }
}

/// The body text size the platform's accessibility setting asks for.
#[cfg_attr(
    not(any(target_os = "ios", target_os = "android")),
    allow(clippy::missing_const_for_fn)
)]
fn system_text_size() -> Option<f32> {
    #[cfg(target_os = "ios")]
    {
        crate::ios::preferred_text_size()
    }
    #[cfg(target_os = "android")]
    {
        crate::android_folder::preferred_text_size().ok()
    }
    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    {
        None
    }
}

/// Light or dark, as the person set the system. On iOS the window's own
/// appearance is the app theme's, so the host asks the screen instead.
fn system_mode(window: gpui_kit::WindowAppearance) -> ThemeMode {
    #[cfg(target_os = "ios")]
    {
        let _ = window;
        if crate::ios::system_dark() {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        }
    }
    #[cfg(not(target_os = "ios"))]
    {
        ThemeMode::from(window)
    }
}

static THEMES: LazyLock<Vec<ThemeSet>> = LazyLock::new(|| {
    datalith_ui::themes::THEME_SETS
        .iter()
        .filter_map(|json| serde_json::from_str(json).ok())
        .collect()
});
#[path = "imported_themes.rs"]
mod imported_themes;
#[path = "settings.rs"]
mod settings;
#[path = "appearance.rs"]
mod settings_choices;
pub use settings_choices::{Choice, FontCatalog};
impl Preferences {
    pub(super) fn load() -> Self {
        let Some(dir) = crate::DATA.get() else {
            return Self::default();
        };
        let mut prefs: Self = std::fs::read(dir.join(".mobile-preferences.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        prefs.imports = std::fs::read(dir.join(".mobile-themes.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        prefs
    }
    /// Whether the app has never saved its preferences: its first launch.
    pub(super) fn first_launch() -> bool {
        super::super::DATA
            .get()
            .is_some_and(|p| !p.join(".mobile-preferences.json").exists())
    }
    pub(super) fn save(&self) -> anyhow::Result<()> {
        let Some(dir) = super::super::DATA.get() else {
            return Ok(());
        };
        let file = tempfile::NamedTempFile::new_in(dir)?;
        serde_json::to_writer(file.as_file(), self)?;
        file.persist(dir.join(".mobile-preferences.json"))?;
        Ok(())
    }
    /// Sets the text size the system asks for: Dynamic Type on iOS, the font
    /// scale on Android. The app has no size setting of its own, and a size
    /// stored by an older version is ignored. Returns whether it changed.
    pub(super) fn apply_size(cx: &mut App) -> bool {
        // The system's size over its whole range, the largest accessibility
        // sizes included (53 pt on iOS), in whole points. Only an answer that
        // is no size at all falls back to the default.
        let size = px(system_text_size()
            .filter(|size| size.is_finite() && *size >= 1.)
            .unwrap_or(16.)
            .round());
        let changed = cx.theme().font_size != size;
        if changed {
            Theme::global_mut(cx).font_size = size;
        }
        changed
    }
    pub(super) fn apply_theme(&self, w: &mut Window, cx: &mut App) {
        for set in THEMES
            .iter()
            .filter(|t| t.name.as_ref() == "Datalith")
            .chain(self.themes().filter(|t| t.name.as_ref() == self.theme))
        {
            for cfg in set.themes.iter().rev() {
                match cfg.mode {
                    ThemeMode::Light => Theme::global_mut(cx).light_theme = cfg.clone().into(),
                    ThemeMode::Dark => Theme::global_mut(cx).dark_theme = cfg.clone().into(),
                }
            }
        }
        let set = self.themes().find(|set| set.name.as_ref() == self.theme);
        let variant = set.and_then(|s| {
            s.themes
                .iter()
                .find(|v| Some(v.name.as_ref()) == self.variant.as_deref())
        });
        let system = system_mode(w.appearance());
        let config = variant.or_else(|| {
            set.and_then(|s| {
                s.themes
                    .iter()
                    .find(|v| v.mode == system)
                    .or_else(|| s.themes.first())
            })
        });
        if let Some(config) = config {
            match config.mode {
                ThemeMode::Light => Theme::global_mut(cx).light_theme = config.clone().into(),
                ThemeMode::Dark => Theme::global_mut(cx).dark_theme = config.clone().into(),
            }
            Theme::change(config.mode, Some(w), cx);
        } else {
            Theme::sync_system_appearance(Some(w), cx);
        }
        let defaults = cx.global::<settings_choices::FontCatalog>();
        let overrides = self.fonts.get(cx.theme().theme_name().as_str());
        let selected = |role: &str, theme: Option<&str>| {
            defaults.resolve([
                overrides.and_then(|map| map.get(role)).map(String::as_str),
                config
                    .and_then(|v| self.theme_font(&v.name, &role.to_lowercase()))
                    .map(String::as_str),
                theme,
            ])
        };
        let interface = selected("Interface", config.and_then(|v| v.font_family.as_deref()))
            .unwrap_or_else(|| defaults.defaults.interface.clone());
        let resolved = datalith_ui::fonts::ResolvedFonts {
            reading: selected("Reading", None).unwrap_or_else(|| interface.clone()),
            headings: selected("Headings", None)
                .unwrap_or_else(|| defaults.defaults.headings.clone()),
            code: selected("Code", config.and_then(|v| v.mono_font_family.as_deref()))
                .unwrap_or_else(|| defaults.defaults.code.clone()),
            interface,
        };
        Theme::global_mut(cx).font_family = resolved.interface.clone();
        Theme::global_mut(cx).mono_font_family = resolved.code.clone();
        cx.set_global(resolved);
        Theme::sync_base(cx);
        Self::apply_size(cx);
        cx.refresh_windows();
    }
}

impl Workspace {
    pub(in crate::workspace) fn remember_folder(&mut self, cx: &mut Context<Self>) {
        if self.restoring {
            return;
        }
        if let Some(relative) = self
            .folders
            .last()
            .zip(self.root.as_ref())
            .and_then(|(f, r)| f.path.strip_prefix(r).ok())
        {
            self.preferences.folder = relative.to_owned();
            self.save_preferences(cx);
        }
    }
    pub(super) fn save_preferences(&mut self, cx: &mut Context<Self>) {
        if let Err(err) = self.preferences.save() {
            self.message = Some(err.to_string());
        }
        cx.notify();
    }
    pub(super) fn switch_vault(
        &mut self,
        root: PathBuf,
        restore: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let catalog =
            match VaultCatalog::open(&root, datalith_core::file_types::registered_file_types()) {
                Ok(c) => c,
                Err(e) => {
                    self.message = Some(e.to_string());
                    cx.notify();
                    return;
                }
            };
        self.persist_session(cx);
        self.restoring = true;
        let saved = self.preferences.folder.clone();
        self.documents.clear();
        self.active = None;
        self.history.clear();
        self.folders.clear();
        self.deleted = None;
        self.deleted_document = None;
        self.search.recent.clear();
        self.close_pages();
        self.message = None;
        #[cfg(any(target_os = "ios", target_os = "android"))]
        if self.external.as_ref().is_some_and(|f| f.path != root) {
            self.external = None;
        }
        self.preferences.external_active = !source::is_read_only(&root);
        self.catalog = Some(catalog);
        self.root = Some(root.clone());
        let mut dir = root;
        self.select(dir.clone(), w, cx);
        if restore {
            for part in saved.components() {
                let Component::Normal(part) = part else { break };
                if part.to_string_lossy().starts_with('.') {
                    break;
                }
                dir.push(part);
                if dir.is_symlink() || !source::is_dir(&dir) {
                    break;
                }
                self.select(dir.clone(), w, cx);
            }
        }
        self.restore_session(w, cx);
        self.restoring = false;
        self.persist_session(cx);
    }
    pub(super) fn open_page(&mut self, page: Page, w: &Window, cx: &mut Context<Self>) {
        w.dismiss_virtual_keyboard();
        if let Some(previous) = self.page.replace(page)
            && previous != page
        {
            self.page_trail.retain(|p| *p != page);
            self.page_trail.push(previous);
        }
        self.advance(false);
        cx.notify();
    }
    /// Leaves every page, back to the folder or document beneath them.
    pub(super) fn close_pages(&mut self) {
        self.page = None;
        self.page_trail.clear();
    }
    /// The vault-relative folder holding `path`, unless it is the root.
    pub(crate) fn parent_label(&self, path: &std::path::Path) -> Option<String> {
        let parent = path.strip_prefix(self.root.as_ref()?).ok()?.parent()?;
        (!parent.as_os_str().is_empty()).then(|| parent.display().to_string())
    }
    pub(super) fn render_page(&self, page: Page, cx: &Context<Self>) -> AnyElement {
        let mut body = v_flex()
            .id("mobile-page")
            .size_full()
            .min_h_0()
            .overflow_y_scroll()
            .restrict_scroll_to_axis()
            .px(px(16.))
            .pb(px(16.))
            .gap(px(4.));
        // The top bar names the page.
        match page {
            Page::Library => body = body.child(self.vaults(cx)),
            Page::Drafts => return Self::recover_drafts(body, cx),
            Page::Settings => body = body.child(self.settings(cx)),
            Page::Theme => body = body.child(self.theme_page(cx)),
            Page::Fonts => body = body.child(self.fonts_page(cx)),
            Page::Font(role) => return Self::font_list(role, cx),
            Page::License => {
                body = body
                    .pt(px(12.))
                    .whitespace_normal()
                    .child(include_str!("../../../../LICENSE"))
                    .child(include_str!("../../../../LICENSING.md"));
            }
            Page::Notices => return Self::notice_list(cx),
            Page::Notice(ix) => {
                body = body
                    .pt(px(12.))
                    .whitespace_normal()
                    .children(NOTICES.get(ix).map(|n| n.1));
            }
        }
        body.into_any_element()
    }

    /// The vaults to switch to in one tap, the way to add one, and the
    /// read-only documentation apart from the vaults that hold notes.
    fn vaults(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let docs = super::super::DOCS.root();
        let switch = |root: PathBuf| {
            cx.listener(move |s: &mut Self, _: &gpui_kit::ClickEvent, w, cx| {
                if s.root.as_ref() == Some(&root) {
                    s.back(w, cx);
                } else {
                    s.switch_vault(root.clone(), false, w, cx);
                }
            })
        };
        #[cfg(any(target_os = "ios", target_os = "android"))]
        let vaults = self.recent_rows(cx);
        #[cfg(not(any(target_os = "ios", target_os = "android")))]
        let vaults: Vec<AnyElement> = Vec::new();
        let mut page = v_flex().pt(px(12.));
        if !vaults.is_empty() {
            page = page.child(group(vaults, cx));
        }
        #[cfg(any(target_os = "ios", target_os = "android"))]
        {
            page = page.child(Self::add_vault(cx));
        }
        let current = self.root.as_ref() == Some(&docs);
        page = page.child(section("Help", cx)).child(group(
            [vault_row(
                "vault-documentation",
                "Documentation",
                datalith_ui::icons::DatalithIcon::Book,
                Some("Read only"),
                current,
                cx,
            )
            .on_click(switch(docs))],
            cx,
        ));
        let drafts = datalith_vault::draft::pending_paths().map_or(0, |p| p.len());
        if drafts > 0 {
            page = page.child(section("Unsaved", cx)).child(group(
                [value_row(
                    "drafts",
                    Page::Drafts.title(),
                    Some((drafts.to_string(), None)),
                    cx,
                )
                .on_click(cx.listener(|s, _, w, cx| s.open_page(Page::Drafts, w, cx)))],
                cx,
            ));
        }
        page
    }

    fn recover_drafts(
        mut body: gpui_kit::Stateful<gpui_kit::Div>,
        cx: &Context<Self>,
    ) -> AnyElement {
        match datalith_vault::draft::pending_paths() {
            Ok(paths) if paths.is_empty() => {
                body = body.child(footnote("All edits are saved.", cx).pt(px(12.)));
            }
            Ok(paths) => {
                let mut rows = Vec::new();
                for (ix, path) in paths.into_iter().enumerate() {
                    // The folder tells apart two edits of files with one name.
                    let folder = path
                        .parent()
                        .and_then(std::path::Path::file_name)
                        .map(|f| f.to_string_lossy().into_owned());
                    let title = name(&path);
                    rows.push(
                        value_row(
                            gpui_kit::ElementId::from(("recover-draft", ix)),
                            title,
                            folder.map(|f| (f, None)),
                            cx,
                        )
                        .on_click(cx.listener(move |s, _, w, cx| {
                            if let Err(e) = s.recover_copy(&path, w, cx) {
                                s.message = Some(e.to_string());
                                cx.notify();
                            }
                        })),
                    );
                }
                body = body
                    .child(div().pt(px(12.)).child(group(rows, cx)))
                    .child(footnote(
                        "A tap saves a copy in the open vault and opens it.",
                        cx,
                    ));
            }
            Err(e) => body = body.child(footnote(e.to_string(), cx).pt(px(12.))),
        }
        body.into_any_element()
    }
    fn recover_copy(
        &mut self,
        path: &std::path::Path,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<()> {
        let root = self
            .root
            .clone()
            .filter(|root| !source::is_read_only(root))
            .ok_or_else(|| anyhow::anyhow!("Open a vault of your own to save a copy in"))?;
        let copy = datalith_vault::draft::Edit::open(path, String::new())?.copy_to(&root)?;
        self.open(copy, w, cx);
        Ok(())
    }

    /// Follows the system text size, when the system says it changed or
    /// when the app comes back from where it can be changed.
    pub(crate) fn system_text_size_changed(cx: &mut Context<Self>) {
        if Preferences::apply_size(cx) {
            cx.refresh_windows();
        }
    }

    /// The first launch opens the welcome note, as the desktop app does:
    /// something to read at once, and Back leads to the vault it starts.
    pub(super) fn open_welcome(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(welcome) = self.root.as_ref().map(|r| r.join("Welcome.md"))
            && self.in_vault(&welcome)
        {
            self.open(welcome, w, cx);
        }
    }

    /// Follows the system turning light or dark, for the Automatic variant.
    #[cfg_attr(not(target_os = "ios"), allow(dead_code))]
    pub(crate) fn system_appearance_changed(&self, w: &mut Window, cx: &mut Context<Self>) {
        self.preferences.apply_theme(w, cx);
        cx.notify();
    }

    /// One screen: what the app looks like, then what it is. Each row opens
    /// one thing; what has a single value shows it and opens nothing.
    fn settings(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let appearance = [
            value_row(
                "settings-theme",
                Page::Theme.title(),
                Some((self.theme_summary(), None)),
                cx,
            )
            .on_click(cx.listener(|s, _, w, cx| s.open_page(Page::Theme, w, cx))),
            page_link(Page::Fonts, cx),
        ];
        let about = [
            row(
                "version",
                "Version",
                Some((env!("CARGO_PKG_VERSION").to_owned(), None)),
                None,
                cx,
            ),
            page_link(Page::License, cx),
            page_link(Page::Notices, cx),
            // It leaves the app, so it ends with that sign, not a chevron.
            row(
                "source",
                "Source code",
                None,
                Some(IconName::ExternalLink),
                cx,
            )
            .on_click(|_, _, cx| {
                cx.open_url("https://github.com/mycelium-build/datalith-app");
            }),
        ];
        v_flex()
            .child(section("Appearance", cx))
            .child(group(appearance, cx))
            .child(section("Notes", cx))
            .child(group(
                [value_row(
                    "settings-note-mode",
                    "Open notes in",
                    Some((
                        if self.preferences.edit_notes {
                            "Editing"
                        } else {
                            "Reading"
                        }
                        .into(),
                        None,
                    )),
                    cx,
                )
                .on_click(cx.listener(|s, _, _, cx| s.show_note_mode(cx)))],
                cx,
            ))
            .child(section("About", cx))
            .child(group(about, cx))
    }
    fn show_note_mode(&mut self, cx: &mut Context<Self>) {
        use super::sheet::{Open, Pick, Purpose, Row, Sheet};
        let modes = [("Reading", false), ("Editing", true)];
        let rows = modes
            .iter()
            .map(|&(label, edit)| Row {
                label: label.into(),
                checked: self.preferences.edit_notes == edit,
                ..Row::default()
            })
            .collect();
        let sheet = Sheet {
            title: Some("Open notes in".into()),
            sections: vec![rows],
            ..Sheet::default()
        };
        self.present_sheet(
            Open::new(
                Purpose::NoteMode,
                sheet,
                modes.map(|(_, edit)| Pick::EditNotes(edit)).into(),
            ),
            cx,
        );
    }
    /// Every notice by name, a tap away from its text. The list is long, so
    /// only the rows on screen are built.
    fn notice_list(cx: &Context<Self>) -> AnyElement {
        let list = gpui_kit::uniform_list(
            "notices",
            NOTICES.len(),
            cx.processor(|_, range: std::ops::Range<usize>, _, cx| {
                range
                    .filter_map(|ix| NOTICES.get(ix).map(|n| (ix, n.0)))
                    .map(|(ix, name)| {
                        let page = Page::Notice(ix);
                        // One line each, even at large text: the rows of a
                        // virtual list share one height.
                        ListItem::new(("notice", ix))
                            .min_h(px(48.))
                            .px(px(12.))
                            .accessibility_label(name)
                            .child(
                                h_flex()
                                    .w_full()
                                    .gap(px(8.))
                                    .child(div().flex_1().min_w_0().truncate().child(name))
                                    .child(
                                        Icon::new(IconName::ChevronRight)
                                            .size(icon_size(cx))
                                            .text_color(cx.theme().muted_foreground),
                                    ),
                            )
                            .w_full()
                            .border_b_1()
                            .border_color(cx.theme().border)
                            .on_click(cx.listener(move |s, _, w, cx| s.open_page(page, w, cx)))
                    })
                    .collect()
            }),
        )
        .size_full();
        v_flex()
            .id("mobile-page")
            .size_full()
            .min_h_0()
            .px(px(12.))
            .pt(px(8.))
            .child(list)
            .into_any_element()
    }
}
fn page_link(page: Page, cx: &Context<Workspace>) -> ListItem {
    value_row(page.title(), page.title(), None, cx)
        .on_click(cx.listener(move |s, _, w, cx| s.open_page(page, w, cx)))
}

/// A section heading in a settings-style page.
pub(super) fn section(title: &'static str, cx: &Context<Workspace>) -> impl IntoElement + use<> {
    div()
        .px(px(12.))
        .pt(px(20.))
        .pb(px(6.))
        .text_sm()
        .text_color(cx.theme().muted_foreground)
        .child(title)
}

/// A muted line under a group, for the one thing its rows cannot say.
fn footnote(text: impl Into<gpui_kit::SharedString>, cx: &Context<Workspace>) -> gpui_kit::Div {
    div()
        .px(px(12.))
        .pt(px(4.))
        .text_sm()
        .text_color(cx.theme().muted_foreground)
        .whitespace_normal()
        .child(text.into())
}

/// The rows of a settings page, grouped on one rounded card with a line
/// between them, as iOS and Android settings show them.
pub(super) fn group(
    rows: impl IntoIterator<Item = impl IntoElement>,
    cx: &Context<Workspace>,
) -> gpui_kit::Div {
    let mut card = v_flex()
        .rounded(px(12.))
        .bg(cx.theme().group_box)
        .overflow_hidden();
    for (ix, row) in rows.into_iter().enumerate() {
        card = card.child(
            div()
                .when(ix > 0, |el| el.border_t_1().border_color(cx.theme().border))
                .child(row),
        );
    }
    card
}

/// A row that opens something: its title, an optional current value, then a
/// chevron. A value may name the family it is written in.
pub(super) fn value_row(
    id: impl Into<gpui_kit::ElementId>,
    title: impl Into<gpui_kit::SharedString>,
    value: Option<(String, Option<gpui_kit::SharedString>)>,
    cx: &Context<Workspace>,
) -> ListItem {
    row(id, title, value, Some(IconName::ChevronRight), cx)
}

/// The title, the value and the sign that ends a row. A row that only shows
/// a value opens nothing, so it ends with no sign.
fn row(
    id: impl Into<gpui_kit::ElementId>,
    title: impl Into<gpui_kit::SharedString>,
    value: Option<(String, Option<gpui_kit::SharedString>)>,
    end: Option<IconName>,
    cx: &Context<Workspace>,
) -> ListItem {
    let title = title.into();
    let label = value
        .as_ref()
        .map_or_else(|| title.clone(), |(v, _)| format!("{title}, {v}").into());
    // At accessibility text sizes a label and its value no longer fit side by
    // side: stack them, as iOS and Android settings do.
    let stacked = large_text(cx);
    let value = value.map(|(v, family)| {
        div()
            .when(!stacked, |el| el.max_w(gpui_kit::relative(0.55)).truncate())
            .when(stacked, gpui_kit::Styled::whitespace_normal)
            .when_some(family, Styled::font_family)
            .text_color(cx.theme().muted_foreground)
            .child(v)
    });
    let text = if stacked {
        v_flex()
            .flex_1()
            .min_w_0()
            .py(px(4.))
            .child(div().whitespace_normal().child(title))
            .children(value)
            .into_any_element()
    } else {
        h_flex()
            .flex_1()
            .min_w_0()
            .gap(px(8.))
            .child(div().flex_1().min_w_0().truncate().child(title))
            .children(value)
            .into_any_element()
    };
    ListItem::new(id)
        .min_h(px(48.))
        .px(px(12.))
        .accessibility_label(label)
        .child(
            h_flex()
                .w_full()
                .gap(px(8.))
                .child(text)
                .children(end.map(|icon| {
                    Icon::new(icon)
                        .size(icon_size(cx))
                        .text_color(cx.theme().muted_foreground)
                })),
        )
}

/// Whether text is at an accessibility size, where rows stack their parts.
/// The icons of a row grow with the text, more slowly: spacing stays in
/// points so that large text keeps the width for words.
pub(super) fn icon_size(cx: &Context<Workspace>) -> gpui_kit::Pixels {
    px((f32::from(cx.theme().font_size) * 0.6).max(18.))
}

fn large_text(cx: &Context<Workspace>) -> bool {
    datalith_ui::touch::accessibility_text(cx)
}

/// A vault in the Vaults page: a check marks the open one, a lock a read-only one.
fn vault_row(
    id: impl Into<gpui_kit::ElementId>,
    label: impl Into<gpui_kit::SharedString>,
    icon: impl Into<Icon>,
    detail: Option<&'static str>,
    current: bool,
    cx: &Context<Workspace>,
) -> ListItem {
    let label = label.into();
    let mut spoken = label.to_string();
    for part in detail.into_iter().chain(current.then_some("open")) {
        spoken = format!("{spoken}, {part}");
    }
    ListItem::new(id)
        .min_h(px(48.))
        .px(px(12.))
        .accessibility_label(spoken)
        .child(
            h_flex()
                .w_full()
                .gap(px(12.))
                .child(
                    icon.into()
                        .size(icon_size(cx))
                        .text_color(cx.theme().muted_foreground),
                )
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .py(px(4.))
                        // Large text wraps a long name rather than cut it.
                        .child(
                            div()
                                .when(!large_text(cx), gpui_kit::Styled::truncate)
                                .when(large_text(cx), gpui_kit::Styled::whitespace_normal)
                                .child(label),
                        )
                        .children(detail.map(|d| {
                            h_flex()
                                .gap(px(4.))
                                .text_sm()
                                .text_color(cx.theme().muted_foreground)
                                .child(
                                    Icon::new(datalith_ui::icons::DatalithIcon::Lock)
                                        .size(px(f32::from(icon_size(cx)) * 0.75)),
                                )
                                .child(d)
                        })),
                )
                .when(current, |row| {
                    row.child(
                        Icon::new(IconName::Check)
                            .size(icon_size(cx))
                            .text_color(cx.theme().primary),
                    )
                }),
        )
}

#[cfg(any(target_os = "ios", target_os = "android"))]
impl Workspace {
    /// The folders opened before, each a tap away, with its menu beside it.
    fn recent_rows(&self, cx: &Context<Self>) -> Vec<AnyElement> {
        let mut rows = Vec::new();
        for recent in &self.preferences.recent {
            let grant = recent.grant.clone();
            let id = recent.id.clone();
            let current = self.root.as_ref() == Some(&id);
            rows.push(
                vault_row(
                    gpui_kit::SharedString::from(format!("recent:{}", id.display())),
                    recent.label.clone(),
                    IconName::Folder,
                    None,
                    current,
                    cx,
                )
                .on_click(cx.listener(move |s, _, w, cx| s.open_recent(&grant, &id, w, cx)))
                .into_any_element(),
            );
        }
        rows
    }

    /// Opens a folder opened before. One whose access went stale asks for
    /// the folder again in the system's picker.
    pub(super) fn open_recent(
        &mut self,
        grant: &str,
        id: &std::path::Path,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.root.as_deref() != Some(id)
            && let Err(e) = self.open_bookmark(grant, false, w, cx)
        {
            self.message = Some(e.to_string());
            Self::pick_folder(w, cx);
            cx.notify();
        }
    }

    /// Forgets a recent vault from the switcher, which stays open without it.
    pub(super) fn remove_recent(
        &mut self,
        id: &std::path::Path,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.forget_folder(id, w, cx);
        self.redraw_vault_sheet(cx);
    }

    /// Redraws the vault switcher in place, while it is on screen.
    fn redraw_vault_sheet(&mut self, cx: &mut Context<Self>) {
        use super::sheet::Purpose;
        if !matches!(
            self.sheet.as_ref().map(|s| &s.purpose),
            Some(Purpose::Vaults)
        ) {
            return;
        }
        let (sheet, picks) = self.vault_sheet();
        if let Some(open) = self.sheet.as_mut() {
            let id = open.sheet.id;
            open.sheet = super::sheet::Sheet { id, ..sheet };
            open.sheet.dress(cx);
            open.picks = picks;
            if let Err(e) = crate::commands::update_sheet(&open.sheet) {
                self.message = Some(e.to_string());
            }
        }
        cx.notify();
    }

    /// Checks, away from the main thread, whether each recent vault can
    /// still be opened, then mutes in the switcher those that cannot. The
    /// switcher shows the last answers at once, and redraws with new ones.
    fn check_recent_vaults(&self, cx: &Context<Self>) {
        let grants: Vec<String> = self
            .preferences
            .recent
            .iter()
            .filter(|r| self.root.as_ref() != Some(&r.id))
            .map(|r| r.grant.clone())
            .collect();
        if grants.is_empty() {
            return;
        }
        cx.spawn(async move |this, cx| {
            let checked = cx
                .background_spawn(async move {
                    grants
                        .into_iter()
                        .map(|grant| {
                            let stale = !crate::external_folder::available(&grant);
                            (grant, stale)
                        })
                        .collect::<Vec<_>>()
                })
                .await;
            let _ = this.update(cx, |s, cx| {
                let mut changed = false;
                for (grant, stale) in checked {
                    changed |= if stale {
                        s.stale_vaults.insert(grant)
                    } else {
                        s.stale_vaults.remove(&grant)
                    };
                }
                if changed {
                    s.redraw_vault_sheet(cx);
                }
            });
        })
        .detach();
    }

    /// The system's folder picker, to open a folder as a vault.
    #[cfg_attr(target_os = "ios", allow(unused_variables))]
    pub(super) fn pick_folder(w: &Window, cx: &Context<Self>) {
        #[cfg(target_os = "ios")]
        crate::ios_folder::pick();
        #[cfg(target_os = "android")]
        Self::android_pick(w, cx);
    }

    /// Opens a folder of the device as a vault, through the system's picker.
    /// The line under it says what that does, since the picker only asks for
    /// a folder.
    fn add_vault(cx: &Context<Self>) -> impl IntoElement + use<> {
        #[cfg(target_os = "ios")]
        const WHERE: &str = "A folder in Files, such as iCloud Drive. Notes stay in it.";
        #[cfg(target_os = "android")]
        const WHERE: &str = "A folder on this device or a memory card. Notes stay in it.";
        let choose = ListItem::new("open-external")
            .min_h(px(48.))
            .px(px(12.))
            .accessibility_label("Open a folder as a vault")
            .child(
                h_flex()
                    .w_full()
                    .gap(px(12.))
                    .child(
                        Icon::new(IconName::Plus)
                            .size(icon_size(cx))
                            .text_color(cx.theme().primary),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .whitespace_normal()
                            .text_color(cx.theme().primary)
                            .child("Open a folder as a vault"),
                    ),
            );
        #[cfg(target_os = "ios")]
        let choose = choose.on_click(|_, _, _| crate::ios_folder::pick());
        #[cfg(target_os = "android")]
        let choose = choose.on_click(cx.listener(|_, _, w, cx| Self::android_pick(w, cx)));
        v_flex()
            .pt(px(12.))
            .child(group([choose], cx))
            .child(footnote(WHERE, cx))
    }
    pub(super) fn forget_folder(
        &mut self,
        id: &std::path::Path,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(ix) = self.preferences.recent.iter().position(|r| r.id == id) else {
            return;
        };
        let recent = self.preferences.recent.remove(ix);
        self.stale_vaults.remove(&recent.grant);
        // The vault on screen goes: the one used before it opens, else the
        // documentation.
        if self.root.as_deref() == Some(id) {
            let next = self.preferences.recent.first().map(|r| r.grant.clone());
            let opened = next.is_some_and(|grant| self.open_bookmark(&grant, false, w, cx).is_ok());
            if !opened {
                self.switch_vault(super::super::DOCS.root(), false, w, cx);
            }
        }
        if self.preferences.bookmark.as_ref() == Some(&recent.grant) {
            self.preferences.bookmark = None;
        }
        #[cfg(target_os = "android")]
        if let Err(e) = crate::android_folder::release(&recent.grant) {
            self.message = Some(e.to_string());
        }
        self.save_preferences(cx);
    }
    #[cfg(target_os = "android")]
    fn android_pick(w: &Window, cx: &Context<Self>) {
        let result = crate::android_folder::pick();
        cx.spawn_in(w, async move |this, cx| {
            let picked = match result {
                Ok(receiver) => receiver
                    .await
                    .unwrap_or_else(|_| Err(anyhow::anyhow!("Folder picker closed"))),
                Err(e) => Err(e),
            };
            let _ = this.update_in(cx, |s, w, cx| {
                if let Err(e) = picked.and_then(|grant| {
                    grant.map_or(Ok(()), |grant| s.open_bookmark(&grant, false, w, cx))
                }) {
                    s.message = Some(e.to_string());
                    cx.notify();
                }
            });
        })
        .detach();
    }
    pub(super) fn restore_external(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<bool> {
        if self.preferences.external_active
            && let Some(bookmark) = self.preferences.bookmark.clone()
        {
            self.open_bookmark(&bookmark, true, w, cx)?;
            return Ok(true);
        }
        Ok(false)
    }
    #[cfg(target_os = "ios")]
    pub(crate) fn receive_folder(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(result) = crate::ios_folder::take()
            && let Err(e) = result.and_then(|bookmark| self.open_bookmark(&bookmark, false, w, cx))
        {
            self.message = Some(e.to_string());
            cx.notify();
        }
    }
    fn open_bookmark(
        &mut self,
        bookmark: &str,
        restore: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<()> {
        let folder = crate::external_folder::Folder::resolve(bookmark)?;
        self.switch_vault(folder.path.clone(), restore, w, cx);
        anyhow::ensure!(
            self.root.as_ref() == Some(&folder.path),
            "Could not open external vault"
        );
        self.stale_vaults.remove(bookmark);
        self.stale_vaults.remove(&folder.bookmark);
        self.preferences.used_recent(RecentFolder {
            grant: folder.bookmark.clone(),
            id: folder.path.clone(),
            label: folder.label.clone(),
        });
        self.preferences.bookmark = Some(folder.bookmark.clone());
        self.external = Some(folder);
        self.save_preferences(cx);
        Ok(())
    }
}

impl Workspace {
    /// The vault switcher, a sheet from the vault's name atop the sidebar:
    /// the documentation first, then the vaults that hold notes, the current
    /// one checked, then the system's folder picker. Edits that could not be
    /// saved wait at the end, when there are any.
    pub(crate) fn show_vaults(&mut self, cx: &mut Context<Self>) {
        use super::sheet::{Open, Purpose};
        let (sheet, picks) = self.vault_sheet();
        self.present_sheet(Open::new(Purpose::Vaults, sheet, picks), cx);
        #[cfg(any(target_os = "ios", target_os = "android"))]
        self.check_recent_vaults(cx);
    }

    fn vault_sheet(&self) -> (super::sheet::Sheet, Vec<super::sheet::Pick>) {
        use super::sheet::{Pick, Row, Sheet, pixel_icon};
        let vault = |label: String, icon: &str, current: bool| Row {
            label,
            icon: pixel_icon(icon),
            checked: current,
            ..Row::default()
        };
        let docs = super::super::DOCS;
        let docs_root = docs.root();
        let mut picks = vec![Pick::Vault(docs_root.clone())];
        let mut sections = vec![vec![Row {
            locked: true,
            ..vault(
                docs.name().to_owned(),
                "book",
                self.root.as_ref() == Some(&docs_root),
            )
        }]];
        // The vaults that hold notes, the last used first, then the
        // system's folder picker.
        #[cfg(any(target_os = "ios", target_os = "android"))]
        {
            let mut notes = Vec::new();
            for recent in &self.preferences.recent {
                let current = self.root.as_ref() == Some(&recent.id);
                notes.push(Row {
                    removable: true,
                    // Its access went stale: a tap asks for the folder again
                    // in the system's picker.
                    muted: !current && self.stale_vaults.contains(&recent.grant),
                    ..vault(recent.label.clone(), "folder", current)
                });
                picks.push(Pick::Recent {
                    grant: recent.grant.clone(),
                    id: recent.id.clone(),
                });
            }
            if !notes.is_empty() {
                sections.push(notes);
            }
            sections.push(vec![Row {
                label: "Open a folder…".into(),
                icon: pixel_icon("folder-plus"),
                ..Row::default()
            }]);
            picks.push(Pick::OpenFolder);
        }
        let drafts = datalith_vault::draft::pending_paths().map_or(0, |p| p.len());
        if drafts > 0 {
            sections.push(vec![Row {
                label: format!("{} ({drafts})", Page::Drafts.title()),
                icon: pixel_icon("triangle-alert"),
                ..Row::default()
            }]);
            picks.push(Pick::Drafts);
        }
        (
            Sheet {
                sections,
                ..Sheet::default()
            },
            picks,
        )
    }

    pub fn open_link(&mut self, url: &str, w: &mut Window, cx: &mut Context<Self>) {
        use datalith_core::deeplink::{DeepLink, parse, resolve_in_vault};
        let Some(DeepLink::OpenNote { vault, path }) = parse(url) else {
            return;
        };
        let docs = super::super::DOCS;
        let mut candidates = Vec::new();
        if vault == docs.name() || vault == docs.id() {
            candidates.push((docs.root(), None::<String>));
        }
        for recent in &self.preferences.recent {
            if recent.label == vault || recent.id.to_str() == Some(&vault) {
                candidates.push((recent.id.clone(), Some(recent.grant.clone())));
            }
        }
        let result = (|| -> anyhow::Result<()> {
            let [(root, grant)] = candidates.as_slice() else {
                anyhow::bail!(
                    "Cannot uniquely identify the vault ‘{vault}’. Open it from Library."
                );
            };
            let target = resolve_in_vault(root, &path)
                .ok_or_else(|| anyhow::anyhow!("Invalid note path"))?;
            if self.root.as_ref() != Some(root) {
                #[cfg(any(target_os = "ios", target_os = "android"))]
                if let Some(grant) = grant {
                    self.open_bookmark(grant, false, w, cx)?;
                } else {
                    self.switch_vault(root.clone(), false, w, cx);
                }
                #[cfg(not(any(target_os = "ios", target_os = "android")))]
                {
                    let _ = grant;
                    self.switch_vault(root.clone(), false, w, cx);
                }
            }
            anyhow::ensure!(
                self.root.as_ref() == Some(root) && self.in_vault(&target),
                "Cannot open ‘{path}’"
            );
            self.open(target, w, cx);
            Ok(())
        })();
        if let Err(e) = result {
            self.message = Some(e.to_string());
            cx.notify();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notices_list_each_section_by_name_without_the_introduction() {
        let file = "# Notices\n\nIntro.\n\n## Assets\n\n### Icons\n\nMIT\n\n### Font\nOFL\n";
        assert_eq!(notices(file), [("Icons", "MIT"), ("Font", "OFL")]);
        assert!(NOTICES.len() > 100);
        assert!(
            NOTICES
                .iter()
                .all(|(name, text)| !name.is_empty() && !text.is_empty())
        );
    }

    #[test]
    fn the_vault_used_last_comes_first() {
        let folder = |name: &str| RecentFolder {
            grant: format!("grant:{name}"),
            id: PathBuf::from(format!("/{name}")),
            label: name.to_owned(),
        };
        let order = |prefs: &Preferences| -> Vec<String> {
            prefs.recent.iter().map(|r| r.label.clone()).collect()
        };
        let mut prefs = Preferences::default();
        prefs.used_recent(folder("Notes"));
        prefs.used_recent(folder("Work"));
        assert_eq!(order(&prefs), ["Work", "Notes"]);
        prefs.used_recent(folder("Notes"));
        assert_eq!(order(&prefs), ["Notes", "Work"]);
        // A renewed grant for the same folder is the same vault.
        prefs.used_recent(RecentFolder {
            grant: "grant:renewed".into(),
            ..folder("Work")
        });
        assert_eq!(order(&prefs), ["Work", "Notes"]);
        assert_eq!(
            prefs.recent.first().map(|r| r.grant.as_str()),
            Some("grant:renewed")
        );
    }

    #[test]
    fn older_preferences_keep_their_theme_and_gain_session_storage() -> anyhow::Result<()> {
        // A text size chosen in an older version is read without error and ignored.
        let prefs: Preferences = serde_json::from_str(
            r#"{"theme":"Catppuccin","text_size":20,"system_text":false,"folder":"Notes"}"#,
        )?;
        anyhow::ensure!(prefs.theme == "Catppuccin");
        anyhow::ensure!(prefs.folder == PathBuf::from("Notes"));
        anyhow::ensure!(
            prefs.sessions.is_empty() && prefs.fonts.is_empty() && prefs.variant.is_none()
        );
        anyhow::ensure!(!serde_json::to_string(&prefs)?.contains("text_size"));
        Ok(())
    }

    #[test]
    fn every_bundled_variant_can_be_selected_and_owns_its_font_preferences() {
        assert_eq!(THEMES.len(), datalith_ui::themes::THEME_SETS.len());
        let mut names = std::collections::BTreeSet::new();
        for set in THEMES.iter() {
            assert!(!set.themes.is_empty());
            for config in &set.themes {
                assert!(
                    names.insert(config.name.to_string()),
                    "Duplicate theme variant {}",
                    config.name
                );
            }
        }
    }
}
