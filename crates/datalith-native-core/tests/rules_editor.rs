//! The editor plane (S3C; architecture §2.6, §2.7, §11 decisions 4–7): typing scripts replayed
//! through `EditorSession` the way each shell's widget reports them, composition included.
//!
//! `Widget` stands for `UITextView` and Compose's `TextFieldState`: it owns the text, the
//! selection and the input method's marked text, reports every change to the session, and applies
//! the plans the session returns. The core thread runs in the `TestShell`, on its virtual clock.
#![allow(clippy::panic_in_result_fn, reason = "a test fails by asserting")]

use std::path::{Path, PathBuf};
use std::time::Duration;

use datalith_native_core::Platform;
use datalith_native_core::catalog::SurfaceId;
use datalith_native_core::editor::{AUTOSAVE, COMPOSING_WAIT};
use datalith_native_core::testing::{DirProvider, ProviderPlatform, TestShell};
use datalith_native_core::update::Event;
use datalith_native_core::{
    Action, AppConfig, CommandId, DocumentBody, EditPlan, EditorInput, EditorReply, EditorSession,
    EditorStart, IconId, KeyboardBarView, LayoutClass, PlatformKind, TextRange, UndoAvailability,
};

type TestResult = Result<(), String>;

/// The wiki link suggestion debounce (the desktop's).
const SUGGEST: Duration = Duration::from_millis(50);

const MS: Duration = Duration::from_millis(1);

fn error(error: impl std::fmt::Display) -> String {
    error.to_string()
}

/// One cache folder for the whole binary: the core declares the first one it is given as the
/// vault environment's data folder for the whole process. Drafts live in each test's `data_dir`.
fn cache_dir() -> &'static Path {
    static CACHE: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    CACHE.get_or_init(|| {
        Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join("rules-editor-cache")
            .join(std::process::id().to_string())
    })
}

fn config(dir: &Path, platform: PlatformKind) -> AppConfig {
    AppConfig {
        data_dir: dir.join("data").display().to_string(),
        cache_dir: cache_dir().display().to_string(),
        platform,
        layout: LayoutClass::Compact,
        system_dark: false,
        locale: "en".to_owned(),
    }
}

/// The docs vault copied to `dir/Fixture`, with a note to write in and a note with a CJK name.
fn vault(dir: &Path) -> Result<PathBuf, String> {
    let vault = dir.join("Fixture");
    datalith_vault::testing::copy_docs_vault(&vault).map_err(error)?;
    std::fs::write(vault.join("Scratch.md"), "").map_err(error)?;
    std::fs::write(vault.join("笔记本.md"), "# 笔记本\n").map_err(error)?;
    vault.canonicalize().map_err(error)
}

fn opened(dir: &Path, fixture: &Path, platform: PlatformKind) -> TestShell {
    let mut shell = TestShell::new(config(dir, platform));
    shell.dispatch(Action::AppStarted);
    shell.dispatch(Action::VaultPicked {
        grant: fixture.display().to_string(),
        name: "Fixture".to_owned(),
    });
    shell
}

fn read(file: &Path) -> Result<String, String> {
    std::fs::read_to_string(file).map_err(error)
}

/// Makes `file` read-only, or writable again: a save to it fails while it is read-only.
fn lock_file(file: &Path, locked: bool) -> TestResult {
    use std::os::unix::fs::PermissionsExt as _;
    let mode = if locked { 0o444 } else { 0o644 };
    std::fs::set_permissions(file, std::fs::Permissions::from_mode(mode)).map_err(error)
}

fn editor_start(shell: &TestShell) -> Option<EditorStart> {
    match shell.snapshot().document?.body {
        DocumentBody::NoteEditing { editor } => Some(editor),
        _ => None,
    }
}

fn keyboard(shell: &TestShell) -> Result<KeyboardBarView, String> {
    shell
        .snapshot()
        .keyboard
        .ok_or_else(|| "no keyboard slice".to_owned())
}

fn keys(view: &KeyboardBarView) -> Vec<String> {
    view.bar.items.iter().map(|item| item.key.clone()).collect()
}

fn toasts(shell: &TestShell) -> Vec<String> {
    shell
        .snapshot()
        .shell
        .map_or_default(|view| view.toasts.into_iter().map(|toast| toast.text).collect())
}

fn units(text: &str) -> u32 {
    u32::try_from(text.encode_utf16().count()).unwrap_or(u32::MAX)
}

/// A native text widget: the text, the selection and the input method's marked range, in UTF-16
/// code units as `UITextView` and `TextFieldState` count them. Every change is reported to the
/// session; a plan is applied as the shells apply it, edits in order, then the selection.
struct Widget {
    text: Vec<u16>,
    selection: (u32, u32),
    marked: Option<(u32, u32)>,
    /// The widget owns the undo history (iOS): what it reports with each change.
    platform_undo: Option<UndoAvailability>,
}

impl Widget {
    /// Loads the editor's start, as the shell does for a new generation.
    fn load(shell: &TestShell) -> Result<Self, String> {
        let start = editor_start(shell).ok_or("not editing")?;
        let caret = start.caret.unwrap_or(0);
        Ok(Self {
            text: start.text.encode_utf16().collect(),
            selection: (caret, caret),
            marked: None,
            platform_undo: None,
        })
    }

    fn text(&self) -> String {
        String::from_utf16_lossy(&self.text)
    }

    fn splice(&mut self, start: u32, end: u32, with: &str) {
        let at = |offset: u32| usize::try_from(offset).unwrap_or(usize::MAX);
        let (start, end) = (at(start), at(end));
        let tail = self.text.split_off(end);
        self.text.truncate(start);
        self.text.extend(with.encode_utf16());
        self.text.extend(tail);
    }

    fn report(&self, shell: &mut TestShell) {
        self.send(shell, false);
    }

    /// Reports the widget's state; `paste` when the change came from a paste, a drop or autofill.
    fn send(&self, shell: &mut TestShell, paste: bool) {
        let input = EditorInput {
            text: self.text(),
            selection: TextRange {
                start: self.selection.0,
                end: self.selection.1,
            },
            composing: self.marked.is_some(),
            platform_undo: self.platform_undo,
            paste,
        };
        shell.edit(|session| session.text_changed(input));
    }

    /// What is replaced next: the marked text, else the selection.
    fn target(&self) -> (u32, u32) {
        self.marked.unwrap_or(self.selection)
    }

    /// Typed or pasted text, committed at once.
    fn insert(&mut self, shell: &mut TestShell, text: &str) {
        let (start, end) = self.target();
        self.splice(start, end, text);
        let caret = start.saturating_add(units(text));
        self.selection = (caret, caret);
        self.marked = None;
        self.report(shell);
    }

    /// Pasted text, which the shell reports as a paste: its own undo step, however short.
    fn paste(&mut self, shell: &mut TestShell, text: &str) {
        let (start, end) = self.target();
        self.splice(start, end, text);
        let caret = start.saturating_add(units(text));
        self.selection = (caret, caret);
        self.marked = None;
        self.send(shell, true);
    }

    /// The input method's marked text becomes `text` (pinyin, a swiped word, dictation).
    fn compose(&mut self, shell: &mut TestShell, text: &str) {
        let (start, end) = self.target();
        self.splice(start, end, text);
        let caret = start.saturating_add(units(text));
        self.selection = (caret, caret);
        self.marked = Some((start, caret));
        self.report(shell);
    }

    fn backspace(&mut self, shell: &mut TestShell) {
        let (start, end) = self.selection;
        let start = if start == end {
            start.saturating_sub(1)
        } else {
            start
        };
        self.splice(start, end, "");
        self.selection = (start, start);
        self.report(shell);
    }

