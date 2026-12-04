//! `EditorSession`: the editor plane (architecture §2.1, §2.7), called on the UI thread.
//!
//! The native widget owns the text, the selection and the composition. The session holds a copy
//! of the text, replaced whole on every [`EditorSession::text_changed`], and answers commands with
//! edit plans computed against the text of this very turn. It never writes into the widget on its
//! own. Each report also goes to the core thread ([`EditorChange`]), which saves, suggests and
//! builds the keyboard bar; the calls here only take a short lock and touch memory.

use std::ops::Range;
use std::sync::{Arc, Mutex, PoisonError};

use datalith_core::markdown::edit::{self as core_edit, Command, wikilink};

use super::undo::{Origin, Revert, UndoStack};
use crate::catalog::{CommandId, UndoOwner};
use crate::core::Notify;
use crate::update::Event;

/// A range of the widget's text, in UTF-16 code units: a selection (`start == end` is a caret).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, uniffi::Record)]
pub struct TextRange {
    pub start: u32,
    pub end: u32,
}

impl TextRange {
    #[must_use]
    pub const fn caret(at: u32) -> Self {
        Self { start: at, end: at }
    }

    /// Start before end.
    const fn ordered(self) -> Range<u32> {
        if self.start <= self.end {
            self.start..self.end
        } else {
            self.end..self.start
        }
    }
}

impl From<Range<u32>> for TextRange {
    fn from(range: Range<u32>) -> Self {
        Self {
            start: range.start,
            end: range.end,
        }
    }
}

/// Whether Undo and Redo can act. On iOS the shell reports its undo manager's; on Android the
/// core's stack says.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, uniffi::Record)]
pub struct UndoAvailability {
    pub can_undo: bool,
    pub can_redo: bool,
}

/// What the widget shows after a change, reported on the UI thread after every native change.
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Record)]
pub struct EditorInput {
    /// The whole text.
    pub text: String,
    pub selection: TextRange,
    /// An input method's marked text is in `text` (pinyin, a swiped word, dictation).
    pub composing: bool,
    /// The widget's own undo manager, where it owns the history (iOS); `None` elsewhere.
    pub platform_undo: Option<UndoAvailability>,
    /// The change is a paste, a drop or an autofill, however short: the core's undo stack makes
    /// it a step of its own, never part of the typing around it. Only where the core owns the
    /// history (Android); iOS's undo manager groups its own pastes.
    pub paste: bool,
}

/// Replace `start..end` of the text before the plan with `replacement` (UTF-16).
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Record)]
pub struct TextEdit {
    pub start: u32,
    pub end: u32,
    pub replacement: String,
}

/// What a command changes: `edits` in descending order, never overlapping, so each applies
/// without shifting the next; then `selection` in the text after them. UTF-16.
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Record)]
pub struct EditPlan {
    pub edits: Vec<TextEdit>,
    pub selection: TextRange,
}

listed_enum! {
/// The answer to a keyboard bar key (a closed kind): each shell's `Parity/EditorReply` handles
/// every variant.
#[derive(Clone, Debug, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum EditorReply {
    /// Apply the plan now, in this UI-thread turn, as one native undo step (iOS: one undo group).
    Apply { plan: EditPlan },
    /// Undo in the widget's own undo manager (the platform owns the history, §2.6).
    SystemUndo,
    /// Redo in the widget's own undo manager.
    SystemRedo,
    /// Nothing to change in the text (✓ goes back to reading through the core).
    Nothing,
}
}

/// What the session tells the core thread, for the session `generation`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditorChange {
    Text {
        text: Arc<str>,
        selection: TextRange,
        composing: bool,
        undo: UndoAvailability,
    },
    Selection {
        selection: TextRange,
        composing: bool,
        undo: UndoAvailability,
    },
    Keyboard {
        visible: bool,
    },
    /// ✓: back to reading.
    Done,
}

