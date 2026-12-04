//! The catalog is closed and committed (architecture §7.4, §12.2–12.6): the manifest is the
//! catalog, every command has a place, every string exists and is used, and the platform is read
//! only to derive capabilities.
#![allow(clippy::panic, reason = "a test fails by panicking")]

mod scan;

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

/// Files that are test code as a whole.
const TEST_FILES: &[&str] = &["src/tests.rs", "src/testing.rs"];

/// The tokens without test code: each item under `#[test]` or a `cfg` that names `test`
/// (`#[cfg(test)] mod tests { … }`, `#[cfg(any(test, feature = "…"))]`), attributes included.
fn without_test_code(tokens: Vec<scan::Token>) -> Vec<scan::Token> {
    let at = |index: usize| tokens.get(index);
    // The attribute starting at `index` (`#[`): its end, and whether it marks test code.
    let attribute = |index: usize| -> Option<(usize, bool)> {
        if !(at(index)?.is_punct('#') && at(index.saturating_add(1))?.is_punct('[')) {
            return None;
        }
        let mut depth = 0_usize;
        for end in index.saturating_add(1)..tokens.len() {
            let token = at(end)?;
            if token.is_punct('[') {
                depth = depth.saturating_add(1);
            } else if token.is_punct(']') {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    let inner = tokens.get(index.saturating_add(2)..end)?;
                    // `cfg(not(test))` and the like are production code: only a condition that
                    // names `test` and negates nothing counts as test-only.
                    let test = matches!(inner, [only] if only.is_ident("test"))
                        || (inner.first().is_some_and(|token| token.is_ident("cfg"))
                            && inner.iter().any(|token| token.is_ident("test"))
                            && !inner.iter().any(|token| token.is_ident("not")));
                    return Some((end, test));
                }
            }
        }
        None
    };
    let mut skipped = vec![false; tokens.len()];
    let mut index = 0;
    while index < tokens.len() {
        let Some((end, true)) = attribute(index) else {
            index = index.saturating_add(1);
            continue;
        };
        // The item: further attributes, then up to its `;` or its closing brace.
        let mut cursor = end.saturating_add(1);
        while let Some((next, _)) = attribute(cursor) {
            cursor = next.saturating_add(1);
        }
        let (mut depth, mut parens) = (0_usize, 0_usize);
        while let Some(token) = at(cursor) {
            if token.is_punct('(') {
                parens = parens.saturating_add(1);
            } else if token.is_punct(')') {
                parens = parens.saturating_sub(1);
            } else if token.is_punct('{') {
                depth = depth.saturating_add(1);
            } else if token.is_punct('}') {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    break;
                }
            } else if token.is_punct(';') && depth == 0 && parens == 0 {
                break;
            }
            cursor = cursor.saturating_add(1);
        }
        for flag in skipped
            .iter_mut()
            .take(cursor.saturating_add(1))
            .skip(index)
        {
            *flag = true;
        }
        index = cursor.saturating_add(1);
    }
    tokens
        .into_iter()
        .zip(skipped)
        .filter(|(_, skipped)| !skipped)
        .map(|(token, _)| token)
        .collect()
}

/// The `TextId::Name` paths of a Rust source's non-test code, read from its tokens.
fn text_ids(source: &str) -> Vec<String> {
    let tokens = without_test_code(scan::scan(source, scan::Lang::Rust).tokens);
    tokens
        .windows(4)
        .filter(|four| {
            four.first().is_some_and(|token| token.is_ident("TextId"))
                && four.get(1).is_some_and(|token| token.is_punct(':'))
                && four.get(2).is_some_and(|token| token.is_punct(':'))
        })
        .filter_map(|four| four.get(3))
        .filter(|token| token.kind == scan::Kind::Ident)
        .map(|token| token.text.clone())
        .collect()
}

/// Files that may read the platform: the capability table derives capabilities from it, test code
/// builds configs.
const PLATFORM_READERS: &[&str] = &[
    "src/catalog/capabilities.rs",
    "src/tests.rs",
    "src/testing.rs",
];

/// The legacy bridge's hand-over of the core's vault session to the old screens: the one file
/// whose code a legacy feature may gate, deleted in X1 (architecture §9.1).
const LEGACY_HAND_OVER: &str = "src/legacy.rs";

