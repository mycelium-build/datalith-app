//! Journeys the S1 review walked on both apps and found broken (architecture §9.1, §11; spec
//! §5.12): an Undo that outlived its vault, history that lost a renamed file, links whose recovery
//! went nowhere, a new note that did not open in editing, a kanban card without its file actions,
//! the documentation's first page, a remembered file that vanished, a deep file whose folders
//! stayed shut and a folder that came back as a second recent vault. Each rule is the core's, so
//! both shells get it from one place.
#![allow(clippy::panic_in_result_fn, reason = "a test fails by asserting")]

use std::path::{Path, PathBuf};

use datalith_native_core::files::Sheet;
use datalith_native_core::testing::TestShell;
use datalith_native_core::update::{Event, Job};
use datalith_native_core::vault::VaultRef;
use datalith_native_core::{
    Action, AppConfig, CommandId, Effect, LayoutClass, LinkVault, PlatformKind, SheetView,
    ToastKind,
};

type TestResult = Result<(), String>;

static DOCUMENTATION: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// The documentation's index is shared by every test of the binary: one opens it at a time.
fn documentation_lock() -> std::sync::MutexGuard<'static, ()> {
    DOCUMENTATION
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn error(error: impl std::fmt::Display) -> String {
    error.to_string()
}

fn config(dir: &Path) -> AppConfig {
    AppConfig {
        data_dir: dir.join("data").display().to_string(),
        cache_dir: dir.join("cache").display().to_string(),
        platform: PlatformKind::Android,
        layout: LayoutClass::Compact,
        system_dark: false,
        locale: "en".to_owned(),
    }
}

/// The parity fixture vault copied to `dir/<name>`.
fn vault(dir: &Path, name: &str) -> Result<PathBuf, String> {
    let vault = dir.join(name);
    datalith_vault::testing::copy_parity_vault(&vault).map_err(error)?;
    vault.canonicalize().map_err(error)
}

fn grant(path: &Path) -> String {
    path.display().to_string()
}

fn started(dir: &Path) -> TestShell {
    let mut shell = TestShell::new(config(dir));
    shell.dispatch(Action::AppStarted);
    shell
}

fn pick(shell: &mut TestShell, vault: &Path, name: &str) {
    shell.dispatch(Action::VaultPicked {
        grant: grant(vault),
        name: name.to_owned(),
    });
}

fn current(shell: &TestShell) -> Option<String> {
    shell
        .state()
        .vault
        .as_ref()
        .and_then(|vault| vault.current.clone())
}

fn target(shell: &TestShell) -> Option<VaultRef> {
    shell
        .state()
        .vault
        .as_ref()
        .map(|vault| vault.target.clone())
}

fn session(shell: &TestShell) -> Option<u64> {
    shell.snapshot().shell.and_then(|view| view.vault_session)
}

fn toast_texts(shell: &TestShell) -> Vec<String> {
    shell
        .state()
        .toasts
        .iter()
        .map(|toast| toast.text.clone())
        .collect()
}

fn sheet(shell: &TestShell) -> Option<SheetView> {
    shell.snapshot().shell.and_then(|view| view.sheet)
}

/// Bug 1 (blocker): a legacy screen's Undo, bound to its vault session, ends when another vault
/// opens, and one sent for a session that is not the open one never shows.
#[test]
fn a_legacy_undo_dies_with_its_vault() -> TestResult {
    let dir = tempfile::tempdir().map_err(error)?;
    let a = vault(dir.path(), "A")?;
    let b = vault(dir.path(), "B")?;
    let mut shell = started(dir.path());
    pick(&mut shell, &a, "A");
    let first = session(&shell).ok_or("A has no session")?;
    let undo = 1_u64 << 53;
    shell.send(Event::LegacyToast {
        id: undo,
        kind: ToastKind::Info,
        text: "Task deleted".to_owned(),
        action: Some("Undo".to_owned()),
        session: Some(first),
    });
    assert_eq!(toast_texts(&shell), ["Task deleted"]);
    pick(&mut shell, &b, "B");
    assert!(
        toast_texts(&shell).is_empty(),
        "the Undo of A's todo outlived A"
    );
    // A toast for A arriving after the switch (the write raced it) is dropped too.
    shell.send(Event::LegacyToast {
        id: undo + 1,
        kind: ToastKind::Info,
        text: "Task deleted".to_owned(),
        action: Some("Undo".to_owned()),
        session: Some(first),
    });
    assert_eq!(toast_texts(&shell), Vec::<String>::new());
    // A toast that acts on no vault stays across a switch.
    shell.send(Event::LegacyToast {
        id: undo + 2,
        kind: ToastKind::Error,
        text: "Theme imported".to_owned(),
        action: None,
        session: None,
    });
    pick(&mut shell, &a, "A");
    assert_eq!(toast_texts(&shell), ["Theme imported"]);
    Ok(())
}

