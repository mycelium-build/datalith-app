//! The content's rules (S2C): its bottom bar, a note's modes and taps, links, and ← → (spec §5.12,
//! §5.13; iOS §4.11, §4.12; handbook "Bars", "Opening files"; architecture §7.4, §11 decisions
//! 1–3). Each runs the `TestShell` on a copy of the docs vault.
#![allow(clippy::panic_in_result_fn, reason = "a test fails by asserting")]

use std::path::{Path, PathBuf};

use datalith_native_core::catalog::{self, SettingId, SurfaceId};
use datalith_native_core::document::HISTORY_LIMIT;
use std::sync::Arc;

use datalith_native_core::Platform;
use datalith_native_core::testing::{DirProvider, ProviderPlatform, TestShell};
use datalith_native_core::update::Event;
use datalith_native_core::{
    Action, AppConfig, BarsView, CommandId, DocumentBody, DocumentView, EditorInput, Effect,
    LayoutClass, PlatformKind, ReaderView, SpanRole, TextRange, Update, ViewPosition,
};

type TestResult = Result<(), String>;

static DOCUMENTATION: std::sync::RwLock<()> = std::sync::RwLock::new(());

/// The documentation's cache lives in `datalith-vault`'s test environment, keyed by thread name,
/// which the catalogs' background threads of parallel tests share: a test that opens the
/// documentation runs alone, the others share this lock with each other.
fn documentation_lock() -> std::sync::RwLockWriteGuard<'static, ()> {
    DOCUMENTATION
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// What every test that does not open the documentation holds for its whole run.
fn vaults_lock() -> std::sync::RwLockReadGuard<'static, ()> {
    DOCUMENTATION
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn error(error: impl std::fmt::Display) -> String {
    error.to_string()
}

fn config(dir: &Path, layout: LayoutClass) -> AppConfig {
    AppConfig {
        data_dir: dir.join("data").display().to_string(),
        cache_dir: dir.join("cache").display().to_string(),
        platform: PlatformKind::Android,
        layout,
        system_dark: false,
        locale: "en".to_owned(),
    }
}

/// A note with every kind of tap target, added to the copy.
const TAPS: &str = "# Taps\n\nPlain words, [[Basics]], [site](https://example.com/a), [Email Alice](mailto:alice@example.com), [Call](TEL:+15550100) and [[Nowhere]].\n\n- [ ] first\n- [x] second\n";

/// The docs vault copied to `dir/Fixture`, with `Taps.md`.
fn vault(dir: &Path) -> Result<PathBuf, String> {
    let vault = dir.join("Fixture");
    datalith_vault::testing::copy_docs_vault(&vault).map_err(error)?;
    std::fs::write(vault.join("Taps.md"), TAPS).map_err(error)?;
    std::fs::write(vault.join("Ping.md"), "[[Pong]]\n").map_err(error)?;
    std::fs::write(vault.join("Pong.md"), "[[Ping]]\n").map_err(error)?;
    vault.canonicalize().map_err(error)
}

fn grant(path: &Path) -> String {
    path.display().to_string()
}

/// The app started on `dir` with the fixture picked.
fn opened(dir: &Path, vault: &Path, layout: LayoutClass) -> TestShell {
    let mut shell = TestShell::new(config(dir, layout));
    shell.dispatch(Action::AppStarted);
    shell.dispatch(Action::VaultPicked {
        grant: grant(vault),
        name: "Fixture".to_owned(),
    });
    shell
}

/// Switches to the read-only documentation (the vault switcher offers it).
fn documentation(shell: &mut TestShell) {
    command(shell, CommandId::VaultSwitch);
    command(shell, CommandId::VaultOpenDocumentation);
}

fn open(shell: &mut TestShell, path: &str) {
    shell.dispatch(Action::FileOpened {
        path: path.to_owned(),
    });
}

fn document(shell: &TestShell) -> Result<DocumentView, String> {
    shell
        .snapshot()
        .document
        .ok_or_else(|| "no document".to_owned())
}

fn bars(shell: &TestShell) -> Result<BarsView, String> {
    shell.snapshot().bars.ok_or_else(|| "no bars".to_owned())
}

fn path(shell: &TestShell) -> Option<String> {
    shell.snapshot().document.and_then(|document| document.path)
}

/// The bar's keys, each with its enabled state; `None` when the bar is hidden.
fn bar(shell: &TestShell) -> Result<Option<Vec<(String, bool)>>, String> {
    let bars = bars(shell)?;
    Ok(bars.visible.then(|| {
        bars.bar
            .items
            .into_iter()
            .map(|item| (item.key, item.enabled))
            .collect()
    }))
}

fn reader(shell: &TestShell) -> Result<ReaderView, String> {
    match document(shell)?.body {
        DocumentBody::NoteReading { reader } => Ok(reader),
        other => Err(format!("not reading: {other:?}")),
    }
}

/// The block and span of the first span showing `text`.
fn span_of(shell: &TestShell, text: &str) -> Result<(u32, u32, u32), String> {
    let reader = reader(shell)?;
    for block in &reader.blocks {
        for (index, span) in block.spans.iter().enumerate() {
            if span.text == text {
                let index = u32::try_from(index).map_err(error)?;
                return Ok((block.id, index, span.source_start));
            }
        }
    }
    Err(format!("no span {text:?}"))
}

fn tap(shell: &mut TestShell, text: &str, count: u32) -> TestResult {
    let (block, span, offset) = span_of(shell, text)?;
    shell.dispatch(Action::ReaderTapped {
        block,
        span: Some(span),
        source_offset: offset,
        count,
    });
    Ok(())
}

/// The keyboard rose or fell, as the editing session reports it.
fn keyboard(shell: &mut TestShell, visible: bool) {
    shell.edit(|session| session.keyboard_changed(visible));
}

/// The user types: the widget reports its whole text, the caret at the end.
fn type_text(shell: &mut TestShell, text: &str) {
    let end = u32::try_from(text.encode_utf16().count()).unwrap_or(u32::MAX);
    shell.edit(|session| {
        session.text_changed(EditorInput {
            text: text.to_owned(),
            selection: TextRange::caret(end),
            composing: false,
            platform_undo: None,
            paste: false,
        });
    });
}

/// Makes `file` read-only, or writable again: a save to it fails while it is read-only.
fn lock_file(file: &Path, locked: bool) -> TestResult {
    use std::os::unix::fs::PermissionsExt as _;
    let mode = if locked { 0o444 } else { 0o644 };
    std::fs::set_permissions(file, std::fs::Permissions::from_mode(mode)).map_err(error)
}

fn command(shell: &mut TestShell, id: CommandId) {
    shell.dispatch(Action::Command { id });
}

fn history(shell: &TestShell) -> (Vec<String>, Vec<String>) {
    shell.state().vault.as_ref().map_or_default(|vault| {
        let paths = |stack: &[datalith_native_core::document::HistoryEntry]| {
            stack.iter().map(|entry| entry.path.clone()).collect()
        };
        (paths(&vault.history.back), paths(&vault.history.forward))
    })
}

