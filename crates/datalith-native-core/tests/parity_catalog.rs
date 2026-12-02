//! The catalog is closed and committed (architecture §7.4, §12.2–12.6): the manifest is the
//! catalog, every command has a place, every string exists and is used, and the platform is read
//! only to derive capabilities.
#![allow(clippy::panic, reason = "a test fails by panicking")]

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use datalith_native_core::catalog::{
    ASYMMETRIC, Availability, COMMAND_PLACEMENTS, Capabilities, Capability, CommandId, SETTINGS,
    ScreenId, SettingId, SettingKind, SettingValue, SettingsPageId, SurfaceId, WALK, WalkSpec,
    manifest,
};
use datalith_native_core::strings::{self, LOCALES, TextId};
use datalith_native_core::{PlatformKind, catalog};
use serde_json::Value;

fn crate_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// Every `.rs` file under `dir`.
fn rust_sources(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap_or_else(|error| panic!("{}: {error}", dir.display()))
    {
        let path = entry.unwrap_or_else(|error| panic!("{error}")).path();
        if path.is_dir() {
            rust_sources(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            out.push(path);
        }
    }
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

/// Whether `text` holds `word` with no identifier character right after it.
fn has_word(text: &str, word: &str) -> bool {
    text.match_indices(word).any(|(at, _)| {
        !text
            .get(at.saturating_add(word.len())..)
            .and_then(|rest| rest.chars().next())
            .is_some_and(|next| next.is_alphanumeric() || next == '_')
    })
}

#[test]
fn parity_manifest_is_current() {
    let path = crate_dir().join("../../fixtures/parity/manifest.json");
    let mut expected =
        serde_json::to_string_pretty(&manifest()).unwrap_or_else(|error| panic!("{error}"));
    expected.push('\n');
    if std::env::var_os("UPDATE_GOLDEN").is_some_and(|value| value == "1") {
        assert!(
            std::env::var_os("CI").is_none(),
            "UPDATE_GOLDEN=1 is refused when CI is set: regenerate the manifest locally"
        );
        std::fs::write(&path, &expected).unwrap_or_else(|error| panic!("{error}"));
        return;
    }
    let committed = std::fs::read_to_string(&path).unwrap_or_default();
    let committed_value: Value = serde_json::from_str(&committed).unwrap_or(Value::Null);
    assert!(
        committed_value == manifest() && committed == expected,
        "fixtures/parity/manifest.json is not the catalog: run \
         UPDATE_GOLDEN=1 cargo test -p datalith-native-core --test parity_catalog \
         and review the diff, which is what the apps now offer"
    );
}

fn key_is_stable(key: &str) -> bool {
    !key.is_empty()
        && key
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '.' || c == '_')
        && !key.starts_with('.')
        && !key.ends_with('.')
}

fn unique<'a>(what: &str, keys: impl IntoIterator<Item = &'a str>) {
    let mut seen = BTreeSet::new();
    for key in keys {
        assert!(
            key_is_stable(key),
            "{what} key {key:?} is not lower.dotted_case"
        );
        assert!(seen.insert(key), "{what} key {key:?} is used twice");
    }
}

