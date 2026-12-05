//! The content: which file is shown, how it got there, its mode, and its bottom bar (S2C).
//!
//! Rules written once for both apps (spec §5.12, §5.13; iOS §4.11, §4.12; handbook "Bars",
//! "Opening files"; architecture §11, decisions 1–3):
//! - Each file shown is a visit, with a new number. A file opened from the sidebar or search, or
//!   created, starts a new trail: ← → are cleared. Following a link pushes the visit left onto ←
//!   and clears →. ← and → move along the trail, each pushing the visit left onto the other.
//! - A visit keeps where the shell left it (`App::set_viewport`); ← →, and a vault reopened at
//!   launch, hand it back in `DocumentView::restore`.
//! - The trail is per vault, at most [`HISTORY_LIMIT`] steps each way, kept in `prefs.json` across
//!   launches, and follows renames, moves and deletes.
//! - A note opens in reading, or in editing (keyboard down) when "Open notes in" says so and the
//!   vault is writable. A new note opens in editing, keyboard up.
//! - Reading: one tap follows a link (a wiki link, a Markdown link, a property link) and nothing
//!   else; a tap on a checkbox toggles the task in the file. Two taps edit with the caret there.
//!   A read-only vault never edits and its checkboxes are inert.
//! - Edit (pen) goes to editing, keyboard up; Read (eye) and ✓ go back to reading. The bar shows
//!   while the keyboard is down.
//!
//! One mechanism tells a shell what to show: `DocumentView`. A new `visit` means "show this file
//! afresh, at `restore`"; a new `EditorStart::generation` means "load this text into the editor"
//! (with the keyboard up when `focus`). It replaces S1's `ShellView::open_requests` and
//! `edit_requests` counters and `Action::FileShown`: the core decides every navigation, so the
//! shell never shows a file on its own and never reports one back.

use std::sync::Arc;

use crate::IconId;
use crate::catalog::{self, CommandId, Context, ScreenId, SettingKind, SettingValue, SurfaceId};
use crate::files::{self, Sheet, parent, ready, writable};
use crate::reader::ReaderView;
use crate::strings::{self, TextId};
use crate::toasts;
use crate::update::{Job, Outbox, State, mark_prefs_dirty};
use crate::vault::{LinkOutcome, NoteContent};
use crate::view::{
    BarsView, DocumentBody, DocumentView, EditorStart, Effect, FileRowKind, ToastKind, ViewPosition,
};

/// How many steps ← and → each keep, per vault.
pub const HISTORY_LIMIT: usize = 50;

/// A step of the trail: a file and where it was left.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct HistoryEntry {
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<ViewPosition>,
}

/// The trail of the open vault: ← pops `back`, → pops `forward`; the last entry is the nearest.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct History {
    pub back: Vec<HistoryEntry>,
    pub forward: Vec<HistoryEntry>,
}

impl History {
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.back.is_empty() && self.forward.is_empty()
    }

    /// Moves along the trail as `how` says, `leaving` the visit shown, if any. Returns where to
    /// put the view of the file shown next.
    fn step(&mut self, leaving: Option<HistoryEntry>, how: How) -> Option<ViewPosition> {
        match how {
            How::Browse | How::Created => {
                *self = Self::default();
                None
            }
            How::Link => {
                if let Some(leaving) = leaving {
                    push(&mut self.back, leaving);
                }
                self.forward.clear();
                None
            }
            How::Back(restore) => {
                if let Some(leaving) = leaving {
                    push(&mut self.forward, leaving);
                }
                restore
            }
            How::Forward(restore) => {
                if let Some(leaving) = leaving {
                    push(&mut self.back, leaving);
                }
                restore
            }
            How::Restore(restore) => restore,
        }
    }

    /// Rewrites every entry: `map` gives a path's new place, or `None` when it is gone.
    pub fn map(&mut self, map: impl Fn(&str) -> Option<String>) {
        for stack in [&mut self.back, &mut self.forward] {
            stack.retain_mut(|entry| {
                map(&entry.path).is_some_and(|path| {
                    entry.path = path;
                    true
                })
            });
        }
    }
}

