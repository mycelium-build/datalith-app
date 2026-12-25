#![allow(clippy::tests_outside_test_module, clippy::unwrap_used)]
use datalith_mobile::{NoteAction as A, active_note_actions, apply_note_action};

#[test]
fn heading_cycle_and_task_follow_selected_lines() {
    let source = "x\r\n  e\u{301}\r\n👩‍💻\r\n# rest";
    let mut result = apply_note_action(source.into(), 5, 14, A::CycleHeading).unwrap();
    assert_eq!(result.source, "x\r\n  # e\u{301}\r\n# 👩‍💻\r\n# rest");
    assert_eq!((result.start, result.end), (7, 18));
    for (action, marker) in [
        (A::CycleHeading, "## "),
        (A::CycleHeading, "### "),
        (A::CycleHeading, ""),
        (A::Task, "- [ ] "),
        (A::Task, ""),
    ] {
        result = apply_note_action(result.source, result.start, result.end, action).unwrap();
        assert_eq!(
            result.source,
            format!("x\r\n  {marker}e\u{301}\r\n{marker}👩‍💻\r\n# rest")
        );
    }
    assert_eq!((result.start, result.end), (5, 14));
    assert!(apply_note_action(source.into(), 10, 11, A::Task).is_none());
    assert_eq!(
        apply_note_action("* [X] déjà".into(), 9, 9, A::Task)
            .unwrap()
            .source,
        "déjà"
    );
}

#[test]
fn block_keys_replace_the_marker_and_keep_a_terminal_newline() {
    for (action, first, second) in [
        (A::Plain, "", ""),
        (A::H1, "# ", "# "),
        (A::H2, "## ", "## "),
        (A::H3, "### ", "### "),
        (A::H4, "#### ", "#### "),
        (A::H5, "##### ", "##### "),
        (A::Bullet, "- ", "- "),
        (A::Number, "1. ", "2. "),
        (A::Quote, "> ", "> "),
        (A::Task, "- [ ] ", "- [ ] "),
    ] {
        let edit = apply_note_action("# a\n# b\nc".into(), 0, 8, action).unwrap();
        assert_eq!(edit.source, format!("{first}a\n{second}b\nc"));
        assert!(active_note_actions(&edit.source, edit.start, edit.start).contains(&action));
    }
}

#[test]
fn wrap_each_selected_line_and_unwrap_the_returned_selection() {
    for (action, l, r) in [
        (A::Strike, "~~", "~~"),
        (A::InlineCode, "`", "`"),
        (A::Bold, "**", "**"),
        (A::Italic, "*", "*"),
        (A::WikiLink, "[[", "]]"),
    ] {
        let source = "aé\r\n🍋b";
        let edit = apply_note_action(source.into(), 1, 6, action).unwrap();
        assert_eq!(edit.source, format!("a{l}é{r}\r\n{l}🍋{r}b"));
        if matches!(action, A::Strike | A::InlineCode) {
            assert!(active_note_actions(&edit.source, edit.start, edit.start).contains(&action));
        }
        let plain = apply_note_action(edit.source, edit.start, edit.end, action).unwrap();
        assert_eq!(plain.source, source);
        assert_eq!((plain.start, plain.end), (1, 6));
    }
}

#[test]
fn fences_and_moves_preserve_selection_and_line_endings() {
    let source = "a\r\né\r\n🍋\r\nd";
    let code = apply_note_action(source.into(), 3, 8, A::CodeBlock).unwrap();
    assert_eq!(code.source, "a\r\n```\r\né\r\n🍋\r\n```\r\nd");
    assert!(active_note_actions(&code.source, code.start, code.end).contains(&A::CodeBlock));
    let plain = apply_note_action(code.source, code.start, code.end, A::CodeBlock).unwrap();
    assert_eq!(plain.source, source);
    assert_eq!((plain.start, plain.end), (3, 8));
    for (action, expected, offsets) in [
        (A::MoveUp, "é\r\n🍋\r\na\r\nd", (0, 5)),
        (A::MoveDown, "a\r\nd\r\né\r\n🍋", (6, 11)),
    ] {
        let edit = apply_note_action(source.into(), 3, 8, action).unwrap();
        assert_eq!(edit.source, expected);
        assert_eq!((edit.start, edit.end), offsets);
    }
    assert!(apply_note_action(source.into(), 0, 0, A::MoveUp).is_none());
    assert!(apply_note_action(source.into(), 11, 11, A::MoveDown).is_none());
}

