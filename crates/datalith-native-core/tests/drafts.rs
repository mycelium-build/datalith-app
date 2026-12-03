//! Drafts are user data (§2.7): the editor stages them under `AppConfig::data_dir`, never under the
//! purgeable cache folder, and a draft an earlier build left in the cache is restored once.
//!
//! Its own test binary: the vault environment is per process and takes the first cache folder it
//! is given, and this test plants a draft in that folder before the core starts.
#![allow(clippy::panic_in_result_fn, reason = "a test fails by asserting")]

use std::path::{Path, PathBuf};

use datalith_native_core::editor::AUTOSAVE;
use datalith_native_core::testing::TestShell;
use datalith_native_core::{
    Action, AppConfig, DocumentBody, EditorInput, EditorStart, LayoutClass, PlatformKind, TextRange,
};
use datalith_vault::draft;

type TestResult = Result<(), String>;

fn error(error: impl std::fmt::Display) -> String {
    error.to_string()
}

fn editor_start(shell: &TestShell) -> Option<EditorStart> {
    match shell.snapshot().document?.body {
        DocumentBody::NoteEditing { editor } => Some(editor),
        _ => None,
    }
}

/// The files of `dir`, or none when it does not exist.
fn files(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir).map_or_else(
        |_| Vec::new(),
        |entries| entries.flatten().map(|entry| entry.path()).collect(),
    )
}

#[test]
fn drafts_live_in_the_data_folder() -> TestResult {
    let dir = tempfile::tempdir().map_err(error)?;
    let (data, cache) = (dir.path().join("data"), dir.path().join("cache"));
    let fixture = dir.path().join("Fixture");
    std::fs::create_dir_all(&fixture).map_err(error)?;
    let fixture = fixture.canonicalize().map_err(error)?;
    let note = fixture.join("Scratch.md");
    std::fs::write(&note, "saved\n").map_err(error)?;
    let key = draft::storage_key(note.as_os_str().as_encoded_bytes());

    // An earlier build staged a draft under the cache folder, then the app was killed.
    let mut legacy =
        draft::Edit::open_in(&cache.join("drafts"), &note, "saved\n".to_owned()).map_err(error)?;
    legacy.stage("unsaved\n").map_err(error)?;
    assert!(cache.join("drafts").join(&key).is_file());

    let config = AppConfig {
        data_dir: data.display().to_string(),
        cache_dir: cache.display().to_string(),
        platform: PlatformKind::Android,
        layout: LayoutClass::Compact,
        system_dark: false,
        locale: "en".to_owned(),
    };
    let mut shell = TestShell::new(config);
    // At launch the draft moves to the data folder; the cache keeps none.
    assert!(!cache.join("drafts").exists(), "{:?}", files(&cache));
    assert!(data.join("drafts").join(&key).is_file());
    shell.dispatch(Action::AppStarted);
    shell.dispatch(Action::VaultPicked {
        grant: fixture.display().to_string(),
        name: "Fixture".to_owned(),
    });
    shell.dispatch(Action::FileOpened {
        path: "Scratch.md".to_owned(),
    });
    // The note opens in editing with the old draft, which saves at once.
    let start = editor_start(&shell).ok_or("the old draft did not open in editing")?;
    assert_eq!(start.text, "unsaved\n");
    assert_eq!(std::fs::read_to_string(&note).map_err(error)?, "unsaved\n");
    assert!(
        files(&data.join("drafts")).is_empty(),
        "the draft goes once saved"
    );

    // A save that fails stages its draft in the data folder, never in the cache.
    let mode = |mode| {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&note, std::fs::Permissions::from_mode(mode)).map_err(error)
    };
    mode(0o444)?;
    let text = "unsaved\nand more\n".to_owned();
    let caret = u32::try_from(text.encode_utf16().count()).map_err(error)?;
    shell.edit(|session| {
        session.text_changed(EditorInput {
            text: text.clone(),
            selection: TextRange {
                start: caret,
                end: caret,
            },
            composing: false,
            platform_undo: None,
            paste: false,
        });
    });
    shell.advance(AUTOSAVE);
    mode(0o644)?;
    assert_eq!(std::fs::read_to_string(&note).map_err(error)?, "unsaved\n");
    let staged = std::fs::read_to_string(data.join("drafts").join(&key)).map_err(error)?;
    assert!(staged.contains("and more"), "{staged}");
    assert!(!cache.join("drafts").exists(), "{:?}", files(&cache));
    Ok(())
}
