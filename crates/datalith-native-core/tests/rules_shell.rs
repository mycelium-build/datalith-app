//! Screen-state rules of S1C (architecture §7.4, mechanism 3), on the `TestShell` and the parity
//! fixture vault (`docs/vault` with `fixtures/parity/vault-extra`): vault session, sidebar, file
//! actions, sheets, toasts, system Back and the gesture gates.
//!
//! Sources: spec §5.1, §5.9, §5.12 (native-android/spec.md); iOS §4.1, §4.11
//! (native-ios-design.md); handbook "Navigation and gestures", "Android system Back order";
//! architecture §11.
#![allow(clippy::panic_in_result_fn, reason = "a test fails by asserting")]

use std::path::{Path, PathBuf};
use std::time::Duration;

use datalith_native_core::files::Sheet;
use datalith_native_core::testing::TestShell;
use datalith_native_core::toasts::{TOAST_ACTION, TOAST_TIMED};
use datalith_native_core::update::{Event, Job, TimerId};
use datalith_native_core::vault::{FileOp, VaultRef};
use datalith_native_core::{
    Action, AppConfig, CommandId, Effect, IconId, Item, LayoutClass, PlatformKind, SheetView,
    ShellRoute, SidebarView, ToastKind, Update,
};

type TestResult = Result<(), String>;

struct Fixture {
    _dir: tempfile::TempDir,
    vault: PathBuf,
    shell: TestShell,
}

/// The tests that open the embedded documentation run one at a time. `datalith-vault`'s test
/// environment keys the documentation's cache by thread name, which the catalogs' background
/// threads of parallel tests share; the app has one cache folder and one session at a time.
static DOCUMENTATION: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn documentation_lock() -> std::sync::MutexGuard<'static, ()> {
    DOCUMENTATION
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn config(dir: &Path, platform: PlatformKind) -> AppConfig {
    AppConfig {
        data_dir: dir.join("data").display().to_string(),
        cache_dir: dir.join("cache").display().to_string(),
        platform,
        layout: LayoutClass::Compact,
        system_dark: false,
        locale: "en".to_owned(),
    }
}

/// The app started on `platform` with the parity fixture vault picked.
fn fixture(platform: PlatformKind) -> Result<Fixture, String> {
    let dir = tempfile::tempdir().map_err(|error| error.to_string())?;
    let vault = dir.path().join("Fixture");
    datalith_vault::testing::copy_parity_vault(&vault).map_err(|error| error.to_string())?;
    let vault = vault.canonicalize().map_err(|error| error.to_string())?;
    let mut shell = TestShell::new(config(dir.path(), platform));
    shell.dispatch(Action::AppStarted);
    shell.dispatch(Action::VaultPicked {
        grant: vault.display().to_string(),
        name: "Fixture".to_owned(),
    });
    Ok(Fixture {
        _dir: dir,
        vault,
        shell,
    })
}

/// The app started on a folder, then switched to the read-only documentation (the vault switcher
/// offers it; the first-run screen does not).
fn documentation(platform: PlatformKind) -> Result<(tempfile::TempDir, TestShell), String> {
    let dir = tempfile::tempdir().map_err(|error| error.to_string())?;
    let folder = dir.path().join("Folder");
    std::fs::create_dir(&folder).map_err(|error| error.to_string())?;
    let folder = folder.canonicalize().map_err(|error| error.to_string())?;
    let mut shell = TestShell::new(config(dir.path(), platform));
    shell.dispatch(Action::AppStarted);
    shell.dispatch(Action::VaultPicked {
        grant: folder.display().to_string(),
        name: "Folder".to_owned(),
    });
    shell.dispatch(Action::Command {
        id: CommandId::VaultSwitch,
    });
    shell.dispatch(Action::Command {
        id: CommandId::VaultOpenDocumentation,
    });
    Ok((dir, shell))
}

fn view(shell: &TestShell) -> Update {
    shell.snapshot()
}

fn sidebar(shell: &TestShell) -> Result<SidebarView, String> {
    view(shell).sidebar.ok_or_else(|| "no sidebar".to_owned())
}

fn sheet(shell: &TestShell) -> Option<SheetView> {
    view(shell).shell.and_then(|shell| shell.sheet)
}

fn toolbar(shell: &TestShell) -> Result<Vec<Item>, String> {
    Ok(sidebar(shell)?.toolbar.items)
}

fn keys(items: &[Item]) -> Vec<&str> {
    items.iter().map(|item| item.key.as_str()).collect()
}

fn enabled(items: &[Item]) -> Vec<(&str, bool)> {
    items
        .iter()
        .map(|item| (item.key.as_str(), item.enabled))
        .collect()
}

fn sheet_keys(shell: &TestShell) -> Vec<String> {
    match sheet(shell) {
        Some(SheetView::Actions { actions, .. } | SheetView::Vaults { actions, .. }) => {
            actions.items.iter().map(|item| item.key.clone()).collect()
        }
        _ => Vec::new(),
    }
}

fn command(shell: &mut TestShell, id: CommandId) {
    shell.dispatch(Action::Command { id });
}

fn current(shell: &TestShell) -> Option<String> {
    shell
        .state()
        .vault
        .as_ref()
        .and_then(|vault| vault.current.clone())
}

fn toast_texts(shell: &TestShell) -> Vec<String> {
    view(shell)
        .shell
        .map_or_default(|shell| shell.toasts.into_iter().map(|toast| toast.text).collect())
}

fn read(path: &Path) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))
}

fn file_jobs(shell: &TestShell) -> Vec<&FileOp> {
    shell
        .jobs
        .iter()
        .filter_map(|job| match job {
            Job::File { op, .. } => Some(op),
            _ => None,
        })
        .collect()
}

