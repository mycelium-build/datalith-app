//! The parity walk's entry point (architecture §12.7): `Action::ParityShow` puts the core in a
//! state of the catalog's walk, and the walk lists, per step, the entries both apps must show.
//!
//! Parity is per function (§12): every command and every setting of the catalog is reachable on
//! both apps. Where each app places an entry, in which container and in which order, is its own,
//! so a step is compared as the set of its entries, never surface by surface or in order.
#![allow(clippy::panic_in_result_fn, reason = "a test fails by asserting")]

use std::collections::BTreeSet;

use datalith_native_core::catalog::{
    self, Capabilities, ItemModel, SETTINGS, SettingKind, WALK, WalkSpec,
};
use datalith_native_core::testing::TestShell;
use datalith_native_core::{
    Action, AppConfig, CommandId, Effect, IconId, Item, LayoutClass, PlatformKind, SurfaceId,
};

fn config(dir: &std::path::Path, platform: PlatformKind) -> AppConfig {
    AppConfig {
        data_dir: dir.display().to_string(),
        cache_dir: dir.join("cache").display().to_string(),
        platform,
        layout: LayoutClass::Wide,
        system_dark: false,
        locale: "en".to_owned(),
    }
}

/// What a walk step shows, surface by surface: per surface, its complete items in order.
type Shown<T> = Vec<(SurfaceId, Vec<T>)>;

/// What a step shows as a set: every entry of every surface, wherever it is placed.
fn entries<T: Clone>(shown: &Shown<T>) -> Vec<T> {
    shown
        .iter()
        .flat_map(|(_, items)| items.iter().cloned())
        .collect()
}

/// An entry as a function: its command, label, icon and state, without its place.
fn model_entry(model: ItemModel) -> (&'static str, &'static str, String, bool, bool) {
    (
        model.command.spec().key,
        model.label.key(),
        format!("{:?}", model.icon),
        model.enabled,
        model.marked,
    )
}

/// An entry with the step's greyed and marked state, which the view models set (checked by
/// `parity_views_come_from_the_catalog` in `tests/rules_shell.rs`).
fn as_in_step(step: &WalkSpec, mut model: ItemModel) -> ItemModel {
    model.enabled = !step.disabled.contains(&model.command);
    model.marked = step.marked.contains(&model.command);
    model
}

/// Each platform offers exactly the step's functions, whole: command, label (its `TextId` and the
/// resolved string), icon, enabled and marked. No entry missing, none extra, none greyed,
/// relabelled or redrawn on one platform. The surface and the order are the catalog's suggestion,
/// not compared: each app arranges its own screens.
#[test]
fn walk_items_are_the_same_on_both_platforms() {
    for step in WALK {
        let expected: Shown<ItemModel> = step.expected();
        assert_eq!(
            expected
                .iter()
                .map(|(surface, _)| *surface)
                .collect::<Vec<_>>(),
            step.surface_ids(),
            "{}: the walk lists its screen's surfaces, its sheet's, then those inside the sheet",
            step.key
        );
        let resolved: Shown<Item> = expected
            .iter()
            .map(|(surface, models)| {
                let items = models.iter().map(|model| model.resolve("en")).collect();
                (*surface, items)
            })
            .collect();
        for platform in [PlatformKind::Ios, PlatformKind::Android] {
            let platform_context = catalog::Context {
                capabilities: Capabilities::for_platform(platform),
                ..step.context()
            };
            let models: Shown<ItemModel> = step
                .surface_ids()
                .iter()
                .map(|surface| {
                    let models = catalog::item_models(*surface, &platform_context)
                        .into_iter()
                        .map(|model| as_in_step(step, model))
                        .collect();
                    (*surface, models)
                })
                .collect();
            assert_eq!(
                entries(&models)
                    .into_iter()
                    .map(model_entry)
                    .collect::<BTreeSet<_>>(),
                entries(&expected)
                    .into_iter()
                    .map(model_entry)
                    .collect::<BTreeSet<_>>(),
                "{}: {platform:?} does not offer the walk's functions",
                step.key
            );
            let shown: Shown<Item> = step
                .surface_ids()
                .iter()
                .map(|surface| {
                    let items = catalog::item_models(*surface, &platform_context)
                        .into_iter()
                        .map(|model| as_in_step(step, model).resolve("en"))
                        .collect();
                    (*surface, items)
                })
                .collect();
            let as_got = |shown: &Shown<Item>| -> BTreeSet<(String, String, bool, bool)> {
                shown
                    .iter()
                    .flat_map(|(_, items)| items.iter())
                    .map(|item| {
                        (
                            item.key.clone(),
                            item.label.clone(),
                            item.enabled,
                            item.marked,
                        )
                    })
                    .collect()
            };
            assert_eq!(
                as_got(&shown),
                as_got(&resolved),
                "{}: {platform:?} does not offer the walk's functions as the shells get them",
                step.key
            );
        }
    }
}

