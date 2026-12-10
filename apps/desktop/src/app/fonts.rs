use std::borrow::Cow;

use conv::ConvAsUtil as _;

use gpui_kit::component::notification::Notification;
use gpui_kit::component::{ActiveTheme, Theme};
use gpui_kit::{App, Global, SharedString};

use crate::ui::notifications;

use super::settings::{self, FontRole, ThemeKind};
use super::themes::{ThemeDocument, ThemeLibrary};

pub const PIXELOID_FONT: &str = "Pixeloid Sans";
/// Bundled default for the interface role; reading falls back to it.
pub const INTERFACE_FONT: &str = "IBM Plex Sans";
/// Bundled default for the code role.
pub const CODE_FONT: &str = "JetBrains Mono";

pub use datalith_ui::fonts::ResolvedFonts;

/// Enumerated once after bundled fonts load. Variant fonts are the sole font choices.
pub struct FontCatalog {
    families: Vec<SharedString>,
    /// Platform fonts, used only when the bundled defaults failed to load.
    platform_interface: SharedString,
    platform_code: SharedString,
}

impl Global for FontCatalog {}

impl FontCatalog {
    pub fn init(cx: &mut App) {
        let mut families = cx.text_system().all_font_names();
        families.retain(|name| !name.starts_with('.') && !name.trim().is_empty());
        families.sort_by_cached_key(|name| name.to_lowercase());
        families.dedup();
        cx.set_global(Self {
            families: families.into_iter().map(SharedString::from).collect(),
            platform_interface: cx.theme().font_family.clone(),
            platform_code: cx.theme().mono_font_family.clone(),
        });
    }

    pub fn families(&self) -> &[SharedString] {
        &self.families
    }

    pub fn contains(&self, family: &str) -> bool {
        self.families.iter().any(|name| name.as_str() == family)
    }

    fn installed(&self, family: Option<&str>) -> Option<SharedString> {
        family.and_then(|family| {
            self.families
                .iter()
                .find(|name| name.as_str() == family)
                .cloned()
        })
    }

    /// Stored unavailable choices remain in the document; only rendering falls back.
    pub fn resolve_roles(&self, document: &ThemeDocument) -> ResolvedFonts {
        let interface = self
            .installed(document.font(FontRole::Interface))
            .or_else(|| self.installed(Some(INTERFACE_FONT)))
            .unwrap_or_else(|| self.platform_interface.clone());
        let reading = self
            .installed(document.font(FontRole::Reading))
            .unwrap_or_else(|| interface.clone());
        let headings = self
            .installed(document.font(FontRole::Headings))
            .or_else(|| self.installed(Some(PIXELOID_FONT)))
            .unwrap_or_else(|| reading.clone());
        let code = self
            .installed(document.font(FontRole::Code))
            .or_else(|| self.installed(Some(CODE_FONT)))
            .unwrap_or_else(|| self.platform_code.clone());
        ResolvedFonts {
            interface,
            reading,
            headings,
            code,
        }
    }
}

/// Reapply typography after a theme change. Resolve defaults from the selected
/// theme rather than its previously overridden runtime values.
pub fn apply(cx: &mut App) {
    let fonts = families(cx);
    let theme = Theme::global_mut(cx);
    // Keep the independent interface scale stable across theme selection.
    theme.font_size = gpui_kit::px(
        crate::ui::BASE_FONT_SIZE * settings::snapshot().font_scale.approx().unwrap_or(1.0),
    );
    theme.font_family = fonts.interface().clone();
    theme.mono_font_family = fonts.code().clone();
    cx.set_global(fonts);
    Theme::sync_base(cx);
}

/// Resolve the active slot's interface, reading, headings, and code fonts once.
pub fn families(cx: &App) -> ResolvedFonts {
    let library = cx.global::<ThemeLibrary>();
    let kind = ThemeKind::from(cx.theme().mode);
    let document = library.current_document(kind);
    cx.global::<FontCatalog>().resolve_roles(document)
}

/// Every bundled face, as static upright weights. GPUI's CoreText backend loads a
/// variable font as its default instance only, so each weight is its own file.
macro_rules! bundled_fonts {
    ($($path:literal),* $(,)?) => {
        &[$(include_bytes!(concat!("../../../../assets/fonts/", $path))),*]
    };
}

