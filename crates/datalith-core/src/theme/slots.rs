//! Appearance slots: the light and dark variant in use, the System · Light · Dark preference that
//! picks between them, and the font families a variant sets per role.
//!
//! Moved from the desktop (`app/settings.rs`, `app/themes/model.rs`, `app/themes/document.rs`,
//! `app/themes/library`) so Datalith Native resolves a slot, a preference and a font role with the
//! desktop's rules.

use serde::{Deserialize, Serialize};

/// The variant a light slot falls back to.
pub const DEFAULT_LIGHT: &str = "Datalith Light";
/// The variant a dark slot falls back to.
pub const DEFAULT_DARK: &str = "Datalith Dark";

/// A variant's appearance, and the slot that holds a variant of it.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum ThemeKind {
    Light,
    Dark,
}

impl ThemeKind {
    pub const ALL: [Self; 2] = [Self::Light, Self::Dark];

    #[must_use]
    pub const fn from_dark(dark: bool) -> Self {
        if dark { Self::Dark } else { Self::Light }
    }

    #[must_use]
    pub const fn is_dark(self) -> bool {
        matches!(self, Self::Dark)
    }

    /// The variant this slot falls back to.
    #[must_use]
    pub const fn default_variant(self) -> &'static str {
        match self {
            Self::Light => DEFAULT_LIGHT,
            Self::Dark => DEFAULT_DARK,
        }
    }
}

/// The user's theme preference. `System` follows the OS light/dark setting.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Hash)]
pub enum ThemePreference {
    #[default]
    System,
    Light,
    Dark,
}

impl ThemePreference {
    pub const ALL: [Self; 3] = [Self::System, Self::Light, Self::Dark];

    /// The stored name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }

    /// A stored name; anything else is `System`, as the desktop reads its settings file.
    #[must_use]
    pub fn from_name(name: Option<&str>) -> Self {
        match name {
            Some("light") => Self::Light,
            Some("dark") => Self::Dark,
            _ => Self::System,
        }
    }

    /// The slot in use given the OS appearance.
    #[must_use]
    pub const fn kind(self, system_dark: bool) -> ThemeKind {
        match self {
            Self::Light => ThemeKind::Light,
            Self::Dark => ThemeKind::Dark,
            Self::System => ThemeKind::from_dark(system_dark),
        }
    }

    /// The appearance the app forces, or `None` for `System` (follow the OS appearance).
    #[must_use]
    pub const fn forced(self) -> Option<ThemeKind> {
        match self {
            Self::System => None,
            Self::Light => Some(ThemeKind::Light),
            Self::Dark => Some(ThemeKind::Dark),
        }
    }

    /// Whether a variant of `kind` is offered while this preference holds: all of them under
    /// `System`, else those of the forced appearance.
    #[must_use]
    pub fn offers(self, kind: ThemeKind) -> bool {
        self.forced().is_none_or(|forced| forced == kind)
    }
}

/// One value per slot.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Default)]
pub struct ThemeModes<T> {
    light: T,
    dark: T,
}

impl<T> ThemeModes<T> {
    #[must_use]
    pub const fn new(light: T, dark: T) -> Self {
        Self { light, dark }
    }

    #[must_use]
    pub fn from_fn(mut value: impl FnMut(ThemeKind) -> T) -> Self {
        Self {
            light: value(ThemeKind::Light),
            dark: value(ThemeKind::Dark),
        }
    }

    #[must_use]
    pub const fn get(&self, kind: ThemeKind) -> &T {
        match kind {
            ThemeKind::Light => &self.light,
            ThemeKind::Dark => &self.dark,
        }
    }

    #[must_use]
    pub const fn get_mut(&mut self, kind: ThemeKind) -> &mut T {
        match kind {
            ThemeKind::Light => &mut self.light,
            ThemeKind::Dark => &mut self.dark,
        }
    }

    #[must_use]
    pub fn map<U>(self, mut value: impl FnMut(T) -> U) -> ThemeModes<U> {
        ThemeModes::new(value(self.light), value(self.dark))
    }
}

impl<T: Clone> ThemeModes<T> {
    #[must_use]
    pub fn to_array(&self) -> [T; 2] {
        [self.light.clone(), self.dark.clone()]
    }
}

/// The saved name a slot keeps at launch, if any.
///
/// A saved name is kept when a variant of that name and of the slot's appearance exists
/// (`mode_of` gives a variant's appearance by name); otherwise the slot keeps its default.
#[must_use]
pub fn accept_saved_slot(
    saved: Option<&str>,
    kind: ThemeKind,
    mode_of: impl Fn(&str) -> Option<ThemeKind>,
) -> Option<String> {
    saved
        .filter(|name| mode_of(name) == Some(kind))
        .map(str::to_owned)
}

/// The variant a slot shows: the saved name when it is a variant of the slot's appearance, else
/// the slot's default.
#[must_use]
pub fn resolve_slot(
    saved: Option<&str>,
    kind: ThemeKind,
    mode_of: impl Fn(&str) -> Option<ThemeKind>,
) -> String {
    accept_saved_slot(saved, kind, mode_of).unwrap_or_else(|| kind.default_variant().to_owned())
}

/// The name an imported family takes when `name` is taken (case-insensitively): "<name> - Copy",
/// then "<name> - Copy 2"…
#[must_use]
pub fn copy_name(name: &str, taken: impl Fn(&str) -> bool) -> String {
    let mut candidate = format!("{name} - Copy");
    let mut n = 2u64;
    while taken(&candidate) {
        candidate = format!("{name} - Copy {n}");
        n = n.saturating_add(1);
    }
    candidate
}

