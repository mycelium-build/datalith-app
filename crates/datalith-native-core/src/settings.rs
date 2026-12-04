//! Settings and theming (S8C): the pages of the schema (§12.4), the theme gallery, fonts,
//! licences, and the resolved appearance both shells draw with (`ThemeView`).
//!
//! Themes are the desktop's files (`assets/themes`), read and resolved by
//! `datalith_core::theme`; slots and the System · Light · Dark preference follow
//! `datalith_core::theme::slots`. A shell holds no theme, no font list and no licence text.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use datalith_core::theme::color::Rgba;
use datalith_core::theme::document::{self, ThemeFamilyDoc, ThemeVariantDoc};
use datalith_core::theme::slots::{self as theme_slots, ThemeKind, ThemePreference};

use crate::IconId;
use crate::catalog::{
    self, CommandId, FontRole, ScreenId, SettingId, SettingKind, SettingSpec, SettingValue,
    SettingsPageId,
};
use crate::strings::{self, TextId};
use crate::update::{Outbox, State, mark_prefs_dirty};
use crate::view::{Effect, ToastKind};

/// Heading levels 1 to 6, in per cent of the body text: the size both readers and both editors
/// give a heading (28, 22 and 18 points over a 16-point body).
pub const HEADING_SCALE: [u16; 6] = [175, 138, 113, 113, 113, 113];

/// The theme's colours, resolved (`0xRRGGBBAA`): gpui-component's tokens as the desktop resolves
/// them, then the surfaces the apps derive from them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, uniffi::Record)]
pub struct ThemeColors {
    pub background: u32,
    pub foreground: u32,
    pub border: u32,
    /// An input's border.
    pub input: u32,
    /// A muted surface (`muted.background`).
    pub muted: u32,
    /// Muted text.
    pub muted_foreground: u32,
    pub primary: u32,
    pub primary_foreground: u32,
    pub secondary: u32,
    pub accent: u32,
    pub link: u32,
    /// Selected text and rows; its alpha is at most 0.3.
    pub selection: u32,
    pub caret: u32,
    pub success: u32,
    pub warning: u32,
    pub danger: u32,
    pub info: u32,
    pub sidebar: u32,
    pub sidebar_foreground: u32,
    pub sidebar_border: u32,
    pub sidebar_accent: u32,
    /// Sheets, menus and grouped rows.
    pub popover: u32,
    pub title_bar: u32,
    pub title_bar_border: u32,
    /// The scrim over the content behind a drawer or a sheet.
    pub overlay: u32,
    /// Derived: the bottom bar's surface, the background 6 % towards the text at 92 %.
    pub bar: u32,
    /// Derived: a hairline divider, the text at 10 %.
    pub hairline: u32,
    /// Derived: faint text and glyphs, the text at 22 %.
    pub faint: u32,
}

impl ThemeColors {
    fn of(variant: &ThemeVariantDoc) -> Self {
        let resolved = variant.resolved();
        let get = |field: &str| resolved.get(field).copied().unwrap_or_default();
        let foreground = get("foreground");
        let with_alpha = |color: Rgba, alpha: f32| Rgba { a: alpha, ..color };
        Self {
            background: get("background").to_u32(),
            foreground: foreground.to_u32(),
            border: get("border").to_u32(),
            input: get("input").to_u32(),
            muted: get("muted").to_u32(),
            muted_foreground: get("muted_foreground").to_u32(),
            primary: get("primary").to_u32(),
            primary_foreground: get("primary_foreground").to_u32(),
            secondary: get("secondary").to_u32(),
            accent: get("accent").to_u32(),
            link: get("link").to_u32(),
            selection: get("selection").to_u32(),
            caret: get("caret").to_u32(),
            success: get("success").to_u32(),
            warning: get("warning").to_u32(),
            danger: get("danger").to_u32(),
            info: get("info").to_u32(),
            sidebar: get("sidebar").to_u32(),
            sidebar_foreground: get("sidebar_foreground").to_u32(),
            sidebar_border: get("sidebar_border").to_u32(),
            sidebar_accent: get("sidebar_accent").to_u32(),
            popover: get("popover").to_u32(),
            title_bar: get("title_bar").to_u32(),
            title_bar_border: get("title_bar_border").to_u32(),
            overlay: get("overlay").to_u32(),
            bar: with_alpha(get("background").lerp(foreground, 0.06), 0.92).to_u32(),
            hairline: with_alpha(foreground, 0.10).to_u32(),
            faint: with_alpha(foreground, 0.22).to_u32(),
        }
    }
}

