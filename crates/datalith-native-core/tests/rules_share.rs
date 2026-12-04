//! S9C: `datalith://` links, share-in clips, share-out payloads and the shortcut table
//! (architecture §9.2; §11, decision 15 and the `vault=` alignment).
#![allow(
    clippy::panic_in_result_fn,
    clippy::too_many_lines,
    reason = "a test fails by asserting; each test is one journey, in order"
)]

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use datalith_native_core::clip::{self, SharedInput};
use datalith_native_core::deeplink::{self, Link};
use datalith_native_core::testing::TestShell;
use datalith_native_core::vault::VaultRef;
use datalith_native_core::{
    Action, AppConfig, LayoutClass, PlatformKind, ShortcutId, ShortcutKey, ShortcutScope,
    VaultAccess,
};

type TestResult = Result<(), String>;

static DOCUMENTATION: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn documentation_lock() -> std::sync::MutexGuard<'static, ()> {
    DOCUMENTATION
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn error(error: impl std::fmt::Display) -> String {
    error.to_string()
}

fn config(dir: &Path) -> AppConfig {
    AppConfig {
        data_dir: dir.join("data").display().to_string(),
        cache_dir: dir.join("cache").display().to_string(),
        platform: PlatformKind::Ios,
        layout: LayoutClass::Wide,
        system_dark: false,
        locale: "en".to_owned(),
    }
}

fn vault(dir: &Path, name: &str) -> Result<PathBuf, String> {
    let vault = dir.join(name);
    datalith_vault::testing::copy_parity_vault(&vault).map_err(error)?;
    vault.canonicalize().map_err(error)
}

fn grant(path: &Path) -> String {
    path.display().to_string()
}

fn target(shell: &TestShell) -> Option<VaultRef> {
    shell
        .state()
        .vault
        .as_ref()
        .map(|vault| vault.target.clone())
}

fn current(shell: &TestShell) -> Option<String> {
    shell
        .state()
        .vault
        .as_ref()
        .and_then(|vault| vault.current.clone())
}

fn last_toast(shell: &TestShell) -> Option<String> {
    shell.state().toasts.last().map(|toast| toast.text.clone())
}

fn link(url: &str) -> Action {
    Action::DeepLink {
        url: url.to_owned(),
    }
}