/// Milliseconds on the session's clock (the runtime's monotonic clock; the test shell's virtual
/// one), for the typing bursts of the undo stack.
pub type Clock = Arc<dyn Fn() -> u64 + Send + Sync>;

/// A plan handed out, waiting for the widget to report the text it leads to.
#[derive(Clone, Debug)]
struct Expected {
    text: String,
    /// It is an Undo or a Redo: the stack already moved.
    reverts: bool,
}

#[derive(Debug)]
struct Inner {
    text: String,
    selection: TextRange,
    composing: bool,
    undo: UndoStack,
    platform_undo: UndoAvailability,
    expected: Option<Expected>,
}

/// One editing session: a note from the moment it enters editing until it leaves.
///
/// The core starts a new generation, and a new session, when the file changed on disk while every
/// edit was saved. Get it with `App::editor`, and check [`Self::generation`] against
/// `EditorStart::generation`.
#[derive(uniffi::Object)]
pub struct EditorSession {
    generation: u64,
    /// A note: Markdown commands, list rules and syntax tint. A Base's YAML definition has none.
    markdown: bool,
    owner: UndoOwner,
    notify: Notify,
    clock: Clock,
    inner: Mutex<Inner>,
}

impl std::fmt::Debug for EditorSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EditorSession")
            .field("generation", &self.generation)
            .field("owner", &self.owner)
            .finish_non_exhaustive()
    }
}

