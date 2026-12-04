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
    Action, AppConfig, CommandId, DocumentBody, EditorInput, Effect, LayoutClass, LinkVault,
    PlatformKind, SheetView, TextRange, ToastKind,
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
    // Pressed while a file sheet shows: the sheet goes first, so the picker can present (S1
    // review: the iOS picker waited for a dismissal nobody asked for).
    shell.dispatch(Action::RowLongPressed {
        path: "Basics.md".to_owned(),
    });
    assert!(shell.state().sheet.is_some());
    shell.effects.clear();
    shell.dispatch(Action::ToastAction { id: toast.id });
    assert_eq!(shell.effects, [Effect::PickFolder]);
    assert!(shell.state().sheet.is_none());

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

/// Bug 4 (spec §5.12): a new note opens in editing, keyboard up; a new todo list, base or folder
/// does not.
#[test]
fn a_new_note_asks_for_the_editor_once() -> TestResult {
    let dir = tempfile::tempdir().map_err(error)?;
    let fixture = vault(dir.path(), "Fixture")?;
    let mut shell = started(dir.path());
    pick(&mut shell, &fixture, "Fixture");
    shell.dispatch(Action::Command {
        id: CommandId::FileNewNote,
    });
    shell.dispatch(Action::SheetSubmit {
        text: "Fresh".to_owned(),
    });
    let document = shell.snapshot().document.ok_or("no document")?;
    assert_eq!(document.path.as_deref(), Some("Fresh.md"));
    assert!(
        matches!(
            document.body,
            DocumentBody::NoteEditing { ref editor } if editor.focus && editor.text.is_empty()
        ),
        "{:?}",
        document.body
    );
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
    let document = shell.snapshot().document.ok_or("no document")?;
    assert!(
        matches!(document.body, DocumentBody::Todo { ref todo } if todo.rows.is_empty() && todo.can_add),
        "{:?}",
        document.body
    );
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
            "file.share",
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

    // Read-only: only Share and the copy remain, and no write runs.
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
        ["file.share", "file.copy_path"]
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

fn visit(shell: &TestShell) -> u64 {
    shell.snapshot().document.map_or(0, |view| view.visit)
}

fn toasts_say(shell: &TestShell, text: &str) -> bool {
    toast_texts(shell).iter().any(|toast| toast == text)
}

/// Opens `path` and puts it in editing, keyboard up, as Edit does.
fn edit_note(shell: &mut TestShell, path: &str) {
    shell.dispatch(Action::FileOpened {
        path: path.to_owned(),
    });
    shell.dispatch(Action::Command {
        id: CommandId::NoteEdit,
    });
}

/// The user types: the widget reports its whole text, the caret at the end.
fn type_text(shell: &mut TestShell, text: &str) {
    let end = u32::try_from(text.encode_utf16().count()).unwrap_or(u32::MAX);
    shell.edit(|session| {
        session.text_changed(EditorInput {
            text: text.to_owned(),
            selection: TextRange::caret(end),
            composing: false,
            platform_undo: None,
            paste: false,
        });
    });
}

/// Makes `file` read-only, or writable again: a save to it fails while it is read-only.
fn read_only(file: &Path, locked: bool) -> TestResult {
    use std::os::unix::fs::PermissionsExt as _;
    let mode = if locked { 0o444 } else { 0o644 };
    std::fs::set_permissions(file, std::fs::Permissions::from_mode(mode)).map_err(error)
}

fn saves(shell: &TestShell) -> usize {
    shell
        .jobs
        .iter()
        .filter(|job| matches!(job, Job::SaveNote { .. }))
        .count()
}

/// Second review, bug 1 (blocker), now with the core's own save (S3C): leaving a vault while the
/// note in editing holds unsaved text saves it first; a failed save keeps the vault, and with it
/// the text. Every way out of the vault waits: a recent row, a pick, the documentation, a link
/// into another vault, removing the open vault.
#[test]
fn leaving_the_vault_waits_for_unsaved_text() -> TestResult {
    let _documentation = documentation_lock();
    let dir = tempfile::tempdir().map_err(error)?;
    let a = vault(dir.path(), "A")?;
    let b = vault(dir.path(), "B")?;
    let mut shell = started(dir.path());
    pick(&mut shell, &b, "B");
    pick(&mut shell, &a, "A");
    let first = session(&shell).ok_or("A has no session")?;
    edit_note(&mut shell, "Search.md");
    type_text(&mut shell, "Unsaved words");
    // The file refuses the write: every save fails.
    read_only(&a.join("Search.md"), true)?;
    let leaving = [
        Action::VaultSelected { grant: grant(&b) },
        Action::VaultPicked {
            grant: grant(&b),
            name: "B".to_owned(),
        },
        Action::Command {
            id: CommandId::VaultOpenDocumentation,
        },
        Action::OpenLink {
            vault: LinkVault::Documentation,
            path: "Welcome.md".to_owned(),
        },
        Action::VaultRowCommand {
            grant: grant(&a),
            id: CommandId::VaultRemove,
        },
    ];
    for action in leaving {
        shell.dispatch(Action::Command {
            id: CommandId::VaultSwitch,
        });
        let before = saves(&shell);
        shell.dispatch(action.clone());
        assert_eq!(saves(&shell), before + 1, "{action:?} did not save first");
        // The save failed: A stays open, with its text; the switcher goes and a toast says why.
        assert_eq!(session(&shell), Some(first), "{action:?} left A unsaved");
        assert_eq!(sheet(&shell), None);
        assert!(toasts_say(
            &shell,
            "Your changes couldn't be saved, so A stays open"
        ));
        assert_eq!(target(&shell), Some(VaultRef::Folder { grant: grant(&a) }));
        assert_eq!(
            shell.editor().map(|session| session.text()).as_deref(),
            Some("Unsaved words")
        );
    }
    // Saved: the switch goes on, and the file holds the text.
    read_only(&a.join("Search.md"), false)?;
    shell.dispatch(Action::VaultSelected { grant: grant(&b) });
    assert_eq!(target(&shell), Some(VaultRef::Folder { grant: grant(&b) }));
    assert_eq!(
        std::fs::read_to_string(a.join("Search.md")).map_err(error)?,
        "Unsaved words"
    );
    assert!(shell.editor().is_none());
    // With nothing unsaved, the switch is immediate and nothing is saved.
    let before = saves(&shell);
    shell.dispatch(Action::VaultSelected { grant: grant(&a) });
    assert_eq!(saves(&shell), before);
    assert_eq!(target(&shell), Some(VaultRef::Folder { grant: grant(&a) }));
    // Unsaved text does not hold what keeps the document; another file waits for the save too.
    edit_note(&mut shell, "Search.md");
    type_text(&mut shell, "More words");
    let before = saves(&shell);
    shell.dispatch(Action::FolderToggled {
        path: "formats".to_owned(),
    });
    assert_eq!(saves(&shell), before);
    shell.dispatch(Action::FileOpened {
        path: "Basics.md".to_owned(),
    });
    assert_eq!(saves(&shell), before + 1);
    assert_eq!(current(&shell).as_deref(), Some("Basics.md"));
    assert_eq!(
        std::fs::read_to_string(a.join("Search.md")).map_err(error)?,
        "More words"
    );
    Ok(())
}

/// Second review, bug 2: a tapped row is shown again, in a new visit, even when it is the current
/// file already; an incoming link's file is a new visit too. A plain file is never shown.
#[test]
fn a_tapped_row_is_shown_again_even_when_current() -> TestResult {
    let dir = tempfile::tempdir().map_err(error)?;
    let fixture = vault(dir.path(), "Fixture")?;
    std::fs::write(fixture.join("notes.txt"), "plain").map_err(error)?;
    let mut shell = started(dir.path());
    pick(&mut shell, &fixture, "Fixture");
    shell.dispatch(Action::FileOpened {
        path: "Basics.md".to_owned(),
    });
    let first = visit(&shell);
    assert_ne!(first, 0);
    shell.dispatch(Action::FileOpened {
        path: "Basics.md".to_owned(),
    });
    assert!(visit(&shell) > first);
    assert_eq!(current(&shell).as_deref(), Some("Basics.md"));
    // A plain file gives its sheet and is not shown.
    let before = visit(&shell);
    shell.dispatch(Action::FileOpened {
        path: "notes.txt".to_owned(),
    });
    assert_eq!(visit(&shell), before);
    assert_eq!(current(&shell).as_deref(), Some("Basics.md"));
    // A link's file is a new visit.
    shell.dispatch(Action::OpenLink {
        vault: LinkVault::Folder {
            grant: grant(&fixture),
            name: "Fixture".to_owned(),
        },
        path: "Search.md".to_owned(),
    });
    assert!(visit(&shell) > before);
    assert_eq!(current(&shell).as_deref(), Some("Search.md"));
    Ok(())
}

/// Second review, bug 3: Share… is back in a file's action sheet, above Copy vault-relative path,
/// read-only vaults included, and on a kanban card's file actions; it asks for the system share
/// sheet with the pressed row's file. A folder has none.
#[test]
fn share_sends_the_pressed_file_to_the_share_sheet() -> TestResult {
    let dir = tempfile::tempdir().map_err(error)?;
    let fixture = vault(dir.path(), "Fixture")?;
    let mut shell = started(dir.path());
    pick(&mut shell, &fixture, "Fixture");
    shell.dispatch(Action::FileOpened {
        path: "Search.md".to_owned(),
    });
    shell.dispatch(Action::RowLongPressed {
        path: "Basics.md".to_owned(),
    });
    let Some(SheetView::Actions { actions, .. }) = sheet(&shell) else {
        return Err("no file actions".to_owned());
    };
    let keys: Vec<&str> = actions.items.iter().map(|item| item.key.as_str()).collect();
    assert_eq!(
        keys,
        [
            "file.rename",
            "file.move",
            "file.duplicate",
            "file.share",
            "file.copy_path",
            "file.delete"
        ]
    );
    assert_eq!(
        actions.items.get(3).map(|item| item.label.as_str()),
        Some("Share…")
    );
    shell.effects.clear();
    shell.dispatch(Action::Command {
        id: CommandId::FileShare,
    });
    assert_eq!(
        shell.effects,
        [Effect::Share {
            title: "Basics.md".to_owned(),
            text: String::new(),
            file: Some("Basics.md".to_owned()),
        }]
    );
    assert_eq!(sheet(&shell), None);
    // A folder's sheet has no Share, and a folder is never shared.
    shell.dispatch(Action::RowLongPressed {
        path: "formats".to_owned(),
    });
    let Some(SheetView::Actions { actions, .. }) = sheet(&shell) else {
        return Err("no folder actions".to_owned());
    };
    assert!(actions.items.iter().all(|item| item.key != "file.share"));
    shell.effects.clear();
    shell.dispatch(Action::Command {
        id: CommandId::FileShare,
    });
    shell.dispatch(Action::SheetDismissed);
    shell.dispatch(Action::RowCommand {
        path: "formats".to_owned(),
        id: CommandId::FileShare,
    });
    assert!(shell.effects.is_empty(), "{:?}", shell.effects);
    // A kanban card's file actions carry it, for the card's file.
    let sidebar = shell.snapshot().sidebar.ok_or("no sidebar")?;
    assert!(
        sidebar
            .file_actions
            .items
            .iter()
            .any(|item| item.key == "file.share")
    );
    shell.dispatch(Action::RowCommand {
        path: "Basics.md".to_owned(),
        id: CommandId::FileShare,
    });
    assert!(matches!(
        shell.effects.as_slice(),
        [Effect::Share { file: Some(file), .. }] if file == "Basics.md"
    ));
    Ok(())
}

/// Second review, item 6: the share-in surfaces' Cancel is the core's word.
#[test]
fn the_clipper_cancel_is_the_cores_word() {
    assert_eq!(
        datalith_native_core::clip::clip_view("en", "", "").cancel,
        "Cancel"
    );
    assert_eq!(
        datalith_native_core::clip::clip_view("fr-FR", "", "").cancel,
        "Cancel"
    );
}