/// The parity contract (architecture §12): every function of the catalog is reachable on each
/// platform. A command is shown by some walk step there (the device walk then finds it on screen,
/// wherever the app placed it), run by a settings row, or bound to a shortcut; a command a
/// platform lacks the capability for is offered by neither, or is an asymmetric capability's
/// (`ASYMMETRIC`). Every setting is a row some walk step shows, or a list a page holds.
#[test]
fn every_function_is_reachable_on_both_platforms() {
    let run_by_setting = |id: CommandId| {
        SETTINGS
            .iter()
            .any(|setting| matches!(setting.kind, SettingKind::Run { command } if command == id))
    };
    let mut reachable = Vec::new();
    for platform in catalog::capabilities::PLATFORMS {
        let shown: BTreeSet<CommandId> = WALK
            .iter()
            .flat_map(|step| {
                let context = catalog::Context {
                    capabilities: Capabilities::for_platform(platform),
                    ..step.context()
                };
                step.surface_ids()
                    .into_iter()
                    .flat_map(move |surface| catalog::item_models(surface, &context))
                    .map(|model| model.command)
            })
            .collect();
        let missing: Vec<&str> = CommandId::ALL
            .iter()
            .filter(|id| {
                !shown.contains(id) && !run_by_setting(**id) && id.spec().shortcut.is_none()
            })
            .map(|id| id.name())
            .collect();
        assert!(
            missing.is_empty(),
            "{platform:?}: no walk step, settings row or shortcut reaches {missing:?}"
        );
        reachable.push(shown);
    }
    if let [ios, android] = reachable.as_slice() {
        let one_sided: Vec<&str> = ios
            .symmetric_difference(android)
            .map(|id| id.name())
            .collect();
        assert!(
            one_sided.is_empty(),
            "reachable on one platform only: {one_sided:?}"
        );
    }
    let rows: BTreeSet<&str> = WALK.iter().flat_map(WalkSpec::keys).collect();
    for setting in SETTINGS {
        let list = matches!(
            setting.kind,
            SettingKind::ThemeGallery | SettingKind::LicenceList
        );
        assert!(
            list || rows.contains(setting.key),
            "the setting {} is shown by no walk step",
            setting.key
        );
    }
}

/// What the shells' walk tests get keeps the step and surface boundaries.
#[test]
fn walk_steps_keep_surface_boundaries() {
    let steps = catalog::walk::steps();
    assert_eq!(steps.len(), WALK.len());
    for (step, spec) in steps.iter().zip(WALK) {
        assert_eq!(step.key, spec.key);
        let surfaces: Vec<SurfaceId> = step
            .surfaces
            .iter()
            .map(|surface| surface.surface)
            .collect();
        assert_eq!(surfaces, spec.surface_ids(), "{}", spec.key);
        let keys: Vec<&str> = step
            .surfaces
            .iter()
            .flat_map(|surface| surface.items.iter().map(|item| item.key.as_str()))
            .collect();
        assert_eq!(keys, spec.keys(), "{}", spec.key);
        // The report carries each item whole: what the device walk reads back (identifier,
        // accessibility label, enabled state) and what the host compares.
        // Settings rows are settings, not commands: they are checked against the schema below.
        let reported: Vec<(String, String, bool, bool, IconId, u8, u16)> = step
            .surfaces
            .iter()
            .flat_map(|surface| {
                surface.items.iter().filter_map(|item| {
                    Some((
                        item.key.clone(),
                        item.label.clone(),
                        item.enabled,
                        item.marked,
                        item.icon?,
                        item.group,
                        item.order,
                    ))
                })
            })
            .collect();
        let expected: Vec<(String, String, bool, bool, IconId, u8, u16)> = spec
            .expected()
            .into_iter()
            .flat_map(|(_, models)| models)
            .map(|model| {
                let item = model.resolve("en");
                (
                    item.key,
                    item.label,
                    item.enabled,
                    item.marked,
                    item.icon,
                    item.group,
                    item.order,
                )
            })
            .collect();
        assert_eq!(reported, expected, "{}", spec.key);
        for surface in &step.surfaces {
            let rows = catalog::walk::setting_rows(surface.surface);
            for item in &surface.items {
                match item.command {
                    Some(command) => assert_eq!(item.label_key, command.spec().label.key()),
                    None => assert!(
                        rows.iter()
                            .any(|row| row.key == item.key && row.label.key() == item.label_key),
                        "{}: {} is not a row of its page",
                        spec.key,
                        item.key
                    ),
                }
            }
        }
    }
}