fn toasts(shell: &TestShell) -> Vec<String> {
    shell
        .state()
        .toasts
        .iter()
        .map(|toast| toast.text.clone())
        .collect()
}

fn editing(shell: &TestShell) -> Result<Option<datalith_native_core::EditorStart>, String> {
    Ok(match document(shell)?.body {
        DocumentBody::NoteEditing { editor } => Some(editor),
        _ => None,
    })
}

#[allow(
    clippy::unnecessary_wraps,
    reason = "compared with a bar, which may be hidden"
)]
fn keys(list: &[&str], enabled: &[bool]) -> Option<Vec<(String, bool)>> {
    Some(
        list.iter()
            .zip(enabled)
            .map(|(key, on)| ((*key).to_owned(), *on))
            .collect(),
    )
}

/// The bottom bar per context, write access and layout (spec §5.12, §5.13; iOS §4.11, §4.12): ←
/// → first, greyed on a fresh trail; Edit in reading, Read in editing with the keyboard down,
/// no bar with it up; Share on notes and images; the sidebar toggle on wide layouts; ← → alone
/// on an empty vault; ← → · Edit definition on a Base (§11, decision 9); ← → · Filter · Sort on a
/// todo list (§11, decision 8); no Edit in a
/// read-only vault; no bar without a vault.
#[test]
fn bars_match_the_spec_table() -> TestResult {
    let _documentation = documentation_lock();
    let dir = tempfile::tempdir().map_err(error)?;
    let fixture = vault(dir.path())?;
    let mut fresh = TestShell::new(config(dir.path(), LayoutClass::Compact));
    fresh.dispatch(Action::AppStarted);
    assert_eq!(bar(&fresh)?, None, "no vault: no bar");
    drop(fresh);

    let mut shell = opened(dir.path(), &fixture, LayoutClass::Compact);
    let nav = ["nav.back", "nav.forward"];
    assert_eq!(bar(&shell)?, keys(&nav, &[false, false]), "empty");
    open(&mut shell, "Welcome.md");
    let reading = keys(
        &["nav.back", "nav.forward", "note.edit", "content.share"],
        &[false, false, true, true],
    );
    assert_eq!(bar(&shell)?, reading, "note reading");
    command(&mut shell, CommandId::NoteEdit);
    let editing = keys(
        &["nav.back", "nav.forward", "note.read", "content.share"],
        &[false, false, true, true],
    );
    assert_eq!(bar(&shell)?, editing, "note editing, keyboard down");
    keyboard(&mut shell, true);
    assert_eq!(bar(&shell)?, None, "note editing, keyboard up");
    shell.dispatch(Action::EditorKeyboardDone);
    open(&mut shell, "examples/bases/notes/covers/deep-work.png");
    let image = keys(
        &["nav.back", "nav.forward", "content.share"],
        &[false, false, true],
    );
    assert_eq!(bar(&shell)?, image, "image");
    open(&mut shell, "Tour.todotxt");
    let todo = keys(
        &["nav.back", "nav.forward", "todo.filter", "todo.sort"],
        &[false, false, true, true],
    );
    assert_eq!(bar(&shell)?, todo, "todo list");
    open(&mut shell, "Overview.base");
    // Decision 9: ← → · Fit · Find · Edit definition on a graph.
    let graph = keys(
        &[
            "nav.back",
            "nav.forward",
            "graph.fit",
            "graph.find",
            "base.edit_definition",
        ],
        &[false, false, true, true, true],
    );
    assert_eq!(bar(&shell)?, graph, "Overview.base, its graph");
    let base = keys(
        &["nav.back", "nav.forward", "base.edit_definition"],
        &[false, false, true],
    );
    shell.dispatch(Action::BaseViewSelected {
        name: "Notes".to_owned(),
    });
    assert_eq!(bar(&shell)?, base, "Overview.base, its table");
    shell.dispatch(Action::LayoutChanged {
        class: LayoutClass::Wide,
    });
    open(&mut shell, "Welcome.md");
    let wide = keys(
        &[
            "nav.back",
            "nav.forward",
            "sidebar.toggle",
            "note.edit",
            "content.share",
        ],
        &[false, false, true, true, true],
    );
    assert_eq!(bar(&shell)?, wide, "wide note reading");
    // The toggle hides and shows the docked sidebar.
    command(&mut shell, CommandId::SidebarToggle);
    assert_eq!(
        shell.snapshot().shell.map(|view| view.sidebar_hidden),
        Some(true)
    );
    command(&mut shell, CommandId::SidebarToggle);
    assert_eq!(
        shell.snapshot().shell.map(|view| view.sidebar_hidden),
        Some(false)
    );
    drop(shell);

    let mut docs = opened(dir.path(), &fixture, LayoutClass::Compact);
    documentation(&mut docs);
    let read_only = keys(
        &["nav.back", "nav.forward", "content.share"],
        &[false, false, true],
    );
    assert_eq!(path(&docs).as_deref(), Some("Welcome.md"));
    assert_eq!(bar(&docs)?, read_only, "read-only note");
    Ok(())
}

/// The handbook's bar rules, in every state a journey goes through: ← → first and always there,
/// at most 5 items on a compact layout, no Delete, no file or vault action, catalog order.
fn bar_invariants(update: &Update, context: &str) {
    assert!(update.bars.is_some(), "{context}: no bars");
    let Some(bars) = &update.bars else {
        return;
    };
    assert_eq!(bars.bar.surface, SurfaceId::ContentBar, "{context}");
    let keys: Vec<&str> = bars
        .bar
        .items
        .iter()
        .map(|item| item.key.as_str())
        .collect();
    assert_eq!(
        keys.get(..2),
        Some(&["nav.back", "nav.forward"][..]),
        "{context}: ← → first"
    );
    if update.shell.as_ref().map(|shell| shell.layout) == Some(LayoutClass::Compact) {
        assert!(keys.len() <= 5, "{context}: {keys:?}");
    }
    for item in &bars.bar.items {
        assert!(
            item.command != CommandId::FileDelete && !item.destructive,
            "{context}: Delete in the bar"
        );
        assert!(
            !["file.", "vault.", "settings."]
                .iter()
                .any(|prefix| item.key.starts_with(prefix)),
            "{context}: {} is a file or vault action",
            item.key
        );
    }
    let placed: Vec<CommandId> = catalog::placements(SurfaceId::ContentBar)
        .iter()
        .map(|placement| placement.command)
        .collect();
    let mut rest = placed.iter();
    assert!(
        bars.bar
            .items
            .iter()
            .all(|item| rest.any(|command| *command == item.command)),
        "{context}: not in catalog order"
    );
}