fn push(stack: &mut Vec<HistoryEntry>, entry: HistoryEntry) {
    stack.push(entry);
    if stack.len() > HISTORY_LIMIT {
        stack.drain(..stack.len().saturating_sub(HISTORY_LIMIT));
    }
}

/// A note's mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Reading,
    /// `generation` names this editing session (`EditorStart`).
    Editing {
        generation: u64,
        caret: Option<u32>,
        focus: bool,
    },
}

/// What the core holds of the shown file's content.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Content {
    /// Not read by the core: an image (its shells read it until its slice).
    Shell,
    Loading,
    Note(Arc<NoteContent>),
    Todo(Box<crate::todo::TodoDoc>),
    Base(Box<crate::base::BaseDoc>),
    Failed(String),
}

/// The current file, as shown once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Visit {
    pub id: u64,
    pub kind: FileRowKind,
    pub mode: Mode,
    pub content: Content,
    /// Where the shell is asked to put the view.
    pub restore: Option<ViewPosition>,
    /// Where the shell last reported the view (`App::set_viewport`).
    pub position: Option<ViewPosition>,
}

impl Visit {
    #[must_use]
    pub const fn editing(&self) -> bool {
        matches!(self.mode, Mode::Editing { .. })
    }

    fn note(&self) -> Option<&NoteContent> {
        match &self.content {
            Content::Note(note) => Some(note),
            Content::Shell
            | Content::Loading
            | Content::Todo(_)
            | Content::Base(_)
            | Content::Failed(_) => None,
        }
    }
}

/// How a file comes to be shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum How {
    /// From the sidebar, search or an incoming link: a new trail.
    Browse,
    /// Just created: a new trail; a note opens in editing, keyboard up.
    Created,
    /// A link followed from the shown file.
    Link,
    Back(Option<ViewPosition>),
    Forward(Option<ViewPosition>),
    /// Shown again (a vault reopened, a delete undone): the trail is kept.
    Restore(Option<ViewPosition>),
}

/// The open vault's visit, if a file is shown.
#[must_use]
pub fn visit(state: &State) -> Option<&Visit> {
    state.vault.as_ref()?.visit.as_ref()
}

/// Whether a note is in editing.
#[must_use]
pub fn editing(state: &State) -> bool {
    visit(state).is_some_and(Visit::editing)
}

/// "Open notes in": editing, when the setting says so.
fn opens_in_editing(state: &State) -> bool {
    let spec = catalog::SETTINGS
        .iter()
        .find(|spec| spec.id == catalog::SettingId::GeneralOpenMode);
    let stored = state
        .prefs
        .as_ref()
        .zip(spec)
        .and_then(|(prefs, spec)| prefs.settings.get(spec.key));
    let default = spec.and_then(|spec| match spec.default {
        SettingValue::Choice(key) => Some(key),
        SettingValue::None => None,
    });
    stored.map(String::as_str).or(default) == Some("editing")
}