#[test]
fn commands_reach_the_core() -> Result<(), String> {
    let dir = tempfile::tempdir().map_err(|error| error.to_string())?;
    let mut shell = TestShell::new(config(dir.path(), PlatformKind::Ios));
    shell.dispatch(Action::AppStarted);
    // With no vault open, only the first-run screen's one command acts: Open folder… asks the
    // host for a folder. Every other command, the documentation included (it is in the vault
    // switcher), finds nothing to act on.
    for id in CommandId::ALL {
        shell.dispatch(Action::Command { id: *id });
    }
    assert_eq!(shell.effects, [Effect::PickFolder]);
    assert_eq!(shell.state().vault, None);
    Ok(())
}

#[cfg(feature = "parity-walk")]
#[test]
fn parity_show_prepares_a_walk_step() -> Result<(), String> {
    let dir = tempfile::tempdir().map_err(|error| error.to_string())?;
    let mut shell = TestShell::new(config(dir.path(), PlatformKind::Android));
    shell.dispatch(Action::AppStarted);
    shell.dispatch(Action::ParityShow {
        step: "no-such-step".to_owned(),
    });
    assert_eq!(shell.state().walk_step, None);
    assert_eq!(shell.state().layout, LayoutClass::Wide);
    for step in WALK {
        shell.dispatch(Action::ParityShow {
            step: step.key.to_owned(),
        });
        assert_eq!(shell.state().walk_step, Some(step.key));
        assert_eq!(shell.state().layout, step.layout);
        // What the step shows is on screen: a compact sidebar is the open drawer.
        assert_eq!(
            shell.state().drawer_open,
            step.screen == catalog::ScreenId::Sidebar && step.layout == LayoutClass::Compact,
            "{}",
            step.key
        );
    }
    Ok(())
}

/// One shown entry: key, accessibility label, enabled.
type Shown3 = (String, String, bool);

/// A walk report, step by step: its screen and, per surface key, the entries it found. Only the
/// set of entries is compared: a report may group them under any surface key.
type Report = Vec<(String, String, Vec<(String, Vec<Shown3>)>)>;

/// The screen's name as both reports may spell it (`NoVault`, `NO_VAULT`).
fn screen_name(name: &str) -> String {
    name.replace('_', "").to_lowercase()
}

fn read_report(path: &std::path::Path) -> Result<Report, String> {
    let text =
        std::fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
    parse_report(&text, &path.display().to_string())
}

/// A report's text, `origin` naming it in errors. Every entry must say whether it is enabled, as a
/// boolean: an incomplete report fails instead of reading as disabled.
fn parse_report(text: &str, origin: &str) -> Result<Report, String> {
    use serde_json::Value;
    let json: Value = serde_json::from_str(text).map_err(|error| format!("{origin}: {error}"))?;
    let bad = |what: &str, value: &Value| format!("{origin}: no {what} in {value}");
    let text_of = |value: &Value, name: &str| -> Result<String, String> {
        value
            .get(name)
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| bad(name, value))
    };
    let list = |value: &Value, name: &str| -> Result<Vec<Value>, String> {
        value
            .get(name)
            .and_then(Value::as_array)
            .cloned()
            .ok_or_else(|| bad(name, value))
    };
    list(&json, "steps")?
        .iter()
        .map(|step| {
            let surfaces = list(step, "surfaces")?
                .iter()
                .map(|surface| {
                    let items = list(surface, "items")?
                        .iter()
                        .map(|item| {
                            Ok((
                                text_of(item, "key")?,
                                text_of(item, "label").unwrap_or_default(),
                                item.get("enabled")
                                    .and_then(Value::as_bool)
                                    .ok_or_else(|| bad("boolean enabled", item))?,
                            ))
                        })
                        .collect::<Result<Vec<_>, String>>()?;
                    Ok((text_of(surface, "surface")?, items))
                })
                .collect::<Result<Vec<_>, String>>()?;
            Ok((
                text_of(step, "key")?,
                screen_name(&text_of(step, "screen")?),
                surfaces,
            ))
        })
        .collect()
}