/// Bug 2: a rename or a move tells the legacy history where the item went, a folder's descendants
/// included (they follow `from/` → `to/`), and a delete that it is gone; before the update shows it.
#[test]
fn renames_moves_and_deletes_reach_the_history() -> TestResult {
    let dir = tempfile::tempdir().map_err(error)?;
    let fixture = vault(dir.path(), "Fixture")?;
    let mut shell = started(dir.path());
    pick(&mut shell, &fixture, "Fixture");
    shell.effects.clear();
    shell.dispatch(Action::RowLongPressed {
        path: "Basics.md".to_owned(),
    });
    shell.dispatch(Action::Command {
        id: CommandId::FileRename,
    });
    shell.dispatch(Action::SheetSubmit {
        text: "Renamed.md".to_owned(),
    });
    assert!(shell.effects.contains(&Effect::PathChanged {
        from: "Basics.md".to_owned(),
        to: Some("Renamed.md".to_owned()),
    }));
    shell.effects.clear();
    shell.dispatch(Action::RowDropped {
        path: "formats".to_owned(),
        folder: "examples".to_owned(),
    });
    assert!(shell.effects.contains(&Effect::PathChanged {
        from: "formats".to_owned(),
        to: Some("examples/formats".to_owned()),
    }));
    shell.effects.clear();
    shell.dispatch(Action::RowLongPressed {
        path: "Search.md".to_owned(),
    });
    shell.dispatch(Action::Command {
        id: CommandId::FileDelete,
    });
    assert!(shell.effects.contains(&Effect::PathChanged {
        from: "Search.md".to_owned(),
        to: None,
    }));
    Ok(())
}

/// Bug 3: a link to a vault that is not on the device gives a toast whose action asks for the
/// folder, from any screen; a link into the documentation opens it, with a vault open or at the
/// first run, even before the preferences are read.
#[test]
fn links_open_from_anywhere_and_recover() -> TestResult {
    let _documentation = documentation_lock();
    let dir = tempfile::tempdir().map_err(error)?;
    let fixture = vault(dir.path(), "Fixture")?;
    let mut shell = started(dir.path());
    pick(&mut shell, &fixture, "Fixture");
    shell.dispatch(Action::OpenLink {
        vault: LinkVault::Named {
            name: "Elsewhere".to_owned(),
        },
        path: "Notes.md".to_owned(),
    });
    let toast = shell.state().toasts.last().cloned().ok_or("no toast")?;
    assert_eq!(toast.text, "Vault Elsewhere isn't open on this device");
    let view = shell
        .snapshot()
        .shell
        .and_then(|view| view.toasts.last().cloned())
        .ok_or("no toast view")?;
    assert_eq!(view.action.as_deref(), Some("Open folder…"));
    shell.effects.clear();
    shell.dispatch(Action::ToastAction { id: toast.id });
    assert_eq!(shell.effects, [Effect::PickFolder]);
    assert_eq!(shell.state().toasts.len(), 0);

    // A file in no vault the app knows: the same recovery.
    shell.dispatch(Action::OpenLink {
        vault: LinkVault::Unresolved,
        path: String::new(),
    });
    let toast = shell.state().toasts.last().cloned().ok_or("no toast")?;
    shell.effects.clear();
    shell.dispatch(Action::ToastAction { id: toast.id });
    assert_eq!(shell.effects, [Effect::PickFolder]);

    // The documentation by its name, with a folder open: it opens on the link's file.
    shell.dispatch(Action::OpenLink {
        vault: LinkVault::Named {
            name: "Datalith Documentation".to_owned(),
        },
        path: "formats/Markdown.md".to_owned(),
    });
    assert_eq!(target(&shell), Some(VaultRef::Documentation));
    assert_eq!(current(&shell).as_deref(), Some("formats/Markdown.md"));
    // A file that is not there says so.
    shell.dispatch(Action::OpenLink {
        vault: LinkVault::Documentation,
        path: "Missing.md".to_owned(),
    });
    assert_eq!(
        toast_texts(&shell).last().map(String::as_str),
        Some("Missing.md not found in Datalith Documentation")
    );
    // Back to the folder by its grant.
    shell.dispatch(Action::OpenLink {
        vault: LinkVault::Folder {
            grant: grant(&fixture),
            name: "Fixture".to_owned(),
        },
        path: "Basics.md".to_owned(),
    });
    assert_eq!(
        target(&shell),
        Some(VaultRef::Folder {
            grant: grant(&fixture)
        })
    );
    assert_eq!(current(&shell).as_deref(), Some("Basics.md"));

    // The first run, the link arriving before the preferences are read.
    let first = tempfile::tempdir().map_err(error)?;
    let mut shell = TestShell::new(config(first.path())).deferring_jobs();
    shell.dispatch(Action::AppStarted);
    shell.dispatch(Action::OpenLink {
        vault: LinkVault::Documentation,
        path: "Basics.md".to_owned(),
    });
    shell.complete_jobs();
    assert_eq!(target(&shell), Some(VaultRef::Documentation));
    assert_eq!(current(&shell).as_deref(), Some("Basics.md"));
    Ok(())
}