/// spec §5.1, §5.12; iOS §4.1: default names, validation, collision error, open after create,
/// link rewrite summary, duplicate, move, delete and Undo on disk.
#[test]
#[expect(clippy::too_many_lines, reason = "one scenario on one vault, in order")]
fn file_action_rules() -> TestResult {
    let Fixture {
        _dir: _guard,
        vault,
        mut shell,
    } = fixture(PlatformKind::Android)?;
    assert_eq!(
        view(&shell).shell.map(|shell| shell.route),
        Some(ShellRoute::Vault)
    );
    assert_eq!(sidebar(&shell)?.vault_name, "Fixture");
    assert!(
        sidebar(&shell)?
            .rows
            .iter()
            .any(|row| row.path == "Welcome.md")
    );

    // New note from the toolbar, with no current file: at the root, "Untitled" selected.
    command(&mut shell, CommandId::FileNewNote);
    let Some(SheetView::Name {
        title,
        text,
        selection_start,
        selection_end,
        error,
    }) = sheet(&shell)
    else {
        return Err(format!("no name sheet: {:?}", sheet(&shell)));
    };
    assert_eq!(
        (
            title.as_str(),
            text.as_str(),
            selection_start,
            selection_end,
            error
        ),
        ("New note", "Untitled", 0, 8, None)
    );
    // Validation happens before any write, and the sheet stays.
    for (input, expected) in [
        ("  ", "Enter a name"),
        ("a/b", "Enter a valid name"),
        (".hidden", "Enter a valid name"),
    ] {
        shell.dispatch(Action::SheetSubmit {
            text: input.to_owned(),
        });
        let Some(SheetView::Name { error, .. }) = sheet(&shell) else {
            return Err(format!("{input:?} closed the sheet"));
        };
        assert_eq!(error.as_deref(), Some(expected), "{input:?}");
    }
    assert_eq!(file_jobs(&shell), Vec::<&FileOp>::new());
    // A collision is the sheet's error, never a numbered suffix.
    shell.dispatch(Action::SheetSubmit {
        text: "Welcome".to_owned(),
    });
    let Some(SheetView::Name { error, .. }) = sheet(&shell) else {
        return Err("the collision closed the sheet".to_owned());
    };
    assert_eq!(error.as_deref(), Some("That name is already in use"));
    // Return creates the note, closes the sheet and opens it.
    shell.dispatch(Action::SheetSubmit {
        text: "Ideas".to_owned(),
    });
    assert_eq!(sheet(&shell), None);
    assert_eq!(read(&vault.join("Ideas.md"))?, "");
    assert_eq!(current(&shell).as_deref(), Some("Ideas.md"));
    assert!(
        sidebar(&shell)?
            .rows
            .iter()
            .any(|row| row.path == "Ideas.md" && row.selected)
    );

    // New folder in a folder's sheet; its parent expands. Typing the extension is not doubled.
    shell.dispatch(Action::RowLongPressed {
        path: "formats".to_owned(),
    });
    command(&mut shell, CommandId::FileNewFolder);
    let Some(SheetView::Name { text, .. }) = sheet(&shell) else {
        return Err("no folder name sheet".to_owned());
    };
    assert_eq!(text, "New folder");
    shell.dispatch(Action::SheetSubmit {
        text: "Drafts".to_owned(),
    });
    assert!(vault.join("formats/Drafts").is_dir());
    assert!(
        shell
            .state()
            .vault
            .as_ref()
            .is_some_and(|v| v.expanded.contains("formats"))
    );
    shell.dispatch(Action::RowLongPressed {
        path: "formats/Drafts".to_owned(),
    });
    command(&mut shell, CommandId::FileNewBase);
    shell.dispatch(Action::SheetSubmit {
        text: "Board.base".to_owned(),
    });
    assert!(read(&vault.join("formats/Drafts/Board.base"))?.starts_with("views:"));
    assert_eq!(
        current(&shell).as_deref(),
        Some("formats/Drafts/Board.base")
    );

    // New note on the toolbar acts in the current file's folder.
    command(&mut shell, CommandId::FileNewNote);
    shell.dispatch(Action::SheetSubmit {
        text: "Here".to_owned(),
    });
    assert!(vault.join("formats/Drafts/Here.md").is_file());

    // Rename from the toolbar acts on the current file, the stem selected; links are rewritten.
    shell.dispatch(Action::FileOpened {
        path: "Basics.md".to_owned(),
    });
    assert!(read(&vault.join("Welcome.md"))?.contains("[[Basics"));
    command(&mut shell, CommandId::FileRename);
    let Some(SheetView::Name {
        title,
        text,
        selection_end,
        ..
    }) = sheet(&shell)
    else {
        return Err("no rename sheet".to_owned());
    };
    assert_eq!(
        (title.as_str(), text.as_str(), selection_end),
        ("Rename", "Basics.md", 6)
    );
    shell.dispatch(Action::SheetSubmit {
        text: "Fundamentals.md".to_owned(),
    });
    assert_eq!(sheet(&shell), None);
    assert!(vault.join("Fundamentals.md").is_file() && !vault.join("Basics.md").exists());
    assert!(read(&vault.join("Welcome.md"))?.contains("[[Fundamentals"));
    assert_eq!(current(&shell).as_deref(), Some("Fundamentals.md"));
    assert!(
        toast_texts(&shell)
            .iter()
            .any(|text| text.starts_with("Renamed · ") && text.ends_with(" links updated")),
        "{:?}",
        toast_texts(&shell)
    );

    // Duplicate is immediate, with the desktop's available-name rule.
    shell.dispatch(Action::RowLongPressed {
        path: "Fundamentals.md".to_owned(),
    });
    assert_eq!(
        sheet_keys(&shell),
        [
            "file.rename",
            "file.move",
            "file.duplicate",
            "file.share",
            "file.copy_path",
            "file.delete"
        ]
    );
    command(&mut shell, CommandId::FileDuplicate);
    assert_eq!(sheet(&shell), None);
    let copies: Vec<String> = sidebar(&shell)?
        .rows
        .iter()
        .filter(|row| row.depth == 0 && row.name.starts_with("Fundamentals"))
        .map(|row| row.name.clone())
        .collect();
    assert_eq!(copies, ["Fundamentals 1.md", "Fundamentals.md"]);
    assert_eq!(
        read(&vault.join("Fundamentals 1.md"))?,
        read(&vault.join("Fundamentals.md"))?
    );

    // Move to…: the root first, the item's own folder greyed; a tap moves and closes.
    shell.dispatch(Action::RowLongPressed {
        path: "Fundamentals.md".to_owned(),
    });
    command(&mut shell, CommandId::FileMove);
    let Some(SheetView::MoveTo { folders, path, .. }) = sheet(&shell) else {
        return Err("no move sheet".to_owned());
    };
    assert_eq!(path, "Fundamentals.md");
    assert_eq!(
        folders.first().map(|f| (f.path.as_str(), f.enabled)),
        Some(("", false))
    );
    assert!(folders.iter().any(|f| f.path == "formats" && f.enabled));
    shell.dispatch(Action::RowDropped {
        path: "Fundamentals.md".to_owned(),
        folder: "formats".to_owned(),
    });
    assert_eq!(sheet(&shell), None);
    assert!(vault.join("formats/Fundamentals.md").is_file());
    assert!(read(&vault.join("Welcome.md"))?.contains("Fundamentals"));
    assert_eq!(current(&shell).as_deref(), Some("formats/Fundamentals.md"));
    // A folder never moves into itself.
    let before = file_jobs(&shell).len();
    shell.dispatch(Action::RowDropped {
        path: "formats".to_owned(),
        folder: "formats/Drafts".to_owned(),
    });
    assert_eq!(file_jobs(&shell).len(), before);

    // Copy vault-relative path: the clipboard and a short toast without Undo.
    shell.dispatch(Action::RowLongPressed {
        path: "Welcome.md".to_owned(),
    });
    command(&mut shell, CommandId::FileCopyPath);
    assert_eq!(
        shell
            .effects
            .iter()
            .rev()
            .find(|e| matches!(e, Effect::CopyText { .. })),
        Some(&Effect::CopyText {
            text: "Welcome.md".to_owned()
        })
    );

    // Delete, with no confirmation, then Undo: the exact file comes back and is current again.
    let original = read(&vault.join("formats/Fundamentals.md"))?;
    shell.dispatch(Action::RowLongPressed {
        path: "formats/Fundamentals.md".to_owned(),
    });
    command(&mut shell, CommandId::FileDelete);
    assert!(!vault.join("formats/Fundamentals.md").exists());
    assert_eq!(current(&shell), None);
    let toast = view(&shell)
        .shell
        .and_then(|shell| shell.toasts.last().cloned())
        .ok_or("no delete toast")?;
    assert_eq!(toast.text, "Deleted Fundamentals.md");
    assert_eq!(toast.action.as_deref(), Some("Undo"));
    shell.dispatch(Action::ToastAction { id: toast.id });
    assert_eq!(read(&vault.join("formats/Fundamentals.md"))?, original);
    assert_eq!(current(&shell).as_deref(), Some("formats/Fundamentals.md"));
    Ok(())
}

