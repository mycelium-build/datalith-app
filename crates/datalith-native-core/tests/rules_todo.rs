//! The todo slice's rules (S5C; §11 decision 8): the list, its filters and chips, the task sheet,
//! edits that keep every other line, delete with Undo, a change from outside, and a read-only list.
#![allow(
    clippy::panic,
    clippy::indexing_slicing,
    reason = "a test fails by panicking"
)]

use std::path::{Path, PathBuf};

use datalith_native_core::testing::TestShell;
use datalith_native_core::{
    Action, AppConfig, CommandId, DocumentBody, LayoutClass, PlatformKind, SheetView, TodoEdit,
    TodoTaskView, TodoView,
};

fn shell(dir: &Path, text: &str) -> (TestShell, PathBuf) {
    let vault = dir.join("vault");
    std::fs::create_dir_all(&vault).unwrap_or_else(|error| panic!("{error}"));
    let file = vault.join("List.todotxt");
    if !file.exists() {
        std::fs::write(&file, text).unwrap_or_else(|error| panic!("{error}"));
    }
    let vault = vault
        .canonicalize()
        .unwrap_or_else(|error| panic!("{error}"));
    let mut shell = TestShell::new(AppConfig {
        data_dir: dir.join("data").display().to_string(),
        cache_dir: dir.join("cache").display().to_string(),
        platform: PlatformKind::Android,
        layout: LayoutClass::Compact,
        system_dark: false,
        locale: "en".to_owned(),
    });
    shell.dispatch(Action::AppStarted);
    shell.dispatch(Action::VaultPicked {
        grant: vault.display().to_string(),
        name: "vault".to_owned(),
    });
    shell.dispatch(Action::FileOpened {
        path: "List.todotxt".to_owned(),
    });
    (shell, vault.join("List.todotxt"))
}

fn todo(shell: &TestShell) -> TodoView {
    match shell.snapshot().document.map(|document| document.body) {
        Some(DocumentBody::Todo { todo }) => todo,
        other => panic!("no todo list shown: {other:?}"),
    }
}

fn sheet(shell: &TestShell) -> Option<SheetView> {
    shell.snapshot().shell.and_then(|view| view.sheet)
}

fn task(shell: &TestShell) -> TodoTaskView {
    match sheet(shell) {
        Some(SheetView::TodoTask { task }) => task,
        other => panic!("no task sheet: {other:?}"),
    }
}

fn disk(file: &Path) -> String {
    std::fs::read_to_string(file).unwrap_or_else(|error| panic!("{error}"))
}

fn ids(view: &TodoView) -> Vec<u32> {
    view.rows.iter().map(|row| row.id).collect()
}

fn today() -> String {
    time::OffsetDateTime::now_utc().date().to_string()
}

#[test]
fn the_list_shows_rows_progress_and_controls() {
    let dir = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let (shell, _) = shell(
        dir.path(),
        "x Done\n(A) 2026-01-03 Parent @home +big-project\n    (B) Child\nOther @office\n",
    );
    let view = todo(&shell);
    assert_eq!((view.done, view.total), (1, 4));
    assert_eq!(view.progress, "1 of 4 completed");
    assert!(view.can_add && view.can_toggle);
    assert_eq!(view.labels.search, "Search tasks…");
    let row = |id: u32| {
        view.rows
            .iter()
            .find(|row| row.id == id)
            .unwrap_or_else(|| panic!("no row {id}"))
    };
    let parent = row(1);
    assert_eq!(parent.priority.as_deref(), Some("A"));
    assert_eq!(parent.tint, Some(0x00EF_4444));
    assert_eq!(parent.date.as_deref(), Some("2026-01-03"));
    assert_eq!(parent.tags, ["+big-project", "@home"]);
    assert!(parent.has_children && !parent.collapsed);
    // A child inherits its parent's tags and sits one level deeper.
    assert_eq!(row(2).depth, 1);
    assert_eq!(row(2).tags, ["+big-project", "@home"]);
}

