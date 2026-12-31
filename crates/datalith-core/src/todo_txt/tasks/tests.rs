use super::{TaskDeadline, TaskFilter, TaskSort, add_task, task_view_options, tasks, toggle_task};

#[test]
fn task_identity_survives_sort_filter_and_round_trip() {
    let original = "x Old\r\n(B) Second\r\n    (A) 2026-12-01 First +example-project @work\r\n";
    let list = tasks(
        original,
        TaskFilter::Incomplete,
        "",
        TaskSort::Priority,
        false,
        "",
    );
    assert_eq!(list.rows.first().unwrap().line, 1);
    let first = list.rows.iter().find(|row| row.line == 2).unwrap();
    assert_eq!(first.tags, "+example-project @work");
    assert_eq!(first.description, "First");
    assert_eq!(first.line, 2);
    assert_eq!(list.progress, "1 of 3 complete");
    let changed = toggle_task(original, first.line, "2026-12-22");
    assert!(changed.contains("    x 2026-12-22 (A)"));
    assert_eq!(toggle_task(&changed, first.line, ""), original);
    assert_eq!(
        add_task(original.into(), "More"),
        format!("{original}More\r\n")
    );
}

#[test]
fn edit_keeps_the_parent_and_line_endings() {
    let source = "Parent\r\n    Child\r\nLast";
    assert_eq!(
        super::edit_task(source, 1, "Changed"),
        "Parent\r\n    Changed\r\nLast"
    );
    assert_eq!(super::edit_task(source, 1, "one\ntwo"), source);
}

#[test]
fn matching_descendants_keep_their_ancestors_only() {
    let source = "Root\n    Other\n    Branch\n        x Needle\nNext";
    for (filter, query) in [(TaskFilter::Completed, ""), (TaskFilter::All, "needle")] {
        let list = tasks(source, filter, "", TaskSort::FileOrder, false, query);
        assert_eq!(
            list.rows.iter().map(|row| row.line).collect::<Vec<_>>(),
            [0, 2, 3]
        );
    }
}

#[test]
fn sort_and_reverse_move_whole_task_groups() {
    let source = "Zulu\n    Alpha\n    Beta\nDelta\n    Charlie";
    for (reverse, expected) in [(false, [3, 4, 0, 1, 2]), (true, [0, 1, 2, 3, 4])] {
        let list = tasks(
            source,
            TaskFilter::All,
            "",
            TaskSort::Description,
            reverse,
            "",
        );
        assert_eq!(
            list.rows.iter().map(|row| row.line).collect::<Vec<_>>(),
            expected
        );
    }
}

#[test]
fn task_fields_splice_only_the_requested_token() {
    use super::{set_task_date, set_task_priority};
    let source = "intro\n\tx 2026-03-01 (C) 2024-02-29 😀  +Home @work  \r\nlast";
    let edited = set_task_priority(source, 1, "A").unwrap();
    assert_eq!(edited, source.replace("(C)", "(A)"));
    let edited = set_task_date(&edited, 1, "2024-01-01").unwrap();
    assert_eq!(edited, source.replace("(C) 2024-02-29", "(A) 2024-01-01"));
    let bare = set_task_priority(&set_task_date(&edited, 1, "").unwrap(), 1, "").unwrap();
    assert_eq!(bare, source.replace("(C) 2024-02-29 ", ""));
    assert_eq!(
        set_task_date(&set_task_priority(&bare, 1, "C").unwrap(), 1, "2024-02-29").unwrap(),
        source
    );
    for date in ["2025-02-29", "2024-1-01", "2024-12-01\nmore"] {
        assert!(set_task_date(source, 1, date).is_none());
    }
    assert!(set_task_priority(source, 1, "F").is_none());
    assert!(set_task_priority("x (A) 2024-01-01 hello", 0, "").is_none());
    assert!(set_task_date("x hello", 0, "2024-01-01").is_none());
    assert!(set_task_priority("  (A)  text", 0, "").is_none());
    assert_eq!(
        set_task_date("\t(A)  text  ", 0, "2024-12-01").unwrap(),
        "\t(A) 2024-12-01  text  "
    );
}

