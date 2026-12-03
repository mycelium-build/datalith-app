//! Rules of S1C's file actions that hinge on ordering and on the filesystem boundary: completions
//! that arrive late, tree reads racing changes, the current file across Undo and renames, and
//! writes that must never leave the vault or replace an item (architecture §2.5, §6, §11).
#![allow(clippy::panic_in_result_fn, reason = "a test fails by asserting")]

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

use datalith_native_core::files::Sheet;
use datalith_native_core::testing::{DirProvider, ProviderPlatform, TestShell};
use datalith_native_core::update::{Event, Job, JobResult};
use datalith_native_core::vault::{FileError, FileOp, VaultRef};
use datalith_native_core::{
    Action, AppConfig, CommandId, LayoutClass, Platform, PlatformKind, SheetView,
};
use datalith_vault::CatalogState;

type TestResult = Result<(), String>;

/// One cache folder for the whole test binary: the vault environment, where provider vaults keep
/// their index, is per process and takes the first cache folder it is given (`init_environment`).
fn cache_dir() -> &'static Path {
    static CACHE: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    CACHE.get_or_init(|| {
        std::env::temp_dir().join(format!("datalith-rules-files-{}", std::process::id()))
    })
}

fn config(dir: &Path) -> AppConfig {
    AppConfig {
        data_dir: dir.join("data").display().to_string(),
        cache_dir: cache_dir().display().to_string(),
        platform: PlatformKind::Android,
        layout: LayoutClass::Compact,
        system_dark: false,
        locale: "en".to_owned(),
    }
}

fn error(error: impl std::fmt::Display) -> String {
    error.to_string()
}

/// The parity fixture vault, copied into a temporary folder.
fn vault(dir: &Path) -> Result<PathBuf, String> {
    let vault = dir.join("Fixture");
    datalith_vault::testing::copy_parity_vault(&vault).map_err(error)?;
    vault.canonicalize().map_err(error)
}

/// The app started with `vault` picked, every job run inline.
fn open(dir: &Path, vault: &Path) -> TestShell {
    let mut shell = TestShell::new(config(dir));
    shell.dispatch(Action::AppStarted);
    shell.dispatch(Action::VaultPicked {
        grant: vault.display().to_string(),
        name: "Fixture".to_owned(),
    });
    shell
}

/// The same, with every later job held until the test completes it.
fn open_deferred(dir: &Path, vault: &Path) -> TestShell {
    let mut shell = TestShell::new(config(dir)).deferring_jobs();
    shell.dispatch(Action::AppStarted);
    shell.complete_jobs();
    shell.dispatch(Action::VaultPicked {
        grant: vault.display().to_string(),
        name: "Fixture".to_owned(),
    });
    shell.complete_jobs();
    shell
}

fn current(shell: &TestShell) -> Option<String> {
    shell
        .state()
        .vault
        .as_ref()
        .and_then(|vault| vault.current.clone())
}

fn session(shell: &TestShell) -> Result<u64, String> {
    shell
        .state()
        .vault
        .as_ref()
        .map(|vault| vault.session)
        .ok_or_else(|| "no vault".to_owned())
}

/// The name sheet's error, `Err` when no name sheet shows.
fn name_error(shell: &TestShell) -> Result<Option<String>, ()> {
    match shell.snapshot().shell.and_then(|shell| shell.sheet) {
        Some(SheetView::Name { error, .. }) => Ok(error),
        _ => Err(()),
    }
}

fn last_toast(shell: &TestShell) -> Option<String> {
    shell.state().toasts.last().map(|toast| toast.text.clone())
}

fn delete(shell: &mut TestShell, path: &str) {
    shell.dispatch(Action::RowLongPressed {
        path: path.to_owned(),
    });
    shell.dispatch(Action::Command {
        id: CommandId::FileDelete,
    });
}

fn rename(shell: &mut TestShell, path: &str, to: &str) {
    shell.dispatch(Action::RowLongPressed {
        path: path.to_owned(),
    });
    shell.dispatch(Action::Command {
        id: CommandId::FileRename,
    });
    shell.dispatch(Action::SheetSubmit {
        text: to.to_owned(),
    });
}

fn undo_last(shell: &mut TestShell) -> TestResult {
    let id = shell
        .state()
        .toasts
        .iter()
        .rev()
        .find(|toast| toast.undo.is_some())
        .map(|toast| toast.id)
        .ok_or("no undo toast")?;
    shell.dispatch(Action::ToastAction { id });
    Ok(())
}