/// `Item::long_press` (catalog `LONG_PRESSES`): shells attach a long press to New note on the
/// sidebar toolbar only, the one item whose long press the core acts on.
#[test]
fn long_press_only_where_the_core_acts() -> TestResult {
    let _documentation = documentation_lock();
    let Fixture {
        _dir: _guard,
        mut shell,
        ..
    } = fixture(PlatformKind::Ios)?;
    // Only New note takes a long press: the others mean nothing held, so shells attach none.
    assert_eq!(
        toolbar(&shell)?
            .iter()
            .map(|item| (item.key.as_str(), item.long_press.as_deref()))
            .collect::<Vec<_>>(),
        [
            ("file.new_note", Some("Other new items")),
            ("file.new_folder", None),
            ("file.rename", None),
            ("settings.open", None)
        ]
    );
    for id in [
        CommandId::FileNewFolder,
        CommandId::FileRename,
        CommandId::SettingsOpen,
    ] {
        shell.dispatch(Action::CommandLongPressed { id });
        assert_eq!(sheet(&shell), None, "{id:?} held");
    }
    shell.dispatch(Action::CommandLongPressed {
        id: CommandId::FileNewNote,
    });
    // In a sheet, New note's row is a plain row: no long press.
    let Some(SheetView::Actions { actions, .. }) = sheet(&shell) else {
        return Err("no new item sheet".to_owned());
    };
    assert!(actions.items.iter().all(|item| item.long_press.is_none()));
    Ok(())
}

/// spec §5.12; iOS §4.11: New note, New folder, Rename, Settings; Rename targets the current file
/// and is greyed without one; the write items are greyed (never hidden) when read-only; a long
/// press on New note offers New todo and New base.
#[test]
fn sidebar_toolbar_rules() -> TestResult {
    let _documentation = documentation_lock();
    let expected = [
        "file.new_note",
        "file.new_folder",
        "file.rename",
        "settings.open",
    ];
    let Fixture {
        _dir: _guard,
        mut shell,
        ..
    } = fixture(PlatformKind::Ios)?;
    let items = toolbar(&shell)?;
    assert_eq!(keys(&items), expected);
    assert_eq!(
        enabled(&items),
        [
            ("file.new_note", true),
            ("file.new_folder", true),
            ("file.rename", false),
            ("settings.open", true)
        ]
    );
    assert_eq!(
        items.iter().map(|item| item.group).collect::<Vec<_>>(),
        [0, 0, 0, 1]
    );
    // Greyed Rename does nothing.
    command(&mut shell, CommandId::FileRename);
    assert_eq!(sheet(&shell), None);
    shell.dispatch(Action::FileOpened {
        path: "formats/Markdown.md".to_owned(),
    });
    assert!(toolbar(&shell)?.iter().all(|item| item.enabled));
    command(&mut shell, CommandId::FileRename);
    let Some(SheetView::Name { text, .. }) = sheet(&shell) else {
        return Err("no rename sheet".to_owned());
    };
    assert_eq!(text, "Markdown.md");
    shell.dispatch(Action::SheetDismissed);
    // New folder on the toolbar targets the current file's folder.
    command(&mut shell, CommandId::FileNewFolder);
    assert!(matches!(
        &shell.state().sheet,
        Some(Sheet::Name { intent: datalith_native_core::files::NameIntent::Create { folder, .. }, .. })
            if folder == "formats"
    ));
    shell.dispatch(Action::SheetDismissed);
    // Long press on New note.
    shell.dispatch(Action::CommandLongPressed {
        id: CommandId::FileNewNote,
    });
    assert_eq!(sheet_keys(&shell), ["file.new_todo", "file.new_base"]);
    command(&mut shell, CommandId::FileNewTodo);
    let Some(SheetView::Name { title, .. }) = sheet(&shell) else {
        return Err("no todo name sheet".to_owned());
    };
    assert_eq!(title, "New todo list");
    shell.dispatch(Action::SheetDismissed);
    // The vault name switches vaults.
    assert_eq!(keys(&sidebar(&shell)?.header.items), ["vault.switch"]);

    let (_dir, mut docs) = documentation(PlatformKind::Ios)?;
    assert_eq!(sidebar(&docs)?.read_only.as_deref(), Some("Read only"));
    docs.dispatch(Action::FileOpened {
        path: "Welcome.md".to_owned(),
    });
    let items = toolbar(&docs)?;
    assert_eq!(keys(&items), expected, "greyed, not hidden");
    assert_eq!(
        enabled(&items),
        [
            ("file.new_note", false),
            ("file.new_folder", false),
            ("file.rename", false),
            ("settings.open", true)
        ]
    );
    docs.dispatch(Action::CommandLongPressed {
        id: CommandId::FileNewNote,
    });
    assert_eq!(sheet(&docs), None);
    Ok(())
}