/// Shows `path`, a file the app opens, in a new visit; the trail follows `how`.
pub fn show(state: &mut State, path: &str, how: How, out: &mut Outbox) {
    let Some(kind) = ready(state)
        .and_then(|vault| vault.entry(path))
        .map(|entry| entry.kind)
        .filter(|kind| files::openable(*kind))
    else {
        return;
    };
    let open_editing = opens_in_editing(state);
    let writable = writable(state);
    state.next_visit = state.next_visit.saturating_add(1);
    let id = state.next_visit;
    let mut generation = state.next_generation;
    let Some(vault) = state.vault.as_mut() else {
        return;
    };
    // A link to the file shown changes nothing.
    if how == How::Link && vault.current.as_deref() == Some(path) {
        return;
    }
    let leaving = vault
        .current
        .clone()
        .zip(vault.visit.as_ref())
        .map(|(path, visit)| HistoryEntry {
            path,
            // Left without scrolling: where it was put back.
            position: visit.position.clone().or_else(|| visit.restore.clone()),
        });
    let created = how == How::Created;
    // Its row shows in the tree; a vault reopened keeps the folders as they were left.
    let reveal = !matches!(how, How::Restore(_));
    let restore = vault.history.step(leaving, how);
    let mode = match kind {
        FileRowKind::Note if created && writable => {
            generation = generation.saturating_add(1);
            Mode::Editing {
                generation,
                caret: None,
                focus: true,
            }
        }
        FileRowKind::Note if writable && open_editing => {
            generation = generation.saturating_add(1);
            Mode::Editing {
                generation,
                caret: None,
                focus: false,
            }
        }
        _ => Mode::Reading,
    };
    let content = if kind == FileRowKind::Note {
        out.jobs.push(Job::ReadNote {
            session: vault.session,
            visit: id,
            path: path.to_owned(),
        });
        Content::Loading
    } else if kind == FileRowKind::Todo || kind == FileRowKind::Base {
        if kind == FileRowKind::Todo {
            out.jobs.push(Job::ReadTodo {
                session: vault.session,
                visit: id,
                path: path.to_owned(),
                edits: 0,
            });
        }
        Content::Loading
    } else {
        Content::Shell
    };
    if reveal {
        vault.reveal(path);
    }
    crate::search::shown(vault, path);
    vault.current = Some(path.to_owned());
    vault.visit = Some(Visit {
        id,
        kind,
        mode,
        content,
        restore,
        position: None,
    });
    state.next_generation = generation;
    state.keyboard_up = false;
    state.sheet = None;
    if state.layout == crate::view::LayoutClass::Compact {
        state.drawer_open = false;
    }
    files::remember(state, out);
    if kind == FileRowKind::Base {
        crate::base::read(state, out);
    }
}

/// Reads the shown note again, in the same visit: after reading resumes, or after a write that
/// may have changed it (a rename rewrote its links).
pub fn reload(state: &mut State, out: &mut Outbox) {
    if visit(state).is_some_and(|visit| visit.kind == FileRowKind::Todo) {
        crate::todo::read(state, out);
        return;
    }
    if visit(state).is_some_and(|visit| visit.kind == FileRowKind::Base) {
        crate::base::read(state, out);
        return;
    }
    let Some(vault) = state.vault.as_mut().filter(|vault| vault.ready) else {
        return;
    };
    let (Some(path), Some(visit)) = (vault.current.clone(), vault.visit.as_mut()) else {
        return;
    };
    if visit.kind != FileRowKind::Note || visit.editing() {
        return;
    }
    if !matches!(visit.content, Content::Note(_)) {
        visit.content = Content::Loading;
    }
    out.jobs.push(Job::ReadNote {
        session: vault.session,
        visit: visit.id,
        path,
    });
}

/// The catalog saw `paths` change: another app, a sync, a provider refresh.
///
/// The note shown in reading is read again, in the same visit, put back where it was left. A note
/// in editing is compared with the file (`editor::checked`).
pub fn files_changed(state: &mut State, session: u64, paths: &[String], out: &mut Outbox) {
    if state
        .editor
        .as_ref()
        .is_some_and(|editor| editor.session == session && paths.contains(&editor.path))
    {
        crate::editor::file_changed(state, out);
        return;
    }
    // A Base shows other files' properties: any change may be one of its rows.
    if visit(state).is_some_and(|visit| visit.kind == FileRowKind::Base) {
        crate::base::vault_changed(state, session, out);
        return;
    }
    let Some(vault) = state
        .vault
        .as_mut()
        .filter(|vault| vault.ready && vault.session == session)
    else {
        return;
    };
    let shown = vault
        .current
        .as_ref()
        .is_some_and(|current| paths.contains(current));
    let Some(visit) = vault.visit.as_mut().filter(|visit| {
        shown && matches!(visit.kind, FileRowKind::Note | FileRowKind::Todo) && !visit.editing()
    }) else {
        return;
    };
    if let Some(position) = visit.position.clone() {
        visit.restore = Some(position);
    }
    reload(state, out);
}

