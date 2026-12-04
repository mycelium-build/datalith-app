//! Editing a note (S3C; architecture §2.6, §2.7): what the core thread holds of the editor, and
//! the [`EditorSession`] the shell calls on the UI thread.
//!
//! Rules written once for both apps:
//! - **The widget's text is the truth.** The session reports it whole after every change; the core
//!   writes text into the widget only through a new `EditorStart::generation` or a plan the shell
//!   asked for. Typing never sends text back.
//! - **Autosave** [`AUTOSAVE`] after the last change, through `datalith_vault::draft`: the text is
//!   staged as a draft, then written with the version it was read at as the expected one. While an
//!   input method composes, the save waits, at most [`COMPOSING_WAIT`], so provisional text is not
//!   written. Leaving the note (✓, Read, Back, another file, another vault), sharing it or pausing
//!   the app saves at once; leaving waits for the save, and a failed save keeps the note in editing
//!   with its text and says so.
//!   Typing that never pauses still saves at most [`SAVE_EVERY`] after its first unsaved change,
//!   and stages a draft at most [`DRAFT_EVERY`] after it. A pause settles only once the latest
//!   text is saved, or its save failed (its text is then in the draft).
//! - **Drafts.** A note whose save did not finish (the app was killed, the provider was away)
//!   keeps its text in a draft. When it is shown again, it opens in editing with the draft, which
//!   saves at once. When the file changed outside since the draft was typed over it, the draft
//!   still wins (the rule below) and the other version is kept as `Name (conflict).md`; a toast
//!   says so. Text back to the saved version after a failed save still saves, which clears the
//!   draft: an undone text is never restored.
//! - **Moves.** Renaming or moving the note in editing saves it first, and later saves go to the
//!   new path, its draft with them. When the tree loses the note while its text is unsaved
//!   (another app renamed, moved or deleted it), the editor stays: it follows the note to a new
//!   file holding its last saved text, or writes the text to its path again; a toast says which.
//! - **Recreated widgets** load the session's live text: `App::snapshot` carries it, and
//!   `EditorSession::text` and `selection` give it.
//! - **External change** (another app, a sync) to the note in editing: when every edit is saved and
//!   no input method composes, the editor loads the file's text as a new generation. Otherwise the
//!   user's text is kept and its save writes over the file (the desktop's rule, §2.7: a conflict
//!   keeps the local text and saves it last); a toast says so. Nothing is merged.
//! - **Wiki link suggestions** for the `[[` being typed at the caret, at least
//!   [`wikilink::MIN_QUERY_CHARS`] characters, queried [`wikilink::SUGGESTION_DEBOUNCE`] after
//!   the last change on the query lane, latest wins; a result of another generation or another
//!   query is dropped. They replace the keyboard bar's keys; ✓ stays.
//! - **Undo** is the platform's undo manager on iOS and the core's stack on Android
//!   ([`undo`]); the keys are the same catalog items, greyed the same way.

pub mod session;
pub mod styles;
pub mod undo;

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use datalith_core::markdown::edit::{self as core_edit, wikilink};

pub use session::{
    Clock, EditPlan, EditorChange, EditorInput, EditorReply, EditorSession, TextEdit, TextRange,
    UndoAvailability,
};
pub use styles::{EditorStyle, EditorStyleRole};

use crate::IconId;
use crate::catalog::{self, CommandId, Context, SurfaceId, SurfaceView};
use crate::core::Notify;
use crate::document::{self, Content, Mode};
use crate::files::{ready, writable};
use crate::strings::{self, TextId};
use crate::toasts;
use crate::update::{Job, Outbox, State, TimerId, TimerOp};
use crate::vault::DraftConflict;
use crate::view::{FileRowKind, ToastKind};

/// How long typing must pause before the text is saved (§11: one value).
pub const AUTOSAVE: Duration = Duration::from_millis(600);

/// How long a save waits for an input method's composition to end (§2.7).
pub const COMPOSING_WAIT: Duration = Duration::from_secs(5);

/// How long typing that never pauses waits, at most, for its text to be staged as a draft.
///
/// Counted from the first change not saved or staged: a process lost mid-sentence loses at most
/// this much typing. A draft is one small private file.
pub const DRAFT_EVERY: Duration = Duration::from_millis(1500);

/// How long typing that never pauses waits, at most, for the note to save.
///
/// Counted from the first change not saved, while the pause [`AUTOSAVE`] waits for never comes:
/// another app (a sync) sees the text.
pub const SAVE_EVERY: Duration = Duration::from_secs(5);