/// The desktop's routes (`apps/desktop/src/app/deeplink.rs` reads them with the same
/// `datalith_core::deeplink`) and its vault rule (`resolve_vault_id`: the path, else the name).
#[test]
fn deep_links_resolve_like_desktop() -> TestResult {
    // Routes and decoding: the desktop's cases, and the mobile apps' path checks.
    assert_eq!(deeplink::parse("datalith://launch"), Link::Launch);
    assert_eq!(deeplink::parse("datalith://launch?ignored"), Link::Launch);
    assert_eq!(deeplink::parse("datalith-core://launch"), Link::Launch);
    assert_eq!(
        deeplink::parse("datalith-core://open?vault=Notes&path=A.md"),
        Link::Open {
            vault: "Notes".to_owned(),
            path: "A.md".to_owned()
        }
    );
    assert_eq!(
        deeplink::parse("datalith://open?vault=Notes&path=Clips%2FMy%20Note.md"),
        Link::Open {
            vault: "Notes".into(),
            path: "Clips/My Note.md".into()
        }
    );
    assert_eq!(
        deeplink::parse(
            "datalith://open?vault=A&path=old&line=4&vault=My%20Vault&path=.%2FClips%5CA+B.md"
        ),
        Link::Open {
            vault: "My Vault".into(),
            path: "Clips/A+B.md".into()
        }
    );
    for invalid in [
        "https://example.com",
        "datalith://open",
        "datalith://unknown",
        "datalith://open?path=Clips%2FMy%20Note.md",
        "datalith://open?vault=Notes",
        "datalith://open?vault=&path=A.md",
        "datalith://open?vault=A&path=%2E%2E%2Fsecret",
        "datalith://open?vault=A&path=%2Fetc%2Fpasswd",
        "datalith://open?vault=A&path=a%2F..%2F..%2Fb.md",
    ] {
        assert_eq!(deeplink::parse(invalid), Link::Invalid, "{invalid}");
    }

    let _documentation = documentation_lock();
    let dir = tempfile::tempdir().map_err(error)?;
    // Two vaults named alike: the path picks one, the name the first recent (the desktop's order).
    let first = vault(&dir.path().join("one"), "Notes")?;
    let second = vault(&dir.path().join("two"), "Notes")?;
    let mut shell = TestShell::new(config(dir.path()));
    shell.dispatch(Action::AppStarted);
    for folder in [&second, &first] {
        shell.dispatch(Action::VaultPicked {
            grant: grant(folder),
            name: "Notes".to_owned(),
        });
    }
    let roots: Vec<PathBuf> = shell
        .state()
        .prefs
        .as_ref()
        .ok_or("no prefs")?
        .recent_vaults
        .iter()
        .filter_map(|recent| recent.root.as_ref().map(PathBuf::from))
        .collect();
    for (id, path) in [
        (grant(&second), "Basics.md"),
        (grant(&first), "Search.md"),
        ("Notes".to_owned(), "Welcome.md"),
    ] {
        let url = format!(
            "datalith://open?vault={}&path={}",
            id.replace(' ', "%20"),
            path
        );
        shell.dispatch(link(&url));
        let desktop = datalith_vault::path::resolve_vault_id(&id, &roots)
            .ok_or("the desktop finds no vault")?;
        assert_eq!(
            target(&shell),
            Some(VaultRef::Folder {
                grant: grant(&desktop)
            }),
            "{url}"
        );
        assert_eq!(current(&shell).as_deref(), Some(path));
    }
    // The documentation by its name; a folder link reveals the folder.
    shell.dispatch(link(
        "datalith://open?vault=Datalith%20Documentation&path=Clipper.md",
    ));
    assert_eq!(target(&shell), Some(VaultRef::Documentation));
    assert_eq!(current(&shell).as_deref(), Some("Clipper.md"));
    // A vault this device lacks, a file the vault lacks, a URL that is no link: each says so.
    shell.dispatch(link("datalith://open?vault=Elsewhere&path=A.md"));
    assert_eq!(
        last_toast(&shell).as_deref(),
        Some("Vault Elsewhere isn't open on this device")
    );
    shell.dispatch(link("datalith://open?vault=Notes&path=Missing.md"));
    assert_eq!(
        last_toast(&shell).as_deref(),
        Some("Missing.md not found in Notes")
    );
    shell.dispatch(link("datalith://open?vault=Notes&path=..%2Fx.md"));
    assert_eq!(last_toast(&shell).as_deref(), Some("Invalid Datalith link"));
    // `launch` changes nothing.
    let before = shell.snapshot();
    shell.dispatch(link("datalith://launch"));
    assert_eq!(shell.snapshot(), before);

    // The first run (S1A: the documentation's links did nothing): the link waits for the
    // preferences, then opens the documentation on its file.
    let fresh = tempfile::tempdir().map_err(error)?;
    let mut shell = TestShell::new(config(fresh.path())).deferring_jobs();
    shell.dispatch(Action::AppStarted);
    shell.dispatch(link(
        "datalith://open?vault=Datalith%20Documentation&path=Shortcuts.md",
    ));
    shell.complete_jobs();
    assert_eq!(target(&shell), Some(VaultRef::Documentation));
    assert_eq!(current(&shell).as_deref(), Some("Shortcuts.md"));
    Ok(())
}

