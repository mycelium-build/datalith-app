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
fn mobile_guides_link_only_to_bundled_pages() -> Result<(), String> {
    use datalith_mobile::{documentation_file, documentation_paths, link_path};
    let files = documentation_paths();
    for path in &files {
        if path.starts_with("cli/") || path.starts_with("ai/") {
            return Err(format!("desktop guide {path}"));
        }
        if !std::path::Path::new(path)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("md"))
            || path.starts_with("examples/")
        {
            continue;
        }
        let source = documentation_file(path).ok_or_else(|| format!("missing {path}"))?;
        for link in source.split("[[").skip(1) {
            let target = link
                .split("]]")
                .next()
                .unwrap_or("")
                .split('|')
                .next()
                .unwrap_or("");
            if link_path(&files, path, target).is_none() {
                return Err(format!("{path} -> {target}"));
            }
        }
    }
    Ok(())
}
