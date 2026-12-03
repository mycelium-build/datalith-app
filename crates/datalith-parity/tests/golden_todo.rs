//! The desktop's todo list over the docs vault's `Tour.todotxt` (architecture §7.4): which tasks
//! each filter, sort and search shows, in order, as `datalith-ui` opens the file.

use anyhow::Result;
use datalith_parity::golden::{self, Tolerance};
use datalith_ui::todo_txt::{FilterKind, SortKind, TodoTxtWorkspace, WorkspaceFile};
use serde_json::{Map, Value, json};

/// The searches pinned: a word, a context, a project, a priority, a date-less miss.
const QUERIES: [&str; 5] = ["explore", "@guide", "+datalith", "(c)", "nothing matches"];

fn open() -> TodoTxtWorkspace {
    let tour = datalith_vault::testing::DOCUMENTATION
        .root()
        .join("Tour.todotxt");
    TodoTxtWorkspace::open(&tour)
}

fn order(workspace: &TodoTxtWorkspace) -> Value {
    json!(
        workspace
            .visible_tasks()
            .iter()
            .map(|(index, _)| index)
            .collect::<Vec<_>>()
    )
}

fn sort_key(sort: SortKind, descending: bool) -> String {
    format!(
        "{}{}",
        sort.label(),
        if descending { " descending" } else { "" }
    )
}

/// Every filter, every sort in both directions, and the pinned searches, by task index.
#[test]
fn captured_tour_orders() -> Result<()> {
    let mut workspace = open();
    let mut filters = Map::new();
    for filter in FilterKind::ALL {
        workspace.set_filter(*filter);
        filters.insert(filter.label().to_owned(), order(&workspace));
    }
    workspace.set_filter(FilterKind::All);
    let mut sorts = Map::new();
    for sort in SortKind::ALL {
        for descending in [false, true] {
            workspace.set_sort(Some(*sort));
            if workspace.sort_descending() != descending {
                workspace.toggle_sort_direction();
            }
            sorts.insert(sort_key(*sort, descending), order(&workspace));
        }
    }
    workspace.set_sort(Some(SortKind::DateCreated));
    if workspace.sort_descending() {
        workspace.toggle_sort_direction();
    }
    let mut searches = Map::new();
    for query in QUERIES {
        workspace.set_search_query(query.to_owned());
        searches.insert(query.to_owned(), order(&workspace));
    }
    workspace.set_search_query(String::new());
    let tasks: Vec<Value> = workspace
        .tasks()
        .iter()
        .map(|task| json!(task.description))
        .collect();
    let actual = json!({
        "tasks": tasks,
        "filters": Value::Object(filters),
        "sorts": Value::Object(sorts),
        "searches": Value::Object(searches),
    });
    golden::check("todo_tour", &actual, Tolerance::TIGHT)
}