/// A note the editor suggests for the wiki link being typed.
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Record)]
pub struct Suggestion {
    /// The note's vault-relative path: the row id.
    pub key: String,
    /// Its name, as the chip shows it.
    pub label: String,
    /// Its folder, when it is not at the root.
    pub detail: Option<String>,
    /// What `EditorSession::accept_suggestion` puts between `[[` `]]`: the shortest name that
    /// resolves to it.
    pub target: String,
    /// The part of `label` that matches the query, UTF-16, for emphasis.
    pub highlight: Option<TextRange>,
}

/// The keyboard bar (§2.3): the editing keys, or the suggestions in their place, and ✓ pinned.
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Record)]
pub struct KeyboardBarView {
    /// The editing session the bar acts on: send its items to `App::editor()` of this generation.
    /// 0 when no note is in editing.
    pub generation: u64,
    /// A note is in editing with the keyboard up: the bar shows, and the content bar does not.
    pub visible: bool,
    /// The keys and ✓, in catalog order (✓ in its own group). While `suggestions` are shown, only
    /// ✓. Each item goes to `EditorSession::command`.
    pub bar: SurfaceView,
    /// The notes suggested for the wiki link being typed, best first: drawn where the keys were.
    /// Each goes to `EditorSession::accept_suggestion` with its `target`.
    pub suggestions: Vec<Suggestion>,
}

/// The note in editing, as the core thread holds it.
#[derive(Clone, Debug, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent flags of one editing session, not a mode"
)]
pub struct Editor {
    pub generation: u64,
    /// A note (Markdown keys, syntax tint, list rules), or a Base's YAML definition (none).
    pub markdown: bool,
    /// The vault session and visit it belongs to.
    pub session: u64,
    pub visit: u64,
    /// Vault-relative.
    pub path: String,
    /// The text the widget loads (`EditorStart::text`) and where its caret goes. Fixed for the
    /// generation: `DocumentView` never changes on keystrokes.
    pub start: Arc<str>,
    pub start_caret: Option<u32>,
    /// What the file holds, as this editor last read or wrote it.
    pub base: Arc<str>,
    /// The widget's text, as last reported.
    pub text: Arc<str>,
    pub selection: TextRange,
    pub composing: bool,
    pub undo: UndoAvailability,
    /// The text a save on io-serial is writing.
    pub saving: Option<Arc<str>>,
    /// How long the armed autosave has already waited for a composition.
    pub composing_waited: Duration,
    /// The last save failed: why. Cleared by a save that succeeds.
    pub save_error: Option<String>,
    /// The query of the wiki link being typed at the caret, when it is long enough.
    pub query: Option<String>,
    /// The suggestions of the last query answered while `query` is set.
    pub suggestions: Vec<Suggestion>,
    /// The last suggestion query sent.
    pub asked: u64,
    /// A draft may hold text the file does not (staged while typing, or left by a failed save): a
    /// save is due even when the text is back to `base`, which clears it.
    pub draft: bool,
    /// A draft was staged after the save running now went out: it stays once that save is done.
    pub draft_after_save: bool,
    /// The [`TimerId::Draft`] and [`TimerId::SaveMax`] deadlines are armed: typing does not push
    /// them back.
    pub draft_armed: bool,
    pub save_armed: bool,
    /// A rename or move of this note (or a folder above it) runs on io-serial, write `id`: saves
    /// wait for it, then go to the new path.
    pub moving: Option<u64>,
    /// The note left the tree with its text unsaved (another app renamed, moved or deleted it):
    /// saves wait while it is looked for (`Job::FindNote`).
    pub lost: bool,
    /// The next save writes a note another app deleted again: its toast was already shown.
    pub recreating: bool,
}

impl Editor {
    /// The widget holds text the file does not: changed since the last save, or being saved.
    #[must_use]
    pub fn unsaved(&self) -> bool {
        self.saving.is_some() || self.dirty()
    }

    /// A save is due: the text differs from the file, or a draft holds text the file does not.
    fn dirty(&self) -> bool {
        self.draft || self.text != self.base
    }
}

/// Where the shell's session lives: created by the runtime (or the test shell) when the core's
/// editor starts a generation, dropped when it ends.
pub type EditorSlot = Arc<Mutex<Option<Arc<EditorSession>>>>;

