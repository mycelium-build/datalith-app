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
    /// The current file when the item was deleted, the item or one inside it: Undo makes it
    /// current again.
    pub current: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToastEntry {
    pub id: u64,
    pub kind: ToastKind,
    pub icon: IconId,
    pub text: String,
    pub undo: Option<UndoRef>,
    /// A deleted task's Undo.
    pub todo: Option<crate::todo::TodoUndo>,
    /// The label of a legacy screen's action (the strangler bridge, `App::legacy_toast`): the shell
    /// runs it on `ToastAction`, the core only ends the toast. Gone in X1.
    pub action: Option<String>,
    /// The vault session a legacy screen's toast acts on: it ends when that vault goes, as a
    /// delete's Undo does, and never shows over another vault.
    pub session: Option<u64>,
    /// An action that asks the shell for something (Open folder… on a link's toast), and its
    /// label.
    pub effect: Option<(TextId, Effect)>,
    /// Accessibility focus is on it: its timer waits.
    pub held: bool,
}

impl ToastEntry {
    const fn new(id: u64, kind: ToastKind, icon: IconId, text: String) -> Self {
        Self {
            id,
            kind,
            icon,
            text,
            undo: None,
            todo: None,
            action: None,
            session: None,
            effect: None,
            held: false,
        }
    }

    #[must_use]
    pub const fn duration(&self) -> Duration {
        if self.undo.is_some()
            || self.todo.is_some()
            || self.action.is_some()
            || self.effect.is_some()
            || matches!(self.kind, ToastKind::Error)
        {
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
            action: match (self.undo.is_some() || self.todo.is_some(), &self.effect) {
                (true, _) => Some(strings::text(TextId::ToastUndo, locale).to_owned()),
                (false, Some((label, _))) => Some(strings::text(*label, locale).to_owned()),
                (false, None) => self.action.clone(),
            },
        }
    }
}

/// The next id of the core's own toasts.
const fn next_id(state: &mut State) -> u64 {
    state.next_toast = state.next_toast.saturating_add(1);
    state.next_toast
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
    let toast = ToastEntry {
        undo,
        ..ToastEntry::new(next_id(state), kind, icon, text)
    };
    show(state, toast, out);
}

/// Shows a deleted task's toast, whose Undo restores it.
pub fn push_todo(state: &mut State, text: String, undo: crate::todo::TodoUndo, out: &mut Outbox) {
    let toast = ToastEntry {
        todo: Some(undo),
        ..ToastEntry::new(next_id(state), ToastKind::Info, IconId::Trash, text)
    };
    show(state, toast, out);
}

/// Shows a toast whose action, labelled `label`, asks the shell for `effect`.
pub fn push_effect(
    state: &mut State,
    text: String,
    label: TextId,
    effect: Effect,
    out: &mut Outbox,
) {
    let toast = ToastEntry {
        effect: Some((label, effect)),
        ..ToastEntry::new(
            next_id(state),
            ToastKind::Error,
            IconId::TriangleAlert,
            text,
        )
    };
    show(state, toast, out);
}

/// A legacy screen's toast (the strangler bridge, until X1).
///
/// The same stack, clock and announcement as the core's own. `id` was handed out by
/// `App::legacy_toast`, from a range the core's own ids never reach; its icon follows its kind.
/// A toast bound to a vault `session` that is not the open one any more is dropped: its action
/// would act on another vault.
pub fn push_legacy(
    state: &mut State,
    id: u64,
    kind: ToastKind,
    text: String,
    action: Option<String>,
    session: Option<u64>,
    out: &mut Outbox,
) {
    if session.is_some() && crate::files::ready(state).map(|vault| vault.session) != session {
        return;
    }
    let icon = match kind {
        ToastKind::Info => IconId::Note,
        ToastKind::Success => IconId::Check,
        ToastKind::Warning | ToastKind::Error => IconId::TriangleAlert,
    };
    let toast = ToastEntry {
        action,
        session,
        ..ToastEntry::new(id, kind, icon, text)
    };
    show(state, toast, out);
}

/// Ends the oldest toasts while 3 show, then arms the new one's clock, announces it and stacks it.
fn show(state: &mut State, toast: ToastEntry, out: &mut Outbox) {
    while state.toasts.len() >= MAX_TOASTS {
        let oldest = state.toasts.first().map(|toast| toast.id);
        if let Some(oldest) = oldest {
            end(state, oldest, out);
        }
    }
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

/// Ends every toast whose action acts on the open vault (a delete's Undo, a legacy screen's action
/// bound to its session): that vault is going away.
pub fn end_undoable(state: &mut State, out: &mut Outbox) {
    let ids: Vec<u64> = state
        .toasts
        .iter()
        .filter(|toast| toast.undo.is_some() || toast.todo.is_some() || toast.session.is_some())
        .map(|toast| toast.id)
        .collect();
    for id in ids {
        end(state, id, out);
    }
}

/// The toast's action: Undo restores the deleted item, an effect goes to the shell. A legacy
/// screen's action is the shell's to run; the core ends its toast.
pub fn act(state: &mut State, id: u64, out: &mut Outbox) {
    let Some(toast) = state.toasts.iter().find(|toast| toast.id == id) else {
        return;
    };
    if toast.undo.is_none()
        && toast.todo.is_none()
        && toast.effect.is_none()
        && toast.action.is_none()
    {
        return;
    }
    let Some(toast) = take(state, id, out) else {
        return;
    };
    if let Some((_, effect)) = toast.effect {
        // What it asks for (the folder picker) presents over the content: an open sheet goes
        // first, as Open folder… in the vault switcher does.
        state.sheet = None;
        out.effects.push(effect);
        return;
    }
    if let Some(undo) = toast.todo {
        crate::todo::undo(state, undo, out);
        return;
    }
    let Some(undo) = toast.undo else {
        return;
    };
    let session = state.vault.as_ref().map(|vault| vault.session);
    if session == Some(undo.session) {
        let op = FileOp::Restore {
            token: undo.token,
            path: undo.path,
            current: undo.current,
        };
        crate::files::file_job(state, undo.session, op, out);
    } else {
        out.jobs.push(Job::ForgetUndo { token: undo.token });
    }
}

/// Holding a toast pauses its clock; letting go resumes it with the time it had left.
pub fn hold(state: &mut State, id: u64, held: bool, out: &mut Outbox) {
    let Some(toast) = state.toasts.iter_mut().find(|toast| toast.id == id) else {
        return;
    };
    if toast.held == held {
        return;
    }
    toast.held = held;
    let id = TimerId::Toast(id);
    out.timers.push(if held {
        TimerOp::Pause { id }
    } else {
        TimerOp::Resume { id }
    });
}

fn take(state: &mut State, id: u64, out: &mut Outbox) -> Option<ToastEntry> {
    let index = state.toasts.iter().position(|toast| toast.id == id)?;
    out.timers.push(TimerOp::Cancel {
        id: TimerId::Toast(id),
    });
    Some(state.toasts.remove(index))
}