#[test]
fn parity_catalog_is_closed() {
    unique("command", CommandId::ALL.iter().map(|id| id.spec().key));
    unique("surface", SurfaceId::ALL.iter().map(|id| id.key()));
    unique("screen", ScreenId::ALL.iter().map(|id| id.key()));
    unique("walk step", WALK.iter().map(|step| step.key));
    unique("setting", SETTINGS.iter().map(|setting| setting.key));
    unique(
        "settings page",
        SettingsPageId::ALL.iter().map(|id| id.key()),
    );

    // Every command is placed on a surface or bound to a shortcut.
    for id in CommandId::ALL {
        assert!(
            COMMAND_PLACEMENTS
                .iter()
                .any(|placement| placement.command == *id)
                || id.spec().shortcut.is_some(),
            "{} has no placement and no shortcut: add a Placement to catalog/table.rs",
            id.name()
        );
    }
    // A command sits once per surface, and no two share a slot.
    let mut slots = BTreeSet::new();
    let mut seen = BTreeSet::new();
    for placement in COMMAND_PLACEMENTS {
        assert!(
            slots.insert((placement.surface, placement.group, placement.order)),
            "{} group {} order {} holds two commands",
            placement.surface.name(),
            placement.group,
            placement.order
        );
        assert!(
            seen.insert((placement.surface, placement.command)),
            "{} is placed twice on {}",
            placement.command.name(),
            placement.surface.name()
        );
    }
    // Every surface belongs to a screen.
    for surface in SurfaceId::ALL {
        assert!(
            ScreenId::ALL
                .iter()
                .any(|screen| screen.surfaces().contains(surface)),
            "{} is on no screen",
            surface.name()
        );
    }
    // Every screen and surface is walked, and every placed command is shown by some step: an
    // entry handled but never shown would escape the device walk.
    for screen in ScreenId::ALL {
        assert!(
            WALK.iter().any(|step| step.screen == *screen),
            "{} has no walk step",
            screen.name()
        );
    }
    let shown: BTreeSet<&str> = WALK.iter().flat_map(WalkSpec::keys).collect();
    for placement in COMMAND_PLACEMENTS {
        let key = placement.command.spec().key;
        assert!(
            shown.contains(key),
            "{key} on {} is shown by no walk step",
            placement.surface.name()
        );
    }
    settings_are_closed();
    // What the shells get is the same catalog.
    let shells = catalog("en");
    assert_eq!(shells.commands.len(), CommandId::ALL.len());
    assert_eq!(shells.walk.len(), WALK.len());
}

/// Every setting has a page, a label, a valid default, and one spec.
fn settings_are_closed() {
    for id in SettingId::ALL {
        assert_eq!(
            SETTINGS.iter().filter(|setting| setting.id == *id).count(),
            1,
            "{} needs exactly one SettingSpec",
            id.name()
        );
    }
    let mut setting_slots = BTreeSet::new();
    for setting in SETTINGS {
        assert!(
            setting_slots.insert((setting.page, setting.group, setting.order)),
            "{}: two settings share page, group and order",
            setting.key
        );
        match (setting.kind, setting.default) {
            (SettingKind::Choice { options }, SettingValue::Choice(default)) => {
                unique(setting.key, options.iter().map(|option| option.key));
                assert!(
                    options.iter().any(|option| option.key == default),
                    "{}: the default {default:?} is not an option",
                    setting.key
                );
            }
            (SettingKind::Choice { .. }, SettingValue::None) => {
                panic!("{}: a choice needs a default", setting.key)
            }
            (_, SettingValue::None) => {}
            (_, SettingValue::Choice(_)) => {
                panic!("{}: only a choice stores a value", setting.key)
            }
        }
        if let SettingKind::Navigate { page } = setting.kind {
            assert_ne!(
                page, setting.page,
                "{} navigates to its own page",
                setting.key
            );
        }
    }
}

