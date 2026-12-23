#![allow(clippy::tests_outside_test_module, clippy::unwrap_used)]

use datalith_mobile::{VaultError, read_settings, set_setting, start};
use std::fs;

#[test]
fn settings_keep_other_keys_and_reject_stale_values_and_corrupt_json() {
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
    let file = dir.join("mobile-settings.json");
    fs::write(&file, "{").unwrap();
    assert!(set_setting("code".into(), None, "test".into()).is_err());
    assert_eq!(fs::read_to_string(&file).unwrap(), "{");
    fs::remove_dir_all(dir).unwrap();
}