#[test]
fn bar_invariants_hold_for_every_state() -> TestResult {
    let _vaults = vaults_lock();
    let dir = tempfile::tempdir().map_err(error)?;
    let fixture = vault(dir.path())?;
    for layout in [LayoutClass::Compact, LayoutClass::Wide] {
        let mut shell = opened(dir.path(), &fixture, layout);
        let journey: Vec<Action> = vec![
            Action::FileOpened {
                path: "Welcome.md".to_owned(),
            },
            Action::Command {
                id: CommandId::NoteEdit,
            },
            Action::Command {
                id: CommandId::NoteRead,
            },
            Action::FileOpened {
                path: "Tour.todotxt".to_owned(),
            },
            Action::FileOpened {
                path: "examples/bases/Library.base".to_owned(),
            },
            Action::FileOpened {
                path: "examples/bases/notes/covers/deep-work.png".to_owned(),
            },
            Action::Command {
                id: CommandId::VaultSwitch,
            },
            Action::SheetDismissed,
            Action::DrawerSettled { open: true },
        ];
        bar_invariants(&shell.snapshot(), &format!("{layout:?}: start"));
        for (step, action) in journey.into_iter().enumerate() {
            shell.dispatch(action);
            bar_invariants(&shell.snapshot(), &format!("{layout:?}: step {step}"));
        }
        open(&mut shell, "Welcome.md");
        tap(&mut shell, "Basics", 1)?;
        bar_invariants(&shell.snapshot(), &format!("{layout:?}: after a link"));
        assert_eq!(
            bar(&shell)?
                .and_then(|items| items.first().cloned())
                .map(|(_, enabled)| enabled),
            Some(true),
            "← is enabled after a link"
        );
    }
    Ok(())
}

/// Spec §5.13: a single tap follows links and toggles checkboxes and nothing else; a double tap
/// edits at the caret; pen, eye and ✓; read-only has no editing and inert checkboxes; the open
/// mode setting; Back and Escape leave editing first; the drawer and search wait while editing.
#[test]
fn note_mode_rules() -> TestResult {
    let _vaults = vaults_lock();
    let dir = tempfile::tempdir().map_err(error)?;
    let fixture = vault(dir.path())?;
    let mut shell = opened(dir.path(), &fixture, LayoutClass::Compact);
    open(&mut shell, "Taps.md");
    let visit = document(&shell)?.visit;

    // A single tap on plain text does nothing.
    let jobs = shell.jobs.len();
    tap(&mut shell, "Plain words, ", 1)?;
    assert!(editing(&shell)?.is_none());
    assert_eq!(shell.jobs.len(), jobs, "a tap on text asks for nothing");
    assert_eq!(document(&shell)?.visit, visit);

    // A single tap on a checkbox toggles it in the file, without editing.
    let first = reader(&shell)?
        .blocks
        .iter()
        .find(|block| block.task == Some(false))
        .map(|block| block.id)
        .ok_or("no open task")?;
    shell.dispatch(Action::ReaderCheckboxTapped { block: first });
    let written = std::fs::read_to_string(fixture.join("Taps.md")).map_err(error)?;
    assert!(written.contains("- [x] first"), "{written}");
    assert_eq!(
        reader(&shell)?
            .blocks
            .iter()
            .find(|block| block.id == first)
            .and_then(|block| block.task),
        Some(true)
    );
    assert!(reader(&shell)?.tasks_enabled);

    // A double tap edits with the caret where it landed, keyboard up.
    let (block, span, offset) = span_of(&shell, "Plain words, ")?;
    shell.dispatch(Action::ReaderTapped {
        block,
        span: Some(span),
        source_offset: offset + 3,
        count: 2,
    });
    let editor = editing(&shell)?.ok_or("not editing")?;
    assert_eq!((editor.caret, editor.focus), (Some(offset + 3), true));
    assert_eq!(editor.text, written);
    // While editing, the drawer and search wait.
    let view = shell.snapshot().shell.ok_or("no shell")?;
    assert!(!view.drawer_swipe && !view.search_pull);
    shell.dispatch(Action::DrawerSettled { open: true });
    assert!(!shell.state().drawer_open);
    // ✓ returns to reading and drops the keyboard.
    shell.effects.clear();
    keyboard(&mut shell, true);
    shell.dispatch(Action::EditorKeyboardDone);
    assert!(editing(&shell)?.is_none());
    assert!(shell.effects.contains(&Effect::DismissKeyboard));
    assert!(reader(&shell).is_ok(), "read again");

    // Pen → editing; the eye → reading. Each editing session is a new generation.
    command(&mut shell, CommandId::NoteEdit);
    let pen = editing(&shell)?.ok_or("pen did not edit")?;
    assert!(pen.focus && pen.generation > editor.generation);
    command(&mut shell, CommandId::NoteRead);
    assert!(editing(&shell)?.is_none());

    // Text not saved yet: Read saves it first, and a failed save stays in editing with the text.
    command(&mut shell, CommandId::NoteEdit);
    let changed = format!("{written}More\n");
    type_text(&mut shell, &changed);
    lock_file(&fixture.join("Taps.md"), true)?;
    command(&mut shell, CommandId::NoteRead);
    assert!(editing(&shell)?.is_some());
    assert!(
        toasts(&shell)
            .iter()
            .any(|text| text.contains("stays in editing"))
    );
    lock_file(&fixture.join("Taps.md"), false)?;
    shell.dispatch(Action::EditorKeyboardDone);
    assert!(editing(&shell)?.is_none());
    assert_eq!(
        std::fs::read_to_string(fixture.join("Taps.md")).map_err(error)?,
        changed
    );

    // Back (Android) and Escape leave editing before anything else.
    command(&mut shell, CommandId::NoteEdit);
    shell.dispatch(Action::SystemBack);
    assert!(editing(&shell)?.is_none());
    assert_eq!(path(&shell).as_deref(), Some("Taps.md"));
    command(&mut shell, CommandId::NoteEdit);
    shell.dispatch(Action::Dismiss);
    assert!(editing(&shell)?.is_none());

    // "Open notes in: Editing" opens a note in editing with the keyboard down: the eye shows.
    shell.dispatch(Action::SettingSet {
        id: SettingId::GeneralOpenMode,
        value: "editing".to_owned(),
    });
    open(&mut shell, "Basics.md");
    let start = editing(&shell)?.ok_or("not opened in editing")?;
    assert!(!start.focus && start.caret.is_none());
    assert!(bar(&shell)?.is_some_and(|items| items.iter().any(|(key, _)| key == "note.read")));
    // A value the schema does not offer changes nothing.
    shell.dispatch(Action::SettingSet {
        id: SettingId::GeneralOpenMode,
        value: "sideways".to_owned(),
    });
    open(&mut shell, "Search.md");
    assert!(editing(&shell)?.is_some());
    shell.dispatch(Action::SettingSet {
        id: SettingId::GeneralOpenMode,
        value: "reading".to_owned(),
    });
    drop(shell);
    read_only_notes_never_edit(dir.path(), &fixture)
}

