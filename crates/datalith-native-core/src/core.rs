//! The state, the pure `update` and the slices last delivered: what the runtime and the
//! `TestShell` share, so both deliver exactly the same updates.

use std::path::PathBuf;
use std::sync::{Arc, PoisonError};

use crate::platform::Platform;
use crate::prefs;
use crate::update::{Event, Job, JobResult, Outbox, State, update};
use crate::vault::{self, Opened, SessionSlot, UndoStore, VaultRef};
use crate::view::{AppConfig, Update};

pub struct Core {
    state: State,
    /// What the shell holds: the slices of every update delivered so far, or the initial state
    /// before the first one.
    delivered: Update,
    /// Whether the first, full update went out.
    introduced: bool,
}

impl Core {
    #[must_use]
    pub fn new(config: AppConfig) -> Self {
        let state = State::new(config);
        let delivered = state.snapshot();
        Self {
            state,
            delivered,
            introduced: false,
        }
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

    /// The slices that changed since the last call, or `None` when none did. Nothing goes out
    /// before `AppStarted`; the first update after it carries every slice, so a shell can build
    /// its store from the sink alone.
    pub fn take_update(&mut self) -> Option<Update> {
        if !self.state.started() {
            return None;
        }
        let current = self.state.snapshot();
        if !self.introduced {
            self.introduced = true;
            self.delivered.clone_from(&current);
            return Some(current);
        }
        let mut changed = Update::default();
        if current.shell != self.delivered.shell {
            changed.shell.clone_from(&current.shell);
        }
        if current.sidebar != self.delivered.sidebar {
            changed.sidebar.clone_from(&current.sidebar);
        }
        if current.theme != self.delivered.theme {
            changed.theme.clone_from(&current.theme);
        }
        if current.lifecycle != self.delivered.lifecycle {
            changed.lifecycle.clone_from(&current.lifecycle);
        }
        self.delivered = current;
        (!changed.is_empty()).then_some(changed)
    }

    /// Every slice, as the shell last received it (the initial state before `AppStarted`).
    #[must_use]
    pub fn snapshot(&self) -> Update {
        self.delivered.clone()
    }
}

/// Sends an event into the core thread's mailbox, from any thread (catalog watchers).
pub type Notify = Arc<dyn Fn(Event) + Send + Sync>;

/// What a job needs to run: owned by the lanes, never by `update`.
#[derive(Clone)]
pub struct JobContext {
    pub data_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub host: Option<Arc<dyn Platform>>,
    /// The open vault session, shared with the `App` for the legacy bridge.
    pub session: SessionSlot,
    pub undo: Arc<UndoStore>,
    /// Where catalog events go; `None` in the `TestShell`, which reads the tree after each write.
    pub notify: Option<Notify>,
}

impl std::fmt::Debug for JobContext {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("JobContext")
            .field("data_dir", &self.data_dir)
            .field("cache_dir", &self.cache_dir)
            .finish_non_exhaustive()
    }
}

impl JobContext {
    #[must_use]
    pub fn new(config: &AppConfig, platform: Option<Arc<dyn Platform>>) -> Self {
        let cache_dir = PathBuf::from(&config.cache_dir);
        vault::init_environment(&cache_dir);
        Self {
            data_dir: PathBuf::from(&config.data_dir),
            cache_dir,
            host: platform,
            session: SessionSlot::default(),
            undo: Arc::default(),
            notify: None,
        }
    }

    #[must_use]
    pub fn run(&self, job: Job) -> JobResult {
        match job {
            Job::LoadPrefs => JobResult::PrefsLoaded(prefs::load(&self.data_dir)),
            Job::SavePrefs(prefs) => JobResult::PrefsSaved(prefs::save(&self.data_dir, &prefs)),
            Job::OpenVault { session, target } => JobResult::VaultOpened {
                session,
                result: self.open(session, &target),
            },
            Job::CloseVault { session } => {
                if vault::current(&self.session, session).is_some() {
                    self.replace(None, None);
                }
                JobResult::VaultClosed
            }
            Job::ReadTree { session } => JobResult::TreeRead {
                session,
                result: vault::current(&self.session, session)
                    .ok_or_else(|| "the vault was closed".to_owned())
                    .and_then(|current| current.entries()),
            },
            Job::File { session, op } => {
                let result = vault::apply(&self.session, session, &op, &self.undo);
                JobResult::FileDone {
                    session,
                    op,
                    result,
                }
            }
            Job::ForgetUndo { token } => {
                self.undo
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .remove(&token);
                JobResult::UndoForgotten
            }
        }
    }

    /// Puts `next` in the slot and releases the grant of the session it replaces.
    fn replace(&self, next: Option<Arc<vault::VaultSession>>, reopening: Option<&VaultRef>) {
        let old = std::mem::replace(
            &mut *self.session.lock().unwrap_or_else(PoisonError::into_inner),
            next,
        );
        let grant = old
            .as_ref()
            .and_then(|old| old.target.grant().map(str::to_owned));
        // Its first sync may still be writing the vault's index: a catalog opened later on the
        // same vault must not race it. The documentation's cache outlives its sessions, so a
        // switch away and back races too; a folder reopened at once is the other case.
        if let Some(old) = old
            .as_ref()
            .filter(|old| old.target == VaultRef::Documentation || Some(&old.target) == reopening)
        {
            let _ = old.catalog().await_initial_sync();
        }
        drop(old);
        if let (Some(grant), Some(platform)) = (grant, &self.host) {
            platform.release_vault(grant);
        }
    }

    fn open(&self, session: u64, target: &VaultRef) -> Result<Opened, String> {
        // The old session goes first: one catalog per vault, and its grant is released.
        self.replace(None, Some(target));
        let opened = vault::open(session, target, self.host.as_ref(), &self.cache_dir)?;
        let entries = opened.entries()?;
        let name = target
            .grant()
            .map(|_| datalith_vault::path::display_name(opened.root()).to_owned());
        let writable = opened.writable();
        if let Some(notify) = &self.notify {
            let events = opened.catalog().events();
            let notify = Arc::clone(notify);
            // Ends when the catalog, and with it the event senders, is dropped.
            let _ = std::thread::Builder::new()
                .name("datalith-vault-events".into())
                .spawn(move || {
                    for event in events {
                        if event.structure_changed {
                            notify(Event::VaultChanged { session });
                        }
                    }
                });
        }
        self.replace(Some(Arc::new(opened)), None);
        Ok(Opened {
            name,
            writable,
            entries,
        })
    }
}
