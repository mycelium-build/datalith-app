//! Todo parity with the desktop (architecture §7.4): the core's list of `Tour.todotxt`, filtered,
//! sorted and searched through the sheets and the field a shell draws, shows the tasks the desktop
//! shows, in the desktop's order (`fixtures/parity/golden/todo_tour.json`).
#![allow(
    clippy::panic,
    clippy::indexing_slicing,
    clippy::as_conversions,
    reason = "a test fails by panicking; goldens are indexed by key"
)]

use std::path::Path;

use datalith_native_core::testing::TestShell;
use datalith_native_core::{
    Action, AppConfig, CommandId, DocumentBody, LayoutClass, PlatformKind, TodoView,
};
use serde_json::{Value, json};

const TOUR: &str = include_str!("../../../fixtures/parity/golden/todo_tour.json");

fn golden() -> Value {
    serde_json::from_str(TOUR).unwrap_or_else(|error| panic!("unreadable golden: {error}"))
}

/// The core with the parity vault's `Tour.todotxt` shown.
fn tour(dir: &Path) -> TestShell {
    let vault = dir.join("vault");
    datalith_vault::testing::copy_parity_vault(&vault)
        .unwrap_or_else(|error| panic!("copy the fixture vault: {error}"));
    let vault = vault
        .canonicalize()
        .unwrap_or_else(|error| panic!("{error}"));
    let mut shell = TestShell::new(AppConfig {
        data_dir: dir.join("data").display().to_string(),
        cache_dir: dir.join("cache").display().to_string(),
        platform: PlatformKind::Ios,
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
        path: "Tour.todotxt".to_owned(),
    });
    shell
}

fn todo(shell: &TestShell) -> TodoView {
    match shell.snapshot().document.map(|document| document.body) {
        Some(DocumentBody::Todo { todo }) => todo,
        other => panic!("no todo list shown: {other:?}"),
    }
}

fn order(shell: &TestShell) -> Value {
    json!(
        todo(shell)
            .rows
            .iter()
            .map(|row| row.id)
            .collect::<Vec<_>>()
    )
}

fn choose(shell: &mut TestShell, sheet: CommandId, choice: CommandId) {
    shell.dispatch(Action::Command { id: sheet });
    shell.dispatch(Action::Command { id: choice });
    shell.dispatch(Action::SheetDismissed);
}

const FILTERS: [(&str, CommandId); 6] = [
    ("All", CommandId::TodoShowAll),
    ("Incomplete", CommandId::TodoShowIncomplete),
    ("Completed", CommandId::TodoShowCompleted),
    ("Priority A", CommandId::TodoShowPriorityA),
    ("Priority B", CommandId::TodoShowPriorityB),
    ("Priority C", CommandId::TodoShowPriorityC),
];

const SORTS: [(&str, CommandId); 5] = [
    ("Priority", CommandId::TodoSortPriority),
    ("Date", CommandId::TodoSortDate),
    ("Description", CommandId::TodoSortDescription),
    ("Project", CommandId::TodoSortProject),
    ("Context", CommandId::TodoSortContext),
];

#[test]
fn todo_filters_match_desktop() {
    let dir = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let mut shell = tour(dir.path());
    let golden = golden();
    let descriptions: Vec<String> = golden["tasks"]
        .as_array()
        .unwrap_or_else(|| panic!("no tasks"))
        .iter()
        .map(|task| task.as_str().unwrap_or_default().to_owned())
        .collect();
    let shown = todo(&shell);
    assert_eq!(shown.total as usize, descriptions.len());
    for row in &shown.rows {
        assert_eq!(descriptions[row.id as usize], row.description);
    }
    for (label, command) in FILTERS {
        choose(&mut shell, CommandId::TodoFilter, command);
        assert_eq!(order(&shell), golden["filters"][label], "filter {label}");
    }
    choose(&mut shell, CommandId::TodoFilter, CommandId::TodoShowAll);
    for query in golden["searches"]
        .as_object()
        .unwrap_or_else(|| panic!("no searches"))
        .keys()
    {
        shell.dispatch(Action::TodoQueryChanged {
            query: query.clone(),
        });
        assert_eq!(order(&shell), golden["searches"][query], "search {query}");
    }
}

#[test]
fn todo_sorts_match_desktop() {
    let dir = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let mut shell = tour(dir.path());
    let golden = golden();
    for (label, command) in SORTS {
        for (suffix, direction) in [
            ("", CommandId::TodoSortAscending),
            (" descending", CommandId::TodoSortDescending),
        ] {
            choose(&mut shell, CommandId::TodoSort, command);
            choose(&mut shell, CommandId::TodoSort, direction);
            let key = format!("{label}{suffix}");
            assert_eq!(order(&shell), golden["sorts"][&key], "sort {key}");
        }
    }
}