/// `fixture` picked through a provider grant without write access: a read-only vault.
fn read_only(dir: &Path, fixture: &Path) -> TestShell {
    let platform = ProviderPlatform::default();
    platform.add("content://read-only", &DirProvider::new(fixture), false);
    let host: Arc<dyn Platform> = Arc::new(platform);
    let mut docs = TestShell::with_host(config(dir, LayoutClass::Compact), host);
    docs.dispatch(Action::AppStarted);
    docs.dispatch(Action::VaultPicked {
        grant: "content://read-only".to_owned(),
        name: "Read only".to_owned(),
    });
    docs
}

/// A read-only vault (a provider grant without write access): no pen, no double-tap editing,
/// inert checkboxes, even when the setting says Editing; links still follow.
fn read_only_notes_never_edit(dir: &Path, fixture: &Path) -> TestResult {
    let mut docs = read_only(dir, fixture);
    docs.dispatch(Action::SettingSet {
        id: SettingId::GeneralOpenMode,
        value: "editing".to_owned(),
    });
    open(&mut docs, "Taps.md");
    assert!(editing(&docs)?.is_none(), "read-only opens in reading");
    assert!(
        bar(&docs)?.is_some_and(|items| items.iter().all(|(key, _)| key != "note.edit")),
        "no pen"
    );
    command(&mut docs, CommandId::NoteEdit);
    assert!(editing(&docs)?.is_none());
    tap(&mut docs, "Plain words, ", 2)?;
    assert!(editing(&docs)?.is_none());
    assert!(!reader(&docs)?.tasks_enabled);
    // No "Edit here" for VoiceOver and TalkBack (B7); a link's sheet still opens (B5).
    assert_eq!(reader(&docs)?.edit_action, None);
    // An image still opens there: its action keeps its name.
    assert_eq!(reader(&docs)?.image_action, "Open image");
    long_press(&mut docs, "Nowhere", true)?;
    assert!(link_sheet(&docs).is_some());
    docs.dispatch(Action::SheetDismissed);
    let task = reader(&docs)?
        .blocks
        .iter()
        .find(|block| block.task.is_some())
        .map(|block| block.id)
        .ok_or("no task")?;
    let jobs = docs.jobs.len();
    let before = std::fs::read_to_string(fixture.join("Taps.md")).map_err(error)?;
    docs.dispatch(Action::ReaderCheckboxTapped { block: task });
    assert_eq!(docs.jobs.len(), jobs, "no write from a read-only vault");
    assert_eq!(
        std::fs::read_to_string(fixture.join("Taps.md")).map_err(error)?,
        before
    );
    // Links still follow.
    tap(&mut docs, "Basics", 1)?;
    assert_eq!(path(&docs).as_deref(), Some("Basics.md"));
    Ok(())
}

/// Links (spec §5.13; desktop rule, `datalith_vault::links`): a wiki link opens its note, an
/// external link asks the system, an unresolved one says it is not found, a property link
/// follows.
#[test]
fn links_follow_like_the_desktop() -> TestResult {
    let _vaults = vaults_lock();
    let dir = tempfile::tempdir().map_err(error)?;
    let fixture = vault(dir.path())?;
    std::fs::write(
        fixture.join("Props.md"),
        "---\nsee: \"[[Search]]\"\n---\nBody\n",
    )
    .map_err(error)?;
    let mut shell = opened(dir.path(), &fixture, LayoutClass::Compact);
    open(&mut shell, "Taps.md");
    let roles: Vec<SpanRole> = reader(&shell)?
        .blocks
        .iter()
        .flat_map(|block| block.spans.iter().map(|span| span.role))
        .collect();
    assert!(roles.contains(&SpanRole::Wikilink) && roles.contains(&SpanRole::UnresolvedWikilink));
    tap(&mut shell, "site", 1)?;
    assert!(shell.effects.contains(&Effect::OpenUrl {
        url: "https://example.com/a".to_owned(),
        in_app: true,
    }));
    assert_eq!(path(&shell).as_deref(), Some("Taps.md"));
    // Only a web page opens in the in-app browser: any other scheme goes to the system.
    tap(&mut shell, "Email Alice", 1)?;
    assert!(shell.effects.contains(&Effect::OpenUrl {
        url: "mailto:alice@example.com".to_owned(),
        in_app: false,
    }));
    tap(&mut shell, "Call", 1)?;
    assert!(shell.effects.contains(&Effect::OpenUrl {
        url: "TEL:+15550100".to_owned(),
        in_app: false,
    }));
    assert_eq!(path(&shell).as_deref(), Some("Taps.md"));
    tap(&mut shell, "Nowhere", 1)?;
    assert!(toasts(&shell).contains(&"Link target not found: Nowhere".to_owned()));
    assert_eq!(path(&shell).as_deref(), Some("Taps.md"));
    tap(&mut shell, "Basics", 1)?;
    assert_eq!(path(&shell).as_deref(), Some("Basics.md"));
    open(&mut shell, "Props.md");
    shell.dispatch(Action::PropertyTapped {
        property: 0,
        value: Some(0),
        count: 1,
    });
    assert_eq!(path(&shell).as_deref(), Some("Search.md"));
    Ok(())
}

fn viewport(shell: &mut TestShell, encoded: &str) -> Result<(), String> {
    let visit = document(shell)?.visit;
    shell.send(Event::Viewport {
        visit,
        position: ViewPosition {
            encoded: encoded.to_owned(),
        },
    });
    Ok(())
}