    /// The caret moved (a tap): no change of text.
    fn select(&mut self, shell: &mut TestShell, start: u32, end: u32) {
        self.selection = (start, end);
        self.marked = None;
        let selection = TextRange { start, end };
        shell.edit(|session| session.selection_changed(selection, false));
    }

    /// The shell applies a plan in the same turn: the edits in order, then the selection.
    fn apply(&mut self, shell: &mut TestShell, plan: &EditPlan) {
        for edit in &plan.edits {
            self.splice(edit.start, edit.end, &edit.replacement);
        }
        self.selection = (plan.selection.start, plan.selection.end);
        self.marked = None;
        self.report(shell);
    }

    /// A keyboard bar key, as the shell sends every item of the bar.
    fn key(&mut self, shell: &mut TestShell, id: CommandId) -> Result<EditorReply, String> {
        // iOS commits marked text before a command (`unmarkText`).
        if self.marked.take().is_some() {
            self.report(shell);
        }
        let reply = shell
            .edit(|session| session.command(id))
            .ok_or("no editing session")?;
        if let EditorReply::Apply { plan } = &reply {
            self.apply(shell, plan);
        }
        Ok(reply)
    }

    /// Return: the core's plan when it has one, else the widget's plain line break.
    fn enter(&mut self, shell: &mut TestShell) -> Result<(), String> {
        let plan = shell
            .edit(EditorSession::plan_return)
            .ok_or("no editing session")?;
        match plan {
            Some(plan) => self.apply(shell, &plan),
            None => self.insert(shell, "\n"),
        }
        Ok(())
    }
}

/// Opens `path` in editing, keyboard up, and loads it into a widget.
fn edit(shell: &mut TestShell, path: &str) -> Result<Widget, String> {
    shell.dispatch(Action::FileOpened {
        path: path.to_owned(),
    });
    shell.dispatch(Action::Command {
        id: CommandId::NoteEdit,
    });
    shell.edit(|session| session.keyboard_changed(true));
    Widget::load(shell)
}

/// The keyboard bar (§11, decision 4; handbook "Note"): the same keys in the same order on both
/// platforms, ✓ pinned in its own group; it replaces the content bar while the keyboard is up;
/// wiki link suggestions replace the keys from three characters on, never ✓; Undo and Redo are
/// greyed by whoever owns the history; every key goes to the session, none to `dispatch`.
#[test]
#[expect(clippy::too_many_lines, reason = "one journey per platform, in order")]
fn keyboard_bar_rules() -> TestResult {
    let order = [
        ("editor.undo", "Undo", IconId::Undo),
        ("editor.wikilink", "Wiki link", IconId::Link),
        ("editor.task", "Task", IconId::Checkbox),
        ("editor.heading", "Heading", IconId::Heading),
        ("editor.bold", "Bold", IconId::Bold),
        ("editor.italic", "Italic", IconId::Italic),
        ("editor.indent", "Indent", IconId::Indent),
        ("editor.outdent", "Outdent", IconId::Outdent),
        ("editor.redo", "Redo", IconId::Redo),
        ("editor.done", "Done", IconId::Check),
    ];
    let mut bars = Vec::new();
    for platform in [PlatformKind::Ios, PlatformKind::Android] {
        let dir = tempfile::tempdir().map_err(error)?;
        let fixture = vault(dir.path())?;
        let mut shell = opened(dir.path(), &fixture, platform);
        shell.dispatch(Action::FileOpened {
            path: "Scratch.md".to_owned(),
        });
        // Reading: no keyboard bar, no session.
        let view = keyboard(&shell)?;
        assert!(!view.visible && view.bar.items.is_empty() && view.generation == 0);
        assert!(shell.editor().is_none());
        // Editing, keyboard down: the content bar shows, the keyboard bar does not.
        shell.dispatch(Action::Command {
            id: CommandId::NoteEdit,
        });
        let start = editor_start(&shell).ok_or("not editing")?;
        let view = keyboard(&shell)?;
        assert_eq!(view.generation, start.generation);
        assert!(!view.visible);
        assert!(shell.snapshot().bars.is_some_and(|bars| bars.visible));
        // Keyboard up: the keyboard bar replaces the content bar.
        shell.edit(|session| session.keyboard_changed(true));
        let view = keyboard(&shell)?;
        assert!(view.visible);
        assert!(shell.snapshot().bars.is_some_and(|bars| !bars.visible));
        assert_eq!(view.bar.surface, SurfaceId::KeyboardBar);
        let shown: Vec<(&str, &str, IconId, u8, bool)> = view
            .bar
            .items
            .iter()
            .map(|item| {
                (
                    item.key.as_str(),
                    item.label.as_str(),
                    item.icon,
                    item.group,
                    item.enabled,
                )
            })
            .collect();
        let expected: Vec<(&str, &str, IconId, u8, bool)> = order
            .iter()
            .map(|(key, label, icon)| {
                let done = *key == "editor.done";
                let undo = matches!(*key, "editor.undo" | "editor.redo");
                (*key, *label, *icon, u8::from(done), !undo)
            })
            .collect();
        assert_eq!(shown, expected, "{platform:?}: the keys, in order, ✓ last");
        bars.push(view.bar.clone());

        // Undo is enabled once there is something to undo, whoever owns the history.
        let mut widget = Widget::load(&shell)?;
        if platform == PlatformKind::Ios {
            widget.platform_undo = Some(UndoAvailability {
                can_undo: true,
                can_redo: false,
            });
        }
        widget.insert(&mut shell, "See ");
        let enabled: Vec<bool> = keyboard(&shell)?
            .bar
            .items
            .iter()
            .filter(|item| matches!(item.key.as_str(), "editor.undo" | "editor.redo"))
            .map(|item| item.enabled)
            .collect();
        assert_eq!(enabled, [true, false], "{platform:?}");
        let undo = widget.key(&mut shell, CommandId::EditorUndo)?;
        match platform {
            PlatformKind::Ios => {
                assert_eq!(undo, EditorReply::SystemUndo);
                // The undo manager changes without a change of text: the keys follow it.
                widget.platform_undo = Some(UndoAvailability {
                    can_undo: false,
                    can_redo: true,
                });
                widget.report(&mut shell);
                let enabled: Vec<bool> = keyboard(&shell)?
                    .bar
                    .items
                    .iter()
                    .filter(|item| matches!(item.key.as_str(), "editor.undo" | "editor.redo"))
                    .map(|item| item.enabled)
                    .collect();
                assert_eq!(enabled, [false, true]);
            }
            PlatformKind::Android => {
                assert!(matches!(undo, EditorReply::Apply { .. }));
                assert_eq!(widget.text(), "");
                widget.key(&mut shell, CommandId::EditorRedo)?;
                assert_eq!(widget.text(), "See ");
            }
        }

        // Two characters after `[[` suggest nothing; three replace the keys with notes, ✓ stays.
        widget.insert(&mut shell, "[[Ba");
        shell.advance(SUGGEST);
        assert!(keyboard(&shell)?.suggestions.is_empty(), "{platform:?}");
        widget.insert(&mut shell, "s");
        assert!(
            keyboard(&shell)?.suggestions.is_empty(),
            "debounced: nothing before {SUGGEST:?}"
        );
        shell.advance(SUGGEST);
        let view = keyboard(&shell)?;
        assert_eq!(keys(&view), ["editor.done"], "{platform:?}");
        let basics = view
            .suggestions
            .iter()
            .find(|suggestion| suggestion.key == "Basics.md")
            .ok_or("Basics is not suggested")?;
        assert_eq!(basics.label, "Basics");
        assert_eq!(basics.target, "Basics");
        assert_eq!(basics.highlight, Some(TextRange { start: 0, end: 3 }));
        assert!(
            view.suggestions.iter().all(|s| s.key != "Scratch.md"),
            "a note is never suggested in itself"
        );
        // A chip replaces the link being typed; the keys come back.
        let target = basics.target.clone();
        let plan = shell
            .edit(|session| session.accept_suggestion(&target))
            .flatten()
            .ok_or("no plan for the chip")?;
        widget.apply(&mut shell, &plan);
        assert_eq!(widget.text(), "See [[Basics]]");
        assert_eq!(widget.selection, (14, 14));
        let view = keyboard(&shell)?;
        assert_eq!(view.suggestions.len(), 0, "{:?}", view.suggestions);
        assert_eq!(view.bar.items.len(), order.len());
        // A chip with no link being typed any more changes nothing.
        assert_eq!(
            shell.edit(|session| session.accept_suggestion("Basics")),
            Some(None)
        );

        // Keys are the session's: dispatched as commands, they do nothing.
        let text = widget.text();
        shell.dispatch(Action::Command {
            id: CommandId::EditorBold,
        });
        assert_eq!(shell.editor().map(|session| session.text()), Some(text));
        assert!(editor_start(&shell).is_some());

        // ✓ goes back to reading, saved; the keyboard bar goes.
        assert_eq!(
            widget.key(&mut shell, CommandId::EditorDone)?,
            EditorReply::Nothing
        );
        assert!(editor_start(&shell).is_none());
        assert!(!keyboard(&shell)?.visible);
        assert!(shell.editor().is_none());
        assert_eq!(read(&fixture.join("Scratch.md"))?, "See [[Basics]]");
    }
    assert_eq!(bars.first(), bars.last(), "the same bar on iOS and Android");
    Ok(())
}