/// §11: Undo of a folder's delete makes the file that was open inside it current again, exactly.
#[test]
fn undoing_a_folder_delete_restores_the_open_descendant() -> TestResult {
    let dir = tempfile::tempdir().map_err(error)?;
    let vault = vault(dir.path())?;
    let mut shell = open(dir.path(), &vault);
    shell.dispatch(Action::FileOpened {
        path: "formats/Markdown.md".to_owned(),
    });
    delete(&mut shell, "formats");
    assert!(!vault.join("formats").exists());
    assert_eq!(current(&shell), None);
    undo_last(&mut shell)?;
    assert!(vault.join("formats/Markdown.md").is_file());
    assert_eq!(current(&shell).as_deref(), Some("formats/Markdown.md"));
    Ok(())
}

/// §11 decision 14: a plain file is never current. Renaming the open note to `.txt` makes it one,
/// so it stops being current.
#[test]
fn renaming_the_open_note_to_a_plain_file_clears_it() -> TestResult {
    let dir = tempfile::tempdir().map_err(error)?;
    let vault = vault(dir.path())?;
    let mut shell = open(dir.path(), &vault);
    shell.dispatch(Action::FileOpened {
        path: "Basics.md".to_owned(),
    });
    rename(&mut shell, "Basics.md", "Basics.txt");
    assert!(vault.join("Basics.txt").is_file());
    assert_eq!(current(&shell), None);
    Ok(())
}

/// A change reported while a tree read runs is read again once that read reports back: the read
/// may have listed the folder before the change.
#[test]
fn a_change_during_a_tree_read_reads_the_tree_again() -> TestResult {
    let dir = tempfile::tempdir().map_err(error)?;
    let vault = vault(dir.path())?;
    let mut shell = open_deferred(dir.path(), &vault);
    let session = session(&shell)?;
    let reads = |shell: &TestShell| {
        shell
            .pending_jobs()
            .iter()
            .filter(|job| matches!(job, Job::ReadTree { .. }))
            .count()
    };
    shell.send(Event::VaultChanged { session });
    assert_eq!(reads(&shell), 1);
    // An empty folder appears while the read is queued: no second read yet…
    std::fs::create_dir(vault.join("Empty")).map_err(error)?;
    shell.send(Event::VaultChanged { session });
    assert_eq!(reads(&shell), 1);
    // …but one follows the first.
    assert!(shell.complete_job());
    assert_eq!(reads(&shell), 1, "{:?}", shell.pending_jobs());
    shell.complete_jobs();
    assert!(
        shell
            .state()
            .vault
            .as_ref()
            .is_some_and(|vault| vault.entry("Empty").is_some())
    );
    Ok(())
}

/// A provider vault has no watcher: `ProviderChanged` reconciles and reads the tree, one pass at a
/// time, and changes reported while a pass runs are folded into exactly one more.
#[test]
fn provider_changes_refresh_the_tree_one_pass_at_a_time() -> TestResult {
    let dir = tempfile::tempdir().map_err(error)?;
    let vault = vault(dir.path())?;
    let mut shell = open_deferred(dir.path(), &vault);
    let refreshes = |shell: &TestShell| {
        shell
            .pending_jobs()
            .iter()
            .filter(|job| matches!(job, Job::RefreshTree { .. }))
            .count()
    };
    shell.dispatch(Action::ProviderChanged);
    assert_eq!(refreshes(&shell), 1);
    std::fs::create_dir(vault.join("Outside")).map_err(error)?;
    shell.dispatch(Action::ProviderChanged);
    shell.dispatch(Action::ProviderChanged);
    assert_eq!(refreshes(&shell), 1, "coalesced while one is queued");
    assert!(shell.complete_job());
    assert_eq!(
        refreshes(&shell),
        1,
        "one more pass for the changes meanwhile"
    );
    shell.complete_jobs();
    assert_eq!(refreshes(&shell), 0);
    let state = shell.state().vault.as_ref().ok_or("no vault")?;
    assert!(state.entry("Outside").is_some());
    assert!(!state.refresh_queued && !state.refresh_dirty);
    Ok(())
}