/// The five font families offered on both platforms (§11).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum FontFace {
    /// SF Pro; the device's sans.
    Sans,
    /// New York; the device's serif.
    Serif,
    /// SF Mono; the device's monospace.
    Mono,
    /// Pixeloid Sans, from `assets/fonts`.
    Pixeloid,
}

/// The family per role.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, uniffi::Record)]
pub struct FontFaces {
    pub interface: FontFace,
    pub reading: FontFace,
    pub headings: FontFace,
    pub code: FontFace,
}

impl Default for FontFaces {
    fn default() -> Self {
        Self {
            interface: FontFace::Sans,
            reading: FontFace::Sans,
            headings: FontFace::Pixeloid,
            code: FontFace::Mono,
        }
    }
}

/// One theme variant, resolved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Variant {
    pub name: String,
    /// Its name in its family's card: the suffix after the family's name, else Light or Dark.
    pub label: String,
    pub kind: ThemeKind,
    pub colors: ThemeColors,
    pub doc: ThemeVariantDoc,
}

/// A theme family, built in or imported.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Family {
    pub name: String,
    pub custom: bool,
    pub variants: Vec<Variant>,
    /// An import's normalized file, as `prefs.json` keeps it.
    pub source: Option<String>,
}

impl Family {
    fn of(doc: ThemeFamilyDoc, custom: bool) -> Self {
        let variants = doc
            .variants
            .into_iter()
            .map(|variant| Variant {
                label: variant
                    .name
                    .strip_prefix(&format!("{} ", doc.name))
                    .map_or_default(str::to_owned),
                name: variant.name.clone(),
                kind: variant.kind,
                colors: ThemeColors::of(&variant),
                doc: variant,
            })
            .collect();
        Self {
            name: doc.name,
            custom,
            variants,
            source: custom.then_some(doc.source),
        }
    }
}

/// The built-in families, Datalith first, resolved once.
static BUILT_IN: LazyLock<Vec<Family>> = LazyLock::new(|| {
    document::built_ins()
        .into_iter()
        .map(|doc| Family::of(doc, false))
        .collect()
});

/// The imported families of `prefs.json`'s `themes`, in order; a file that no longer reads is
/// skipped.
#[must_use]
pub fn imported(sources: &[String]) -> Vec<Family> {
    let mut families: Vec<Family> = Vec::new();
    for source in sources {
        let names: Vec<String> = BUILT_IN
            .iter()
            .chain(&families)
            .map(|family| family.name.clone())
            .collect();
        let variants: Vec<String> = BUILT_IN
            .iter()
            .chain(&families)
            .flat_map(|family| family.variants.iter().map(|variant| variant.name.clone()))
            .collect();
        if let Ok(doc) = document::read(source, &names, &variants, true) {
            families.push(Family::of(doc, true));
        }
    }
    families
}

/// Every family: the imported ones, then the built-in ones.
fn families(state: &State) -> impl Iterator<Item = &Family> {
    state.themes.iter().chain(BUILT_IN.iter())
}

fn variant<'a>(state: &'a State, name: &str) -> Option<&'a Variant> {
    families(state)
        .flat_map(|family| &family.variants)
        .find(|variant| variant.name == name)
}

/// System · Light · Dark, from the schema's `theme.mode`.
#[must_use]
pub fn preference(state: &State) -> ThemePreference {
    ThemePreference::from_name(
        state
            .prefs
            .as_ref()
            .and_then(|prefs| prefs.settings.get(key(SettingId::ThemeMode)))
            .map(String::as_str),
    )
}

fn key(id: SettingId) -> &'static str {
    spec(id).map_or_default(|spec| spec.key)
}

fn spec(id: SettingId) -> Option<&'static SettingSpec> {
    catalog::SETTINGS.iter().find(|spec| spec.id == id)
}

/// The variant a slot holds (`datalith_core::theme::slots`), resolved.
fn slot(state: &State, kind: ThemeKind) -> &Variant {
    let saved = state.prefs.as_ref().and_then(|prefs| match kind {
        ThemeKind::Light => prefs.theme_light.as_deref(),
        ThemeKind::Dark => prefs.theme_dark.as_deref(),
    });
    let name = theme_slots::resolve_slot(saved, kind, |name| {
        variant(state, name).map(|variant| variant.kind)
    });
    variant(state, &name)
        .or_else(|| {
            BUILT_IN
                .iter()
                .flat_map(|family| &family.variants)
                .find(|variant| variant.kind == kind)
        })
        .unwrap_or_else(|| fallback(kind))
}

