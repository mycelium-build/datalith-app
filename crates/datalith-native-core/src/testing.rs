//! A fake shell for host tests (architecture §2.2).
//!
//! The same `Core` the runtime drives, with jobs run inline (or held until the test completes
//! them), a virtual clock for the timers, and every update and effect recorded.

use std::collections::{BTreeMap, VecDeque};
use std::time::Duration;

use std::sync::Arc;

use crate::core::{Core, JobContext, Notify};
use crate::editor::{self, Clock, EditorSession, EditorSlot};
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
    fn download(&self, _paths: Vec<String>) -> Vec<String> {
        Vec::new()
    }
    fn log(&self, _message: String) {}
}

pub struct TestShell {
    core: Core,
    context: JobContext,
    /// The virtual clock, from the shell's creation.
    now: Duration,
    timers: BTreeMap<TimerId, Duration>,
    /// Paused timers, with the time each had left.
    paused: BTreeMap<TimerId, Duration>,
    /// Hold jobs in `pending` instead of running them inline.
    defer_jobs: bool,
    pending: VecDeque<Job>,
    /// The catalog's events reported since the last [`Self::await_notification`], when
    /// [`Self::listening`].
    notified: Arc<std::sync::Mutex<Vec<Event>>>,
    /// The shell's editing session, kept in line with the core's editor as the runtime does.
    editor: EditorSlot,
    /// What the sessions reported, waiting for [`Self::pump`].
    reported: Arc<std::sync::Mutex<Vec<Event>>>,
    /// The virtual clock in ms, shared with the sessions.
    millis: Arc<std::sync::atomic::AtomicU64>,
    /// How a session reports (into `reported`) and reads the clock (`millis`).
    report: Notify,
    clock: Clock,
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
    /// into the next, then closes the session as the app object going away does: its grant is
    /// released.
    fn drop(&mut self) {
        let open = self
            .context
            .session
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        if let Some(session) = open {
            let _ = session.catalog().await_initial_sync();
        }
        self.context.close();
    }
}

impl TestShell {
    #[must_use]
    pub fn new(config: AppConfig) -> Self {
        let platform = Arc::new(FolderPlatform::default());
        let host: Arc<dyn Platform> = platform.clone();
        let mut shell = Self::with_host(config, host);
        shell.platform = platform;
        shell
    }