/// spec §5.9; §11: a stack of 3, the newest last; 5 s, or 8 s with an action; a 4th ends the
/// oldest and drops its undo token; a held toast waits; expiry drops the token.
#[test]
fn toast_rules() -> TestResult {
    let Fixture {
        _dir: _guard,
        vault,
        mut shell,
    } = fixture(PlatformKind::Android)?;
    let delete = |shell: &mut TestShell, path: &str| {
        shell.dispatch(Action::RowLongPressed {
            path: path.to_owned(),
        });
        shell.dispatch(Action::Command {
            id: CommandId::FileDelete,
        });
    };
    // Copy path: a timed toast.
    shell.dispatch(Action::RowLongPressed {
        path: "Welcome.md".to_owned(),
    });
    command(&mut shell, CommandId::FileCopyPath);
    let copied = shell.state().toasts.last().cloned().ok_or("no toast")?;
    assert_eq!(copied.kind, ToastKind::Success);
    assert_eq!(copied.duration(), TOAST_TIMED);
    assert_eq!(
        shell.timers().get(&TimerId::Toast(copied.id)).copied(),
        Some(shell.now().saturating_add(TOAST_TIMED))
    );
    assert!(shell.effects.contains(&Effect::Announce {
        text: "Path copied".to_owned()
    }));

    // Four rapid deletes: three toasts show, the oldest went first.
    for path in ["Basics.md", "Search.md", "Settings.md", "Shortcuts.md"] {
        delete(&mut shell, path);
    }
    assert_eq!(
        toast_texts(&shell),
        [
            "Deleted Search.md",
            "Deleted Settings.md",
            "Deleted Shortcuts.md"
        ]
    );
    assert!(
        shell
            .state()
            .toasts
            .iter()
            .all(|toast| toast.duration() == TOAST_ACTION)
    );
    // The ended toasts dropped their undo token (the copy toast had none).
    let forgotten = shell
        .jobs
        .iter()
        .filter(|job| matches!(job, Job::ForgetUndo { .. }))
        .count();
    assert_eq!(forgotten, 1);

    // Holding a toast pauses its clock; letting go resumes it with the time it had left.
    let held = shell
        .state()
        .toasts
        .first()
        .map(|toast| toast.id)
        .ok_or("no toast")?;
    let before_focus = Duration::from_secs(3);
    shell.advance(before_focus);
    shell.dispatch(Action::ToastHeld {
        id: held,
        held: true,
    });
    shell.advance(TOAST_ACTION.saturating_add(Duration::from_secs(1)));
    assert_eq!(toast_texts(&shell), ["Deleted Search.md"]);
    shell.dispatch(Action::ToastHeld {
        id: held,
        held: false,
    });
    let left = TOAST_ACTION.saturating_sub(before_focus);
    shell.advance(left.saturating_sub(Duration::from_millis(1)));
    assert_eq!(toast_texts(&shell).len(), 1);
    shell.advance(Duration::from_millis(1));
    assert_eq!(toast_texts(&shell), Vec::<String>::new());
    // Expired: Undo is gone for good, the files stay deleted.
    assert!(!vault.join("Search.md").exists());

    // A swipe ends a toast; its action is then refused.
    delete(&mut shell, "Clipper.md");
    let id = shell
        .state()
        .toasts
        .last()
        .map(|toast| toast.id)
        .ok_or("no toast")?;
    shell.dispatch(Action::ToastDismissed { id });
    shell.dispatch(Action::ToastAction { id });
    assert!(!vault.join("Clipper.md").exists());
    assert!(
        shell
            .timers()
            .keys()
            .all(|timer| !matches!(timer, TimerId::Toast(_)))
    );
    Ok(())
}