/// A variant for a build whose built-in themes failed to read: gpui-component's defaults.
fn fallback(kind: ThemeKind) -> &'static Variant {
    static FALLBACK: LazyLock<[Variant; 2]> = LazyLock::new(|| {
        ThemeKind::ALL.map(|kind| {
            let doc = ThemeVariantDoc {
                name: kind.default_variant().to_owned(),
                kind,
                colors: BTreeMap::new(),
                fonts: theme_slots::FontSettings::default(),
            };
            Variant {
                name: doc.name.clone(),
                label: String::new(),
                kind,
                colors: ThemeColors::of(&doc),
                doc,
            }
        })
    });
    let [light, dark] = &*FALLBACK;
    if kind.is_dark() { dark } else { light }
}

/// The slot in use.
fn current_kind(state: &State) -> ThemeKind {
    preference(state).kind(state.system_dark)
}

const fn core_role(role: FontRole) -> theme_slots::FontRole {
    match role {
        FontRole::Interface => theme_slots::FontRole::Interface,
        FontRole::Reading => theme_slots::FontRole::Reading,
        FontRole::Headings => theme_slots::FontRole::Headings,
        FontRole::Code => theme_slots::FontRole::Code,
    }
}

/// A family the theme names, as one of the five; `None` when it names another.
fn theme_face(name: Option<&str>) -> Option<FontFace> {
    match name?.trim().to_ascii_lowercase().as_str() {
        "system sans" | "sans-serif" | "sans" | "sf pro" | ".systemuifont" => Some(FontFace::Sans),
        "system serif" | "serif" | "new york" => Some(FontFace::Serif),
        "system monospace" | "monospace" | "mono" | "sf mono" | "menlo" => Some(FontFace::Mono),
        "pixeloid sans" | "pixeloid" => Some(FontFace::Pixeloid),
        _ => None,
    }
}

/// The family a role gets from its theme: the theme's, else Reading follows Interface, Headings
/// are Pixeloid Sans, Code is monospace and Interface sans.
fn default_face(variant: &Variant, role: FontRole) -> FontFace {
    if let Some(face) = theme_face(variant.doc.fonts.family(core_role(role))) {
        return face;
    }
    match role {
        FontRole::Interface => FontFace::Sans,
        FontRole::Reading => default_face(variant, FontRole::Interface),
        FontRole::Headings => FontFace::Pixeloid,
        FontRole::Code => FontFace::Mono,
    }
}

/// A family's key in `prefs.json`, its label, and its face (`None`: the theme's default).
const FAMILIES: [(&str, TextId, Option<FontFace>); 5] = [
    ("default", TextId::SettingFontDefault, None),
    ("sans", TextId::SettingFontSans, Some(FontFace::Sans)),
    ("serif", TextId::SettingFontSerif, Some(FontFace::Serif)),
    ("mono", TextId::SettingFontMono, Some(FontFace::Mono)),
    (
        "pixeloid",
        TextId::SettingFontPixeloid,
        Some(FontFace::Pixeloid),
    ),
];

/// The family chosen for `role` on `variant`: its key, "default" when none was.
fn chosen<'a>(state: &'a State, variant: &Variant, role: FontRole) -> &'a str {
    state
        .prefs
        .as_ref()
        .and_then(|prefs| prefs.fonts.get(&variant.name))
        .and_then(|roles| roles.get(core_role(role).key()))
        .map(String::as_str)
        .filter(|key| FAMILIES.iter().any(|(known, ..)| known == key))
        .unwrap_or("default")
}

fn face(state: &State, variant: &Variant, role: FontRole) -> FontFace {
    let key = chosen(state, variant, role);
    FAMILIES
        .iter()
        .find(|(known, ..)| *known == key)
        .and_then(|(_, _, face)| *face)
        .unwrap_or_else(|| default_face(variant, role))
}

fn fonts(state: &State, variant: &Variant) -> FontFaces {
    FontFaces {
        interface: face(state, variant, FontRole::Interface),
        reading: face(state, variant, FontRole::Reading),
        headings: face(state, variant, FontRole::Headings),
        code: face(state, variant, FontRole::Code),
    }
}

/// Resolved appearance (§2.3).
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, uniffi::Record)]
pub struct ThemeView {
    pub dark: bool,
    /// The preference is System: the shell lets the OS appearance through and reports its
    /// changes (`SystemAppearanceChanged`); otherwise it forces `dark`.
    pub follows_system: bool,
    /// The variant in use.
    pub variant: String,
    pub colors: ThemeColors,
    pub fonts: FontFaces,
    /// Heading levels 1 to 6, in per cent of the body text size.
    pub heading_scale: Vec<u16>,
}

/// The appearance in use.
#[must_use]
pub fn theme_view(state: &State) -> ThemeView {
    let kind = current_kind(state);
    let variant = slot(state, kind);
    ThemeView {
        dark: kind.is_dark(),
        follows_system: preference(state) == ThemePreference::System,
        variant: variant.name.clone(),
        colors: variant.colors,
        fonts: fonts(state, variant),
        heading_scale: HEADING_SCALE.to_vec(),
    }
}