/// The visit `id` of session `session`, if it is still the one shown.
fn current_visit(state: &mut State, session: u64, id: u64) -> Option<&mut Visit> {
    state
        .vault
        .as_mut()
        .filter(|vault| vault.session == session)?
        .visit
        .as_mut()
        .filter(|visit| visit.id == id)
}

/// A note read reported back. A note with a draft its editor never wrote opens in editing with it.
pub fn note_read(
    state: &mut State,
    session: u64,
    visit: u64,
    result: Result<NoteContent, String>,
    out: &mut Outbox,
) {
    if let Some(visit) = current_visit(state, session, visit) {
        visit.content = match (result, &visit.content) {
            (Ok(note), _) => Content::Note(Arc::new(note)),
            // A note read again that cannot be read now (moved, deleted, mid-sync) stays as it
            // was shown: the tree's read settles where it went.
            (Err(_), Content::Note(shown)) => Content::Note(Arc::clone(shown)),
            (Err(reason), _) => Content::Failed(reason),
        };
        crate::editor::restore_draft(state, out);
    }
}

/// A task toggle reported back: the note as written, or why it was not.
pub fn task_toggled(
    state: &mut State,
    session: u64,
    visit: u64,
    result: Result<NoteContent, String>,
    out: &mut Outbox,
) {
    let Some(shown) = current_visit(state, session, visit) else {
        return;
    };
    match result {
        Ok(note) => shown.content = Content::Note(Arc::new(note)),
        Err(reason) => {
            let text = strings::format(
                TextId::ToastFailed,
                &state.config.locale,
                &[("reason", &reason)],
            );
            toasts::push(
                state,
                ToastKind::Error,
                IconId::TriangleAlert,
                text,
                None,
                out,
            );
            // What the file holds now.
            reload(state, out);
        }
    }
}

