//! A fake shell for host tests (architecture §2.2).
//!
//! The same `Core` the runtime drives, with jobs run inline (or held until the test completes
//! them), a virtual clock for the timers, and every update and effect recorded.

use std::collections::{BTreeMap, VecDeque};
use std::time::Duration;

use std::sync::Arc;

use crate::core::{Core, JobContext};
use crate::platform::{Platform, PlatformError, VaultAccess};
use crate::update::{Event, Job, Outbox, State, TimerId, TimerOp};
use crate::view::{Action, AppConfig, Effect, Update};

/// A host whose grants are folder paths, as iOS resolves a bookmark. It records the grants it
/// resolves and releases.
#[derive(Debug, Default)]
pub struct FolderPlatform {
    pub log: std::sync::Mutex<Vec<String>>,
}

impl Platform for FolderPlatform {
    fn resolve_vault(&self, grant: String) -> Result<VaultAccess, PlatformError> {
        if let Ok(mut log) = self.log.lock() {
            log.push(format!("resolve {grant}"));
        }
        if std::path::Path::new(&grant).is_dir() {
            Ok(VaultAccess::Folder { path: grant })
        } else {
            Err(PlatformError::Failed {
                reason: format!("{grant} is gone"),
            })
        }
    }
    fn release_vault(&self, grant: String) {
        if let Ok(mut log) = self.log.lock() {
            log.push(format!("release {grant}"));
        }
    }
    fn today(&self) -> String {
        "2026-12-02".to_owned()
    }
}

pub struct TestShell {
    core: Core,
    context: JobContext,
    /// The virtual clock, from the shell's creation.
    now: Duration,
    timers: BTreeMap<TimerId, Duration>,
    /// Hold jobs in `pending` instead of running them inline.
    defer_jobs: bool,
    pending: VecDeque<Job>,
    /// Every update delivered, in order.
    pub updates: Vec<Update>,
    /// Every effect delivered, in order.
    pub effects: Vec<Effect>,
    /// Every job the core asked for, in order.
    pub jobs: Vec<Job>,
    pub platform: Arc<FolderPlatform>,
}

impl Drop for TestShell {
    /// Lets the open catalog finish its first sync, so no background indexing of one test runs
    /// into the next.
    fn drop(&mut self) {
        if let Some(session) = self
            .context
            .session
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_ref()
        {
            let _ = session.catalog().await_initial_sync();
        }
    }
}

impl TestShell {
    #[must_use]
    pub fn new(config: AppConfig) -> Self {
        let platform = Arc::new(FolderPlatform::default());
        let host: Arc<dyn Platform> = platform.clone();
        let context = JobContext::new(&config, Some(host));
        Self {
            jobs: Vec::new(),
            platform,
            core: Core::new(config),
            context,
            now: Duration::ZERO,
            timers: BTreeMap::new(),
            defer_jobs: false,
            pending: VecDeque::new(),
            updates: Vec::new(),
            effects: Vec::new(),
        }
    }

    /// Holds every job from now on until [`Self::complete_job`] or [`Self::take_job`], as a slow
    /// lane would, so a test can interleave actions with running jobs.
    #[must_use]
    pub const fn deferring_jobs(mut self) -> Self {
        self.defer_jobs = true;
        self
    }

    /// Dispatches an action and runs every job it causes, then delivers the update.
    pub fn dispatch(&mut self, action: Action) {
        self.send(Event::Action(action));
    }

    /// Sends any event, as the mailbox would.
    pub fn send(&mut self, event: Event) {
        self.handle(event);
        self.deliver();
    }

    /// The jobs held so far, oldest first.
    #[must_use]
    pub const fn pending_jobs(&self) -> &VecDeque<Job> {
        &self.pending
    }

    /// Runs the oldest held job and feeds its result back. False when none was held.
    pub fn complete_job(&mut self) -> bool {
        let Some(job) = self.pending.pop_front() else {
            return false;
        };
        let result = self.context.run(job);
        self.send(Event::Job(result));
        true
    }

    /// Runs the held jobs, and those they cause, until none is left.
    pub fn complete_jobs(&mut self) {
        while self.complete_job() {}
    }

    /// Removes the oldest held job without running it: the test sends a result of its choice.
    pub fn take_job(&mut self) -> Option<Job> {
        self.pending.pop_front()
    }

    /// Moves the virtual clock forward and fires the timers that fall due, in deadline order.
    pub fn advance(&mut self, by: Duration) {
        let until = self.now.saturating_add(by);
        while let Some((id, deadline)) = self
            .timers
            .iter()
            .filter(|(_, deadline)| **deadline <= until)
            .min_by_key(|(_, deadline)| **deadline)
            .map(|(id, deadline)| (*id, *deadline))
        {
            self.timers.remove(&id);
            self.now = deadline;
            self.handle(Event::Timer(id));
            self.deliver();
        }
        self.now = until;
    }

    /// The armed timers and their deadlines on the virtual clock.
    #[must_use]
    pub const fn timers(&self) -> &BTreeMap<TimerId, Duration> {
        &self.timers
    }

    #[must_use]
    pub const fn now(&self) -> Duration {
        self.now
    }

    #[must_use]
    pub const fn state(&self) -> &State {
        self.core.state()
    }

    /// The job context: the session the lanes hold.
    #[must_use]
    pub const fn context(&self) -> &JobContext {
        &self.context
    }

    /// Every slice, as a shell holds it after the updates delivered so far.
    #[must_use]
    pub fn snapshot(&self) -> Update {
        self.core.snapshot()
    }

    fn handle(&mut self, event: Event) {
        let Outbox {
            effects,
            jobs,
            timers,
        } = self.core.handle(event);
        self.effects.extend(effects);
        for op in timers {
            match op {
                TimerOp::Arm { id, after } => {
                    self.timers.insert(id, self.now.saturating_add(after));
                }
                TimerOp::Cancel { id } => {
                    self.timers.remove(&id);
                }
            }
        }
        for job in jobs {
            self.jobs.push(job.clone());
            if self.defer_jobs {
                self.pending.push_back(job);
            } else {
                let result = self.context.run(job);
                self.handle(Event::Job(result));
            }
        }
    }

    fn deliver(&mut self) {
        if let Some(update) = self.core.take_update() {
            self.updates.push(update);
        }
    }
}
