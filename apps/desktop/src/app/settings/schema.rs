use std::path::PathBuf;

use datalith_ui::handler::ViewMode;
use serde::{Deserialize, Serialize};

use super::MAX_RECENT_VAULTS;
use super::types::{
    ApplicationSettings, DEFAULT_FONT_SCALE, DEFAULT_SERVER_PORT, MAX_FONT_SCALE, MIN_FONT_SCALE,
    ServerSettings, ShortcutOverride, ThemePreference,
};

const CURRENT_SCHEMA_VERSION: u32 = 5;

/// Schema 4 stored a key string or null. Schema 5 writes an object with keys and an optional zone.
#[derive(Clone, Deserialize, Serialize)]
#[serde(untagged)]
enum StoredShortcutOverride {
    KeysOnly(Option<String>),
    KeysWithContext(ShortcutOverride),
}

impl From<StoredShortcutOverride> for ShortcutOverride {
    fn from(stored: StoredShortcutOverride) -> Self {
        match stored {
            StoredShortcutOverride::KeysOnly(keys) => Self { keys, zone: None },
            StoredShortcutOverride::KeysWithContext(shortcut) => shortcut,
        }
    }
}

#[derive(Clone, Default, Deserialize, Serialize)]
struct StoredServerSettings {
    #[serde(default)]
    enabled: Option<bool>,
    #[serde(default)]
    port: Option<u16>,
    #[serde(default)]
    token: Option<String>,
}

#[derive(Clone, Default, Deserialize, Serialize)]
pub(super) struct StoredSettings {
    #[serde(default = "schema_version")]
    schema_version: u32,
    #[serde(default)]
    pub(super) last_vault: Option<String>,
    #[serde(default)]
    pub(super) recent_vaults: Vec<String>,
    #[serde(default)]
    pub(super) onboarding_complete: bool,
    #[serde(default)]
    theme_preference: Option<String>,
    #[serde(default)]
    light_theme_name: Option<String>,
    #[serde(default)]
    dark_theme_name: Option<String>,
    #[serde(default)]
    font_size_multiplier: Option<f64>,
    #[serde(default)]
    server: StoredServerSettings,
    #[serde(default)]
    automatic_updates: Option<bool>,
    #[serde(default)]
    open_new_tab_mode: Option<String>,
    #[serde(default)]
    shortcut_overrides: std::collections::BTreeMap<String, StoredShortcutOverride>,
}

const fn schema_version() -> u32 {
    CURRENT_SCHEMA_VERSION
}

impl StoredSettings {
    pub(super) fn normalized(self) -> ApplicationSettings {
        // A remembered vault means this install is upgrading, not first-run.
        // `onboarding_complete` is missing from older config files.
        let onboarding_complete = self.onboarding_complete || self.last_vault.is_some();
        let mut recent_vaults = Vec::new();
        for path in self.recent_vaults.into_iter().map(PathBuf::from) {
            if datalith_vault::source::is_dir(&path)
                && !datalith_vault::source::is_read_only(&path)
                && !recent_vaults.contains(&path)
            {
                recent_vaults.push(path);
            }
            if recent_vaults.len() == MAX_RECENT_VAULTS {
                break;
            }
        }

        ApplicationSettings {
            last_vault: self
                .last_vault
                .map(PathBuf::from)
                .filter(|path| datalith_vault::source::is_dir(path)),
            recent_vaults,
            onboarding_complete,
            theme_preference: match self.theme_preference.as_deref() {
                Some("light") => ThemePreference::Light,
                Some("dark") => ThemePreference::Dark,
                _ => ThemePreference::System,
            },
            light_theme_name: normalize_theme_name(self.light_theme_name),
            dark_theme_name: normalize_theme_name(self.dark_theme_name),
            font_scale: normalize_font_scale(self.font_size_multiplier.unwrap_or_default()),
            server: ServerSettings::normalized(
                self.server.enabled.unwrap_or(true),
                self.server.port.unwrap_or(DEFAULT_SERVER_PORT),
                self.server.token,
            ),
            automatic_updates: self.automatic_updates.unwrap_or(true),
            open_new_tab_mode: match self.open_new_tab_mode.as_deref() {
                Some("view") => ViewMode::View,
                _ => ViewMode::Edit,
            },
            shortcut_overrides: self
                .shortcut_overrides
                .into_iter()
                .filter_map(|(id, stored)| {
                    let shortcut = ShortcutOverride::from(stored);
                    let valid_keys = shortcut.keys.as_deref().is_none_or(|keys| {
                        !keys.contains(char::is_whitespace)
                            && crate::app::keymap::parse_keystroke(keys).is_ok()
                    });
                    (!id.is_empty() && valid_keys).then_some((id, shortcut))
                })
                .collect(),
        }
    }

    pub(super) fn from_settings(settings: &ApplicationSettings) -> Self {
        Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            last_vault: settings
                .last_vault
                .as_ref()
                .map(|path| path.to_string_lossy().into_owned()),
            recent_vaults: settings
                .recent_vaults
                .iter()
                .map(|path| path.to_string_lossy().into_owned())
                .collect(),
            onboarding_complete: settings.onboarding_complete,
            theme_preference: Some(settings.theme_preference.name().to_owned()),
            light_theme_name: settings.light_theme_name.clone(),
            dark_theme_name: settings.dark_theme_name.clone(),
            font_size_multiplier: Some(settings.font_scale),
            server: StoredServerSettings {
                enabled: Some(settings.server.enabled()),
                port: Some(settings.server.port()),
                token: settings.server.token.clone(),
            },
            automatic_updates: Some(settings.automatic_updates),
            open_new_tab_mode: Some(
                match settings.open_new_tab_mode {
                    ViewMode::Edit => "edit",
                    ViewMode::View => "view",
                }
                .to_owned(),
            ),
            shortcut_overrides: settings
                .shortcut_overrides
                .iter()
                .map(|(id, shortcut)| {
                    (
                        id.clone(),
                        StoredShortcutOverride::KeysWithContext(shortcut.clone()),
                    )
                })
                .collect(),
        }
    }
}

fn normalize_theme_name(name: Option<String>) -> Option<String> {
    name.map(|name| name.trim().to_owned())
        .filter(|name| !name.is_empty())
}

fn normalize_font_scale(scale: f64) -> f64 {
    if scale.is_finite() && (MIN_FONT_SCALE..=MAX_FONT_SCALE).contains(&scale) {
        scale
    } else {
        DEFAULT_FONT_SCALE
    }
}
