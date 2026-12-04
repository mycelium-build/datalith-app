//! Settings and theming (S8C, architecture §12.4, §11 decision 16): the schema's pages and
//! defaults, the System · Light · Dark preference against the device's appearance, slots, imported
//! themes, fonts per variant and the licences. No vault is needed.
#![allow(
    clippy::panic,
    clippy::panic_in_result_fn,
    clippy::indexing_slicing,
    clippy::too_many_lines,
    reason = "a test fails by panicking; one test walks a whole page"
)]

use std::path::Path;

use datalith_native_core::catalog::{SettingId, SettingsPageId};
use datalith_native_core::testing::TestShell;
use datalith_native_core::{
    Action, AppConfig, CommandId, Effect, FontFace, LayoutClass, PlatformKind, SettingControl,
    SettingRow, SettingsPage, SettingsView, ThemeView,
};

fn config(dir: &Path, system_dark: bool) -> AppConfig {
    AppConfig {
        data_dir: dir.join("data").display().to_string(),
        cache_dir: dir.join("cache").display().to_string(),
        platform: PlatformKind::Ios,
        layout: LayoutClass::Compact,
        system_dark,
        locale: "en".to_owned(),
    }
}

fn started(dir: &Path, system_dark: bool) -> TestShell {
    let mut shell = TestShell::new(config(dir, system_dark));
    shell.dispatch(Action::AppStarted);
    shell.complete_jobs();
    shell
}

fn settings(shell: &TestShell) -> SettingsView {
    shell.snapshot().settings.unwrap_or_default()
}

fn theme(shell: &TestShell) -> ThemeView {
    shell.snapshot().theme.unwrap_or_default()
}

fn page(shell: &TestShell, page: SettingsPageId) -> SettingsPage {
    settings(shell)
        .pages
        .into_iter()
        .find(|shown| shown.page == page)
        .unwrap_or_else(|| panic!("no page {page:?}"))
}

fn row(shell: &TestShell, id: SettingId) -> SettingRow {
    settings(shell)
        .pages
        .into_iter()
        .flat_map(|page| page.groups)
        .flat_map(|group| group.rows)
        .find(|row| row.id == id)
        .unwrap_or_else(|| panic!("no row {id:?}"))
}

fn set(shell: &mut TestShell, id: SettingId, value: &str) {
    shell.dispatch(Action::SettingSet {
        id,
        value: value.to_owned(),
    });
}

/// Writes the preferences and starts again on the same data.
fn relaunch(shell: &mut TestShell, dir: &Path, system_dark: bool) -> TestShell {
    shell.dispatch(Action::AppPaused);
    shell.complete_jobs();
    started(dir, system_dark)
}

#[test]
fn settings_pages_follow_the_schema() {
    let dir = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let shell = started(dir.path(), false);
    let shape = |page: SettingsPageId| -> Vec<(Option<String>, Vec<String>)> {
        self::page(&shell, page)
            .groups
            .into_iter()
            .map(|group| {
                let keys = group.rows.into_iter().map(|row| row.key).collect();
                (group.title, keys)
            })
            .collect()
    };
    let group = |title: Option<&str>, keys: &[&str]| {
        (
            title.map(str::to_owned),
            keys.iter().map(|key| (*key).to_owned()).collect::<Vec<_>>(),
        )
    };
    // Decision 16: General · Appearance · About, no Documentation row.
    assert_eq!(
        shape(SettingsPageId::Root),
        [
            group(Some("General"), &["general.open_mode"]),
            group(
                Some("Appearance"),
                &["appearance.theme", "appearance.fonts"]
            ),
            group(
                Some("About"),
                &[
                    "about.version",
                    "about.licences",
                    "about.privacy",
                    "about.terms",
                    "about.source"
                ]
            ),
        ]
    );
    // The mode at the top of the Theme page; no search field.
    assert_eq!(
        shape(SettingsPageId::Theme),
        [
            group(None, &["theme.mode"]),
            group(Some("Custom"), &["theme.import", "theme.custom"]),
            group(Some("Built-in"), &["theme.built_in"]),
        ]
    );
    assert_eq!(
        shape(SettingsPageId::Fonts),
        [group(
            None,
            &[
                "fonts.variant",
                "fonts.interface",
                "fonts.reading",
                "fonts.headings",
                "fonts.code",
                "fonts.reset"
            ]
        )]
    );
    // Defaults read from the schema.
    assert_eq!(
        row(&shell, SettingId::GeneralOpenMode)
            .value_text
            .as_deref(),
        Some("Reading")
    );
    assert_eq!(
        row(&shell, SettingId::AppearanceTheme)
            .value_text
            .as_deref(),
        Some("Datalith · System")
    );
    assert_eq!(
        row(&shell, SettingId::ThemeMode).value_text.as_deref(),
        Some("System")
    );
    let version = row(&shell, SettingId::AboutVersion);
    assert_eq!(version.label, "Datalith");
    assert!(
        version
            .value_text
            .is_some_and(|text| text.starts_with(env!("CARGO_PKG_VERSION")))
    );
    let SettingControl::Link { url } = row(&shell, SettingId::AboutSource).control else {
        panic!("Release source is a link");
    };
    assert!(url.ends_with(&format!("/releases/tag/v{}", env!("CARGO_PKG_VERSION"))));
    // The same five families on both platforms.
    let SettingControl::FontFamily { options } = row(&shell, SettingId::FontsHeadings).control
    else {
        panic!("Headings is a font family");
    };
    let labels: Vec<&str> = options.iter().map(|option| option.label.as_str()).collect();
    assert_eq!(
        labels,
        [
            "Default",
            "System sans",
            "System serif",
            "System monospace",
            "Pixeloid Sans"
        ]
    );
    assert_eq!(
        row(&shell, SettingId::FontsHeadings).value_text.as_deref(),
        Some("Default · Pixeloid Sans")
    );
    // One list of licences, Datalith's own first.
    let SettingControl::LicenceList { licences } = row(&shell, SettingId::LicencesList).control
    else {
        panic!("the licences are a list");
    };
    assert_eq!(licences[0].title, "MIT License (Datalith)");
    assert!(licences.len() > 50);
    let text = datalith_native_core::settings::licence_text(&licences[0].key).unwrap_or_default();
    assert!(text.contains("Permission is hereby granted"));
    let pixeloid = licences
        .iter()
        .find(|licence| licence.title == "Pixeloid Sans")
        .unwrap_or_else(|| panic!("Pixeloid Sans has a licence"));
    assert!(
        datalith_native_core::settings::licence_text(&pixeloid.key)
            .unwrap_or_default()
            .contains("SIL OPEN FONT LICENSE")
    );
}

