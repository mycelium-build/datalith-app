//! Base parity with the desktop table, list and cards (architecture §7.4).
#![allow(
    clippy::panic,
    clippy::indexing_slicing,
    reason = "a test fails by panicking; goldens are indexed by key"
)]

mod support;

use datalith_android_ffi::{BaseAggregate, BasePage};
use serde_json::{Map, Value, json};
use support::{AndroidVault, TIGHT, assert_matches, golden};

const BASE_TABLE: &str = include_str!("../../../fixtures/parity/golden/base_table.json");
const BASE_LIST_AND_CARDS: &str =
    include_str!("../../../fixtures/parity/golden/base_list_and_cards.json");

/// What a golden holds in place of a file time: `datalith_parity::desktop::MASKED_TIME`.
const MASKED_TIME: &str = "<time>";

fn masked(key: &str, text: &str) -> Value {
    if matches!(key, "file.mtime" | "file.ctime") {
        MASKED_TIME.into()
    } else {
        text.into()
    }
}

fn summaries(aggregates: &[BaseAggregate]) -> Value {
    Value::Array(
        aggregates
            .iter()
            .map(|a| {
                json!({
                    "key": a.key,
                    "label": a.label,
                    "title": a.operation,
                    "text": masked(&a.key, &a.value),
                })
            })
            .collect(),
    )
}

/// The parts of a desktop view the old Android crate exposes:
/// - list markers, separators and indentation are drawn by the Android shell, not returned;
/// - whether a cell edits inline follows the mobile rule (lists edit through a sheet), so only
///   the cell text is compared.
fn comparable(view: &Value) -> Value {
    let mut view = view.clone();
    if let Some(object) = view.as_object_mut() {
        object.remove("separators");
        object.remove("indent_properties");
    }
    for group in view["groups"].as_array_mut().into_iter().flatten() {
        for row in group["rows"].as_array_mut().into_iter().flatten() {
            if let Some(row) = row.as_object_mut() {
                row.remove("marker");
            }
            for cell in row["cells"].as_array_mut().into_iter().flatten() {
                let text = cell["text"].clone();
                *cell = text;
            }
        }
    }
    view
}

/// The Android page in the golden's shape. Android puts the name column first; columns are
/// matched by key and listed in the desktop's order.
fn android_view(vault: &AndroidVault, expected: &Value) -> Value {
    let base = expected["base"].as_str().unwrap_or_default();
    let view = expected["view"].as_str().unwrap_or_default();
    let page: BasePage = pollster::block_on(vault.vault.query_view(base, view))
        .unwrap_or_else(|error| panic!("{base} {view}: {error}"));
    let keys: Vec<String> = expected["columns"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|column| column["key"].as_str().map(str::to_owned))
        .collect();
    let positions: Vec<Option<usize>> = keys
        .iter()
        .map(|key| page.columns.iter().position(|column| &column.key == key))
        .collect();
    let columns: Vec<Value> = positions
        .iter()
        .zip(&keys)
        .map(|(position, key)| {
            position.and_then(|i| page.columns.get(i)).map_or_else(
                || json!({ "key": key, "label": null }),
                |column| json!({ "key": column.key, "label": column.label }),
            )
        })
        .collect();
    let cards = expected["layout"] == "cards";
    let groups: Vec<Value> = page
        .groups
        .iter()
        .map(|group| {
            let rows: Vec<Value> = group
                .rows
                .iter()
                .map(|row| {
                    let cells: Vec<Value> = positions
                        .iter()
                        .zip(&keys)
                        .map(|(position, key)| {
                            position
                                .and_then(|i| row.cells.get(i))
                                .map_or(Value::Null, |cell| masked(key, &cell.text))
                        })
                        .collect();
                    let mut value = Map::new();
                    value.insert("path".into(), row.path.clone().into());
                    value.insert("cells".into(), cells.into());
                    if cards {
                        value.insert("cover".into(), row.cover.clone().into());
                    }
                    Value::Object(value)
                })
                .collect();
            json!({
                "heading": group.heading,
                "count": group.count,
                "summaries": summaries(&group.aggregates),
                "rows": rows,
            })
        })
        .collect();
    json!({
        "base": base,
        "view": view,
        "layout": expected["layout"],
        "columns": columns,
        "groups": groups,
        "footer": summaries(&page.footer),
    })
}

fn check(name: &str, text: &str, grant: &str) {
    let vault = AndroidVault::parity(grant);
    let views = golden(text);
    let views = views.as_array().map_or(&[][..], Vec::as_slice);
    assert!(!views.is_empty(), "{name}: the golden lists no view");
    for expected in views {
        assert_matches(
            &format!("{name} {}", expected["view"]),
            &comparable(expected),
            &android_view(&vault, expected),
            TIGHT,
        );
    }
}

#[test]
fn base_table_matches_desktop() {
    check("base_table", BASE_TABLE, "base-table");
}

#[test]
fn base_list_and_cards_match_desktop() {
    check(
        "base_list_and_cards",
        BASE_LIST_AND_CARDS,
        "base-list-and-cards",
    );
}