/// Text sync (§2.7): the widget's text is the truth and the document view never changes on
/// keystrokes; autosave 600 ms after the last change; a composition defers it, at most 5 s; a
/// pause saves at once; an external change loads into a clean editor as a new generation and is
/// saved over when the user's text is not saved; a failed save keeps the text, says so once and
/// leaves a draft that the next launch restores; Return follows the list rules, never while
/// composing.
#[test]
#[expect(clippy::too_many_lines, reason = "one editing session, in order")]
fn editor_sync_rules() -> TestResult {
    let dir = tempfile::tempdir().map_err(error)?;
    let fixture = vault(dir.path())?;
    let note = fixture.join("Scratch.md");
    let mut shell = opened(dir.path(), &fixture, PlatformKind::Android);
    let mut widget = edit(&mut shell, "Scratch.md")?;
    let generation = editor_start(&shell).ok_or("not editing")?.generation;

    // Keystrokes never send the document again.
    let documents = shell
        .updates
        .iter()
        .filter(|u| u.document.is_some())
        .count();
    widget.insert(&mut shell, "Hello");
    widget.insert(&mut shell, " world");
    assert_eq!(
        shell
            .updates
            .iter()
            .filter(|u| u.document.is_some())
            .count(),
        documents,
        "DocumentView changed on a keystroke"
    );

    // Autosave: 600 ms after the last change, and not before.
    shell.advance(AUTOSAVE.saturating_sub(MS));
    assert_eq!(read(&note)?, "");
    widget.insert(&mut shell, "!");
    shell.advance(AUTOSAVE.saturating_sub(MS));
    assert_eq!(read(&note)?, "", "a change restarts the delay");
    shell.advance(MS);
    assert_eq!(read(&note)?, "Hello world!");

    // A composition defers the save, at most COMPOSING_WAIT; its commit saves 600 ms later.
    widget.insert(&mut shell, " ");
    widget.compose(&mut shell, "n");
    widget.compose(&mut shell, "ni");
    shell.advance(AUTOSAVE.saturating_add(COMPOSING_WAIT).saturating_sub(MS));
    assert_eq!(
        read(&note)?,
        "Hello world!",
        "provisional text is not written"
    );
    widget.insert(&mut shell, "你");
    shell.advance(AUTOSAVE);
    assert_eq!(read(&note)?, "Hello world! 你", "{:?}", toasts(&shell));
    widget.compose(&mut shell, "h");
    shell.advance(AUTOSAVE.saturating_mul(2).saturating_add(COMPOSING_WAIT));
    assert_eq!(
        read(&note)?,
        "Hello world! 你h",
        "a composition that never ends is saved after the wait"
    );
    widget.insert(&mut shell, "好");
    shell.advance(AUTOSAVE);
    assert_eq!(read(&note)?, "Hello world! 你好");

    // A pause saves at once.
    widget.insert(&mut shell, ".");
    shell.dispatch(Action::AppPaused);
    assert_eq!(read(&note)?, "Hello world! 你好.");

    // Its own save is no external change.
    let session = shell.state().vault.as_ref().ok_or("no vault")?.session;
    let changed = |shell: &mut TestShell| {
        shell.send(Event::FilesChanged {
            session,
            paths: vec!["Scratch.md".to_owned()],
        });
    };
    changed(&mut shell);
    assert_eq!(
        editor_start(&shell).map(|start| start.generation),
        Some(generation)
    );

    // An external change with every edit saved: a new generation with the file's text. The old
    // session's reports are ignored; the shell loads the new start.
    let old = shell.editor().ok_or("no session")?;
    std::fs::write(&note, "Synced.").map_err(error)?;
    changed(&mut shell);
    let start = editor_start(&shell).ok_or("not editing")?;
    assert!(start.generation > generation);
    assert_eq!(start.text, "Synced.");
    assert!(start.focus, "the keyboard stays up");
    // The widget typed before it loaded the new start: its report reaches the old session.
    old.text_changed(EditorInput {
        text: format!("{} stale", widget.text()),
        selection: TextRange::caret(0),
        composing: false,
        platform_undo: None,
        paste: false,
    });
    shell.pump();
    assert_eq!(shell.editor().map(|s| s.text()).as_deref(), Some("Synced."));
    assert_eq!(
        shell
            .state()
            .editor
            .as_ref()
            .map(|editor| editor.text.to_string())
            .as_deref(),
        Some("Synced.")
    );
    shell.advance(AUTOSAVE);
    assert_eq!(read(&note)?, "Synced.", "an old session never saves");
    let mut widget = Widget::load(&shell)?;
    assert_eq!(keyboard(&shell)?.generation, start.generation);

    // An external change while the user's text is not saved: the text stays, and its save writes
    // over the file and says so.
    widget.insert(&mut shell, " Mine.");
    std::fs::write(&note, "Theirs.").map_err(error)?;
    changed(&mut shell);
    assert_eq!(
        editor_start(&shell).map(|start| start.generation),
        Some(start.generation)
    );
    shell.advance(AUTOSAVE);
    assert_eq!(read(&note)?, "Synced. Mine.");
    assert!(
        toasts(&shell)
            .iter()
            .any(|text| text == "Scratch changed in another app. Your version was saved over it")
    );

    // Return: the list rules; the plain line break while an input method composes.
    widget.insert(&mut shell, "\n- milk");
    widget.enter(&mut shell)?;
    assert_eq!(widget.text(), "Synced. Mine.\n- milk\n- ");
    widget.enter(&mut shell)?;
    assert_eq!(
        widget.text(),
        "Synced. Mine.\n- milk\n",
        "an empty item ends the list"
    );
    widget.insert(&mut shell, "- egg");
    widget.compose(&mut shell, "s");
    assert_eq!(
        shell.edit(EditorSession::plan_return),
        Some(None),
        "no plan while composing"
    );

    // A failed save keeps the text, says so once, and leaves a draft.
    widget.insert(&mut shell, "s");
    lock_file(&note, true)?;
    shell.advance(AUTOSAVE);
    widget.insert(&mut shell, " and ham");
    shell.advance(AUTOSAVE);
    let failures = toasts(&shell)
        .iter()
        .filter(|text| text.starts_with("Scratch couldn't be saved"))
        .count();
    assert_eq!(failures, 1, "{:?}", toasts(&shell));
    let unsaved = widget.text();
    assert_eq!(shell.editor().map(|s| s.text()), Some(unsaved.clone()));
    // The app is killed; at the next launch it reopens the note, in editing with its draft, and
    // saves it.
    drop(shell);
    lock_file(&note, false)?;
    assert_ne!(read(&note)?, unsaved);
    let mut shell = TestShell::new(config(dir.path(), PlatformKind::Android));
    shell.dispatch(Action::AppStarted);
    let start = editor_start(&shell).ok_or("the draft did not open in editing")?;
    assert_eq!(start.text, unsaved);
    assert!(!start.focus);
    assert!(
        toasts(&shell)
            .iter()
            .any(|text| text == "Restored unsaved changes to Scratch")
    );
    assert_eq!(read(&note)?, unsaved, "the draft saves at once");
    shell.dispatch(Action::EditorKeyboardDone);
    shell.dispatch(Action::FileOpened {
        path: "Scratch.md".to_owned(),
    });
    assert!(
        editor_start(&shell).is_none(),
        "the draft is gone once saved"
    );
    Ok(())
}

