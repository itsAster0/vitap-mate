//! The app's executor: work that outlives the call that started it (the fetch queue's runs, the
//! sweep, sync, consent timeouts) runs here on `async-executor`, never on the futures Kotlin polls.
//!
//! Each [`Runtime`] owns its own [`async_executor::Executor`] and worker threads (`vtop-rt-*`) and shuts
//! them down cleanly on [`Drop`], so multiple instances (including parallel tests) never share
//! executor state or interfere. A [`async_executor::Task`] cancels when dropped, so dropping a handle is how
//! work stops; `.detach()` lets it run on. Time goes through [`Clock`], so tests drive it by hand
//! ([`ManualClock`]).

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::future::{Future, poll_fn};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock, PoisonError};
use std::task::{Context, Poll, Waker};
use std::thread::{JoinHandle, LocalKey};
use std::time::{Duration, Instant, SystemTime};

use tracing::{Instrument, info_span, warn};

const THREAD_COUNT: usize = 1;

/// Runs `work` with `value` in `slot` around each poll (tokio's `task_local` without tokio),
/// whichever thread polls it; what `work` leaves there carries to its next poll.
pub(crate) async fn scoped<T: 'static, F: Future>(
    slot: &'static LocalKey<RefCell<Option<T>>>,
    value: T,
    work: F,
) -> F::Output {
    /// Puts back the outer value, after a panic too.
    struct Outer<T: 'static>(&'static LocalKey<RefCell<Option<T>>>, Option<T>);
    impl<T> Drop for Outer<T> {
        fn drop(&mut self) {
            self.0.set(self.1.take());
        }
    }
    let mut work = std::pin::pin!(work);
    let mut value = Some(value);
    poll_fn(|context| {
        let outer = Outer(slot, slot.replace(value.take()));
        let poll = work.as_mut().poll(context);
        value = slot.take();
        drop(outer);
        poll
    })
    .await
}

/// Wall time in milliseconds and sleeps, so tests can drive time.
pub(crate) trait Clock: Send + Sync {
    /// Unix milliseconds.
    fn now_ms(&self) -> i64;
    /// Ends after `ms`.
    fn sleep(&self, ms: u64) -> Pin<Box<dyn Future<Output = ()> + Send>>;
}

/// Minimal condvar-backed timer thread started lazily on the first [`SystemClock::sleep`],
/// avoiding `async-io` / `polling` / epoll overhead for timer-only sleeps.
struct SystemTimer {
    state: Mutex<TimerState>,
    changed: Condvar,
}

#[derive(Default)]
struct TimerState {
    next_id: u64,
    entries: BTreeMap<(Instant, u64), Waker>,
}

impl SystemTimer {
    fn global() -> &'static Arc<Self> {
        static TIMER: OnceLock<Arc<SystemTimer>> = OnceLock::new();
        TIMER.get_or_init(|| {
            let timer = Arc::new(SystemTimer {
                state: Mutex::new(TimerState::default()),
                changed: Condvar::new(),
            });
            let worker = timer.clone();
            let started = std::thread::Builder::new()
                .name("vtop-timer".into())
                .spawn(move || worker.run());
            if let Err(error) = started {
                warn!(%error, "timer thread not started");
            }
            timer
        })
    }

    fn run(&self) {
        let mut due = Vec::new();
        loop {
            {
                let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
                loop {
                    let now = Instant::now();
                    while let Some((&(deadline, _), _)) = state.entries.first_key_value() {
                        if deadline > now {
                            break;
                        }
                        if let Some((_, waker)) = state.entries.pop_first() {
                            due.push(waker);
                        }
                    }
                    if !due.is_empty() {
                        break;
                    }
                    state = match state.entries.first_key_value() {
                        Some((&(deadline, _), _)) => {
                            let wait = deadline.saturating_duration_since(now);
                            self.changed
                                .wait_timeout(state, wait)
                                .unwrap_or_else(PoisonError::into_inner)
                                .0
                        }
                        None => self
                            .changed
                            .wait(state)
                            .unwrap_or_else(PoisonError::into_inner),
                    };
                }
            }
            for waker in due.drain(..) {
                waker.wake();
            }
        }
    }

    fn next_id(&self) -> u64 {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.next_id = state.next_id.saturating_add(1);
        state.next_id
    }

    fn register(&self, deadline: Instant, id: u64, waker: Waker) {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let earliest = state.entries.first_key_value().map(|(&(at, _), _)| at);
        state.entries.insert((deadline, id), waker);
        if earliest.is_none_or(|at| deadline < at) {
            self.changed.notify_one();
        }
    }

    fn cancel(&self, deadline: Instant, id: u64) {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.entries.remove(&(deadline, id));
    }
}

