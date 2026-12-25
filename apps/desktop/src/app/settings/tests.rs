use std::fs;
use std::path::PathBuf;

use datalith_ui::handler::ViewMode;
use gpui_kit::WindowAppearance;

use super::schema::StoredSettings;
use super::types::{DEFAULT_FONT_SCALE, DEFAULT_SERVER_PORT, ServerSettings, ThemeMode};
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
fn recording_a_vault_persists_last_and_recent_vault_together() {
    let directory = std::env::temp_dir().join(format!(
        "datalith-vault-{}-{}",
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
            settings.last_vault = Some(directory.clone());
            settings.recent_vaults = vec![directory.clone()];
            settings.theme_preference = ThemePreference::Dark;
        })
        .unwrap();
    let reloaded = SettingsStore::new(file.clone()).snapshot();

    assert_eq!(reloaded.last_vault, Some(directory.clone()));
    assert_eq!(reloaded.recent_vaults, vec![directory.clone()]);
    assert_eq!(reloaded.theme_preference, ThemePreference::Dark);
    let _ = fs::remove_file(file);
    let _ = fs::remove_dir(directory);
}

#[test]
fn embedded_vault_stays_as_last_vault_but_is_not_a_personal_recent() {
    crate::app::docs::init_environment();
    let docs = crate::app::docs::DOCUMENTATION.root();
    let personal = std::env::temp_dir().join(format!(
        "datalith-personal-vault-{}-{}",
        std::process::id(),
        std::thread::current()
            .name()
            .unwrap_or("test")
            .replace("::", "-")
    ));
    fs::create_dir_all(&personal).unwrap();

    let mut stored = StoredSettings::default();
    stored.last_vault = Some(docs.to_string_lossy().into_owned());
    stored.recent_vaults = vec![
        docs.to_string_lossy().into_owned(),
        personal.to_string_lossy().into_owned(),
    ];
    stored.onboarding_complete = true;
    let normalized = stored.normalized();

    assert_eq!(normalized.last_vault, Some(docs));
    assert_eq!(normalized.recent_vaults, vec![personal.clone()]);
    assert!(normalized.onboarding_complete);
    let _ = fs::remove_dir(personal);
}

#[test]
fn remembered_vault_marks_onboarding_complete_when_the_flag_is_missing() {
    let directory = std::env::temp_dir().join(format!(
        "datalith-upgrade-vault-{}-{}",
        std::process::id(),
        std::thread::current()
            .name()
            .unwrap_or("test")
            .replace("::", "-")
    ));
    fs::create_dir_all(&directory).unwrap();

    let stored: StoredSettings =
        serde_json::from_value(serde_json::json!({"last_vault": directory})).unwrap();
    let normalized = stored.normalized();
    assert!(normalized.onboarding_complete);
    assert_eq!(normalized.last_vault, Some(directory.clone()));

    let vanished: StoredSettings = serde_json::from_str(r#"{"last_vault":"/gone/vault"}"#).unwrap();
    let normalized = vanished.normalized();
    assert!(normalized.onboarding_complete);
    assert_eq!(normalized.last_vault, None);

    let first_run: StoredSettings = serde_json::from_str(r"{}").unwrap();
    assert!(!first_run.normalized().onboarding_complete);

    let _ = fs::remove_dir(directory);
}