/// The legacy bridge's items, the only code a platform feature may gate: the crate root
/// re-exports the old FFI crates until X1 (architecture §9.1). File, feature, crate, alias.
const LEGACY_BRIDGE: &[(&str, &str, &str, &str)] = &[
    (
        "src/lib.rs",
        "legacy-android",
        "datalith_android_ffi",
        "legacy_android",
    ),
    (
        "src/lib.rs",
        "legacy-ios",
        "datalith_native_ios_ffi",
        "legacy_ios",
    ),
];

/// Whether the feature gate at `at` (the feature's name) gates a bridge re-export: the attribute
/// closes, then `pub use <crate> as <alias>;` follows, as [`LEGACY_BRIDGE`] lists it.
fn gates_bridge(name: &str, tokens: &[scan::Token], at: usize) -> bool {
    let Some(feature) = tokens.get(at) else {
        return false;
    };
    let Some(close) = (at..tokens.len())
        .find(|index| tokens.get(*index).is_some_and(|token| token.is_punct(']')))
    else {
        return false;
    };
    let item: Vec<&str> = tokens
        .iter()
        .skip(close.saturating_add(1))
        .take(6)
        .map(|token| token.text.as_str())
        .collect();
    let attribute: Vec<&str> = tokens
        .get(at.saturating_sub(5)..=close)
        .unwrap_or_default()
        .iter()
        .map(|token| token.text.as_str())
        .collect();
    LEGACY_BRIDGE.iter().any(|(file, gate, krate, alias)| {
        *file == name
            && feature.text == *gate
            && attribute == ["[", "cfg", "(", "feature", "=", gate, ")", "]"]
            && item == ["pub", "use", krate, "as", alias, ";"]
    })
}

/// Where a core source reads the platform or the target: `PlatformKind::`, `.platform`, a
/// `target_os`-like cfg, `std::env::consts`, a mobile feature gate.
fn platform_reads(name: &str, source: &str) -> Vec<(usize, String)> {
    let tokens = scan::scan(source, scan::Lang::Rust).tokens;
    let mut out = Vec::new();
    let reader = PLATFORM_READERS.contains(&name);
    for (at, token) in tokens.iter().enumerate() {
        let next = tokens.get(at.saturating_add(1));
        let previous = at.checked_sub(1).and_then(|before| tokens.get(before));
        let what = if token.is_ident("PlatformKind")
            && next.is_some_and(|next| next.is_punct(':'))
            && !reader
        {
            "PlatformKind::"
        } else if token.is_ident("platform")
            && previous.is_some_and(|previous| previous.is_punct('.'))
            && !reader
        {
            ".platform"
        } else if matches!(
            token.text.as_str(),
            "target_os" | "target_vendor" | "target_family" | "target_env" | "target_abi"
        ) && token.kind == scan::Kind::Ident
            && name != "src/catalog/capabilities.rs"
        {
            "a target cfg"
        } else if token.is_ident("consts")
            && name != "src/catalog/capabilities.rs"
            && (at
                .checked_sub(3)
                .and_then(|before| tokens.get(before))
                .is_some_and(|before| before.is_ident("env"))
                || tokens.get(at.saturating_add(3)).is_some_and(|after| {
                    ["OS", "FAMILY", "ARCH"]
                        .iter()
                        .any(|constant| after.is_ident(constant))
                }))
        {
            "std::env::consts"
        } else if token.kind == scan::Kind::Str
            && (token.text.contains("ios") || token.text.contains("android"))
            && previous.is_some_and(|previous| previous.is_punct('='))
            && at
                .checked_sub(2)
                .and_then(|before| tokens.get(before))
                .is_some_and(|before| before.is_ident("feature"))
            && !gates_bridge(name, &tokens, at)
            && name != LEGACY_HAND_OVER
        {
            "a platform feature gate"
        } else {
            continue;
        };
        out.push((token.line, what.to_owned()));
    }
    out
}

