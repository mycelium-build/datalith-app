#![allow(clippy::tests_outside_test_module, clippy::unwrap_used)]

use datalith_mobile::{VaultError, read_settings, set_setting, start};
use std::fs;

#[test]
fn settings_keep_other_keys_and_reject_stale_values_and_corrupt_json() {
    use datalith_mobile::{
        OpeningMode::{Editing, Reading},
        choose_opening_mode, opening_preference,
    };
    let dir = std::env::temp_dir().join(format!("mobile-settings-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    start(dir.to_string_lossy().into_owned());
    assert_eq!(read_settings().unwrap().len(), 0);
    set_setting("reading".into(), None, "Spectral".into()).unwrap();
    set_setting("serifTitle".into(), None, "true".into()).unwrap();
    assert!(matches!(
        set_setting("reading".into(), None, "stale".into()),
        Err(VaultError::Conflict)
    ));
    set_setting("reading".into(), Some("Spectral".into()), "Literata".into()).unwrap();
    let data = read_settings().unwrap();
    assert_eq!(data.get("reading").unwrap(), "Literata");
    assert_eq!(data.get("serifTitle").unwrap(), "true");
    let preference = opening_preference().unwrap();
    assert_eq!(preference.mode, Reading);
    choose_opening_mode(preference.saved, Editing).unwrap();
    assert_eq!(opening_preference().unwrap().mode, Editing);
    assert!(matches!(
        choose_opening_mode(None, Reading),
        Err(VaultError::Conflict)
    ));
    choose_opening_mode(opening_preference().unwrap().saved, Reading).unwrap();
    assert_eq!(opening_preference().unwrap().mode, Reading);
    assert_eq!(read_settings().unwrap().get("reading").unwrap(), "Literata");
    let file = dir.join("mobile-settings.json");
    fs::write(&file, "{").unwrap();
    assert!(set_setting("code".into(), None, "test".into()).is_err());
    assert_eq!(fs::read_to_string(&file).unwrap(), "{");
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn opening_rules_keep_new_documents_editable_and_protect_read_only_content() {
    use datalith_mobile::{
        OpeningMode::{Editing, Reading},
        document_mode,
    };
    for path in ["A.md", "A.base", "A.todotxt"] {
        assert_eq!(document_mode(Reading, path, false, true), Editing);
        assert_eq!(document_mode(Editing, path, true, true), Reading);
    }
    assert_eq!(document_mode(Editing, "A.MD", false, false), Editing);
    assert_eq!(document_mode(Reading, "A.md", false, false), Reading);
    assert_eq!(document_mode(Editing, "A.png", false, true), Reading);
    assert_eq!(document_mode(Editing, "A.base", false, false), Reading);
}