/// A name sheet's write that reports back after the sheet was dismissed never closes or annotates
/// the name sheet opened since: each submission carries its own operation.
#[test]
fn a_late_completion_never_touches_another_name_sheet() -> TestResult {
    let dir = tempfile::tempdir().map_err(error)?;
    let vault = vault(dir.path())?;
    let mut shell = open_deferred(dir.path(), &vault);
    // Rename Basics.md to a taken name; the write is held.
    rename(&mut shell, "Basics.md", "Welcome.md");
    assert_eq!(shell.pending_jobs().len(), 1);
    shell.dispatch(Action::SheetDismissed);
    // A new note's sheet, submitted: its write is held too.
    shell.dispatch(Action::Command {
        id: CommandId::FileNewNote,
    });
    shell.dispatch(Action::SheetSubmit {
        text: "Fresh".to_owned(),
    });
    assert!(matches!(shell.state().sheet, Some(Sheet::Name { .. })));
    // The rename fails: the new note's sheet keeps waiting, with no error.
    assert!(shell.complete_job());
    assert_eq!(name_error(&shell), Ok(None), "{:?}", shell.state().sheet);
    assert_eq!(
        last_toast(&shell).as_deref(),
        Some("Something went wrong: That name is already in use")
    );
    // A second submit still waits for the running write.
    shell.dispatch(Action::SheetSubmit {
        text: "Other".to_owned(),
    });
    assert_eq!(shell.pending_jobs().len(), 1);
    // The note's own completion closes its sheet.
    assert!(shell.complete_job());
    assert_eq!(shell.state().sheet, None);
    assert!(vault.join("Fresh.md").is_file());
    assert!(!vault.join("Other.md").exists());
    assert!(vault.join("Basics.md").is_file());
    Ok(())
}

/// A case-only rename is a rename of the same item, even on a case-insensitive volume (APFS by
/// default): never "name taken".
#[test]
fn a_case_only_rename_renames() -> TestResult {
    let dir = tempfile::tempdir().map_err(error)?;
    let vault = vault(dir.path())?;
    let mut shell = open(dir.path(), &vault);
    rename(&mut shell, "Basics.md", "basics.md");
    assert_eq!(name_error(&shell), Err(()), "{:?}", shell.state().sheet);
    let names: Vec<String> = std::fs::read_dir(&vault)
        .map_err(error)?
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    assert!(names.contains(&"basics.md".to_owned()), "{names:?}");
    assert!(!names.contains(&"Basics.md".to_owned()), "{names:?}");
    Ok(())
}

/// A write never leaves the vault through a symbolic link, at its source, at its destination, or
/// when Undo puts an item back into a folder that became a link (legacy iOS `file_actions`).
#[cfg(unix)]
#[test]
fn writes_never_follow_a_link_out_of_the_vault() -> TestResult {
    use std::os::unix::fs::symlink;
    let dir = tempfile::tempdir().map_err(error)?;
    let vault = vault(dir.path())?;
    let outside = dir.path().join("Outside");
    std::fs::create_dir(&outside).map_err(error)?;
    std::fs::write(outside.join("Secret.md"), "secret").map_err(error)?;
    symlink(&outside, vault.join("Linked")).map_err(error)?;
    let mut shell = open(dir.path(), &vault);
    let session = session(&shell)?;
    let ops = [
        FileOp::Create {
            folder: "Linked".to_owned(),
            name: "New.md".to_owned(),
            kind: datalith_native_core::vault::NewKind::Note,
        },
        FileOp::Rename {
            path: "Welcome.md".to_owned(),
            to: "Linked/Welcome.md".to_owned(),
        },
        FileOp::Rename {
            path: "Linked/Secret.md".to_owned(),
            to: "Stolen.md".to_owned(),
        },
        FileOp::Duplicate {
            path: "Linked/Secret.md".to_owned(),
        },
        FileOp::Delete {
            path: "Linked/Secret.md".to_owned(),
            token: 999,
        },
        FileOp::Delete {
            path: "Linked".to_owned(),
            token: 998,
        },
    ];
    for op in ops {
        let result = shell.context().run(Job::File {
            session,
            id: 0,
            op: op.clone(),
        });
        let JobResult::FileDone { result, .. } = result else {
            return Err(format!("{op:?}: not a file result"));
        };
        assert_eq!(result.err(), Some(FileError::Invalid), "{op:?}");
    }
    let mut outside_names: Vec<String> = std::fs::read_dir(&outside)
        .map_err(error)?
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    outside_names.sort();
    assert_eq!(outside_names, ["Secret.md"]);
    assert!(vault.join("Welcome.md").is_file() && !vault.join("Stolen.md").exists());
    assert!(vault.join("Linked").is_symlink());

    // Undo into a folder replaced by a link since the delete.
    delete(&mut shell, "formats/Markdown.md");
    std::fs::rename(vault.join("formats"), dir.path().join("formats-moved")).map_err(error)?;
    symlink(&outside, vault.join("formats")).map_err(error)?;
    undo_last(&mut shell)?;
    assert!(!outside.join("Markdown.md").exists());
    Ok(())
}

