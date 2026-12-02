//! The parity walk's entry point (architecture §12.7): `Action::ParityShow` puts the core in a
//! state of the catalog's walk, and the walk lists, per step, the keys both apps must show.
#![allow(clippy::panic_in_result_fn, reason = "a test fails by asserting")]

use datalith_native_core::catalog::{self, Capabilities, WALK};
use datalith_native_core::testing::TestShell;
use datalith_native_core::{Action, AppConfig, CommandId, LayoutClass, PlatformKind};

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

#[test]
fn walk_items_are_the_same_on_both_platforms() {
    for step in WALK {
        let context = step.context();
        let keys: Vec<String> = step.keys().into_iter().map(str::to_owned).collect();
        for platform in [PlatformKind::Ios, PlatformKind::Android] {
            let platform_context = catalog::Context {
                capabilities: Capabilities::for_platform(platform),
                ..context
            };
            for surface in step.screen.surfaces() {
                let items = catalog::items(*surface, &platform_context, "en");
                assert!(
                    items.iter().all(|item| keys.contains(&item.key)),
                    "{}: {platform:?} shows an item the walk does not expect",
                    step.key
                );
            }
        }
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
