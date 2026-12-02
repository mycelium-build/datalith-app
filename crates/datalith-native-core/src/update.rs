//! The core as one pure function: `update(state, event, out)` (architecture §2.2).
//!
//! No IO, no clock, no threads: the runtime ([`crate::runtime`]) or the [`crate::testing::TestShell`]
//! executes the jobs and timers it asks for, and feeds their results back as events.

use std::time::Duration;

use crate::catalog::Capabilities;
use crate::prefs::Prefs;
use crate::view::{
    Action, AppConfig, Effect, LifecycleView, PrefsStatus, ShellView, ThemeView, Update,
};

/// How long preference changes wait before they are written, so a burst is one write.
pub const PREFS_DEBOUNCE: Duration = Duration::from_millis(500);

/// Everything the core owns. Only the core thread touches it.
#[derive(Clone, Debug)]
pub struct State {
    pub config: AppConfig,
    /// `None` until `prefs.json` was read at start.
    pub prefs: Option<Prefs>,
    /// Preferences changed since the last write was queued.
    pub prefs_dirty: bool,
    /// `prefs.json` exists but could not be read: it is never written this session.
    pub prefs_unreadable: Option<String>,
    /// The last error writing `prefs.json`, until a write succeeds.
    pub prefs_error: Option<String>,
    /// Where reading `prefs.json` at start stands.
    pub prefs_load: PrefsLoad,
    /// `SavePrefs` jobs queued whose results have not come back.
    pub prefs_saving: u32,
    /// `AppPaused` handled so far; `lifecycle.pauses_settled` catches up once the writes are done.
    pub pauses: u64,
    /// The app object is going away: everything that becomes dirty is written at once.
    pub stopping: bool,
    /// What the platform gives (§12.6): the only form in which the core knows the platform.
    pub capabilities: Capabilities,
    /// The parity walk state last shown, by its key.
    #[cfg(feature = "parity-walk")]
    pub walk_step: Option<&'static str>,
    pub shell: ShellView,
    pub theme: ThemeView,
    pub lifecycle: LifecycleView,
}

impl State {
    #[must_use]
    pub fn new(config: AppConfig) -> Self {
        let shell = ShellView {
            layout: config.layout,
            loading: true,
        };
        let theme = ThemeView {
            dark: config.system_dark,
        };
        Self {
            capabilities: Capabilities::of(&config),
            #[cfg(feature = "parity-walk")]
            walk_step: None,
            config,
            prefs: None,
            prefs_dirty: false,
            prefs_unreadable: None,
            prefs_error: None,
            prefs_load: PrefsLoad::NotStarted,
            prefs_saving: 0,
            pauses: 0,
            stopping: false,
            shell,
            theme,
            lifecycle: LifecycleView::default(),
        }
    }

    /// Every slice, as `App::snapshot` returns it.
    #[must_use]
    pub fn snapshot(&self) -> Update {
        Update {
            shell: Some(self.shell.clone()),
            theme: Some(self.theme.clone()),
            lifecycle: Some(self.lifecycle.clone()),
        }
    }

    /// Whether `AppStarted` was handled.
    #[must_use]
    pub fn started(&self) -> bool {
        self.prefs_load != PrefsLoad::NotStarted
    }

    /// Whether a pause is waiting for writes to finish.
    #[must_use]
    pub const fn pause_pending(&self) -> bool {
        self.lifecycle.pauses_settled < self.pauses
    }
}

/// Reading `prefs.json`, once per process, after `AppStarted`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrefsLoad {
    NotStarted,
    /// `LoadPrefs` is queued or running.
    Loading,
    Done,
}

/// What enters the core thread's mailbox.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    Action(Action),
    Job(JobResult),
    Timer(TimerId),
    /// The app object is going away: write what is pending, and what the jobs still running make
    /// pending.
    Stopping,
}

/// Which worker runs a job (§6).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Lane {
    /// Ordered work for the vault and the preferences: FIFO.
    Serial,
    /// Latest-wins reads: a queued job of the same kind is replaced by a newer one.
    Query(QueryKind),
}

/// The kinds of latest-wins reads. S4C adds search, S3C wikilink suggestions, S6C Base queries.
#[expect(clippy::empty_enums, reason = "S3C, S4C and S6C add the first kinds")]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum QueryKind {}

/// Work for an IO lane.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Job {
    LoadPrefs,
    SavePrefs(Prefs),
}

impl Job {
    #[must_use]
    pub const fn lane(&self) -> Lane {
        match self {
            Self::LoadPrefs | Self::SavePrefs(_) => Lane::Serial,
        }
    }
}

/// What a job reports back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum JobResult {
    /// `Ok(None)`: there is no `prefs.json` yet.
    PrefsLoaded(Result<Option<Prefs>, String>),
    PrefsSaved(Result<(), String>),
}

/// The core's timers: one of each at most, re-arming replaces the deadline.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum TimerId {
    PrefsFlush,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimerOp {
    Arm { id: TimerId, after: Duration },
    Cancel { id: TimerId },
}

