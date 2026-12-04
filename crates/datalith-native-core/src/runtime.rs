//! The threads around the pure core (architecture §6): one core thread owns the state, drains the
//! mailbox, fires timers and calls the `ShellSink`; two IO lanes run the jobs.

use std::collections::{BTreeMap, VecDeque};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::core::{Core, JobContext, Notify};
use crate::editor::{self, Clock, EditorSession, EditorSlot};
use crate::platform::{Platform, ShellSink};
use crate::update::{Event, Job, JobResult, Lane as LaneKind, Outbox, QueryKind, TimerId, TimerOp};
use crate::vault::{SessionSlot, VaultSession};
use crate::view::{AppConfig, Update};

/// The IO lanes need deep stacks: opening a catalog already needs one on Android.
const LANE_STACK: usize = 16 * 1024 * 1024;

/// How long the core thread sleeps when no timer is armed. It wakes earlier for any message.
const IDLE: Duration = Duration::from_secs(3600);

/// How long a stopping core waits for the serial jobs already queued to report, so it can write
/// what their results make pending (a launch counted by a load that was still running).
const SHUTDOWN_GRACE: Duration = Duration::from_secs(3);

/// How a lane runs a job. Tests swap it to hold jobs; the app uses [`JobContext::run`].
pub type Runner = Arc<dyn Fn(&JobContext, Job) -> JobResult + Send + Sync>;

pub enum Message {
    Event(Event),
    /// A lane's job finished. `serial`: it ran on io-serial.
    Job {
        serial: bool,
        result: JobResult,
    },
    /// The app object was dropped: flush, stop the lanes, end the thread.
    Stop,
}

/// Why the core thread no longer takes events, shared with the `App`.
type Failure = Arc<Mutex<Option<String>>>;

/// The handle the `App` keeps.
pub struct Runtime {
    mailbox: mpsc::Sender<Message>,
    snapshot: Arc<Mutex<Update>>,
    failure: Failure,
    session: SessionSlot,
    editor: EditorSlot,
    graph: GraphSlot,
}

/// The graph shown, as the shell gets it from `App::graph`.
type GraphSlot = Arc<Mutex<Option<Arc<crate::graph::GraphSession>>>>;

impl Runtime {
    /// Starts the core thread and the lanes. Returns at once.
    ///
    /// # Errors
    /// A thread cannot be spawned.
    pub fn start(
        config: AppConfig,
        platform: Arc<dyn Platform>,
        sink: Arc<dyn ShellSink>,
    ) -> std::io::Result<Self> {
        let runner: Runner = Arc::new(JobContext::run);
        Self::start_with(config, platform, sink, &runner)
    }

    /// [`Self::start`] with the lanes running jobs through `runner`.
    ///
    /// # Errors
    /// A thread cannot be spawned.
    pub fn start_with(
        config: AppConfig,
        platform: Arc<dyn Platform>,
        sink: Arc<dyn ShellSink>,
        runner: &Runner,
    ) -> std::io::Result<Self> {
        let (mailbox, inbox) = mpsc::channel();
        let mut context = JobContext::new(&config, Some(platform));
        let events = mailbox.clone();
        let notify: Notify = Arc::new(move |event| {
            let _ = events.send(Message::Event(event));
        });
        context.notify = Some(Arc::clone(&notify));
        let editor = EditorSlot::default();
        let graph = GraphSlot::default();
        let origin = Instant::now();
        let clock: Clock =
            Arc::new(move || u64::try_from(origin.elapsed().as_millis()).unwrap_or(u64::MAX));
        let session = Arc::clone(&context.session);
        let core = Core::new(config);
        let snapshot = Arc::new(Mutex::new(core.snapshot()));
        let failure = Failure::default();
        let lanes = Lanes::start(&context, runner, &mailbox)?;
        let thread = CoreThread {
            core,
            inbox,
            sink,
            lanes,
            context,
            timers: BTreeMap::new(),
            paused: BTreeMap::new(),
            serial_in_flight: 0,
            snapshot: Arc::clone(&snapshot),
            failure: Arc::clone(&failure),
            editor: Arc::clone(&editor),
            graph: Arc::clone(&graph),
            notify,
            clock,
        };
        std::thread::Builder::new()
            .name("datalith-core".into())
            .spawn(move || thread.run())?;
        Ok(Self {
            mailbox,
            snapshot,
            failure,
            session,
            editor,
            graph,
        })
    }