/// Brings `slot` in line with the core's editor: a new session for a new generation, none when
/// no note is in editing. Called after every event the core handled.
pub fn sync_slot(slot: &EditorSlot, state: &State, notify: &Notify, clock: &Clock) {
    let mut held = slot.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(editor) = &state.editor else {
        *held = None;
        return;
    };
    if held
        .as_ref()
        .is_some_and(|session| session.generation() == editor.generation)
    {
        return;
    }
    *held = Some(Arc::new(EditorSession::new(
        editor.generation,
        editor.start.to_string(),
        editor.selection,
        editor.markdown,
        state.capabilities.undo_owner(),
        Arc::clone(notify),
        Arc::clone(clock),
    )));
}

/// Gives `update`'s note in editing the text and caret its session holds now.
///
/// A widget the shell creates for a generation already in editing (an Activity recreated, a view
/// reloaded) loads what the session holds, never the generation's start: the document takes the live text and caret of `session` when it edits the generation the document shows.
/// Delivered updates keep the start, so keystrokes still send no document (`App::snapshot`).
pub fn live_start(update: &mut crate::view::Update, session: Option<&EditorSession>) {
    let Some(session) = session else {
        return;
    };
    if let Some(
        crate::view::DocumentBody::NoteEditing { editor }
        | crate::view::DocumentBody::BaseDefinition { editor },
    ) = update.document.as_mut().map(|document| &mut document.body)
        && editor.generation == session.generation()
    {
        editor.text = session.text();
        editor.caret = Some(session.selection().end);
    }
}

/// `at`, or the nearest UTF-16 offset before it that is not inside a surrogate pair of `text`.
fn snap_utf16(text: &str, at: u32) -> u32 {
    let length = u32::try_from(text.encode_utf16().count()).unwrap_or(u32::MAX);
    let mut at = at.min(length);
    while at > 0 && core_edit::utf16_to_byte(text, at).is_none() {
        at = at.saturating_sub(1);
    }
    at
}

/// Whether the note in editing holds text not saved yet.
#[must_use]
pub fn unsaved(state: &State) -> bool {
    state.editor.as_ref().is_some_and(Editor::unsaved)
}

/// The note in editing whose session is `generation`.
fn current(state: &mut State, generation: u64) -> Option<&mut Editor> {
    state
        .editor
        .as_mut()
        .filter(|editor| editor.generation == generation)
}

/// What the visit in editing starts from, if a note is in editing with its text read.
struct Wanted {
    markdown: bool,
    session: u64,
    visit: u64,
    path: String,
    generation: u64,
    caret: Option<u32>,
    source: String,
    draft: Option<String>,
}

fn wanted(state: &State) -> Option<Wanted> {
    let vault = ready(state)?;
    let visit = vault.visit.as_ref()?;
    let Mode::Editing {
        generation, caret, ..
    } = visit.mode
    else {
        return None;
    };
    let (markdown, source, draft) = match &visit.content {
        Content::Note(note) => (true, note.source.clone(), note.draft.clone()),
        Content::Base(doc) => (false, doc.source.clone(), doc.draft.clone()),
        _ => return None,
    };
    Some(Wanted {
        markdown,
        session: vault.session,
        visit: visit.id,
        path: vault.current.clone()?,
        generation,
        caret,
        source,
        draft,
    })
}

/// Keeps the core's editor in line with the shown document, after every event.
///
/// An editor starts for a note entering editing and ends once it leaves. Leaving waits for the
/// text to be saved (`update::action_event`), so ending an editor never drops unsaved text.
pub fn reconcile(state: &mut State, out: &mut Outbox) {
    let Some(wanted) = wanted(state) else {
        if state.editor.take().is_some() {
            cancel_timers(out);
        }
        return;
    };
    if state
        .editor
        .as_ref()
        .is_some_and(|editor| editor.generation == wanted.generation)
    {
        return;
    }
    let start = wanted.draft.unwrap_or_else(|| wanted.source.clone());
    // A walk step types a wiki link at the end, the caret after it.
    #[cfg(feature = "parity-walk")]
    let (start, caret) = match state.walk_typed.take() {
        Some(typed) => (format!("{start}\n{typed}"), Some(u32::MAX)),
        None => (start, wanted.caret),
    };
    #[cfg(not(feature = "parity-walk"))]
    let caret = wanted.caret;
    let start_caret = caret.map(|caret| snap_utf16(&start, caret));
    let selection = TextRange::caret(start_caret.unwrap_or(0));
    let start: Arc<str> = Arc::from(start);
    state.editor = Some(Editor {
        generation: wanted.generation,
        markdown: wanted.markdown,
        session: wanted.session,
        visit: wanted.visit,
        path: wanted.path,
        text: Arc::clone(&start),
        start,
        start_caret,
        base: Arc::from(wanted.source),
        selection,
        composing: false,
        undo: UndoAvailability::default(),
        saving: None,
        composing_waited: Duration::ZERO,
        save_error: None,
        query: None,
        suggestions: Vec::new(),
        asked: 0,
        draft: false,
        draft_after_save: false,
        draft_armed: false,
        save_armed: false,
        moving: None,
        lost: false,
        recreating: false,
    });
    cancel_timers(out);
    // A draft saves at once; a wiki link at the caret suggests at once.
    if state.editor.as_ref().is_some_and(Editor::dirty) {
        save(state, out);
    }
    if follow_caret(state) {
        ask(state, out);
    }
}