struct SystemSleep {
    deadline: Instant,
    id: u64,
    registered: bool,
}

impl Future for SystemSleep {
    type Output = ();

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        if Instant::now() >= self.deadline {
            if self.registered {
                self.registered = false;
                SystemTimer::global().cancel(self.deadline, self.id);
            }
            return Poll::Ready(());
        }
        SystemTimer::global().register(self.deadline, self.id, cx.waker().clone());
        self.registered = true;
        Poll::Pending
    }
}

impl Drop for SystemSleep {
    fn drop(&mut self) {
        if self.registered {
            self.registered = false;
            SystemTimer::global().cancel(self.deadline, self.id);
        }
    }
}

/// Cap single sleeps to 1 year so `Instant::checked_add` never overflows on 32-bit or 64-bit targets.
const MAX_SLEEP_MS: u64 = 365 * 24 * 60 * 60 * 1_000;

/// The phone's clock, moved by a shift in ms (the debug hook `DevConfig::clock_shift_min`, so
/// Rust's "now" matches the times Kotlin passes in), and [`SystemTimer`].
pub(crate) struct SystemClock(pub(crate) i64);

impl Clock for SystemClock {
    #[expect(
        clippy::disallowed_methods,
        reason = "SystemClock is the single wall-clock source behind Runtime's Clock"
    )]
    fn now_ms(&self) -> i64 {
        SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_millis() as i64)
            + self.0
    }

    fn sleep(&self, ms: u64) -> Pin<Box<dyn Future<Output = ()> + Send>> {
        let timer = SystemTimer::global();
        let id = timer.next_id();
        let now = Instant::now();
        let deadline = now
            .checked_add(Duration::from_millis(ms.min(MAX_SLEEP_MS)))
            .unwrap_or(now);
        Box::pin(SystemSleep {
            deadline,
            id,
            registered: false,
        })
    }
}

/// Bridges [`Clock`] to [`vtop_client::VtopClock`] so `VtopClient` and `GmailClient`
/// run on [`Runtime`]'s clock (including [`ManualClock`] in simulated tests).
pub(crate) struct CoreVtopClock(pub(crate) Arc<dyn Clock>);

impl vtop_client::VtopClock for CoreVtopClock {
    fn now_unix(&self) -> u64 {
        u64::try_from(self.0.now_ms().div_euclid(1000)).unwrap_or(0)
    }

    fn sleep(&self, dur: Duration) -> Pin<Box<dyn Future<Output = ()> + Send>> {
        let ms = u64::try_from(dur.as_millis()).unwrap_or(u64::MAX);
        self.0.sleep(ms)
    }
}

/// [`Runtime::timeout`] ran out first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TimedOut;

/// Instance-owned async runtime: its own `async_executor::Executor`, [`Clock`], shutdown signal and worker
/// threads joined on [`Drop`].
pub(crate) struct Runtime {
    executor: Arc<async_executor::Executor<'static>>,
    clock: Arc<dyn Clock>,
    #[cfg(test)]
    manual_clock: Option<Arc<ManualClock>>,
    shutdown: Arc<AtomicBool>,
    shutdown_tx: Option<async_channel::Sender<()>>,
    workers: Vec<JoinHandle<()>>,
}

impl Default for Runtime {
    fn default() -> Self {
        Self::new(Arc::new(SystemClock(0)))
    }
}

impl Runtime {
    /// Starts an isolated executor with its own worker pool.
    pub(crate) fn new(clock: Arc<dyn Clock>) -> Self {
        Self::with_threads(clock, THREAD_COUNT)
    }