#[test]
fn chips_follow_the_filter_and_the_tags() {
    let dir = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let (mut shell, _) = shell(dir.path(), "Parent @home\n    Child\nOther @office\n");
    shell.dispatch(Action::TodoTagTapped {
        tag: "@office".to_owned(),
    });
    assert_eq!(ids(&todo(&shell)), [2]);
    assert_eq!(todo(&shell).chips[0].clear_label, "Clear @office");
    shell.dispatch(Action::Command {
        id: CommandId::TodoFilter,
    });
    shell.dispatch(Action::Command {
        id: CommandId::TodoShowCompleted,
    });
    shell.dispatch(Action::SheetDismissed);
    let view = todo(&shell);
    assert_eq!(view.rows.len(), 0);
    assert_eq!(view.empty.as_deref(), Some("No tasks match"));
    assert_eq!(
        view.chips
            .iter()
            .map(|chip| chip.key.as_str())
            .collect::<Vec<_>>(),
        ["filter", "tag:@office"]
    );
    let bar = shell.snapshot().bars.unwrap_or_else(|| panic!("no bar"));
    assert!(
        bar.bar
            .items
            .iter()
            .any(|item| item.key == "todo.filter" && item.marked)
    );
    for key in ["filter", "tag:@office"] {
        shell.dispatch(Action::TodoChipCleared {
            key: key.to_owned(),
        });
    }
    assert_eq!(ids(&todo(&shell)), [0, 1, 2]);
    // A parent collapses and expands.
    shell.dispatch(Action::TodoCollapsed { id: 0 });
    assert_eq!(ids(&todo(&shell)), [0, 2]);
    assert!(todo(&shell).rows[0].collapsed);
}

#[test]
fn edits_write_only_their_lines() {
    let dir = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let text = "One  spaced +p\r\n\r\nTwo\r\n";
    let (mut shell, file) = shell(dir.path(), text);
    shell.dispatch(Action::TodoToggled { id: 1 });
    assert_eq!(
        disk(&file),
        format!("One  spaced +p\r\n\r\nx {} Two\r\n", today())
    );
    shell.dispatch(Action::TodoAdded {
        text: "Three\nlines".to_owned(),
    });
    assert!(disk(&file).ends_with(&format!("Two\r\n{} Three lines\r\n", today())));
    assert!(disk(&file).starts_with("One  spaced +p\r\n\r\n"));
}

#[test]
fn the_task_sheet_edits_and_adds_a_subtask() {
    let dir = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let (mut shell, file) = shell(dir.path(), "Parent\nNext");
    shell.dispatch(Action::TodoOpened { id: 0 });
    let view = task(&shell);
    assert_eq!(view.description, "Parent");
    assert!(view.editable && !view.focus);
    assert_eq!(
        view.actions
            .items
            .iter()
            .map(|item| item.key.as_str())
            .collect::<Vec<_>>(),
        ["todo.add_subtask", "todo.delete"]
    );
    // ⌥↑ from none is E, ⌥↓ back to none, then A: written at once.
    for up in [true, false, false] {
        shell.dispatch(Action::TodoTaskEdited {
            edit: TodoEdit::PriorityStep { up },
        });
    }
    assert_eq!(disk(&file), "(A) Parent\nNext");
    // The description is written when the sheet closes, not as it is typed.
    shell.dispatch(Action::TodoTaskEdited {
        edit: TodoEdit::Text {
            text: "Parent task".to_owned(),
        },
    });
    assert_eq!(disk(&file), "(A) Parent\nNext");
    shell.dispatch(Action::TodoTaskEdited {
        edit: TodoEdit::Date {
            date: Some("2026-02-03".to_owned()),
        },
    });
    assert_eq!(disk(&file), "(A) 2026-02-03 Parent task\nNext");
    // Add subtask: first under the task, its sheet shown with the keyboard up.
    shell.dispatch(Action::Command {
        id: CommandId::TodoAddSubtask,
    });
    assert_eq!(
        disk(&file),
        format!("(A) 2026-02-03 Parent task\n {} New subtask\nNext", today())
    );
    let child = task(&shell);
    assert_eq!((child.id, child.focus), (1, true));
    assert_eq!(child.description, "New subtask");
    shell.dispatch(Action::TodoTaskEdited {
        edit: TodoEdit::Text {
            text: "New subtask example".to_owned(),
        },
    });
    shell.dispatch(Action::SheetDismissed);
    assert!(disk(&file).contains(" New subtask example\nNext"));
    assert_eq!(sheet(&shell), None);
}