fn cancel_timers(out: &mut Outbox) {
    for id in [
        TimerId::Autosave,
        TimerId::Suggest,
        TimerId::Draft,
        TimerId::SaveMax,
    ] {
        out.timers.push(TimerOp::Cancel { id });
    }
}

/// The widget reported a change of session `generation`.
pub fn changed(state: &mut State, generation: u64, change: EditorChange, out: &mut Outbox) {
    if state.editor.as_ref().map(|editor| editor.generation) != Some(generation) {
        return;
    }
    match change {
        EditorChange::Text {
            text,
            selection,
            composing,
            undo,
        } => {
            let Some(editor) = current(state, generation) else {
                return;
            };
            editor.text = text;
            editor.selection = selection;
            editor.composing = composing;
            editor.undo = undo;
            if editor.dirty() {
                editor.composing_waited = Duration::ZERO;
                out.timers.push(TimerOp::Arm {
                    id: TimerId::Autosave,
                    after: AUTOSAVE,
                });
                // Typing that never pauses still leaves a draft, and saves, at a bounded pace.
                if !std::mem::replace(&mut editor.draft_armed, true) {
                    out.timers.push(TimerOp::Arm {
                        id: TimerId::Draft,
                        after: DRAFT_EVERY,
                    });
                }
                if !std::mem::replace(&mut editor.save_armed, true) {
                    out.timers.push(TimerOp::Arm {
                        id: TimerId::SaveMax,
                        after: SAVE_EVERY,
                    });
                }
            }
            debounce_suggestions(state, out);
        }
        EditorChange::Selection {
            selection,
            composing,
            undo,
        } => {
            let Some(editor) = current(state, generation) else {
                return;
            };
            editor.selection = selection;
            editor.composing = composing;
            editor.undo = undo;
            debounce_suggestions(state, out);
        }
        EditorChange::Keyboard { visible } => document::keyboard_changed(state, visible),
        // Handled by `update`: ✓ leaves editing as Read does, once the text is saved.
        EditorChange::Done => {}
    }
}

/// Updates the query at the caret. True when it changed and is set: suggestions should be asked.
fn follow_caret(state: &mut State) -> bool {
    let Some(editor) = state.editor.as_mut() else {
        return false;
    };
    let query = core_edit::utf16_to_byte(&editor.text, editor.selection.start)
        .zip(core_edit::utf16_to_byte(&editor.text, editor.selection.end))
        .and_then(|(start, end)| wikilink::suggestion_context(&editor.text, &(start..end)))
        .map(|link| link.query);
    if query == editor.query {
        return false;
    }
    if query.is_none() {
        editor.suggestions.clear();
    }
    editor.query = query;
    editor.query.is_some()
}

fn debounce_suggestions(state: &mut State, out: &mut Outbox) {
    let had = state
        .editor
        .as_ref()
        .is_some_and(|editor| editor.query.is_some());
    if follow_caret(state) {
        out.timers.push(TimerOp::Arm {
            id: TimerId::Suggest,
            after: wikilink::SUGGESTION_DEBOUNCE,
        });
    } else if had
        && state
            .editor
            .as_ref()
            .is_some_and(|editor| editor.query.is_none())
    {
        out.timers.push(TimerOp::Cancel {
            id: TimerId::Suggest,
        });
    }
}

/// Queries the suggestions of the wiki link at the caret.
fn ask(state: &mut State, out: &mut Outbox) {
    let Some(editor) = state.editor.as_mut() else {
        return;
    };
    let Some(query) = editor.query.clone() else {
        return;
    };
    editor.asked = editor.asked.saturating_add(1);
    out.jobs.push(Job::Suggest {
        session: editor.session,
        generation: editor.generation,
        seq: editor.asked,
        query,
        path: editor.path.clone(),
    });
}

