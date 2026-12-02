//! Random action sequences through the `TestShell` keep the core's invariants (architecture §7.4).
//!
//! A skeleton: each slice adds its actions to `random_step` and its rules to `check`.
#![allow(clippy::panic_in_result_fn, reason = "a test fails by asserting")]

use std::time::Duration;

use datalith_native_core::catalog;
use datalith_native_core::prefs;
use datalith_native_core::testing::TestShell;
use datalith_native_core::toasts::MAX_TOASTS;
use datalith_native_core::update::{PREFS_DEBOUNCE, TimerId};
use datalith_native_core::{
    Action, AppConfig, CommandId, LayoutClass, PlatformKind, SheetView, ShellRoute, Update,
};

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

/// A row path of the tree as the shell shows it, or one that does not exist.
fn some_path(rng: &mut Rng, shell: &TestShell) -> String {
    let rows: Vec<String> = shell
        .snapshot()
        .sidebar
        .map_or_default(|sidebar| sidebar.rows.into_iter().map(|row| row.path).collect());
    let pick = usize::try_from(rng.below(u64::try_from(rows.len()).unwrap_or(0).saturating_add(1)))
        .unwrap_or(0);
    rows.get(pick)
        .cloned()
        .unwrap_or_else(|| "missing.md".to_owned())
}

/// The S1 actions: vault, tree, sheets, toasts, Back and gestures.
fn random_s1_step(rng: &mut Rng, shell: &TestShell, grant: &str) -> Action {
    let toast = shell
        .state()
        .toasts
        .first()
        .map_or(0, |toast| toast.id.saturating_add(rng.below(2)));
    match rng.below(18) {
        0 if shell.state().vault.is_none() || rng.below(4) == 0 => Action::VaultPicked {
            grant: grant.to_owned(),
            name: "Fixture".to_owned(),
        },
        0 | 1 => Action::VaultSelected {
            grant: grant.to_owned(),
        },
        2 => Action::FolderToggled {
            path: some_path(rng, shell),
        },
        3 | 4 => Action::FileOpened {
            path: some_path(rng, shell),
        },
        5 | 6 => Action::RowLongPressed {
            path: some_path(rng, shell),
        },
        7 => Action::EmptyTreeLongPressed,
        8 => Action::CommandLongPressed {
            id: CommandId::FileNewNote,
        },
        9 => Action::SheetSubmit {
            text: ["Name", "Welcome.md", "", "a/b", "Copy"]
                .get(usize::try_from(rng.below(5)).unwrap_or(0))
                .copied()
                .unwrap_or("Name")
                .to_owned(),
        },
        10 => Action::SheetDismissed,
        11 => Action::SystemBack,
        12 if rng.below(2) == 0 => Action::ProviderChanged,
        12 => Action::Dismiss,
        13 => Action::DrawerSettled {
            open: rng.below(2) == 0,
        },
        14 => Action::SearchSettled {
            open: rng.below(2) == 0,
        },
        15 => match rng.below(3) {
            0 => Action::ToastAction { id: toast },
            1 => Action::ToastDismissed { id: toast },
            _ => Action::ToastHeld {
                id: toast,
                held: rng.below(2) == 0,
            },
        },
        16 => Action::RowDropped {
            path: some_path(rng, shell),
            folder: some_path(rng, shell),
        },
        // Rarely: each opens a catalog.
        _ if rng.below(8) == 0 => Action::VaultRowCommand {
            grant: grant.to_owned(),
            id: CommandId::VaultRemove,
        },
        _ => Action::VaultSelected {
            grant: grant.to_owned(),
        },
    }
}

fn random_step(rng: &mut Rng, shell: &TestShell, grant: &str) -> Step {
    if rng.below(2) == 0 {
        return Step::Dispatch(random_s1_step(rng, shell, grant));
    }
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
    // Before `AppStarted` the shell holds the launch state only.
    if state.started() {
        check_s1(shell, held, context);
    }
}