/// The parity fixture vault served by a fake SAF provider under `grant`, opened.
struct ProviderFixture {
    _dir: tempfile::TempDir,
    vault: PathBuf,
    provider: std::sync::Arc<DirProvider>,
    platform: std::sync::Arc<ProviderPlatform>,
    shell: TestShell,
}

/// `grant` is unique per test: it names the provider vault's index in the shared cache folder.
fn provider_fixture(grant: &str, writable: bool) -> Result<ProviderFixture, String> {
    let dir = tempfile::tempdir().map_err(error)?;
    let vault = vault(dir.path())?;
    let provider = DirProvider::new(&vault);
    let platform = std::sync::Arc::new(ProviderPlatform::default());
    platform.add(grant, &provider, writable);
    let host: std::sync::Arc<dyn Platform> = platform.clone();
    let mut shell = TestShell::with_host(config(dir.path()), host);
    shell.dispatch(Action::AppStarted);
    shell.dispatch(Action::VaultPicked {
        grant: grant.to_owned(),
        name: "Fixture".to_owned(),
    });
    let opened = shell
        .state()
        .vault
        .as_ref()
        .is_some_and(|vault| vault.ready && vault.target.grant() == Some(grant));
    if !opened {
        return Err(format!("not opened: {:?}", shell.state().toasts));
    }
    Ok(ProviderFixture {
        _dir: dir,
        vault,
        provider,
        platform,
        shell,
    })
}

fn file_jobs(shell: &TestShell) -> usize {
    shell
        .jobs
        .iter()
        .filter(|job| matches!(job, Job::File { .. }))
        .count()
}

/// Android may persist a read-only permission for the picked tree: the vault opens read-only, no
/// action reaches a write, and not one write callback of the provider is ever invoked, by the
/// session or by its catalog.
#[test]
fn a_read_only_grant_never_calls_a_write() -> TestResult {
    let ProviderFixture {
        _dir: _guard,
        provider,
        mut shell,
        ..
    } = provider_fixture("saf:read-only", false)?;
    let sidebar = shell.snapshot().sidebar.ok_or("no sidebar")?;
    assert_eq!(sidebar.read_only.as_deref(), Some("Read only"));
    assert!(sidebar.rows.iter().any(|row| row.path == "Welcome.md"));
    assert!(
        shell
            .state()
            .vault
            .as_ref()
            .is_some_and(|vault| !vault.writable)
    );
    for path in ["Welcome.md", "formats", "formats/Markdown.md"] {
        for id in CommandId::ALL {
            if *id == CommandId::VaultOpenFolder {
                continue;
            }
            shell.dispatch(Action::RowLongPressed {
                path: path.to_owned(),
            });
            shell.dispatch(Action::Command { id: *id });
            shell.dispatch(Action::SheetSubmit {
                text: "Name".to_owned(),
            });
            shell.dispatch(Action::SheetDismissed);
        }
        shell.dispatch(Action::RowDropped {
            path: path.to_owned(),
            folder: "formats".to_owned(),
        });
    }
    shell.dispatch(Action::EmptyTreeLongPressed);
    shell.dispatch(Action::CommandLongPressed {
        id: CommandId::FileNewNote,
    });
    assert_eq!(file_jobs(&shell), 0);
    // Even a write job that reached the lane is refused before the provider.
    let session = session(&shell)?;
    for op in [
        FileOp::Create {
            folder: String::new(),
            name: "New.md".to_owned(),
            kind: datalith_native_core::vault::NewKind::Note,
        },
        FileOp::Rename {
            path: "Welcome.md".to_owned(),
            to: "Hello.md".to_owned(),
        },
        FileOp::Duplicate {
            path: "Welcome.md".to_owned(),
        },
        FileOp::Delete {
            path: "Welcome.md".to_owned(),
            token: 1,
        },
    ] {
        let JobResult::FileDone { result, .. } = shell.context().run(Job::File {
            session,
            id: 0,
            op: op.clone(),
        }) else {
            return Err("not a file result".to_owned());
        };
        assert!(result.is_err(), "{op:?}");
    }
    let open = shell.context().session.lock().map_err(error)?.clone();
    if let Some(open) = open {
        open.catalog().await_initial_sync().map_err(error)?;
    }
    assert_eq!(provider.writes.load(Ordering::SeqCst), 0);
    Ok(())
}