/// A followed link reported back: where it leads.
pub fn link_followed(
    state: &mut State,
    session: u64,
    visit: u64,
    url: &str,
    outcome: Option<LinkOutcome>,
    out: &mut Outbox,
) {
    // A link followed from reading, still shown in reading.
    if current_visit(state, session, visit).is_none_or(|visit| visit.editing()) {
        return;
    }
    match outcome {
        None => {}
        Some(LinkOutcome::File(path))
            if ready(state)
                .and_then(|vault| vault.entry(&path))
                .is_some_and(|entry| files::openable(entry.kind)) =>
        {
            show(state, &path, How::Link, out);
        }
        Some(LinkOutcome::External) => out.effects.push(Effect::OpenUrl {
            url: url.to_owned(),
            in_app: opens_in_app(url),
        }),
        Some(LinkOutcome::File(_) | LinkOutcome::NotFound) => {
            let target = datalith_vault::links::link_target(url);
            let text = strings::format(
                TextId::ToastLinkNotFound,
                &state.config.locale,
                &[("target", &target)],
            );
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
}

/// An in-app browser shows only web pages: `http` and `https` open in it, every other scheme
/// (`mailto:`, `tel:`, an app's own) goes to the system, which picks the app that handles it.
fn opens_in_app(url: &str) -> bool {
    url.split_once(':').is_some_and(|(scheme, _)| {
        scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https")
    })
}

/// Follows `url`, a link of the shown note: the vault resolves it on io-serial.
fn follow(state: &State, url: &str, out: &mut Outbox) {
    let Some(vault) = ready(state) else {
        return;
    };
    if let (Some(path), Some(visit)) = (&vault.current, &vault.visit) {
        out.jobs.push(Job::FollowLink {
            session: vault.session,
            visit: visit.id,
            from: path.clone(),
            url: url.to_owned(),
        });
    }
}

/// A row, card or graph node of the shown Base opened: its file opens as a followed link, so ←
/// comes back to the Base. Only from a Base, under nothing.
pub fn base_row_opened(state: &mut State, path: &str, out: &mut Outbox) {
    if visit(state).is_some_and(|visit| visit.kind == FileRowKind::Base) && uncovered(state) {
        show(state, path, How::Link, out);
    }
}

/// Nothing covers the content: no sheet, no search, no drawer over it.
const fn uncovered(state: &State) -> bool {
    state.sheet.is_none() && !state.search_open && !state.drawer_open
}

/// The shown note in reading, with its content, in a vault that is open, under nothing.
fn reading(state: &State) -> Option<&NoteContent> {
    visit(state)
        .filter(|visit| !visit.editing() && visit.kind == FileRowKind::Note)
        .and_then(Visit::note)
        .filter(|_| ready(state).is_some() && uncovered(state))
}

/// Starts editing the shown note: with the caret at `caret` (UTF-16, clamped to the text), and
/// the keyboard up when `focus`. Only from reading, in a writable vault, once the note is read.
fn edit(state: &mut State, caret: Option<u32>, focus: bool) {
    let Some(length) = reading(state).map(|note| strings_units(&note.source)) else {
        return;
    };
    if !writable(state) {
        return;
    }
    state.next_generation = state.next_generation.saturating_add(1);
    let generation = state.next_generation;
    if let Some(visit) = state.vault.as_mut().and_then(|vault| vault.visit.as_mut()) {
        visit.mode = Mode::Editing {
            generation,
            caret: caret.map(|caret| caret.min(length)),
            focus,
        };
    }
}

fn strings_units(text: &str) -> u32 {
    u32::try_from(text.encode_utf16().count()).unwrap_or(u32::MAX)
}

/// Leaves editing: back to reading, the note read again from the file the editor saved. False when
/// no note was in editing.
///
/// The content shown stays while the file is read again (`reload`): the reader comes back at once
/// with the note as it was read, then takes the saved text, never an empty screen in between.
pub fn leave_editing(state: &mut State, out: &mut Outbox) -> bool {
    let Some(visit) = state
        .vault
        .as_mut()
        .and_then(|vault| vault.visit.as_mut())
        .filter(|visit| visit.editing())
    else {
        return false;
    };
    visit.mode = Mode::Reading;
    state.keyboard_up = false;
    out.effects.push(Effect::DismissKeyboard);
    reload(state, out);
    true
}

/// A tap in reading (spec §5.13): one follows a link, two edit at `source_offset`.
pub fn reader_tapped(
    state: &mut State,
    block: u32,
    span: Option<u32>,
    source_offset: u32,
    count: u32,
    out: &mut Outbox,
) {
    let Some(note) = reading(state) else {
        return;
    };
    if count >= 2 {
        edit(state, Some(source_offset), true);
        return;
    }
    if count != 1 {
        return;
    }
    if let Some(url) = span.and_then(|span| note.rendered.link(block, span)) {
        let url = url.to_owned();
        follow(state, &url, out);
    } else if let Some(file) = span.and_then(|span| note.rendered.image(block, span)) {
        // An image of the vault shows on its own, as a followed link: ← comes back to the note.
        let file = file.to_owned();
        show(state, &file, How::Link, out);
    }
}

/// A long press in reading: on a link, its sheet (Open, Copy link). Elsewhere it is the shell's
/// text selection, and nothing here.
pub fn reader_long_pressed(state: &mut State, block: u32, span: Option<u32>, source_offset: u32) {
    let Some(note) = reading(state) else {
        return;
    };
    let rendered = &note.rendered;
    let Some((span, url)) = rendered
        .span_at(block, span, source_offset)
        .and_then(|span| Some((span, rendered.link(block, span)?)))
    else {
        return;
    };
    // A wiki link as written (`My Note`), not as followed (`My%20Note`).
    let text = rendered.link_text(block, span).unwrap_or(url).to_owned();
    state.sheet = Some(Sheet::LinkActions {
        url: url.to_owned(),
        text,
    });
}

/// A row of the link sheet: Open follows the link as a tap does, Copy link copies it as written.
fn link_command(state: &mut State, id: CommandId, out: &mut Outbox) {
    let Some(Sheet::LinkActions { url, text }) = state.sheet.take() else {
        return;
    };
    match id {
        CommandId::LinkOpen => follow(state, &url, out),
        CommandId::LinkCopy => out.effects.push(Effect::CopyText { text }),
        _ => {}
    }
}

/// A tap on a task's checkbox in reading: toggles it in the file, in a writable vault.
pub fn checkbox_tapped(state: &mut State, block: u32, out: &mut Outbox) {
    let Some(note) = reading(state) else {
        return;
    };
    let Some((mark, checked)) = note.rendered.task(block) else {
        return;
    };
    let expected = note.source.clone();
    let (Some(vault), true) = (ready(state), writable(state)) else {
        return;
    };
    if let (Some(path), Some(visit)) = (&vault.current, &vault.visit) {
        out.jobs.push(Job::ToggleTask {
            session: vault.session,
            visit: visit.id,
            path: path.clone(),
            mark,
            checked,
            expected,
        });
    }
}

/// A tap on the properties card: one follows a link value, two edit at the property's line.
pub fn property_tapped(
    state: &mut State,
    property: u32,
    value: Option<u32>,
    count: u32,
    out: &mut Outbox,
) {
    let Some(note) = reading(state) else {
        return;
    };
    let Some(offset) = usize::try_from(property)
        .ok()
        .and_then(|at| note.rendered.view.properties.get(at))
        .map(|property| property.source_offset)
    else {
        return;
    };
    if count >= 2 {
        edit(state, Some(offset), true);
        return;
    }
    if count == 1
        && let Some(url) = value.and_then(|value| note.rendered.property_link(property, value))
    {
        let url = url.to_owned();
        follow(state, &url, out);
    }
}

/// ← or →: the nearest step of that side, shown where it was left. False when there is none.
pub fn go(state: &mut State, forward: bool, out: &mut Outbox) -> bool {
    let Some(vault) = state.vault.as_mut().filter(|vault| vault.ready) else {
        return false;
    };
    let stack = if forward {
        &mut vault.history.forward
    } else {
        &mut vault.history.back
    };
    let Some(entry) = stack.pop() else {
        return false;
    };
    let how = if forward {
        How::Forward(entry.position)
    } else {
        How::Back(entry.position)
    };
    show(state, &entry.path, how, out);
    true
}

/// The keyboard rose or fell while editing.
pub fn keyboard_changed(state: &mut State, visible: bool) {
    state.keyboard_up = visible && editing(state);
}

/// Where the shell left the visit `id`.
pub fn set_viewport(state: &mut State, id: u64, position: ViewPosition) {
    if let Some(visit) = state
        .vault
        .as_mut()
        .and_then(|vault| vault.visit.as_mut())
        .filter(|visit| visit.id == id)
    {
        visit.position = Some(position);
    }
}

/// A setting of the schema changed: kept when the schema offers the value.
pub fn setting_set(state: &mut State, id: catalog::SettingId, value: &str, out: &mut Outbox) {
    let Some(spec) = catalog::SETTINGS.iter().find(|spec| spec.id == id) else {
        return;
    };
    let SettingKind::Choice { options } = spec.kind else {
        return;
    };
    if !options.iter().any(|option| option.key == value) {
        return;
    }
    let Some(prefs) = state.prefs.as_mut() else {
        return;
    };
    if prefs.settings.get(spec.key).map(String::as_str) != Some(value) {
        prefs.settings.insert(spec.key.to_owned(), value.to_owned());
        mark_prefs_dirty(state, out);
    }
}

/// The screen the content shows, if the core describes it: none for Bases until their slice,
/// nor while no vault is open.
#[must_use]
pub fn screen(state: &State) -> Option<ScreenId> {
    state.vault.as_ref()?;
    let Some(visit) = visit(state) else {
        return Some(ScreenId::Empty);
    };
    match visit.kind {
        FileRowKind::Note if visit.editing() => Some(ScreenId::NoteEditing),
        FileRowKind::Note => Some(ScreenId::NoteReading),
        FileRowKind::Image => Some(ScreenId::Image),
        FileRowKind::Todo => Some(ScreenId::Todo),
        FileRowKind::Base if visit.editing() => Some(ScreenId::BaseDefinition),
        FileRowKind::Base => Some(crate::base::screen(state)),
        FileRowKind::Folder | FileRowKind::Other => None,
    }
}

/// Whether the content bar can run `command` now: greyed otherwise.
fn bar_enabled(state: &State, command: CommandId) -> bool {
    if let Some(enabled) = crate::base::bar_enabled(state, command) {
        return enabled;
    }
    let vault = ready(state);
    match command {
        CommandId::NavBack => vault.is_some_and(|vault| !vault.history.back.is_empty()),
        CommandId::NavForward => vault.is_some_and(|vault| !vault.history.forward.is_empty()),
        CommandId::NoteEdit => {
            writable(state)
                && visit(state).is_some_and(|visit| !visit.editing() && visit.note().is_some())
        }
        CommandId::Share => vault.is_some_and(|vault| vault.current.is_some()),
        CommandId::TodoFilter | CommandId::TodoSort => crate::todo::shown(state).is_some(),
        _ => true,
    }
}

/// The content's bottom bar.
#[must_use]
pub fn bars_view(state: &State) -> BarsView {
    let context = Context {
        capabilities: state.capabilities,
        writable: state.vault.as_ref().is_some_and(|vault| vault.writable),
        layout: state.layout,
        screen: screen(state),
        keyboard_up: state.keyboard_up,
        suggesting: false,
    };
    let items = catalog::item_models(SurfaceId::ContentBar, &context)
        .into_iter()
        .map(|mut model| {
            model.enabled = bar_enabled(state, model.command);
            model.marked = crate::todo::marked(state, model.command)
                && matches!(model.command, CommandId::TodoFilter | CommandId::TodoSort);
            model.resolve_on(SurfaceId::ContentBar, &state.config.locale)
        })
        .collect();
    BarsView {
        bar: catalog::SurfaceView {
            surface: SurfaceId::ContentBar,
            kind: SurfaceId::ContentBar.kind(),
            items,
        },
        visible: state.vault.is_some() && !(editing(state) && state.keyboard_up),
    }
}

/// A command of the content bar or of the link sheet. False when `id` is not one, so the
/// sidebar's handle it.
pub fn command(state: &mut State, id: CommandId, out: &mut Outbox) -> bool {
    if matches!(id, CommandId::LinkOpen | CommandId::LinkCopy) {
        link_command(state, id, out);
        return true;
    }
    if !matches!(
        id,
        CommandId::NavBack
            | CommandId::NavForward
            | CommandId::SidebarToggle
            | CommandId::NoteEdit
            | CommandId::NoteRead
            | CommandId::Share
    ) {
        return false;
    }
    // Only what the bar shows, enabled, with nothing over it.
    let bars = bars_view(state);
    let offered = bars.visible
        && uncovered(state)
        && bars
            .bar
            .items
            .iter()
            .any(|item| item.command == id && item.enabled);
    if !offered {
        return true;
    }
    match id {
        CommandId::NavBack => {
            go(state, false, out);
        }
        CommandId::NavForward => {
            go(state, true, out);
        }
        CommandId::SidebarToggle => state.sidebar_hidden = !state.sidebar_hidden,
        CommandId::NoteEdit => edit(state, None, true),
        CommandId::NoteRead => {
            leave_editing(state, out);
        }
        CommandId::Share => {
            if let Some(path) = ready(state).and_then(|vault| vault.current.clone()) {
                let title = path.rsplit('/').next().unwrap_or_default().to_owned();
                out.effects.push(Effect::Share {
                    title,
                    text: String::new(),
                    file: Some(path),
                });
            }
        }
        _ => {}
    }
    true
}

/// The content, from the state.
#[must_use]
#[expect(clippy::too_many_lines, reason = "one arm per body")]
pub fn document_view(state: &State) -> DocumentView {
    let locale = &state.config.locale;
    let Some(vault) = state.vault.as_ref() else {
        return DocumentView {
            visit: 0,
            path: None,
            title: String::new(),
            caption: None,
            read_only: None,
            body: DocumentBody::Empty { hint: None },
            restore: None,
        };
    };
    let read_only = (vault.ready && !vault.writable)
        .then(|| strings::text(TextId::SidebarReadOnly, locale).to_owned());
    let (Some(path), Some(visit)) = (&vault.current, &vault.visit) else {
        let body = if vault.ready {
            let hint = state
                .prefs
                .as_ref()
                .is_some_and(|prefs| prefs.launches <= 3)
                .then(|| strings::text(TextId::HintEmpty, locale).to_owned());
            DocumentBody::Empty { hint }
        } else {
            // The vault is opening: the file it remembers shows once it is open.
            DocumentBody::Loading
        };
        return DocumentView {
            visit: 0,
            path: None,
            title: vault.name.clone(),
            caption: None,
            read_only,
            body,
            restore: None,
        };
    };
    let name = path.rsplit('/').next().unwrap_or_default();
    let title = match name.rsplit_once('.') {
        Some((stem, _)) if !stem.is_empty() => stem,
        _ => name,
    };
    let folder = parent(path);
    let body = match (&visit.content, visit.kind, visit.mode) {
        (Content::Loading, _, _)
        | (
            Content::Shell,
            FileRowKind::Note
            | FileRowKind::Todo
            | FileRowKind::Base
            | FileRowKind::Folder
            | FileRowKind::Other,
            _,
        ) => DocumentBody::Loading,
        (Content::Failed(reason), _, _) => DocumentBody::Unavailable {
            text: strings::format(TextId::DocumentUnreadable, locale, &[("reason", reason)]),
        },
        (Content::Note(note), _, Mode::Reading) => {
            let mut reader = ReaderView::clone(&note.rendered.view);
            reader.tasks_enabled = vault.writable;
            reader.edit_action = vault
                .writable
                .then(|| strings::text(TextId::ReaderEditHere, locale).to_owned());
            strings::text(TextId::ReaderOpenImage, locale).clone_into(&mut reader.image_action);
            reader.placeholder =
                (reader.blocks.is_empty() && reader.properties.is_empty() && vault.writable)
                    .then(|| strings::text(TextId::NoteEmpty, locale).to_owned());
            DocumentBody::NoteReading { reader }
        }
        (
            Content::Note(note),
            _,
            Mode::Editing {
                generation,
                caret,
                focus,
            },
        ) => {
            // The core's editor says what the widget starts from: a draft, a walk's typing.
            let editor = state
                .editor
                .as_ref()
                .filter(|editor| editor.generation == generation);
            DocumentBody::NoteEditing {
                editor: EditorStart {
                    generation,
                    text: editor
                        .map_or_else(|| note.source.clone(), |editor| editor.start.to_string()),
                    caret: editor.map_or(caret, |editor| editor.start_caret),
                    focus,
                    label: strings::text(TextId::EditorLabel, locale).to_owned(),
                },
            }
        }
        (Content::Todo(doc), _, _) => DocumentBody::Todo {
            todo: crate::todo::view(state, doc),
        },
        (Content::Base(doc), _, Mode::Reading) => DocumentBody::Base {
            base: crate::base::view(state, doc),
        },
        (
            Content::Base(doc),
            _,
            Mode::Editing {
                generation, focus, ..
            },
        ) => {
            let editor = state
                .editor
                .as_ref()
                .filter(|editor| editor.generation == generation);
            DocumentBody::BaseDefinition {
                editor: EditorStart {
                    generation,
                    text: editor
                        .map_or_else(|| doc.source.clone(), |editor| editor.start.to_string()),
                    caret: editor.and_then(|editor| editor.start_caret),
                    focus,
                    label: strings::text(TextId::BaseDefinitionLabel, locale).to_owned(),
                },
            }
        }
        (Content::Shell, FileRowKind::Image, _) => DocumentBody::Image {
            unavailable: strings::text(TextId::ImageUnavailable, locale).to_owned(),
        },
    };
    DocumentView {
        visit: visit.id,
        path: Some(path.clone()),
        title: title.to_owned(),
        caption: (!folder.is_empty()).then_some(folder),
        read_only,
        body,
        restore: visit.restore.clone(),
    }
}
