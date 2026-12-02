//! Start, pause and stop through the `TestShell`: what reaches `prefs.json` and the shell, with
//! jobs held so a pause or a stop can land while a load or a write is running.
#![allow(clippy::panic_in_result_fn, reason = "a test fails by asserting")]

use std::path::Path;

use datalith_native_core::prefs::{self, Prefs};
use datalith_native_core::testing::TestShell;
use datalith_native_core::update::{Event, Job, JobResult, PREFS_DEBOUNCE};
use datalith_native_core::{Action, AppConfig, LayoutClass, PlatformKind, PrefsStatus};

fn config(data_dir: &Path) -> AppConfig {
    AppConfig {
        data_dir: data_dir.display().to_string(),
        cache_dir: data_dir.join("cache").display().to_string(),
        platform: PlatformKind::Android,
        layout: LayoutClass::Compact,
        system_dark: false,
        locale: "en".to_owned(),
    }
}

fn settled(shell: &TestShell) -> Option<u64> {
    shell
        .updates
        .last()
        .and_then(|update| update.lifecycle.as_ref())
        .map(|lifecycle| lifecycle.pauses_settled)
}

#[test]
fn the_first_update_follows_app_started_and_carries_every_slice() -> Result<(), String> {
    let dir = tempfile::tempdir().map_err(|error| error.to_string())?;
    let mut shell = TestShell::new(config(dir.path())).deferring_jobs();
    shell.dispatch(Action::SystemAppearanceChanged { dark: true });
    assert_eq!(shell.updates.len(), 0, "{:?}", shell.updates);
    shell.dispatch(Action::AppStarted);
    let [first] = shell.updates.as_slice() else {
        return Err(format!("{:?}", shell.updates));
    };
    assert_eq!(first.shell.as_ref().map(|shell| shell.loading), Some(true));
    assert_eq!(first.theme.as_ref().map(|theme| theme.dark), Some(true));
    assert!(first.lifecycle.is_some());
    Ok(())
}

#[test]
fn a_missing_file_starts_fresh_and_is_written() -> Result<(), String> {
    let dir = tempfile::tempdir().map_err(|error| error.to_string())?;
    let mut shell = TestShell::new(config(dir.path()));
    shell.dispatch(Action::AppStarted);
    shell.advance(PREFS_DEBOUNCE);
    let written = prefs::load(dir.path())?.ok_or("not written")?;
    assert_eq!(written.launches, 1);
    assert_eq!(shell.state().lifecycle.prefs, PrefsStatus::Ok);
    Ok(())
}

/// An existing file that cannot be read stays byte for byte, through start, debounce, pause and
/// stop; the session runs on defaults and the state says why.
fn assert_left_alone(dir: &Path, case: &str) {
    let file = prefs::path(dir);
    let before = std::fs::read(&file).ok();
    let mut shell = TestShell::new(config(dir));
    shell.dispatch(Action::AppStarted);
    assert_eq!(
        shell.state().prefs.as_ref().map(|prefs| prefs.launches),
        Some(1)
    );
    assert!(
        matches!(
            shell.state().lifecycle.prefs,
            PrefsStatus::Unreadable { .. }
        ),
        "{case}"
    );
    assert!(
        !shell.state().prefs_dirty && shell.timers().is_empty(),
        "{case}"
    );
    shell.advance(PREFS_DEBOUNCE);
    shell.dispatch(Action::AppPaused);
    assert_eq!(
        settled(&shell),
        Some(1),
        "{case}: a pause is answered all the same"
    );
    shell.send(Event::Stopping);
    assert_eq!(std::fs::read(&file).ok(), before, "{case}");
}

#[test]
fn an_unreadable_file_is_never_overwritten() -> Result<(), String> {
    for content in [
        "{",
        r#"{"version": 1, "launches": "three"}"#,
        r#"{"version": 2, "launches": 7, "newField": true}"#,
    ] {
        let dir = tempfile::tempdir().map_err(|error| error.to_string())?;
        std::fs::write(prefs::path(dir.path()), content).map_err(|error| error.to_string())?;
        assert_left_alone(dir.path(), content);
    }
    Ok(())
}