#[test]
fn checks_read_tokens_not_text() {
    assert_eq!(
        text_ids("// TextId::A\nlet s = \"TextId::B\"; f(TextId::C);"),
        ["C"]
    );
    let reads = platform_reads(
        "src/catalog/mod.rs",
        "// target_os\nif cfg!(target_os = \"android\") {}\n#[cfg(feature = \"legacy-ios\")]\n\
         let p = config.platform;",
    );
    let lines: Vec<usize> = reads.iter().map(|(line, _)| *line).collect();
    assert_eq!(lines, [2, 3, 4]);
    let bridge = "#[cfg(feature = \"legacy-ios\")]\npub use datalith_native_ios_ffi as legacy_ios;";
    assert_eq!(platform_reads("src/lib.rs", bridge), []);
    // The exemption is the bridge item's, not the file's.
    assert_eq!(platform_reads("src/catalog/mod.rs", bridge).len(), 1);
    assert_eq!(
        platform_reads(
            "src/lib.rs",
            "#[cfg(feature = \"legacy-ios\")]\nfn ios_only() {}\n\
             #[cfg(feature = \"legacy-android\")]\npub use datalith_native_ios_ffi as legacy_ios;"
        )
        .len(),
        2
    );
    // The target read at run time.
    let reads = platform_reads(
        "src/view.rs",
        "if std::env::consts::OS == \"ios\" {}\nuse std::env::consts;\nlet f = consts::FAMILY;",
    );
    let lines: Vec<usize> = reads.iter().map(|(line, _)| *line).collect();
    assert_eq!(lines, [1, 2, 3]);
    // Test code does not use a string.
    assert_eq!(
        text_ids(
            "#[cfg(test)]\nmod tests { fn f() { TextId::A; } }\n#[test]\nfn t() { TextId::B; }\n\
             #[cfg(any(test, feature = \"test-support\"))]\npub mod testing;\nfn g() { TextId::C; }"
        ),
        ["C"]
    );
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

    // Every command is placed on a surface, run by a settings row or bound to a shortcut.
    for id in CommandId::ALL {
        assert!(
            COMMAND_PLACEMENTS
                .iter()
                .any(|placement| placement.command == *id)
                || SETTINGS.iter().any(|setting| matches!(
                    setting.kind,
                    catalog::SettingKind::Run { command } if command == *id
                ))
                || id.spec().shortcut.is_some(),
            "{} has no placement, no settings row and no shortcut: add a Placement to catalog/table.rs",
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
            ScreenId::ALL.iter().any(|screen| {
                screen.surfaces().contains(surface) || screen.sheets().contains(surface)
            }),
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

    // Every string is used by the crate's code: a `TextId::Name` path in it, not in a comment or a
    // string literal.
    let mut sources = Vec::new();
    rust_sources(&crate_dir().join("src"), &mut sources);
    let used: BTreeSet<String> = sources
        .iter()
        .filter(|path| !path.ends_with("strings.rs"))
        .filter(|path| {
            !TEST_FILES.iter().any(|file| {
                path.strip_prefix(crate_dir())
                    .is_ok_and(|path| path == Path::new(file))
            })
        })
        .flat_map(|path| text_ids(&read(path)))
        .collect();
    let unused: Vec<&str> = TextId::ALL
        .iter()
        .filter(|id| !used.contains(id.name()))
        .map(|id| id.key())
        .collect();
    assert!(unused.is_empty(), "strings nobody uses: {unused:?}");
}

#[test]
fn parity_platform_is_only_a_capability() {
    // The platform is read in catalog/capabilities.rs only, and the build target nowhere in the
    // shared logic: a capability is the only way the two apps differ. Test code builds configs
    // freely.
    let mut sources = Vec::new();
    rust_sources(&crate_dir().join("src"), &mut sources);
    let mut problems = Vec::new();
    for path in &sources {
        let name = path
            .strip_prefix(crate_dir())
            .unwrap_or(path)
            .display()
            .to_string();
        problems.extend(
            platform_reads(&name, &read(path))
                .into_iter()
                .map(|(line, what)| format!("{name}:{line}: {what}")),
        );
    }
    assert!(
        problems.is_empty(),
        "the core reads the platform or the target outside catalog/capabilities.rs: declare a \
         Capability and use Availability::Has (architecture §12.6):\n{}",
        problems.join("\n")
    );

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

/// Both apps name "Open notes in" with the core's words and put it first, under General
/// (§11 decision 16): the catalog hands them the schema's group, label and options in order.
#[test]
fn parity_settings_reach_the_shells_with_their_words() {
    let settings = catalog("en").settings;
    let first = settings
        .first()
        .unwrap_or_else(|| panic!("no settings in the catalog"));
    assert_eq!(first.id, SettingId::GeneralOpenMode);
    assert_eq!(first.group.as_deref(), Some("General"));
    assert_eq!(first.label, "Open notes in");
    let options: Vec<(&str, &str)> = first
        .options
        .iter()
        .map(|option| (option.key.as_str(), option.label.as_str()))
        .collect();
    assert_eq!(options, [("reading", "Reading"), ("editing", "Editing")]);
    assert_eq!(first.default.as_deref(), Some("reading"));
    assert_eq!(settings.len(), SETTINGS.len());
}
