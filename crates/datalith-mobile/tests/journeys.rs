#![allow(clippy::tests_outside_test_module, clippy::unwrap_used)]
use datalith_mobile::{
    TextKey, add_task, child_name, documentation_file, documentation_paths, file_tree, link_path,
    read_note, tasks, toggle_task,
};

#[test]
fn browse_real_documentation() {
    let files = documentation_paths();
    let entries = file_tree(files.clone(), vec!["empty".into()]);
    assert!(entries.iter().any(|e| e.folder && e.path == "formats"));
    assert!(entries.iter().any(|e| e.folder && e.path == "empty"));
    let path = link_path(&files, "Welcome.md", "formats/Markdown").unwrap();
    let note = read_note(&documentation_file(&path).unwrap());
    assert!(
        note.properties
            .iter()
            .any(|p| p.name == "category" && p.value == "format")
    );
    assert!(note.paragraphs.iter().any(|p| p.heading == 1));
    assert!(note.paragraphs.iter().flat_map(|p| &p.runs).any(|r| r.code));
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
    let first = list.rows.first().unwrap();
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
