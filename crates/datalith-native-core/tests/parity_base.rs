//! Base parity with the desktop table, list and cards (architecture §7.4).
#![allow(
    clippy::panic,
    clippy::indexing_slicing,
    reason = "a test fails by panicking; goldens are indexed by key"
)]

mod support;

use datalith_android_ffi::{BaseAggregate, BaseColumn, BaseLayout, BasePage};
use serde_json::{Map, Value, json};
use support::{AndroidVault, TIGHT, assert_matches, golden};

const BASE_TABLE: &str = include_str!("../../../fixtures/parity/golden/base_table.json");
const BASE_LIST_AND_CARDS: &str =
    include_str!("../../../fixtures/parity/golden/base_list_and_cards.json");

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

/// The sources `Vault::query_view` moves to the front as the name column, in the order it
/// looks for them: the first displayed column with one of these sources.
const NAME_SOURCES: [&str; 3] = ["title", "file.name", "note.title"];

/// Where each golden column goes in the Android page.
///
/// The one permitted difference in column order: the old Android crate puts the name column
/// first (`Vault::query_view` in `apps/native-android/ffi/src/base.rs`), and adds a `file.name`
/// column in front when the view displays none. Every other column keeps the desktop's order.
fn android_order(columns: &[Value]) -> (Vec<usize>, bool) {
    let name = columns
        .iter()
        .position(|column| NAME_SOURCES.contains(&column["key"].as_str().unwrap_or_default()));
    let order = name
        .into_iter()
        .chain((0..columns.len()).filter(|i| Some(*i) != name))
        .collect();
    (order, name.is_none())
}

fn permuted(values: &[Value], order: &[usize]) -> Vec<Value> {
    order.iter().map(|i| values[*i].clone()).collect()
}

fn aggregate(a: &BaseAggregate) -> Value {
    json!({
        "key": a.key,
        "label": a.label,
        "title": a.operation,
        "text": masked(&a.key, &a.value),
    })
}

/// Summaries as the Android shell shows them: a table's `AggregateBand`
/// (`apps/native-android/app/src/main/java/build/mycelium/datalith/native/ui/base/Base.kt`)
/// shows one per column that has one, in column order, and nothing when there is none; lists
/// and cards list every entry.
fn summaries(aggregates: &[BaseAggregate], table: Option<&[BaseColumn]>) -> Value {
    match table {
        Some(_) if aggregates.is_empty() => json!([]),
        Some(columns) => Value::Array(
            columns
                .iter()
                .map(|column| {
                    aggregates
                        .iter()
                        .find(|a| a.key == column.key)
                        .map_or(Value::Null, aggregate)
                })
                .collect(),
        ),
        None => Value::Array(aggregates.iter().map(aggregate).collect()),
    }
}

const fn layout_name(layout: BaseLayout) -> &'static str {
    match layout {
        BaseLayout::Table => "table",
        BaseLayout::List => "list",
        BaseLayout::Cards => "cards",
        BaseLayout::Kanban => "kanban",
        BaseLayout::Graph => "graph",
    }
}