#[test]
fn isolated_numbers_are_text_even_when_changing_block_style() {
    let source = "1984. Un livre";
    assert!(active_note_actions(source, 0, 0).contains(&A::Plain));
    for (action, prefix) in [
        (A::CycleHeading, "# "),
        (A::Plain, ""),
        (A::Task, "- [ ] "),
        (A::Number, "1. "),
    ] {
        let edit = apply_note_action(source.into(), 6, 6, action).unwrap();
        assert_eq!(edit.source, format!("{prefix}{source}"));
        assert_eq!(edit.start, 6 + u32::try_from(prefix.len()).unwrap());
    }
    for (input, at, expected) in [
        ("1. seul", 1, "seul"),
        ("2) a\r\n3) b", 1, "a\r\n3) b"),
        ("2) a\r\n3) b", 7, "2) a\r\nb"),
        ("1. a\n\n  42. b", 9, "1. a\n\n  42. b"),
        ("1984. [x] roman", 2, "1984. [x] roman"),
    ] {
        let edit = apply_note_action(input.into(), at, at, A::Plain).unwrap();
        assert_eq!(edit.source, expected);
    }
    assert!(datalith_mobile::continue_list("1984. ".into(), 6).is_none());
    assert_eq!(
        datalith_mobile::continue_list("1. a\n2. ".into(), 8)
            .unwrap()
            .source,
        "1. a\n"
    );
}

#[test]
fn removing_a_fence_preserves_its_info_string_and_body_selection() {
    for (source, expected) in [
        ("```rust\nlet x\n```", "rust\nlet x"),
        ("~~~~ js title=é\r\nlet x\r\n~~~~", " js title=é\r\nlet x"),
        ("```rust\n```", "rust"),
    ] {
        let at = u32::try_from(
            source
                .split_once("let")
                .map_or(3, |(before, _)| before.encode_utf16().count()),
        )
        .unwrap();
        let change = apply_note_action(source.into(), at, at, A::CodeBlock).unwrap();
        assert_eq!(change.source, expected);
        let cursor = expected
            .split_once("let")
            .map_or(0, |(before, _)| before.encode_utf16().count());
        assert_eq!(usize::try_from(change.start).unwrap(), cursor);
        assert_eq!(change.end, change.start);
    }
}

#[test]
fn numbered_siblings_survive_continuations_and_nested_items() {
    for gap in [
        "\n",
        "   continuation\n",
        "   - child\n",
        "   1. nested\n\n",
    ] {
        let before = format!("1. a\n{gap}");
        let empty = format!("{before}2. ");
        let cursor = u32::try_from(empty.encode_utf16().count()).unwrap();
        let ended = datalith_mobile::continue_list(empty.clone(), cursor).unwrap();
        assert_eq!(ended.source, before);
        let source = format!("{empty}b");
        assert!(active_note_actions(&source, cursor, cursor).contains(&A::Number));
        let changed = apply_note_action(source, cursor, cursor, A::Number).unwrap();
        assert_eq!(changed.source, format!("{before}b"));
        let first = format!("2. a\n{gap}3. b");
        let changed = apply_note_action(first, 1, 1, A::Number).unwrap();
        assert_eq!(changed.source, format!("a\n{gap}3. b"));
    }
    for source in [
        "1984. Un livre\n   1. nested",
        "1984. Un livre\ntext\n2. next",
    ] {
        let changed = apply_note_action(source.into(), 1, 1, A::CycleHeading).unwrap();
        assert_eq!(changed.source, format!("# {source}"));
    }
}