    /// Enqueues an event. Never blocks.
    ///
    /// # Errors
    /// The core thread ended: a `ShellSink` call failed, or the thread is gone. The reason says
    /// which.
    pub fn send(&self, event: Event) -> Result<(), String> {
        if let Some(reason) = self.failure() {
            return Err(reason);
        }
        self.mailbox.send(Message::Event(event)).map_err(|_| {
            self.failure()
                .unwrap_or_else(|| "the core thread ended".to_owned())
        })
    }

    /// Why the core thread stopped taking events, if it did.
    #[must_use]
    pub fn failure(&self) -> Option<String> {
        self.failure
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// The vault session the core opened, if any.
    #[must_use]
    pub fn session(&self) -> Option<Arc<VaultSession>> {
        self.session
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// The open session when it is `generation` (`ShellView::vault_session`): `None` once
    /// another vault replaced it, or before it is open.
    #[must_use]
    pub fn session_for(&self, generation: u64) -> Option<Arc<VaultSession>> {
        crate::vault::current(&self.session, generation)
    }

    /// The editing session of the note in editing, if any.
    #[must_use]
    pub fn editor(&self) -> Option<Arc<EditorSession>> {
        self.editor
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// The session of the graph shown, if any.
    #[must_use]
    pub fn graph(&self) -> Option<Arc<crate::graph::GraphSession>> {
        self.graph
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Every slice, as the shell last received it.
    #[must_use]
    pub fn snapshot(&self) -> Update {
        self.snapshot
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        let _ = self.mailbox.send(Message::Stop);
    }
}

struct CoreThread {
    core: Core,
    inbox: mpsc::Receiver<Message>,
    sink: Arc<dyn ShellSink>,
    lanes: Lanes,
    /// Closes the open session once the lanes stopped, releasing its grant.
    context: JobContext,
    timers: BTreeMap<TimerId, Instant>,
    /// Paused timers, with the time each had left.
    paused: BTreeMap<TimerId, Duration>,
    /// Jobs pushed to io-serial whose results have not come back.
    serial_in_flight: usize,
    snapshot: Arc<Mutex<Update>>,
    failure: Failure,
    /// The shell's editing session, kept in line with the core's editor after every event.
    editor: EditorSlot,
    /// The graph shown, kept in line with the core's after every event.
    graph: GraphSlot,
    notify: Notify,
    clock: Clock,
}

impl CoreThread {
    fn run(mut self) {
        loop {
            let message = match self.next_deadline() {
                Some(deadline) => self
                    .inbox
                    .recv_timeout(deadline.saturating_duration_since(Instant::now())),
                None => self.inbox.recv_timeout(IDLE),
            };
            match message {
                Ok(Message::Stop) | Err(RecvTimeoutError::Disconnected) => break,
                Ok(message) => self.receive(message),
                Err(RecvTimeoutError::Timeout) => {}
            }
            if !self.drain() {
                break;
            }
            self.fire_timers();
            if !self.deliver() {
                break;
            }
        }
        self.shut_down();
    }

    /// Writes what is pending, waits (bounded) for the serial jobs already accepted and writes
    /// what their results make pending, then stops the lanes. The query lane drops its queue;
    /// the serial lane runs what is queued.
    fn shut_down(mut self) {
        self.handle(Event::Stopping);
        self.lanes.close_query();
        let deadline = Instant::now().checked_add(SHUTDOWN_GRACE);
        while self.serial_in_flight > 0 {
            let left = deadline.map_or(Duration::ZERO, |at| {
                at.saturating_duration_since(Instant::now())
            });
            match self.inbox.recv_timeout(left) {
                Ok(message @ Message::Job { .. }) => self.receive(message),
                // The app is gone: later actions and repeated stops change nothing on disk.
                Ok(Message::Event(_) | Message::Stop) => {}
                Err(_) => break,
            }
        }
        self.deliver();
        self.lanes.close_serial();
        self.context.close();
    }

    fn receive(&mut self, message: Message) {
        match message {
            Message::Event(event) => self.handle(event),
            Message::Job { serial, result } => {
                if serial {
                    self.serial_in_flight = self.serial_in_flight.saturating_sub(1);
                }
                self.handle(Event::Job(result));
            }
            Message::Stop => {}
        }
    }

    /// Handles what is already queued. False when the app is stopping.
    fn drain(&mut self) -> bool {
        loop {
            match self.inbox.try_recv() {
                Ok(Message::Stop) | Err(mpsc::TryRecvError::Disconnected) => return false,
                Ok(message) => self.receive(message),
                Err(mpsc::TryRecvError::Empty) => return true,
            }
        }
    }

    fn next_deadline(&self) -> Option<Instant> {
        self.timers.values().min().copied()
    }

    fn fire_timers(&mut self) {
        let now = Instant::now();
        let due: Vec<TimerId> = self
            .timers
            .iter()
            .filter(|(_, deadline)| **deadline <= now)
            .map(|(id, _)| *id)
            .collect();
        for id in due {
            self.timers.remove(&id);
            self.handle(Event::Timer(id));
        }
    }

    fn handle(&mut self, event: Event) {
        let Outbox {
            effects,
            jobs,
            timers,
        } = self.core.handle(event);
        editor::sync_slot(&self.editor, self.core.state(), &self.notify, &self.clock);
        *self.graph.lock().unwrap_or_else(PoisonError::into_inner) =
            crate::base::graph(self.core.state());
        for op in timers {
            match op {
                TimerOp::Arm { id, after } => {
                    let now = Instant::now();
                    self.paused.remove(&id);
                    self.timers
                        .insert(id, now.checked_add(after).unwrap_or(now));
                }
                TimerOp::Cancel { id } => {
                    self.timers.remove(&id);
                    self.paused.remove(&id);
                }
                TimerOp::Pause { id } => {
                    if let Some(deadline) = self.timers.remove(&id) {
                        let left = deadline.saturating_duration_since(Instant::now());
                        self.paused.insert(id, left);
                    }
                }
                TimerOp::Resume { id } => {
                    if let Some(left) = self.paused.remove(&id) {
                        let now = Instant::now();
                        self.timers.insert(id, now.checked_add(left).unwrap_or(now));
                    }
                }
            }
        }
        for job in jobs {
            if job.lane() == LaneKind::Serial {
                self.serial_in_flight = self.serial_in_flight.saturating_add(1);
            }
            self.lanes.push(job);
        }
        if !effects.is_empty() {
            let sink = Arc::clone(&self.sink);
            self.call_sink("effects", move || sink.effects(effects));
        }
    }

    /// Sends the changed slices. False when the sink failed.
    fn deliver(&mut self) -> bool {
        if self.failed() {
            return false;
        }
        if let Some(update) = self.core.take_update() {
            *self.snapshot.lock().unwrap_or_else(PoisonError::into_inner) = self.core.snapshot();
            let sink = Arc::clone(&self.sink);
            self.call_sink("update", move || sink.update(update));
        }
        !self.failed()
    }

    /// Calls the shell. A foreign exception the bindings turn into a panic must not take the
    /// core thread down silently: it is logged and recorded, `App::dispatch` returns it from then
    /// on, the sink is not called again, and the core thread writes what is pending and ends.
    fn call_sink(&self, what: &str, call: impl FnOnce()) {
        if self.failed() {
            return;
        }
        if let Err(panic) = catch_unwind(AssertUnwindSafe(call)) {
            let detail = panic
                .downcast_ref::<String>()
                .map(String::as_str)
                .or_else(|| panic.downcast_ref::<&str>().copied())
                .unwrap_or("no detail");
            let reason = format!("ShellSink.{what} failed: {detail}");
            eprintln!("datalith-core: {reason}");
            *self.failure.lock().unwrap_or_else(PoisonError::into_inner) = Some(reason);
        }
    }

    fn failed(&self) -> bool {
        self.failure
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_some()
    }
}

/// io-serial and io-query.
struct Lanes {
    serial: Option<Lane<Job, QueryKind>>,
    query: Option<Lane<Job, QueryKind>>,
}

impl Lanes {
    fn start(
        context: &JobContext,
        runner: &Runner,
        mailbox: &mpsc::Sender<Message>,
    ) -> std::io::Result<Self> {
        let worker = |serial: bool| {
            let context = context.clone();
            let runner = Arc::clone(runner);
            let mailbox = mailbox.clone();
            move |job: Job| {
                let result = runner(&context, job);
                let _ = mailbox.send(Message::Job { serial, result });
            }
        };
        Ok(Self {
            serial: Some(Lane::start("datalith-io-serial", worker(true))?),
            query: Some(Lane::start("datalith-io-query", worker(false))?),
        })
    }

    fn push(&self, job: Job) {
        let (lane, key) = match job.lane() {
            LaneKind::Serial => (&self.serial, None),
            LaneKind::Query(kind) => (&self.query, Some(kind)),
        };
        if let Some(lane) = lane {
            lane.push(job, key);
        }
    }

    /// Drops the queued reads and waits for the running one.
    fn close_query(&mut self) {
        if let Some(lane) = self.query.take() {
            lane.close(false);
        }
    }

    /// Runs what is queued (pending writes) and ends the thread.
    fn close_serial(&mut self) {
        if let Some(lane) = self.serial.take() {
            lane.close(true);
        }
    }
}

struct Queue<J, K> {
    jobs: VecDeque<(J, Option<K>)>,
    closed: bool,
    /// When closed: run what is queued first.
    finish: bool,
}

type Shared<J, K> = Arc<(Mutex<Queue<J, K>>, Condvar)>;

/// One worker thread with its queue. A job pushed with a key replaces the queued jobs of the
/// same key (latest wins); a job without a key is FIFO.
pub struct Lane<J, K> {
    shared: Shared<J, K>,
    thread: Option<JoinHandle<()>>,
}

impl<J: Send + 'static, K: PartialEq + Send + 'static> Lane<J, K> {
    /// # Errors
    /// The thread cannot be spawned.
    pub fn start(name: &str, work: impl Fn(J) + Send + 'static) -> std::io::Result<Self> {
        let shared: Shared<J, K> = Arc::new((
            Mutex::new(Queue {
                jobs: VecDeque::new(),
                closed: false,
                finish: false,
            }),
            Condvar::new(),
        ));
        let queue = Arc::clone(&shared);
        let thread = std::thread::Builder::new()
            .name(name.to_owned())
            .stack_size(LANE_STACK)
            .spawn(move || {
                while let Some(job) = next_job(&queue) {
                    work(job);
                }
            })?;
        Ok(Self {
            shared,
            thread: Some(thread),
        })
    }

    pub fn push(&self, job: J, key: Option<K>) {
        let (lock, ready) = &*self.shared;
        {
            let mut queue = lock.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(key) = &key {
                queue
                    .jobs
                    .retain(|(_, queued)| queued.as_ref() != Some(key));
            }
            queue.jobs.push_back((job, key));
        }
        ready.notify_one();
    }

    /// Stops taking jobs and waits for the thread. With `finish`, it runs what is queued first.
    pub fn close(mut self, finish: bool) {
        self.signal(finish);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }

    fn signal(&self, finish: bool) {
        let (lock, ready) = &*self.shared;
        {
            let mut queue = lock.lock().unwrap_or_else(PoisonError::into_inner);
            queue.closed = true;
            queue.finish = finish;
        }
        ready.notify_all();
    }
}

impl<J, K> Drop for Lane<J, K> {
    /// A lane dropped without `close` stops after its current job, without waiting.
    fn drop(&mut self) {
        if self.thread.is_some() {
            let (lock, ready) = &*self.shared;
            lock.lock().unwrap_or_else(PoisonError::into_inner).closed = true;
            ready.notify_all();
        }
    }
}

/// The next job of a lane, or `None` when the lane is closed (and, with `finish`, empty).
fn next_job<J, K>(shared: &Shared<J, K>) -> Option<J> {
    let (lock, ready) = &**shared;
    let mut queue = lock.lock().unwrap_or_else(PoisonError::into_inner);
    loop {
        if queue.closed && !queue.finish {
            return None;
        }
        if let Some((job, _)) = queue.jobs.pop_front() {
            return Some(job);
        }
        if queue.closed {
            return None;
        }
        queue = ready.wait(queue).unwrap_or_else(PoisonError::into_inner);
    }
}

#[cfg(test)]
#[allow(clippy::panic_in_result_fn, reason = "a test fails by asserting")]
mod tests {
    use std::sync::mpsc;
    use std::time::Duration;

    use super::Lane;

    /// A lane whose worker reports each job it picks, then waits for a go signal before
    /// finishing it, so the test controls what is queued.
    struct Gated {
        lane: Lane<u32, u8>,
        go: mpsc::Sender<()>,
        picked: mpsc::Receiver<u32>,
        results: mpsc::Receiver<u32>,
    }

    fn gated() -> Result<Gated, String> {
        let (go, gate) = mpsc::channel::<()>();
        let (pick, picked) = mpsc::channel();
        let (done, results) = mpsc::channel();
        let gate = std::sync::Mutex::new(gate);
        let lane = Lane::start("test-lane", move |job: u32| {
            let _ = pick.send(job);
            if let Ok(gate) = gate.lock() {
                let _ = gate.recv_timeout(Duration::from_secs(5));
            }
            let _ = done.send(job);
        });
        let lane = lane.map_err(|error| error.to_string())?;
        Ok(Gated {
            lane,
            go,
            picked,
            results,
        })
    }

    impl Gated {
        /// Waits until the worker took `job` off the queue.
        fn wait_picked(&self, job: u32) -> Result<(), String> {
            let picked = self
                .picked
                .recv_timeout(Duration::from_secs(5))
                .map_err(|error| error.to_string())?;
            assert_eq!(picked, job);
            Ok(())
        }
    }

    #[test]
    fn serial_jobs_run_in_order_and_finish_on_close() -> Result<(), String> {
        let gated = gated()?;
        for job in 1..=3 {
            gated.lane.push(job, None);
            let _ = gated.go.send(());
        }
        gated.lane.close(true);
        assert_eq!(gated.results.try_iter().collect::<Vec<_>>(), [1, 2, 3]);
        Ok(())
    }

    #[test]
    fn a_newer_query_replaces_the_queued_one_of_its_kind() -> Result<(), String> {
        let gated = gated()?;
        gated.lane.push(1, Some(0));
        // Job 1 is running; the queue holds what follows.
        gated.wait_picked(1)?;
        gated.lane.push(2, Some(0));
        gated.lane.push(3, Some(1));
        gated.lane.push(4, Some(0));
        for _ in 0..4 {
            let _ = gated.go.send(());
        }
        gated.lane.close(true);
        assert_eq!(gated.results.try_iter().collect::<Vec<_>>(), [1, 3, 4]);
        Ok(())
    }

    #[test]
    fn closing_without_finish_drops_the_queue() -> Result<(), String> {
        let gated = gated()?;
        gated.lane.push(1, Some(0));
        gated.wait_picked(1)?;
        gated.lane.push(2, None);
        // Closure is signalled while job 1 is still gated, so the worker cannot pick job 2.
        gated.lane.signal(false);
        let _ = gated.go.send(());
        gated.lane.close(false);
        assert_eq!(gated.results.try_iter().collect::<Vec<_>>(), [1]);
        Ok(())
    }
}
