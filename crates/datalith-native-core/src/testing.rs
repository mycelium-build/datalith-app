//! A fake shell for host tests (architecture §2.2): the same `Core` the runtime drives, with jobs
//! run inline, a virtual clock for the timers, and every update and effect recorded.

use std::collections::BTreeMap;
use std::time::Duration;

use crate::core::{Core, JobContext};
use crate::update::{Event, Outbox, State, TimerId, TimerOp};
use crate::view::{Action, AppConfig, Effect, Update};

pub struct TestShell {
    core: Core,
    context: JobContext,
    /// The virtual clock, from the shell's creation.
    now: Duration,
    timers: BTreeMap<TimerId, Duration>,
    /// Every update delivered, in order.
    pub updates: Vec<Update>,
    /// Every effect delivered, in order.
    pub effects: Vec<Effect>,
}

impl TestShell {
    #[must_use]
    pub fn new(config: AppConfig) -> Self {
        let context = JobContext::new(&config);
        Self {
            core: Core::new(config),
            context,
            now: Duration::ZERO,
            timers: BTreeMap::new(),
            updates: Vec::new(),
            effects: Vec::new(),
        }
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
            let result = self.context.run(job);
            self.handle(Event::Job(result));
        }
    }

    fn deliver(&mut self) {
        if let Some(update) = self.core.take_update() {
            self.updates.push(update);
        }
    }
}
