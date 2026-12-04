//! Base parity with the desktop (architecture §7.4): the core's table, list, cards and kanban
//! views of the parity vault show what the desktop shows (`fixtures/parity/golden/base_*.json`,
//! `kanban.json`), and a card moved or created on the core's board lands where the desktop's rules
//! put it.
#![allow(
    clippy::panic,
    clippy::indexing_slicing,
    reason = "a test fails by panicking; goldens are indexed by key"
)]

mod support;

use std::path::{Path, PathBuf};

use datalith_native_core::testing::TestShell;
use datalith_native_core::{
    Action, AppConfig, BaseBody, BaseGrid, BaseSummaryView, BaseView, DocumentBody, LayoutClass,
    PlatformKind, SheetView,
};
use serde_json::{Value, json};
use support::{TIGHT, assert_matches, golden};

const BASE_TABLE: &str = include_str!("../../../fixtures/parity/golden/base_table.json");
const BASE_LIST_AND_CARDS: &str =
    include_str!("../../../fixtures/parity/golden/base_list_and_cards.json");
const KANBAN: &str = include_str!("../../../fixtures/parity/golden/kanban.json");

/// What a golden holds in place of a creation time: `datalith_parity::desktop::MASKED_TIME`.
/// Modification times are pinned by the fixture copy and compared as text.
const MASKED_TIME: &str = "<time>";

fn masked(key: &str, text: &str) -> Value {
    if key == "file.ctime" {
        MASKED_TIME.into()
    } else {
        text.into()
    }
}

/// The core with the parity vault open.
fn parity(dir: &Path) -> (TestShell, PathBuf) {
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
    (shell, vault)
}

/// Shows the view `view` of the Base `base`.
fn show(shell: &mut TestShell, base: &str, view: &str) -> BaseView {
    shell.dispatch(Action::FileOpened {
        path: base.to_owned(),
    });
    shell.dispatch(Action::BaseViewSelected {
        name: view.to_owned(),
    });
    base_view(shell)
}

fn base_view(shell: &TestShell) -> BaseView {
    match shell.snapshot().document.map(|document| document.body) {
        Some(DocumentBody::Base { base }) => base,
        other => panic!("no Base shown: {other:?}"),
    }
}

fn summary(entry: &BaseSummaryView) -> Value {
    json!({
        "key": entry.key,
        "label": entry.label,
        "title": entry.title,
        "text": masked(&entry.key, &entry.text),
    })
}

/// Summaries as the layout shows them: a table one per column, `null` where a column has none and
/// nothing when there is none at all; lists and cards every entry.
fn summaries(entries: &[BaseSummaryView], grid: &BaseGrid, table: bool) -> Value {
    if !table {
        return Value::Array(entries.iter().map(summary).collect());
    }
    if entries.is_empty() {
        return json!([]);
    }
    Value::Array(
        grid.columns
            .iter()
            .map(|column| {
                entries
                    .iter()
                    .find(|entry| entry.key == column.key)
                    .map_or(Value::Null, summary)
            })
            .collect(),
    )
}

/// The core's view in the golden's shape.
fn core_view(base: &str, view: &str, shown: &BaseView) -> Value {
    let (layout, grid, list) = match &shown.body {
        BaseBody::Table { grid } => ("table", grid, None),
        BaseBody::List {
            grid,
            separator,
            indent,
        } => ("list", grid, Some((separator, indent))),
        BaseBody::Cards { grid } => ("cards", grid, None),
        BaseBody::Kanban { grid } => ("kanban", grid, None),
        other => panic!("{base} {view}: no rows: {other:?}"),
    };
    let table = layout == "table";
    let groups: Vec<Value> = grid
        .groups
        .iter()
        .map(|group| {
            let rows: Vec<Value> = group
                .rows
                .iter()
                .map(|row| {
                    let cells: Vec<Value> = row
                        .cells
                        .iter()
                        .zip(&grid.columns)
                        .map(|(cell, column)| {
                            json!({
                                "text": masked(&column.key, &cell.text),
                                "editable": cell.editable,
                            })
                        })
                        .collect();
                    let mut value = json!({ "path": row.path, "cells": cells });
                    if list.is_some() {
                        value["marker"] = row.marker.clone().unwrap_or_default().into();
                    }
                    if layout == "cards" {
                        value["cover"] = row.cover.clone().into();
                    }
                    value
                })
                .collect();
            json!({
                "heading": group.heading,
                "count": group.count,
                "summaries": summaries(&group.summaries, grid, table),
                "rows": rows,
            })
        })
        .collect();
    let mut value = json!({
        "base": base,
        "view": view,
        "layout": layout,
        "columns": grid
            .columns
            .iter()
            .map(|column| json!({ "key": column.key, "label": column.label }))
            .collect::<Vec<_>>(),
        "groups": groups,
        "footer": summaries(&grid.footer, grid, table),
    });
    if let Some((separator, indent)) = list {
        value["separators"] = separator.clone().into();
        value["indent_properties"] = (*indent).into();
    }
    value
}