#[test]
fn delete_takes_the_subtree_and_undo_restores_it() {
    let dir = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let text = "Parent\n    Child\nNext";
    let (mut shell, file) = shell(dir.path(), text);
    shell.dispatch(Action::TodoCollapsed { id: 0 });
    shell.dispatch(Action::TodoOpened { id: 0 });
    shell.dispatch(Action::Command {
        id: CommandId::TodoDelete,
    });
    assert_eq!(disk(&file), "Next");
    assert_eq!(sheet(&shell), None);
    let toast = shell
        .state()
        .toasts
        .last()
        .cloned()
        .unwrap_or_else(|| panic!("no toast"));
    assert_eq!(toast.text, "Task deleted");
    assert_eq!(toast.view("en").action.as_deref(), Some("Undo"));
    shell.dispatch(Action::ToastAction { id: toast.id });
    assert_eq!(disk(&file), text);
    // The collapsed parent comes back collapsed.
    assert_eq!(ids(&todo(&shell)), [0, 2]);
}

#[test]
fn undo_is_refused_once_the_list_changed() {
    let dir = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let (mut shell, file) = shell(dir.path(), "One\nTwo");
    shell.dispatch(Action::TodoOpened { id: 0 });
    shell.dispatch(Action::Command {
        id: CommandId::TodoDelete,
    });
    let id = shell.state().toasts.last().map_or_default(|toast| toast.id);
    shell.dispatch(Action::TodoToggled { id: 0 });
    let changed = disk(&file);
    shell.dispatch(Action::ToastAction { id });
    assert_eq!(disk(&file), changed);
    assert_eq!(
        shell.state().toasts.last().map(|toast| toast.text.as_str()),
        Some("Task list has changed")
    );
}

#[test]
fn a_change_from_outside_is_read_again() {
    let dir = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let (mut shell, file) = shell(dir.path(), "One\n");
    shell.dispatch(Action::TodoQueryChanged {
        query: "o".to_owned(),
    });
    std::fs::write(&file, "One\nTwo\nThree\n").unwrap_or_else(|error| panic!("{error}"));
    shell.send(datalith_native_core::update::Event::FilesChanged {
        session: shell
            .state()
            .vault
            .as_ref()
            .map_or_default(|vault| vault.session),
        paths: vec!["List.todotxt".to_owned()],
    });
    let view = todo(&shell);
    assert_eq!(view.total, 3);
    // The search stays: One and Two match.
    assert_eq!(view.query, "o");
    assert_eq!(ids(&view), [0, 1]);
}

#[test]
fn a_read_only_list_has_no_write_path() {
    let _guard = DOCUMENTATION
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let dir = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let (mut shell, _) = shell(dir.path(), "Mine\n");
    shell.dispatch(Action::Command {
        id: CommandId::VaultSwitch,
    });
    shell.dispatch(Action::Command {
        id: CommandId::VaultOpenDocumentation,
    });
    shell.dispatch(Action::FileOpened {
        path: "Tour.todotxt".to_owned(),
    });
    let view = todo(&shell);
    assert!(!view.can_add && !view.can_toggle);
    let before = view;
    shell.dispatch(Action::TodoToggled { id: 1 });
    shell.dispatch(Action::TodoAdded {
        text: "Nope".to_owned(),
    });
    shell.dispatch(Action::TodoOpened { id: 1 });
    let sheet_view = task(&shell);
    assert!(!sheet_view.editable);
    assert_eq!(sheet_view.actions.items.len(), 0);
    shell.dispatch(Action::TodoTaskEdited {
        edit: TodoEdit::PriorityStep { up: false },
    });
    shell.dispatch(Action::SheetDismissed);
    assert_eq!(todo(&shell), before);
}

static DOCUMENTATION: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn a_locked_file_in_a_writable_vault_is_read_only() {
    let dir = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let vault = dir.path().join("vault");
    std::fs::create_dir_all(&vault).unwrap_or_else(|error| panic!("{error}"));
    let file = vault.join("List.todotxt");
    std::fs::write(&file, "Read only").unwrap_or_else(|error| panic!("{error}"));
    let mut permissions = std::fs::metadata(&file)
        .unwrap_or_else(|error| panic!("{error}"))
        .permissions();
    permissions.set_readonly(true);
    std::fs::set_permissions(&file, permissions).unwrap_or_else(|error| panic!("{error}"));
    let (mut shell, file) = shell(dir.path(), "Read only");
    let view = todo(&shell);
    assert!(!view.can_add && !view.can_toggle);
    shell.dispatch(Action::TodoOpened { id: 0 });
    let task_view = task(&shell);
    assert!(!task_view.editable);
    assert!(task_view.actions.items.iter().all(|item| !item.enabled));
    shell.dispatch(Action::TodoTaskEdited {
        edit: TodoEdit::PriorityStep { up: false },
    });
    shell.dispatch(Action::Command {
        id: CommandId::TodoDelete,
    });
    assert_eq!(disk(&file), "Read only");
}