/// A clip is written as the desktop's local server writes the Clipper's note
/// (`fixtures/parity/golden/clip_note.md`, checked against the server in `datalith-server`),
/// with the Android flow's title, link, folder and numbering (§11, decision 15).
#[test]
fn clip_format_matches_desktop() -> TestResult {
    let root = tempfile::tempdir().map_err(error)?;
    let access = || VaultAccess::Folder {
        path: root.path().display().to_string(),
    };
    // 2026-01-02T03:04:05.000Z, one hour ahead.
    let mut draft = clip::clip_draft(
        SharedInput {
            text: "Body text.".to_owned(),
            subject: Some("Hello: World?".to_owned()),
            url: Some("https://example.com/article".to_owned()),
            ..SharedInput::default()
        },
        1_767_323_045_000,
        60,
    );
    assert_eq!(draft.title, "Hello: World?");
    assert_eq!(draft.created, "2026-01-02T03:04:05.000Z");
    assert_eq!(draft.source.as_deref(), Some("https://example.com/article"));
    assert_eq!(
        draft.body,
        "[Hello: World?](https://example.com/article)\n\nBody text."
    );
    // The golden's body is the page's text alone.
    "Body text.".clone_into(&mut draft.body);
    let path = clip::clip_save(access(), "", "Hello: World?", draft.clone()).map_err(error)?;
    assert_eq!(path, "Hello  World.md");
    let golden = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/parity/golden/clip_note.md"),
    )
    .map_err(error)?;
    assert_eq!(
        std::fs::read_to_string(root.path().join(&path)).map_err(error)?,
        golden
    );
    // A second clip of that name is numbered; a folder is made; the folders list it.
    assert_eq!(
        clip::clip_save(access(), "", "Hello: World?", draft.clone()).map_err(error)?,
        "Hello  World 1.md"
    );
    assert_eq!(
        clip::clip_save(access(), "Clips/Web", "Page", draft.clone()).map_err(error)?,
        "Clips/Web/Page.md"
    );
    assert_eq!(
        clip::clip_folders(access()).map_err(error)?,
        ["", "Clips", "Clips/Web"]
    );
    for (folder, title) in [
        ("../out", "Page"),
        ("", "a/b"),
        ("", "  "),
        (".hidden", "x"),
    ] {
        assert!(
            clip::clip_save(access(), folder, title, draft.clone()).is_err(),
            "{folder:?} {title:?}"
        );
    }
    // The Android flow's title and link from plain shared text.
    let plain = clip::clip_draft(
        SharedInput {
            text: "Look https://example.org/a b".to_owned(),
            ..SharedInput::default()
        },
        0,
        0,
    );
    assert_eq!(plain.title, "Look https://example.org/a b");
    assert_eq!(
        plain.body,
        "[example.org](https://example.org/a)\n\nLook  b"
    );
    assert_eq!(
        clip::clip_draft(SharedInput::default(), 0, 120).title,
        "Clip 1970-01-01 02.00"
    );

    // The destination: the recent vaults, the last one chosen remembered with its folder.
    let data = tempfile::tempdir().map_err(error)?;
    let data_dir = data.path().display().to_string();
    let other = tempfile::tempdir().map_err(error)?;
    let mut shell = TestShell::new(config(data.path()));
    shell.dispatch(Action::AppStarted);
    for folder in [root.path(), other.path()] {
        shell.dispatch(Action::VaultPicked {
            grant: grant(folder),
            name: "V".to_owned(),
        });
    }
    shell.dispatch(Action::AppPaused);
    shell.complete_jobs();
    let prefs_dir = data.path().join("data").display().to_string();
    let start = clip::clip_start(&prefs_dir);
    assert_eq!(start.vaults.len(), 2);
    assert_eq!(start.grant.as_deref(), Some(grant(other.path()).as_str()));
    assert_eq!(start.folder, "");
    clip::clip_remember(&prefs_dir, &grant(root.path()), "Clips/Web");
    let start = clip::clip_start(&prefs_dir);
    assert_eq!(start.grant.as_deref(), Some(grant(root.path()).as_str()));
    assert_eq!(start.folder, "Clips/Web");
    assert_eq!(clip::clip_start(&data_dir).vaults, []);
    let words = clip::clip_view("en", "Notes", "");
    assert_eq!(words.destination, "Save to Notes › Root");
    assert_eq!(
        clip::clip_view("en", "Notes", "Clips").destination,
        "Save to Notes › Clips"
    );
    assert_eq!(words.saved, "Saved to Notes");
    Ok(())
}

fn key_of(shortcut: &datalith_native_core::Shortcut) -> (ShortcutKey, bool, bool, bool) {
    (
        shortcut.key.clone(),
        shortcut.primary,
        shortcut.shift,
        shortcut.alt,
    )
}