listed_enum! {
/// How a settings row is drawn and answered (a closed kind): each shell's `SettingControl`
/// registry file draws every variant, in one place.
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum SettingControl {
    /// A picker or a segmented control, as the shell chooses: answered with `SettingSet`.
    Choice { options: Vec<SettingChoice> },
    /// Opens a page: answered with `SettingsPagePushed`.
    Navigate { page: SettingsPageId },
    /// Opens outside the app.
    Link { url: String },
    /// A value; a long press copies it when `copyable`.
    Info { copyable: bool },
    /// Runs a catalog command: answered with `Action::Command`.
    Run { command: CommandId, icon: IconId },
    /// Theme cards: a tap on a variant sends `ThemeVariantApplied`, a removable family's remove
    /// sends `ThemeRemoved`. Content of the page, not entries of the walk.
    ThemeGallery { families: Vec<ThemeFamilyView> },
    /// The five families, each drawn in its face: answered with `SettingSet`.
    FontFamily { options: Vec<FontChoice> },
    /// The licences, Datalith's first: each opens its text (`App::licence_text`). Content of the
    /// page, not entries of the walk.
    LicenceList { licences: Vec<LicenceRow> },
}
}

/// One option of a choice.
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Record)]
pub struct SettingChoice {
    /// Sent back in `SettingSet`.
    pub key: String,
    pub label: String,
    pub selected: bool,
}

/// One family of a font role.
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Record)]
pub struct FontChoice {
    pub key: String,
    pub label: String,
    /// The face it draws with: for Default, the theme's.
    pub face: FontFace,
    pub selected: bool,
}

/// A family of the gallery.
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Record)]
pub struct ThemeFamilyView {
    pub name: String,
    /// An imported family: `ThemeRemoved` removes it.
    pub removable: bool,
    /// The name of its remove action.
    pub remove_label: String,
    /// The variants the appearance offers: all under System, else those of the forced one.
    pub variants: Vec<ThemeVariantView>,
    /// The variant the card opens on: the one applied for the appearance in use, else one applied,
    /// else the first.
    pub shown: String,
}

/// A variant of a gallery card.
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Record)]
pub struct ThemeVariantView {
    pub name: String,
    /// Its chip in the card: the suffix after the family's name, else Light or Dark.
    pub label: String,
    /// The name of the card's action ("Use Gruvbox Dark") and of the chip's ("Preview …").
    pub apply_label: String,
    pub preview_label: String,
    pub dark: bool,
    /// In its slot.
    pub applied: bool,
    pub colors: ThemeColors,
    pub fonts: FontFaces,
}

/// A licence of the list.
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Record)]
pub struct LicenceRow {
    /// Its id for `App::licence_text`.
    pub key: String,
    pub title: String,
}

/// A row of a settings page.
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Record)]
pub struct SettingRow {
    pub id: SettingId,
    /// The setting's stable key: the accessibility identifier or test tag.
    pub key: String,
    pub label: String,
    pub value_text: Option<String>,
    pub enabled: bool,
    pub control: SettingControl,
}

/// Rows under one heading.
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Record)]
pub struct SettingsGroup {
    pub title: Option<String>,
    pub rows: Vec<SettingRow>,
}

/// A page of Settings.
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Record)]
pub struct SettingsPage {
    pub page: SettingsPageId,
    /// The page's screen key: the accessibility identifier or test tag of the page.
    pub key: String,
    /// The walk surface its entry rows sit in.
    pub surface_key: String,
    pub title: String,
    pub groups: Vec<SettingsGroup>,
}

/// Every page of Settings (§2.3); the pages open are `ShellView::settings`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, uniffi::Record)]
pub struct SettingsView {
    pub pages: Vec<SettingsPage>,
}

impl SettingsPageId {
    /// The screen that shows the page.
    #[must_use]
    pub const fn screen(self) -> ScreenId {
        match self {
            Self::Root => ScreenId::SettingsRoot,
            Self::Theme => ScreenId::SettingsTheme,
            Self::Fonts => ScreenId::SettingsFonts,
            Self::Licences => ScreenId::SettingsLicences,
        }
    }
}

/// The pages open over a screen of Settings, root first.
#[must_use]
pub fn stack_for(screen: ScreenId) -> Vec<SettingsPageId> {
    SettingsPageId::ALL
        .iter()
        .copied()
        .find(|page| page.screen() == screen)
        .map_or_else(Vec::new, |page| {
            if page == SettingsPageId::Root {
                vec![page]
            } else {
                vec![SettingsPageId::Root, page]
            }
        })
}

