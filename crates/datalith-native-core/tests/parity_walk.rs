//! The parity walk's entry point (architecture §12.7): `Action::ParityShow` puts the core in a
//! state of the catalog's walk, and the walk lists, per step, the keys both apps must show.
#![allow(clippy::panic_in_result_fn, reason = "a test fails by asserting")]

use datalith_native_core::catalog::{self, Capabilities, ItemModel, WALK, WalkSpec};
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

/// An entry with the step's greyed and marked state, which the view models set (checked by
/// `parity_views_come_from_the_catalog` in `tests/rules_shell.rs`).
fn as_in_step(step: &WalkSpec, mut model: ItemModel) -> ItemModel {
    model.enabled = !step.disabled.contains(&model.command);
    model.marked = step.marked.contains(&model.command);
    model
}

/// Each platform shows, surface by surface, exactly the step's items, in catalog order, whole:
/// command, label (its `TextId` and the resolved string), icon, enabled, marked, group and order.
/// No entry missing, none extra, none moved, none greyed, relabelled or redrawn on one platform,
/// and no surface left empty that should not be. Comparing whole ordered lists per surface is what
/// makes an empty toolbar fail.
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
                models, expected,
                "{}: {platform:?} does not show the walk's items, surface by surface",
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
            assert_eq!(
                shown, resolved,
                "{}: {platform:?} does not show the walk's items as the shells get them",
                step.key
            );
        }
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

/// A walk report, step by step: its screen and, per surface key, the entries in order.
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

/// The device walk's reports (architecture §12.7), run by `check-parity.sh --walk` after the
/// walk test on each device: both list, step by step and surface by surface, the same complete
/// ordered entries (key, label, enabled), and those are the manifest's. A report written before
/// the manifest changed fails as stale.
#[test]
#[ignore = "reads the device walk reports; run by check-parity.sh --walk"]
fn parity_walk_reports_match() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let expected: Report = catalog::walk::steps()
        .into_iter()
        .map(|step| {
            let surfaces = step
                .surfaces
                .into_iter()
                .map(|surface| {
                    let items = surface
                        .items
                        .into_iter()
                        .map(|item| (item.key, item.label, item.enabled))
                        .collect();
                    (surface.key, items)
                })
                .collect();
            (step.key, screen_name(step.screen.name()), surfaces)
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
        for (key, screen, surfaces) in &expected {
            let Some((_, shown_screen, shown)) = report.iter().find(|(k, ..)| k == key) else {
                continue;
            };
            if shown_screen != screen {
                problems.push(format!(
                    "{platform} {key}: screen {shown_screen}, not {screen}"
                ));
            }
            for (surface, items) in surfaces {
                match shown.iter().find(|(s, _)| s == surface) {
                    None => {
                        problems.push(format!("{platform} {key}: surface {surface} not reported"));
                    }
                    Some((_, got)) if got != items => problems.push(format!(
                        "{platform} {key} {surface}: shows {got:?}, the manifest has {items:?}"
                    )),
                    Some(_) => {}
                }
            }
            for (surface, _) in shown {
                if !surfaces.iter().any(|(s, _)| s == surface) {
                    problems.push(format!(
                        "{platform} {key}: surface {surface} is not the step's"
                    ));
                }
            }
        }
    }
    // Step by step, the two apps show the same.
    if let [(_, ios), (_, android)] = reports.as_slice() {
        for (key, _, surfaces) in ios {
            if let Some((_, _, other)) = android.iter().find(|(k, ..)| k == key)
                && other != surfaces
            {
                problems.push(format!("{key}: iOS shows {surfaces:?}, Android {other:?}"));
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