    fn with_threads(clock: Arc<dyn Clock>, threads: usize) -> Self {
        let executor = Arc::new(async_executor::Executor::new());
        let shutdown = Arc::new(AtomicBool::new(false));
        let (shutdown_tx, shutdown_rx) = async_channel::bounded::<()>(1);
        let mut workers = Vec::with_capacity(threads);

        for index in 0..threads {
            let exec = executor.clone();
            let stop = shutdown.clone();
            let rx = shutdown_rx.clone();
            let started = std::thread::Builder::new()
                .name(format!("vtop-rt-{index}"))
                .spawn(move || {
                    futures_lite::future::block_on(exec.run(async move {
                        if stop.load(Ordering::Acquire) {
                            return;
                        }
                        #[expect(
                            clippy::let_underscore_must_use,
                            reason = "channel closure is the shutdown wake signal"
                        )]
                        let _ = rx.recv().await;
                    }));
                });
            match started {
                Ok(handle) => workers.push(handle),
                Err(error) => warn!(%error, worker = index, "runtime thread not started"),
            }
        }

        Self {
            executor,
            clock,
            #[cfg(test)]
            manual_clock: None,
            shutdown,
            shutdown_tx: Some(shutdown_tx),
            workers,
        }
    }

    /// Single-threaded deterministic test runtime: spawns **zero** OS worker threads and drives
    /// spawned tasks inline via [`Runtime::step_all`] and [`Runtime::advance_and_step`].
    #[cfg(test)]
    pub(crate) fn simulated(clock: Arc<ManualClock>) -> Self {
        Self {
            executor: Arc::new(async_executor::Executor::new()),
            clock: clock.clone(),
            manual_clock: Some(clock),
            shutdown: Arc::new(AtomicBool::new(false)),
            shutdown_tx: None,
            workers: Vec::new(),
        }
    }

    /// Number of OS worker threads owned by this runtime (`0` for [`Runtime::simulated`]).
    #[cfg(test)]
    pub(crate) fn worker_count(&self) -> usize {
        self.workers.len()
    }

    /// Polls at most one ready task on the calling thread.
    #[cfg(test)]
    pub(crate) fn step_once(&self) -> bool {
        self.executor.try_tick()
    }

    /// Deterministically runs every ready task on the calling thread until no task can make
    /// progress, returning the number of ticks executed.
    #[cfg(test)]
    pub(crate) fn step_all(&self) -> usize {
        let mut steps = 0_usize;
        while self.executor.try_tick() {
            steps = steps.saturating_add(1);
        }
        steps
    }

    /// Steps ready tasks so pending timers register at the current time, advances the simulated
    /// [`ManualClock`] by `ms`, then drains all woken tasks deterministically on the calling
    /// thread.
    #[cfg(test)]
    pub(crate) fn advance_and_step(&self, ms: u64) -> usize {
        let clock = self
            .manual_clock
            .as_ref()
            .expect("advance_and_step requires Runtime::simulated");
        let mut steps = self.step_all();
        clock.advance(ms);
        steps = steps.saturating_add(self.step_all());
        steps
    }

    pub(crate) fn clock(&self) -> &Arc<dyn Clock> {
        &self.clock
    }

    /// This runtime's clock adapted to [`vtop_client::VtopClock`].
    pub(crate) fn vtop_clock(&self) -> Arc<dyn vtop_client::VtopClock> {
        Arc::new(CoreVtopClock(self.clock.clone()))
    }

    /// Current wall time in Unix milliseconds from this runtime's clock.
    pub(crate) fn now_ms(&self) -> i64 {
        self.clock.now_ms()
    }

    /// Sleeps for `ms` milliseconds on this runtime's clock.
    pub(crate) fn sleep(&self, ms: u64) -> Pin<Box<dyn Future<Output = ()> + Send>> {
        self.clock.sleep(ms)
    }

    /// Runs `fut` on this instance's executor in flow `flow`. Dropping the task cancels it at its
    /// next await; `.detach()` it to let it outlive the caller.
    pub(crate) fn spawn<T: Send + 'static>(
        &self,
        flow: &str,
        fut: impl Future<Output = T> + Send + 'static,
    ) -> async_executor::Task<T> {
        self.executor
            .spawn(fut.instrument(info_span!("task", flow)))
    }

    /// `fut`'s output, or [`TimedOut`] once `ms` pass on the clock first.
    pub(crate) async fn timeout<F: Future>(&self, ms: u64, fut: F) -> Result<F::Output, TimedOut> {
        futures_lite::future::or(async { Ok(fut.await) }, async {
            self.sleep(ms).await;
            Err(TimedOut)
        })
        .await
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::Release);
        if let Some(tx) = self.shutdown_tx.take() {
            tx.close();
        }
        let current = std::thread::current().id();
        for handle in self.workers.drain(..) {
            // Avoid self-join if the last Arc<Runtime> drops inside one of its own worker threads.
            if handle.thread().id() != current && handle.join().is_err() {
                warn!("runtime worker thread panicked");
            }
        }
    }
}