fn check(name: &str, text: &str) {
    let dir = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let (mut shell, _) = parity(dir.path());
    let views = golden(text);
    let views = views.as_array().map_or(&[][..], Vec::as_slice);
    assert!(!views.is_empty(), "{name}: the golden lists no view");
    for expected in views {
        let base = expected["base"].as_str().unwrap_or_default();
        let view = expected["view"].as_str().unwrap_or_default();
        let shown = show(&mut shell, base, view);
        assert_matches(
            &format!("{name} {view}"),
            expected,
            &core_view(base, view, &shown),
            TIGHT,
        );
    }
}

#[test]
fn base_table_matches_desktop() {
    check("base_table", BASE_TABLE);
}

#[test]
fn base_list_and_cards_match_desktop() {
    check("base_list_and_cards", BASE_LIST_AND_CARDS);
}

fn board(shell: &TestShell) -> BaseGrid {
    match base_view(shell).body {
        BaseBody::Kanban { grid } => grid,
        other => panic!("no board: {other:?}"),
    }
}

fn front_matter(file: &Path, key: &str) -> Option<String> {
    let text = std::fs::read_to_string(file).unwrap_or_else(|error| panic!("{error}"));
    text.lines()
        .find_map(|line| line.strip_prefix(&format!("{key}: ")))
        .map(|value| value.trim_matches('"').to_owned())
}

/// The core's board shows the desktop's columns, counts, values and cards; a card moved to a
/// column holds the value the desktop's drop rule writes; a new card goes in the folder the
/// Base's filter requires (decision 12), holding its column's value.
#[test]
fn kanban_matches_desktop() {
    let expected = golden(KANBAN);
    let base = expected["base"].as_str().unwrap_or_default();
    let view = expected["view"].as_str().unwrap_or_default();
    let dir = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let (mut shell, root) = parity(dir.path());
    show(&mut shell, base, view);
    let grid = board(&shell);
    let shown = json!({
        "base": base,
        "view": view,
        "columns": grid
            .groups
            .iter()
            .map(|group| {
                let value: Value = serde_json::from_str(&group.key).unwrap_or_default();
                let drop = if group.rows.iter().any(|row| row.movable) || group.rows.is_empty() {
                    json!({ "set": "status", "value": value })
                } else {
                    Value::Null
                };
                json!({
                    "label": group.heading,
                    "count": group.count,
                    "value": value,
                    "cards": group
                        .rows
                        .iter()
                        .map(|row| json!({ "path": row.path, "draggable": row.movable }))
                        .collect::<Vec<_>>(),
                    "drop": drop,
                })
            })
            .collect::<Vec<_>>(),
        "create_folder": expected["create_folder"],
    });
    assert_matches("kanban", &expected, &shown, TIGHT);

    // Move: the first card of the first column goes to the last column, as the desktop's drop
    // rule writes it.
    let columns = expected["columns"].as_array().cloned().unwrap_or_default();
    let (first, last) = (&columns[0], &columns[columns.len() - 1]);
    let card = first["cards"][0]["path"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    let to = serde_json::to_string(&last["value"]).unwrap_or_default();
    shell.dispatch(Action::KanbanCardMoved {
        row: card.clone(),
        column: to.clone(),
    });
    assert_eq!(
        front_matter(
            &root.join(&card),
            last["drop"]["set"].as_str().unwrap_or_default()
        ),
        last["drop"]["value"].as_str().map(str::to_owned),
        "{card} moved to {to}"
    );
    let moved = board(&shell);
    let into = moved
        .groups
        .iter()
        .find(|group| group.key == to)
        .unwrap_or_else(|| panic!("no column {to}"));
    assert!(into.rows.iter().any(|row| row.path == card));

    // Create: in the last column, through the New card sheet.
    shell.dispatch(Action::KanbanColumnShown { column: to.clone() });
    shell.dispatch(Action::Command {
        id: datalith_native_core::CommandId::KanbanNewCard,
    });
    assert!(matches!(
        shell.snapshot().shell.and_then(|view| view.sheet),
        Some(SheetView::Name { .. })
    ));
    shell.dispatch(Action::SheetSubmit {
        text: "Parity card".to_owned(),
    });
    let created = root
        .join(expected["create_folder"].as_str().unwrap_or_default())
        .join("Parity card.md");
    assert!(created.exists(), "{} was not created", created.display());
    assert_eq!(
        front_matter(&created, "status"),
        last["value"].as_str().map(str::to_owned)
    );
    assert!(shell.snapshot().shell.and_then(|view| view.sheet).is_none());
}
