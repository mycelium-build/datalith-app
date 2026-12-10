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