/// Handbook "Opening files" and §11, decisions 1–3: browsing starts a new trail; a link pushes
/// and clears →; ← → move along it and restore where each visit was left; the trail has a limit,
/// follows renames and deletes, and comes back after a relaunch.
#[test]
fn history_rules() -> TestResult {
    let _vaults = vaults_lock();
    let dir = tempfile::tempdir().map_err(error)?;
    let fixture = vault(dir.path())?;
    let mut shell = opened(dir.path(), &fixture, LayoutClass::Compact);
    open(&mut shell, "Welcome.md");
    viewport(&mut shell, "welcome-scrolled")?;
    // A link pushes the visit left, and its position.
    tap(&mut shell, "Basics", 1)?;
    assert_eq!(path(&shell).as_deref(), Some("Basics.md"));
    assert_eq!(history(&shell), (vec!["Welcome.md".to_owned()], vec![]));
    assert_eq!(document(&shell)?.restore, None, "a link opens at the top");
    viewport(&mut shell, "basics-scrolled")?;
    // ← restores where Welcome was left; → restores Basics.
    command(&mut shell, CommandId::NavBack);
    let back = document(&shell)?;
    assert_eq!(back.path.as_deref(), Some("Welcome.md"));
    assert_eq!(
        back.restore.map(|position| position.encoded).as_deref(),
        Some("welcome-scrolled")
    );
    assert_eq!(history(&shell), (vec![], vec!["Basics.md".to_owned()]));
    command(&mut shell, CommandId::NavForward);
    let forward = document(&shell)?;
    assert_eq!(forward.path.as_deref(), Some("Basics.md"));
    assert_eq!(
        forward.restore.map(|position| position.encoded).as_deref(),
        Some("basics-scrolled")
    );
    // A new link clears →.
    command(&mut shell, CommandId::NavBack);
    tap(&mut shell, "Search", 1)?;
    assert_eq!(history(&shell), (vec!["Welcome.md".to_owned()], vec![]));
    // System Back (Android) goes back once nothing else is open, then leaves the app.
    shell.dispatch(Action::SystemBack);
    assert_eq!(path(&shell).as_deref(), Some("Welcome.md"));
    shell.effects.clear();
    shell.dispatch(Action::SystemBack);
    assert_eq!(shell.effects, [Effect::LeaveApp]);
    // Browsing from the sidebar starts a new trail.
    tap(&mut shell, "Basics", 1)?;
    open(&mut shell, "Search.md");
    assert_eq!(history(&shell), (vec![], vec![]));

    // Renames and moves follow; a delete drops its steps.
    open(&mut shell, "Welcome.md");
    tap(&mut shell, "Basics", 1)?;
    command(&mut shell, CommandId::NavBack);
    tap(&mut shell, "Search", 1)?;
    command(&mut shell, CommandId::NavBack);
    assert_eq!(
        history(&shell),
        (vec![], vec!["Search.md".to_owned()]),
        "→ holds Search"
    );
    shell.dispatch(Action::RowLongPressed {
        path: "Search.md".to_owned(),
    });
    command(&mut shell, CommandId::FileRename);
    shell.dispatch(Action::SheetSubmit {
        text: "Finding.md".to_owned(),
    });
    assert_eq!(history(&shell), (vec![], vec!["Finding.md".to_owned()]));
    shell.dispatch(Action::RowLongPressed {
        path: "Finding.md".to_owned(),
    });
    command(&mut shell, CommandId::FileDelete);
    assert_eq!(history(&shell), (vec![], vec![]));

    // The trail keeps at most HISTORY_LIMIT steps, the oldest dropped.
    open(&mut shell, "Ping.md");
    for step in 0..HISTORY_LIMIT + 5 {
        tap(&mut shell, if step % 2 == 0 { "Pong" } else { "Ping" }, 1)?;
    }
    assert_eq!(history(&shell).0.len(), HISTORY_LIMIT);

    // The trail and where the file was left come back after a relaunch.
    viewport(&mut shell, "left-here")?;
    let before = history(&shell);
    let current = path(&shell);
    shell.dispatch(Action::AppPaused);
    drop(shell);
    let mut again = TestShell::new(config(dir.path(), LayoutClass::Compact));
    again.dispatch(Action::AppStarted);
    assert_eq!(path(&again), current);
    assert_eq!(history(&again), before);
    assert_eq!(
        document(&again)?
            .restore
            .map(|position| position.encoded)
            .as_deref(),
        Some("left-here")
    );
    // Relaunched again without scrolling: still there.
    again.dispatch(Action::AppPaused);
    drop(again);
    let mut third = TestShell::new(config(dir.path(), LayoutClass::Compact));
    third.dispatch(Action::AppStarted);
    assert_eq!(
        document(&third)?
            .restore
            .map(|position| position.encoded)
            .as_deref(),
        Some("left-here")
    );
    Ok(())
}

/// A Base's row, card or graph node opens its file as a followed link: ← comes back to the Base. From anything but a Base it does nothing.
#[test]
fn base_rows_open_as_links() -> TestResult {
    let _vaults = vaults_lock();
    let dir = tempfile::tempdir().map_err(error)?;
    let fixture = vault(dir.path())?;
    let mut shell = opened(dir.path(), &fixture, LayoutClass::Compact);
    let row = |path: &str| Action::BaseRowOpened {
        path: path.to_owned(),
    };
    open(&mut shell, "Welcome.md");
    shell.dispatch(row("Basics.md"));
    assert_eq!(
        path(&shell).as_deref(),
        Some("Welcome.md"),
        "not from a note"
    );
    open(&mut shell, "Overview.base");
    assert!(matches!(document(&shell)?.body, DocumentBody::Base { .. }));
    shell.dispatch(row("Basics.md"));
    assert_eq!(path(&shell).as_deref(), Some("Basics.md"));
    assert_eq!(history(&shell), (vec!["Overview.base".to_owned()], vec![]));
    command(&mut shell, CommandId::NavBack);
    assert_eq!(path(&shell).as_deref(), Some("Overview.base"));
    // A row that is no file of the vault changes nothing.
    shell.dispatch(row("missing.md"));
    assert_eq!(path(&shell).as_deref(), Some("Overview.base"));
    Ok(())
}

/// S2C review, bug A1 (blocker): a note created from the docked sidebar while the editor holds
/// unsaved text waits for the save before it replaces the editor; a failed save keeps the editor.
#[test]
fn creating_a_note_waits_for_unsaved_text() -> TestResult {
    let _vaults = vaults_lock();
    let dir = tempfile::tempdir().map_err(error)?;
    let fixture = vault(dir.path())?;
    let mut shell = opened(dir.path(), &fixture, LayoutClass::Wide);
    let create = |shell: &mut TestShell, name: &str| {
        command(shell, CommandId::FileNewNote);
        shell.effects.clear();
        shell.dispatch(Action::SheetSubmit {
            text: name.to_owned(),
        });
    };
    open(&mut shell, "Basics.md");
    command(&mut shell, CommandId::NoteEdit);
    let editor = editing(&shell)?.ok_or("not editing")?;
    type_text(&mut shell, "Unsaved basics");
    lock_file(&fixture.join("Basics.md"), true)?;
    create(&mut shell, "Meeting");
    assert!(fixture.join("Meeting.md").exists(), "the note is created");
    assert_eq!(path(&shell).as_deref(), Some("Basics.md"));
    assert_eq!(
        editing(&shell)?.map(|start| start.generation),
        Some(editor.generation),
        "the editor is not replaced before the save"
    );
    // The save failed: the editor stays, with its text, and a toast says so.
    assert!(
        shell
            .editor()
            .is_some_and(|session| session.text() == "Unsaved basics")
    );
    assert!(datalith_native_core::editor::unsaved(shell.state()));
    assert!(
        toasts(&shell)
            .iter()
            .any(|text| text.contains("stays in editing"))
    );
    // Saved: the new note opens in editing.
    lock_file(&fixture.join("Basics.md"), false)?;
    create(&mut shell, "Agenda");
    assert_eq!(
        std::fs::read_to_string(fixture.join("Basics.md")).map_err(error)?,
        "Unsaved basics"
    );
    assert_eq!(path(&shell).as_deref(), Some("Agenda.md"));
    assert!(editing(&shell)?.is_some_and(|start| start.focus));
    Ok(())
}