/// The suggestion debounce fell due.
pub fn suggest_due(state: &mut State, out: &mut Outbox) {
    ask(state, out);
}

/// Suggestions reported back: kept when they answer the latest query of this generation.
pub fn suggested(
    state: &mut State,
    generation: u64,
    seq: u64,
    query: &str,
    suggestions: Vec<Suggestion>,
) {
    let Some(editor) = current(state, generation) else {
        return;
    };
    if editor.asked != seq || editor.query.as_deref() != Some(query) {
        return;
    }
    editor.suggestions = suggestions;
}

/// The autosave fell due: saves, unless an input method composes (it waits for it, within
/// [`COMPOSING_WAIT`]) or a save is already running (its result saves again if needed).
pub fn autosave_due(state: &mut State, out: &mut Outbox) {
    let Some(editor) = state.editor.as_mut() else {
        return;
    };
    if !editor.dirty() || editor.saving.is_some() {
        return;
    }
    if editor.composing && editor.composing_waited < COMPOSING_WAIT {
        editor.composing_waited = editor.composing_waited.saturating_add(AUTOSAVE);
        out.timers.push(TimerOp::Arm {
            id: TimerId::Autosave,
            after: AUTOSAVE,
        });
        return;
    }
    save(state, out);
}

/// Saves now, composing or not: the user leaves the note, shares it, or the app pauses. A save
/// already running finishes first; its result saves what changed since.
pub fn flush(state: &mut State, out: &mut Outbox) {
    out.timers.push(TimerOp::Cancel {
        id: TimerId::Autosave,
    });
    if state
        .editor
        .as_ref()
        .is_some_and(|editor| editor.dirty() && editor.saving.is_none())
    {
        save(state, out);
    }
}

fn save(state: &mut State, out: &mut Outbox) {
    if !writable(state) {
        return;
    }
    let Some(editor) = state.editor.as_mut() else {
        return;
    };
    // The note is being renamed, or looked for: its path is not known yet. The save follows.
    if editor.moving.is_some() || editor.lost {
        return;
    }
    editor.composing_waited = Duration::ZERO;
    editor.saving = Some(Arc::clone(&editor.text));
    editor.draft_after_save = false;
    editor.save_armed = false;
    out.timers.push(TimerOp::Cancel {
        id: TimerId::SaveMax,
    });
    out.jobs.push(Job::SaveNote {
        session: editor.session,
        generation: editor.generation,
        path: editor.path.clone(),
        base: Arc::clone(&editor.base),
        text: Arc::clone(&editor.text),
    });
}

/// A save reported back.
///
/// Returns whether the text is now all saved (`Some(true)`), could not be (`Some(false)`), or
/// another save went out for what changed meanwhile (`None`). `held`: a change of document
/// waits for this answer, and says itself why it did not happen.
pub fn saved(
    state: &mut State,
    generation: u64,
    text: &Arc<str>,
    result: Result<bool, String>,
    held: bool,
    out: &mut Outbox,
) -> Option<bool> {
    let locale = state.config.locale.clone();
    let Some(editor) = current(state, generation) else {
        // The editor went without waiting (its vault closed): the result changes nothing.
        return Some(result.is_ok());
    };
    editor.saving = None;
    let name = file_name(&editor.path);
    let (session, visit) = (editor.session, editor.visit);
    match result {
        Ok(overwrote) => {
            editor.base = Arc::clone(text);
            editor.save_error = None;
            // The save cleared the draft, unless one was staged after it.
            editor.draft = editor.draft_after_save;
            // A note written again after another app deleted it already said so.
            let recreated = std::mem::take(&mut editor.recreating);
            // A Base keeps its definition while it is read again: Edit definition opened before
            // that read comes back starts from what was saved, not from the text before it.
            if let Some(Content::Base(doc)) = state
                .vault
                .as_mut()
                .filter(|vault| vault.session == session)
                .and_then(|vault| vault.visit.as_mut())
                .filter(|shown| shown.id == visit)
                .map(|shown| &mut shown.content)
            {
                text.as_ref().clone_into(&mut doc.source);
                doc.draft = None;
                doc.draft_conflict = None;
            }
            if recreated {
                // The note written again shows in the tree once it is read after the save.
                crate::files::read_tree(state, out);
            } else if overwrote {
                let message =
                    strings::format(TextId::ToastNoteOverwritten, &locale, &[("name", &name)]);
                toasts::push(
                    state,
                    ToastKind::Warning,
                    IconId::TriangleAlert,
                    message,
                    None,
                    out,
                );
            }
            let dirty = state.editor.as_ref().is_some_and(Editor::dirty);
            if !dirty {
                return Some(true);
            }
            // A change of document, a pause or the app stopping waits for what changed meanwhile.
            if held || state.pause_pending() || state.stopping {
                save(state, out);
                return None;
            }
            out.timers.push(TimerOp::Arm {
                id: TimerId::Autosave,
                after: AUTOSAVE,
            });
            None
        }
        Err(reason) => {
            // The save staged its text as a draft before it failed.
            editor.draft = true;
            editor.recreating = false;
            let first = editor.save_error.replace(reason.clone()).is_none();
            // A change of document that waited says itself why it did not happen.
            if first && !held {
                let message = strings::format(
                    TextId::ToastNoteNotSaved,
                    &locale,
                    &[("name", &name), ("reason", &reason)],
                );
                toasts::push(
                    state,
                    ToastKind::Error,
                    IconId::TriangleAlert,
                    message,
                    None,
                    out,
                );
            }
            Some(false)
        }
    }
}