impl EditorSession {
    /// A session over `text`, as the widget loads it from `EditorStart`.
    #[must_use]
    pub fn new(
        generation: u64,
        text: String,
        selection: TextRange,
        markdown: bool,
        owner: UndoOwner,
        notify: Notify,
        clock: Clock,
    ) -> Self {
        Self {
            generation,
            markdown,
            owner,
            notify,
            clock,
            inner: Mutex::new(Inner {
                text,
                selection,
                composing: false,
                undo: UndoStack::default(),
                platform_undo: UndoAvailability::default(),
                expected: None,
            }),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn send(&self, change: EditorChange) {
        (self.notify)(Event::Editor {
            generation: self.generation,
            change,
        });
    }

    const fn availability(&self, inner: &Inner) -> UndoAvailability {
        match self.owner {
            UndoOwner::Platform => inner.platform_undo,
            UndoOwner::Core => UndoAvailability {
                can_undo: inner.undo.can_undo(),
                can_redo: inner.undo.can_redo(),
            },
        }
    }

    /// Hands out `plan`, computed against the session's text, and remembers the text it leads to.
    fn hand_out(inner: &mut Inner, plan: &core_edit::EditPlan, reverts: bool) -> Option<EditPlan> {
        let after = plan.apply(&inner.text)?;
        let utf16 = plan.to_utf16(&inner.text)?;
        inner.expected = Some(Expected {
            text: after,
            reverts,
        });
        Some(EditPlan {
            edits: utf16
                .edits
                .into_iter()
                .map(|edit| TextEdit {
                    start: edit.start,
                    end: edit.end,
                    replacement: edit.replacement,
                })
                .collect(),
            selection: utf16.selection.into(),
        })
    }

    /// The selection of the session's text in bytes, start before end. `None` when an end is
    /// past the text or inside a surrogate pair.
    fn selection_bytes(inner: &Inner) -> Option<Range<usize>> {
        let range = inner.selection.ordered();
        let start = core_edit::utf16_to_byte(&inner.text, range.start)?;
        let end = core_edit::utf16_to_byte(&inner.text, range.end)?;
        Some(start..end)
    }

    fn revert(inner: &mut Inner, undo: bool) -> Option<EditPlan> {
        let revert: Revert = if undo {
            inner.undo.undo(&inner.text)?
        } else {
            inner.undo.redo(&inner.text)?
        };
        let after = {
            let mut text = inner.text.clone();
            text.get(revert.range.clone())?;
            text.replace_range(revert.range.clone(), &revert.replacement);
            text
        };
        let selection_bytes = core_edit::utf16_to_byte(&after, revert.selection.start)
            .zip(core_edit::utf16_to_byte(&after, revert.selection.end))
            .map(|(start, end)| start..end)?;
        let plan = core_edit::EditPlan::single(revert.range, revert.replacement, selection_bytes);
        Self::hand_out(inner, &plan, true)
    }

    /// The selection or the composition changed without the text; `undo`: the platform's undo
    /// availability changed. A caret move ends the typing burst of the core's undo stack.
    fn moved(&self, selection: TextRange, composing: bool, undo: bool) {
        let change = {
            let mut inner = self.lock();
            if selection == inner.selection && composing == inner.composing && !undo {
                return;
            }
            if selection != inner.selection {
                inner.undo.close_burst();
            }
            inner.selection = selection;
            inner.composing = composing;
            let undo = self.availability(&inner);
            drop(inner);
            EditorChange::Selection {
                selection,
                composing,
                undo,
            }
        };
        self.send(change);
    }

    const fn edit_command(id: CommandId) -> Option<Command> {
        match id {
            CommandId::EditorBold => Some(Command::Bold),
            CommandId::EditorItalic => Some(Command::Italic),
            CommandId::EditorHeading => Some(Command::Heading),
            CommandId::EditorTask => Some(Command::Task),
            CommandId::EditorWikilink => Some(Command::Wikilink),
            CommandId::EditorIndent => Some(Command::Indent),
            CommandId::EditorOutdent => Some(Command::Outdent),
            _ => None,
        }
    }
}

#[uniffi::export]
impl EditorSession {
    /// The generation this session edits (`EditorStart::generation`). A shell holding a session
    /// of an older generation drops it: its reports are ignored.
    #[must_use]
    pub const fn generation(&self) -> u64 {
        self.generation
    }

    /// The text the session holds: the widget's, as last reported. A widget the shell creates
    /// again for this generation (a view reloaded) loads it, with [`Self::selection`], not
    /// `EditorStart::text`; `App::snapshot` already carries both.
    #[must_use]
    pub fn text(&self) -> String {
        self.lock().text.clone()
    }

    /// The selection the session holds, as last reported.
    #[must_use]
    pub fn selection(&self) -> TextRange {
        self.lock().selection
    }

    /// The widget changed: its whole text, selection and composition. Called after every native
    /// change, the application of a plan included.
    pub fn text_changed(&self, input: EditorInput) {
        let change = {
            let mut inner = self.lock();
            if input.text == inner.text {
                // No change of text: the selection, or the platform's undo availability.
                let undo = input
                    .platform_undo
                    .filter(|platform| *platform != inner.platform_undo);
                if let Some(platform) = undo {
                    inner.platform_undo = platform;
                }
                drop(inner);
                self.moved(input.selection, input.composing, undo.is_some());
                return;
            }
            let old = std::mem::replace(&mut inner.text, input.text);
            let before = inner.selection.ordered();
            let composing_before = inner.composing;
            inner.selection = input.selection;
            inner.composing = input.composing;
            if let Some(platform) = input.platform_undo {
                inner.platform_undo = platform;
            }
            if self.owner == UndoOwner::Core {
                let after = input.selection.ordered();
                let now = (self.clock)();
                match inner.expected.take() {
                    // The plan the core handed out: one step, or a revert already counted.
                    Some(expected) if expected.text == inner.text => {
                        if !expected.reverts {
                            let new = inner.text.clone();
                            inner
                                .undo
                                .record(&old, &new, (before, after), Origin::Plan, now);
                        }
                    }
                    _ => {
                        let new = inner.text.clone();
                        let origin = if input.paste {
                            Origin::Paste
                        } else {
                            Origin::Typing {
                                composing_before,
                                composing: input.composing,
                            }
                        };
                        inner.undo.record(&old, &new, (before, after), origin, now);
                    }
                }
            } else {
                inner.expected = None;
            }
            EditorChange::Text {
                text: Arc::from(inner.text.as_str()),
                selection: inner.selection,
                composing: inner.composing,
                undo: self.availability(&inner),
            }
        };
        self.send(change);
    }

    /// The caret moved, or the selection changed, without a change of text. A move ends the
    /// typing burst of the core's undo stack.
    pub fn selection_changed(&self, selection: TextRange, composing: bool) {
        self.moved(selection, composing, false);
    }

    /// The keyboard rose or fell: the content bar shows only while it is down.
    pub fn keyboard_changed(&self, visible: bool) {
        self.send(EditorChange::Keyboard { visible });
    }

    /// A key of the keyboard bar (`KeyboardBarView`), or its hardware shortcut. The shell sends
    /// every keyboard bar item here and applies the reply in the same turn.
    ///
    /// The plan is computed against the text as last reported, a composition included: iOS
    /// commits its marked text first (`unmarkText`), Compose commits it inside `edit`.
    pub fn command(&self, id: CommandId) -> EditorReply {
        if id == CommandId::EditorDone {
            self.send(EditorChange::Done);
            return EditorReply::Nothing;
        }
        if matches!(id, CommandId::EditorUndo | CommandId::EditorRedo) {
            if self.owner == UndoOwner::Platform {
                return if id == CommandId::EditorUndo {
                    EditorReply::SystemUndo
                } else {
                    EditorReply::SystemRedo
                };
            }
            let mut inner = self.lock();
            let plan = Self::revert(&mut inner, id == CommandId::EditorUndo);
            drop(inner);
            return plan.map_or(EditorReply::Nothing, |plan| EditorReply::Apply { plan });
        }
        let Some(command) = Self::edit_command(id).filter(|_| self.markdown) else {
            return EditorReply::Nothing;
        };
        let mut inner = self.lock();
        let plan = Self::selection_bytes(&inner)
            .and_then(|selection| core_edit::command(&inner.text, selection, command))
            .and_then(|plan| Self::hand_out(&mut inner, &plan, false));
        drop(inner);
        plan.map_or(EditorReply::Nothing, |plan| EditorReply::Apply { plan })
    }

    /// A suggestion chip of `KeyboardBarView`: `[[target]]` replaces the wiki link being typed at
    /// the caret. `None` when no wiki link is being typed there any more.
    pub fn accept_suggestion(&self, target: &str) -> Option<EditPlan> {
        let mut inner = self.lock();
        let link = Self::selection_bytes(&inner)
            .filter(Range::is_empty)
            .and_then(|caret| wikilink::wiki_link_at(&inner.text, caret.start))?;
        let plan = Self::hand_out(&mut inner, &wikilink::accept(&link, target), false);
        drop(inner);
        plan
    }

    /// Return, when the widget is about to insert a line break at a caret: the list rules
    /// (continue the item, step out of an empty nested one, end the list). `None` lets the widget
    /// insert its plain line break, and always while an input method composes.
    pub fn plan_return(&self) -> Option<EditPlan> {
        let mut inner = self.lock();
        if inner.composing || !self.markdown {
            return None;
        }
        let plan = Self::selection_bytes(&inner)
            .and_then(|selection| core_edit::plan_return(&inner.text, selection))
            .and_then(|plan| Self::hand_out(&mut inner, &plan, false));
        drop(inner);
        plan
    }

    /// The syntax tint of `text` (`editor::styles`): style runs in UTF-16, in order, plain text left
    /// out. Pure: it reads nothing of the session, so a shell calls it off the UI thread, for the
    /// text it is about to draw, and keeps the runs with that text.
    #[must_use]
    pub fn styles(&self, text: &str) -> Vec<super::EditorStyle> {
        if self.markdown {
            super::styles::styles(text)
        } else {
            Vec::new()
        }
    }
}

impl EditorSession {
    /// How many steps the core's undo stack holds (0 where the platform owns the history).
    #[must_use]
    pub fn undo_depth(&self) -> usize {
        self.lock().undo.depth()
    }
}
