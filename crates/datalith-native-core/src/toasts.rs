//! Toasts (§2.5, §2.6, §11).
//!
//! A stack of up to 3, newest last. A toast lasts 5 s, or 8 s when it has an action or reports an
//! error, on the core's clock. A delete's toast holds the undo token:
//! its action restores the item, and its end (expiry, a swipe, a fourth toast, another vault)
//! drops the token.

use std::time::Duration;

use crate::IconId;
use crate::strings::{self, TextId};
use crate::update::{Job, Outbox, State, TimerId, TimerOp};
use crate::vault::FileOp;
use crate::view::{Effect, Toast, ToastKind};

/// At most this many toasts show at once; a new one ends the oldest.
pub const MAX_TOASTS: usize = 3;
/// How long a toast without an action lasts.
pub const TOAST_TIMED: Duration = Duration::from_secs(5);
/// How long a toast with an action, or an error, lasts.
pub const TOAST_ACTION: Duration = Duration::from_secs(8);

/// What a toast's Undo restores.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UndoRef {
    pub session: u64,
    pub token: u64,
    pub path: String,
    /// The item was the current file (or held it): Undo makes it current again.
    pub reopen: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToastEntry {
    pub id: u64,
    pub kind: ToastKind,
    pub icon: IconId,
    pub text: String,
    pub undo: Option<UndoRef>,
    /// Accessibility focus is on it: its timer waits.
    pub held: bool,
}

impl ToastEntry {
    #[must_use]
    pub const fn duration(&self) -> Duration {
        if self.undo.is_some() || matches!(self.kind, ToastKind::Error) {
            TOAST_ACTION
        } else {
            TOAST_TIMED
        }
    }

    #[must_use]
    pub fn view(&self, locale: &str) -> Toast {
        Toast {
            id: self.id,
            kind: self.kind,
            icon: self.icon,
            text: self.text.clone(),
            action: self
                .undo
                .as_ref()
                .map(|_| strings::text(TextId::ToastUndo, locale).to_owned()),
        }
    }
}

/// Shows a toast, ending the oldest when 3 already show, and announces it.
pub fn push(
    state: &mut State,
    kind: ToastKind,
    icon: IconId,
    text: String,
    undo: Option<UndoRef>,
    out: &mut Outbox,
) {
    while state.toasts.len() >= MAX_TOASTS {
        let oldest = state.toasts.first().map(|toast| toast.id);
        if let Some(id) = oldest {
            end(state, id, out);
        }
    }
    state.next_toast = state.next_toast.saturating_add(1);
    let toast = ToastEntry {
        id: state.next_toast,
        kind,
        icon,
        text,
        undo,
        held: false,
    };
    out.timers.push(TimerOp::Arm {
        id: TimerId::Toast(toast.id),
        after: toast.duration(),
    });
    out.effects.push(Effect::Announce {
        text: toast.text.clone(),
    });
    state.toasts.push(toast);
}

/// Removes a toast without running its action: its undo token is dropped.
pub fn end(state: &mut State, id: u64, out: &mut Outbox) {
    if let Some(toast) = take(state, id, out)
        && let Some(undo) = toast.undo
    {
        out.jobs.push(Job::ForgetUndo { token: undo.token });
    }
}

/// Ends every toast that holds an undo token: the vault it applies to is going away.
pub fn end_undoable(state: &mut State, out: &mut Outbox) {
    let ids: Vec<u64> = state
        .toasts
        .iter()
        .filter(|toast| toast.undo.is_some())
        .map(|toast| toast.id)
        .collect();
    for id in ids {
        end(state, id, out);
    }
}

/// The toast's action: Undo restores the deleted item.
pub fn act(state: &mut State, id: u64, out: &mut Outbox) {
    let has_undo = state
        .toasts
        .iter()
        .any(|toast| toast.id == id && toast.undo.is_some());
    if !has_undo {
        return;
    }
    let Some(undo) = take(state, id, out).and_then(|toast| toast.undo) else {
        return;
    };
    let session = state.vault.as_ref().map(|vault| vault.session);
    if session == Some(undo.session) {
        out.jobs.push(Job::File {
            session: undo.session,
            op: FileOp::Restore {
                token: undo.token,
                path: undo.path,
                reopen: undo.reopen,
            },
        });
    } else {
        out.jobs.push(Job::ForgetUndo { token: undo.token });
    }
}

/// Holding a toast stops its clock; letting go gives it its whole duration again.
pub fn hold(state: &mut State, id: u64, held: bool, out: &mut Outbox) {
    let Some(toast) = state.toasts.iter_mut().find(|toast| toast.id == id) else {
        return;
    };
    if toast.held == held {
        return;
    }
    toast.held = held;
    out.timers.push(if held {
        TimerOp::Cancel {
            id: TimerId::Toast(id),
        }
    } else {
        TimerOp::Arm {
            id: TimerId::Toast(id),
            after: toast.duration(),
        }
    });
}

fn take(state: &mut State, id: u64, out: &mut Outbox) -> Option<ToastEntry> {
    let index = state.toasts.iter().position(|toast| toast.id == id)?;
    out.timers.push(TimerOp::Cancel {
        id: TimerId::Toast(id),
    });
    Some(state.toasts.remove(index))
}
