//! Random action sequences through the `TestShell` keep the core's invariants (architecture §7.4).
//!
//! A skeleton: each slice adds its actions to `random_step` and its rules to `check`.
#![allow(clippy::panic_in_result_fn, reason = "a test fails by asserting")]

use std::time::Duration;

use datalith_native_core::prefs;
use datalith_native_core::testing::TestShell;
use datalith_native_core::update::{PREFS_DEBOUNCE, TimerId};
use datalith_native_core::{Action, AppConfig, CommandId, LayoutClass, PlatformKind, Update};

/// xorshift64*: deterministic, so a failing seed replays exactly.
struct Rng(u64);

impl Rng {
    const fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    const fn below(&mut self, bound: u64) -> u64 {
        match self.next().checked_rem(bound) {
            Some(value) => value,
            None => 0,
        }
    }
}

enum Step {
    Dispatch(Action),
    Advance(Duration),
}

fn random_step(rng: &mut Rng) -> Step {
    match rng.below(9) {
        0 => Step::Dispatch(Action::AppStarted),
        1 => Step::Dispatch(Action::AppPaused),
        2 => Step::Dispatch(Action::AppResumed),
        3 => Step::Dispatch(Action::LayoutChanged {
            class: if rng.below(2) == 0 {
                LayoutClass::Compact
            } else {
                LayoutClass::Wide
            },
        }),
        4 => Step::Dispatch(Action::SystemAppearanceChanged {
            dark: rng.below(2) == 0,
        }),
        5 => {
            let commands = u64::try_from(CommandId::ALL.len()).unwrap_or(1);
            let pick = usize::try_from(rng.below(commands)).unwrap_or(0);
            CommandId::ALL
                .get(pick)
                .map_or(Step::Advance(Duration::ZERO), |id| {
                    Step::Dispatch(Action::Command { id: *id })
                })
        }
        #[cfg(feature = "parity-walk")]
        6 => {
            let steps = u64::try_from(datalith_native_core::catalog::WALK.len()).unwrap_or(0);
            // One draw in the range past the steps names a step that does not exist.
            let pick = usize::try_from(rng.below(steps.saturating_add(1))).unwrap_or(0);
            let step = datalith_native_core::catalog::WALK
                .get(pick)
                .map_or("no-such-step", |step| step.key);
            Step::Dispatch(Action::ParityShow {
                step: step.to_owned(),
            })
        }
        _ => Step::Advance(Duration::from_millis(rng.below(1_000))),
    }
}

fn config(data_dir: &std::path::Path) -> AppConfig {
    AppConfig {
        data_dir: data_dir.display().to_string(),
        cache_dir: data_dir.join("cache").display().to_string(),
        platform: PlatformKind::Android,
        layout: LayoutClass::Compact,
        system_dark: false,
        locale: "en".to_owned(),
    }
}

/// The rules every state must satisfy after every step.
fn check(shell: &TestShell, held: &Update, context: &str) {
    let state = shell.state();
    // Sparse delivery: the shell's store, built from the updates alone, is the core's snapshot.
    assert_eq!(held, &shell.snapshot(), "{context}: store and core differ");
    // Nothing is delivered before `AppStarted`; from then on the store follows the state.
    if state.started() {
        assert_eq!(held, &state.snapshot(), "{context}: snapshot is stale");
    }
    // Loading ends exactly when the preferences are read.
    assert_eq!(
        held.shell.as_ref().map(|shell| shell.loading),
        Some(state.prefs.is_none()),
        "{context}: loading flag"
    );
    // Jobs run inline here, so every pause is settled once handled.
    assert_eq!(
        state.lifecycle.pauses_settled, state.pauses,
        "{context}: unsettled pause"
    );
    // A pending preference write always has its flush timer, within the debounce.
    if state.prefs_dirty && state.prefs_error.is_none() {
        let deadline = shell.timers().get(&TimerId::PrefsFlush);
        assert!(
            deadline.is_some_and(|at| at.saturating_sub(shell.now()) <= PREFS_DEBOUNCE),
            "{context}: dirty prefs without a flush timer"
        );
    }
    assert!(
        state.prefs_error.is_none() && state.prefs_unreadable.is_none(),
        "{context}: {:?}",
        state.lifecycle.prefs
    );
}

#[test]
fn random_actions_keep_invariants() -> Result<(), String> {
    for seed in 1..=64_u64 {
        let dir = tempfile::tempdir().map_err(|error| error.to_string())?;
        let mut shell = TestShell::new(config(dir.path()));
        let mut held = shell.snapshot();
        let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        for step in 0..200 {
            let delivered = shell.updates.len();
            let held_before = held.clone();
            match random_step(&mut rng) {
                Step::Dispatch(action) => shell.dispatch(action),
                Step::Advance(by) => shell.advance(by),
            }
            for update in shell.updates.iter().skip(delivered) {
                held.apply(update.clone());
            }
            let context = format!("seed {seed}, step {step}");
            // An update carries only slices that changed, and never nothing. The first one
            // carries every slice, whatever the shell held before.
            let mut replay = if delivered == 0 {
                Update::default()
            } else {
                held_before
            };
            for update in shell.updates.iter().skip(delivered) {
                assert!(!update.is_empty(), "{context}: empty update");
                assert!(
                    update.shell.is_none() || update.shell != replay.shell,
                    "{context}: unchanged shell slice sent"
                );
                assert!(
                    update.theme.is_none() || update.theme != replay.theme,
                    "{context}: unchanged theme slice sent"
                );
                assert!(
                    update.lifecycle.is_none() || update.lifecycle != replay.lifecycle,
                    "{context}: unchanged lifecycle slice sent"
                );
                replay.apply(update.clone());
            }
            check(&shell, &held, &context);
        }
        // Pausing writes what is pending: the file on disk is the state.
        shell.dispatch(Action::AppPaused);
        if let Some(expected) = &shell.state().prefs {
            let written = prefs::load(dir.path())?;
            assert_eq!(
                written.as_ref(),
                Some(expected),
                "seed {seed}: prefs.json after pause"
            );
        }
    }
    Ok(())
}