/// The core's undo stack (§2.6, Android): one step per typing burst, per command, per Return, per
/// paste and per composition; a burst ends on a line break, a caret jump or a 1 s pause; Redo
/// replays; a new edit clears Redo; at most 200 steps. iOS keeps its own history: Undo and Redo
/// ask the widget's undo manager and the core records nothing.
#[test]
fn undo_stack_rules() -> TestResult {
    let dir = tempfile::tempdir().map_err(error)?;
    let fixture = vault(dir.path())?;
    let mut shell = opened(dir.path(), &fixture, PlatformKind::Android);
    let mut widget = edit(&mut shell, "Scratch.md")?;
    let undo = |widget: &mut Widget, shell: &mut TestShell| -> Result<String, String> {
        widget.key(shell, CommandId::EditorUndo)?;
        Ok(widget.text())
    };
    let tick = Duration::from_millis(150);

    // A burst of typing is one step.
    for character in ["H", "e", "y"] {
        widget.insert(&mut shell, character);
        shell.advance(tick);
    }
    assert_eq!(undo(&mut widget, &mut shell)?, "");
    widget.key(&mut shell, CommandId::EditorRedo)?;
    assert_eq!(widget.text(), "Hey");
    assert_eq!(widget.selection, (3, 3));

    // A 1 s pause ends the burst; so does a caret jump; a backspace joins its burst.
    for character in [" ", "y", "o"] {
        widget.insert(&mut shell, character);
    }
    shell.advance(Duration::from_secs(1));
    widget.insert(&mut shell, "u");
    widget.backspace(&mut shell);
    widget.insert(&mut shell, "u");
    widget.insert(&mut shell, "!");
    assert_eq!(widget.text(), "Hey you!");
    widget.select(&mut shell, 0, 0);
    for character in ["O", "h", " "] {
        widget.insert(&mut shell, character);
    }
    assert_eq!(undo(&mut widget, &mut shell)?, "Hey you!");
    assert_eq!(undo(&mut widget, &mut shell)?, "Hey yo");
    assert_eq!(undo(&mut widget, &mut shell)?, "Hey");
    widget.key(&mut shell, CommandId::EditorRedo)?;
    assert_eq!(widget.text(), "Hey yo");

    // A new edit clears Redo.
    widget.insert(&mut shell, "?");
    let view = keyboard(&shell)?;
    let redo = view.bar.items.iter().find(|item| item.key == "editor.redo");
    assert!(redo.is_some_and(|item| !item.enabled), "Redo is greyed");
    assert!(matches!(
        widget.key(&mut shell, CommandId::EditorRedo)?,
        EditorReply::Nothing
    ));

    // A command is one step, its own: Bold on the word, then Undo restores it, caret included.
    widget.select(&mut shell, 0, 3);
    widget.key(&mut shell, CommandId::EditorBold)?;
    assert_eq!(widget.text(), "**Hey** yo?");
    assert_eq!(undo(&mut widget, &mut shell)?, "Hey yo?");
    assert_eq!(widget.selection, (0, 3));

    // A line break ends the burst; Return in a list is one step.
    let end = units(&widget.text());
    widget.select(&mut shell, end, end);
    widget.insert(&mut shell, "\n");
    widget.insert(&mut shell, "- a");
    widget.enter(&mut shell)?;
    widget.insert(&mut shell, "b");
    assert_eq!(widget.text(), "Hey yo?\n- a\n- b");
    assert_eq!(undo(&mut widget, &mut shell)?, "Hey yo?\n- a\n- ");
    assert_eq!(undo(&mut widget, &mut shell)?, "Hey yo?\n- a");
    assert_eq!(undo(&mut widget, &mut shell)?, "Hey yo?\n");
    assert_eq!(undo(&mut widget, &mut shell)?, "Hey yo?");

    // A paste is its own step, between typed characters.
    widget.insert(&mut shell, " ");
    widget.insert(&mut shell, "x");
    widget.insert(&mut shell, "PASTED TEXT");
    widget.insert(&mut shell, "y");
    assert_eq!(undo(&mut widget, &mut shell)?, "Hey yo? xPASTED TEXT");
    assert_eq!(undo(&mut widget, &mut shell)?, "Hey yo? x");

    // A composition is one step, however the input method rewrites its marked text.
    shell.advance(Duration::from_secs(2));
    widget.compose(&mut shell, "n");
    widget.compose(&mut shell, "ni");
    widget.compose(&mut shell, "ni h");
    widget.compose(&mut shell, "nihao");
    widget.insert(&mut shell, "你好");
    assert_eq!(widget.text(), "Hey yo? x你好");
    assert_eq!(undo(&mut widget, &mut shell)?, "Hey yo? x");

    // The stack keeps 200 steps.
    let session = shell.editor().ok_or("no session")?;
    for _ in 0..210 {
        widget.insert(&mut shell, "\n");
    }
    assert_eq!(session.undo_depth(), 200);

    // iOS: the platform's undo manager; the core keeps no stack.
    let dir = tempfile::tempdir().map_err(error)?;
    let fixture = vault(dir.path())?;
    let mut ios = opened(dir.path(), &fixture, PlatformKind::Ios);
    let mut widget = edit(&mut ios, "Scratch.md")?;
    widget.insert(&mut ios, "typed");
    widget.select(&mut ios, 0, 5);
    widget.key(&mut ios, CommandId::EditorBold)?;
    assert_eq!(widget.text(), "**typed**");
    assert_eq!(ios.editor().map(|session| session.undo_depth()), Some(0));
    assert_eq!(
        widget.key(&mut ios, CommandId::EditorUndo)?,
        EditorReply::SystemUndo
    );
    assert_eq!(
        widget.key(&mut ios, CommandId::EditorRedo)?,
        EditorReply::SystemRedo
    );
    Ok(())
}

