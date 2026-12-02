//! The core as one pure function: `update(state, event, out)` (architecture §2.2).
//!
//! No IO, no clock, no threads: the runtime ([`crate::runtime`]) or the [`crate::testing::TestShell`]
//! executes the jobs and timers it asks for, and feeds their results back as events.

use std::time::Duration;

use crate::prefs::Prefs;
use crate::view::{Action, AppConfig, Effect, Route, ShellView, ThemeView, Update};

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
    /// The last error reading or writing `prefs.json`, kept for diagnostics.
    pub prefs_error: Option<String>,
    pub started: bool,
    pub shell: ShellView,
    pub theme: ThemeView,
}

impl State {
    #[must_use]
    pub fn new(config: AppConfig) -> Self {
        let shell = ShellView {
            route: Route::default(),
            layout: config.layout,
            loading: true,
        };
        let theme = ThemeView {
            dark: config.system_dark,
        };
        Self {
            config,
            prefs: None,
            prefs_dirty: false,
            prefs_error: None,
            started: false,
            shell,
            theme,
        }
    }

    /// Every slice, as `App::snapshot` returns it.
    #[must_use]
    pub fn snapshot(&self) -> Update {
        Update {
            shell: Some(self.shell.clone()),
            theme: Some(self.theme.clone()),
        }
    }
}

/// What enters the core thread's mailbox.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    Action(Action),
    Job(JobResult),
    Timer(TimerId),
    /// The app object is going away: write what is pending.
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
    PrefsLoaded(Result<Prefs, String>),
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
            out.timers.push(TimerOp::Cancel {
                id: TimerId::PrefsFlush,
            });
            flush_prefs(state, out);
        }
    }
}

fn action_event(state: &mut State, action: &Action, out: &mut Outbox) {
    match *action {
        Action::AppStarted => {
            if !state.started {
                state.started = true;
                out.jobs.push(Job::LoadPrefs);
            }
        }
        Action::AppPaused => {
            out.timers.push(TimerOp::Cancel {
                id: TimerId::PrefsFlush,
            });
            flush_prefs(state, out);
        }
        Action::AppResumed => {}
        Action::LayoutChanged { class } => state.shell.layout = class,
        Action::SystemAppearanceChanged { dark } => state.theme.dark = dark,
    }
}

fn job_result(state: &mut State, result: JobResult, out: &mut Outbox) {
    match result {
        JobResult::PrefsLoaded(loaded) => {
            // An unreadable file starts over; the next write replaces it.
            let mut prefs = loaded.unwrap_or_else(|error| {
                state.prefs_error = Some(error);
                Prefs::new()
            });
            prefs.launches = prefs.launches.saturating_add(1);
            state.prefs = Some(prefs);
            state.shell.loading = false;
            mark_prefs_dirty(state, out);
        }
        JobResult::PrefsSaved(Ok(())) => state.prefs_error = None,
        JobResult::PrefsSaved(Err(error)) => {
            state.prefs_error = Some(error);
            // Try again with the next change or pause.
            state.prefs_dirty = true;
        }
    }
}

fn mark_prefs_dirty(state: &mut State, out: &mut Outbox) {
    state.prefs_dirty = true;
    out.timers.push(TimerOp::Arm {
        id: TimerId::PrefsFlush,
        after: PREFS_DEBOUNCE,
    });
}

fn flush_prefs(state: &mut State, out: &mut Outbox) {
    if let (true, Some(prefs)) = (state.prefs_dirty, &state.prefs) {
        state.prefs_dirty = false;
        out.jobs.push(Job::SavePrefs(prefs.clone()));
    }
}