/// What the app shows as its version: the release and the commit it was built from.
#[must_use]
pub fn version_text() -> String {
    let commit = env!("DATALITH_COMMIT");
    if commit.is_empty() {
        env!("CARGO_PKG_VERSION").to_owned()
    } else {
        format!("{} ({commit})", env!("CARGO_PKG_VERSION"))
    }
}

/// The release's tag on GitHub.
#[must_use]
pub fn release_tag() -> String {
    option_env!("DATALITH_RELEASE_TAG")
        .map_or_else(|| format!("v{}", env!("CARGO_PKG_VERSION")), str::to_owned)
}

/// The Settings slice.
#[must_use]
pub fn view(state: &State) -> SettingsView {
    SettingsView {
        pages: SettingsPageId::ALL
            .iter()
            .map(|page| page_view(state, *page))
            .collect(),
    }
}

fn page_view(state: &State, page: SettingsPageId) -> SettingsPage {
    let locale = &state.config.locale;
    let mut specs: Vec<&SettingSpec> = catalog::SETTINGS
        .iter()
        .filter(|spec| spec.page == page)
        .collect();
    specs.sort_by_key(|spec| spec.order);
    let mut groups: Vec<(Option<TextId>, Vec<SettingRow>)> = Vec::new();
    for spec in specs {
        let row = row(state, spec);
        match groups.last_mut() {
            Some((group, rows)) if *group == spec.group => rows.push(row),
            _ => groups.push((spec.group, vec![row])),
        }
    }
    let screen = page.screen();
    SettingsPage {
        page,
        key: screen.key().to_owned(),
        surface_key: screen
            .surfaces()
            .first()
            .map_or_default(|surface| surface.key().to_owned()),
        title: strings::text(page.title(), locale).to_owned(),
        groups: groups
            .into_iter()
            .map(|(title, rows)| SettingsGroup {
                title: title.map(|title| strings::text(title, locale).to_owned()),
                rows,
            })
            .collect(),
    }
}

/// The stored choice of a `Choice` setting, else its default.
fn choice(state: &State, spec: &SettingSpec) -> String {
    let stored = state
        .prefs
        .as_ref()
        .and_then(|prefs| prefs.settings.get(spec.key));
    match (stored, spec.default) {
        (Some(value), _) => value.clone(),
        (None, SettingValue::Choice(key)) => key.to_owned(),
        (None, SettingValue::None) => String::new(),
    }
}

/// The variant the Fonts page edits: the one chosen there, else the one in use.
fn edited(state: &State) -> &Variant {
    slot(
        state,
        state.fonts_variant.unwrap_or_else(|| current_kind(state)),
    )
}