/// [`DRAFT_EVERY`] fell due while typing goes on: the text not saved is staged as a draft, so a
/// process lost now keeps it. The file is not written.
pub fn draft_due(state: &mut State, out: &mut Outbox) {
    let Some(editor) = state.editor.as_mut() else {
        return;
    };
    editor.draft_armed = false;
    if editor.text == editor.base || editor.saving.as_ref() == Some(&editor.text) {
        return;
    }
    editor.draft = true;
    editor.draft_after_save = editor.saving.is_some();
    out.jobs.push(Job::StageDraft {
        session: editor.session,
        generation: editor.generation,
        path: editor.path.clone(),
        base: Arc::clone(&editor.base),
        text: Arc::clone(&editor.text),
    });
}

/// [`SAVE_EVERY`] fell due while typing goes on: the note saves, unless a save runs (its result
/// saves again) or an input method composes (the autosave waits for it; the draft keeps it).
pub fn save_max_due(state: &mut State, out: &mut Outbox) {
    let Some(editor) = state.editor.as_mut() else {
        return;
    };
    editor.save_armed = false;
    if editor.dirty() && editor.saving.is_none() && !editor.composing {
        save(state, out);
    }
}

/// Whether the note in editing lets a pause settle: no save, rename or search runs for it, and
/// its text is saved, or the save failed (the text is then in its draft).
#[must_use]
pub fn settled(state: &State) -> bool {
    state.editor.as_ref().is_none_or(|editor| {
        editor.saving.is_none()
            && editor.moving.is_none()
            && !editor.lost
            && (!editor.dirty() || editor.save_error.is_some())
    })
}

/// Write `id` renames or moves `path`: when it is the note in editing or a folder above it, the
/// text is saved first (io-serial runs it before the write), and saves wait for the write.
pub fn moving(state: &mut State, path: &str, id: u64, out: &mut Outbox) {
    let covers = state
        .editor
        .as_ref()
        .is_some_and(|editor| under(&editor.path, path));
    if !covers {
        return;
    }
    flush(state, out);
    if let Some(editor) = state.editor.as_mut() {
        editor.moving = Some(id);
    }
}

/// Write `id` reported back, done or not: saves the note in editing waited for go on.
pub fn moved(state: &mut State, id: u64, out: &mut Outbox) {
    let Some(editor) = state.editor.as_mut() else {
        return;
    };
    if editor.moving != Some(id) {
        return;
    }
    editor.moving = None;
    if editor.dirty() && editor.saving.is_none() {
        save(state, out);
    }
}

/// `from` was renamed or moved to `to`: the note in editing, if it was there, is at its new path.
pub fn renamed(state: &mut State, from: &str, to: &str) {
    let Some(editor) = state.editor.as_mut() else {
        return;
    };
    if editor.path == from {
        to.clone_into(&mut editor.path);
    } else if let Some(rest) = editor.path.strip_prefix(&format!("{from}/")) {
        editor.path = format!("{to}/{rest}");
    }
}

fn under(path: &str, ancestor: &str) -> bool {
    path == ancestor || path.starts_with(&format!("{ancestor}/"))
}