/// Typing scripts with input methods (S3C "Done when"): pinyin composing a wiki link to a note
/// with a CJK name, dictation that rewrites its phrase before it commits, and emoji made of
/// surrogate pairs and a modifier. Every plan counts UTF-16 code units; a selection that splits
/// a surrogate pair gets no plan.
#[test]
fn typing_scripts_replay() -> TestResult {
    let dir = tempfile::tempdir().map_err(error)?;
    let fixture = vault(dir.path())?;
    let note = fixture.join("Scratch.md");
    let mut shell = opened(dir.path(), &fixture, PlatformKind::Android);
    let mut widget = edit(&mut shell, "Scratch.md")?;

    // Pinyin: `[[` then the IME composes "bijiben" and commits 笔记本. The suggestion comes from
    // the committed characters, and the chip writes the note's name.
    widget.insert(&mut shell, "见 [[");
    for marked in ["b", "bi", "biji", "bijiben"] {
        widget.compose(&mut shell, marked);
    }
    widget.insert(&mut shell, "笔记本");
    shell.advance(SUGGEST);
    let chip = keyboard(&shell)?
        .suggestions
        .into_iter()
        .find(|suggestion| suggestion.key == "笔记本.md")
        .ok_or("笔记本 is not suggested")?;
    assert_eq!(chip.highlight, Some(TextRange { start: 0, end: 3 }));
    let plan = shell
        .edit(|session| session.accept_suggestion(&chip.target))
        .flatten()
        .ok_or("no plan for the chip")?;
    widget.apply(&mut shell, &plan);
    assert_eq!(widget.text(), "见 [[笔记本]]");
    assert_eq!(widget.selection, (9, 9));

    // Dictation: the phrase is marked while it is heard, rewritten, then committed: one step,
    // saved only once committed (or after the wait).
    widget.insert(&mut shell, " ");
    shell.advance(Duration::from_secs(2));
    let saved = read(&note)?;
    widget.compose(&mut shell, "hello");
    widget.compose(&mut shell, "hello word");
    shell.advance(AUTOSAVE);
    assert_eq!(read(&note)?, saved, "a phrase being dictated is not saved");
    widget.compose(&mut shell, "Hello world");
    widget.insert(&mut shell, "Hello world.");
    shell.advance(AUTOSAVE);
    assert_eq!(read(&note)?, "见 [[笔记本]] Hello world.");
    widget.key(&mut shell, CommandId::EditorUndo)?;
    assert_eq!(widget.text(), "见 [[笔记本]] ");

    // Emoji: 👍🏽 is four UTF-16 units. Bold wraps it whole; a caret inside a surrogate pair gets
    // no plan; Heading counts the units before it.
    let before = widget.text();
    widget.insert(&mut shell, "👍🏽 ok");
    let start = units(&before);
    widget.select(&mut shell, start, start + 4);
    widget.key(&mut shell, CommandId::EditorBold)?;
    assert_eq!(widget.text(), format!("{before}**👍🏽** ok"));
    assert_eq!(
        widget.selection,
        (start.saturating_add(2), start.saturating_add(6))
    );
    widget.select(&mut shell, start.saturating_add(3), start.saturating_add(3));
    assert_eq!(
        widget.key(&mut shell, CommandId::EditorBold)?,
        EditorReply::Nothing,
        "a caret inside a surrogate pair"
    );
    let end = units(&widget.text());
    widget.select(&mut shell, end, end);
    widget.key(&mut shell, CommandId::EditorHeading)?;
    assert_eq!(widget.text(), format!("# {before}**👍🏽** ok"));
    assert_eq!(
        widget.selection,
        (end.saturating_add(2), end.saturating_add(2))
    );

    // Task on a list item adds a checkbox, never a second marker; again, it removes it.
    widget.insert(&mut shell, "\n- milk");
    widget.key(&mut shell, CommandId::EditorTask)?;
    assert!(widget.text().ends_with("\n- [ ] milk"), "{}", widget.text());
    widget.key(&mut shell, CommandId::EditorTask)?;
    assert!(widget.text().ends_with("\n- milk"), "{}", widget.text());

    // The core holds exactly the widget's text, and saves it.
    assert_eq!(shell.editor().map(|s| s.text()), Some(widget.text()));
    shell.advance(AUTOSAVE);
    assert_eq!(read(&note)?, widget.text());
    Ok(())
}

// S3C review (Codex Astra): data-safety regressions, each replayed through `EditorSession` on
// real note files. Each failed at 991a27bd.

/// `opened` with every job held until the test runs it: a slow io-serial lane.
fn opened_deferred(dir: &Path, fixture: &Path) -> TestShell {
    let mut shell = TestShell::new(config(dir, PlatformKind::Android)).deferring_jobs();
    shell.dispatch(Action::AppStarted);
    shell.complete_jobs();
    shell.dispatch(Action::VaultPicked {
        grant: fixture.display().to_string(),
        name: "Fixture".to_owned(),
    });
    shell.complete_jobs();
    shell
}

/// `edit` on a shell that holds its jobs.
fn edit_deferred(shell: &mut TestShell, path: &str) -> Result<Widget, String> {
    shell.dispatch(Action::FileOpened {
        path: path.to_owned(),
    });
    shell.complete_jobs();
    shell.dispatch(Action::Command {
        id: CommandId::NoteEdit,
    });
    shell.complete_jobs();
    shell.edit(|session| session.keyboard_changed(true));
    Widget::load(shell)
}

/// The app is launched again on the same data folder.
fn relaunch(dir: &Path) -> TestShell {
    let mut shell = TestShell::new(config(dir, PlatformKind::Android));
    shell.dispatch(Action::AppStarted);
    shell
}

/// Finding 1: A widget the shell creates again (an Activity recreated, a view controller reloaded) for
/// the generation in editing loads the text the session holds, not the generation's start.
#[test]
fn a_recreated_widget_loads_the_live_text() -> TestResult {
    let dir = tempfile::tempdir().map_err(error)?;
    let fixture = vault(dir.path())?;
    let note = fixture.join("Scratch.md");
    let mut shell = opened(dir.path(), &fixture, PlatformKind::Android);
    let mut widget = edit(&mut shell, "Scratch.md")?;
    let documents = shell
        .updates
        .iter()
        .filter(|u| u.document.is_some())
        .count();
    widget.insert(&mut shell, "Buy milk");
    shell.advance(AUTOSAVE);
    assert_eq!(read(&note)?, "Buy milk");
    assert_eq!(
        shell
            .updates
            .iter()
            .filter(|u| u.document.is_some())
            .count(),
        documents,
        "keystrokes still send no document"
    );
    // The widget is gone; a new one is built from the snapshot (`App::snapshot`).
    drop(widget);
    let Some(DocumentBody::NoteEditing { editor: start }) =
        shell.app_snapshot().document.map(|document| document.body)
    else {
        return Err("not editing".to_owned());
    };
    let caret = start.caret.unwrap_or(0);
    let mut fresh = Widget {
        text: start.text.encode_utf16().collect(),
        selection: (caret, caret),
        marked: None,
        platform_undo: None,
    };
    assert_eq!(fresh.text(), "Buy milk");
    assert_eq!(fresh.selection, (8, 8));
    fresh.insert(&mut shell, " and eggs");
    fresh.key(&mut shell, CommandId::EditorDone)?;
    assert_eq!(read(&note)?, "Buy milk and eggs");
    Ok(())
}