#[expect(clippy::too_many_lines, reason = "one arm per kind of row")]
fn row(state: &State, spec: &SettingSpec) -> SettingRow {
    let locale = &state.config.locale;
    let text = |id: TextId| strings::text(id, locale).to_owned();
    let (value_text, control) = match spec.kind {
        SettingKind::Choice { options } => {
            let selected = if spec.id == SettingId::FontsVariant {
                if edited(state).kind.is_dark() {
                    "dark".to_owned()
                } else {
                    "light".to_owned()
                }
            } else {
                choice(state, spec)
            };
            let options: Vec<SettingChoice> = options
                .iter()
                .map(|option| SettingChoice {
                    key: option.key.to_owned(),
                    // The Fonts page names the variants themselves.
                    label: if spec.id == SettingId::FontsVariant {
                        slot(state, ThemeKind::from_dark(option.key == "dark"))
                            .name
                            .clone()
                    } else {
                        text(option.label)
                    },
                    selected: option.key == selected,
                })
                .collect();
            let value = options
                .iter()
                .find(|option| option.selected)
                .map(|option| option.label.clone());
            (value, SettingControl::Choice { options })
        }
        SettingKind::Navigate { page } => {
            let value = (spec.id == SettingId::AppearanceTheme).then(|| {
                let current = slot(state, current_kind(state));
                let family = families(state)
                    .find(|family| family.variants.iter().any(|v| v.name == current.name))
                    .map_or_else(|| current.name.clone(), |family| family.name.clone());
                let mode = spec_choice_label(state, SettingId::ThemeMode);
                strings::format(
                    TextId::SettingThemeValue,
                    locale,
                    &[("family", &family), ("mode", &mode)],
                )
            });
            (value, SettingControl::Navigate { page })
        }
        SettingKind::Link { url } => {
            let url = if spec.id == SettingId::AboutSource {
                format!("{url}{}", release_tag())
            } else {
                url.to_owned()
            };
            (None, SettingControl::Link { url })
        }
        SettingKind::Info { copyable } => {
            let value = (spec.id == SettingId::AboutVersion).then(version_text);
            (value, SettingControl::Info { copyable })
        }
        SettingKind::Run { command } => (
            None,
            SettingControl::Run {
                command,
                icon: command.spec().icon,
            },
        ),
        SettingKind::ThemeGallery => {
            let custom = spec.id == SettingId::ThemeCustom;
            (
                None,
                SettingControl::ThemeGallery {
                    families: gallery(state, custom),
                },
            )
        }
        SettingKind::FontFamily { role } => {
            let variant = edited(state);
            let key = chosen(state, variant, role);
            let default = default_face(variant, role);
            let options: Vec<FontChoice> = FAMILIES
                .iter()
                .map(|(family, label, face)| FontChoice {
                    key: (*family).to_owned(),
                    label: text(*label),
                    face: face.unwrap_or(default),
                    selected: *family == key,
                })
                .collect();
            let value = if key == "default" {
                let face = FAMILIES
                    .iter()
                    .find(|(_, _, face)| *face == Some(default))
                    .map_or_default(|(_, label, _)| text(*label));
                strings::format(TextId::SettingFontDefaultValue, locale, &[("face", &face)])
            } else {
                options
                    .iter()
                    .find(|option| option.selected)
                    .map_or_default(|option| option.label.clone())
            };
            (Some(value), SettingControl::FontFamily { options })
        }
        SettingKind::LicenceList => (
            None,
            SettingControl::LicenceList {
                licences: LICENCES
                    .iter()
                    .map(|licence| LicenceRow {
                        key: licence.title.clone(),
                        title: licence.title.clone(),
                    })
                    .collect(),
            },
        ),
    };
    SettingRow {
        id: spec.id,
        key: spec.key.to_owned(),
        label: text(spec.label),
        value_text,
        enabled: true,
        control,
    }
}

/// The label of a choice setting's current option.
fn spec_choice_label(state: &State, id: SettingId) -> String {
    let Some(spec) = spec(id) else {
        return String::new();
    };
    let current = choice(state, spec);
    match spec.kind {
        SettingKind::Choice { options } => options
            .iter()
            .find(|option| option.key == current)
            .map_or_default(|option| strings::text(option.label, &state.config.locale).to_owned()),
        _ => String::new(),
    }
}

fn gallery(state: &State, custom: bool) -> Vec<ThemeFamilyView> {
    let locale = &state.config.locale;
    let preference = preference(state);
    let applied = |variant: &Variant| slot(state, variant.kind).name == variant.name;
    families(state)
        .filter(|family| family.custom == custom)
        .filter_map(|family| {
            let variants: Vec<ThemeVariantView> = family
                .variants
                .iter()
                .filter(|variant| preference.offers(variant.kind))
                .map(|variant| ThemeVariantView {
                    name: variant.name.clone(),
                    label: if variant.label.is_empty() {
                        strings::text(
                            if variant.kind.is_dark() {
                                TextId::SettingThemeModeDark
                            } else {
                                TextId::SettingThemeModeLight
                            },
                            locale,
                        )
                        .to_owned()
                    } else {
                        variant.label.clone()
                    },
                    apply_label: strings::format(
                        TextId::ThemeVariantUse,
                        locale,
                        &[("variant", &variant.name)],
                    ),
                    preview_label: strings::format(
                        TextId::ThemeVariantPreview,
                        locale,
                        &[("variant", &variant.name)],
                    ),
                    dark: variant.kind.is_dark(),
                    applied: applied(variant),
                    colors: variant.colors,
                    fonts: fonts(state, variant),
                })
                .collect();
            let in_use = current_kind(state).is_dark();
            let shown = variants
                .iter()
                .find(|variant| variant.applied && variant.dark == in_use)
                .or_else(|| variants.iter().find(|variant| variant.applied))
                .or_else(|| variants.first())
                .map_or_default(|variant| variant.name.clone());
            (!variants.is_empty()).then(|| ThemeFamilyView {
                shown,
                name: family.name.clone(),
                removable: family.custom,
                remove_label: strings::format(
                    TextId::ThemeFamilyRemove,
                    locale,
                    &[("family", &family.name)],
                ),
                variants,
            })
        })
        .collect()
}

/// The preferences were read: the imported themes are resolved once.
pub fn prefs_loaded(state: &mut State) {
    state.themes = state
        .prefs
        .as_ref()
        .map_or_else(Vec::new, |prefs| imported(&prefs.themes));
}