/// Keeps the note in editing when a fresh tree, `entries`, lost it while its text is unsaved.
///
/// When the tree lost the note in editing while its text is not saved (another app renamed, moved or deleted it), the editor
/// stays: it looks for the note among the notes new in the tree (`Job::FindNote`, which stages
/// the text as a draft first) and its saves wait. Returns the current file and visit to keep.
pub fn vanished(
    state: &mut State,
    entries: &[crate::vault::TreeEntry],
    out: &mut Outbox,
) -> Option<(String, document::Visit)> {
    let vault = ready(state)?;
    let editor = state.editor.as_ref()?;
    let current = vault
        .current
        .as_ref()
        .filter(|path| **path == editor.path)?;
    let visit = vault.visit.as_ref()?;
    if editor.session != vault.session || editor.moving.is_some() {
        return None;
    }
    let kept = Some((current.clone(), visit.clone()));
    if editor.lost {
        return kept;
    }
    let listed = entries
        .iter()
        .any(|entry| entry.path == editor.path && crate::files::openable(entry.kind));
    if listed || !editor.unsaved() {
        return None;
    }
    let candidates: Vec<String> = entries
        .iter()
        .filter(|entry| entry.kind == visit.kind && vault.entry(&entry.path).is_none())
        .map(|entry| entry.path.clone())
        .collect();
    out.jobs.push(Job::FindNote {
        session: editor.session,
        generation: editor.generation,
        path: editor.path.clone(),
        candidates,
        base: Arc::clone(&editor.base),
        text: Arc::clone(&editor.text),
    });
    if let Some(editor) = state.editor.as_mut() {
        editor.lost = true;
    }
    kept
}

/// Where the note in editing went, looked for after the tree lost it.
///
/// Found (renamed or moved outside): the editor follows it, and its text saves there. Not found (deleted): its text is
/// written to its path again. A toast says which.
pub fn found(
    state: &mut State,
    generation: u64,
    path: &str,
    found: Option<&str>,
    out: &mut Outbox,
) {
    let locale = state.config.locale.clone();
    let Some(editor) = current(state, generation).filter(|editor| editor.path == path) else {
        return;
    };
    editor.lost = false;
    let name = file_name(path);
    let message = if let Some(to) = found {
        to.clone_into(&mut editor.path);
        if let Some(vault) = state.vault.as_mut() {
            vault.rewrite(path, to);
            vault.reveal(to);
        }
        strings::format(
            TextId::ToastNoteRenamedOutside,
            &locale,
            &[("name", &name), ("new", &file_name(to))],
        )
    } else {
        editor.recreating = true;
        strings::format(TextId::ToastNoteGoneOutside, &locale, &[("name", &name)])
    };
    toasts::push(
        state,
        ToastKind::Warning,
        IconId::TriangleAlert,
        message,
        None,
        out,
    );
    if state
        .editor
        .as_ref()
        .is_some_and(|editor| editor.dirty() && editor.saving.is_none())
    {
        save(state, out);
    }
}

fn file_name(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.rsplit_once('.')
        .filter(|(stem, _)| !stem.is_empty())
        .map_or(name, |(stem, _)| stem)
        .to_owned()
}

/// The catalog saw the note in editing change on disk: read it to compare.
pub fn file_changed(state: &State, out: &mut Outbox) {
    if let Some(editor) = &state.editor {
        out.jobs.push(Job::CheckNote {
            session: editor.session,
            generation: editor.generation,
            path: editor.path.clone(),
        });
    }
}

/// What the file of the note in editing holds now, read after the catalog saw it change.
///
/// Its own save, or no change: nothing. An external change: the editor loads it when every edit
/// is saved and nothing composes; otherwise the user's text stays, and its next save writes
/// over the file and says so.
pub fn checked(state: &mut State, generation: u64, disk: Result<String, String>) {
    let keyboard = state.keyboard_up;
    let Ok(disk) = disk else {
        return;
    };
    let Some(editor) = current(state, generation) else {
        return;
    };
    if *editor.base == *disk || editor.saving.as_deref() == Some(disk.as_str()) {
        return;
    }
    if editor.dirty() || editor.saving.is_some() || editor.composing {
        return;
    }
    // Where the caret was, on a character of the new text (never inside a surrogate pair).
    let caret = snap_utf16(&disk, editor.selection.start);
    state.next_generation = state.next_generation.saturating_add(1);
    let next = state.next_generation;
    let Some(editor) = state.editor.as_mut() else {
        return;
    };
    let disk: Arc<str> = Arc::from(disk);
    editor.generation = next;
    editor.start = Arc::clone(&disk);
    editor.start_caret = Some(caret);
    editor.base = Arc::clone(&disk);
    editor.text = disk;
    editor.selection = TextRange::caret(caret);
    editor.undo = UndoAvailability::default();
    editor.query = None;
    editor.suggestions.clear();
    if let Some(visit) = state.vault.as_mut().and_then(|vault| vault.visit.as_mut()) {
        visit.mode = Mode::Editing {
            generation: next,
            caret: Some(caret),
            focus: keyboard,
        };
    }
}

