use super::*;

const TOUR: &str = include_str!("../../../../../docs/vault/Tour.todotxt");

fn visible(query: TodoQuery) -> Vec<i32> {
    query_todo(TOUR, query).unwrap().visible
}

#[test]
fn tour_round_trip_and_physical_lines() {
    for source in [
        TOUR.to_owned(),
        format!("\r\n{}\r\n", TOUR.trim_end().replace('\n', "  \r\n")),
    ] {
        let tasks = parse_todo(&source).unwrap();
        assert_eq!(tasks.len(), 9);
        let task = &tasks[1];
        assert_eq!(task.projects, ["+datalith-docs"]);
        assert_eq!(task.contexts, ["@welcome"]);
        assert_eq!(tasks[3].children, [4]);
        assert_eq!(tasks[4].depth, 1);
        assert_eq!(tasks[4].contexts, ["@guide"]);
        assert_eq!(
            source.lines().nth(task.line as usize).unwrap().trim(),
            format!("(A) {}", task.description)
        );
        let unchanged = edit_todo(
            &source,
            Some(task.id),
            TodoEdit::SetText {
                text: task.description.clone(),
            },
        )
        .unwrap();
        assert_eq!(unchanged.text, source);
    }
    assert!(parse_todo("\n  \r\n").unwrap().is_empty());
}

#[test]
fn tour_filters_search_and_expansion() {
    use TodoStatus::*;
    for (status, ids) in [
        (All, vec![0, 1, 2, 3, 4, 5, 6, 7, 8]),
        (Incomplete, vec![1, 2, 3, 4, 5, 6, 7, 8]),
        (Completed, vec![0]),
    ] {
        assert_eq!(
            visible(TodoQuery {
                status,
                ..Default::default()
            }),
            ids
        );
    }
    for (p, ids) in [("A", vec![1]), ("B", vec![2]), ("C", vec![3])] {
        assert_eq!(
            visible(TodoQuery {
                priority: Some(p.into()),
                ..Default::default()
            }),
            ids
        );
    }
    assert_eq!(
        visible(TodoQuery {
            tags: vec!["@welcome".into(), "+datalith-docs".into()],
            ..Default::default()
        }),
        [1]
    );
    let query = TodoQuery {
        search: "OVERVIEW".into(),
        ..Default::default()
    };
    assert_eq!(visible(query.clone()), [3, 4]);
    assert_eq!(
        visible(TodoQuery {
            collapsed: vec![3],
            ..query
        }),
        [3]
    );
    let page = query_todo(TOUR, TodoQuery::default()).unwrap();
    assert_eq!(page.completed, 1);
    assert_eq!(
        page.tags
            .iter()
            .find(|t| t.token == "@guide")
            .unwrap()
            .count,
        3
    );
    assert!(
        visible(TodoQuery {
            status: Completed,
            priority: Some("A".into()),
            ..Default::default()
        })
        .is_empty()
    );
}

#[test]
fn tour_desktop_orders_keep_root_groups_and_stable_ties() {
    use TodoSort::*;
    for (sort, asc, desc) in [
        (
            Priority,
            [1, 2, 3, 4, 5, 6, 7, 8, 0],
            [0, 8, 7, 6, 5, 3, 4, 2, 1],
        ),
        (
            Date,
            [0, 1, 2, 3, 4, 5, 6, 7, 8],
            [0, 1, 2, 3, 4, 5, 6, 7, 8],
        ),
        (
            Description,
            [5, 2, 6, 7, 0, 1, 8, 3, 4],
            [3, 4, 8, 1, 0, 7, 6, 2, 5],
        ),
        (
            Project,
            [0, 2, 3, 4, 5, 6, 7, 8, 1],
            [1, 0, 2, 3, 4, 5, 6, 7, 8],
        ),
        (
            Context,
            [6, 7, 8, 5, 2, 3, 4, 0, 1],
            [0, 1, 2, 3, 4, 5, 6, 7, 8],
        ),
    ] {
        for (reverse, ids) in [(false, asc), (true, desc)] {
            assert_eq!(
                visible(TodoQuery {
                    sort,
                    reverse,
                    ..Default::default()
                }),
                ids
            );
        }
    }
    let dated = edit_todo(
        TOUR,
        Some(2),
        TodoEdit::SetDate {
            date: Some("2025-01-03".into()),
        },
    )
    .unwrap()
    .text;
    for (reverse, position) in [(false, 0), (true, 8)] {
        assert_eq!(
            query_todo(
                &dated,
                TodoQuery {
                    reverse,
                    ..Default::default()
                }
            )
            .unwrap()
            .visible[position],
            2
        );
    }
}