/// Settings' commands. False for a command that is not Settings'.
pub fn command(state: &mut State, id: CommandId, out: &mut Outbox) -> bool {
    match id {
        CommandId::SettingsOpen => {
            if state.settings.is_empty() {
                state.settings.push(SettingsPageId::Root);
            }
            state.drawer_open = false;
            true
        }
        // From its page only: anywhere else there is nothing to import into.
        CommandId::ThemeImport => {
            if state.settings.contains(&SettingsPageId::Theme) {
                out.effects.push(Effect::PickThemeFile);
            }
            true
        }
        CommandId::FontsReset => {
            if !state.settings.contains(&SettingsPageId::Fonts) {
                return true;
            }
            let name = edited(state).name.clone();
            if let Some(prefs) = state.prefs.as_mut()
                && prefs.fonts.remove(&name).is_some()
            {
                mark_prefs_dirty(state, out);
            }
            true
        }
        _ => false,
    }
}

/// A page of Settings opens over the top one.
pub fn page_pushed(state: &mut State, page: SettingsPageId) {
    if state.settings.last() == Some(&page) {
        return;
    }
    if state.settings.is_empty() && page != SettingsPageId::Root {
        state.settings.push(SettingsPageId::Root);
    }
    if page == SettingsPageId::Fonts {
        state.fonts_variant = None;
    }
    state.settings.push(page);
}

/// The top page of Settings closes. False when Settings was not open.
pub fn pop(state: &mut State) -> bool {
    state.settings.pop().is_some()
}

/// A setting of the schema changed. The font rows and the Fonts page's variant are answered
/// here; the stored choices by `document::setting_set`.
pub fn setting_set(state: &mut State, id: SettingId, value: &str, out: &mut Outbox) {
    let Some(spec) = spec(id) else {
        return;
    };
    match spec.kind {
        SettingKind::Choice { .. } if id == SettingId::FontsVariant => {
            if matches!(value, "light" | "dark") {
                state.fonts_variant = Some(ThemeKind::from_dark(value == "dark"));
            }
        }
        SettingKind::FontFamily { role } => {
            if !FAMILIES.iter().any(|(key, ..)| *key == value) {
                return;
            }
            let name = edited(state).name.clone();
            let Some(prefs) = state.prefs.as_mut() else {
                return;
            };
            let roles = prefs.fonts.entry(name.clone()).or_default();
            let role = core_role(role).key().to_owned();
            let changed = if value == "default" {
                roles.remove(&role).is_some()
            } else {
                roles.insert(role, value.to_owned()).as_deref() != Some(value)
            };
            if roles.is_empty() {
                prefs.fonts.remove(&name);
            }
            if changed {
                mark_prefs_dirty(state, out);
            }
        }
        _ => crate::document::setting_set(state, id, value, out),
    }
}

/// A gallery card: its variant takes its slot.
pub fn variant_applied(state: &mut State, name: &str, out: &mut Outbox) {
    let Some(kind) = variant(state, name).map(|variant| variant.kind) else {
        return;
    };
    let Some(prefs) = state.prefs.as_mut() else {
        return;
    };
    let slot = match kind {
        ThemeKind::Light => &mut prefs.theme_light,
        ThemeKind::Dark => &mut prefs.theme_dark,
    };
    if slot.as_deref() != Some(name) {
        *slot = Some(name.to_owned());
        mark_prefs_dirty(state, out);
    }
}

/// A theme file from the system picker: it joins the Custom themes, or a toast says why not.
pub fn file_picked(state: &mut State, bytes: &[u8], out: &mut Outbox) {
    let names: Vec<String> = families(state).map(|family| family.name.clone()).collect();
    let variants: Vec<String> = families(state)
        .flat_map(|family| family.variants.iter().map(|variant| variant.name.clone()))
        .collect();
    let read = std::str::from_utf8(bytes)
        .map_err(|error| error.to_string())
        .and_then(|text| {
            document::read(text, &names, &variants, true).map_err(|error| error.to_string())
        });
    match read {
        Ok(doc) => {
            let Some(prefs) = state.prefs.as_mut() else {
                return;
            };
            prefs.themes.push(doc.source.clone());
            state.themes.push(Family::of(doc, true));
            mark_prefs_dirty(state, out);
        }
        Err(reason) => {
            let text = strings::format(
                TextId::ToastThemeImportFailed,
                &state.config.locale,
                &[("reason", &reason)],
            );
            crate::toasts::push(
                state,
                ToastKind::Error,
                IconId::TriangleAlert,
                text,
                None,
                out,
            );
        }
    }
}

