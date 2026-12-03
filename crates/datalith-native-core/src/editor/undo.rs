//! The core's undo stack (architecture §2.6), for the platform whose text widget loses its own
//! history ([`crate::catalog::UndoOwner::Core`]: Compose clears it on every programmatic edit).
//!
//! It is recorded from the texts the widget already reports, never from a shadow buffer: each
//! change is the one range that differs between two consecutive texts. Grouping:
//! - one step per command, per Return, per accepted suggestion and per paste;
//! - one step per typing burst. A burst ends on a line break, a caret jump or a pause of
//!   [`BURST_PAUSE`]; an input method's composition (pinyin, a swiped word, dictation) stays in
//!   the burst it started in, however it rewrites its marked text and however long it lasts.
//!
//! A new edit clears redo. The stack keeps [`UNDO_LIMIT`] steps and dies with the session.

use std::ops::Range;
use std::time::Duration;

/// The most steps the stack keeps; the oldest goes first.
pub const UNDO_LIMIT: usize = 200;

/// A pause in typing this long ends the burst.
pub const BURST_PAUSE: Duration = Duration::from_secs(1);

/// One undoable change: `removed` was replaced by `inserted` at byte `start`, which is the same
/// offset in the text before and after.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Step {
    start: usize,
    removed: String,
    inserted: String,
    /// The selection before the change and after it, in UTF-16 code units.
    before: Range<u32>,
    after: Range<u32>,
}

impl Step {
    /// Where the step's insertion ends, in the text after it.
    const fn inserted_end(&self) -> usize {
        self.start.saturating_add(self.inserted.len())
    }
}

/// How a change reached the widget.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    /// Typed, dictated or composed by the input method. `composing_before` and `composing`: an
    /// input method's marked text was there before the change and is there after it.
    Typing {
        composing_before: bool,
        composing: bool,
    },
    /// A plan the core gave (a command, Return, a suggestion): always its own step.
    Plan,
    /// A paste, a drop or an autofill, as the shell reports it: always its own step, even a
    /// single character (a longer insertion outside a composition is taken for one anyway).
    Paste,
}

/// A change to apply for Undo or Redo, in bytes of the current text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Revert {
    pub range: Range<usize>,
    pub replacement: String,
    /// The selection afterwards, UTF-16.
    pub selection: Range<u32>,
}

#[derive(Clone, Debug, Default)]
pub struct UndoStack {
    undo: Vec<Step>,
    redo: Vec<Step>,
    /// The last undo step is a typing burst still open, last extended at this time (ms).
    burst: Option<u64>,
}

/// The one range where `old` and `new` differ: the byte where it starts, and its end in each.
/// `None` when they are equal.
fn difference(old: &str, new: &str) -> Option<(usize, usize, usize)> {
    if old == new {
        return None;
    }
    let mut prefix = old
        .bytes()
        .zip(new.bytes())
        .take_while(|(a, b)| a == b)
        .count();
    while !old.is_char_boundary(prefix) || !new.is_char_boundary(prefix) {
        prefix = prefix.saturating_sub(1);
    }
    let room = old.len().min(new.len()).saturating_sub(prefix);
    let mut suffix = old
        .bytes()
        .rev()
        .zip(new.bytes().rev())
        .take(room)
        .take_while(|(a, b)| a == b)
        .count();
    while !old.is_char_boundary(old.len().saturating_sub(suffix))
        || !new.is_char_boundary(new.len().saturating_sub(suffix))
    {
        suffix = suffix.saturating_sub(1);
    }
    Some((
        prefix,
        old.len().saturating_sub(suffix),
        new.len().saturating_sub(suffix),
    ))
}

impl UndoStack {
    #[must_use]
    pub const fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    #[must_use]
    pub const fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// The next change ends the typing burst: the caret jumped, or a step was undone.
    pub const fn close_burst(&mut self) {
        self.burst = None;
    }

