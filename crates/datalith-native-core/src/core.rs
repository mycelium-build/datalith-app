//! The state, the pure `update` and the slices last delivered: what the runtime and the
//! `TestShell` share, so both deliver exactly the same updates.

use std::path::PathBuf;

use crate::prefs;
use crate::update::{Event, Job, JobResult, Outbox, State, update};
use crate::view::{AppConfig, Update};

pub struct Core {
    state: State,
    /// What the shell holds: the slices of every update delivered so far.
    delivered: Update,
}

impl Core {
    #[must_use]
    pub fn new(config: AppConfig) -> Self {
        let state = State::new(config);
        let delivered = state.snapshot();
        Self { state, delivered }
    }

    #[must_use]
    pub const fn state(&self) -> &State {
        &self.state
    }

    pub fn handle(&mut self, event: Event) -> Outbox {
        let mut out = Outbox::default();
        update(&mut self.state, event, &mut out);
        out
    }

    /// The slices that changed since the last call, or `None` when none did.
    pub fn take_update(&mut self) -> Option<Update> {
        let current = self.state.snapshot();
        let mut changed = Update::default();
        if current.shell != self.delivered.shell {
            changed.shell.clone_from(&current.shell);
        }
        if current.theme != self.delivered.theme {
            changed.theme.clone_from(&current.theme);
        }
        self.delivered = current;
        (!changed.is_empty()).then_some(changed)
    }

    /// Every slice, as the shell last received it.
    #[must_use]
    pub fn snapshot(&self) -> Update {
        self.delivered.clone()
    }
}

/// What a job needs to run: owned by the lanes, never by `update`.
#[derive(Clone, Debug)]
pub struct JobContext {
    pub data_dir: PathBuf,
}

impl JobContext {
    #[must_use]
    pub fn new(config: &AppConfig) -> Self {
        Self {
            data_dir: PathBuf::from(&config.data_dir),
        }
    }

    #[must_use]
    pub fn run(&self, job: Job) -> JobResult {
        match job {
            Job::LoadPrefs => JobResult::PrefsLoaded(prefs::load(&self.data_dir)),
            Job::SavePrefs(prefs) => JobResult::PrefsSaved(prefs::save(&self.data_dir, &prefs)),
        }
    }
}