fn changed_outside(shell: &mut TestShell, file: &Path, text: &str) {
    std::fs::write(file, text).unwrap_or_else(|error| panic!("{error}"));
    shell.send(datalith_native_core::update::Event::FilesChanged {
        session: shell
            .state()
            .vault
            .as_ref()
            .map_or_default(|vault| vault.session),
        paths: vec!["List.todotxt".to_owned()],
    });
}

#[test]
fn the_task_sheet_follows_its_task_across_a_change_from_outside() {
    let dir = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let (mut shell, file) = shell(dir.path(), "Pay rent\nCall Sam\n");
    shell.dispatch(Action::TodoOpened { id: 1 });
    shell.dispatch(Action::TodoTaskEdited {
        edit: TodoEdit::Text {
            text: "Call Sam at 5".to_owned(),
        },
    });
    changed_outside(&mut shell, &file, "Buy milk\nPay rent\nCall Sam\n");
    assert_eq!(todo(&shell).total, 3);
    let view = task(&shell);
    assert_eq!((view.id, view.description.as_str()), (2, "Call Sam at 5"));
    // A priority set now goes to the same task.
    shell.dispatch(Action::TodoTaskEdited {
        edit: TodoEdit::Priority {
            priority: Some("B".to_owned()),
        },
    });
    assert_eq!(disk(&file), "Buy milk\nPay rent\n(B) Call Sam at 5\n");
    shell.dispatch(Action::SheetDismissed);
    assert_eq!(disk(&file), "Buy milk\nPay rent\n(B) Call Sam at 5\n");
}

#[test]
fn a_task_gone_from_outside_keeps_the_text_typed_as_a_new_task() {
    let dir = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let (mut shell, file) = shell(dir.path(), "Pay rent\nCall Sam\n");
    shell.dispatch(Action::TodoOpened { id: 1 });
    shell.dispatch(Action::TodoTaskEdited {
        edit: TodoEdit::Text {
            text: "Call Sam at 5".to_owned(),
        },
    });
    changed_outside(&mut shell, &file, "Pay rent\nCall Samuel\n");
    assert_eq!(task(&shell).description, "Call Sam at 5");
    // Nothing else is overwritten: the text typed comes back as a task of its own, which the
    // sheet then edits.
    shell.dispatch(Action::TodoTaskEdited {
        edit: TodoEdit::Priority {
            priority: Some("B".to_owned()),
        },
    });
    let added = format!("Pay rent\nCall Samuel\n(B) {} Call Sam at 5\n", today());
    assert_eq!(disk(&file), added);
    assert_eq!(task(&shell).id, 2);
    shell.dispatch(Action::SheetDismissed);
    assert_eq!(disk(&file), added);
    // With nothing typed, the sheet of a task gone closes.
    shell.dispatch(Action::TodoOpened { id: 2 });
    changed_outside(&mut shell, &file, "Pay rent\n");
    assert_eq!(sheet(&shell), None);
}

#[test]
fn the_description_typed_is_written_before_a_link_opens_another_file() {
    let dir = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    std::fs::create_dir_all(dir.path().join("vault")).unwrap_or_else(|error| panic!("{error}"));
    std::fs::write(dir.path().join("vault/Note.md"), "# Note\n")
        .unwrap_or_else(|error| panic!("{error}"));
    let (mut shell, file) = shell(dir.path(), "Pay rent\nCall Sam\n");
    shell.dispatch(Action::TodoOpened { id: 1 });
    shell.dispatch(Action::TodoTaskEdited {
        edit: TodoEdit::Text {
            text: "Call Sam at 5".to_owned(),
        },
    });
    // The open vault's link, then a file of the list's own vault by its row.
    shell.dispatch(Action::DeepLink {
        url: "datalith://open?vault=vault&path=Note.md".to_owned(),
    });
    assert_eq!(sheet(&shell), None);
    assert_eq!(disk(&file), "Pay rent\nCall Sam at 5\n");
    shell.dispatch(Action::FileOpened {
        path: "List.todotxt".to_owned(),
    });
    shell.dispatch(Action::TodoOpened { id: 0 });
    shell.dispatch(Action::TodoTaskEdited {
        edit: TodoEdit::Text {
            text: "Pay rent today".to_owned(),
        },
    });
    shell.dispatch(Action::FileOpened {
        path: "Note.md".to_owned(),
    });
    assert_eq!(disk(&file), "Pay rent today\nCall Sam at 5\n");
}