#[test]
fn system_mode_follows_the_device_and_forced_modes_do_not() {
    let dir = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let mut shell = started(dir.path(), false);
    let shown = theme(&shell);
    assert!(!shown.dark && shown.follows_system);
    assert_eq!(shown.variant, "Datalith Light");
    assert_eq!(shown.heading_scale.len(), 6);
    shell.dispatch(Action::SystemAppearanceChanged { dark: true });
    let shown = theme(&shell);
    assert!(shown.dark);
    assert_eq!(shown.variant, "Datalith Dark");
    let SettingControl::ThemeGallery { families } = row(&shell, SettingId::ThemeBuiltIn).control
    else {
        panic!("the built-in themes are a gallery");
    };
    // A card opens on the variant applied for the appearance in use.
    assert_eq!(families[0].shown, "Datalith Dark");
    set(&mut shell, SettingId::ThemeMode, "light");
    let shown = theme(&shell);
    assert!(!shown.dark && !shown.follows_system);
    assert_eq!(shown.variant, "Datalith Light");
    // A forced mode offers only its own variants.
    let SettingControl::ThemeGallery { families } = row(&shell, SettingId::ThemeBuiltIn).control
    else {
        panic!("the built-in themes are a gallery");
    };
    assert!(
        families
            .iter()
            .flat_map(|family| &family.variants)
            .all(|variant| !variant.dark)
    );
    assert_eq!(families[0].name, "Datalith");
    // A value the schema does not offer changes nothing.
    set(&mut shell, SettingId::ThemeMode, "sepia");
    assert!(!theme(&shell).follows_system);
}

#[test]
fn a_variant_takes_its_own_slot_and_survives_a_relaunch() {
    let dir = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let mut shell = started(dir.path(), false);
    shell.dispatch(Action::ThemeVariantApplied {
        variant: "Gruvbox Dark".to_owned(),
    });
    // The light slot keeps its variant; the dark one shows once the device is dark.
    assert_eq!(theme(&shell).variant, "Datalith Light");
    let light = theme(&shell).colors;
    shell.dispatch(Action::SystemAppearanceChanged { dark: true });
    assert_eq!(theme(&shell).variant, "Gruvbox Dark");
    assert_eq!(theme(&shell).colors.background, 0x1d20_21ff);
    let mut shell = relaunch(&mut shell, dir.path(), true);
    assert_eq!(theme(&shell).variant, "Gruvbox Dark");
    shell.dispatch(Action::SystemAppearanceChanged { dark: false });
    assert_eq!(theme(&shell).colors, light);
    assert_eq!(
        row(&shell, SettingId::AppearanceTheme)
            .value_text
            .as_deref(),
        Some("Datalith · System")
    );
    // An unknown variant changes nothing.
    shell.dispatch(Action::ThemeVariantApplied {
        variant: "Nowhere Dark".to_owned(),
    });
    assert_eq!(theme(&shell).variant, "Datalith Light");
}

const ORCHARD: &str = r##"{"name":"Orchard","themes":[
  {"name":"Orchard Day","mode":"light","colors":{"background":"#dccbdd","foreground":"#202020"}},
  {"name":"Orchard Night","mode":"dark","colors":{"background":"#101010"}}]}"##;