/// What one event asks of the runtime.
#[derive(Debug, Default)]
pub struct Outbox {
    pub effects: Vec<Effect>,
    pub jobs: Vec<Job>,
    pub timers: Vec<TimerOp>,
}

pub fn update(state: &mut State, event: Event, out: &mut Outbox) {
    match event {
        Event::Action(action) => action_event(state, &action, out),
        Event::Job(result) => job_result(state, result, out),
        Event::Timer(TimerId::PrefsFlush) => flush_prefs(state, out),
        Event::Stopping => {
            state.stopping = true;
            flush_now(state, out);
        }
    }
    settle_pause(state);
    state.lifecycle.prefs = prefs_status(state);
}

fn action_event(state: &mut State, action: &Action, out: &mut Outbox) {
    match *action {
        Action::AppStarted => {
            if !state.started() {
                state.prefs_load = PrefsLoad::Loading;
                out.jobs.push(Job::LoadPrefs);
            }
        }
        Action::AppPaused => {
            state.pauses = state.pauses.saturating_add(1);
            // While loading, the load's result flushes at once (`job_result`).
            flush_now(state, out);
        }
        Action::AppResumed => {}
        Action::LayoutChanged { class } => state.shell.layout = class,
        Action::SystemAppearanceChanged { dark } => state.theme.dark = dark,
        // Each slice gives its commands their behaviour; F5 only routes them here.
        Action::Command { .. } => {}
        #[cfg(feature = "parity-walk")]
        Action::ParityShow { ref step } => show_walk_step(state, step),
    }
}

/// Puts the core in a state of the parity walk. An unknown step changes nothing. Each slice's `C`
/// prepares its screens here on the bundled docs vault; F5 applies the layout and records the step.
#[cfg(feature = "parity-walk")]
fn show_walk_step(state: &mut State, step: &str) {
    if let Some(spec) = crate::catalog::WALK.iter().find(|spec| spec.key == step) {
        state.shell.layout = spec.layout;
        state.walk_step = Some(spec.key);
    }
}

fn job_result(state: &mut State, result: JobResult, out: &mut Outbox) {
    match result {
        JobResult::PrefsLoaded(loaded) => {
            state.prefs_load = PrefsLoad::Done;
            let mut prefs = match loaded {
                Ok(Some(prefs)) => prefs,
                Ok(None) => Prefs::new(),
                // The file stays as it is: defaults for this session, and no writes.
                Err(error) => {
                    state.prefs_unreadable = Some(error);
                    Prefs::new()
                }
            };
            prefs.launches = prefs.launches.saturating_add(1);
            state.prefs = Some(prefs);
            state.shell.loading = false;
            mark_prefs_dirty(state, out);
            if state.pause_pending() || state.stopping {
                flush_now(state, out);
            }
        }
        JobResult::PrefsSaved(saved) => {
            state.prefs_saving = state.prefs_saving.saturating_sub(1);
            match saved {
                Ok(()) => state.prefs_error = None,
                Err(error) => {
                    state.prefs_error = Some(error);
                    // Try again with the next change or pause.
                    state.prefs_dirty = true;
                }
            }
        }
    }
}

fn mark_prefs_dirty(state: &mut State, out: &mut Outbox) {
    if state.prefs_unreadable.is_some() {
        return;
    }
    state.prefs_dirty = true;
    out.timers.push(TimerOp::Arm {
        id: TimerId::PrefsFlush,
        after: PREFS_DEBOUNCE,
    });
}

/// Writes what is pending without waiting for the debounce.
fn flush_now(state: &mut State, out: &mut Outbox) {
    out.timers.push(TimerOp::Cancel {
        id: TimerId::PrefsFlush,
    });
    flush_prefs(state, out);
}

fn flush_prefs(state: &mut State, out: &mut Outbox) {
    if state.prefs_unreadable.is_some() {
        return;
    }
    if let (true, Some(prefs)) = (state.prefs_dirty, &state.prefs) {
        state.prefs_dirty = false;
        state.prefs_saving = state.prefs_saving.saturating_add(1);
        out.jobs.push(Job::SavePrefs(prefs.clone()));
    }
}

/// A pause is settled once no write it caused, and no load it waits for, is still running.
fn settle_pause(state: &mut State) {
    if state.pause_pending() && state.prefs_load != PrefsLoad::Loading && state.prefs_saving == 0 {
        state.lifecycle.pauses_settled = state.pauses;
    }
}

fn prefs_status(state: &State) -> PrefsStatus {
    match (&state.prefs_unreadable, &state.prefs_error) {
        (Some(reason), _) => PrefsStatus::Unreadable {
            reason: reason.clone(),
        },
        (None, Some(reason)) => PrefsStatus::WriteFailed {
            reason: reason.clone(),
        },
        (None, None) => PrefsStatus::Ok,
    }
}
