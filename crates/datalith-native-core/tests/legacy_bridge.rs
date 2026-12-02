//! The strangler bridge (architecture §9.1): the old FFI namespaces wrap a catalog the core
//! opened, so the core and the old screens never open a second catalog on one vault.
#![allow(clippy::panic_in_result_fn, reason = "a test fails by asserting")]

use datalith_core::file_types::registered_file_types;
use datalith_vault::VaultCatalog;

#[test]
fn both_namespaces_share_one_catalog() -> Result<(), String> {
    let dir = tempfile::tempdir().map_err(|error| error.to_string())?;
    let root = dir
        .path()
        .canonicalize()
        .map_err(|error| error.to_string())?;
    std::fs::write(root.join("Shared.md"), "# Shared\n").map_err(|error| error.to_string())?;
    let catalog =
        VaultCatalog::open(&root, registered_file_types()).map_err(|error| format!("{error:#}"))?;
    catalog
        .await_initial_sync()
        .map_err(|error| format!("{error:#}"))?;

    let ios = datalith_native_ios_ffi::Vault::from_catalog(catalog.clone());
    let android = datalith_android_ffi::Vault::from_catalog(catalog.clone());
    assert!(ios.catalog().shares_with(&catalog));
    assert!(android.catalog().shares_with(&catalog));

    // A document the core's catalog indexed is visible through both old namespaces.
    let names = |hits: Vec<String>| hits.iter().any(|path| path.ends_with("Shared.md"));
    assert!(names(
        ios.search("Shared")
            .into_iter()
            .map(|hit| hit.path)
            .collect()
    ));
    assert!(names(
        android
            .search("Shared")
            .map_err(|error| error.to_string())?
            .into_iter()
            .map(|hit| hit.path)
            .collect()
    ));
    Ok(())
}