/// A delete that is done keeps its Undo when the tree cannot be read after it: the toast comes at
/// once, the tree is read again apart.
#[test]
fn a_delete_keeps_its_undo_when_the_tree_cannot_be_read() -> TestResult {
    let ProviderFixture {
        _dir: _guard,
        vault,
        provider,
        mut shell,
        ..
    } = provider_fixture("saf:undo", true)?;
    shell.dispatch(Action::FileOpened {
        path: "Welcome.md".to_owned(),
    });
    provider.fail_list.store(true, Ordering::SeqCst);
    let jobs = shell.jobs.len();
    delete(&mut shell, "Welcome.md");
    assert!(!vault.join("Welcome.md").exists());
    assert_eq!(last_toast(&shell).as_deref(), Some("Deleted Welcome.md"));
    assert!(
        shell
            .state()
            .toasts
            .last()
            .is_some_and(|toast| toast.undo.is_some())
    );
    assert_eq!(current(&shell), None);
    // The tree is read again, apart from the write.
    assert!(
        shell
            .jobs
            .get(jobs..)
            .unwrap_or_default()
            .iter()
            .any(|job| matches!(job, Job::ReadTree { .. })),
        "{:?}",
        shell.jobs.get(jobs..)
    );
    provider.fail_list.store(false, Ordering::SeqCst);
    let session = session(&shell)?;
    shell.send(Event::VaultChanged { session });
    assert!(
        shell
            .state()
            .vault
            .as_ref()
            .is_some_and(|vault| vault.entry("Welcome.md").is_none())
    );
    undo_last(&mut shell)?;
    assert!(vault.join("Welcome.md").is_file());
    assert_eq!(current(&shell).as_deref(), Some("Welcome.md"));
    Ok(())
}

/// A name taken between the check and the move (here a provider that answers "missing" to the
/// check) is refused by the provider and comes back as the name sheet's error: nothing replaced.
#[test]
fn a_collision_at_the_boundary_is_the_sheets_error() -> TestResult {
    let ProviderFixture {
        _dir: _guard,
        vault,
        provider,
        mut shell,
        ..
    } = provider_fixture("saf:collision", true)?;
    let welcome = std::fs::read(vault.join("Welcome.md")).map_err(error)?;
    *provider.hidden.lock().map_err(error)? = Some("Welcome.md".to_owned());
    rename(&mut shell, "Basics.md", "Welcome.md");
    assert_eq!(
        name_error(&shell),
        Ok(Some("That name is already in use".to_owned()))
    );
    assert_eq!(
        std::fs::read(vault.join("Welcome.md")).map_err(error)?,
        welcome
    );
    assert!(vault.join("Basics.md").is_file());
    Ok(())
}

/// Every grant resolved is released exactly once: when another vault replaces it, when it fails
/// to open after all, and when the app object goes away.
#[test]
fn every_resolved_grant_is_released_once() -> TestResult {
    let ProviderFixture {
        _dir: dir,
        platform,
        mut shell,
        ..
    } = provider_fixture("saf:balance", true)?;
    assert_eq!(platform.balance(), (1, 0));
    // Resolves, then cannot be listed: the open fails after the grant was resolved.
    let broken = DirProvider::new(&dir.path().join("Missing"));
    platform.add("saf:broken", &broken, true);
    shell.dispatch(Action::VaultPicked {
        grant: "saf:broken".to_owned(),
        name: "Broken".to_owned(),
    });
    assert!(
        shell
            .state()
            .vault
            .as_ref()
            .is_some_and(|vault| vault.target == VaultRef::Documentation)
    );
    assert_eq!(platform.balance(), (2, 2));
    shell.dispatch(Action::VaultSelected {
        grant: "saf:balance".to_owned(),
    });
    assert_eq!(platform.balance(), (3, 2));
    drop(shell);
    assert_eq!(platform.balance(), (3, 3));
    Ok(())
}