    /// Records the widget's change from `old` to `new`, at `now` (ms on the session's clock).
    pub fn record(
        &mut self,
        old: &str,
        new: &str,
        selection: (Range<u32>, Range<u32>),
        origin: Origin,
        now: u64,
    ) {
        let Some((start, old_end, new_end)) = difference(old, new) else {
            return;
        };
        let (Some(removed), Some(inserted)) = (old.get(start..old_end), new.get(start..new_end))
        else {
            return;
        };
        let (before, after) = selection;
        let step = Step {
            start,
            removed: removed.to_owned(),
            inserted: inserted.to_owned(),
            before,
            after,
        };
        self.redo.clear();
        let (alone, ends_burst) = match origin {
            Origin::Plan | Origin::Paste => (true, true),
            Origin::Typing {
                composing_before,
                composing,
            } => {
                let line_break = step.inserted.contains('\n');
                // Text that arrives at once, outside a composition: a paste.
                let paste = !composing_before && !composing && step.inserted.chars().count() > 1;
                (line_break || paste, line_break || paste)
            }
        };
        // A composition joins the step it started in however long the user takes to choose its
        // candidate: from its first marked text to its commit, it is one step.
        let composition = matches!(
            origin,
            Origin::Typing {
                composing_before: true,
                ..
            }
        );
        let recent = composition
            || self.burst.is_some_and(|last| {
                now.saturating_sub(last)
                    < u64::try_from(BURST_PAUSE.as_millis()).unwrap_or(u64::MAX)
            });
        if !alone && recent && self.extend(&step) {
            self.burst = Some(now);
            // A burst that undid itself (a letter, then backspace) is no step.
            if self
                .undo
                .last()
                .is_some_and(|last| last.removed == last.inserted)
            {
                self.undo.pop();
                self.burst = None;
            }
            return;
        }
        self.undo.push(step);
        if self.undo.len() > UNDO_LIMIT {
            self.undo.remove(0);
        }
        self.burst = (!ends_burst).then_some(now);
    }

    /// Merges `change` into the open burst when it touches the burst's text. False otherwise.
    fn extend(&mut self, change: &Step) -> bool {
        let Some(burst) = self.undo.last_mut() else {
            return false;
        };
        let end = burst.inserted_end();
        let change_end = change.start.saturating_add(change.removed.len());
        if change.start > end || change_end < burst.start {
            return false;
        }
        // What the change removed outside the burst's own text was original text: it joins
        // what the burst removed.
        let mut removed = String::new();
        if change.start < burst.start {
            let Some(head) = change
                .removed
                .get(..burst.start.saturating_sub(change.start))
            else {
                return false;
            };
            removed.push_str(head);
        }
        removed.push_str(&burst.removed);
        if change_end > end {
            let Some(tail) = change
                .removed
                .get(end.saturating_sub(change.start).min(change.removed.len())..)
            else {
                return false;
            };
            removed.push_str(tail);
        }
        let low = change.start.max(burst.start).saturating_sub(burst.start);
        let high = change_end.min(end).saturating_sub(burst.start);
        let (Some(head), Some(tail)) = (burst.inserted.get(..low), burst.inserted.get(high..))
        else {
            return false;
        };
        burst.inserted = format!("{head}{}{tail}", change.inserted);
        burst.removed = removed;
        burst.start = burst.start.min(change.start);
        burst.after = change.after.clone();
        true
    }

    /// The change that undoes the last step of `text`, moved to redo. `None` when there is
    /// nothing to undo, or the text no longer holds what the step inserted (the stack is cleared).
    pub fn undo(&mut self, text: &str) -> Option<Revert> {
        self.burst = None;
        let step = self.undo.pop()?;
        let range = step.start..step.inserted_end();
        if text.get(range.clone()) != Some(step.inserted.as_str()) {
            *self = Self::default();
            return None;
        }
        let revert = Revert {
            range,
            replacement: step.removed.clone(),
            selection: step.before.clone(),
        };
        self.redo.push(step);
        Some(revert)
    }

    /// The change that redoes the last undone step of `text`, moved back to undo.
    pub fn redo(&mut self, text: &str) -> Option<Revert> {
        self.burst = None;
        let step = self.redo.pop()?;
        let range = step.start..step.start.saturating_add(step.removed.len());
        if text.get(range.clone()) != Some(step.removed.as_str()) {
            *self = Self::default();
            return None;
        }
        let revert = Revert {
            range,
            replacement: step.inserted.clone(),
            selection: step.after.clone(),
        };
        self.undo.push(step);
        Some(revert)
    }

    /// How many steps Undo can take.
    #[must_use]
    pub const fn depth(&self) -> usize {
        self.undo.len()
    }
}