/// S2C review, bug A2 (blocker): a checkbox toggles the task it is drawn for, even when the source
/// holds markers the reader shows no checkbox for (a loose list's items).
#[test]
fn a_checkbox_toggles_its_own_task() -> TestResult {
    let _vaults = vaults_lock();
    let dir = tempfile::tempdir().map_err(error)?;
    let fixture = vault(dir.path())?;
    let text =
        "# Tasks\n\n- [ ] Call the shop\n\n- [ ] Pay rent\n\n## Work\n\n- [ ] Send invoice\n";
    std::fs::write(fixture.join("Tasks.md"), text).map_err(error)?;
    let mut shell = opened(dir.path(), &fixture, LayoutClass::Compact);
    open(&mut shell, "Tasks.md");
    let (block, _, _) = span_of(&shell, "Send invoice")?;
    shell.dispatch(Action::ReaderCheckboxTapped { block });
    let written = std::fs::read_to_string(fixture.join("Tasks.md")).map_err(error)?;
    assert_eq!(
        written,
        "# Tasks\n\n- [ ] Call the shop\n\n- [ ] Pay rent\n\n## Work\n\n- [x] Send invoice\n"
    );
    let reader = reader(&shell)?;
    let task = reader
        .blocks
        .iter()
        .find(|block| block.spans.iter().any(|span| span.text == "Send invoice"))
        .and_then(|block| block.task);
    assert_eq!(task, Some(true));
    Ok(())
}

/// S2C review, bug A3: a visit shown at a restored position keeps it when left without scrolling,
/// so a second ← restores it again.
#[test]
fn a_restored_position_survives_a_second_back() -> TestResult {
    let _vaults = vaults_lock();
    let dir = tempfile::tempdir().map_err(error)?;
    let fixture = vault(dir.path())?;
    let mut shell = opened(dir.path(), &fixture, LayoutClass::Compact);
    open(&mut shell, "Welcome.md");
    viewport(&mut shell, "welcome-scrolled")?;
    tap(&mut shell, "Basics", 1)?;
    command(&mut shell, CommandId::NavBack);
    command(&mut shell, CommandId::NavForward);
    command(&mut shell, CommandId::NavBack);
    let back = document(&shell)?;
    assert_eq!(back.path.as_deref(), Some("Welcome.md"));
    assert_eq!(
        back.restore.map(|position| position.encoded).as_deref(),
        Some("welcome-scrolled")
    );
    Ok(())
}

/// The UTF-16 offset of `needle` in `text`, after byte `from`.
fn offset_of(text: &str, needle: &str, from: usize) -> Result<u32, String> {
    let at = text
        .get(from..)
        .and_then(|rest| rest.find(needle))
        .ok_or_else(|| format!("no {needle:?}"))?
        .saturating_add(from);
    u32::try_from(text.get(..at).unwrap_or_default().encode_utf16().count()).map_err(error)
}

/// S2C review, bug A4: two taps on the paragraph after an indented code block edit there, not on
/// the code's last line.
#[test]
fn a_double_tap_after_indented_code_edits_where_it_lands() -> TestResult {
    let _vaults = vaults_lock();
    let dir = tempfile::tempdir().map_err(error)?;
    let fixture = vault(dir.path())?;
    let text = "Intro line.\n\n    let a = 1;\n    let b = 2;\n\nAfter the code.\n";
    std::fs::write(fixture.join("Code.md"), text).map_err(error)?;
    let mut shell = opened(dir.path(), &fixture, LayoutClass::Compact);
    open(&mut shell, "Code.md");
    tap(&mut shell, "After the code.", 2)?;
    let caret = editing(&shell)?.and_then(|start| start.caret);
    assert_eq!(caret, Some(offset_of(text, "After the code.", 0)?));
    Ok(())
}

/// The reading view's text, block by block.
fn reading_text(shell: &TestShell) -> Result<Vec<String>, String> {
    Ok(reader(shell)?
        .blocks
        .iter()
        .map(|block| block.spans.iter().map(|span| span.text.as_str()).collect())
        .collect())
}

/// Whether `event` reports `path` changed.
fn reports(event: &Event, path: &str) -> bool {
    matches!(event, Event::FilesChanged { paths, .. } if paths.iter().any(|changed| changed == path))
}

/// S2 review, bug 2: a note open in reading that changes outside the app (a provider refresh, a
/// sync) is read again in the same visit, put back where it was left. In editing with every edit
/// saved, the editor loads it as a new generation (S3C; the unsaved case is `editor_sync_rules`).
#[test]
fn an_open_note_changed_outside_is_read_again() -> TestResult {
    let _vaults = vaults_lock();
    let dir = tempfile::tempdir().map_err(error)?;
    let fixture = vault(dir.path())?;
    let grant = "content://external-change";
    let platform = ProviderPlatform::default();
    platform.add(grant, &DirProvider::new(&fixture), true);
    let host: Arc<dyn Platform> = Arc::new(platform);
    let mut shell =
        TestShell::with_host(config(dir.path(), LayoutClass::Compact), host).listening();
    shell.dispatch(Action::AppStarted);
    shell.dispatch(Action::VaultPicked {
        grant: grant.to_owned(),
        name: "Fixture".to_owned(),
    });
    open(&mut shell, "Taps.md");
    let visit = document(&shell)?.visit;
    viewport(&mut shell, "left-here")?;
    // Another app (a sync) rewrites the note; the provider reports a change.
    std::fs::write(fixture.join("Taps.md"), "# Taps\n\nSynced words.\n").map_err(error)?;
    shell.dispatch(Action::ProviderChanged);
    let heard = shell.await_notification(std::time::Duration::from_secs(20), |event| {
        reports(event, "Taps.md")
    });
    assert!(heard, "the catalog reported no change to Taps.md");
    assert_eq!(reading_text(&shell)?, ["Taps", "Synced words."]);
    let shown = document(&shell)?;
    assert_eq!(shown.visit, visit, "the same visit");
    assert_eq!(
        shown.restore.map(|position| position.encoded).as_deref(),
        Some("left-here")
    );
    // In editing with nothing unsaved, a change outside is loaded as a new generation.
    command(&mut shell, CommandId::NoteEdit);
    let before = editing(&shell)?.ok_or("not editing")?;
    let old = shell.editor().ok_or("no session")?;
    std::fs::write(fixture.join("Taps.md"), "# Taps\n\nSynced again.\n").map_err(error)?;
    shell.dispatch(Action::ProviderChanged);
    let heard = shell.await_notification(std::time::Duration::from_secs(20), |event| {
        reports(event, "Taps.md")
    });
    assert!(heard, "the catalog reported no second change");
    let after = editing(&shell)?.ok_or("not editing")?;
    assert!(after.generation > before.generation);
    assert_eq!(after.text, "# Taps\n\nSynced again.\n");
    let session = shell.editor().ok_or("no session")?;
    assert_eq!(session.generation(), after.generation);
    assert_eq!(session.text(), after.text);
    assert_ne!(old.generation(), session.generation());
    Ok(())
}