/// An imported family goes: its slots fall back, its fonts are forgotten.
pub fn theme_removed(state: &mut State, name: &str, out: &mut Outbox) {
    let Some(index) = state
        .themes
        .iter()
        .position(|family| family.custom && family.name == name)
    else {
        return;
    };
    let family = state.themes.remove(index);
    let Some(prefs) = state.prefs.as_mut() else {
        return;
    };
    if let Some(source) = &family.source {
        prefs.themes.retain(|kept| kept != source);
    }
    for variant in &family.variants {
        for slot in [&mut prefs.theme_light, &mut prefs.theme_dark] {
            if slot.as_deref() == Some(variant.name.as_str()) {
                *slot = None;
            }
        }
        prefs.fonts.remove(&variant.name);
    }
    mark_prefs_dirty(state, out);
}

/// A licence of the list: its title and full text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Licence {
    pub title: String,
    pub text: String,
}

/// The licences, as the old iOS settings listed them: Datalith's own first, the licensing
/// overview, the bundled assets with their texts, then each package with its texts.
static LICENCES: LazyLock<Vec<Licence>> = LazyLock::new(|| {
    licences(
        include_str!("../../../LICENSE"),
        include_str!("../../../LICENSING.md"),
        include_str!("../../../THIRD-PARTY-NOTICES.md"),
    )
});

/// A licence's full text, by its key.
#[must_use]
pub fn licence_text(key: &str) -> Option<String> {
    LICENCES
        .iter()
        .find(|licence| licence.title == key)
        .map(|licence| licence.text.clone())
}

/// Parses `THIRD-PARTY-NOTICES.md` (ported from the iOS app's `LicenseNotice.swift`).
#[must_use]
#[expect(clippy::too_many_lines, reason = "one parser, as the iOS app had it")]
pub fn licences(mit: &str, overview: &str, notices: &str) -> Vec<Licence> {
    let mut entries = vec![
        Licence {
            title: "MIT License (Datalith)".to_owned(),
            text: mit.to_owned(),
        },
        Licence {
            title: "Licensing overview".to_owned(),
            text: overview.to_owned(),
        },
    ];
    let mut section = String::new();
    let mut title = String::new();
    let mut lines: Vec<&str> = Vec::new();
    let mut fenced = false;
    let mut assets: Vec<(String, String, String)> = Vec::new();
    let mut texts: BTreeMap<String, String> = BTreeMap::new();
    let mut packages: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut finish = |section: &str, title: &str, lines: &[&str]| {
        if title.is_empty() {
            return;
        }
        let metadata: Vec<&str> = lines
            .iter()
            .copied()
            .take_while(|line| *line != "```")
            .collect();
        let body = lines
            .iter()
            .copied()
            .skip(metadata.len().saturating_add(1))
            .take_while(|line| *line != "```")
            .collect::<Vec<_>>()
            .join("\n");
        match section {
            "Bundled assets" => {
                let prefix = "- License text: ";
                let path = metadata
                    .iter()
                    .find_map(|line| line.strip_prefix(prefix))
                    .unwrap_or_default()
                    .to_owned();
                assets.push((
                    title.to_owned(),
                    metadata.join("\n").trim_matches('\n').to_owned(),
                    path,
                ));
            }
            "Bundled asset license texts" => {
                texts.insert(title.to_owned(), body);
            }
            "License texts" => {
                for line in &metadata {
                    let Some(rest) = line.strip_prefix("- `") else {
                        continue;
                    };
                    let Some((name, tail)) = rest.split_once('`') else {
                        continue;
                    };
                    let Some(version) = tail.split_whitespace().next() else {
                        continue;
                    };
                    let entry = format!("{name} {version}");
                    let item = line.strip_prefix("- ").unwrap_or(line);
                    packages
                        .entry(entry)
                        .or_default()
                        .push(format!("{item}\n\n{title}\n\n{body}"));
                }
            }
            _ => {}
        }
    };
    for line in notices.split('\n') {
        if !fenced
            && (line.starts_with("# ") || line.starts_with("## ") || line.starts_with("### "))
        {
            finish(&section, &title, &lines);
            title.clear();
            lines.clear();
            if let Some(heading) = line.strip_prefix("### ") {
                heading.clone_into(&mut title);
            } else {
                line.trim_start_matches(['#', ' ']).clone_into(&mut section);
            }
        } else {
            lines.push(line);
            if line == "```" {
                fenced = !fenced;
            }
        }
    }
    finish(&section, &title, &lines);
    entries.extend(assets.into_iter().map(|(title, metadata, path)| Licence {
        text: format!(
            "{metadata}\n\n{}",
            texts.get(&path).cloned().unwrap_or_default()
        ),
        title,
    }));
    entries.extend(packages.into_iter().map(|(title, parts)| Licence {
        title,
        text: parts.join("\n\n"),
    }));
    entries
}
