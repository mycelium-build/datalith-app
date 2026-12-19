use std::path::PathBuf;

use datalith_ui::handler::ViewMode;
use gpui_kit::WindowAppearance;
use serde::{Deserialize, Serialize};

pub const DEFAULT_FONT_SCALE: f64 = 1.0;
pub const MIN_FONT_SCALE: f64 = 0.5;
pub const MAX_FONT_SCALE: f64 = 3.0;
pub const DEFAULT_SERVER_PORT: u16 = 42908;

/// The effective theme mode currently in use, derived from a [`ThemePreference`].
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ThemeMode {
    #[default]
    Light,
    Dark,
}

/// The user's theme preference. `System` follows the OS light/dark setting.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ThemePreference {
    #[default]
    System,
    Light,
    Dark,
}

impl ThemePreference {
    pub const fn name(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }

    /// The theme mode that `self` resolves to given the OS appearance.
    pub const fn resolve(self, appearance: WindowAppearance) -> ThemeMode {
        match self {
            Self::Light => ThemeMode::Light,
            Self::Dark => ThemeMode::Dark,
            Self::System => match appearance {
                WindowAppearance::Dark | WindowAppearance::VibrantDark => ThemeMode::Dark,
                WindowAppearance::Light | WindowAppearance::VibrantLight => ThemeMode::Light,
            },
        }
    }

    /// The window appearance to force for explicit preferences, or `None` for `System` (follow the OS appearance).
    pub const fn to_window_appearance(self) -> Option<WindowAppearance> {
        match self {
            Self::System => None,
            Self::Light => Some(WindowAppearance::Light),
            Self::Dark => Some(WindowAppearance::Dark),
        }
    }
}

impl ThemeMode {
    pub const fn window_appearance(self) -> WindowAppearance {
        match self {
            Self::Light => WindowAppearance::Light,
            Self::Dark => WindowAppearance::Dark,
        }
    }
}

impl From<ThemeMode> for gpui_kit::component::ThemeMode {
    fn from(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Light => Self::Light,
            ThemeMode::Dark => Self::Dark,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ThemeKind {
    Light,
    Dark,
}

impl ThemeKind {
    pub const ALL: [Self; 2] = [Self::Light, Self::Dark];

    pub const fn mode(self) -> gpui_kit::component::ThemeMode {
        match self {
            Self::Light => gpui_kit::component::ThemeMode::Light,
            Self::Dark => gpui_kit::component::ThemeMode::Dark,
        }
    }
}

impl From<gpui_kit::component::ThemeMode> for ThemeKind {
    fn from(value: gpui_kit::component::ThemeMode) -> Self {
        match value {
            gpui_kit::component::ThemeMode::Light => Self::Light,
            gpui_kit::component::ThemeMode::Dark => Self::Dark,
        }
    }
}

/// Settings for the embedded local server.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ServerSettings {
    pub(super) enabled: bool,
    pub(super) port: u16,
    pub(super) token: Option<String>,
}

impl ServerSettings {
    pub const fn enabled(&self) -> bool {
        self.enabled
    }

    pub const fn port(&self) -> u16 {
        self.port
    }

    pub fn token(&self) -> Option<&str> {
        self.token.as_deref()
    }

    pub(super) fn normalized(enabled: bool, port: u16, token: Option<String>) -> Self {
        let token = token
            .map(|token| token.trim().to_owned())
            .filter(|token| !token.is_empty());
        Self {
            enabled,
            port: if port == 0 { DEFAULT_SERVER_PORT } else { port },
            token,
        }
    }
}

impl Default for ServerSettings {
    fn default() -> Self {
        Self::normalized(true, DEFAULT_SERVER_PORT, None)
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum FontRole {
    Interface,
    Reading,
    Headings,
    Code,
}

impl FontRole {
    pub const ALL: [Self; 4] = [Self::Interface, Self::Reading, Self::Headings, Self::Code];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Interface => "Interface",
            Self::Reading => "Reading",
            Self::Headings => "Headings",
            Self::Code => "Code and editing",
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
    pub fn is_empty(&self) -> bool {
        FontRole::ALL
            .into_iter()
            .all(|role| self.family(role).is_none())
    }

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
}

#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct ApplicationSettings {
    pub last_vault: Option<PathBuf>,
    pub recent_vaults: Vec<PathBuf>,
    pub onboarding_complete: bool,
    pub theme_preference: ThemePreference,
    pub light_theme_name: Option<String>,
    pub dark_theme_name: Option<String>,
    pub font_scale: f64,
    pub server: ServerSettings,
    pub automatic_updates: bool,
    pub(crate) open_new_tab_mode: ViewMode,
    pub(crate) shortcut_overrides: std::collections::BTreeMap<String, ShortcutOverride>,
}

/// A user change to a shortcut. `keys` is `None` when the shortcut was
/// removed, and `zone` is `None` for the action's default zone.
#[derive(Clone, Debug, Default, Eq, PartialEq, Deserialize, Serialize)]
pub struct ShortcutOverride {
    pub(crate) keys: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) zone: Option<String>,
}

impl Default for ApplicationSettings {
    fn default() -> Self {
        Self {
            last_vault: None,
            recent_vaults: Vec::new(),
            onboarding_complete: false,
            theme_preference: ThemePreference::default(),
            light_theme_name: None,
            dark_theme_name: None,
            font_scale: DEFAULT_FONT_SCALE,
            server: ServerSettings::default(),
            automatic_updates: true,
            open_new_tab_mode: ViewMode::Edit,
            shortcut_overrides: std::collections::BTreeMap::new(),
        }
    }
}

impl ApplicationSettings {
    /// The mode applied to existing documents opened in a new tab.
    pub const fn open_new_tab_mode(&self) -> ViewMode {
        self.open_new_tab_mode
    }
}
