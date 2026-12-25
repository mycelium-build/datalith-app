mod schema;
#[cfg(test)]
mod tests;
mod types;

use std::fs;
use std::path::{Path, PathBuf};
#[cfg(not(test))]
use std::sync::{LazyLock, Mutex};

use anyhow::{Context, Result, bail};
use datalith_ui::handler::ViewMode;

use schema::StoredSettings;
pub use types::{
    ApplicationSettings, FontRole, FontSettings, MAX_FONT_SCALE, MIN_FONT_SCALE, ShortcutOverride,
    ThemeKind, ThemePreference,
};

pub(super) const MAX_RECENT_VAULTS: usize = 10;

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
        datalith_vault::file_ops::write_atomic(&self.file, &json)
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

pub fn record_opened_vault(path: &Path) -> Result<()> {
    let path = path.to_path_buf();
    let personal = !datalith_vault::source::is_read_only(&path);
    update(|settings| {
        settings.last_vault = Some(path.clone());
        settings.onboarding_complete = true;
        if personal {
            settings.recent_vaults.retain(|recent| recent != &path);
            settings.recent_vaults.insert(0, path);
            settings.recent_vaults.truncate(MAX_RECENT_VAULTS);
        } else {
            settings.recent_vaults.retain(|recent| recent != &path);
        }
    })
}

/// Forget a personal vault without deleting its folder or saved workspace.
pub fn remove_recent_vault(path: &Path) -> Result<()> {
    let path = path.to_path_buf();
    update(|settings| {
        settings.recent_vaults.retain(|recent| recent != &path);
        if settings.last_vault.as_ref() == Some(&path) {
            settings.last_vault = None;
        }
    })
}

pub fn set_automatic_updates(enabled: bool) -> Result<()> {
    update(|settings| settings.automatic_updates = enabled)
}

/// Vault folders Datalith knows about, last used first:
/// the last opened vault followed by the other recents.
/// Directories that no longer exist are skipped.
#[must_use]
pub fn known_vault_paths() -> Vec<PathBuf> {
    let settings = snapshot();
    let mut paths: Vec<PathBuf> = Vec::new();
    if let Some(last) = &settings.last_vault {
        paths.push(last.clone());
    }
    for recent in &settings.recent_vaults {
        if !paths.contains(recent) {
            paths.push(recent.clone());
        }
    }
    paths.retain(|path| {
        datalith_vault::source::is_dir(path) && !datalith_vault::source::is_read_only(path)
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