/// A step's entries as a set: wherever each app placed them, on any surface, in any order.
fn step_entries(surfaces: &[(String, Vec<Shown3>)]) -> BTreeSet<Shown3> {
    surfaces
        .iter()
        .flat_map(|(_, items)| items.iter().cloned())
        .collect()
}

/// The device walk's reports (architecture §12.7), run by `check-parity.sh --walk` after the
/// walk test on each device: per step, each app shows the step's screen and offers the same set
/// of entries (key, label, enabled), the manifest's, wherever it placed them. A report written
/// before the manifest changed fails as stale.
#[test]
#[ignore = "reads the device walk reports; run by check-parity.sh --walk"]
fn parity_walk_reports_match() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let expected: Vec<(String, String, BTreeSet<Shown3>)> = catalog::walk::steps()
        .into_iter()
        .map(|step| {
            let entries = step
                .surfaces
                .into_iter()
                .flat_map(|surface| surface.items)
                .map(|item| (item.key, item.label, item.enabled))
                .collect();
            (step.key, screen_name(step.screen.name()), entries)
        })
        .collect();
    let mut problems = Vec::new();
    let mut reports = Vec::new();
    for (platform, path) in [
        ("ios", "apps/native-ios/build/parity/ios.json"),
        ("android", "apps/native-android/build/parity/android.json"),
    ] {
        match read_report(&root.join(path)) {
            Ok(report) => reports.push((platform, report)),
            Err(error) => problems.push(format!("{platform}: {error}")),
        }
    }
    for (platform, report) in &reports {
        let keys: Vec<&str> = report.iter().map(|(key, ..)| key.as_str()).collect();
        let wanted: Vec<&str> = expected.iter().map(|(key, ..)| key.as_str()).collect();
        if keys != wanted {
            problems.push(format!(
                "{platform}: the report's steps {keys:?} are not the manifest's {wanted:?} (stale: run the walk again)"
            ));
        }
        for (key, screen, entries) in &expected {
            let Some((_, shown_screen, shown)) = report.iter().find(|(k, ..)| k == key) else {
                continue;
            };
            if shown_screen != screen {
                problems.push(format!(
                    "{platform} {key}: screen {shown_screen}, not {screen}"
                ));
            }
            let got = step_entries(shown);
            let missing: Vec<_> = entries.difference(&got).collect();
            let extra: Vec<_> = got.difference(entries).collect();
            if !missing.is_empty() {
                problems.push(format!("{platform} {key}: does not offer {missing:?}"));
            }
            if !extra.is_empty() {
                problems.push(format!(
                    "{platform} {key}: offers {extra:?}, not in the step"
                ));
            }
        }
    }
    // Step by step, the two apps offer the same functions.
    if let [(_, ios), (_, android)] = reports.as_slice() {
        for (key, _, surfaces) in ios {
            if let Some((_, _, other)) = android.iter().find(|(k, ..)| k == key)
                && step_entries(other) != step_entries(surfaces)
            {
                problems.push(format!(
                    "{key}: iOS offers {:?}, Android {:?}",
                    step_entries(surfaces),
                    step_entries(other)
                ));
            }
        }
    }
    assert!(
        problems.is_empty(),
        "the walk reports differ:\n{}",
        problems.join("\n")
    );
}

/// An entry that does not say whether it is enabled makes the report fail, rather than read as a
/// disabled entry that may happen to match the manifest.
#[test]
fn a_report_entry_without_enabled_fails() {
    let entry = |enabled: &str| {
        format!(
            r#"{{"steps":[{{"key":"sidebar","screen":"Sidebar","surfaces":[{{"surface":"sidebar.toolbar","items":[{{"key":"file.rename","label":"Rename"{enabled}}}]}}]}}]}}"#
        )
    };
    let complete = parse_report(&entry(r#","enabled":false"#), "complete");
    assert_eq!(
        complete.map(|report| report
            .first()
            .and_then(|step| step.2.first())
            .map(|surface| surface.1.clone())),
        Ok(Some(vec![(
            "file.rename".to_owned(),
            "Rename".to_owned(),
            false
        )]))
    );
    for broken in ["", r#","enabled":null"#, r#","enabled":"false""#] {
        let parsed = parse_report(&entry(broken), "broken");
        assert!(
            parsed
                .as_ref()
                .is_err_and(|error| error.contains("enabled")),
            "{broken:?} gives {parsed:?}"
        );
    }
}