/// S2 review, bug 5: two taps inside line 2 of an indented code block edit at that character,
/// not 4 characters early per line (the indentation the block's text strips).
#[test]
fn a_double_tap_inside_multiline_code_edits_at_its_character() -> TestResult {
    let _vaults = vaults_lock();
    let dir = tempfile::tempdir().map_err(error)?;
    let fixture = vault(dir.path())?;
    let text =
        "Intro line.\n\n    let a = 1;\n    let b = 2;\n\n```\nfn c() {}\n  fn d() {}\n```\n";
    std::fs::write(fixture.join("Code.md"), text).map_err(error)?;
    let mut shell = opened(dir.path(), &fixture, LayoutClass::Compact);
    open(&mut shell, "Code.md");
    for (line, needle) in [("let b = 2;", "b = 2"), ("  fn d() {}", "d()")] {
        command(&mut shell, CommandId::NoteRead);
        let reader = reader(&shell)?;
        let (block, span, source) = reader
            .blocks
            .iter()
            .flat_map(|block| {
                block
                    .spans
                    .iter()
                    .enumerate()
                    .map(move |(at, span)| (block.id, at, span))
            })
            .find(|(_, _, span)| span.text.trim_end() == line)
            .map(|(block, at, span)| {
                // A shell puts the caret k characters into the span: here, at `needle`.
                let k = line.find(needle).unwrap_or_default();
                let k = u32::try_from(k).unwrap_or_default();
                (
                    block,
                    u32::try_from(at).ok(),
                    span.source_start.saturating_add(k),
                )
            })
            .ok_or_else(|| format!("no line {line:?}"))?;
        shell.dispatch(Action::ReaderTapped {
            block,
            span,
            source_offset: source,
            count: 2,
        });
        let caret = editing(&shell)?.and_then(|start| start.caret);
        assert_eq!(caret, Some(offset_of(text, needle, 0)?), "{line}");
    }
    Ok(())
}

/// S2 review, bug 7: the link sheet of a wiki link names and copies its target as written, not
/// percent-encoded; Open still follows it.
#[test]
fn copy_link_copies_a_wiki_target_as_written() -> TestResult {
    let _vaults = vaults_lock();
    let dir = tempfile::tempdir().map_err(error)?;
    let fixture = vault(dir.path())?;
    std::fs::write(fixture.join("My Note.md"), "Here.\n").map_err(error)?;
    std::fs::write(fixture.join("Spaced.md"), "See [[My Note|notes]].\n").map_err(error)?;
    let mut shell = opened(dir.path(), &fixture, LayoutClass::Compact);
    open(&mut shell, "Spaced.md");
    long_press(&mut shell, "notes", true)?;
    let rows = vec!["link.open".to_owned(), "link.copy".to_owned()];
    assert_eq!(link_sheet(&shell), Some((Some("My Note".to_owned()), rows)));
    shell.effects.clear();
    command(&mut shell, CommandId::LinkCopy);
    assert_eq!(
        shell.effects,
        [Effect::CopyText {
            text: "My Note".to_owned()
        }]
    );
    long_press(&mut shell, "notes", true)?;
    command(&mut shell, CommandId::LinkOpen);
    assert_eq!(path(&shell).as_deref(), Some("My Note.md"));
    Ok(())
}

/// S2 review, bug 4: an aliased wiki link in a property shows its label and opens its target.
#[test]
fn an_aliased_property_link_opens_its_target() -> TestResult {
    let _vaults = vaults_lock();
    let dir = tempfile::tempdir().map_err(error)?;
    let fixture = vault(dir.path())?;
    std::fs::write(
        fixture.join("Project.md"),
        "---\nproject: '[[Basics|Project overview]]'\n---\nBody.\n",
    )
    .map_err(error)?;
    let mut shell = opened(dir.path(), &fixture, LayoutClass::Compact);
    open(&mut shell, "Project.md");
    let reader = reader(&shell)?;
    assert_eq!(
        reader
            .properties
            .first()
            .map(|property| property.values.clone()),
        Some(vec![datalith_native_core::ReaderValue::Link {
            label: "Project overview".to_owned()
        }])
    );
    shell.dispatch(Action::PropertyTapped {
        property: 0,
        value: Some(0),
        count: 1,
    });
    assert_eq!(path(&shell).as_deref(), Some("Basics.md"));
    Ok(())
}

fn long_press(shell: &mut TestShell, text: &str, with_span: bool) -> TestResult {
    let (block, span, offset) = span_of(shell, text)?;
    shell.dispatch(Action::ReaderLongPressed {
        block,
        span: with_span.then_some(span),
        source_offset: offset.saturating_add(1),
    });
    Ok(())
}

/// The link sheet's title and its rows' keys, if it is shown.
fn link_sheet(shell: &TestShell) -> Option<(Option<String>, Vec<String>)> {
    match shell.snapshot().shell?.sheet? {
        datalith_native_core::SheetView::Actions { title, actions, .. }
            if actions.surface == SurfaceId::LinkActions =>
        {
            Some((
                title,
                actions.items.into_iter().map(|item| item.key).collect(),
            ))
        }
        _ => None,
    }
}

/// S2A review, B5: a long press on a link in reading opens its sheet (Open, Copy link), in a
/// read-only vault too; anywhere else it opens nothing (the shell's text selection).
#[test]
fn a_long_press_on_a_link_offers_open_and_copy() -> TestResult {
    let _vaults = vaults_lock();
    let dir = tempfile::tempdir().map_err(error)?;
    let fixture = vault(dir.path())?;
    let mut shell = opened(dir.path(), &fixture, LayoutClass::Compact);
    let rows = vec!["link.open".to_owned(), "link.copy".to_owned()];
    open(&mut shell, "Taps.md");
    long_press(&mut shell, "Plain words, ", true)?;
    assert_eq!(link_sheet(&shell), None, "plain text selects");
    // Copy link copies the link as written, and closes the sheet.
    long_press(&mut shell, "site", true)?;
    assert_eq!(
        link_sheet(&shell),
        Some((Some("https://example.com/a".to_owned()), rows.clone()))
    );
    shell.effects.clear();
    command(&mut shell, CommandId::LinkCopy);
    assert_eq!(
        shell.effects,
        [Effect::CopyText {
            text: "https://example.com/a".to_owned()
        }]
    );
    assert_eq!(link_sheet(&shell), None);
    // Found by its offset alone; Open follows it as a tap does.
    long_press(&mut shell, "Basics", false)?;
    assert_eq!(link_sheet(&shell), Some((Some("Basics".to_owned()), rows)));
    command(&mut shell, CommandId::LinkOpen);
    assert_eq!(path(&shell).as_deref(), Some("Basics.md"));
    assert_eq!(history(&shell), (vec!["Taps.md".to_owned()], vec![]));
    assert_eq!(link_sheet(&shell), None);
    // Back dismisses the sheet.
    command(&mut shell, CommandId::NavBack);
    long_press(&mut shell, "Nowhere", true)?;
    assert!(link_sheet(&shell).is_some());
    shell.dispatch(Action::SystemBack);
    assert_eq!(link_sheet(&shell), None);
    assert_eq!(path(&shell).as_deref(), Some("Taps.md"));
    // Not in editing, and its rows do nothing without the sheet.
    command(&mut shell, CommandId::NoteEdit);
    shell.dispatch(Action::ReaderLongPressed {
        block: 1,
        span: Some(1),
        source_offset: 0,
    });
    assert_eq!(link_sheet(&shell), None);
    command(&mut shell, CommandId::LinkOpen);
    assert_eq!(path(&shell).as_deref(), Some("Taps.md"));
    // A read-only vault offers it too: `read_only_notes_never_edit`.
    Ok(())
}