/// Bug 4 (spec §5.12): a new note opens in editing, once; a new todo list, base or folder does not.
#[test]
fn a_new_note_asks_for_the_editor_once() -> TestResult {
    let dir = tempfile::tempdir().map_err(error)?;
    let fixture = vault(dir.path(), "Fixture")?;
    let mut shell = started(dir.path());
    pick(&mut shell, &fixture, "Fixture");
    let requests = |shell: &TestShell| shell.snapshot().shell.map(|view| view.edit_requests);
    let before = requests(&shell);
    shell.dispatch(Action::Command {
        id: CommandId::FileNewNote,
    });
    shell.dispatch(Action::SheetSubmit {
        text: "Fresh".to_owned(),
    });
    let view = shell.snapshot().shell.ok_or("no shell")?;
    assert_eq!(view.current_file.as_deref(), Some("Fresh.md"));
    assert_eq!(Some(view.edit_requests), before.map(|n| n + 1));
    shell.dispatch(Action::CommandLongPressed {
        id: CommandId::FileNewNote,
    });
    shell.dispatch(Action::Command {
        id: CommandId::FileNewTodo,
    });
    shell.dispatch(Action::SheetSubmit {
        text: "Chores".to_owned(),
    });
    assert_eq!(current(&shell).as_deref(), Some("Chores.todotxt"));
    assert_eq!(requests(&shell), Some(view.edit_requests));
    Ok(())
}

/// Bug 5: a file shown outside the tree (a kanban card) gets the file's own actions, filtered as
/// its sheet is, and each acts on that file.
#[test]
fn a_card_gets_its_file_actions() -> TestResult {
    let _documentation = documentation_lock();
    let dir = tempfile::tempdir().map_err(error)?;
    let fixture = vault(dir.path(), "Fixture")?;
    let mut shell = started(dir.path());
    pick(&mut shell, &fixture, "Fixture");
    let card = "examples/bases/notes";
    let card = shell
        .state()
        .vault
        .as_ref()
        .and_then(|vault| {
            vault
                .entries
                .iter()
                .find(|entry| entry.path.starts_with(card) && !entry.is_folder())
        })
        .map(|entry| entry.path.clone())
        .ok_or("no card file")?;
    let actions = shell.snapshot().sidebar.ok_or("no sidebar")?.file_actions;
    assert_eq!(
        actions
            .items
            .iter()
            .map(|item| item.key.as_str())
            .collect::<Vec<_>>(),
        [
            "file.rename",
            "file.move",
            "file.duplicate",
            "file.copy_path",
            "file.delete"
        ]
    );
    shell.dispatch(Action::RowCommand {
        path: card.clone(),
        id: CommandId::FileRename,
    });
    let Some(SheetView::Name { text, .. }) = sheet(&shell) else {
        return Err("no rename sheet".to_owned());
    };
    assert_eq!(Some(text.as_str()), card.rsplit('/').next());
    shell.dispatch(Action::SheetDismissed);
    shell.dispatch(Action::RowCommand {
        path: card.clone(),
        id: CommandId::FileCopyPath,
    });
    assert!(
        shell
            .effects
            .contains(&Effect::CopyText { text: card.clone() })
    );
    // A command the file's sheet does not hold changes nothing.
    shell.dispatch(Action::RowCommand {
        path: card.clone(),
        id: CommandId::FileNewFolder,
    });
    assert_eq!(shell.state().sheet, None);
    shell.dispatch(Action::RowCommand {
        path: card.clone(),
        id: CommandId::FileDelete,
    });
    assert!(!fixture.join(&card).exists());

    // Read-only: only the copy remains, and no write runs.
    shell.dispatch(Action::Command {
        id: CommandId::VaultSwitch,
    });
    shell.dispatch(Action::Command {
        id: CommandId::VaultOpenDocumentation,
    });
    let actions = shell.snapshot().sidebar.ok_or("no sidebar")?.file_actions;
    assert_eq!(
        actions
            .items
            .iter()
            .map(|item| item.key.as_str())
            .collect::<Vec<_>>(),
        ["file.copy_path"]
    );
    shell.jobs.clear();
    for id in [
        CommandId::FileRename,
        CommandId::FileDuplicate,
        CommandId::FileDelete,
    ] {
        shell.dispatch(Action::RowCommand {
            path: "Basics.md".to_owned(),
            id,
        });
    }
    assert!(!shell.jobs.iter().any(|job| matches!(job, Job::File { .. })));
    assert_eq!(shell.state().sheet, None);
    Ok(())
}