/// The strangler bridge (§9.1): a legacy screen's toast joins the core's stack, clock and
/// announcement; its action only ends it (the shell runs the legacy code), and it is never an undo.
#[test]
fn legacy_toasts_share_the_core_stack() -> TestResult {
    let Fixture {
        _dir: _guard,
        mut shell,
        ..
    } = fixture(PlatformKind::Android)?;
    let legacy = 1_u64 << 53;
    shell.send(Event::LegacyToast {
        id: legacy,
        kind: ToastKind::Error,
        text: "Couldn't add the task".to_owned(),
        action: None,
        session: None,
    });
    let toast = shell.state().toasts.last().cloned().ok_or("no toast")?;
    assert_eq!((toast.id, toast.icon), (legacy, IconId::TriangleAlert));
    assert_eq!(toast.duration(), TOAST_ACTION);
    assert!(shell.effects.contains(&Effect::Announce {
        text: "Couldn't add the task".to_owned()
    }));
    shell.send(Event::LegacyToast {
        id: legacy + 1,
        kind: ToastKind::Info,
        text: "Task deleted".to_owned(),
        action: Some("Undo".to_owned()),
        session: None,
    });
    let view = shell
        .snapshot()
        .shell
        .and_then(|shell| shell.toasts.last().cloned())
        .ok_or("no toast view")?;
    assert_eq!(view.action.as_deref(), Some("Undo"));
    shell.dispatch(Action::ToastAction { id: legacy + 1 });
    assert_eq!(toast_texts(&shell), ["Couldn't add the task"]);
    assert!(
        !shell
            .jobs
            .iter()
            .any(|job| matches!(job, Job::File { .. } | Job::ForgetUndo { .. }))
    );
    // A fourth toast ends the oldest, legacy or not.
    for text in ["a", "b", "c"] {
        shell.send(Event::LegacyToast {
            id: legacy + 2,
            kind: ToastKind::Success,
            text: text.to_owned(),
            action: None,
            session: None,
        });
    }
    assert_eq!(toast_texts(&shell), ["a", "b", "c"]);
    Ok(())
}

/// porting-strategy matrix; spec §5.1; iOS §4.1: in a read-only vault, no write action is offered
/// in a sheet, and no action or command, from anywhere, reaches a write.
#[test]
fn read_only_has_no_write_path() -> TestResult {
    let _documentation = documentation_lock();
    let (_dir, mut shell) = documentation(PlatformKind::Android)?;
    assert!(
        shell
            .state()
            .vault
            .as_ref()
            .is_some_and(|v| v.ready && !v.writable)
    );
    shell.dispatch(Action::RowLongPressed {
        path: "Welcome.md".to_owned(),
    });
    assert_eq!(sheet_keys(&shell), ["file.share", "file.copy_path"]);
    shell.dispatch(Action::SheetDismissed);
    shell.dispatch(Action::EmptyTreeLongPressed);
    assert_eq!(sheet(&shell), None);

    let paths = [
        "Welcome.md",
        "Basics.md",
        "formats",
        "formats/Markdown.md",
        "",
    ];
    let mut actions: Vec<Action> = Vec::new();
    for path in paths {
        actions.push(Action::FileOpened {
            path: path.to_owned(),
        });
        actions.push(Action::RowLongPressed {
            path: path.to_owned(),
        });
        for id in CommandId::ALL {
            actions.push(Action::Command { id: *id });
            actions.push(Action::SheetSubmit {
                text: "Name".to_owned(),
            });
        }
        actions.push(Action::EmptyTreeLongPressed);
        actions.push(Action::CommandLongPressed {
            id: CommandId::FileNewNote,
        });
        for id in CommandId::ALL {
            actions.push(Action::Command { id: *id });
        }
        actions.push(Action::RowDropped {
            path: path.to_owned(),
            folder: "formats".to_owned(),
        });
        actions.push(Action::SheetSubmit {
            text: "Other".to_owned(),
        });
    }
    for action in actions {
        // Opening another vault leaves the read-only one: stay on it.
        if matches!(
            action,
            Action::Command {
                id: CommandId::VaultOpenFolder
            }
        ) {
            continue;
        }
        shell.dispatch(action.clone());
        assert!(
            file_jobs(&shell).is_empty(),
            "{action:?} reached a write: {:?}",
            file_jobs(&shell)
        );
        if let Some(SheetView::Actions { actions, .. }) = sheet(&shell) {
            assert!(
                actions
                    .items
                    .iter()
                    .all(|item| item.key == "file.copy_path" || item.key == "file.share"),
                "{action:?} offered {:?}",
                keys(&actions.items)
            );
        }
        assert!(!matches!(
            sheet(&shell),
            Some(SheetView::Name { .. } | SheetView::MoveTo { .. })
        ));
    }
    Ok(())
}

/// handbook "Android system Back order": close the sheet, search or drawer, then leave the app
/// (`moveTaskToBack`). Editing (S3C) and history (S2C) slot in between. iOS has no system Back.
#[test]
fn system_back_order() -> TestResult {
    let Fixture {
        _dir: _guard,
        mut shell,
        ..
    } = fixture(PlatformKind::Android)?;
    shell.dispatch(Action::DrawerSettled { open: true });
    shell.dispatch(Action::RowLongPressed {
        path: "Welcome.md".to_owned(),
    });
    assert!(shell.state().drawer_open && shell.state().sheet.is_some());
    shell.dispatch(Action::SystemBack);
    assert!(shell.state().sheet.is_none() && shell.state().drawer_open);
    shell.dispatch(Action::SystemBack);
    assert!(!shell.state().drawer_open);
    shell.dispatch(Action::SearchSettled { open: true });
    assert!(shell.state().search_open);
    shell.dispatch(Action::SystemBack);
    assert!(!shell.state().search_open);
    assert!(!shell.effects.contains(&Effect::LeaveApp));
    shell.dispatch(Action::SystemBack);
    assert_eq!(shell.effects.last(), Some(&Effect::LeaveApp));

    // Escape follows the same order and never leaves the app.
    let effects = shell.effects.len();
    shell.dispatch(Action::RowLongPressed {
        path: "Welcome.md".to_owned(),
    });
    shell.dispatch(Action::Dismiss);
    assert!(shell.state().sheet.is_none());
    shell.dispatch(Action::Dismiss);
    assert_eq!(shell.effects.len(), effects);

    // iOS: no system Back, so the action changes nothing.
    let Fixture {
        _dir: _ios_guard,
        shell: mut ios,
        ..
    } = fixture(PlatformKind::Ios)?;
    ios.dispatch(Action::RowLongPressed {
        path: "Welcome.md".to_owned(),
    });
    ios.dispatch(Action::SystemBack);
    assert!(ios.state().sheet.is_some());
    assert!(!ios.effects.contains(&Effect::LeaveApp));
    Ok(())
}