/// A → B → A: the second catalog of A waits for the first one's initial sync, which a replaced
/// session leaves running, so two never index one vault at once.
#[test]
fn reopening_a_vault_waits_for_its_retiring_catalog() -> TestResult {
    let dir = tempfile::tempdir().map_err(error)?;
    // A: a provider vault whose first sync waits at a gate; B: a folder vault.
    let gated = DirProvider::new(&vault(&dir.path().join("a"))?);
    gated.set_gate(false);
    let platform = std::sync::Arc::new(ProviderPlatform::default());
    platform.add("saf:reopen", &gated, true);
    let host: std::sync::Arc<dyn Platform> = platform;
    let mut shell = TestShell::with_host(config(dir.path()), host);
    shell.dispatch(Action::AppStarted);
    shell.dispatch(Action::VaultPicked {
        grant: "saf:reopen".to_owned(),
        name: "A".to_owned(),
    });
    let open = shell.context().session.lock().map_err(error)?.clone();
    let first = open.ok_or("A did not open")?.catalog().clone();
    let b = vault(&dir.path().join("b"))?;
    shell.dispatch(Action::VaultPicked {
        grant: b.display().to_string(),
        name: "B".to_owned(),
    });
    assert_eq!(first.state(), CatalogState::Syncing);
    let opener = std::sync::Arc::clone(&gated);
    let release = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(1));
        opener.set_gate(true);
    });
    shell.dispatch(Action::VaultSelected {
        grant: "saf:reopen".to_owned(),
    });
    assert_ne!(
        first.state(),
        CatalogState::Syncing,
        "A was reopened while its first catalog still synced"
    );
    release.join().map_err(|_| "the gate thread panicked")?;
    Ok(())
}

/// Two grants of one folder share its index: opening it through the second waits for a catalog
/// of that folder still syncing, though it was opened through the first. Retiring catalogs are
/// keyed by the root the vault resolved to, not by the grant.
#[test]
fn another_grant_of_a_folder_waits_for_its_retiring_catalog() -> TestResult {
    let dir = tempfile::tempdir().map_err(error)?;
    let folder = vault(&dir.path().join("folder"))?;
    // A catalog held in its first sync, standing for one of `folder` opened through its own
    // grant: a folder's sync cannot be held, a provider's can.
    let gated = DirProvider::new(&vault(&dir.path().join("gated"))?);
    gated.set_gate(false);
    let platform = std::sync::Arc::new(ProviderPlatform::default());
    platform.add("saf:gated", &gated, true);
    let host: std::sync::Arc<dyn Platform> = platform;
    let mut shell = TestShell::with_host(config(dir.path()), host);
    shell.dispatch(Action::AppStarted);
    shell.dispatch(Action::VaultPicked {
        grant: "saf:gated".to_owned(),
        name: "Gated".to_owned(),
    });
    let open = shell.context().session.lock().map_err(error)?.clone();
    let syncing = open
        .ok_or("the gated vault did not open")?
        .catalog()
        .clone();
    shell
        .context()
        .retiring
        .lock()
        .map_err(error)?
        .push((folder.clone(), syncing.clone()));
    let opener = std::sync::Arc::clone(&gated);
    let release = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(1));
        opener.set_gate(true);
    });
    // Another grant of the same folder: a different token, the same canonical root.
    let other = format!("{}/.", folder.display());
    assert_ne!(other, folder.display().to_string());
    shell.dispatch(Action::VaultPicked {
        grant: other,
        name: "Folder".to_owned(),
    });
    assert_ne!(
        syncing.state(),
        CatalogState::Syncing,
        "the folder opened while a catalog of it still synced"
    );
    release.join().map_err(|_| "the gate thread panicked")?;
    Ok(())
}

/// A vault whose catalog started but whose tree could not be listed fails to open; its catalog
/// still syncs and retires like a replaced session's, so reopening the vault waits for it.
#[test]
fn a_failed_open_retires_the_catalog_it_started() -> TestResult {
    let dir = tempfile::tempdir().map_err(error)?;
    let gated = DirProvider::new(&vault(&dir.path().join("a"))?);
    gated.set_gate(false);
    gated.fail_list.store(true, Ordering::SeqCst);
    let platform = std::sync::Arc::new(ProviderPlatform::default());
    platform.add("saf:unlisted", &gated, true);
    let host: std::sync::Arc<dyn Platform> = platform;
    let mut shell = TestShell::with_host(config(dir.path()), host).deferring_jobs();
    shell.dispatch(Action::AppStarted);
    shell.complete_jobs();
    shell.dispatch(Action::VaultPicked {
        grant: "saf:unlisted".to_owned(),
        name: "A".to_owned(),
    });
    // Up to the failure, which opens the documentation instead: that open is left pending.
    while shell
        .state()
        .vault
        .as_ref()
        .is_some_and(|vault| vault.target != VaultRef::Documentation)
    {
        assert!(shell.complete_job(), "the open never reported back");
    }
    assert!(shell.context().session.lock().map_err(error)?.is_none());
    // Registered only while it syncs; the failing provider may end that sync since.
    let retiring = shell.context().retiring.lock().map_err(error)?.len();
    gated.set_gate(true);
    assert_eq!(retiring, 1, "the started catalog did not retire");
    Ok(())
}