/// Nit 6: the documentation, chosen with no remembered page, opens on Welcome.md.
#[test]
fn the_documentation_opens_on_welcome() -> TestResult {
    let _documentation = documentation_lock();
    let dir = tempfile::tempdir().map_err(error)?;
    let mut shell = started(dir.path());
    let fixture = vault(dir.path(), "Fixture")?;
    pick(&mut shell, &fixture, "Fixture");
    shell.dispatch(Action::Command {
        id: CommandId::VaultSwitch,
    });
    shell.dispatch(Action::Command {
        id: CommandId::VaultOpenDocumentation,
    });
    assert_eq!(target(&shell), Some(VaultRef::Documentation));
    assert_eq!(current(&shell).as_deref(), Some("Welcome.md"));
    Ok(())
}

/// Nit 7: a launch whose remembered file is gone says which file it was.
#[test]
fn a_vanished_file_is_named_at_launch() -> TestResult {
    let dir = tempfile::tempdir().map_err(error)?;
    let fixture = vault(dir.path(), "Fixture")?;
    let mut shell = started(dir.path());
    pick(&mut shell, &fixture, "Fixture");
    shell.dispatch(Action::FileOpened {
        path: "formats/Themes.md".to_owned(),
    });
    shell.dispatch(Action::AppPaused);
    drop(shell);
    std::fs::remove_file(fixture.join("formats/Themes.md")).map_err(error)?;
    let shell = started(dir.path());
    assert_eq!(current(&shell), None);
    assert_eq!(toast_texts(&shell), ["Themes.md no longer exists"]);
    Ok(())
}

/// Difference 10: opening a file that sits in collapsed folders (a link, a search hit) expands
/// them, so its row shows selected.
#[test]
fn a_deep_file_shows_its_row() -> TestResult {
    let dir = tempfile::tempdir().map_err(error)?;
    let fixture = vault(dir.path(), "Fixture")?;
    let mut shell = started(dir.path());
    pick(&mut shell, &fixture, "Fixture");
    shell.dispatch(Action::FileOpened {
        path: "formats/bases/Table.md".to_owned(),
    });
    let rows = shell.snapshot().sidebar.ok_or("no sidebar")?.rows;
    let row = rows
        .iter()
        .find(|row| row.path == "formats/bases/Table.md")
        .ok_or("the deep file's row is hidden")?;
    assert!(row.selected);
    Ok(())
}

/// Difference 11: each long press has a name for `VoiceOver` and `TalkBack`.
#[test]
fn long_presses_are_named() -> TestResult {
    let dir = tempfile::tempdir().map_err(error)?;
    let fixture = vault(dir.path(), "Fixture")?;
    let mut shell = started(dir.path());
    pick(&mut shell, &fixture, "Fixture");
    let sidebar = shell.snapshot().sidebar.ok_or("no sidebar")?;
    assert_eq!(sidebar.row_long_press, "Actions");
    let named: Vec<(&str, &str)> = sidebar
        .toolbar
        .items
        .iter()
        .filter_map(|item| Some((item.key.as_str(), item.long_press.as_deref()?)))
        .collect();
    assert_eq!(named, [("file.new_note", "Other new items")]);
    Ok(())
}

/// Difference 13: a folder deleted and made again comes back under a new grant; picked again, it
/// is one recent vault, not two.
#[test]
fn one_folder_is_one_recent_vault() -> TestResult {
    let dir = tempfile::tempdir().map_err(error)?;
    let fixture = vault(dir.path(), "Fixture")?;
    let other = vault(dir.path(), "Other")?;
    // A second grant of the same folder: a link to it, as a new bookmark is to the folder made
    // again.
    let again = dir.path().join("Again");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&fixture, &again).map_err(error)?;
    #[cfg(not(unix))]
    return Ok(());
    let mut shell = started(dir.path());
    pick(&mut shell, &fixture, "Fixture");
    pick(&mut shell, &other, "Other");
    shell.dispatch(Action::VaultPicked {
        grant: grant(&again),
        name: "Fixture".to_owned(),
    });
    let recents: Vec<String> = shell
        .state()
        .prefs
        .as_ref()
        .ok_or("no prefs")?
        .recent_vaults
        .iter()
        .map(|recent| recent.grant.clone())
        .collect();
    assert_eq!(recents, [grant(&again), grant(&other)]);
    shell.dispatch(Action::Command {
        id: CommandId::VaultSwitch,
    });
    let Some(SheetView::Vaults { rows, .. }) = sheet(&shell) else {
        return Err("no switcher".to_owned());
    };
    assert_eq!(rows.len(), 2);
    assert!(matches!(shell.state().sheet, Some(Sheet::Vaults)));
    Ok(())
}
