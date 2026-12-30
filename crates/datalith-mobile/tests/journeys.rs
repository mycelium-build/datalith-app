#![allow(clippy::tests_outside_test_module, clippy::unwrap_used)]
use datalith_mobile::{
    BlockContent, InlineStyle, NoteValue, TextKey, child_name, documentation_catalog,
    documentation_file, documentation_paths, file_tree, link_path,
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