/// handbook "Navigation and gestures": the drawer swipe and the search pull never work in the
/// drawer, under a sheet or with no vault; search never opens by itself; opening the drawer never
/// opens search; wide layouts dock the sidebar.
#[test]
fn gesture_gates() -> TestResult {
    let gates = |shell: &TestShell| {
        view(shell)
            .shell
            .map(|view| (view.drawer_swipe, view.search_pull))
    };
    let dir = tempfile::tempdir().map_err(|error| error.to_string())?;
    let mut first_run = TestShell::new(config(dir.path(), PlatformKind::Android));
    first_run.dispatch(Action::AppStarted);
    assert!(matches!(
        view(&first_run).shell.map(|shell| shell.route),
        Some(ShellRoute::NoVault { .. })
    ));
    assert_eq!(gates(&first_run), Some((false, false)));
    first_run.dispatch(Action::DrawerSettled { open: true });
    first_run.dispatch(Action::SearchSettled { open: true });
    assert!(!first_run.state().drawer_open && !first_run.state().search_open);

    let Fixture {
        _dir: _guard,
        mut shell,
        ..
    } = fixture(PlatformKind::Android)?;
    assert_eq!(gates(&shell), Some((true, true)));
    // In the drawer: no search pull, and opening it did not open search.
    shell.dispatch(Action::DrawerSettled { open: true });
    assert!(!shell.state().search_open);
    assert_eq!(gates(&shell), Some((false, false)));
    shell.dispatch(Action::SearchSettled { open: true });
    assert!(!shell.state().search_open, "search opened from the drawer");
    // Under a sheet: neither.
    shell.dispatch(Action::RowLongPressed {
        path: "Welcome.md".to_owned(),
    });
    shell.dispatch(Action::DrawerSettled { open: false });
    assert_eq!(gates(&shell), Some((false, false)));
    shell.dispatch(Action::DrawerSettled { open: true });
    shell.dispatch(Action::SearchSettled { open: true });
    assert!(!shell.state().drawer_open && !shell.state().search_open);
    shell.dispatch(Action::SheetDismissed);
    // With search open, the drawer swipe waits.
    shell.dispatch(Action::SearchSettled { open: true });
    assert_eq!(gates(&shell), Some((false, false)));
    shell.dispatch(Action::SearchSettled { open: false });
    // Wide: the sidebar is docked, no drawer; search still pulls.
    shell.dispatch(Action::DrawerSettled { open: true });
    shell.dispatch(Action::LayoutChanged {
        class: LayoutClass::Wide,
    });
    assert!(!shell.state().drawer_open);
    assert_eq!(gates(&shell), Some((false, true)));
    // Opening a file from the drawer closes it on compact layouts.
    shell.dispatch(Action::LayoutChanged {
        class: LayoutClass::Compact,
    });
    shell.dispatch(Action::DrawerSettled { open: true });
    shell.dispatch(Action::FileOpened {
        path: "Welcome.md".to_owned(),
    });
    assert!(!shell.state().drawer_open);
    Ok(())
}

/// The vault session: recents, reopening at launch, the switcher, a stale grant, removal, and
/// expansion remembered per vault (spec §5.1 acceptance; iOS §4.1).
#[test]
#[expect(
    clippy::too_many_lines,
    reason = "one scenario across two vaults and a relaunch"
)]
fn vault_session_rules() -> TestResult {
    let _documentation = documentation_lock();
    let dir = tempfile::tempdir().map_err(|error| error.to_string())?;
    let first = dir.path().join("First");
    let second = dir.path().join("Second");
    datalith_vault::testing::copy_docs_vault(&first).map_err(|error| error.to_string())?;
    datalith_vault::testing::copy_docs_vault(&second).map_err(|error| error.to_string())?;
    let grant = |path: &Path| path.canonicalize().map(|p| p.display().to_string());
    let (first, second) = (
        grant(&first).map_err(|e| e.to_string())?,
        grant(&second).map_err(|e| e.to_string())?,
    );
    let mut shell = TestShell::new(config(dir.path(), PlatformKind::Ios));
    shell.dispatch(Action::AppStarted);
    let Some(ShellRoute::NoVault { title, actions }) = view(&shell).shell.map(|s| s.route) else {
        return Err("not the first-run screen".to_owned());
    };
    assert_eq!(title, "Datalith");
    // One button: the documentation is in the vault switcher.
    assert_eq!(keys(&actions.items), ["vault.open_folder"]);
    command(&mut shell, CommandId::VaultOpenFolder);
    assert_eq!(shell.effects.last(), Some(&Effect::PickFolder));

    shell.dispatch(Action::VaultPicked {
        grant: first.clone(),
        name: "First".to_owned(),
    });
    shell.dispatch(Action::FolderToggled {
        path: "formats".to_owned(),
    });
    shell.dispatch(Action::FileOpened {
        path: "formats/Markdown.md".to_owned(),
    });
    shell.dispatch(Action::VaultPicked {
        grant: second.clone(),
        name: "Second".to_owned(),
    });
    // The switcher: recents most recent first, the current one checked, then the actions.
    command(&mut shell, CommandId::VaultSwitch);
    let Some(SheetView::Vaults {
        rows,
        row_actions,
        actions,
    }) = sheet(&shell)
    else {
        return Err("no switcher".to_owned());
    };
    // Each recent row offers Remove: iOS swipe, Android long press, from the core.
    assert_eq!(keys(&row_actions.items), ["vault.remove"]);
    assert!(row_actions.items.iter().all(|item| item.destructive));
    assert_eq!(
        row_actions.items.first().map(|item| item.label.as_str()),
        Some("Remove")
    );
    let names: Vec<(&str, bool)> = rows.iter().map(|r| (r.name.as_str(), r.current)).collect();
    assert_eq!(names, [("Second", true), ("First", false)]);
    assert_eq!(
        keys(&actions.items),
        ["vault.documentation", "vault.open_folder"]
    );
    // Back to the first: its expansion and current file come back.
    shell.dispatch(Action::VaultSelected {
        grant: first.clone(),
    });
    assert_eq!(sheet(&shell), None);
    assert_eq!(current(&shell).as_deref(), Some("formats/Markdown.md"));
    assert!(
        sidebar(&shell)?
            .rows
            .iter()
            .any(|row| row.path == "formats" && row.expanded)
    );
    // The old grant was released when the session was replaced.
    let log = shell
        .platform
        .log
        .lock()
        .map_or_else(|_| Vec::new(), |log| log.clone());
    assert!(log.contains(&format!("release {second}")), "{log:?}");

    // A relaunch reopens the same vault and file.
    shell.dispatch(Action::AppPaused);
    // The process ends: one catalog per vault.
    drop(shell);
    let mut again = TestShell::new(config(dir.path(), PlatformKind::Ios));
    again.dispatch(Action::AppStarted);
    assert_eq!(sidebar(&again)?.vault_name, "First");
    assert_eq!(current(&again).as_deref(), Some("formats/Markdown.md"));

    // A grant that fails: an error toast, the documentation instead, the row muted; selecting it
    // asks for the folder again.
    // (Moved away rather than deleted: a replaced catalog may still be indexing it.)
    std::fs::rename(&second, dir.path().join("Moved away")).map_err(|e| e.to_string())?;
    again.dispatch(Action::VaultSelected {
        grant: second.clone(),
    });
    assert_eq!(
        again.state().vault.as_ref().map(|v| &v.target),
        Some(&VaultRef::Documentation)
    );
    assert!(toast_texts(&again).contains(&"Can't open Second".to_owned()));
    command(&mut again, CommandId::VaultSwitch);
    let Some(SheetView::Vaults { rows, actions, .. }) = sheet(&again) else {
        return Err("no switcher".to_owned());
    };
    assert!(rows.iter().any(|r| r.grant == second && r.stale));
    assert!(
        actions
            .items
            .iter()
            .any(|i| i.key == "vault.documentation" && i.marked)
    );
    again.dispatch(Action::VaultSelected {
        grant: second.clone(),
    });
    assert_eq!(again.effects.last(), Some(&Effect::PickFolder));
    // Removing the open vault opens the next recent one: here the stale one, which fails again,
    // so the documentation opens.
    again.dispatch(Action::VaultSelected {
        grant: first.clone(),
    });
    again.dispatch(Action::VaultRowCommand {
        grant: first.clone(),
        id: CommandId::VaultRemove,
    });
    let log = again
        .platform
        .log
        .lock()
        .map_or_else(|_| Vec::new(), |log| log.clone());
    assert_eq!(log.last(), Some(&format!("resolve {second}")));
    assert_eq!(
        again.state().vault.as_ref().map(|v| &v.target),
        Some(&VaultRef::Documentation)
    );
    command(&mut again, CommandId::VaultSwitch);
    let Some(SheetView::Vaults { rows, .. }) = sheet(&again) else {
        return Err("no switcher".to_owned());
    };
    assert!(rows.iter().all(|row| row.grant != first));
    Ok(())
}

