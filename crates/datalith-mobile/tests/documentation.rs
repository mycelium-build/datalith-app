#![allow(clippy::tests_outside_test_module)]

use datalith_mobile::{open_documentation, start};

#[test]
fn the_documentation_opens_on_its_welcome_note() {
    let data = std::env::temp_dir().join("datalith-mobile-tests");
    start(data.to_string_lossy().into_owned());

    let note = open_documentation();

    assert_eq!(note.vault, "Datalith Documentation");
    assert!(
        note.text
            .contains("You are reading **Datalith Documentation**"),
        "{}",
        note.text
    );
}

#[test]
fn mobile_guides_link_only_to_bundled_pages() {
    use datalith_mobile::{documentation_file, documentation_paths, link_path};
    let files = documentation_paths();
    for path in &files {
        assert!(!path.starts_with("cli/") && !path.starts_with("ai/"));
        if !path.ends_with(".md") || path.starts_with("examples/") {
            continue;
        }
        let source = documentation_file(path).expect("bundled guide");
        for link in source.split("[[").skip(1) {
            let target = link
                .split("]]")
                .next()
                .unwrap_or("")
                .split('|')
                .next()
                .unwrap_or("");
            assert!(
                link_path(&files, path, target).is_some(),
                "{path} -> {target}"
            );
        }
    }
}