static BUNDLED_FONTS: &[&[u8]] = bundled_fonts![
    "Pixeloid/PixeloidSans.ttf",
    "Pixeloid/PixeloidSans-Bold.ttf",
    "AtkinsonHyperlegibleMono/AtkinsonHyperlegibleMono-Bold.ttf",
    "AtkinsonHyperlegibleMono/AtkinsonHyperlegibleMono-Medium.ttf",
    "AtkinsonHyperlegibleMono/AtkinsonHyperlegibleMono-Regular.ttf",
    "AtkinsonHyperlegibleMono/AtkinsonHyperlegibleMono-SemiBold.ttf",
    "AtkinsonHyperlegibleNext/AtkinsonHyperlegibleNext-Bold.ttf",
    "AtkinsonHyperlegibleNext/AtkinsonHyperlegibleNext-Medium.ttf",
    "AtkinsonHyperlegibleNext/AtkinsonHyperlegibleNext-Regular.ttf",
    "AtkinsonHyperlegibleNext/AtkinsonHyperlegibleNext-SemiBold.ttf",
    "FiraCode/FiraCode-Bold.ttf",
    "FiraCode/FiraCode-Medium.ttf",
    "FiraCode/FiraCode-Regular.ttf",
    "FiraCode/FiraCode-SemiBold.ttf",
    "GeistMono/GeistMono-Bold.ttf",
    "GeistMono/GeistMono-Medium.ttf",
    "GeistMono/GeistMono-Regular.ttf",
    "GeistMono/GeistMono-SemiBold.ttf",
    "HankenGrotesk/HankenGrotesk-Bold.ttf",
    "HankenGrotesk/HankenGrotesk-Medium.ttf",
    "HankenGrotesk/HankenGrotesk-Regular.ttf",
    "HankenGrotesk/HankenGrotesk-SemiBold.ttf",
    "IBMPlexMono/IBMPlexMono-Bold.ttf",
    "IBMPlexMono/IBMPlexMono-Medium.ttf",
    "IBMPlexMono/IBMPlexMono-Regular.ttf",
    "IBMPlexMono/IBMPlexMono-SemiBold.ttf",
    "IBMPlexSans/IBMPlexSans-Bold.ttf",
    "IBMPlexSans/IBMPlexSans-Medium.ttf",
    "IBMPlexSans/IBMPlexSans-Regular.ttf",
    "IBMPlexSans/IBMPlexSans-SemiBold.ttf",
    "IBMPlexSerif/IBMPlexSerif-Bold.ttf",
    "IBMPlexSerif/IBMPlexSerif-Medium.ttf",
    "IBMPlexSerif/IBMPlexSerif-Regular.ttf",
    "IBMPlexSerif/IBMPlexSerif-SemiBold.ttf",
    "InstrumentSans/InstrumentSans-Bold.ttf",
    "InstrumentSans/InstrumentSans-Medium.ttf",
    "InstrumentSans/InstrumentSans-Regular.ttf",
    "InstrumentSans/InstrumentSans-SemiBold.ttf",
    "Inter/Inter-Bold.ttf",
    "Inter/Inter-Medium.ttf",
    "Inter/Inter-Regular.ttf",
    "Inter/Inter-SemiBold.ttf",
    "JetBrainsMono/JetBrainsMono-Bold.ttf",
    "JetBrainsMono/JetBrainsMono-Medium.ttf",
    "JetBrainsMono/JetBrainsMono-Regular.ttf",
    "JetBrainsMono/JetBrainsMono-SemiBold.ttf",
    "Literata/Literata-Bold.ttf",
    "Literata/Literata-Medium.ttf",
    "Literata/Literata-Regular.ttf",
    "Literata/Literata-SemiBold.ttf",
    "Manrope/manrope-bold.ttf",
    "Manrope/manrope-medium.ttf",
    "Manrope/manrope-regular.ttf",
    "Manrope/manrope-semibold.ttf",
    "MartianMono/MartianMono-StdBd.ttf",
    "MartianMono/MartianMono-StdMd.ttf",
    "MartianMono/MartianMono-StdRg.ttf",
    "Newsreader/Newsreader16pt-Bold.ttf",
    "Newsreader/Newsreader16pt-Medium.ttf",
    "Newsreader/Newsreader16pt-Regular.ttf",
    "Newsreader/Newsreader16pt-SemiBold.ttf",
    "Onest/Onest-Bold.ttf",
    "Onest/Onest-Medium.ttf",
    "Onest/Onest-Regular.ttf",
    "Onest/Onest-SemiBold.ttf",
    "Recursive/RecursiveSansLnrSt-Bold.ttf",
    "Recursive/RecursiveSansLnrSt-Med.ttf",
    "Recursive/RecursiveSansLnrSt-Regular.ttf",
    "Recursive/RecursiveSansLnrSt-SemiBold.ttf",
    "RedHatMono/RedHatMono-Bold.ttf",
    "RedHatMono/RedHatMono-Medium.ttf",
    "RedHatMono/RedHatMono-Regular.ttf",
    "RedHatMono/RedHatMono-SemiBold.ttf",
    "SchibstedGrotesk/SchibstedGrotesk-Bold.ttf",
    "SchibstedGrotesk/SchibstedGrotesk-Medium.ttf",
    "SchibstedGrotesk/SchibstedGrotesk-Regular.ttf",
    "SchibstedGrotesk/SchibstedGrotesk-SemiBold.ttf",
    "SourceCodePro/SourceCodePro-Bold.ttf",
    "SourceCodePro/SourceCodePro-Medium.ttf",
    "SourceCodePro/SourceCodePro-Regular.ttf",
    "SourceCodePro/SourceCodePro-Semibold.ttf",
    "SourceSerif4/SourceSerif4-Bold.ttf",
    "SourceSerif4/SourceSerif4-Regular.ttf",
    "SourceSerif4/SourceSerif4-Semibold.ttf",
    "Spectral/Spectral-Bold.ttf",
    "Spectral/Spectral-Medium.ttf",
    "Spectral/Spectral-Regular.ttf",
    "Spectral/Spectral-SemiBold.ttf",
];

