use std::fs;
use std::path::{Path, PathBuf};
#[cfg(not(test))]
use std::sync::{LazyLock, Mutex};

use anyhow::{Context, Result, bail};
use gpui_kit::WindowAppearance;
use serde::{Deserialize, Serialize};

use datalith_ui::handler::ViewMode;

const CURRENT_SCHEMA_VERSION: u32 = 5;
const MAX_RECENT_CHESTS: usize = 10;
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

/// Settings for the embedded local server.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ServerSettings {
    enabled: bool,
    port: u16,
    token: Option<String>,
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

    fn normalized(enabled: bool, port: u16, token: Option<String>) -> Self {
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
    pub last_chest: Option<PathBuf>,
    pub recent_chests: Vec<PathBuf>,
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

impl Default for ApplicationSettings {
    fn default() -> Self {
        Self {
            last_chest: None,
            recent_chests: Vec::new(),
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
struct StoredSettings {
    #[serde(default = "schema_version")]
    schema_version: u32,
    // Written as `last_vault` and `recent_vaults` before chests were named.
    #[serde(default, alias = "last_vault")]
    last_chest: Option<String>,
    #[serde(default, alias = "recent_vaults")]
    recent_chests: Vec<String>,
    #[serde(default)]
    onboarding_complete: bool,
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
    fn normalized(self) -> ApplicationSettings {
        // A remembered chest means this install is upgrading, not first-run.
        // `onboarding_complete` is missing from older config files.
        let onboarding_complete = self.onboarding_complete || self.last_chest.is_some();
        let mut recent_chests = Vec::new();
        for path in self.recent_chests.into_iter().map(PathBuf::from) {
            if datalith_chest::source::is_dir(&path)
                && !datalith_chest::source::is_read_only(&path)
                && !recent_chests.contains(&path)
            {
                recent_chests.push(path);
            }
            if recent_chests.len() == MAX_RECENT_CHESTS {
                break;
            }
        }

        ApplicationSettings {
            last_chest: self
                .last_chest
                .map(PathBuf::from)
                .filter(|path| datalith_chest::source::is_dir(path)),
            recent_chests,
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
                            && super::keymap::parse_keystroke(keys).is_ok()
                    });
                    let id = super::keymap::renamed_shortcut_id(&id).map_or(id, str::to_owned);
                    (!id.is_empty() && valid_keys).then_some((id, shortcut))
                })
                .collect(),
        }
    }

    fn from_settings(settings: &ApplicationSettings) -> Self {
        Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            last_chest: settings
                .last_chest
                .as_ref()
                .map(|path| path.to_string_lossy().into_owned()),
            recent_chests: settings
                .recent_chests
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

pub(super) struct SettingsStore {
    file: PathBuf,
    cached: Option<ApplicationSettings>,
}

impl SettingsStore {
    pub(super) const fn new(file: PathBuf) -> Self {
        Self { file, cached: None }
    }

    fn snapshot(&mut self) -> ApplicationSettings {
        self.cached
            .get_or_insert_with(|| {
                fs::read_to_string(&self.file)
                    .ok()
                    .and_then(|json| serde_json::from_str::<StoredSettings>(&json).ok())
                    .unwrap_or_default()
                    .normalized()
            })
            .clone()
    }

    /// Apply a preference change.
    /// The change remains effective for this run even when persistence fails;
    /// only the write result is returned.
    fn update(&mut self, update: impl FnOnce(&mut ApplicationSettings)) -> Result<()> {
        let mut next = self.snapshot();
        update(&mut next);
        let result = self.persist(&next);
        self.cached = Some(next);
        result
    }

    fn persist(&self, settings: &ApplicationSettings) -> Result<()> {
        let json = serde_json::to_vec(&StoredSettings::from_settings(settings))?;
        super::atomic_file::write(&self.file, &json)
            .with_context(|| format!("Failed to write settings: {}", self.file.display()))
    }
}

#[cfg(not(test))]
fn settings_file() -> PathBuf {
    super::data_dir().join("config.json")
}

#[cfg(not(test))]
static SETTINGS: LazyLock<Mutex<SettingsStore>> =
    LazyLock::new(|| Mutex::new(SettingsStore::new(settings_file())));

#[cfg(not(test))]
fn with_store<R>(read: impl FnOnce(&mut SettingsStore) -> R) -> R {
    // Return the value anyway even if maybe poisoned (mid updating)
    read(
        &mut SETTINGS
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner),
    )
}

// UI tests exercise the real settings API without sharing preferences or touching user data.
#[cfg(test)]
thread_local! {
    static TEST_SETTINGS: std::cell::RefCell<SettingsStore> = std::cell::RefCell::new(
        SettingsStore::new(tests::temp_settings_file("ui"))
    );
}

#[cfg(test)]
pub(super) fn with_store<R>(read: impl FnOnce(&mut SettingsStore) -> R) -> R {
    TEST_SETTINGS.with(|store| read(&mut store.borrow_mut()))
}

#[must_use]
pub fn snapshot() -> ApplicationSettings {
    with_store(SettingsStore::snapshot)
}

fn update(update: impl FnOnce(&mut ApplicationSettings)) -> Result<()> {
    with_store(|store| store.update(update))
}

pub fn set_shortcut_overrides(
    shortcut_overrides: std::collections::BTreeMap<String, ShortcutOverride>,
) -> Result<()> {
    update(|settings| settings.shortcut_overrides = shortcut_overrides)
}

/// Set the mode for existing documents opened in a new tab.
pub fn set_open_new_tab_mode(mode: ViewMode) -> Result<()> {
    update(|settings| settings.open_new_tab_mode = mode)
}

pub fn record_opened_chest(path: &Path) -> Result<()> {
    let path = path.to_path_buf();
    let personal = !datalith_chest::source::is_read_only(&path);
    update(|settings| {
        settings.last_chest = Some(path.clone());
        settings.onboarding_complete = true;
        if personal {
            settings.recent_chests.retain(|recent| recent != &path);
            settings.recent_chests.insert(0, path);
            settings.recent_chests.truncate(MAX_RECENT_CHESTS);
        } else {
            settings.recent_chests.retain(|recent| recent != &path);
        }
    })
}

/// Forget a personal chest without deleting its folder or saved workspace.
pub fn remove_recent_chest(path: &Path) -> Result<()> {
    let path = path.to_path_buf();
    update(|settings| {
        settings.recent_chests.retain(|recent| recent != &path);
        if settings.last_chest.as_ref() == Some(&path) {
            settings.last_chest = None;
        }
    })
}

pub fn set_automatic_updates(enabled: bool) -> Result<()> {
    update(|settings| settings.automatic_updates = enabled)
}

/// Chest folders Datalith knows about, last used first:
/// the last opened chest followed by the other recents.
/// Directories that no longer exist are skipped.
#[must_use]
pub fn known_chest_paths() -> Vec<PathBuf> {
    let settings = snapshot();
    let mut paths: Vec<PathBuf> = Vec::new();
    if let Some(last) = &settings.last_chest {
        paths.push(last.clone());
    }
    for recent in &settings.recent_chests {
        if !paths.contains(recent) {
            paths.push(recent.clone());
        }
    }
    paths.retain(|path| {
        datalith_chest::source::is_dir(path) && !datalith_chest::source::is_read_only(path)
    });
    paths
}

pub fn set_theme_preference(preference: ThemePreference) -> Result<()> {
    update(|settings| settings.theme_preference = preference)
}

/// Persist both current references before updating the session cache.
pub fn replace_theme_slots([light, dark]: &[String; 2]) -> Result<()> {
    with_store(|store| {
        let mut next = store.snapshot();
        next.light_theme_name = Some(light.to_owned());
        next.dark_theme_name = Some(dark.to_owned());
        store.persist(&next)?;
        store.cached = Some(next);
        Ok(())
    })
}

pub fn set_font_scale(scale: f64) -> Result<()> {
    if !scale.is_finite() || !(MIN_FONT_SCALE..=MAX_FONT_SCALE).contains(&scale) {
        bail!("Font scale must be between {MIN_FONT_SCALE} and {MAX_FONT_SCALE}");
    }
    update(|settings| settings.font_scale = scale)
}

pub fn set_server_enabled(enabled: bool) -> Result<()> {
    update(|settings| settings.server.enabled = enabled)
}

pub fn set_server_port(port: u16) -> Result<()> {
    if port == 0 {
        bail!("Server port must be between 1 and 65535");
    }
    update(|settings| settings.server.port = port)
}

pub fn set_server_token(token: Option<String>) -> Result<()> {
    let token = token
        .map(|token| token.trim().to_owned())
        .filter(|token| !token.is_empty());
    update(move |settings| settings.server.token = token)
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn temp_settings_file(test_name: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "datalith-settings-{test_name}-{}-{}.json",
            std::process::id(),
            std::thread::current()
                .name()
                .unwrap_or("test")
                .replace("::", "-")
        ))
    }

    #[test]
    fn older_configs_preserve_typography_scale() {
        let stored: StoredSettings = serde_json::from_str(
            r#"{"schema_version":2,"theme_preference":"dark","font_size_multiplier":1.2}"#,
        )
        .unwrap();
        let settings = stored.normalized();
        assert_eq!(settings.theme_preference, ThemePreference::Dark);
        assert!((settings.font_scale - 1.2).abs() <= f64::EPSILON);
    }

    #[test]
    fn variant_fonts_normalize_names() {
        let mut fonts = FontSettings::default();
        fonts.set_family(FontRole::Interface, Some("  Helvetica  ".into()));
        assert_eq!(fonts.family(FontRole::Interface), Some("Helvetica"));
        assert!(!fonts.is_empty());
        fonts.set_family(FontRole::Interface, None);
        assert!(fonts.is_empty());
    }

    #[test]
    fn legacy_personal_fonts_are_ignored_on_read_and_write() {
        let file = temp_settings_file("legacy-fonts");
        fs::write(&file, r#"{"fonts":{"interface":"Legacy"}}"#).unwrap();
        let mut store = SettingsStore::new(file.clone());
        store
            .update(|settings| settings.theme_preference = ThemePreference::Dark)
            .unwrap();
        assert!(!fs::read_to_string(&file).unwrap().contains("fonts"));
        let _ = fs::remove_file(file);
    }

    #[test]
    fn preference_changes_remain_effective_when_settings_cannot_be_written() {
        let file = with_store(|store| store.file.clone());
        fs::create_dir(&file).unwrap();
        let mode_result = set_open_new_tab_mode(ViewMode::View);
        let theme_result = set_theme_preference(ThemePreference::Dark);
        fs::remove_dir(&file).unwrap();

        assert!(mode_result.is_err());
        assert!(theme_result.is_err());
        let settings = snapshot();
        assert_eq!(settings.open_new_tab_mode(), ViewMode::View);
        assert_eq!(settings.theme_preference, ThemePreference::Dark);
    }

    #[test]
    fn new_tab_mode_defaults_to_edit_and_preserves_saved_reading_choice() {
        assert_eq!(
            ApplicationSettings::default().open_new_tab_mode(),
            ViewMode::Edit
        );

        let missing_preference = StoredSettings::default().normalized();
        assert_eq!(missing_preference.open_new_tab_mode(), ViewMode::Edit);

        let reading_preference: StoredSettings =
            serde_json::from_str(r#"{"open_new_tab_mode":"view"}"#).unwrap();
        assert_eq!(
            reading_preference.normalized().open_new_tab_mode(),
            ViewMode::View
        );
    }

    #[test]
    fn invalid_stored_preferences_are_normalized_in_one_snapshot() {
        let file = temp_settings_file("normalization");
        fs::write(
            &file,
            r#"{"theme_preference":"sepia","light_theme_name":"  ","font_size_multiplier":99}"#,
        )
        .unwrap();

        let settings = SettingsStore::new(file.clone()).snapshot();

        assert_eq!(settings.theme_preference, ThemePreference::System);
        assert_eq!(settings.light_theme_name, None);
        assert!(
            (settings.font_scale - DEFAULT_FONT_SCALE).abs() <= f64::EPSILON,
            "font_scale should normalize to DEFAULT_FONT_SCALE"
        );
        let _ = fs::remove_file(file);
    }

    #[test]
    fn legacy_theme_mode_key_is_ignored_and_defaults_to_system() {
        let file = temp_settings_file("legacy-theme-mode");
        fs::write(&file, r#"{"theme_mode":"dark"}"#).unwrap();

        let settings = SettingsStore::new(file.clone()).snapshot();

        assert_eq!(settings.theme_preference, ThemePreference::System);
        let _ = fs::remove_file(file);
    }

    #[test]
    fn theme_preference_strings_map_to_preferences() {
        let file = temp_settings_file("theme-pref-strings");

        fs::write(&file, r#"{"theme_preference":"light"}"#).unwrap();
        assert_eq!(
            SettingsStore::new(file.clone()).snapshot().theme_preference,
            ThemePreference::Light
        );
        fs::write(&file, r#"{"theme_preference":"dark"}"#).unwrap();
        assert_eq!(
            SettingsStore::new(file.clone()).snapshot().theme_preference,
            ThemePreference::Dark
        );
        fs::write(&file, r#"{"theme_preference":"system"}"#).unwrap();
        assert_eq!(
            SettingsStore::new(file.clone()).snapshot().theme_preference,
            ThemePreference::System
        );
        let _ = fs::remove_file(file);
    }

    #[test]
    fn system_preference_round_trips_through_persistence() {
        let file = temp_settings_file("system-round-trip");
        let mut store = SettingsStore::new(file.clone());

        store
            .update(|settings| settings.theme_preference = ThemePreference::System)
            .unwrap();

        assert_eq!(store.snapshot().theme_preference, ThemePreference::System);
        assert_eq!(
            SettingsStore::new(file.clone()).snapshot().theme_preference,
            ThemePreference::System
        );
        let _ = fs::remove_file(file);
    }

    #[test]
    fn schema_4_shortcuts_survive_an_upgrade_and_a_scope_change() {
        let file = temp_settings_file("shortcut-overrides");
        fs::write(
            &file,
            r#"{"schema_version":4,"shortcut_overrides":{"new-note":"secondary-x","close-tab":null}}"#,
        )
        .unwrap();
        let mut store = SettingsStore::new(file.clone());
        let settings = store.snapshot();
        let remapped = &settings.shortcut_overrides["new-note"];
        assert_eq!(remapped.keys.as_deref(), Some("secondary-x"));
        assert_eq!(remapped.zone, None);
        assert_eq!(settings.shortcut_overrides["close-tab"].keys, None);

        store
            .update(|settings| {
                settings
                    .shortcut_overrides
                    .get_mut("new-note")
                    .unwrap()
                    .zone = Some("sidebar".into());
            })
            .unwrap();
        let reloaded = SettingsStore::new(file.clone())
            .snapshot()
            .shortcut_overrides;
        assert_eq!(reloaded["new-note"].keys.as_deref(), Some("secondary-x"));
        assert_eq!(reloaded["new-note"].zone.as_deref(), Some("sidebar"));
        assert_eq!(reloaded["close-tab"].keys, None);
        fs::remove_file(file).unwrap();
    }

    #[test]
    fn resolve_derives_theme_mode_from_preference_and_appearance() {
        assert_eq!(
            ThemePreference::Light.resolve(WindowAppearance::Dark),
            ThemeMode::Light
        );
        assert_eq!(
            ThemePreference::Dark.resolve(WindowAppearance::Light),
            ThemeMode::Dark
        );
        assert_eq!(
            ThemePreference::System.resolve(WindowAppearance::Dark),
            ThemeMode::Dark
        );
        assert_eq!(
            ThemePreference::System.resolve(WindowAppearance::VibrantDark),
            ThemeMode::Dark
        );
        assert_eq!(
            ThemePreference::System.resolve(WindowAppearance::Light),
            ThemeMode::Light
        );
        assert_eq!(
            ThemePreference::System.resolve(WindowAppearance::VibrantLight),
            ThemeMode::Light
        );
        assert_eq!(
            ThemePreference::Light.to_window_appearance(),
            Some(WindowAppearance::Light)
        );
        assert_eq!(
            ThemePreference::Dark.to_window_appearance(),
            Some(WindowAppearance::Dark)
        );
        assert_eq!(ThemePreference::System.to_window_appearance(), None);
        assert_eq!(
            gpui_kit::component::ThemeMode::from(ThemeMode::Light),
            gpui_kit::component::ThemeMode::Light
        );
        assert_eq!(
            gpui_kit::component::ThemeMode::from(ThemeMode::Dark),
            gpui_kit::component::ThemeMode::Dark
        );
        assert_eq!(
            ThemeMode::Light.window_appearance(),
            WindowAppearance::Light
        );
        assert_eq!(ThemeMode::Dark.window_appearance(), WindowAppearance::Dark);
    }

    #[test]
    fn v1_config_without_server_section_migrates_to_defaults() {
        let file = temp_settings_file("v1-server-migration");
        fs::write(
            &file,
            r#"{"schema_version":1,"theme_preference":"dark","font_size_multiplier":1.2}"#,
        )
        .unwrap();

        let settings = SettingsStore::new(file.clone()).snapshot();

        assert_eq!(settings.server, ServerSettings::default());
        assert!(settings.server.enabled());
        assert_eq!(settings.server.port(), DEFAULT_SERVER_PORT);
        assert_eq!(settings.server.token(), None);
        let _ = fs::remove_file(file);
    }

    #[test]
    fn server_settings_round_trip_and_normalize() {
        let file = temp_settings_file("server-round-trip");
        let mut store = SettingsStore::new(file.clone());
        store
            .update(|settings| {
                settings.server.enabled = false;
                settings.server.port = 50000;
                settings.server.token = Some("  secret  ".to_owned());
            })
            .unwrap();

        let reloaded = SettingsStore::new(file.clone()).snapshot();
        assert!(!reloaded.server.enabled());
        assert_eq!(reloaded.server.port(), 50000);
        assert_eq!(reloaded.server.token(), Some("secret"));

        fs::write(
            &file,
            r#"{"schema_version":2,"server":{"enabled":true,"port":0,"token":"   "}}"#,
        )
        .unwrap();
        let normalized = SettingsStore::new(file.clone()).snapshot();
        assert_eq!(normalized.server.port(), DEFAULT_SERVER_PORT);
        assert_eq!(normalized.server.token(), None);
        let _ = fs::remove_file(file);
    }

    #[test]
    fn automatic_updates_default_to_enabled_and_persist_opt_out() {
        let file = temp_settings_file("automatic-updates");
        let mut store = SettingsStore::new(file.clone());

        assert!(store.snapshot().automatic_updates);
        store
            .update(|settings| settings.automatic_updates = false)
            .unwrap();
        assert!(!store.snapshot().automatic_updates);
        assert!(
            !SettingsStore::new(file.clone())
                .snapshot()
                .automatic_updates
        );
        let _ = fs::remove_file(file);
    }

    #[test]
    fn recording_a_chest_persists_last_and_recent_chest_together() {
        let directory = std::env::temp_dir().join(format!(
            "datalith-chest-{}-{}",
            std::process::id(),
            std::thread::current()
                .name()
                .unwrap_or("test")
                .replace("::", "-")
        ));
        fs::create_dir_all(&directory).unwrap();
        let file = temp_settings_file("round-trip");
        let mut store = SettingsStore::new(file.clone());

        store
            .update(|settings| {
                settings.last_chest = Some(directory.clone());
                settings.recent_chests = vec![directory.clone()];
                settings.theme_preference = ThemePreference::Dark;
            })
            .unwrap();
        let reloaded = SettingsStore::new(file.clone()).snapshot();

        assert_eq!(reloaded.last_chest, Some(directory.clone()));
        assert_eq!(reloaded.recent_chests, vec![directory.clone()]);
        assert_eq!(reloaded.theme_preference, ThemePreference::Dark);
        let _ = fs::remove_file(file);
        let _ = fs::remove_dir(directory);
    }

    #[test]
    fn embedded_chest_stays_as_last_chest_but_is_not_a_personal_recent() {
        crate::app::docs::init_environment();
        let docs = crate::app::docs::DOCUMENTATION.root();
        let personal = std::env::temp_dir().join(format!(
            "datalith-personal-chest-{}-{}",
            std::process::id(),
            std::thread::current()
                .name()
                .unwrap_or("test")
                .replace("::", "-")
        ));
        fs::create_dir_all(&personal).unwrap();

        let normalized = StoredSettings {
            last_chest: Some(docs.to_string_lossy().into_owned()),
            recent_chests: vec![
                docs.to_string_lossy().into_owned(),
                personal.to_string_lossy().into_owned(),
            ],
            onboarding_complete: true,
            ..StoredSettings::default()
        }
        .normalized();

        assert_eq!(normalized.last_chest, Some(docs));
        assert_eq!(normalized.recent_chests, vec![personal.clone()]);
        assert!(normalized.onboarding_complete);
        let _ = fs::remove_dir(personal);
    }

    #[test]
    fn settings_written_before_the_chest_rename_are_read() {
        let directory = std::env::temp_dir().join(format!(
            "datalith-legacy-settings-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&directory).unwrap();
        let stored: StoredSettings = serde_json::from_value(serde_json::json!({
            "last_vault": directory,
            "recent_vaults": [directory],
            "shortcut_overrides": {
                "open-vault": "secondary-shift-o",
                "open-vault-selector": null,
            },
        }))
        .unwrap();
        let normalized = stored.normalized();
        assert_eq!(normalized.last_chest, Some(directory.clone()));
        assert_eq!(normalized.recent_chests, vec![directory.clone()]);
        assert_eq!(
            normalized.shortcut_overrides["open-chest"].keys.as_deref(),
            Some("secondary-shift-o")
        );
        assert_eq!(
            normalized.shortcut_overrides["open-chest-selector"].keys,
            None
        );
        assert!(!normalized.shortcut_overrides.contains_key("open-vault"));

        let written = serde_json::to_value(StoredSettings::from_settings(&normalized)).unwrap();
        assert!(written.get("last_chest").is_some());
        assert!(written.get("last_vault").is_none());
        let _ = fs::remove_dir_all(directory);
    }

    #[test]
    fn remembered_chest_marks_onboarding_complete_when_the_flag_is_missing() {
        let directory = std::env::temp_dir().join(format!(
            "datalith-upgrade-chest-{}-{}",
            std::process::id(),
            std::thread::current()
                .name()
                .unwrap_or("test")
                .replace("::", "-")
        ));
        fs::create_dir_all(&directory).unwrap();

        let stored: StoredSettings =
            serde_json::from_value(serde_json::json!({"last_chest": directory})).unwrap();
        let normalized = stored.normalized();
        assert!(normalized.onboarding_complete);
        assert_eq!(normalized.last_chest, Some(directory.clone()));

        let vanished: StoredSettings =
            serde_json::from_str(r#"{"last_chest":"/gone/chest"}"#).unwrap();
        let normalized = vanished.normalized();
        assert!(normalized.onboarding_complete);
        assert_eq!(normalized.last_chest, None);

        let first_run: StoredSettings = serde_json::from_str(r"{}").unwrap();
        assert!(!first_run.normalized().onboarding_complete);

        let _ = fs::remove_dir(directory);
    }
}
