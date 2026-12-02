//! The parity walk's entry point (architecture §12.7): `Action::ParityShow` puts the core in a
//! state of the catalog's walk, and the walk lists, per step, the keys both apps must show.
#![allow(clippy::panic_in_result_fn, reason = "a test fails by asserting")]

use datalith_native_core::catalog::{self, Capabilities, WALK};
use datalith_native_core::testing::TestShell;
use datalith_native_core::{Action, AppConfig, CommandId, LayoutClass, PlatformKind, SurfaceId};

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

/// What one platform shows in a walk step: per surface of the step's screen, its items in order.
type Shown = Vec<(SurfaceId, Vec<(String, u8, u16)>)>;

/// Each platform shows, surface by surface, exactly the step's entries, in catalog order, with
/// their groups: no entry missing, none extra, none moved, and no surface left empty that should
/// not be. Comparing whole ordered lists per surface is what makes an empty toolbar fail.
#[test]
fn walk_items_are_the_same_on_both_platforms() {
    for step in WALK {
        let expected: Shown = step
            .surfaces()
            .into_iter()
            .map(|(surface, shown)| {
                let entries = shown
                    .iter()
                    .map(|placement| {
                        (
                            placement.command.spec().key.to_owned(),
                            placement.group,
                            placement.order,
                        )
                    })
                    .collect();
                (surface, entries)
            })
            .collect();
        assert_eq!(
            expected
                .iter()
                .map(|(surface, _)| *surface)
                .collect::<Vec<_>>(),
            step.screen.surfaces(),
            "{}: the walk lists every surface of its screen, in order",
            step.key
        );
        for platform in [PlatformKind::Ios, PlatformKind::Android] {
            let platform_context = catalog::Context {
                capabilities: Capabilities::for_platform(platform),
                ..step.context()
            };
            let shown: Shown = step
                .screen
                .surfaces()
                .iter()
                .map(|surface| {
                    let items = catalog::surface_view(*surface, &platform_context, "en").items;
                    let entries = items
                        .into_iter()
                        .map(|item| (item.key, item.group, item.order))
                        .collect();
                    (*surface, entries)
                })
                .collect();
            assert_eq!(
                shown, expected,
                "{}: {platform:?} does not show the walk's entries, surface by surface",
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
        assert_eq!(surfaces, spec.screen.surfaces(), "{}", spec.key);
        let keys: Vec<&str> = step
            .surfaces
            .iter()
            .flat_map(|surface| surface.items.iter().map(|item| item.key.as_str()))
            .collect();
        assert_eq!(keys, spec.keys(), "{}", spec.key);
    }
}

#[test]
fn commands_reach_the_core() -> Result<(), String> {
    let dir = tempfile::tempdir().map_err(|error| error.to_string())?;
    let mut shell = TestShell::new(config(dir.path(), PlatformKind::Ios));
    shell.dispatch(Action::AppStarted);
    let before = shell.updates.len();
    // F5 routes every command; each slice gives its own a behaviour.
    for id in CommandId::ALL {
        shell.dispatch(Action::Command { id: *id });
    }
    assert_eq!(shell.updates.len(), before);
    assert_eq!(shell.effects, []);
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
    assert_eq!(shell.state().shell.layout, LayoutClass::Wide);
    for step in WALK {
        shell.dispatch(Action::ParityShow {
            step: step.key.to_owned(),
        });
        assert_eq!(shell.state().walk_step, Some(step.key));
        assert_eq!(shell.state().shell.layout, step.layout);
    }
    Ok(())
}