/// The live shortcuts never bind one key twice, and each does what its row says.
fn assert_unique(shell: &TestShell, at: &str) -> Result<Vec<ShortcutId>, String> {
    let view = shell.snapshot().shell.ok_or("no shell view")?;
    let mut keys = BTreeSet::new();
    for shortcut in &view.shortcuts {
        let key = format!("{:?}", key_of(shortcut));
        assert!(keys.insert(key.clone()), "{at}: {key} bound twice");
        assert_eq!(shortcut.scope, ShortcutScope::App);
        assert_ne!(shortcut.label, "");
    }
    Ok(view.shortcuts.iter().map(|shortcut| shortcut.id).collect())
}

/// The table: one binding per key in each scope (the window's live ones per state), labels from
/// the strings, editor keys running the keyboard bar's commands; the window's shortcuts apply only
/// where they act.
#[test]
fn shortcut_rules() -> TestResult {
    let table = datalith_native_core::shortcuts("en");
    for scope in [
        ShortcutScope::Editor,
        ShortcutScope::Search,
        ShortcutScope::TodoTask,
        ShortcutScope::Cell,
    ] {
        let mut keys = BTreeSet::new();
        for shortcut in table.iter().filter(|shortcut| shortcut.scope == scope) {
            assert!(
                keys.insert(format!("{:?}", key_of(shortcut))),
                "{scope:?}: {:?} bound twice",
                shortcut.id
            );
        }
    }
    for shortcut in &table {
        assert!(!shortcut.label.is_empty(), "{:?}", shortcut.id);
        assert_eq!(
            shortcut.command.is_some(),
            shortcut.scope == ShortcutScope::Editor,
            "{:?}",
            shortcut.id
        );
        // A catalog command that names its key agrees with the table.
        if let Some(command) = shortcut.command
            && let Some(key) = command.spec().shortcut
            && shortcut.primary
            && !shortcut.shift
        {
            assert_eq!(
                shortcut.key,
                ShortcutKey::Character {
                    character: key.to_owned()
                },
                "{command:?}"
            );
        }
    }

    let dir = tempfile::tempdir().map_err(error)?;
    let fixture = vault(dir.path(), "Fixture")?;
    let mut shell = TestShell::new(config(dir.path()));
    shell.dispatch(Action::AppStarted);
    assert_eq!(assert_unique(&shell, "no vault")?, []);
    shell.dispatch(Action::VaultPicked {
        grant: grant(&fixture),
        name: "Fixture".to_owned(),
    });
    shell.dispatch(Action::FileOpened {
        path: "Basics.md".to_owned(),
    });
    let reading = assert_unique(&shell, "reading")?;
    for id in [
        ShortcutId::NoteNew,
        ShortcutId::FolderNew,
        ShortcutId::Search,
        ShortcutId::EditToggle,
        ShortcutId::NavBack,
        ShortcutId::SettingsOpen,
    ] {
        assert!(reading.contains(&id), "reading lacks {id:?}");
    }
    assert!(!reading.contains(&ShortcutId::Dismiss));
    assert!(!reading.contains(&ShortcutId::TodoAdd));

    // ⌘E edits, and ⌘E again reads; in editing only ⌘E is the window's.
    shell.dispatch(Action::Shortcut {
        id: ShortcutId::EditToggle,
    });
    assert!(datalith_native_core::document::editing(shell.state()));
    assert_eq!(assert_unique(&shell, "editing")?, [ShortcutId::EditToggle]);
    shell.dispatch(Action::Shortcut {
        id: ShortcutId::EditToggle,
    });
    shell.complete_jobs();
    assert!(!datalith_native_core::document::editing(shell.state()));

    // Search opens; only Escape is live; Escape closes it.
    shell.dispatch(Action::Shortcut {
        id: ShortcutId::Search,
    });
    assert!(shell.state().search_open);
    assert_eq!(assert_unique(&shell, "search")?, [ShortcutId::Dismiss]);
    shell.dispatch(Action::Shortcut {
        id: ShortcutId::Dismiss,
    });
    assert!(!shell.state().search_open);

    // A todo list: ⌘N adds a task and ⌘F searches the tasks, not the vault.
    shell.dispatch(Action::FileOpened {
        path: "Tour.todotxt".to_owned(),
    });
    let todo = assert_unique(&shell, "todo")?;
    assert!(todo.contains(&ShortcutId::TodoAdd) && todo.contains(&ShortcutId::TodoSearch));
    assert!(!todo.contains(&ShortcutId::NoteNew));
    // A Base: its views step; ⌘E edits its definition.
    shell.dispatch(Action::FileOpened {
        path: "Overview.base".to_owned(),
    });
    shell.await_index();
    let base = assert_unique(&shell, "base")?;
    assert!(base.contains(&ShortcutId::BaseViewNext) && base.contains(&ShortcutId::EditToggle));
    // A shortcut that does not apply does nothing.
    let before = shell.snapshot();
    shell.dispatch(Action::Shortcut {
        id: ShortcutId::TodoAdd,
    });
    assert_eq!(shell.snapshot(), before);
    // Settings: none.
    shell.dispatch(Action::Shortcut {
        id: ShortcutId::SettingsOpen,
    });
    assert_ne!(shell.state().settings, []);
    assert_eq!(assert_unique(&shell, "settings")?, []);
    Ok(())
}

