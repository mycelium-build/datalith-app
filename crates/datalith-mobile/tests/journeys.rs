#![allow(clippy::tests_outside_test_module, clippy::unwrap_used)]
use datalith_mobile::{
    BlockContent, InlineStyle, NoteValue, TextKey, add_task, child_name, documentation_catalog,
    documentation_file, documentation_paths, file_tree, link_path, tasks, toggle_task,
};

#[test]
fn browse_real_documentation() {
    let files = documentation_paths();
    let entries = file_tree(files.clone(), vec!["empty".into()]);
    assert!(entries.iter().any(|e| e.folder && e.path == "formats"));
    assert!(entries.iter().any(|e| e.folder && e.path == "empty"));
    let path = link_path(&files, "Welcome.md", "formats/Markdown").unwrap();
    let root = std::env::temp_dir().join(format!("documentation-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    datalith_mobile::start(root.to_string_lossy().into_owned());
    let catalog = documentation_catalog().unwrap();
    let note = catalog.reader(&path, &documentation_file(&path).unwrap());
    assert!(note.properties.iter().any(|p| p.name == "category"
        && matches!(p.values.as_slice(), [NoteValue::Text {value}] if value == "format")));
    assert!(note.headings.iter().any(|p| p.level == 1));
    assert!(note.blocks.iter().any(|block| {
        match &block.content {
            BlockContent::Paragraph { spans } | BlockContent::Heading { spans, .. } => spans
                .iter()
                .any(|span| span.styles.contains(&InlineStyle::Code)),
            _ => false,
        }
    }));
    drop(catalog);
    std::fs::remove_dir_all(root).unwrap();
    assert!(documentation_file("../Cargo.toml").is_none());
}
#[test]
fn creation_stays_inside_the_folder() {
    assert_eq!(
        child_name(TextKey::NewNote, "Note").as_deref(),
        Some("Note.md")
    );
    for name in ["..", "../escape", "a/b", " ", "a\\b"] {
        assert!(child_name(TextKey::NewFolder, name).is_none());
    }
}
#[test]
fn task_identity_survives_sort_filter_and_round_trip() {
    let original = "x Old\r\n(B) Second\r\n    (A) 2026-12-01 First +example-project @work\r\n";
    let list = tasks(
        original,
        TextKey::Incomplete,
        "",
        TextKey::Priority,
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
        datalith_mobile::edit_task(source, 1, "Changed"),
        "Parent\r\n    Changed\r\nLast"
    );
    assert_eq!(datalith_mobile::edit_task(source, 1, "one\ntwo"), source);
}

#[test]
fn links_decode_once_and_stay_within_the_vault() {
    let files = [
        "A B.md",
        "d/A B.md",
        "d/A%20B.md",
        "d/é.md",
        "other/Else.md",
    ]
    .map(String::from);
    let resolve = |target| link_path(&files, "d/from.md", target);
    assert_eq!(resolve("A%20B").as_deref(), Some("d/A B.md"));
    assert_eq!(resolve("./%C3%A9.md#heading").as_deref(), Some("d/é.md"));
    assert_eq!(resolve("../A%20B|alias").as_deref(), Some("A B.md"));
    assert_eq!(resolve("A%2520B").as_deref(), Some("d/A%20B.md"));
    for target in [
        "./Else",
        "../../A B",
        "../../../A B",
        "%2e%2e/%2e%2e/A B",
        "..\\..\\A B",
        "/A B",
        "%2fA B",
    ] {
        assert_eq!(resolve(target), None, "{target}");
    }
}

#[test]
fn only_todotxt_opens_as_tasks() {
    let entries = file_tree(vec!["todo.txt".into(), "list.todotxt".into()], vec![]);
    assert!(
        entries
            .iter()
            .any(|e| e.path == "todo.txt" && !e.readable && e.icon == "file")
    );
    assert!(
        entries
            .iter()
            .any(|e| e.path == "list.todotxt" && e.readable && e.icon == "todo")
    );
}

#[test]
fn matching_descendants_keep_their_ancestors_only() {
    let source = "Root\n    Other\n    Branch\n        x Needle\nNext";
    for (filter, query) in [(TextKey::Completed, ""), (TextKey::All, "needle")] {
        let list = tasks(source, filter, "", TextKey::FileOrder, false, query);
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
        let list = tasks(source, TextKey::All, "", TextKey::Description, reverse, "");
        assert_eq!(
            list.rows.iter().map(|row| row.line).collect::<Vec<_>>(),
            expected
        );
    }
}

#[test]
fn task_fields_splice_only_the_requested_token() {
    use datalith_mobile::{set_task_date, set_task_priority};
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
    use datalith_mobile::{add_subtask, delete_task, tasks_collapsed, undo_task_deletion};
    let source =
        "head\nParent\r\n\r\n2025-02-29 broken\n\t\tChild\n\t\t  grand +Cafe due:tomorrow\r\nnext";
    let list = tasks_collapsed(
        source,
        TextKey::All,
        "",
        TextKey::FileOrder,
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
fn edits_use_utf16_and_keep_the_original_bytes_outside_the_range() {
    use datalith_mobile::{NoteFormat, continue_list, format_selection};
    let source = "A😀é\r\nend";
    let bold = format_selection(source.into(), 1, 4, NoteFormat::Bold).unwrap();
    assert_eq!(
        (&*bold.source, bold.start, bold.end),
        ("A**😀é**\r\nend", 3, 6)
    );
    let plain = format_selection(bold.source, 1, 8, NoteFormat::Bold).unwrap();
    assert_eq!(plain.source, source);
    assert!(format_selection(source.into(), 2, 4, NoteFormat::Italic).is_none());
    assert!(format_selection(source.into(), 4, 1, NoteFormat::Italic).is_none());
    assert_eq!(
        format_selection(source.into(), 1, 1, NoteFormat::WikiLink)
            .unwrap()
            .source,
        "A[[]]😀é\r\nend"
    );
    let list = continue_list("- [X] 😀\r\n- end".into(), 8).unwrap();
    assert_eq!(
        (&*list.source, list.start, list.end),
        ("- [X] 😀\r\n- [ ] \r\n- end", 16, 16)
    );
    assert_eq!(continue_list("- ".into(), 2).unwrap().source, "");
    assert!(continue_list("plain".into(), 5).is_none());
}

#[test]
fn link_composition_preserves_provider_names_and_rejects_twins() {
    let nfd = "notes/Re\u{301}union.md";
    let nfc = "notes/Réunion.md";
    for (name, target) in [(nfd, "Réunion"), (nfc, "Re\u{301}union")] {
        assert_eq!(
            link_path(&[name.into()], "notes/A.md", target).as_deref(),
            Some(name)
        );
        let twins = [nfd.to_owned(), nfc.to_owned()];
        assert_eq!(link_path(&twins, "notes/A.md", target), None);
        assert_eq!(link_path(&twins, "A.md", &format!("notes/{target}")), None);
    }
}

#[test]
fn lists_move_once_with_children_and_keep_the_selection() {
    use datalith_mobile::{indent_list, list_indentation};
    let text = "🌲\r\n\r\n- first\r\n- second\r\n  - child\r\n    extended\r\n- last";
    let at = |s: &str| u32::try_from(text.split_once(s).unwrap().0.encode_utf16().count()).unwrap();
    let first = at("first");
    let start = at("second");
    let end = at("- last");
    let top = list_indentation(text, first, first);
    assert!(!top.can_indent && !top.can_outdent);
    let next = list_indentation(text, start, end);
    assert!(next.can_indent && !next.can_outdent);
    assert!(indent_list(text.into(), 1, 1, false).is_none());
    let change = indent_list(text.into(), start, end, false).unwrap();
    assert_eq!(
        change.source,
        "🌲\r\n\r\n- first\r\n  - second\r\n    - child\r\n      extended\r\n- last"
    );
    assert_eq!(
        (change.start, change.end),
        (start.saturating_add(2), end.saturating_add(6))
    );
    let back = indent_list(change.source, change.start, change.end, true).unwrap();
    assert_eq!(
        (back.source, back.start, back.end),
        (text.into(), start, end)
    );
    let tabs = "- first\n\t- child\n- second\n\t- descendant\n- last\n";
    let change = indent_list(tabs.into(), 20, 20, false).unwrap();
    assert_eq!(
        change.source,
        "- first\n\t- child\n\t- second\n\t\t- descendant\n- last\n"
    );
    assert_eq!(
        indent_list(change.source, change.start, change.end, true)
            .unwrap()
            .source,
        tabs
    );
    let ordered = "5. first\n8. second\n9. third\n";
    let change = indent_list(ordered.into(), 13, 27, false).unwrap();
    assert_eq!(change.source, "5. first\n   8. second\n   9. third\n");
    assert!(indent_list("~~~\n- a\n- b\n~~~".into(), 10, 10, false).is_none());
    assert!(indent_list("plain".into(), 0, 3, true).is_none());
    assert!(indent_list("- a\n- b".into(), 0, 7, false).is_none());
}

#[test]
fn active_styles_follow_markdown_and_utf16_selections() {
    use datalith_mobile::active_styles;
    let text = "---\r\nkey: '**hidden**'\r\n---\r\n# 🌲 **one *both* [[Réunion|alias]]** plain\r\n\r\n- [x] parent\r\n  - child\r\n- [ ] second\r\n\r\n`**literal**` [ordinary](Page)";
    let pos = |needle: &str| {
        u32::try_from(text.split_once(needle).unwrap().0.encode_utf16().count()).unwrap()
    };
    let at = |s| active_styles(text, pos(s), pos(s));
    assert!(!at("hidden").bold);
    let nested = at("both");
    assert!(nested.bold && nested.italic && nested.heading && !nested.link);
    let alias = at("alias");
    assert!(alias.link && alias.bold && !alias.italic);
    assert!(at("ordinary").link);
    assert!(!at("literal").bold);
    assert!(!at("**one").bold);
    assert!(!at(" plain").bold);
    assert!(!active_styles(text, pos("one"), pos("plain")).bold);
    assert!(active_styles(text, pos("one"), pos(" plain")).heading);
    let parent = at("parent");
    assert!(parent.list && parent.task);
    let child = at("child");
    assert!(child.list && !child.task);
    assert!(at("second").task);
    let broken = active_styles(text, pos("🌲").saturating_add(1), pos("one"));
    assert!(!broken.heading && !broken.bold);
    assert!(active_styles("- last", 6, 6).list);
    assert!(!active_styles("- last\n", 7, 7).list);
    assert!(!active_styles("~~~\n- [x] code\n~~~", 11, 11).task);
}

#[test]
fn typed_names_drop_outer_spaces_before_adding_extensions() {
    for kind in [
        TextKey::NewNote,
        TextKey::NewFolder,
        TextKey::NewTasks,
        TextKey::NewBase,
    ] {
        assert_eq!(child_name(kind, "Report "), child_name(kind, "Report"));
        assert!(child_name(kind, "Report ").is_some_and(|name| !name.contains(' ')));
    }
}

#[test]
fn typed_names_and_existing_leaf_names_have_distinct_rules() {
    use datalith_mobile::{has_refused_name_character, invalid_name_text};
    for name in ["Café", "  Note", "Report ", "July 12.05", "📁"] {
        assert_eq!(invalid_name_text(name), None);
        assert!(child_name(TextKey::NewNote, name).is_some());
        assert!(!has_refused_name_character(name));
    }
    for (name, reason) in [
        ("", "Enter a name."),
        ("   ", "Enter a name."),
        ("  .hidden", "A name cannot start with a dot."),
        ("Report.", "A name cannot end with a dot."),
        ("Report. ", "A name cannot end with a dot."),
    ] {
        assert_eq!(invalid_name_text(name).as_deref(), Some(reason));
        assert_eq!(child_name(TextKey::NewNote, name), None);
        assert!(!has_refused_name_character(name));
    }
    for bad in "/\\\"*:<>?|".chars() {
        let name = format!("a{bad}b");
        assert_eq!(
            invalid_name_text(&name),
            Some(format!("A name cannot contain “{bad}”."))
        );
        assert!(has_refused_name_character(&name));
        assert_eq!(child_name(TextKey::NewFolder, &name), None);
    }
    for invalid in ["\tA", "A\n", "A\u{85}", "\u{7f}"] {
        assert_eq!(
            invalid_name_text(invalid).as_deref(),
            Some("A name cannot contain a control character.")
        );
        assert!(has_refused_name_character(invalid));
        assert_eq!(child_name(TextKey::NewFolder, invalid), None);
    }
}

#[test]
fn shared_recovery_and_graph_labels() {
    for (key, expected) in [
        (
            TextKey::DamagedDraft,
            "A damaged draft was set aside. You can export it.",
        ),
        (TextKey::Folder, "Folder"),
        (TextKey::Vault, "Vault"),
        (TextKey::ZoomIn, "Zoom in"),
        (TextKey::ZoomOut, "Zoom out"),
        (TextKey::HighlightNode, "Highlight node"),
        (TextKey::MoveNodeLeft, "Move node left"),
        (TextKey::MoveNodeRight, "Move node right"),
        (TextKey::MoveNodeUp, "Move node up"),
        (TextKey::MoveNodeDown, "Move node down"),
    ] {
        assert_eq!(datalith_mobile::text(key), expected);
    }
}

#[test]
fn task_description_preserves_metadata_and_line_bytes() {
    use datalith_mobile::{set_task_description, task_description};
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
    use datalith_mobile::{set_task_description, task_description};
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
    use datalith_mobile::{set_task_description, task_description};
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
    use datalith_mobile::{delete_task, undo_task_deletion};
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
    use datalith_mobile::set_task_due;
    let original = "\t(A) Water  +home id:17  \r\nNext";
    let dated = set_task_due(original, 0, "2024-02-29").unwrap();
    let list = tasks(&dated, TextKey::All, "", TextKey::FileOrder, false, "");
    assert_eq!(list.rows.first().unwrap().due, "2024-02-29");
    assert_eq!(list.rows.first().unwrap().description, "Water id:17");
    let changed = set_task_due(&dated, 0, "2026-03-08").unwrap();
    assert_eq!(changed, "\t(A) Water  +home id:17 due:2026-03-08  \r\nNext");
    assert_eq!(set_task_due(&changed, 0, "").unwrap(), original);
    assert!(set_task_due(original, 0, "2026-02-29").is_none());
}

#[test]
fn undo_the_older_task_first() {
    use datalith_mobile::{delete_task, undo_task_deletion};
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
        TextKey::Incomplete,
        "A",
        TextKey::DueDate,
        false,
        "",
    );
    assert_eq!(
        list.rows.iter().map(|r| r.line).collect::<Vec<_>>(),
        [4, 0, 1, 2]
    );
}
