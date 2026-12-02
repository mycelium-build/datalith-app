//! The threads around the pure core (architecture §6): one core thread owns the state, drains the
//! mailbox, fires timers and calls the `ShellSink`; two IO lanes run the jobs.

use std::collections::{BTreeMap, VecDeque};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::core::{Core, JobContext};
use crate::platform::{Platform, ShellSink};
use crate::update::{Event, Job, Lane as LaneKind, Outbox, QueryKind, TimerId, TimerOp};
use crate::view::{AppConfig, Update};

/// The IO lanes need deep stacks: opening a catalog already needs one on Android.
const LANE_STACK: usize = 16 * 1024 * 1024;

/// How long the core thread sleeps when no timer is armed. It wakes earlier for any message.
const IDLE: Duration = Duration::from_secs(3600);

pub enum Message {
    Event(Event),
    /// The app object was dropped: flush, stop the lanes, end the thread.
    Stop,
}

/// The handle the `App` keeps.
pub struct Runtime {
    mailbox: mpsc::Sender<Message>,
    snapshot: Arc<Mutex<Update>>,
}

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
        let (mailbox, inbox) = mpsc::channel();
        let context = JobContext::new(&config);
        let core = Core::new(config);
        let snapshot = Arc::new(Mutex::new(core.snapshot()));
        let lanes = Lanes::start(&context, &mailbox)?;
        let thread = CoreThread {
            core,
            inbox,
            sink,
            lanes,
            timers: BTreeMap::new(),
            snapshot: Arc::clone(&snapshot),
            _platform: platform,
        };
        std::thread::Builder::new()
            .name("datalith-core".into())
            .spawn(move || thread.run())?;
        Ok(Self { mailbox, snapshot })
    }

    /// Enqueues an event. Never blocks.
    pub fn send(&self, event: Event) {
        // A closed mailbox means the core thread ended; there is nobody left to tell.
        let _ = self.mailbox.send(Message::Event(event));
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
    timers: BTreeMap<TimerId, Instant>,
    snapshot: Arc<Mutex<Update>>,
    /// S1C resolves vaults through it on the lanes.
    _platform: Arc<dyn Platform>,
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
                Ok(Message::Event(event)) => self.handle(event),
                Ok(Message::Stop) | Err(RecvTimeoutError::Disconnected) => break,
                Err(RecvTimeoutError::Timeout) => {}
            }
            if !self.drain() {
                break;
            }
            self.fire_timers();
            self.deliver();
        }
        self.handle(Event::Stopping);
        self.deliver();
        self.lanes.close();
    }

    /// Handles what is already queued. False when the app is stopping.
    fn drain(&mut self) -> bool {
        loop {
            match self.inbox.try_recv() {
                Ok(Message::Event(event)) => self.handle(event),
                Ok(Message::Stop) | Err(mpsc::TryRecvError::Disconnected) => return false,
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
        for op in timers {
            match op {
                TimerOp::Arm { id, after } => {
                    let now = Instant::now();
                    self.timers
                        .insert(id, now.checked_add(after).unwrap_or(now));
                }
                TimerOp::Cancel { id } => {
                    self.timers.remove(&id);
                }
            }
        }
        for job in jobs {
            self.lanes.push(job);
        }
        if !effects.is_empty() {
            self.sink.effects(effects);
        }
    }

    fn deliver(&mut self) {
        if let Some(update) = self.core.take_update() {
            *self.snapshot.lock().unwrap_or_else(PoisonError::into_inner) = self.core.snapshot();
            self.sink.update(update);
        }
    }
}

/// io-serial and io-query.
struct Lanes {
    serial: Lane<Job, QueryKind>,
    query: Lane<Job, QueryKind>,
}

impl Lanes {
    fn start(context: &JobContext, mailbox: &mpsc::Sender<Message>) -> std::io::Result<Self> {
        let worker = |context: JobContext, mailbox: mpsc::Sender<Message>| {
            move |job: Job| {
                let _ = mailbox.send(Message::Event(Event::Job(context.run(job))));
            }
        };
        Ok(Self {
            serial: Lane::start(
                "datalith-io-serial",
                worker(context.clone(), mailbox.clone()),
            )?,
            query: Lane::start(
                "datalith-io-query",
                worker(context.clone(), mailbox.clone()),
            )?,
        })
    }

    fn push(&self, job: Job) {
        match job.lane() {
            LaneKind::Serial => self.serial.push(job, None),
            LaneKind::Query(kind) => self.query.push(job, Some(kind)),
        }
    }

    /// The serial lane finishes what is queued (pending writes); the query lane drops its queue.
    fn close(self) {
        self.query.close(false);
        self.serial.close(true);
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

    /// A lane whose worker waits for a go signal per job, so the test controls what is queued.
    type Gated = (Lane<u32, u8>, mpsc::Sender<()>, mpsc::Receiver<u32>);

    fn gated() -> Result<Gated, String> {
        let (go, gate) = mpsc::channel::<()>();
        let (done, results) = mpsc::channel();
        let gate = std::sync::Mutex::new(gate);
        let lane = Lane::start("test-lane", move |job: u32| {
            if let Ok(gate) = gate.lock() {
                let _ = gate.recv_timeout(Duration::from_secs(5));
            }
            let _ = done.send(job);
        });
        let lane = lane.map_err(|error| error.to_string())?;
        Ok((lane, go, results))
    }

    #[test]
    fn serial_jobs_run_in_order_and_finish_on_close() -> Result<(), String> {
        let (lane, go, results) = gated()?;
        for job in 1..=3 {
            lane.push(job, None);
            let _ = go.send(());
        }
        lane.close(true);
        assert_eq!(results.try_iter().collect::<Vec<_>>(), [1, 2, 3]);
        Ok(())
    }

    #[test]
    fn a_newer_query_replaces_the_queued_one_of_its_kind() -> Result<(), String> {
        let (lane, go, results) = gated()?;
        lane.push(1, Some(0));
        // Job 1 is running (or about to); the queue holds what follows.
        std::thread::sleep(Duration::from_millis(50));
        lane.push(2, Some(0));
        lane.push(3, Some(1));
        lane.push(4, Some(0));
        for _ in 0..4 {
            let _ = go.send(());
        }
        lane.close(true);
        assert_eq!(results.try_iter().collect::<Vec<_>>(), [1, 3, 4]);
        Ok(())
    }

    #[test]
    fn closing_without_finish_drops_the_queue() -> Result<(), String> {
        let (lane, go, results) = gated()?;
        lane.push(1, Some(0));
        std::thread::sleep(Duration::from_millis(50));
        lane.push(2, None);
        let _ = go.send(());
        lane.close(false);
        assert_eq!(results.try_iter().collect::<Vec<_>>(), [1]);
        Ok(())
    }
}