/// Finding 2: A pause while a save is on io-serial settles only once the text typed meanwhile is saved
/// too.
#[test]
fn a_pause_during_a_save_waits_for_the_latest_text() -> TestResult {
    let dir = tempfile::tempdir().map_err(error)?;
    let fixture = vault(dir.path())?;
    let note = fixture.join("Scratch.md");
    let mut shell = opened_deferred(dir.path(), &fixture);
    let mut widget = edit_deferred(&mut shell, "Scratch.md")?;
    widget.insert(&mut shell, "Buy milk");
    shell.advance(AUTOSAVE);
    assert!(
        shell
            .pending_jobs()
            .iter()
            .any(|job| matches!(job, datalith_native_core::update::Job::SaveNote { .. })),
        "the autosave is on io-serial"
    );
    widget.insert(&mut shell, " and eggs");
    shell.dispatch(Action::AppPaused);
    // Not settled while a save is on io-serial or " and eggs" is not saved.
    loop {
        let saving = shell
            .pending_jobs()
            .iter()
            .any(|job| matches!(job, datalith_native_core::update::Job::SaveNote { .. }));
        if saving || read(&note)? != "Buy milk and eggs" {
            assert_eq!(shell.state().lifecycle.pauses_settled, 0, "settled early");
        }
        if !shell.complete_job() {
            break;
        }
    }
    assert_eq!(read(&note)?, "Buy milk and eggs");
    assert_eq!(shell.state().lifecycle.pauses_settled, 1);
    Ok(())
}

/// Finding 3: Renaming the note in editing (the file sheet) moves the editor with it: its next saves go
/// to the new name, also a save asked while the rename is on io-serial.
#[test]
fn renaming_the_note_in_editing_saves_to_the_new_name() -> TestResult {
    let rename = |shell: &mut TestShell, from: &str, to: &str| {
        shell.dispatch(Action::RowLongPressed {
            path: from.to_owned(),
        });
        shell.dispatch(Action::Command {
            id: CommandId::FileRename,
        });
        shell.dispatch(Action::SheetSubmit {
            text: to.to_owned(),
        });
    };
    let dir = tempfile::tempdir().map_err(error)?;
    let fixture = vault(dir.path())?;
    let mut shell = opened(dir.path(), &fixture, PlatformKind::Android);
    let mut widget = edit(&mut shell, "Scratch.md")?;
    widget.insert(&mut shell, "Buy milk");
    shell.advance(AUTOSAVE);
    rename(&mut shell, "Scratch.md", "Groceries.md");
    assert!(!fixture.join("Scratch.md").exists());
    widget.insert(&mut shell, " and eggs");
    widget.key(&mut shell, CommandId::EditorDone)?;
    assert_eq!(read(&fixture.join("Groceries.md"))?, "Buy milk and eggs");
    assert!(
        !fixture.join("Scratch.md").exists(),
        "the old name is created again"
    );

    // The rename waits on io-serial while the autosave falls due.
    let dir = tempfile::tempdir().map_err(error)?;
    let fixture = vault(dir.path())?;
    let mut shell = opened_deferred(dir.path(), &fixture);
    let mut widget = edit_deferred(&mut shell, "Scratch.md")?;
    widget.insert(&mut shell, "Buy milk");
    shell.advance(AUTOSAVE);
    shell.complete_jobs();
    widget.insert(&mut shell, " and eggs");
    rename(&mut shell, "Scratch.md", "Groceries.md");
    shell.advance(AUTOSAVE);
    shell.complete_jobs();
    widget.key(&mut shell, CommandId::EditorDone)?;
    shell.complete_jobs();
    assert_eq!(read(&fixture.join("Groceries.md"))?, "Buy milk and eggs");
    assert!(!fixture.join("Scratch.md").exists());
    Ok(())
}

/// Finding 4: The note in editing renamed or deleted by another app (a sync) while its text is not
/// saved: the editor follows a rename; a note gone is written again with the text. A toast says
/// where the text is; it is never dropped. Through a folder grant and a provider grant.
#[test]
fn a_note_renamed_outside_keeps_the_unsaved_text() -> TestResult {
    for provider in [false, true] {
        let dir = tempfile::tempdir().map_err(error)?;
        let fixture = vault(dir.path())?;
        let mut shell = if provider {
            let grant = "content://renamed-outside";
            let platform = ProviderPlatform::default();
            platform.add(grant, &DirProvider::new(&fixture), true);
            let host: std::sync::Arc<dyn Platform> = std::sync::Arc::new(platform);
            let mut shell = TestShell::with_host(config(dir.path(), PlatformKind::Android), host);
            shell.dispatch(Action::AppStarted);
            shell.dispatch(Action::VaultPicked {
                grant: grant.to_owned(),
                name: "Fixture".to_owned(),
            });
            shell
        } else {
            opened(dir.path(), &fixture, PlatformKind::Android)
        };
        let mut widget = edit(&mut shell, "Scratch.md")?;
        widget.insert(&mut shell, "Buy milk");
        shell.advance(AUTOSAVE);
        widget.insert(&mut shell, " and eggs");
        std::fs::rename(fixture.join("Scratch.md"), fixture.join("Shopping.md")).map_err(error)?;
        shell.dispatch(Action::ProviderChanged);
        assert!(
            shell.editor().is_some(),
            "provider {provider}: editor dropped"
        );
        assert_eq!(
            shell
                .state()
                .vault
                .as_ref()
                .and_then(|v| v.current.clone())
                .as_deref(),
            Some("Shopping.md")
        );
        widget.insert(&mut shell, "!");
        widget.key(&mut shell, CommandId::EditorDone)?;
        assert_eq!(
            read(&fixture.join("Shopping.md"))?,
            "Buy milk and eggs!",
            "provider {provider}"
        );
        assert!(!fixture.join("Scratch.md").exists(), "provider {provider}");
        assert!(
            toasts(&shell).iter().any(|text| text
                == "Scratch was renamed to Shopping in another app. Your changes follow it"),
            "{:?}",
            toasts(&shell)
        );

        // Deleted outside: the text is written to the note again, and the toast says so.
        let mut widget = edit(&mut shell, "Shopping.md")?;
        let end = units(&widget.text());
        widget.select(&mut shell, end, end);
        widget.insert(&mut shell, " Bread.");
        std::fs::remove_file(fixture.join("Shopping.md")).map_err(error)?;
        shell.dispatch(Action::ProviderChanged);
        assert!(
            shell.editor().is_some(),
            "provider {provider}: editor dropped"
        );
        assert_eq!(
            read(&fixture.join("Shopping.md"))?,
            "Buy milk and eggs! Bread."
        );
        assert!(
            toasts(&shell).iter().any(|text| text
                == "Shopping was moved or deleted in another app. Your text was saved to it again"),
            "{:?}",
            toasts(&shell)
        );
    }
    Ok(())
}

/// Finding 5: Undo back to the saved text after a failed save: the failed save's draft is cleared, and ✓
/// never writes the undone text.
#[test]
fn undo_after_a_failed_save_never_writes_the_undone_text() -> TestResult {
    let dir = tempfile::tempdir().map_err(error)?;
    let fixture = vault(dir.path())?;
    let note = fixture.join("Scratch.md");
    let mut shell = opened(dir.path(), &fixture, PlatformKind::Android);
    let mut widget = edit(&mut shell, "Scratch.md")?;
    widget.insert(&mut shell, "Dinner at 7");
    shell.advance(AUTOSAVE);
    lock_file(&note, true)?;
    shell.advance(Duration::from_secs(2));
    widget.insert(&mut shell, " cancelled");
    shell.advance(AUTOSAVE);
    assert!(
        toasts(&shell)
            .iter()
            .any(|t| t.starts_with("Scratch couldn't be saved"))
    );
    widget.key(&mut shell, CommandId::EditorUndo)?;
    assert_eq!(widget.text(), "Dinner at 7");
    lock_file(&note, false)?;
    widget.key(&mut shell, CommandId::EditorDone)?;
    assert!(editor_start(&shell).is_none(), "✓ left editing");
    assert_eq!(read(&note)?, "Dinner at 7");
    // Neither the reading view nor the next launch brings the undone text back.
    shell.dispatch(Action::FileOpened {
        path: "Scratch.md".to_owned(),
    });
    assert!(editor_start(&shell).is_none());
    drop(shell);
    let shell = relaunch(dir.path());
    assert!(editor_start(&shell).is_none());
    assert_eq!(read(&note)?, "Dinner at 7");
    Ok(())
}

