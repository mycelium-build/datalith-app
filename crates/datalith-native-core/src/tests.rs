//! The runtime end to end: real threads, a recording sink, a temporary data folder.

use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::core::JobContext;
use crate::platform::{Platform, PlatformError, ShellSink, VaultAccess};
use crate::runtime::{Runner, Runtime};
use crate::update::Job;
use crate::view::{Action, AppConfig, Effect, LayoutClass, PlatformKind, Update};
use crate::{App, CoreError, prefs};

struct NoPlatform;

impl Platform for NoPlatform {
    fn resolve_vault(&self, grant: String) -> Result<VaultAccess, PlatformError> {
        Err(PlatformError::Failed { reason: grant })
    }
    fn release_vault(&self, _grant: String) {}
    fn today(&self) -> String {
        "2026-12-02".to_owned()
    }
}

struct Sink(Mutex<mpsc::Sender<Update>>);

impl ShellSink for Sink {
    fn update(&self, update: Update) {
        if let Ok(sender) = self.0.lock() {
            let _ = sender.send(update);
        }
    }
    fn effects(&self, _effects: Vec<Effect>) {}
}

/// A sink whose host throws, as an unexpected Kotlin exception reaches Rust.
struct ThrowingSink;

impl ShellSink for ThrowingSink {
    #[expect(
        clippy::panic,
        reason = "what the bindings do with an unexpected foreign error"
    )]
    fn update(&self, _update: Update) {
        panic!("IllegalStateException");
    }
    fn effects(&self, _effects: Vec<Effect>) {}
}

fn config(data_dir: &std::path::Path) -> AppConfig {
    AppConfig {
        data_dir: data_dir.display().to_string(),
        cache_dir: data_dir.join("cache").display().to_string(),
        platform: PlatformKind::Ios,
        layout: LayoutClass::Compact,
        system_dark: false,
        locale: "en".to_owned(),
    }
}

fn start_with(
    data_dir: &std::path::Path,
    runner: &Runner,
) -> Result<(App, mpsc::Receiver<Update>), String> {
    let (sender, updates) = mpsc::channel();
    let runtime = Runtime::start_with(
        config(data_dir),
        Arc::new(NoPlatform),
        Arc::new(Sink(Mutex::new(sender))),
        runner,
    )
    .map_err(|error| error.to_string())?;
    Ok((App { runtime }, updates))
}

fn start(data_dir: &std::path::Path) -> Result<(Arc<App>, mpsc::Receiver<Update>), String> {
    let (sender, updates) = mpsc::channel();
    let app = App::new(
        config(data_dir),
        Arc::new(NoPlatform),
        Arc::new(Sink(Mutex::new(sender))),
    )
    .map_err(|error| error.to_string())?;
    Ok((app, updates))
}

fn next(updates: &mpsc::Receiver<Update>) -> Result<Update, String> {
    updates
        .recv_timeout(Duration::from_secs(10))
        .map_err(|error| format!("no update: {error}"))
}

fn dispatch(app: &App, action: Action) -> Result<(), String> {
    app.dispatch(action).map_err(|error| error.to_string())
}