pub fn load_embedded_fonts(cx: &App) -> Vec<Notification> {
    let fonts = BUNDLED_FONTS.iter().copied().map(Cow::Borrowed).collect();
    match cx.text_system().add_fonts(fonts) {
        Ok(()) => Vec::new(),
        Err(error) => vec![notifications::font_load_failed(&error)],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn catalog(families: &[&str]) -> FontCatalog {
        FontCatalog {
            families: families.iter().copied().map(SharedString::from).collect(),
            platform_interface: "Platform UI".into(),
            platform_code: "Platform Mono".into(),
        }
    }

    fn document() -> ThemeDocument {
        ThemeDocument::from_config(gpui_kit::component::ThemeConfig::default())
    }

    #[test]
    fn bundled_fonts_are_the_role_defaults() {
        let catalog = catalog(&[INTERFACE_FONT, CODE_FONT, PIXELOID_FONT, "Literata"]);
        let resolved = catalog.resolve_roles(&document());
        assert_eq!(resolved.interface().as_str(), INTERFACE_FONT);
        assert_eq!(resolved.reading().as_str(), INTERFACE_FONT);
        assert_eq!(resolved.headings().as_str(), PIXELOID_FONT);
        assert_eq!(resolved.code().as_str(), CODE_FONT);
    }

    #[test]
    fn platform_fonts_stand_in_when_bundled_fonts_failed_to_load() {
        let resolved = catalog(&[]).resolve_roles(&document());
        assert_eq!(resolved.interface().as_str(), "Platform UI");
        assert_eq!(resolved.reading().as_str(), "Platform UI");
        assert_eq!(resolved.headings().as_str(), "Platform UI");
        assert_eq!(resolved.code().as_str(), "Platform Mono");
    }

    #[test]
    fn variant_fonts_and_unavailable_choices_resolve_per_role() {
        let catalog = catalog(&[
            INTERFACE_FONT,
            CODE_FONT,
            PIXELOID_FONT,
            "Inter",
            "Literata",
            "Fira Code",
        ]);
        let mut document = document();
        document.set_font(FontRole::Interface, Some("Inter".into()));
        document.set_font(FontRole::Reading, Some("Missing font".into()));
        document.set_font(FontRole::Headings, Some("Literata".into()));
        document.set_font(FontRole::Code, Some("Fira Code".into()));
        let resolved = catalog.resolve_roles(&document);
        assert_eq!(resolved.interface().as_str(), "Inter");
        assert_eq!(resolved.reading().as_str(), "Inter");
        assert_eq!(resolved.headings().as_str(), "Literata");
        assert_eq!(resolved.code().as_str(), "Fira Code");
        assert_eq!(document.font(FontRole::Reading), Some("Missing font"));

        document.set_font(FontRole::Headings, Some("Missing font".into()));
        document.set_font(FontRole::Code, Some("Missing font".into()));
        let resolved = catalog.resolve_roles(&document);
        assert_eq!(resolved.headings().as_str(), PIXELOID_FONT);
        assert_eq!(resolved.code().as_str(), CODE_FONT);
    }
}