/// Every view model in the walk states holds only entries of the catalog, in catalog order: the
/// core's own views, put in each state by `Action::ParityShow`, show per surface exactly what the
/// walk says both apps must show (architecture §12.7).
#[cfg(feature = "parity-walk")]
#[test]
fn parity_views_come_from_the_catalog() -> TestResult {
    use datalith_native_core::catalog::{ScreenId, SurfaceId, WALK};
    let _documentation = documentation_lock();
    for platform in [PlatformKind::Ios, PlatformKind::Android] {
        let dir = tempfile::tempdir().map_err(|error| error.to_string())?;
        let mut shell = TestShell::new(config(dir.path(), platform));
        shell.dispatch(Action::AppStarted);
        for step in WALK {
            shell.dispatch(Action::ParityShow {
                step: step.key.to_owned(),
            });
            let update = view(&shell);
            let shell_view = update.shell.clone().ok_or("no shell slice")?;
            // The surfaces are visible before they are compared: on a compact layout the sidebar
            // is the drawer, so the drawer is open; a wide layout docks it.
            let drawer = step.screen == ScreenId::Sidebar && step.layout == LayoutClass::Compact;
            assert_eq!(
                shell_view.drawer_open, drawer,
                "{} on {platform:?}: the drawer",
                step.key
            );
            assert_eq!(shell_view.layout, step.layout, "{}", step.key);
            let mut shown = screen_surfaces(step, &update, &shell_view)?;
            let mut vault_rows = Vec::new();
            match shell_view.sheet {
                Some(
                    SheetView::Actions { actions, .. }
                    | SheetView::TodoFilter { actions, .. }
                    | SheetView::TodoSort { actions, .. },
                ) => {
                    shown.push((actions.surface, actions.items));
                }
                Some(SheetView::TodoTask { task }) => {
                    shown.push((task.actions.surface, task.actions.items));
                }
                Some(SheetView::Vaults {
                    actions,
                    row_actions,
                    rows,
                }) => {
                    shown.push((actions.surface, actions.items));
                    shown.push((row_actions.surface, row_actions.items));
                    vault_rows = rows;
                }
                Some(other) => return Err(format!("{}: unexpected sheet {other:?}", step.key)),
                None => {}
            }
            let expected: Vec<(SurfaceId, Vec<Item>)> = step
                .expected()
                .into_iter()
                .map(|(surface, models)| {
                    (
                        surface,
                        models
                            .into_iter()
                            .map(|m| m.resolve_on(surface, "en"))
                            .collect(),
                    )
                })
                .collect();
            assert_eq!(
                shown, expected,
                "{} on {platform:?}: the core's views differ from the walk",
                step.key
            );
            assert_eq!(shell_view.layout, step.layout, "{}", step.key);
            assert_eq!(current(&shell).as_deref(), step.current, "{}", step.key);
            if step.sheet == Some(SurfaceId::VaultSwitcher) {
                walk_row_acts(&mut shell, step, &vault_rows)?;
            }
        }
    }
    Ok(())
}