/// A note shown in reading that has a draft opens in editing with it (writable vaults), which
/// saves at once; a toast says so. Returns whether it did.
pub fn restore_draft(state: &mut State, out: &mut Outbox) -> bool {
    let writable = writable(state);
    let generation = state.next_generation.saturating_add(1);
    let locale = state.config.locale.clone();
    let Some(vault) = state.vault.as_mut() else {
        return false;
    };
    let path = vault.current.clone().unwrap_or_default();
    let Some(visit) = vault.visit.as_mut() else {
        return false;
    };
    let conflict = match &visit.content {
        Content::Note(note) if note.draft.is_some() => note.draft_conflict.clone(),
        Content::Base(doc) if doc.draft.is_some() => doc.draft_conflict.clone(),
        _ => return false,
    };
    if !writable || !matches!(visit.kind, FileRowKind::Note | FileRowKind::Base) || visit.editing()
    {
        return false;
    }
    state.next_generation = generation;
    visit.mode = Mode::Editing {
        generation,
        caret: None,
        focus: false,
    };
    let name = file_name(&path);
    // The file changed outside since the draft was typed over it: the draft wins, as in editing,
    // and the toast says where the other version went.
    match conflict {
        None => {
            let text = strings::format(TextId::ToastDraftRestored, &locale, &[("name", &name)]);
            toasts::push(state, ToastKind::Info, IconId::Pen, text, None, out);
        }
        Some(DraftConflict::Kept(copy)) => {
            let text = strings::format(
                TextId::ToastDraftRestoredConflict,
                &locale,
                &[("name", &name), ("copy", &file_name(&copy))],
            );
            toasts::push(state, ToastKind::Warning, IconId::Pen, text, None, out);
            // The copy shows in the tree.
            crate::files::read_tree(state, out);
        }
        Some(DraftConflict::Overwritten) => {
            let text = strings::format(TextId::ToastDraftRestored, &locale, &[("name", &name)]);
            toasts::push(state, ToastKind::Info, IconId::Pen, text, None, out);
            let text = strings::format(TextId::ToastNoteOverwritten, &locale, &[("name", &name)]);
            toasts::push(
                state,
                ToastKind::Warning,
                IconId::TriangleAlert,
                text,
                None,
                out,
            );
        }
    }
    true
}

/// The keyboard bar, from the state.
#[must_use]
pub fn keyboard_view(state: &State) -> KeyboardBarView {
    let editor = state.editor.as_ref();
    let suggestions: Vec<Suggestion> = editor
        .filter(|editor| editor.query.is_some())
        .map_or_default(|editor| editor.suggestions.clone());
    let context = Context {
        capabilities: state.capabilities,
        writable: state.vault.as_ref().is_some_and(|vault| vault.writable),
        layout: state.layout,
        screen: document::screen(state),
        keyboard_up: state.keyboard_up,
        suggesting: !suggestions.is_empty(),
    };
    let undo = editor.map_or_default(|editor| editor.undo);
    let items = catalog::item_models(SurfaceId::KeyboardBar, &context)
        .into_iter()
        .map(|mut model| {
            model.enabled = match model.command {
                CommandId::EditorUndo => undo.can_undo,
                CommandId::EditorRedo => undo.can_redo,
                _ => true,
            };
            model.resolve_on(SurfaceId::KeyboardBar, &state.config.locale)
        })
        .collect();
    let visible = editor.is_some()
        && matches!(
            context.screen,
            Some(catalog::ScreenId::NoteEditing | catalog::ScreenId::BaseDefinition)
        )
        && SurfaceId::KeyboardBar.shown(&context);
    KeyboardBarView {
        generation: editor.map_or(0, |editor| editor.generation),
        visible,
        bar: SurfaceView {
            surface: SurfaceId::KeyboardBar,
            kind: SurfaceId::KeyboardBar.kind(),
            items,
        },
        suggestions,
    }
}