#[test]
fn task_tree_preserves_bad_lines_and_undo_checks_its_snapshot() {
    use super::{add_subtask, delete_task, tasks_collapsed, undo_task_deletion};
    let source =
        "head\nParent\r\n\r\n2025-02-29 broken\n\t\tChild\n\t\t  grand +Cafe due:tomorrow\r\nnext";
    let list = tasks_collapsed(
        source,
        TaskFilter::All,
        "",
        TaskSort::FileOrder,
        false,
        "TOMORROW",
        &[4],
    );
    assert_eq!(list.parse_errors, [3]);
    assert_eq!(
        list.rows
            .iter()
            .map(|r| (r.line, r.depth, r.has_children))
            .collect::<Vec<_>>(),
        [(1, 0, true), (4, 1, true)]
    );
    assert_eq!(
        add_subtask(source, 1, "2026-02-03", "😀").unwrap(),
        source.replacen("Parent\r\n", "Parent\r\n\t\t2026-02-03 😀\r\n", 1)
    );
    assert_eq!(
        add_subtask("x test\r\n\tparent", 1, "2026-02-03", "").unwrap(),
        "x test\r\n\tparent\r\n\t 2026-02-03 New subtask"
    );
    assert!(delete_task(source, 3).is_none());
    let deletion = delete_task(source, 1).unwrap();
    let result = "head\n\r\n2025-02-29 broken\nnext";
    assert_eq!(deletion.source, result);
    assert_eq!(undo_task_deletion(result, deletion).unwrap(), source);
    assert!(undo_task_deletion("later edit", delete_task(source, 1).unwrap()).is_none());
}

#[test]
fn task_description_preserves_metadata_and_line_bytes() {
    use super::{set_task_description, task_description};
    let source = "intro\n\tx 2026-03-01 (C) 2024-02-29 😀  due:2026-12-24 +Home @work  id:007 id:2  \r\nlast";
    assert_eq!(task_description(source, 1).unwrap(), "😀 +Home @work");
    let changed = set_task_description(source, 1, "Call +Team @office").unwrap();
    assert_eq!(
        changed,
        source
            .replace('😀', "Call")
            .replace("+Home @work", "+Team @office")
    );
    assert_eq!(
        set_task_description(source, 2, "").unwrap(),
        source.trim_end_matches("last")
    );
    assert_eq!(
        set_task_description("(B) 2026-12-23 text\r\n", 0, "").unwrap(),
        "(B) 2026-12-23\r\n"
    );
    assert_eq!(
        set_task_description("(B) 2026-12-23", 0, "Text").unwrap(),
        "(B) 2026-12-23 Text"
    );
    assert_eq!(
        set_task_description("  due:tomorrow  text id:007", 0, "two words").unwrap(),
        "  due:tomorrow  two words id:007"
    );
    assert!(set_task_description(source, 1, "a\nb").is_none());
    assert!(task_description(source, 3).is_none());
}

#[test]
fn task_description_edits_times_references_and_addresses() {
    use super::{set_task_description, task_description};
    let text = "Dentiste 14:30 Paul 16:9 Jean 3:16 mailto:a@b.fr HTTP:example.org https://a.fr";
    let source = format!("(A) {text} due:2026-12-24 rec:1w pri:A");
    assert_eq!(task_description(&source, 0).unwrap(), text);
    let revised = "Dentiste 15:00 Paul MAILTO:b@a.fr http://a.fr HTTPS:example.org";
    let changed = set_task_description(&source, 0, revised).unwrap();
    assert_eq!(changed, source.replace(text, revised));
    assert_eq!(task_description(&changed, 0).unwrap(), revised);
}

#[test]
fn task_description_keeps_phone_numbers_and_unrecognized_keys_editable() {
    use super::{set_task_description, task_description};
    let body = "Call tel:0612 12:30 rdv:14h note:oui other:42 https://example.org/a:b";
    let source = format!("(A) 2026-03-01 id:1 {body} due:today rec:1w id:2\r\n\tChild");
    assert_eq!(task_description(&source, 0).as_deref(), Some(body));
    assert_eq!(set_task_description(&source, 0, body).unwrap(), source);
    let revised = body.replace("0612", "0712").replace("other:42", "other:43");
    assert_eq!(
        set_task_description(&source, 0, &revised).unwrap(),
        source.replace(body, &revised)
    );
}

#[test]
fn undo_keeps_new_checks_and_restores_the_right_occurrence() {
    use super::{delete_task, undo_task_deletion};
    let source = "First\r\nRepeat\r\n Child\r\nRepeat\r\n";
    let deletion = delete_task(source, 1).unwrap();
    let checked = toggle_task(&deletion.source, 1, "2026-03-08");
    assert_eq!(
        undo_task_deletion(&checked, deletion).unwrap(),
        "First\r\nRepeat\r\n Child\r\nx 2026-03-08 Repeat\r\n"
    );
}

#[test]
fn task_due_preserves_the_surrounding_source() {
    use super::set_task_due;
    let original = "\t(A) Water  +home id:17  \r\nNext";
    let dated = set_task_due(original, 0, "2024-02-29").unwrap();
    let list = tasks(&dated, TaskFilter::All, "", TaskSort::FileOrder, false, "");
    assert_eq!(list.rows.first().unwrap().due, "2024-02-29");
    assert_eq!(list.rows.first().unwrap().description, "Water id:17");
    let changed = set_task_due(&dated, 0, "2026-03-08").unwrap();
    assert_eq!(changed, "\t(A) Water  +home id:17 due:2026-03-08  \r\nNext");
    assert_eq!(set_task_due(&changed, 0, "").unwrap(), original);
    assert!(set_task_due(original, 0, "2026-02-29").is_none());
}