/// A change reported while the vault opens may postdate its first listing: the tree is read
/// again once it is open.
#[test]
fn a_change_while_the_vault_opens_reads_the_tree_again() -> TestResult {
    let dir = tempfile::tempdir().map_err(error)?;
    let vault = vault(dir.path())?;
    let mut shell = TestShell::new(config(dir.path())).deferring_jobs();
    shell.dispatch(Action::AppStarted);
    shell.complete_jobs();
    shell.dispatch(Action::VaultPicked {
        grant: vault.display().to_string(),
        name: "Fixture".to_owned(),
    });
    let session = session(&shell)?;
    let reads = |shell: &TestShell| {
        shell
            .pending_jobs()
            .iter()
            .filter(|job| matches!(job, Job::ReadTree { .. }))
            .count()
    };
    assert!(
        shell
            .pending_jobs()
            .iter()
            .any(|job| matches!(job, Job::OpenVault { .. }))
    );
    shell.send(Event::VaultChanged { session });
    assert_eq!(reads(&shell), 0);
    while shell
        .pending_jobs()
        .iter()
        .any(|job| matches!(job, Job::OpenVault { .. }))
    {
        assert!(shell.complete_job());
    }
    assert_eq!(reads(&shell), 1, "{:?}", shell.pending_jobs());
    shell.complete_jobs();
    assert_eq!(reads(&shell), 0);
    Ok(())
}

/// The view carries the current file and the session apart from the visible rows: a note under a
/// collapsed folder is still reported after a relaunch, and the legacy bridge's lookup by that
/// session finds nothing once another vault replaced it.
#[test]
fn the_view_reports_the_current_file_and_its_session() -> TestResult {
    let dir = tempfile::tempdir().map_err(error)?;
    let vault = vault(dir.path())?;
    let mut shell = open(dir.path(), &vault);
    shell.dispatch(Action::FileOpened {
        path: "formats/Markdown.md".to_owned(),
    });
    if shell
        .state()
        .vault
        .as_ref()
        .is_some_and(|vault| vault.expanded.contains("formats"))
    {
        shell.dispatch(Action::FolderToggled {
            path: "formats".to_owned(),
        });
    }
    shell.dispatch(Action::AppPaused);
    drop(shell);
    let mut again = TestShell::new(config(dir.path()));
    again.dispatch(Action::AppStarted);
    let update = again.snapshot();
    let view = update.shell.ok_or("no shell")?;
    let sidebar = update.sidebar.ok_or("no sidebar")?;
    assert!(sidebar.rows.iter().all(|row| !row.selected));
    assert!(
        sidebar
            .rows
            .iter()
            .all(|row| row.path != "formats/Markdown.md")
    );
    let document = update.document.ok_or("no document")?;
    assert_eq!(document.path.as_deref(), Some("formats/Markdown.md"));
    let generation = view.vault_session.ok_or("no session")?;
    assert_eq!(Some(generation), session(&again).ok());
    let slot = &again.context().session;
    assert!(datalith_native_core::vault::current(slot, generation).is_some());

    let other = dir.path().join("Other");
    datalith_vault::testing::copy_parity_vault(&other).map_err(error)?;
    again.dispatch(Action::VaultPicked {
        grant: other.canonicalize().map_err(error)?.display().to_string(),
        name: "Other".to_owned(),
    });
    let now = again
        .snapshot()
        .shell
        .and_then(|view| view.vault_session)
        .ok_or("no session")?;
    assert_ne!(now, generation);
    let slot = &again.context().session;
    assert!(datalith_native_core::vault::current(slot, generation).is_none());
    assert!(datalith_native_core::vault::current(slot, now).is_some());
    Ok(())
}