/// Finding 6: Typing that never pauses 600 ms still leaves its text recoverable: a draft at most every
/// `DRAFT_EVERY`, a save at most every `SAVE_EVERY`.
#[test]
fn continuous_typing_stays_recoverable() -> TestResult {
    let dir = tempfile::tempdir().map_err(error)?;
    let fixture = vault(dir.path())?;
    let note = fixture.join("Scratch.md");
    let mut shell = opened(dir.path(), &fixture, PlatformKind::Android);
    let mut widget = edit(&mut shell, "Scratch.md")?;
    widget.insert(&mut shell, "Minutes:");
    shell.advance(AUTOSAVE);
    let typed = " we agreed to ship on Friday at noon.";
    assert_eq!(typed.chars().count(), 37);
    for character in typed.chars() {
        widget.insert(&mut shell, &character.to_string());
        shell.advance(Duration::from_millis(350));
    }
    assert!(
        read(&note)?.len() > "Minutes:".len(),
        "nothing saved in 13 s of typing"
    );
    // The process is lost: no pause, no stop.
    drop(shell);
    let shell = relaunch(dir.path());
    let recovered = read(&note)?;
    let full = format!("Minutes:{typed}");
    assert!(full.starts_with(&recovered), "{recovered:?}");
    // At most the last ~2 s of typing (6 characters) is lost.
    assert!(recovered.len() + 6 >= full.len(), "{recovered:?}");
    drop(shell);
    Ok(())
}

/// Finding 7: A caret carried into a new generation never lands inside a surrogate pair.
#[test]
fn a_caret_carried_over_a_sync_stays_on_a_character() -> TestResult {
    let dir = tempfile::tempdir().map_err(error)?;
    let fixture = vault(dir.path())?;
    let note = fixture.join("Scratch.md");
    let mut shell = opened(dir.path(), &fixture, PlatformKind::Android);
    let mut widget = edit(&mut shell, "Scratch.md")?;
    widget.insert(&mut shell, "A");
    shell.advance(AUTOSAVE);
    std::fs::write(&note, "🙂 lunch").map_err(error)?;
    let session = shell.state().vault.as_ref().ok_or("no vault")?.session;
    shell.send(Event::FilesChanged {
        session,
        paths: vec!["Scratch.md".to_owned()],
    });
    let start = editor_start(&shell).ok_or("not editing")?;
    assert_eq!(start.text, "🙂 lunch");
    assert!(matches!(start.caret, Some(0 | 2)), "{:?}", start.caret);
    let mut widget = Widget::load(&shell)?;
    widget.insert(&mut shell, "!");
    assert!(!widget.text().contains('\u{FFFD}'), "{}", widget.text());
    shell.advance(AUTOSAVE);
    assert!(!read(&note)?.contains('\u{FFFD}'));
    Ok(())
}

/// Finding 8: A suggestion accepted with the caret inside an existing link replaces its whole target and
/// keeps one closer.
#[test]
fn a_suggestion_inside_a_link_replaces_its_target() -> TestResult {
    let dir = tempfile::tempdir().map_err(error)?;
    let fixture = vault(dir.path())?;
    let mut shell = opened(dir.path(), &fixture, PlatformKind::Android);
    let mut widget = edit(&mut shell, "Scratch.md")?;
    widget.insert(&mut shell, "See [[Basic]] today");
    widget.select(&mut shell, 9, 9);
    shell.advance(SUGGEST);
    let plan = shell
        .edit(|session| session.accept_suggestion("Basics"))
        .flatten()
        .ok_or("no plan for the chip")?;
    widget.apply(&mut shell, &plan);
    assert_eq!(widget.text(), "See [[Basics]] today");
    assert_eq!(widget.selection, (14, 14));
    Ok(())
}

/// Finding 9: A composition is one undo step from its start to its commit, however long the user takes
/// to choose a candidate.
#[test]
fn a_slow_composition_is_one_undo_step() -> TestResult {
    let dir = tempfile::tempdir().map_err(error)?;
    let fixture = vault(dir.path())?;
    let mut shell = opened(dir.path(), &fixture, PlatformKind::Android);
    let mut widget = edit(&mut shell, "Scratch.md")?;
    widget.insert(&mut shell, "Hi ");
    shell.advance(Duration::from_secs(2));
    widget.compose(&mut shell, "n");
    widget.compose(&mut shell, "ni");
    shell.advance(Duration::from_millis(1300));
    widget.insert(&mut shell, "你");
    assert_eq!(widget.text(), "Hi 你");
    widget.key(&mut shell, CommandId::EditorUndo)?;
    assert_eq!(widget.text(), "Hi ");
    Ok(())
}

/// A paste is its own undo step even when it is one character (S3A review): `Price ` typed, `€`
/// pasted, `25` typed, all inside one burst's pause, undo in three steps. Before the shell flagged
/// pastes, the core took a one-character paste for typing and merged the three into one.
#[test]
fn a_one_character_paste_is_its_own_undo_step() -> TestResult {
    let dir = tempfile::tempdir().map_err(error)?;
    let fixture = vault(dir.path())?;
    let mut shell = opened(dir.path(), &fixture, PlatformKind::Android);
    let mut widget = edit(&mut shell, "Scratch.md")?;
    let tick = Duration::from_millis(100);
    for character in ["P", "r", "i", "c", "e", " "] {
        widget.insert(&mut shell, character);
        shell.advance(tick);
    }
    widget.paste(&mut shell, "€");
    shell.advance(tick);
    widget.insert(&mut shell, "2");
    shell.advance(tick);
    widget.insert(&mut shell, "5");
    assert_eq!(widget.text(), "Price €25");
    let undo = |widget: &mut Widget, shell: &mut TestShell| -> Result<String, String> {
        widget.key(shell, CommandId::EditorUndo)?;
        Ok(widget.text())
    };
    assert_eq!(undo(&mut widget, &mut shell)?, "Price €");
    assert_eq!(undo(&mut widget, &mut shell)?, "Price ");
    assert_eq!(undo(&mut widget, &mut shell)?, "");
    widget.key(&mut shell, CommandId::EditorRedo)?;
    widget.key(&mut shell, CommandId::EditorRedo)?;
    assert_eq!(widget.text(), "Price €");
    Ok(())
}

/// Finding 10: A draft restored at launch over a note another app changed while the app was closed: the
/// local text wins, as in editing, and the other version is kept beside it; a toast says where.
#[test]
fn a_draft_restored_over_a_synced_change_keeps_both() -> TestResult {
    let dir = tempfile::tempdir().map_err(error)?;
    let fixture = vault(dir.path())?;
    let note = fixture.join("Scratch.md");
    let mut shell = opened(dir.path(), &fixture, PlatformKind::Android);
    let mut widget = edit(&mut shell, "Scratch.md")?;
    widget.insert(&mut shell, "Dinner at 7");
    shell.advance(AUTOSAVE);
    lock_file(&note, true)?;
    widget.insert(&mut shell, ", bring flowers");
    shell.advance(AUTOSAVE);
    drop(shell);
    lock_file(&note, false)?;
    std::fs::write(&note, "Dinner at 8").map_err(error)?;
    let shell = relaunch(dir.path());
    assert_eq!(read(&note)?, "Dinner at 7, bring flowers");
    assert_eq!(read(&fixture.join("Scratch (conflict).md"))?, "Dinner at 8");
    assert!(
        toasts(&shell).iter().any(|text| text
            == "Restored unsaved changes to Scratch. The version another app saved meanwhile is in Scratch (conflict)"),
        "{:?}",
        toasts(&shell)
    );
    Ok(())
}