/// S2A review, B6: a tap on an image of the vault in reading shows the image, as a followed link:
/// ← comes back to the note.
#[test]
fn a_tapped_image_shows_and_back_returns() -> TestResult {
    let _vaults = vaults_lock();
    let dir = tempfile::tempdir().map_err(error)?;
    let fixture = vault(dir.path())?;
    let image = "examples/bases/notes/covers/deep-work.png";
    std::fs::write(
        fixture.join("Pictures.md"),
        format!("![Deep work]({image})\n\n![Missing](nowhere.png)\n"),
    )
    .map_err(error)?;
    let mut shell = opened(dir.path(), &fixture, LayoutClass::Compact);
    open(&mut shell, "Pictures.md");
    let reader = reader(&shell)?;
    let spans: Vec<(u32, String, Option<String>)> = reader
        .blocks
        .iter()
        .flat_map(|block| {
            block
                .spans
                .iter()
                .filter(|span| span.role == SpanRole::Image)
                .map(|span| (block.id, span.text.clone(), span.file.clone()))
        })
        .collect();
    // A missing image shows the target its author wrote (iOS design), not its alternative text.
    assert_eq!(
        spans,
        [
            (0, "Deep work".to_owned(), Some(image.to_owned())),
            (1, "nowhere.png".to_owned(), None)
        ],
        "{reader:?}"
    );
    // An image that is no file of the vault does nothing.
    shell.dispatch(Action::ReaderTapped {
        block: 1,
        span: Some(0),
        source_offset: 0,
        count: 1,
    });
    assert_eq!(path(&shell).as_deref(), Some("Pictures.md"));
    shell.dispatch(Action::ReaderTapped {
        block: 0,
        span: Some(0),
        source_offset: 0,
        count: 1,
    });
    assert_eq!(path(&shell).as_deref(), Some(image));
    assert!(matches!(document(&shell)?.body, DocumentBody::Image { .. }));
    assert_eq!(history(&shell), (vec!["Pictures.md".to_owned()], vec![]));
    command(&mut shell, CommandId::NavBack);
    assert_eq!(path(&shell).as_deref(), Some("Pictures.md"));
    Ok(())
}

/// S2I review: a Markdown image is read from its note's folder first, then vault-wide: in
/// `Trips/Plan.md`, `map.png` is `Trips/map.png`, drawn and shown on a tap, not the root's.
#[test]
fn an_image_is_read_beside_its_note_first() -> TestResult {
    let _vaults = vaults_lock();
    let dir = tempfile::tempdir().map_err(error)?;
    let fixture = vault(dir.path())?;
    let cover = fixture.join("examples/bases/notes/covers/deep-work.png");
    std::fs::create_dir_all(fixture.join("Trips")).map_err(error)?;
    std::fs::copy(&cover, fixture.join("map.png")).map_err(error)?;
    std::fs::copy(&cover, fixture.join("Trips/map.png")).map_err(error)?;
    std::fs::copy(&cover, fixture.join("Trips/only-there.png")).map_err(error)?;
    std::fs::write(
        fixture.join("Trips/Plan.md"),
        "![Route map](map.png)\n\n![Elsewhere](deep-work.png)\n",
    )
    .map_err(error)?;
    std::fs::write(fixture.join("Root.md"), "![Route map](map.png)\n").map_err(error)?;
    let mut shell = opened(dir.path(), &fixture, LayoutClass::Compact);
    let files = |shell: &TestShell| -> Result<Vec<Option<String>>, String> {
        Ok(reader(shell)?
            .blocks
            .iter()
            .flat_map(|block| block.spans.iter())
            .filter(|span| span.role == SpanRole::Image)
            .map(|span| span.file.clone())
            .collect())
    };
    open(&mut shell, "Root.md");
    assert_eq!(files(&shell)?, [Some("map.png".to_owned())]);
    open(&mut shell, "Trips/Plan.md");
    // Beside the note, then the vault-wide lookup.
    assert_eq!(
        files(&shell)?,
        [
            Some("Trips/map.png".to_owned()),
            Some("examples/bases/notes/covers/deep-work.png".to_owned())
        ]
    );
    // The viewer shows the same file.
    shell.dispatch(Action::ReaderTapped {
        block: 0,
        span: Some(0),
        source_offset: 0,
        count: 1,
    });
    assert_eq!(path(&shell).as_deref(), Some("Trips/map.png"));
    assert!(matches!(document(&shell)?.body, DocumentBody::Image { .. }));
    Ok(())
}

/// S2A review, B7: the reader names its two-tap action "Edit here" for `VoiceOver` and
/// `TalkBack`, in a writable vault only.
#[test]
fn the_reader_names_edit_here() -> TestResult {
    let _vaults = vaults_lock();
    let dir = tempfile::tempdir().map_err(error)?;
    let fixture = vault(dir.path())?;
    let mut shell = opened(dir.path(), &fixture, LayoutClass::Compact);
    open(&mut shell, "Taps.md");
    assert_eq!(reader(&shell)?.edit_action.as_deref(), Some("Edit here"));
    // None in a read-only vault: `read_only_notes_never_edit`.
    Ok(())
}

/// S2I: the reader names one tap on an image of the vault "Open image" for `VoiceOver` and
/// `TalkBack` (it shows the file), in a read-only vault too, where the tap works the same.
#[test]
fn the_reader_names_open_image() -> TestResult {
    let _vaults = vaults_lock();
    let dir = tempfile::tempdir().map_err(error)?;
    let fixture = vault(dir.path())?;
    std::fs::write(
        fixture.join("Pictures.md"),
        "![Deep work](examples/bases/notes/covers/deep-work.png)\n",
    )
    .map_err(error)?;
    let mut shell = opened(dir.path(), &fixture, LayoutClass::Compact);
    open(&mut shell, "Pictures.md");
    assert_eq!(reader(&shell)?.image_action, "Open image");
    // The same in a read-only vault: `read_only_notes_never_edit`.
    Ok(())
}