/// The text a font family applies to.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum FontRole {
    Interface,
    Reading,
    Headings,
    Code,
}

impl FontRole {
    pub const ALL: [Self; 4] = [Self::Interface, Self::Reading, Self::Headings, Self::Code];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Interface => "Interface",
            Self::Reading => "Reading",
            Self::Headings => "Headings",
            Self::Code => "Code and editing",
        }
    }

    /// The key of the role in a theme document's `fonts`.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Interface => "interface",
            Self::Reading => "reading",
            Self::Headings => "headings",
            Self::Code => "code",
        }
    }
}

/// Optional families stored on an individual theme variant.
#[derive(Clone, Debug, Default, Deserialize, Serialize, Eq, PartialEq)]
#[serde(default)]
pub struct FontSettings {
    interface: Option<String>,
    reading: Option<String>,
    headings: Option<String>,
    code: Option<String>,
}

impl FontSettings {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        FontRole::ALL
            .into_iter()
            .all(|role| self.family(role).is_none())
    }

    #[must_use]
    pub fn family(&self, role: FontRole) -> Option<&str> {
        match role {
            FontRole::Interface => self.interface.as_deref(),
            FontRole::Reading => self.reading.as_deref(),
            FontRole::Headings => self.headings.as_deref(),
            FontRole::Code => self.code.as_deref(),
        }
    }

    pub fn set_family(&mut self, role: FontRole, family: Option<String>) {
        let value = match role {
            FontRole::Interface => &mut self.interface,
            FontRole::Reading => &mut self.reading,
            FontRole::Headings => &mut self.headings,
            FontRole::Code => &mut self.code,
        };
        *value = family
            .map(|name| name.trim().to_owned())
            .filter(|name| !name.is_empty());
    }

    /// A variant's family for `role`: its `fonts`, else the theme's legacy `font.family`
    /// (interface) or `mono_font.family` (code).
    #[must_use]
    pub fn role<'a>(
        &'a self,
        role: FontRole,
        font_family: Option<&'a str>,
        mono_font_family: Option<&'a str>,
    ) -> Option<&'a str> {
        self.family(role).or(match role {
            FontRole::Interface => font_family,
            FontRole::Code => mono_font_family,
            FontRole::Reading | FontRole::Headings => None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The desktop's slot and preference rules (`settings.rs`, `themes/library`), here once.
    #[test]
    fn theme_slots_resolve_like_desktop() {
        // Preference against the OS appearance (`resolve_derives_theme_mode_from_preference…`).
        assert_eq!(ThemePreference::Light.kind(true), ThemeKind::Light);
        assert_eq!(ThemePreference::Dark.kind(false), ThemeKind::Dark);
        assert_eq!(ThemePreference::System.kind(true), ThemeKind::Dark);
        assert_eq!(ThemePreference::System.kind(false), ThemeKind::Light);
        assert_eq!(ThemePreference::System.forced(), None);
        assert_eq!(ThemePreference::Light.forced(), Some(ThemeKind::Light));
        assert_eq!(
            ThemePreference::from_name(Some("dark")),
            ThemePreference::Dark
        );
        assert_eq!(
            ThemePreference::from_name(Some("auto")),
            ThemePreference::System
        );
        assert_eq!(ThemePreference::from_name(None), ThemePreference::System);
        for preference in ThemePreference::ALL {
            assert_eq!(
                ThemePreference::from_name(Some(preference.name())),
                preference
            );
        }
        assert!(ThemePreference::System.offers(ThemeKind::Dark));
        assert!(!ThemePreference::Light.offers(ThemeKind::Dark));

        // A saved slot is kept only for a variant of its appearance (`ThemeLibrary::init`).
        let mode_of = |name: &str| match name {
            "Solar Light" => Some(ThemeKind::Light),
            "Solar Night" => Some(ThemeKind::Dark),
            _ => None,
        };
        assert_eq!(
            resolve_slot(Some("Solar Night"), ThemeKind::Dark, mode_of),
            "Solar Night"
        );
        assert_eq!(
            resolve_slot(Some("Solar Night"), ThemeKind::Light, mode_of),
            DEFAULT_LIGHT
        );
        assert_eq!(
            resolve_slot(Some("Gone"), ThemeKind::Dark, mode_of),
            DEFAULT_DARK
        );
        assert_eq!(resolve_slot(None, ThemeKind::Light, mode_of), DEFAULT_LIGHT);

        // An import whose name is taken (`suggested_copy_name`).
        let taken = ["Datalith", "Datalith - Copy"];
        let taken = |name: &str| taken.iter().any(|t| t.eq_ignore_ascii_case(name));
        assert_eq!(copy_name("Datalith", taken), "Datalith - Copy 2");

        // Fonts per variant (`ThemeDocument::font`, `FontSettings::set_family`).
        let mut fonts = FontSettings::default();
        fonts.set_family(FontRole::Interface, Some("  Helvetica  ".into()));
        assert_eq!(fonts.family(FontRole::Interface), Some("Helvetica"));
        assert_eq!(
            fonts.role(FontRole::Code, Some("Inter"), Some("Menlo")),
            Some("Menlo")
        );
        assert_eq!(
            fonts.role(FontRole::Interface, Some("Inter"), None),
            Some("Helvetica")
        );
        assert_eq!(fonts.role(FontRole::Reading, Some("Inter"), None), None);
        fonts.set_family(FontRole::Interface, Some("  ".into()));
        assert!(fonts.is_empty());
    }
}