#[test]
fn undo_the_older_task_first() {
    use super::{delete_task, undo_task_deletion};
    let original = "Task one\nTask two\nTask three\n";
    let two = delete_task(original, 1).unwrap();
    let three = delete_task(&two.source, 1).unwrap();
    let first = undo_task_deletion(&three.source, two).unwrap();
    assert_eq!(first, "Task one\nTask two\n");
    assert_eq!(undo_task_deletion(&first, three).unwrap(), original);
}

#[test]
fn deadlines_and_priority_keep_the_original_task_lines_and_parents() {
    let source = "(A) Later due:2027-01-21\n(B) Parent\n  (A) Child due:2027-01-02\n(B) Other due:2027-01-04\n(A) First due:2027-01-09\nx (A) Already done";
    let list = tasks(
        source,
        TaskFilter::Incomplete,
        "A",
        TaskSort::DueDate,
        false,
        "",
    );
    assert_eq!(
        list.rows.iter().map(|r| r.line).collect::<Vec<_>>(),
        [4, 0, 1, 2]
    );
}

#[test]
fn task_deadlines_use_the_local_day_and_exclusive_end() {
    use TaskDeadline::{All, Later, Month, Overdue, Today, Undated, Week};
    for (preset, from, before, undated) in [
        (All, "", "", false),
        (Overdue, "", "2023-12-31", false),
        (Today, "2023-12-31", "2024-01-01", false),
        (Week, "2023-12-31", "2024-01-07", false),
        (Month, "2023-12-01", "2024-01-01", false),
        (Later, "2024-01-01", "", false),
        (Undated, "", "", true),
    ] {
        let options = task_view_options("+p".into(), "@c".into(), preset, "2023-12-31", true);
        assert_eq!(
            (
                options.due_from.as_str(),
                options.due_before.as_str(),
                options.undated
            ),
            (from, before, undated),
            "{preset:?}"
        );
        assert_eq!(options.project, "+p");
        assert_eq!(options.context, "@c");
        assert!(options.done_last);
    }
}

#[test]
fn task_deadlines_roll_over_february_and_weekends() {
    use TaskDeadline::{Month, Today, Week};
    for (preset, today, before) in [
        (Today, "2024-02-28", "2024-02-29"),
        (Today, "2024-02-29", "2024-03-01"),
        (Today, "2025-02-28", "2025-03-01"),
        (Month, "2024-02-01", "2024-03-01"),
        (Month, "2100-02-01", "2100-03-01"),
        (Week, "2024-02-24", "2024-03-02"),
        (Week, "2026-03-08", "2026-03-15"),
        (Today, "2025-02-29", ""),
        (Week, "9999-12-31", ""),
    ] {
        let options = task_view_options(String::new(), String::new(), preset, today, false);
        assert_eq!(options.due_before, before, "{preset:?} on {today}");
    }
}

#[test]
fn append_subtask_uses_the_last_descendant_and_first_sibling_indent() {
    use super::{TaskInput, append_subtask, subtask_position};
    let input = TaskInput {
        title: "(A) Café rec:1w".into(),
        priority: "B".into(),
        project: "Été".into(),
        ..TaskInput::default()
    };
    let child = "(A) 2027-01-01 Café rec:1w +Été";
    for (source, parent, line, expected) in [
        ("Parent", 0, 1, format!("Parent\n {child}")),
        ("Parent\nNext\n", 0, 1, format!("Parent\n {child}\nNext\n")),
        (
            "Root\r\n\tParent",
            1,
            2,
            format!("Root\r\n\tParent\r\n\t {child}"),
        ),
        (
            "Root\r\n\tA\r\n\t\tB",
            0,
            3,
            format!("Root\r\n\tA\r\n\t\tB\r\n\t{child}"),
        ),
        (
            "Root\r\n  A\r\n\r\n2025-02-29 bad\r\n    B\r\n\r\nNext",
            0,
            5,
            format!("Root\r\n  A\r\n\r\n2025-02-29 bad\r\n    B\r\n  {child}\r\n\r\nNext"),
        ),
        (
            "Root\n  A\n    B\n  C\n",
            1,
            3,
            format!("Root\n  A\n    B\n    {child}\n  C\n"),
        ),
    ] {
        let change = append_subtask(source, parent, "2027-01-01", &input).unwrap();
        assert_eq!(subtask_position(source, parent), Some(line));
        assert_eq!(change.line, line);
        assert_eq!(change.source, expected);
    }
    assert!(append_subtask("Root", 1, "2027-01-01", &input).is_none());
    assert!(append_subtask("Root", 0, "invalid", &input).is_none());
}