/// Share-out (capability `ShareOut`): the file's bytes, its media type and a note's text; images
/// reach the shells through the same data plane.
#[test]
fn share_payloads_and_file_bytes() -> TestResult {
    let note = datalith_native_core::share_payload("Notes/A.md", b"# A".to_vec());
    assert_eq!(note.name, "A.md");
    assert_eq!(note.mime, "text/markdown");
    assert_eq!(note.text.as_deref(), Some("# A"));
    let image = datalith_native_core::share_payload("img/Map.PNG", vec![0x89, b'P']);
    assert_eq!((image.mime.as_str(), image.text), ("image/png", None));
    let todo = datalith_native_core::share_payload("Tour.todotxt", b"x".to_vec());
    assert_eq!((todo.mime.as_str(), todo.text), ("text/plain", None));

    let dir = tempfile::tempdir().map_err(error)?;
    let fixture = vault(dir.path(), "Fixture")?;
    let platform: std::sync::Arc<dyn datalith_native_core::Platform> =
        std::sync::Arc::new(datalith_native_core::testing::FolderPlatform::default());
    let session = datalith_native_core::vault::open(
        1,
        &VaultRef::Folder {
            grant: grant(&fixture),
        },
        Some(&platform),
        &dir.path().join("cache"),
        &dir.path().join("data"),
        &|_| {},
        &mut |_, _| {},
    )?;
    let bytes = session.read_bytes("Basics.md")?;
    assert_eq!(
        bytes,
        std::fs::read(fixture.join("Basics.md")).map_err(error)?
    );
    for outside in ["../x", ".datalith/index", "missing.png", "parity"] {
        assert!(session.read_bytes(outside).is_err(), "{outside}");
    }
    session.catalog().await_initial_sync().map_err(error)?;
    Ok(())
}

/// A clip the share extension writes while the app runs: its link finds it although the tree
/// read before it was written; a file still missing after the provider is read again says so.
#[test]
fn a_link_to_a_file_written_outside_the_app_opens_it() -> TestResult {
    let dir = tempfile::tempdir().map_err(error)?;
    let notes = vault(dir.path(), "Notes")?;
    let mut shell = TestShell::new(config(dir.path()));
    shell.dispatch(Action::AppStarted);
    shell.dispatch(Action::VaultPicked {
        grant: grant(&notes),
        name: "Notes".to_owned(),
    });
    std::fs::create_dir_all(notes.join("Clips")).map_err(error)?;
    std::fs::write(notes.join("Clips/Saved page.md"), "# Saved page\n").map_err(error)?;
    let listed = |shell: &TestShell| {
        shell.state().vault.as_ref().is_some_and(|vault| {
            vault
                .entries
                .iter()
                .any(|entry| entry.path == "Clips/Saved page.md")
        })
    };
    assert!(!listed(&shell), "the tree was read before the clip");
    shell.dispatch(link(
        "datalith://open?vault=Notes&path=Clips%2FSaved%20page.md",
    ));
    assert_eq!(current(&shell).as_deref(), Some("Clips/Saved page.md"));
    shell.dispatch(link("datalith://open?vault=Notes&path=Clips%2FGone.md"));
    assert_eq!(
        last_toast(&shell).as_deref(),
        Some("Clips/Gone.md not found in Notes")
    );
    assert_eq!(current(&shell).as_deref(), Some("Clips/Saved page.md"));
    Ok(())
}