/// Polls `prefs.json` until it records `launches`.
fn wait_for_launches(dir: &std::path::Path, launches: u32) -> Result<(), String> {
    for _ in 0..500 {
        if let Ok(Some(prefs)) = prefs::load(dir)
            && prefs.launches == launches
        {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    Err(format!(
        "{} never recorded {launches} launches",
        prefs::path(dir).display()
    ))
}

#[test]
fn version_is_the_workspace_version() -> Result<(), String> {
    let dir = tempfile::tempdir().map_err(|error| error.to_string())?;
    let (app, _updates) = start(dir.path())?;
    assert_eq!(app.version(), env!("CARGO_PKG_VERSION"));
    Ok(())
}

#[test]
fn start_reads_prefs_off_the_core_thread_and_pushes_sparse_updates() -> Result<(), String> {
    let dir = tempfile::tempdir().map_err(|error| error.to_string())?;
    let (app, updates) = start(dir.path())?;
    let initial = app.snapshot();
    assert_eq!(
        initial.shell.as_ref().map(|shell| shell.loading),
        Some(true)
    );

    // Nothing is pushed before AppStarted; the first update carries every slice.
    assert!(updates.try_recv().is_err());
    dispatch(&app, Action::AppStarted)?;
    let mut held = next(&updates)?;
    assert!(held.shell.is_some() && held.theme.is_some() && held.lifecycle.is_some());
    if held.shell.as_ref().is_some_and(|shell| shell.loading) {
        // Loaded: the shell slice only, as the theme did not change.
        let update = next(&updates)?;
        assert_eq!(update.theme, None);
        assert_eq!(
            update.shell.as_ref().map(|shell| shell.loading),
            Some(false)
        );
        held.apply(update);
    }
    assert_eq!(held, app.snapshot());

    dispatch(&app, Action::SystemAppearanceChanged { dark: true })?;
    let update = next(&updates)?;
    assert_eq!(update.shell, None);
    assert_eq!(update.theme.map(|theme| theme.dark), Some(true));
    Ok(())
}

#[test]
fn a_pause_is_answered_once_the_prefs_are_written() -> Result<(), String> {
    let dir = tempfile::tempdir().map_err(|error| error.to_string())?;
    let (app, updates) = start(dir.path())?;
    dispatch(&app, Action::AppStarted)?;
    while next(&updates)?.shell.is_none_or(|shell| shell.loading) {}
    // The launch is dirty and its debounce is armed: the pause writes it at once.
    dispatch(&app, Action::AppPaused)?;
    loop {
        let update = next(&updates)?;
        if let Some(lifecycle) = update.lifecycle
            && lifecycle.pauses_settled == 1
        {
            break;
        }
    }
    assert_eq!(
        prefs::load(dir.path())?.map(|prefs| prefs.launches),
        Some(1)
    );

    // Nothing left to write: the next pause is answered all the same.
    dispatch(&app, Action::AppPaused)?;
    let update = next(&updates)?;
    assert_eq!(update.lifecycle.map(|l| l.pauses_settled), Some(2));
    Ok(())
}

#[test]
fn dropping_the_app_writes_pending_prefs() -> Result<(), String> {
    let dir = tempfile::tempdir().map_err(|error| error.to_string())?;
    let (app, updates) = start(dir.path())?;
    dispatch(&app, Action::AppStarted)?;
    while next(&updates)?.shell.is_none_or(|shell| shell.loading) {}
    drop(app);
    // The core thread flushes, then the serial lane finishes the write before it ends.
    wait_for_launches(dir.path(), 1)
}

#[test]
fn dropping_the_app_during_the_load_still_counts_the_launch() -> Result<(), String> {
    let dir = tempfile::tempdir().map_err(|error| error.to_string())?;
    // The load waits for the test, so the app is dropped while it runs.
    let (started, load_started) = mpsc::channel();
    let (release, gate) = mpsc::channel::<()>();
    let gate = Mutex::new(gate);
    let started = Mutex::new(started);
    let runner: Runner = Arc::new(move |context: &JobContext, job: Job| {
        if job == Job::LoadPrefs {
            if let Ok(started) = started.lock() {
                let _ = started.send(());
            }
            if let Ok(gate) = gate.lock() {
                let _ = gate.recv_timeout(Duration::from_secs(10));
            }
        }
        context.run(job)
    });
    let (app, _updates) = start_with(dir.path(), &runner)?;
    dispatch(&app, Action::AppStarted)?;
    load_started
        .recv_timeout(Duration::from_secs(10))
        .map_err(|error| format!("the load never started: {error}"))?;
    drop(app);
    let _ = release.send(());
    wait_for_launches(dir.path(), 1)
}

#[test]
fn a_throwing_sink_stops_the_core_and_dispatch_reports_it() -> Result<(), String> {
    let dir = tempfile::tempdir().map_err(|error| error.to_string())?;
    let app = App::new(
        config(dir.path()),
        Arc::new(NoPlatform),
        Arc::new(ThrowingSink),
    )
    .map_err(|error| error.to_string())?;
    dispatch(&app, Action::AppStarted)?;
    for _ in 0..500 {
        match app.dispatch(Action::AppResumed) {
            Err(CoreError::Stopped { reason }) => {
                assert!(reason.contains("IllegalStateException"), "{reason}");
                // The core still wrote what was pending before it ended.
                return wait_for_launches(dir.path(), 1);
            }
            Err(error) => return Err(error.to_string()),
            Ok(()) => std::thread::sleep(Duration::from_millis(10)),
        }
    }
    Err("dispatch kept succeeding after the sink failed".to_owned())
}