#[test]
fn an_imported_theme_can_be_applied_then_removed() {
    let dir = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let mut shell = started(dir.path(), false);
    shell.dispatch(Action::SettingsPagePushed {
        page: SettingsPageId::Theme,
    });
    shell.dispatch(Action::Command {
        id: CommandId::ThemeImport,
    });
    assert_eq!(shell.effects.last(), Some(&Effect::PickThemeFile));
    shell.dispatch(Action::ThemeFilePicked {
        name: "Orchard.json".to_owned(),
        bytes: ORCHARD.as_bytes().to_vec(),
    });
    shell.dispatch(Action::ThemeVariantApplied {
        variant: "Orchard Day".to_owned(),
    });
    assert_eq!(theme(&shell).colors.background, 0xdccb_ddff);
    // An invalid file leaves the themes as they were and says why.
    shell.dispatch(Action::ThemeFilePicked {
        name: "Broken.json".to_owned(),
        bytes: b"{ not json".to_vec(),
    });
    let toasts = shell.snapshot().shell.map_or_default(|view| view.toasts);
    assert!(
        toasts
            .iter()
            .any(|toast| toast.text.starts_with("Couldn’t import theme."))
    );
    // A second import of the same file is a copy.
    shell.dispatch(Action::ThemeFilePicked {
        name: "Orchard.json".to_owned(),
        bytes: ORCHARD.as_bytes().to_vec(),
    });
    let mut shell = relaunch(&mut shell, dir.path(), false);
    let SettingControl::ThemeGallery { families } = row(&shell, SettingId::ThemeCustom).control
    else {
        panic!("the custom themes are a gallery");
    };
    let names: Vec<&str> = families.iter().map(|family| family.name.as_str()).collect();
    assert_eq!(names, ["Orchard", "Orchard - Copy"]);
    assert!(families.iter().all(|family| family.removable));
    assert_eq!(theme(&shell).variant, "Orchard Day");
    shell.dispatch(Action::ThemeRemoved {
        family: "Orchard".to_owned(),
    });
    assert_eq!(theme(&shell).variant, "Datalith Light");
    let shell = relaunch(&mut shell, dir.path(), false);
    let SettingControl::ThemeGallery { families } = row(&shell, SettingId::ThemeCustom).control
    else {
        panic!("the custom themes are a gallery");
    };
    assert_eq!(families.len(), 1);
}

#[test]
fn fonts_are_per_variant_and_reset_to_the_theme() {
    let dir = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let mut shell = started(dir.path(), false);
    shell.dispatch(Action::SettingsPagePushed {
        page: SettingsPageId::Fonts,
    });
    assert_eq!(
        row(&shell, SettingId::FontsVariant).value_text.as_deref(),
        Some("Datalith Light")
    );
    set(&mut shell, SettingId::FontsReading, "serif");
    set(&mut shell, SettingId::FontsCode, "pixeloid");
    assert_eq!(theme(&shell).fonts.reading, FontFace::Serif);
    assert_eq!(theme(&shell).fonts.code, FontFace::Pixeloid);
    assert_eq!(
        row(&shell, SettingId::FontsReading).value_text.as_deref(),
        Some("System serif")
    );
    // The dark variant keeps its own.
    set(&mut shell, SettingId::FontsVariant, "dark");
    assert_eq!(
        row(&shell, SettingId::FontsReading).value_text.as_deref(),
        Some("Default · System sans")
    );
    shell.dispatch(Action::SystemAppearanceChanged { dark: true });
    assert_eq!(theme(&shell).fonts.reading, FontFace::Sans);
    shell.dispatch(Action::SystemAppearanceChanged { dark: false });
    let mut shell = relaunch(&mut shell, dir.path(), false);
    assert_eq!(theme(&shell).fonts.reading, FontFace::Serif);
    shell.dispatch(Action::SettingsPagePushed {
        page: SettingsPageId::Fonts,
    });
    shell.dispatch(Action::Command {
        id: CommandId::FontsReset,
    });
    assert_eq!(theme(&shell).fonts.reading, FontFace::Sans);
    assert_eq!(theme(&shell).fonts.code, FontFace::Mono);
    assert_eq!(theme(&shell).fonts.headings, FontFace::Pixeloid);
}

#[test]
fn settings_open_from_the_toolbar_and_back_closes_them_page_by_page() {
    let dir = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let mut shell = TestShell::new(AppConfig {
        platform: PlatformKind::Android,
        ..config(dir.path(), false)
    });
    shell.dispatch(Action::AppStarted);
    shell.complete_jobs();
    let open = |shell: &TestShell| shell.snapshot().shell.map_or_default(|view| view.settings);
    shell.dispatch(Action::Command {
        id: CommandId::SettingsOpen,
    });
    assert_eq!(open(&shell), [SettingsPageId::Root]);
    shell.dispatch(Action::SettingsPagePushed {
        page: SettingsPageId::Theme,
    });
    assert_eq!(open(&shell), [SettingsPageId::Root, SettingsPageId::Theme]);
    shell.dispatch(Action::SystemBack);
    assert_eq!(open(&shell), [SettingsPageId::Root]);
    shell.dispatch(Action::SettingsPopped);
    assert_eq!(open(&shell), []);
}