    /// A shell whose grants `host` resolves. `platform` is then an unused `FolderPlatform`.
    #[must_use]
    pub fn with_host(config: AppConfig, host: Arc<dyn Platform>) -> Self {
        let platform = Arc::new(FolderPlatform::default());
        let mut context = JobContext::new(&config, Some(host));
        context.graph_physics = false;
        let reported: Arc<std::sync::Mutex<Vec<Event>>> = Arc::default();
        let millis: Arc<std::sync::atomic::AtomicU64> = Arc::default();
        let queue = Arc::clone(&reported);
        let report: Notify = Arc::new(move |event| {
            queue
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .push(event);
        });
        let time = Arc::clone(&millis);
        let clock: Clock = Arc::new(move || time.load(std::sync::atomic::Ordering::SeqCst));
        Self {
            jobs: Vec::new(),
            platform,
            core: Core::new(config),
            context,
            now: Duration::ZERO,
            timers: BTreeMap::new(),
            paused: BTreeMap::new(),
            defer_jobs: false,
            pending: VecDeque::new(),
            notified: Arc::default(),
            editor: EditorSlot::default(),
            reported,
            millis,
            report,
            clock,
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

    /// Hears the catalog's events, as the runtime does (`VaultChanged`, `FilesChanged`): they
    /// queue until [`Self::await_notification`]. Set before a vault opens.
    #[must_use]
    pub fn listening(mut self) -> Self {
        let queue = Arc::clone(&self.notified);
        self.context.notify = Some(Arc::new(move |event| {
            queue
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .push(event);
        }));
        self
    }

    /// Waits up to `timeout` for a catalog event `until` accepts, then sends every event heard so
    /// far, in order. False when none came.
    pub fn await_notification(
        &mut self,
        timeout: Duration,
        until: impl Fn(&Event) -> bool,
    ) -> bool {
        let deadline = std::time::Instant::now().checked_add(timeout);
        loop {
            let heard: Vec<Event> = {
                let mut queue = self
                    .notified
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                if queue.iter().any(&until) {
                    std::mem::take(&mut *queue)
                } else {
                    Vec::new()
                }
            };
            if !heard.is_empty() {
                for event in heard {
                    self.send(event);
                }
                return true;
            }
            if deadline.is_none_or(|deadline| std::time::Instant::now() >= deadline) {
                return false;
            }
            std::thread::sleep(Duration::from_millis(20));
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

    /// Waits, in real time, until the open vault's index is built (or failed), moving the virtual
    /// clock by the core's checks of it.
    ///
    /// # Panics
    /// The index is not built within 60 s.
    pub fn await_index(&mut self) {
        let start = std::time::Instant::now();
        while self
            .state()
            .vault
            .as_ref()
            .is_some_and(|vault| vault.index == crate::search::Index::Building)
        {
            assert!(
                start.elapsed() < Duration::from_secs(60),
                "the index was never built"
            );
            std::thread::sleep(Duration::from_millis(20));
            self.advance(crate::search::INDEX_POLL);
            self.complete_jobs();
        }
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
            self.tick();
            self.handle(Event::Timer(id));
            self.deliver();
        }
        self.now = until;
        self.tick();
    }

    fn tick(&self) {
        self.millis.store(
            u64::try_from(self.now.as_millis()).unwrap_or(u64::MAX),
            std::sync::atomic::Ordering::SeqCst,
        );
    }

    /// The graph session the shell would get from `App::graph`.
    #[must_use]
    pub fn graph(&self) -> Option<Arc<crate::graph::GraphSession>> {
        crate::base::graph(self.core.state())
    }

    /// The editing session the shell would get from `App::editor`.
    #[must_use]
    pub fn editor(&self) -> Option<Arc<EditorSession>> {
        self.editor
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// Calls the editing session as the UI thread does, then hands what it reported to the core,
    /// as the mailbox would. `None` when no note is in editing.
    pub fn edit<R>(&mut self, call: impl FnOnce(&EditorSession) -> R) -> Option<R> {
        let session = self.editor()?;
        let result = call(&session);
        self.pump();
        Some(result)
    }

    /// Hands what the sessions reported to the core, in order.
    pub fn pump(&mut self) {
        loop {
            let reported: Vec<Event> = std::mem::take(
                &mut *self
                    .reported
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner),
            );
            if reported.is_empty() {
                return;
            }
            for event in reported {
                self.send(event);
            }
        }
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

    /// What `App::snapshot` returns: every slice, a note in editing starting from the text and
    /// caret its session holds now (for a widget the shell creates again).
    #[must_use]
    pub fn app_snapshot(&self) -> Update {
        let mut update = self.core.snapshot();
        editor::live_start(&mut update, self.editor().as_deref());
        update
    }

    fn handle(&mut self, event: Event) {
        let Outbox {
            effects,
            jobs,
            timers,
        } = self.core.handle(event);
        editor::sync_slot(&self.editor, self.core.state(), &self.report, &self.clock);
        self.effects.extend(effects);
        for op in timers {
            match op {
                TimerOp::Arm { id, after } => {
                    self.paused.remove(&id);
                    self.timers.insert(id, self.now.saturating_add(after));
                }
                TimerOp::Cancel { id } => {
                    self.timers.remove(&id);
                    self.paused.remove(&id);
                }
                TimerOp::Pause { id } => {
                    if let Some(deadline) = self.timers.remove(&id) {
                        self.paused.insert(id, deadline.saturating_sub(self.now));
                    }
                }
                TimerOp::Resume { id } => {
                    if let Some(left) = self.paused.remove(&id) {
                        self.timers.insert(id, self.now.saturating_add(left));
                    }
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

/// A document provider over a folder, as Android SAF serves a tree.
///
/// Names are relative to the grant, `""` the root. It counts its write calls, can fail its listings, hide a name from queries (as
/// if another app created it after a check), and hold the catalog's first sync at a gate.
#[derive(Debug)]
pub struct DirProvider {
    root: std::path::PathBuf,
    /// `save`, `mkdir` and `rename` calls, refused or not.
    pub writes: std::sync::atomic::AtomicUsize,
    /// `list` fails while set.
    pub fail_list: std::sync::atomic::AtomicBool,
    /// A name `is_directory` reports as missing, although it exists.
    pub hidden: std::sync::Mutex<Option<String>>,
    /// `attributes` reports a document id that follows the document across renames (its inode),
    /// as a provider with stable ids does. Off: no id, as a path-based provider.
    pub ids: std::sync::atomic::AtomicBool,
    /// While closed, `list` on the catalog's sync thread waits.
    gate: (std::sync::Mutex<bool>, std::sync::Condvar),
}

impl DirProvider {
    #[must_use]
    pub fn new(root: &std::path::Path) -> Arc<Self> {
        Arc::new(Self {
            root: root.to_owned(),
            writes: std::sync::atomic::AtomicUsize::new(0),
            fail_list: std::sync::atomic::AtomicBool::new(false),
            hidden: std::sync::Mutex::new(None),
            ids: std::sync::atomic::AtomicBool::new(false),
            gate: (std::sync::Mutex::new(true), std::sync::Condvar::new()),
        })
    }

    /// Opens (`true`) or closes the gate of the catalog's first sync.
    pub fn set_gate(&self, open: bool) {
        let (lock, changed) = &self.gate;
        *lock
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = open;
        changed.notify_all();
    }

    fn path(&self, name: &str) -> std::path::PathBuf {
        if name.is_empty() {
            self.root.clone()
        } else {
            self.root.join(name)
        }
    }

    fn wait_at_gate(&self) {
        if std::thread::current().name() != Some("vault-catalog-sync") {
            return;
        }
        let (lock, changed) = &self.gate;
        let open = lock
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let _open = changed
            .wait_while(open, |open| !*open)
            .unwrap_or_else(std::sync::PoisonError::into_inner);
    }

    fn wrote(&self) {
        self.writes
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }
}

fn platform_error(error: &std::io::Error) -> PlatformError {
    if error.kind() == std::io::ErrorKind::AlreadyExists {
        PlatformError::Exists
    } else {
        PlatformError::Failed {
            reason: error.to_string(),
        }
    }
}

impl crate::platform::DocumentProvider for DirProvider {
    fn list(&self, directory: String) -> Result<Vec<String>, PlatformError> {
        self.wait_at_gate();
        if self.fail_list.load(std::sync::atomic::Ordering::SeqCst) {
            return Err(PlatformError::Failed {
                reason: "listing failed".to_owned(),
            });
        }
        let entries = std::fs::read_dir(self.path(&directory)).map_err(|e| platform_error(&e))?;
        Ok(entries
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect())
    }
    fn is_directory(&self, path: String) -> Result<bool, PlatformError> {
        let hidden = self
            .hidden
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_deref()
            == Some(path.as_str());
        let meta = std::fs::metadata(self.path(&path)).map_err(|e| platform_error(&e))?;
        if hidden {
            return Err(PlatformError::Failed {
                reason: format!("{path} is missing"),
            });
        }
        Ok(meta.is_dir())
    }
    fn read(&self, path: String) -> Result<Vec<u8>, PlatformError> {
        std::fs::read(self.path(&path)).map_err(|e| platform_error(&e))
    }
    fn attributes(&self, path: String) -> Result<crate::DocumentAttributes, PlatformError> {
        let meta = std::fs::metadata(self.path(&path)).map_err(|e| platform_error(&e))?;
        let modified_ns = meta
            .modified()
            .ok()
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |time| i64::try_from(time.as_nanos()).unwrap_or(i64::MAX));
        Ok(crate::DocumentAttributes {
            size: i64::try_from(meta.len()).unwrap_or(i64::MAX),
            modified_ns,
            document_id: if self.ids.load(std::sync::atomic::Ordering::SeqCst) {
                use std::os::unix::fs::MetadataExt as _;
                format!("doc:{}", meta.ino())
            } else {
                String::new()
            },
        })
    }
    fn save(
        &self,
        path: String,
        expected: Option<Vec<u8>>,
        content: Vec<u8>,
    ) -> Result<(), PlatformError> {
        use std::io::Write as _;
        self.wrote();
        let path = self.path(&path);
        match expected {
            None => std::fs::File::create_new(&path)
                .and_then(|mut file| file.write_all(&content))
                .map_err(|e| platform_error(&e)),
            Some(expected) => {
                if std::fs::read(&path).map_err(|e| platform_error(&e))? != expected {
                    return Err(PlatformError::Failed {
                        reason: "changed".to_owned(),
                    });
                }
                std::fs::write(&path, content).map_err(|e| platform_error(&e))
            }
        }
    }
    fn mkdir(&self, path: String) -> Result<(), PlatformError> {
        self.wrote();
        std::fs::create_dir(self.path(&path)).map_err(|e| platform_error(&e))
    }
    fn rename(&self, from: String, to: String) -> Result<(), PlatformError> {
        self.wrote();
        let to = self.path(&to);
        if to.symlink_metadata().is_ok() {
            return Err(PlatformError::Exists);
        }
        std::fs::rename(self.path(&from), to).map_err(|e| platform_error(&e))
    }
}

/// What a test runs when a grant is resolved.
pub type ResolveHook = Box<dyn Fn(&str) + Send + Sync>;

/// A host with Android-style provider grants (registered with [`Self::add`]) and iOS-style
/// folder grants (any other grant that names a folder). It counts resolutions and releases.
#[derive(Default)]
pub struct ProviderPlatform {
    providers: std::sync::Mutex<BTreeMap<String, (Arc<DirProvider>, bool)>>,
    pub resolved: std::sync::atomic::AtomicUsize,
    pub released: std::sync::atomic::AtomicUsize,
    /// Called with the grant at each resolution, before it returns.
    pub on_resolve: std::sync::Mutex<Option<ResolveHook>>,
}

impl ProviderPlatform {
    /// Serves `grant` through `provider`, with write permission or not.
    pub fn add(&self, grant: &str, provider: &Arc<DirProvider>, writable: bool) {
        self.providers
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(grant.to_owned(), (Arc::clone(provider), writable));
    }

    #[must_use]
    pub fn balance(&self) -> (usize, usize) {
        (
            self.resolved.load(std::sync::atomic::Ordering::SeqCst),
            self.released.load(std::sync::atomic::Ordering::SeqCst),
        )
    }
}

impl Platform for ProviderPlatform {
    fn resolve_vault(&self, grant: String) -> Result<VaultAccess, PlatformError> {
        if let Some(hook) = self
            .on_resolve
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_ref()
        {
            hook(&grant);
        }
        let provider = self
            .providers
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(&grant)
            .cloned();
        let access = match provider {
            Some((provider, writable)) => VaultAccess::Provider { provider, writable },
            None if std::path::Path::new(&grant).is_dir() => VaultAccess::Folder { path: grant },
            None => {
                return Err(PlatformError::Failed {
                    reason: format!("{grant} is gone"),
                });
            }
        };
        self.resolved
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Ok(access)
    }
    fn release_vault(&self, _grant: String) {
        self.released
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }
    fn today(&self) -> String {
        "2026-12-02".to_owned()
    }
    fn download(&self, _paths: Vec<String>) -> Vec<String> {
        Vec::new()
    }
    fn log(&self, _message: String) {}
}