/// Finding 11: Indent and Outdent through the session renumber an ordered item: the first child is `1.`,
/// an item moved out continues its new list.
#[test]
fn indent_renumbers_an_ordered_item() -> TestResult {
    let dir = tempfile::tempdir().map_err(error)?;
    let fixture = vault(dir.path())?;
    let mut shell = opened(dir.path(), &fixture, PlatformKind::Android);
    let mut widget = edit(&mut shell, "Scratch.md")?;
    widget.insert(&mut shell, "1. Home\n2. Errands");
    widget.key(&mut shell, CommandId::EditorIndent)?;
    assert_eq!(widget.text(), "1. Home\n   1. Errands");
    widget.key(&mut shell, CommandId::EditorOutdent)?;
    assert_eq!(widget.text(), "1. Home\n2. Errands");
    Ok(())
}

// S3 fix (Codex Astra): data-safety regressions after S3C. Each failed at 9f566303.

/// The note in editing, empty on disk, renamed by a sync batch that also adds another empty note:
/// the editor follows the note by its file identity, never by its (empty) content. Without an
/// identity (a provider that gives none), the match is ambiguous: the text goes back to the old
/// name and both candidates stay untouched.
#[test]
fn a_sync_rename_beside_an_empty_note_never_writes_to_the_wrong_file() -> TestResult {
    // (grant, the provider reports document ids, where the text must end up)
    for (provider, ids, expected) in [
        (false, false, "Visit.md"),
        (true, true, "Visit.md"),
        (true, false, "Scratch.md"),
    ] {
        let dir = tempfile::tempdir().map_err(error)?;
        let fixture = vault(dir.path())?;
        let mut shell = if provider {
            let grant = "content://sync-rename";
            let platform = ProviderPlatform::default();
            let backend = DirProvider::new(&fixture);
            backend.ids.store(ids, std::sync::atomic::Ordering::SeqCst);
            platform.add(grant, &backend, true);
            let host: std::sync::Arc<dyn Platform> = std::sync::Arc::new(platform);
            let mut shell = TestShell::with_host(config(dir.path(), PlatformKind::Android), host);
            shell.dispatch(Action::AppStarted);
            shell.dispatch(Action::VaultPicked {
                grant: grant.to_owned(),
                name: "Fixture".to_owned(),
            });
            shell
        } else {
            opened(dir.path(), &fixture, PlatformKind::Android)
        };
        let case = format!("provider {provider}, ids {ids}");
        let mut widget = edit(&mut shell, "Scratch.md")?;
        widget.insert(&mut shell, "Patient appointment at 11");
        // One sync batch, before the autosave: the note is renamed, an empty note is added.
        std::fs::rename(fixture.join("Scratch.md"), fixture.join("Visit.md")).map_err(error)?;
        std::fs::write(fixture.join("Budget.md"), "").map_err(error)?;
        shell.dispatch(Action::ProviderChanged);
        assert!(shell.editor().is_some(), "{case}: editor dropped");
        assert_eq!(
            shell
                .state()
                .vault
                .as_ref()
                .and_then(|v| v.current.clone())
                .as_deref(),
            Some(expected),
            "{case}"
        );
        widget.key(&mut shell, CommandId::EditorDone)?;
        assert_eq!(
            read(&fixture.join(expected))?,
            "Patient appointment at 11",
            "{case}"
        );
        assert_eq!(read(&fixture.join("Budget.md"))?, "", "{case}");
        if expected == "Scratch.md" {
            assert_eq!(read(&fixture.join("Visit.md"))?, "", "{case}");
            assert!(
                toasts(&shell).iter().any(|text| text
                    == "Scratch was moved or deleted in another app. Your text was saved to it again"),
                "{case}: {:?}",
                toasts(&shell)
            );
        } else {
            assert!(!fixture.join("Scratch.md").exists(), "{case}");
        }
    }
    Ok(())
}

/// A periodic draft keeps the version the editor last read as its base, never the file a sync
/// wrote meanwhile: the process lost before the save, the relaunch keeps the synced version as a
/// conflict copy.
#[test]
fn a_periodic_draft_keeps_the_version_typed_over() -> TestResult {
    let dir = tempfile::tempdir().map_err(error)?;
    let fixture = vault(dir.path())?;
    let note = fixture.join("Scratch.md");
    let mut shell = opened(dir.path(), &fixture, PlatformKind::Android);
    let mut widget = edit(&mut shell, "Scratch.md")?;
    widget.insert(&mut shell, "Dinner at 7");
    shell.advance(AUTOSAVE);
    assert_eq!(read(&note)?, "Dinner at 7");
    let typed = ", bring wine";
    let mut first = true;
    for character in typed.chars() {
        widget.insert(&mut shell, &character.to_string());
        if first {
            // A sync writes another version before the first periodic draft.
            std::fs::write(&note, "Dinner at 8").map_err(error)?;
            let session = shell.state().vault.as_ref().ok_or("no vault")?.session;
            shell.send(Event::FilesChanged {
                session,
                paths: vec!["Scratch.md".to_owned()],
            });
            first = false;
        }
        shell.advance(Duration::from_millis(300));
    }
    // The draft is staged; the save is not due yet. The process is lost.
    assert_eq!(read(&note)?, "Dinner at 8");
    drop(shell);
    let shell = relaunch(dir.path());
    let recovered = read(&note)?;
    assert!(recovered.starts_with("Dinner at 7,"), "{recovered:?}");
    assert_eq!(read(&fixture.join("Scratch (conflict).md"))?, "Dinner at 8");
    drop(shell);
    Ok(())
}

/// The field is named for screen readers in the core's words, and the session tints the text the
/// widget shows: headings and strong text bold, links and wiki links in the accent, code flagged,
/// syntax muted. Runs are UTF-16, past an emoji too.
#[test]
fn the_editor_is_labelled_and_tinted() -> TestResult {
    use datalith_native_core::EditorStyleRole;
    let dir = tempfile::tempdir().map_err(error)?;
    let fixture = vault(dir.path())?;
    let mut shell = opened(dir.path(), &fixture, PlatformKind::Android);
    let mut widget = edit(&mut shell, "Scratch.md")?;
    assert_eq!(
        editor_start(&shell).ok_or("not editing")?.label,
        "Markdown editor"
    );
    widget.insert(
        &mut shell,
        "# Plan 🙂\n**Ship** [[Basics]] and [docs](https://x.org) `cargo`",
    );
    let text = widget.text();
    let styles = shell
        .edit(|session| session.styles(&text))
        .ok_or("no editing session")?;
    let units: Vec<u16> = text.encode_utf16().collect();
    let run = |wanted: &str| {
        styles.iter().copied().find(|run| {
            units
                .get(
                    usize::try_from(run.start).unwrap_or_default()
                        ..usize::try_from(run.end).unwrap_or_default(),
                )
                .is_some_and(|slice| String::from_utf16_lossy(slice) == wanted)
        })
    };
    let heading = run("Plan 🙂").ok_or("heading")?;
    assert!(heading.bold && heading.role == EditorStyleRole::Text);
    assert_eq!(
        run("# ").ok_or("heading mark")?.role,
        EditorStyleRole::Markup
    );
    assert!(run("Ship").ok_or("strong")?.bold);
    assert_eq!(
        run("Basics").ok_or("wiki link")?.role,
        EditorStyleRole::Link
    );
    assert_eq!(run("docs").ok_or("link")?.role, EditorStyleRole::Link);
    assert!(run("cargo").ok_or("code")?.code);
    Ok(())
}