#[test]
fn tour_edits_preserve_unedited_lines() {
    let source = format!("{}\r\n", TOUR.trim_end().replace('\n', "\r\n"));
    let mut text = source.clone();
    for suffix in ["first", "second", "third"] {
        text = edit_todo(
            &text,
            None,
            TodoEdit::Add {
                text: suffix.into(),
            },
        )
        .unwrap()
        .text;
        let added = parse_todo(&text).unwrap().pop().unwrap();
        assert_eq!(added.description, suffix);
        assert!(added.creation_date.is_some());
    }
    assert!(text.starts_with(&source));
    let edit = |s: &str, action| edit_todo(s, Some(9), action).unwrap().text;
    text = edit(&text, TodoEdit::Toggle);
    assert!(parse_todo(&text).unwrap()[9].done);
    text = edit(&text, TodoEdit::Toggle);
    assert!(!parse_todo(&text).unwrap()[9].done);
    text = edit(
        &text,
        TodoEdit::SetText {
            text: "Walk\n+long-project @outside".into(),
        },
    );
    assert_eq!(
        parse_todo(&text).unwrap()[9].description,
        "Walk +long-project @outside"
    );
    for (action, expected) in [
        (
            TodoEdit::SetPriority {
                priority: Some("B".into()),
            },
            Some("B"),
        ),
        (TodoEdit::PriorityUp, Some("A")),
        (TodoEdit::PriorityDown, Some("B")),
        (TodoEdit::SetPriority { priority: None }, None),
        (TodoEdit::PriorityUp, Some("E")),
    ] {
        text = edit(&text, action);
        assert_eq!(parse_todo(&text).unwrap()[9].priority.as_deref(), expected);
    }
    for date in [Some("2024-02-29"), None] {
        text = edit(
            &text,
            TodoEdit::SetDate {
                date: date.map(String::from),
            },
        );
        assert_eq!(parse_todo(&text).unwrap()[9].creation_date.as_deref(), date);
    }
    let child = edit_todo(&text, Some(9), TodoEdit::AddSubtask).unwrap();
    assert_eq!(child.focus, Some(10));
    let tasks = parse_todo(&child.text).unwrap();
    assert_eq!(tasks[9].children, [10]);
    assert_eq!(tasks[10].description, "New subtask");
    assert_eq!(tasks[10].depth, 1);
    assert!(child.text.starts_with(&source));
    let deleted = edit_todo(&child.text, Some(9), TodoEdit::Delete).unwrap();
    assert_eq!(parse_todo(&deleted.text).unwrap().len(), 11);
    assert_eq!(
        undo_todo_delete(&deleted.text, deleted.deletion.unwrap()).unwrap(),
        child.text
    );
}

#[test]
fn invalid_edit_or_stale_undo_cannot_overwrite_content() {
    assert!(edit_todo(TOUR, Some(-1), TodoEdit::Toggle).is_err());
    assert!(edit_todo(TOUR, Some(9), TodoEdit::Delete).is_err());
    assert!(
        edit_todo(
            TOUR,
            Some(0),
            TodoEdit::SetDate {
                date: Some("2025-02-29".into())
            }
        )
        .is_err()
    );
    let deletion = edit_todo(TOUR, Some(3), TodoEdit::Delete)
        .unwrap()
        .deletion
        .unwrap();
    assert!(undo_todo_delete("externally changed", deletion).is_err());
}

#[test]
fn conventional_filename_is_recognized_and_indexed() {
    use datalith_core::file_types::{FileKind, registered_file_types};
    for name in ["notes/todo.txt", "notes/TODO.TXT", "notes/Tour.todotxt"] {
        let path = std::path::Path::new(name);
        assert_eq!(
            crate::ANDROID_FILE_TYPES.kind(path),
            Some(FileKind::TodoTxt)
        );
        assert!(crate::ANDROID_FILE_TYPES.is_tracked(path));
    }
    assert!(
        crate::ANDROID_FILE_TYPES
            .kind(std::path::Path::new("other.txt"))
            .is_none()
    );
    assert!(!registered_file_types().is_tracked(std::path::Path::new("todo.txt")));
}

#[test]
fn extension_text_survives_edits_and_ambiguous_dates_leave_source_intact() {
    let source = "@home Réviser le plan due:2026-03-01";
    let change = edit_todo(
        source,
        Some(0),
        TodoEdit::SetPriority {
            priority: Some("A".into()),
        },
    )
    .unwrap();
    assert_eq!(change.text, format!("(A) {source}"));
    assert_eq!(
        parse_todo(&change.text).unwrap()[0].due.as_deref(),
        Some("2026-03-01")
    );
    assert!(
        edit_todo(
            TOUR,
            Some(0),
            TodoEdit::SetDate {
                date: Some("2026-11-30".into())
            }
        )
        .is_err()
    );
}

#[test]
fn captured_tour_orders_with_the_dated_task_and_collapsed_parent() {
    // The sort screenshots have one extra B task and the Overview subtask folded.
    let source = format!(
        "{}\n(B) 2026-10-15 Capture a release checklist +mobile @desk",
        TOUR.trim_end()
    );
    use TodoSort::*;
    for (sort, asc, desc) in [
        (
            Priority,
            [1, 2, 9, 3, 5, 6, 7, 8, 0],
            [0, 8, 7, 6, 5, 3, 2, 9, 1],
        ),
        (
            Date,
            [9, 0, 1, 2, 3, 5, 6, 7, 8],
            [0, 1, 2, 3, 5, 6, 7, 8, 9],
        ),
        (
            Description,
            [9, 5, 2, 6, 7, 0, 1, 8, 3],
            [3, 8, 1, 0, 7, 6, 2, 5, 9],
        ),
        (
            Project,
            [0, 2, 3, 5, 6, 7, 8, 1, 9],
            [9, 1, 0, 2, 3, 5, 6, 7, 8],
        ),
        (
            Context,
            [6, 7, 8, 9, 5, 2, 3, 0, 1],
            [0, 1, 2, 3, 5, 9, 6, 7, 8],
        ),
    ] {
        for (reverse, ids) in [(false, asc), (true, desc)] {
            let query = TodoQuery {
                sort,
                reverse,
                collapsed: vec![3],
                ..Default::default()
            };
            assert_eq!(query_todo(&source, query).unwrap().visible, ids);
        }
    }
}