/// The S1 rules: route, sheets, toasts, gates and the tree.
fn check_s1(shell: &TestShell, held: &Update, context: &str) {
    let state = shell.state();
    assert!(
        held.shell.is_some() && held.sidebar.is_some(),
        "{context}: a slice is missing"
    );
    let (Some(view), Some(sidebar)) = (&held.shell, &held.sidebar) else {
        return;
    };
    // The first-run screen exactly when no vault is open; nothing over it.
    assert_eq!(
        matches!(view.route, ShellRoute::NoVault { .. }),
        state.vault.is_none(),
        "{context}: route"
    );
    if state.vault.is_none() {
        assert!(
            view.sheet.is_none() && !view.drawer_open && !view.search_open,
            "{context}"
        );
    }
    // Toasts: at most 3, each timed unless held.
    assert!(
        view.toasts.len() <= MAX_TOASTS,
        "{context}: {} toasts",
        view.toasts.len()
    );
    for toast in &state.toasts {
        assert_eq!(
            shell.timers().contains_key(&TimerId::Toast(toast.id)),
            !toast.held,
            "{context}: toast {} timer",
            toast.id
        );
    }
    let toast_timers = shell
        .timers()
        .keys()
        .filter(|timer| matches!(timer, TimerId::Toast(_)))
        .count();
    assert_eq!(
        toast_timers,
        state.toasts.iter().filter(|toast| !toast.held).count(),
        "{context}: a timer outlived its toast"
    );
    // Gates: never under a sheet, in the drawer, or with no vault.
    if view.sheet.is_some() || view.drawer_open || state.vault.is_none() {
        assert!(!view.drawer_swipe && !view.search_pull, "{context}: gates");
    }
    if view.layout == LayoutClass::Wide {
        assert!(!view.drawer_open, "{context}: a drawer on a wide layout");
    }
    // One selected row at most, and it is the current file.
    let selected: Vec<&str> = sidebar
        .rows
        .iter()
        .filter(|row| row.selected)
        .map(|row| row.path.as_str())
        .collect();
    assert!(selected.len() <= 1, "{context}: {selected:?}");
    let writable = state
        .vault
        .as_ref()
        .is_some_and(|vault| vault.ready && vault.writable);
    // A read-only vault offers no write: no name or move sheet, only Copy path in a row's sheet.
    if !writable {
        assert!(
            !matches!(
                view.sheet,
                Some(SheetView::Name { .. } | SheetView::MoveTo { .. })
            ),
            "{context}: a write sheet in a read-only vault"
        );
        assert!(
            sidebar
                .toolbar
                .items
                .iter()
                .all(|item| !item.enabled || matches!(item.command, CommandId::SettingsOpen)),
            "{context}: a write enabled in a read-only vault"
        );
    }
    // Every item of the sidebar and of an action sheet is a placement of its surface, in order.
    let mut surfaces = vec![&sidebar.header, &sidebar.toolbar];
    if let Some(SheetView::Actions { actions, .. } | SheetView::Vaults { actions, .. }) =
        &view.sheet
    {
        surfaces.push(actions);
    }
    if let ShellRoute::NoVault { actions, .. } = &view.route {
        surfaces.push(actions);
    }
    for surface in surfaces {
        let placed: Vec<CommandId> = catalog::placements(surface.surface)
            .iter()
            .map(|placement| placement.command)
            .collect();
        let shown: Vec<CommandId> = surface.items.iter().map(|item| item.command).collect();
        let mut rest = placed.iter();
        assert!(
            shown
                .iter()
                .all(|command| rest.any(|placed| placed == command)),
            "{context}: {:?} shows {shown:?}, not in catalog order",
            surface.surface
        );
    }
}

#[test]
fn random_actions_keep_invariants() -> Result<(), String> {
    for seed in 1..=64_u64 {
        let dir = tempfile::tempdir().map_err(|error| error.to_string())?;
        let vault = dir.path().join("Fixture");
        datalith_vault::testing::copy_docs_vault(&vault).map_err(|error| error.to_string())?;
        let grant = vault
            .canonicalize()
            .map_err(|error| error.to_string())?
            .display()
            .to_string();
        let mut shell = TestShell::new(config(&dir.path().join("data")));
        let mut held = shell.snapshot();
        let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        for step in 0..200 {
            let delivered = shell.updates.len();
            let held_before = held.clone();
            match random_step(&mut rng, &shell, &grant) {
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
                assert!(
                    update.sidebar.is_none() || update.sidebar != replay.sidebar,
                    "{context}: unchanged sidebar slice sent"
                );
                replay.apply(update.clone());
            }
            check(&shell, &held, &context);
        }
        // Pausing writes what is pending: the file on disk is the state.
        shell.dispatch(Action::AppPaused);
        if let Some(expected) = &shell.state().prefs {
            let written = prefs::load(&dir.path().join("data"))?;
            assert_eq!(
                written.as_ref(),
                Some(expected),
                "seed {seed}: prefs.json after pause"
            );
        }
    }
    Ok(())
}