/// A clock that moves only on [`ManualClock::advance`], waking the sleeps it passes.
#[cfg(test)]
#[derive(Clone, Default)]
pub(crate) struct ManualClock {
    state: Arc<(Mutex<Manual>, Condvar)>,
}

#[cfg(test)]
#[derive(Default)]
struct Manual {
    /// Monotonic simulated milliseconds driving `sleep` timers.
    now: i64,
    /// Offset added to `now` for wall-clock reads (`now_ms`), allowing backwards/forwards wall
    /// jumps without stalling monotonic timers.
    wall_offset_ms: i64,
    next_sleep: u64,
    /// Pending sleeps by id: when each ends (monotonic ms) and who to wake.
    sleepers: BTreeMap<u64, (i64, Waker)>,
}

#[cfg(test)]
impl ManualClock {
    /// Starts wall time at `epoch_ms` while monotonic timer time begins at 0.
    pub(crate) fn at(epoch_ms: i64) -> Self {
        Self {
            state: Arc::new((
                Mutex::new(Manual {
                    wall_offset_ms: epoch_ms,
                    ..Manual::default()
                }),
                Condvar::new(),
            )),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Manual> {
        self.state.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Jumps wall-clock time backwards or forwards by `delta_ms` without perturbing monotonic
    /// `sleep` timers (modeling NTP / DST / user clock adjustments).
    pub(crate) fn jump_wall(&self, delta_ms: i64) {
        let mut state = self.lock();
        state.wall_offset_ms = state.wall_offset_ms.saturating_add(delta_ms);
    }

    pub(crate) fn advance(&self, ms: u64) {
        let due: Vec<_> = {
            let mut state = self.lock();
            state.now = state
                .now
                .saturating_add(i64::try_from(ms).unwrap_or(i64::MAX));
            let now = state.now;
            let ids: Vec<u64> = state
                .sleepers
                .iter()
                .filter(|(_, (at, _))| *at <= now)
                .map(|(id, _)| *id)
                .collect();
            ids.into_iter()
                .filter_map(|id| state.sleepers.remove(&id))
                .collect()
        };
        for (_, waker) in due {
            waker.wake();
        }
    }

    /// Blocks until `count` sleeps wait on this clock, so an advance can't land before them.
    pub(crate) fn wait_for_sleepers(&self, count: usize) {
        let (lock, changed) = &*self.state;
        let state = lock.lock().unwrap();
        drop(
            changed
                .wait_while(state, |state| state.sleepers.len() < count)
                .unwrap(),
        );
    }

    /// How many sleeps wait on this clock now.
    pub(crate) fn sleepers(&self) -> usize {
        self.lock().sleepers.len()
    }
}

#[cfg(test)]
impl Clock for ManualClock {
    fn now_ms(&self) -> i64 {
        let state = self.lock();
        state.now.saturating_add(state.wall_offset_ms)
    }

    fn sleep(&self, ms: u64) -> Pin<Box<dyn Future<Output = ()> + Send>> {
        let clock = self.clone();
        let (id, at) = {
            let mut state = self.lock();
            state.next_sleep += 1;
            (
                state.next_sleep,
                state
                    .now
                    .saturating_add(i64::try_from(ms).unwrap_or(i64::MAX)),
            )
        };
        Box::pin(ManualSleep { clock, id, at })
    }
}

/// One [`ManualClock::sleep`]; dropped before it ends, it stops counting as a sleeper.
#[cfg(test)]
struct ManualSleep {
    clock: ManualClock,
    id: u64,
    at: i64,
}

#[cfg(test)]
impl Future for ManualSleep {
    type Output = ();

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        let mut state = self.clock.lock();
        if state.now >= self.at {
            state.sleepers.remove(&self.id);
            return Poll::Ready(());
        }
        state
            .sleepers
            .insert(self.id, (self.at, cx.waker().clone()));
        drop(state);
        self.clock.state.1.notify_all();
        Poll::Pending
    }
}

#[cfg(test)]
impl Drop for ManualSleep {
    fn drop(&mut self) {
        // Poisoned only by a test already failing: skip rather than panic in a drop.
        if let Ok(mut state) = self.clock.state.0.lock() {
            state.sleepers.remove(&self.id);
        }
    }
}

#[cfg(test)]
mod tests;
