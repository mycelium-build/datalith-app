//! The runtime end to end: real threads, a recording sink, a temporary data folder.

use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::platform::{Platform, PlatformError, ShellSink, VaultAccess};
use crate::view::{Action, AppConfig, Effect, LayoutClass, PlatformKind, Update};
use crate::{App, prefs};

struct NoPlatform;

impl Platform for NoPlatform {
    fn resolve_vault(&self, grant: String) -> Result<VaultAccess, PlatformError> {
        Err(PlatformError::Failed { message: grant })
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
    assert!(initial.shell.is_some() && initial.theme.is_some());

    assert_eq!(
        initial.shell.as_ref().map(|shell| shell.loading),
        Some(true)
    );

    app.dispatch(Action::AppStarted);
    // Loaded: the shell slice only, as the theme did not change.
    let update = next(&updates)?;
    assert_eq!(update.theme, None);
    assert_eq!(
        update.shell.as_ref().map(|shell| shell.loading),
        Some(false)
    );
    let mut held = initial;
    held.apply(update);
    assert_eq!(held, app.snapshot());

    app.dispatch(Action::SystemAppearanceChanged { dark: true });
    let update = next(&updates)?;
    assert_eq!(update.shell, None);
    assert_eq!(update.theme.map(|theme| theme.dark), Some(true));
    Ok(())
}

#[test]
fn dropping_the_app_writes_pending_prefs() -> Result<(), String> {
    let dir = tempfile::tempdir().map_err(|error| error.to_string())?;
    let (app, updates) = start(dir.path())?;
    app.dispatch(Action::AppStarted);
    while next(&updates)?.shell.is_none_or(|shell| shell.loading) {}
    drop(app);
    // The core thread flushes, then the serial lane finishes the write before it ends.
    let file = prefs::path(dir.path());
    for _ in 0..200 {
        if let Ok(prefs) = prefs::load(dir.path())
            && prefs.launches == 1
        {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    Err(format!("{} was not written", file.display()))
}