#[test]
fn an_io_error_on_an_existing_file_is_never_overwritten() -> Result<(), String> {
    // A folder where the file should be: reading fails with something other than "not found".
    let dir = tempfile::tempdir().map_err(|error| error.to_string())?;
    std::fs::create_dir(prefs::path(dir.path())).map_err(|error| error.to_string())?;
    assert_left_alone(dir.path(), "a folder");
    assert!(prefs::path(dir.path()).is_dir());

    // A transient error, as the lane reports it, on a valid file.
    let dir = tempfile::tempdir().map_err(|error| error.to_string())?;
    let file = prefs::path(dir.path());
    std::fs::write(&file, r#"{"version": 1, "launches": 5}"#).map_err(|error| error.to_string())?;
    let mut shell = TestShell::new(config(dir.path())).deferring_jobs();
    shell.dispatch(Action::AppStarted);
    assert_eq!(shell.take_job(), Some(Job::LoadPrefs));
    shell.send(Event::Job(JobResult::PrefsLoaded(Err("EIO".to_owned()))));
    shell.advance(PREFS_DEBOUNCE);
    shell.dispatch(Action::AppPaused);
    shell.send(Event::Stopping);
    assert!(
        shell.pending_jobs().is_empty(),
        "{:?}",
        shell.pending_jobs()
    );
    assert_eq!(
        shell.state().lifecycle.prefs,
        PrefsStatus::Unreadable {
            reason: "EIO".to_owned()
        }
    );
    assert_eq!(
        prefs::load(dir.path())?.map(|prefs| prefs.launches),
        Some(5)
    );
    Ok(())
}

#[test]
fn a_pause_is_settled_once_its_write_is_done() -> Result<(), String> {
    let dir = tempfile::tempdir().map_err(|error| error.to_string())?;
    let mut shell = TestShell::new(config(dir.path())).deferring_jobs();
    shell.dispatch(Action::AppStarted);
    shell.complete_job();
    shell.dispatch(Action::AppPaused);
    // The write is queued at once, without the debounce, and the pause waits for it.
    assert!(matches!(
        shell.pending_jobs().front(),
        Some(Job::SavePrefs(_))
    ));
    assert!(shell.timers().is_empty());
    assert_eq!(shell.state().lifecycle.pauses_settled, 0);
    let delivered = shell.updates.len();
    shell.complete_jobs();
    assert_eq!(shell.updates.len(), delivered.saturating_add(1));
    assert_eq!(settled(&shell), Some(1));
    assert_eq!(
        prefs::load(dir.path())?.map(|prefs| prefs.launches),
        Some(1)
    );
    Ok(())
}

#[test]
fn a_pause_with_nothing_to_write_is_settled_at_once() -> Result<(), String> {
    let dir = tempfile::tempdir().map_err(|error| error.to_string())?;
    let mut shell = TestShell::new(config(dir.path()));
    shell.dispatch(Action::AppStarted);
    shell.advance(PREFS_DEBOUNCE);
    for pauses in 1..=2 {
        let delivered = shell.updates.len();
        shell.dispatch(Action::AppPaused);
        assert_eq!(shell.updates.len(), delivered.saturating_add(1));
        assert_eq!(settled(&shell), Some(pauses));
    }
    Ok(())
}

#[test]
fn a_failed_write_still_settles_the_pause_and_is_reported() -> Result<(), String> {
    let dir = tempfile::tempdir().map_err(|error| error.to_string())?;
    let mut shell = TestShell::new(config(dir.path())).deferring_jobs();
    shell.dispatch(Action::AppStarted);
    shell.complete_job();
    shell.dispatch(Action::AppPaused);
    assert!(matches!(shell.take_job(), Some(Job::SavePrefs(_))));
    shell.send(Event::Job(JobResult::PrefsSaved(Err("ENOSPC".to_owned()))));
    assert_eq!(settled(&shell), Some(1));
    assert_eq!(
        shell.state().lifecycle.prefs,
        PrefsStatus::WriteFailed {
            reason: "ENOSPC".to_owned()
        }
    );
    // The next pause tries again.
    shell.dispatch(Action::AppPaused);
    assert!(matches!(
        shell.pending_jobs().front(),
        Some(Job::SavePrefs(_))
    ));
    shell.complete_jobs();
    assert_eq!(shell.state().lifecycle.prefs, PrefsStatus::Ok);
    assert_eq!(settled(&shell), Some(2));
    Ok(())
}

#[test]
fn a_pause_during_the_load_writes_right_after_it() -> Result<(), String> {
    let dir = tempfile::tempdir().map_err(|error| error.to_string())?;
    let mut shell = TestShell::new(config(dir.path())).deferring_jobs();
    shell.dispatch(Action::AppStarted);
    shell.dispatch(Action::AppPaused);
    assert_eq!(shell.state().lifecycle.pauses_settled, 0);
    assert_eq!(shell.pending_jobs().len(), 1);

    assert!(shell.complete_job());
    // No debounce re-armed: the launch is written at once and the pause waits for it.
    assert!(shell.timers().is_empty(), "{:?}", shell.timers());
    let expected = Prefs {
        launches: 1,
        ..Prefs::new()
    };
    assert_eq!(
        shell.pending_jobs().front(),
        Some(&Job::SavePrefs(expected))
    );
    assert_eq!(shell.state().lifecycle.pauses_settled, 0);
    shell.complete_jobs();
    assert_eq!(settled(&shell), Some(1));
    assert_eq!(
        prefs::load(dir.path())?.map(|prefs| prefs.launches),
        Some(1)
    );
    Ok(())
}

#[test]
fn stopping_during_the_load_writes_its_result() -> Result<(), String> {
    let dir = tempfile::tempdir().map_err(|error| error.to_string())?;
    let mut shell = TestShell::new(config(dir.path())).deferring_jobs();
    shell.dispatch(Action::AppStarted);
    shell.send(Event::Stopping);
    shell.complete_jobs();
    assert!(shell.timers().is_empty());
    assert_eq!(
        prefs::load(dir.path())?.map(|prefs| prefs.launches),
        Some(1)
    );
    Ok(())
}