/// A switcher step of the walk shows a recent row, even on a fresh install, and the row's actions
/// act on it: the walk copy's row, current while the copy is open.
#[cfg(feature = "parity-walk")]
fn walk_row_acts(
    shell: &mut TestShell,
    step: &datalith_native_core::catalog::WalkSpec,
    rows: &[datalith_native_core::VaultRow],
) -> TestResult {
    use datalith_native_core::catalog::WalkVault;
    let row = rows
        .first()
        .ok_or_else(|| format!("{}: no recent row to act on", step.key))?;
    assert_eq!(
        row.grant,
        datalith_native_core::vault::WALK_GRANT,
        "{}",
        step.key
    );
    assert_eq!(row.current, step.vault == WalkVault::Copy, "{}", step.key);
    let open = shell
        .state()
        .vault
        .as_ref()
        .map(|vault| vault.target.clone());
    shell.dispatch(Action::VaultRowCommand {
        grant: row.grant.clone(),
        id: CommandId::VaultRemove,
    });
    let Some(SheetView::Vaults { rows, .. }) = view(shell).shell.and_then(|view| view.sheet) else {
        return Err(format!("{}: Remove closed the switcher", step.key));
    };
    assert!(
        rows.iter().all(|recent| recent.grant != row.grant),
        "{}: Remove left the row",
        step.key
    );
    assert_eq!(
        shell
            .state()
            .vault
            .as_ref()
            .map(|vault| vault.target.clone()),
        open,
        "{}",
        step.key
    );
    Ok(())
}

/// Tapping the walk copy's recent row in the documentation's switcher closes the sheet and opens
/// the walk copy, as a recent folder's row opens its folder.
#[cfg(feature = "parity-walk")]
#[test]
fn walk_row_opens_the_walk_copy() -> TestResult {
    let _documentation = documentation_lock();
    let dir = tempfile::tempdir().map_err(|error| error.to_string())?;
    let mut shell = TestShell::new(config(dir.path(), PlatformKind::Android));
    shell.dispatch(Action::AppStarted);
    shell.dispatch(Action::ParityShow {
        step: "sheet.vaults.documentation".to_owned(),
    });
    assert_eq!(
        shell.state().vault.as_ref().map(|v| &v.target),
        Some(&VaultRef::Documentation)
    );
    let Some(SheetView::Vaults { rows, .. }) = sheet(&shell) else {
        return Err("no switcher".to_owned());
    };
    let row = rows.first().ok_or("no recent row")?;
    assert_eq!(row.grant, datalith_native_core::vault::WALK_GRANT);
    assert!(!row.current);

    shell.dispatch(Action::VaultSelected {
        grant: row.grant.clone(),
    });

    assert!(sheet(&shell).is_none(), "the switcher stayed open");
    let vault = shell.state().vault.as_ref().ok_or("no vault")?;
    assert_eq!(vault.target, VaultRef::WalkCopy);
    assert!(vault.ready, "the walk copy is still opening");
    Ok(())
}

#[cfg(feature = "parity-walk")]
/// The surfaces a walk step's screen shows (without its sheet): Settings' page over the content,
/// else the route's.
fn screen_surfaces(
    step: &datalith_native_core::catalog::WalkSpec,
    update: &Update,
    shell_view: &datalith_native_core::ShellView,
) -> Result<Vec<(datalith_native_core::catalog::SurfaceId, Vec<Item>)>, String> {
    use datalith_native_core::DocumentBody;
    use datalith_native_core::catalog::{ScreenId, SettingsPageId, SurfaceId};
    // Settings covers the content: its page's rows are the schema's, not items.
    if let Some(page) = shell_view.settings.last() {
        let surface = match page {
            SettingsPageId::Root => SurfaceId::SettingsRoot,
            SettingsPageId::Theme => SurfaceId::SettingsTheme,
            SettingsPageId::Fonts => SurfaceId::SettingsFonts,
            SettingsPageId::Licences => SurfaceId::SettingsLicences,
        };
        return Ok(vec![(surface, Vec::new())]);
    }
    let mut shown = Vec::new();
    let ShellRoute::Vault = shell_view.route else {
        if let ShellRoute::NoVault { actions, .. } = &shell_view.route {
            shown.push((actions.surface, actions.items.clone()));
        }
        return Ok(shown);
    };
    let sidebar = update.sidebar.clone().ok_or("no sidebar slice")?;
    assert!(!sidebar.loading, "{}: the vault is still opening", step.key);
    assert_eq!(sidebar.read_only.is_none(), step.writable, "{}", step.key);
    if step.screen == ScreenId::Sidebar {
        for surface in [sidebar.header, sidebar.toolbar] {
            shown.push((surface.surface, surface.items));
        }
        return Ok(shown);
    }
    if step.screen == ScreenId::Search {
        // The search panel, over the content: its bar beside the field.
        assert!(shell_view.search_open, "{}: search is not open", step.key);
        let search = update.search.clone().ok_or("no search slice")?;
        shown.push((search.bar.surface, search.bar.items));
        return Ok(shown);
    }
    // A content screen: the document it names, and the bar that shows: the keyboard bar while a
    // note is edited with the keyboard up, else the content bar. The hidden one is not drawn.
    let document = update.document.clone().ok_or("no document slice")?;
    assert_eq!(document.path.as_deref(), step.current, "{}", step.key);
    // A Base's header (its Views) sits above the content.
    if let DocumentBody::Base { base } = document.body {
        shown.push((base.header.surface, base.header.items));
    }
    let bars = update.bars.clone().ok_or("no bars slice")?;
    let keyboard = update.keyboard.clone().ok_or("no keyboard slice")?;
    assert_ne!(bars.visible, keyboard.visible, "{}: one bar", step.key);
    assert_eq!(
        !keyboard.suggestions.is_empty(),
        step.typed.is_some(),
        "{}: suggestions replace the keys while a wiki link is typed",
        step.key
    );
    if bars.visible {
        shown.push((bars.bar.surface, bars.bar.items));
    } else {
        shown.push((keyboard.bar.surface, keyboard.bar.items));
    }
    Ok(shown)
}