/// The golden in the Android page's shape: columns, cells and table summaries in Android's
/// column order (`android_order`), and only what the old Android crate returns.
///
/// Not compared, and where each is checked instead:
/// - list markers (`marker`), `separators` and `indent_properties`: the old crate returns none of
///   them, and its shell numbers every list row whatever the view says
///   (`BaseLayout.LIST` in `ui/base/Base.kt`). S6C moves lists into the core, whose list view
///   model carries each row's marker text; this test then compares `marker` with the golden,
///   which `datalith_vault::base::list_marker` writes as the desktop draws it.
/// - `editable`: the old crate follows the mobile edit rule (lists edit through a sheet). S6C
///   compares it against the core's rule.
fn comparable(expected: &Value) -> Value {
    let columns = expected["columns"].as_array().cloned().unwrap_or_default();
    let (order, _) = android_order(&columns);
    let table = expected["layout"] == "table";
    let reorder_summaries = |summaries: &Value| {
        let entries = summaries.as_array().cloned().unwrap_or_default();
        if table && !entries.is_empty() {
            Value::Array(permuted(&entries, &order))
        } else {
            Value::Array(entries)
        }
    };
    let mut view = expected.clone();
    if let Some(object) = view.as_object_mut() {
        object.remove("separators");
        object.remove("indent_properties");
    }
    view["columns"] = Value::Array(permuted(&columns, &order));
    view["footer"] = reorder_summaries(&expected["footer"]);
    for group in view["groups"].as_array_mut().into_iter().flatten() {
        group["summaries"] = reorder_summaries(&group["summaries"]);
        for row in group["rows"].as_array_mut().into_iter().flatten() {
            if let Some(row) = row.as_object_mut() {
                row.remove("marker");
            }
            let cells: Vec<Value> = row["cells"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|cell| cell["text"].clone())
                .collect();
            row["cells"] = Value::Array(permuted(&cells, &order));
        }
    }
    view
}

/// The Android page, with the layout the app reads from `Vault::open_base` and every column it
/// returns but the `file.name` column it adds when the view displays no name column.
fn android_view(vault: &AndroidVault, expected: &Value) -> Value {
    let base = expected["base"].as_str().unwrap_or_default();
    let view = expected["view"].as_str().unwrap_or_default();
    let views = vault
        .vault
        .open_base(base)
        .unwrap_or_else(|error| panic!("{base}: {error}"));
    let layout = views
        .iter()
        .find(|info| info.name == view)
        .map_or_else(|| panic!("{base} lists no view {view}"), |info| info.layout);
    let page: BasePage = pollster::block_on(vault.vault.query_view(base, view))
        .unwrap_or_else(|error| panic!("{base} {view}: {error}"));
    let (_, added_name) = android_order(
        expected["columns"]
            .as_array()
            .map_or(&[][..], Vec::as_slice),
    );
    let skip = usize::from(added_name);
    if added_name {
        assert_eq!(
            page.columns.first().map(|column| column.key.as_str()),
            Some("file.name"),
            "{base} {view}: the view displays no name column, so Android must add file.name first"
        );
    }
    let columns = page.columns.get(skip..).unwrap_or_default();
    let table = (layout == BaseLayout::Table).then_some(columns);
    let groups: Vec<Value> = page
        .groups
        .iter()
        .map(|group| {
            let rows: Vec<Value> = group
                .rows
                .iter()
                .map(|row| {
                    if added_name {
                        // The inserted name column becomes the row's title: it must be the stem.
                        let stem = std::path::Path::new(&row.path)
                            .file_stem()
                            .and_then(|stem| stem.to_str())
                            .unwrap_or_default();
                        assert_eq!(
                            row.cells.first().map(|cell| cell.text.as_str()),
                            Some(stem),
                            "{base} {view} {}: the added file.name cell",
                            row.path
                        );
                    }
                    let cells: Vec<Value> = columns
                        .iter()
                        .zip(row.cells.iter().skip(skip))
                        .map(|(column, cell)| masked(&column.key, &cell.text))
                        .collect();
                    assert_eq!(
                        row.cells.len(),
                        page.columns.len(),
                        "{base} {view} {}: one cell per column",
                        row.path
                    );
                    let mut value = Map::new();
                    value.insert("path".into(), row.path.clone().into());
                    value.insert("cells".into(), cells.into());
                    if layout == BaseLayout::Cards {
                        value.insert("cover".into(), row.cover.clone().into());
                    }
                    Value::Object(value)
                })
                .collect();
            json!({
                "heading": group.heading,
                "count": group.count,
                "summaries": summaries(&group.aggregates, table),
                "rows": rows,
            })
        })
        .collect();
    json!({
        "base": base,
        "view": view,
        "layout": layout_name(layout),
        "columns": columns
            .iter()
            .map(|column| json!({ "key": column.key, "label": column.label }))
            .collect::<Vec<_>>(),
        "groups": groups,
        "footer": summaries(&page.footer, table),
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
