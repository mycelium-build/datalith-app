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
        let reported: Vec<(String, String, bool, bool, IconId, u8, u16)> = step
            .surfaces
            .iter()
            .flat_map(|surface| {
                surface.items.iter().map(|item| {
                    (
                        item.key.clone(),
                        item.label.clone(),
                        item.enabled,
                        item.marked,
                        item.icon,
                        item.group,
                        item.order,
                    )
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
        for item in step.surfaces.iter().flat_map(|surface| &surface.items) {
            assert_eq!(item.label_key, item.command.spec().label.key());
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