#[test]
fn parity_strings_are_complete() {
    let dir = crate_dir().join("strings");
    let mut files = BTreeMap::new();
    for entry in std::fs::read_dir(&dir).unwrap_or_else(|error| panic!("{error}")) {
        let path = entry.unwrap_or_else(|error| panic!("{error}")).path();
        let language = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or_default()
            .to_owned();
        assert!(
            path.extension().is_some_and(|ext| ext == "toml"),
            "strings/ holds only <language>.toml files, not {}",
            path.display()
        );
        let table = strings::parse(&read(&path))
            .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        assert!(
            LOCALES.iter().any(|(name, _)| *name == language),
            "strings/{language}.toml is not embedded: list it in strings::LOCALES"
        );
        files.insert(language, table);
    }
    for (language, _) in LOCALES {
        assert!(
            files.contains_key(*language),
            "strings::LOCALES lists {language} but strings/{language}.toml is missing"
        );
    }
    let english = files
        .get(strings::FALLBACK)
        .unwrap_or_else(|| panic!("strings/en.toml is missing"));

    let ids: BTreeSet<&str> = TextId::ALL.iter().map(|id| id.key()).collect();
    let keys: BTreeSet<&str> = english.texts.keys().map(String::as_str).collect();
    let missing: Vec<_> = ids.difference(&keys).collect();
    let unnamed: Vec<_> = keys.difference(&ids).collect();
    assert!(missing.is_empty(), "strings/en.toml lacks {missing:?}");
    assert!(
        unnamed.is_empty(),
        "strings/en.toml has keys no TextId names: {unnamed:?}"
    );
    for (key, text) in &english.texts {
        assert!(!text.trim().is_empty(), "strings/en.toml: {key} is blank");
    }
    for name in ["app_name", "share_name"] {
        assert!(
            english
                .platform_names
                .get(name)
                .is_some_and(|text| !text.trim().is_empty()),
            "strings/en.toml: [platform] {name} is missing"
        );
    }
    for (language, table) in &files {
        let theirs: BTreeSet<&str> = table.texts.keys().map(String::as_str).collect();
        assert_eq!(
            theirs, keys,
            "strings/{language}.toml has other keys than en.toml"
        );
        let platform: BTreeSet<&String> = table.platform_names.keys().collect();
        assert_eq!(
            platform,
            english.platform_names.keys().collect(),
            "strings/{language}.toml has other [platform] keys than en.toml"
        );
    }

    // Every string is used by the crate's code.
    let mut sources = Vec::new();
    rust_sources(&crate_dir().join("src"), &mut sources);
    let code: String = sources
        .iter()
        .filter(|path| !path.ends_with("strings.rs"))
        .map(|path| read(path))
        .collect();
    let unused: Vec<&str> = TextId::ALL
        .iter()
        .filter(|id| !has_word(&code, &format!("TextId::{}", id.name())))
        .map(|id| id.key())
        .collect();
    assert!(unused.is_empty(), "strings nobody uses: {unused:?}");
}

#[test]
fn parity_platform_is_only_a_capability() {
    // The platform is read in catalog/capabilities.rs only. Test code builds configs freely.
    let mut sources = Vec::new();
    rust_sources(&crate_dir().join("src"), &mut sources);
    for path in &sources {
        let name = path.strip_prefix(crate_dir()).unwrap_or(path);
        if name.ends_with("catalog/capabilities.rs")
            || name.ends_with("src/tests.rs")
            || name.ends_with("src/testing.rs")
        {
            continue;
        }
        let text = read(path);
        assert!(
            !text.contains("PlatformKind::") && !has_word(&text, ".platform"),
            "{} reads the platform: only catalog/capabilities.rs may, to derive capabilities",
            name.display()
        );
    }

    // The only asymmetric capability is the approved one; adding one is Luca's decision.
    let asymmetric: Vec<Capability> = Capability::ALL
        .iter()
        .copied()
        .filter(|capability| {
            Capabilities::for_platform(PlatformKind::Ios).has(*capability)
                != Capabilities::for_platform(PlatformKind::Android).has(*capability)
        })
        .collect();
    assert_eq!(asymmetric, ASYMMETRIC, "capabilities::ASYMMETRIC is stale");
    assert_eq!(
        ASYMMETRIC,
        [Capability::SystemBack],
        "a new asymmetric capability is a product decision for Luca (architecture §12.6)"
    );

    // No entry the apps show depends on one: both apps show the same entries.
    let depends = |availability: Availability| {
        availability
            .capabilities()
            .iter()
            .any(|capability| ASYMMETRIC.contains(capability))
    };
    for id in CommandId::ALL {
        assert!(
            !depends(id.spec().availability),
            "{} depends on a capability one platform lacks",
            id.name()
        );
    }
    for setting in SETTINGS {
        assert!(
            !depends(setting.availability),
            "{} depends on a capability one platform lacks",
            setting.key
        );
    }
}
