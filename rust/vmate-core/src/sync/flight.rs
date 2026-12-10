//! One run per key at a time on the core's executor.
//!
//! A caller that goes away doesn't cancel its run (it lowers the run's waiter count in
//! [`FetchQueue`]), and one that comes back for the same key joins the running or waiting run, or
//! learns that one just succeeded ([`Flight::succeeded_within`]). At most `fetch_lanes` runs go at
//! once, 1 on a slow link ([`Flight::slow_link`]). Waiting runs are ordered by [`FetchQueue`]'s
//! live numeric priority (source, user ask, on-screen, waiters, age), recomputed on every event;
//! ties break by oldest, then ticket id. A waiting run is never cancelled by navigation; one that
//! is automatic, has a cached copy, is off screen and has waited over `queue_drop_ms` is dropped
//! instead ([`FlightError::Dropped`]). A running one always finishes; only [`Flight::cancel_all`]
//! (sign-out) stops it. The decisions are [`FetchQueue`]'s; this is the thin driver.
//!
//! Every VTOP request goes through [`Flight::request`] ([`crate::Core::page`]), so callers that
//! ask for the same page at once share one request whoever they are. A caller that needs more
//! around its page (the page watch's status, sync's timeout, the sweep's batch) starts its own run
//! under the page's key; the requests inside it run in it ([`Held`]) rather than queue again, and
//! the value each brings is kept on the run for a caller that joins it from [`Flight::request`].

use std::any::Any;
use std::cell::RefCell;
use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::task::{Context, Poll};

use futures::FutureExt;
use futures::channel::oneshot;
use futures::future::{BoxFuture, Shared};

use crate::runtime::Runtime;
use vmate_domain::policy::problem::CoreError;
use vmate_domain::policy::queue::RunKey;
use vmate_domain::policy::queue::{
    FetchQueue, Outcome as QueueOutcome, QueueConfig, QueueEffect, QueueEvent, RunSource, Ticket,
};

/// Why a run gave no value. `Dropped` and `Cancelled` are the queue's, not VTOP's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum FlightError {
    /// The work failed.
    Failed(CoreError),
    /// It waited off screen too long and never ran.
    Dropped,
    /// Sign-out cancelled it.
    Cancelled,
}

/// How a run is queued. `source`: what asked for it (sets default base priority); `priority`:
/// optional explicit base priority overriding `source`; `user`: the student asked (high priority
/// bonus, never dropped); `has_cache`: the page has a copy to keep showing if this one is dropped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct RunOpts {
    pub(crate) source: RunSource,
    pub(crate) user: bool,
    pub(crate) has_cache: bool,
    pub(crate) priority: Option<i64>,
}

impl Default for RunOpts {
    fn default() -> Self {
        Self {
            source: RunSource::Screen,
            user: true,
            has_cache: false,
            priority: None,
        }
    }
}

/// What a run brought: its work's value and those of the requests made inside it.
type Values = Arc<Mutex<Vec<Arc<dyn Any + Send + Sync>>>>;

type Outcome = Shared<BoxFuture<'static, Result<Values, FlightError>>>;

/// The first value of type `T` in `values`.
fn value<T: Clone + 'static>(values: &Values) -> Option<T> {
    lock(values)
        .iter()
        .find_map(|value| value.downcast_ref::<T>().cloned())
}

/// The run a task is polled in, if any, and how the requests it makes queue.
#[derive(Clone, Default)]
struct Ctx {
    opts: RunOpts,
    /// Shared with the active [`Handle`] so joining with `user = true` promotes the running task.
    user_promoted: Option<Arc<AtomicBool>>,
    held: Option<Held>,
}

/// A run being polled: requests inside it run in it (they would wait for it, or for a lane it
/// holds, otherwise).
#[derive(Clone)]
struct Held {
    key: RunKey,
    values: Values,
}

thread_local! {
    /// The [`Ctx`] of the task being polled on this thread.
    static CTX: RefCell<Option<Ctx>> = const { RefCell::new(None) };
}

/// Runs `work` with requests made in it queued with `opts` (a background job's own fetches).
pub(crate) async fn asking<F: Future>(opts: RunOpts, work: F) -> F::Output {
    let held = CTX.with_borrow(|ctx| ctx.as_ref().and_then(|ctx| ctx.held.clone()));
    crate::runtime::scoped(
        &CTX,
        Ctx {
            opts,
            user_promoted: None,
            held,
        },
        work,
    )
    .await
}

/// Whether the task being polled is an automatic (non-user) screen refresh over cached data.
/// Joining that run with `user = true` flips it to `false` immediately.
pub(crate) fn is_passive_cached_screen() -> bool {
    CTX.with_borrow(|ctx| {
        ctx.as_ref().is_some_and(|ctx| {
            let user = ctx.opts.user
                || ctx
                    .user_promoted
                    .as_ref()
                    .is_some_and(|flag| flag.load(Ordering::Relaxed));
            ctx.opts.source == RunSource::Screen && !user && ctx.opts.has_cache
        })
    })
}

/// Decrements a run's waiter count in [`FetchQueue`] when the caller stops waiting on its [`Run`].
struct WaiterGuard {
    inner: Weak<Inner>,
    ticket_id: u64,
    key: RunKey,
}

impl Drop for WaiterGuard {
    fn drop(&mut self) {
        if let Some(inner) = self.inner.upgrade() {
            inner.dispatch(QueueEvent::Leave {
                ticket_id: self.ticket_id,
                key: self.key.clone(),
            });
        }
    }
}

/// Future for one caller's [`Run`] result; holds its [`WaiterGuard`] until dropped (clones share
/// the same guard so one caller polling/cloning its own future counts as one waiter).
#[derive(Clone)]
pub(crate) struct RunResult<T: Clone> {
    outcome: Outcome,
    _waiter: Arc<WaiterGuard>,
    _type: std::marker::PhantomData<fn() -> T>,
}

impl<T: Clone + 'static> RunResult<T> {
    fn new(outcome: Outcome, inner: Weak<Inner>, ticket_id: u64, key: RunKey) -> Self {
        Self {
            _type: std::marker::PhantomData,
            outcome,
            _waiter: Arc::new(WaiterGuard {
                inner,
                ticket_id,
                key,
            }),
        }
    }
}

impl<T: Clone + 'static> RunResult<T> {
    /// The run's value of type `T`; None when it brought none (another kind of run of the key).
    async fn value(self) -> Result<Option<T>, FlightError> {
        let values = self.outcome.clone().await?;
        Ok(value(&values))
    }
}

impl<T: Clone + 'static> Future for RunResult<T> {
    type Output = Result<T, FlightError>;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        // A key's runs bring one type; another is a bug: it fails.
        Pin::new(&mut self.outcome)
            .poll(cx)
            .map(|outcome| outcome.and_then(|values| value(&values).ok_or(FlightError::Cancelled)))
    }
}

/// The run for a key, started in `flow`; `joined` when it was already running or waiting;
/// `started` ends true when it gets a lane, false when it is dropped or cancelled first.
pub(crate) struct Run<T: Clone> {
    pub(crate) ticket_id: u64,
    pub(crate) result: RunResult<T>,
    pub(crate) flow: String,
    pub(crate) joined: bool,
    pub(crate) started: Shared<BoxFuture<'static, bool>>,
}

/// Side effects produced by [`Flight::prepare`] (waking a started task, logging queue lines,
/// notifying test join watchers); run outside caller locks via [`PendingActs::perform`].
#[must_use]
pub(crate) struct PendingActs {
    inner: Arc<Inner>,
    acts: Vec<Act>,
}

impl PendingActs {
    pub(crate) fn perform(self) {
        self.inner.perform(self.acts);
    }
}

/// Writes one `fetch.queue` line: message, flow and fields.
pub(crate) type QueueLog = Arc<dyn Fn(&str, &str, &[(&'static str, String)]) + Send + Sync>;

struct Handle {
    go: Option<oneshot::Sender<bool>>,
    task: Option<async_executor::Task<()>>,
    result: Outcome,
    started: Shared<BoxFuture<'static, bool>>,
    user_promoted: Arc<AtomicBool>,
}

#[derive(Default)]
struct State {
    queue: FetchQueue,
    /// Told when the pages holding a lane change ([`Flight::watch_running`]).
    watchers: Vec<async_channel::Sender<()>>,
    /// The runs by ticket id, until they end.
    handles: HashMap<u64, Handle>,
    /// Test-only: told when a caller joins an active run of `key`.
    #[cfg(test)]
    join_watchers: HashMap<RunKey, Vec<async_channel::Sender<()>>>,
}

struct Inner {
    state: Mutex<State>,
    runtime: Arc<Runtime>,
    config: Arc<dyn Fn() -> QueueConfig + Send + Sync>,
    log: QueueLog,
}

#[derive(Clone)]
pub(crate) struct Flight {
    inner: Arc<Inner>,
}

/// What [`Inner::step`] decided, with the handle parts each effect needs, done outside the lock.
enum Act {
    Go(oneshot::Sender<bool>),
    Drop(
        Option<oneshot::Sender<bool>>,
        Option<async_executor::Task<()>>,
    ),
    Cancel(
        Option<oneshot::Sender<bool>>,
        Option<async_executor::Task<()>>,
    ),
    Log(&'static str, String, Vec<(&'static str, String)>),
    #[cfg(test)]
    Joined(Vec<async_channel::Sender<()>>),
}

impl Flight {
    pub(crate) fn new(
        runtime: Arc<Runtime>,
        config: Arc<dyn Fn() -> QueueConfig + Send + Sync>,
        log: QueueLog,
    ) -> Self {
        Self {
            inner: Arc::new(Inner {
                state: Mutex::default(),
                runtime,
                config,
                log,
            }),
        }
    }

    /// Registers a run under `key` (joining an active run or enqueueing `work`) purely in memory,
    /// returning the [`Run`] and its deferred side effects ([`PendingActs`]). Callers that must
    /// update their own state atomically with queue registration call `prepare` under their lock
    /// and [`PendingActs::perform`] after releasing it.
    pub(crate) fn prepare<T: Clone + Send + Sync + 'static>(
        &self,
        key: RunKey,
        flow: &str,
        opts: RunOpts,
        work: impl Future<Output = Result<T, CoreError>> + Send + 'static,
    ) -> (Run<T>, PendingActs) {
        let inner = &self.inner;
        let (ticket_id, outcome, started, run_flow, joined, acts) = {
            let mut state = inner.lock();
            if let Some(t) = state.queue.active(&key).cloned() {
                let existing = state.handles.get(&t.id).map(|handle| {
                    if opts.user {
                        handle.user_promoted.store(true, Ordering::Relaxed);
                    }
                    (handle.result.clone(), handle.started.clone())
                });
                if let Some((outcome, started)) = existing {
                    #[cfg_attr(
                        not(test),
                        expect(unused_mut, reason = "test join watchers append Act::Joined")
                    )]
                    let mut acts = inner.step(
                        &mut state,
                        QueueEvent::Join {
                            key: key.clone(),
                            source: opts.source,
                            priority: opts.priority,
                            user: opts.user,
                        },
                    );
                    #[cfg(test)]
                    if let Some(watchers) = state.join_watchers.get_mut(&key) {
                        watchers.retain(|watcher| !watcher.is_closed());
                        if !watchers.is_empty() {
                            acts.push(Act::Joined(watchers.clone()));
                        }
                    }
                    (t.id, outcome, started, t.flow, true, acts)
                } else {
                    Self::enqueue(inner, &mut state, key.clone(), flow, opts, work)
                }
            } else {
                Self::enqueue(inner, &mut state, key.clone(), flow, opts, work)
            }
        };
        (
            Run {
                ticket_id,
                result: RunResult::new(outcome, Arc::downgrade(inner), ticket_id, key),
                flow: run_flow,
                joined,
                started,
            },
            PendingActs {
                inner: inner.clone(),
                acts,
            },
        )
    }

    /// The running or waiting run of `key`, else `work` queued now in `flow`.
    pub(crate) fn start<T: Clone + Send + Sync + 'static>(
        &self,
        key: RunKey,
        flow: &str,
        opts: RunOpts,
        work: impl Future<Output = Result<T, CoreError>> + Send + 'static,
    ) -> Run<T> {
        let (run, acts) = self.prepare(key, flow, opts, work);
        acts.perform();
        run
    }

    /// `make()`'s value under `key`: run in the run this task is in when that is `key`'s or
    /// holds a lane, else queued with this task's [`asking`] options (the student's by default),
    /// joining a run of `key` going already.
    pub(crate) async fn request<T, F, W>(
        &self,
        key: RunKey,
        flow: &str,
        make: F,
    ) -> Result<T, CoreError>
    where
        T: Clone + Send + Sync + 'static,
        F: Fn() -> W,
        W: Future<Output = Result<T, CoreError>> + Send + 'static,
    {
        let ctx = CTX.with_borrow(Clone::clone).unwrap_or_default();
        if let Some(held) = ctx
            .held
            .filter(|held| held.key == key || held.key.uses_lane())
        {
            let value = Box::pin(make()).await?;
            if held.key == key {
                lock(&held.values).push(Arc::new(value.clone()));
            }
            return Ok(value);
        }
        // A run of `key` that brought no `T` (a page watch's whose page made other requests)
        // ended: this one runs next.
        for _ in 0..2 {
            match self
                .start(key.clone(), flow, ctx.opts, make())
                .result
                .value()
                .await
            {
                Ok(Some(value)) => return Ok(value),
                Ok(None) => {}
                Err(FlightError::Failed(error)) => return Err(error),
                Err(FlightError::Cancelled) => return Err(CoreError::NotSignedIn),
                Err(FlightError::Dropped) => {
                    return Err(CoreError::Other {
                        reason: "dropped while waiting".into(),
                    });
                }
            }
        }
        Box::pin(make()).await
    }

    fn enqueue<T: Clone + Send + Sync + 'static>(
        inner: &Arc<Inner>,
        state: &mut State,
        key: RunKey,
        flow: &str,
        opts: RunOpts,
        work: impl Future<Output = Result<T, CoreError>> + Send + 'static,
    ) -> (
        u64,
        Outcome,
        Shared<BoxFuture<'static, bool>>,
        String,
        bool,
        Vec<Act>,
    ) {
        let ticket = Ticket {
            id: state.queue.next_id(),
            key,
            flow: flow.into(),
            source: opts.source,
            priority: opts.priority,
            user: opts.user,
            has_cache: opts.has_cache,
            waiters: 1,
            at: inner.runtime.clock().now_ms(),
            logged: false,
        };
        let ticket_id = ticket.id;
        let (go, go_rx) = oneshot::channel::<bool>();
        let (done, done_rx) = oneshot::channel::<Result<Values, FlightError>>();
        // Some(true): a lane; Some(false): dropped; None: cancelled (the sender went).
        let go_rx = go_rx.map(Result::ok).boxed().shared();
        let started: Shared<BoxFuture<'static, bool>> =
            go_rx.clone().map(|go| go == Some(true)).boxed().shared();
        let outcome: Outcome = done_rx
            .map(|outcome| outcome.unwrap_or(Err(FlightError::Cancelled)))
            .boxed()
            .shared();
        let user_promoted = Arc::new(AtomicBool::new(opts.user));
        let task = inner.runtime.spawn(flow, {
            let inner = inner.clone();
            let (id, key, flow) = (ticket.id, ticket.key.clone(), ticket.flow.clone());
            let held = Held {
                key: key.clone(),
                values: Values::default(),
            };
            let ctx = Ctx {
                opts,
                user_promoted: Some(user_promoted.clone()),
                held: Some(held.clone()),
            };
            async move {
                // A cancel can land while this poll runs, so it is told apart from a drop.
                let outcome = match go_rx.await {
                    Some(true) => crate::runtime::scoped(&CTX, ctx, work)
                        .await
                        .map(|value| {
                            // `()` too: a caller that only waits for the run (a page watch that
                            // joined a request) is told it ran.
                            lock(&held.values).extend([
                                Arc::new(value) as Arc<dyn Any + Send + Sync>,
                                Arc::new(()),
                            ]);
                            held.values
                        })
                        .map_err(FlightError::Failed),
                    Some(false) => Err(FlightError::Dropped),
                    None => Err(FlightError::Cancelled),
                };
                let queue_outcome = match &outcome {
                    Ok(_) => QueueOutcome::Succeeded,
                    Err(FlightError::Failed(
                        CoreError::Offline | CoreError::VtopUnavailable { .. },
                    )) => QueueOutcome::Offline,
                    Err(_) => QueueOutcome::Failed,
                };
                // The queue first, so a caller that has the outcome sees the key settled.
                inner.finished(id, key, flow, queue_outcome);
                #[expect(
                    clippy::let_underscore_must_use,
                    reason = "every caller may have gone; the run still counts"
                )]
                let _ = done.send(outcome);
            }
        });
        state.handles.insert(
            ticket.id,
            Handle {
                go: Some(go),
                task: Some(task),
                result: outcome.clone(),
                started: started.clone(),
                user_promoted,
            },
        );
        let acts = inner.step(state, QueueEvent::Start(ticket));
        (ticket_id, outcome, started, flow.into(), false, acts)
    }

    /// A screen showing `page` came (`on`) or went; its waiting runs move up or down.
    pub(crate) fn shown(&self, page: &str, on: bool) {
        self.inner.dispatch(QueueEvent::Shown {
            page: page.into(),
            on,
        });
    }

    /// A page fetch in `flow` took `ms`: sets the lanes.
    pub(crate) fn fetched(&self, flow: &str, ms: i64) {
        self.inner.dispatch(QueueEvent::Fetched {
            flow: flow.into(),
            ms,
        });
    }

    /// Whether a run of `key` is going on or waiting for a lane.
    pub(crate) fn is_running(&self, key: &RunKey) -> bool {
        self.inner.lock().queue.active(key).is_some()
    }

    /// Whether a screen shows `page`.
    pub(crate) fn is_shown(&self, page: &str) -> bool {
        self.inner.lock().queue.is_shown(page)
    }

    /// Whether `key`'s last run succeeded at most `ms` ago.
    pub(crate) fn succeeded_within(&self, key: &RunKey, ms: i64) -> bool {
        let now = self.inner.runtime.clock().now_ms();
        self.inner.lock().queue.succeeded_within(key, ms, now)
    }

    /// Most of the last few fetches took over `slow_fetch_ms`.
    pub(crate) fn slow_link(&self) -> bool {
        let config = (self.inner.config)();
        self.inner.lock().queue.slow(config)
    }

    /// Pages of the runs holding a lane, oldest first ("Waiting for Attendance to finish").
    pub(crate) fn running_pages(&self) -> Vec<String> {
        self.inner.lock().queue.running_pages()
    }

    /// Told (with nothing) each time [`Flight::running_pages`] changes, until dropped.
    pub(crate) fn watch_running(&self) -> async_channel::Receiver<()> {
        let (watcher, changes) = async_channel::bounded(1);
        self.inner.lock().watchers.push(watcher);
        changes
    }

    /// Test-only: told each time a caller joins an active run of `key`.
    #[cfg(test)]
    pub(crate) fn watch_joined(&self, key: &RunKey) -> async_channel::Receiver<()> {
        let (watcher, joined) = async_channel::bounded(1);
        self.inner
            .lock()
            .join_watchers
            .entry(key.clone())
            .or_default()
            .push(watcher);
        joined
    }

    /// Test-only: current waiter count for `key`'s active run, if any.
    #[cfg(test)]
    pub(crate) fn waiters(&self, key: &RunKey) -> Option<u32> {
        self.inner.lock().queue.active(key).map(|t| t.waiters)
    }

    /// Test-only: number of active (running or queued) flight handles.
    #[cfg(test)]
    pub(crate) fn active_count(&self) -> usize {
        self.inner.lock().handles.len()
    }

    /// Test-only: number of live `watch_running` channels retained.
    #[cfg(test)]
    pub(crate) fn watcher_count(&self) -> usize {
        self.inner.lock().watchers.len()
    }

    /// Cancels every run, waiting ones too, and forgets which succeeded (sign-out).
    pub(crate) fn cancel_all(&self) {
        self.inner.dispatch(QueueEvent::CancelAll);
    }
}

fn lock(values: &Values) -> std::sync::MutexGuard<'_, Vec<Arc<dyn Any + Send + Sync>>> {
    values.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Inner {
    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn dispatch(&self, event: QueueEvent) {
        let acts = {
            let mut state = self.lock();
            self.step(&mut state, event)
        };
        self.perform(acts);
    }

    /// Run `id` ended by itself: its handle goes (the task, already ending, is let go).
    fn finished(&self, id: u64, key: RunKey, flow: String, outcome: QueueOutcome) {
        let acts = {
            let mut state = self.lock();
            if let Some(task) = state
                .handles
                .remove(&id)
                .and_then(|mut handle| handle.task.take())
            {
                task.detach();
            }
            self.step(
                &mut state,
                QueueEvent::Finished {
                    ticket_id: id,
                    key,
                    flow,
                    outcome,
                },
            )
        };
        self.perform(acts);
    }

    /// `event` applied to the queue; its effects with their runs' parts, for [`Inner::perform`].
    fn step(&self, state: &mut State, event: QueueEvent) -> Vec<Act> {
        let now = self.runtime.clock().now_ms();
        let before = state.queue.running_pages();
        let next = std::mem::take(&mut state.queue).next(event, now, (self.config)());
        state.queue = next.queue;
        if state.queue.running_pages() != before {
            // Bounded(1): Full means the watcher already has a pending wake; Closed means it went.
            state.watchers.retain(|watcher| {
                !matches!(
                    watcher.try_send(()),
                    Err(async_channel::TrySendError::Closed(()))
                )
            });
        }
        next.effects
            .into_iter()
            .filter_map(|effect| match effect {
                QueueEffect::Go(id) => state
                    .handles
                    .get_mut(&id)
                    .and_then(|handle| handle.go.take())
                    .map(Act::Go),
                QueueEffect::Drop(id) => state
                    .handles
                    .remove(&id)
                    .map(|mut handle| Act::Drop(handle.go.take(), handle.task.take())),
                QueueEffect::Cancel(id) => state
                    .handles
                    .remove(&id)
                    .map(|mut handle| Act::Cancel(handle.go.take(), handle.task.take())),
                QueueEffect::Log { msg, flow, fields } => Some(Act::Log(msg, flow, fields)),
            })
            .collect()
    }

    /// Outside the lock: a run resumed here may start work that comes back to the queue.
    fn perform(&self, acts: Vec<Act>) {
        for act in acts {
            match act {
                Act::Go(go) => {
                    #[expect(
                        clippy::let_underscore_must_use,
                        reason = "a run whose task is gone has nobody to start"
                    )]
                    let _ = go.send(true);
                }
                Act::Drop(go, task) => {
                    if let Some(go) = go {
                        #[expect(
                            clippy::let_underscore_must_use,
                            reason = "a run whose task is gone has nobody to tell"
                        )]
                        let _ = go.send(false);
                    }
                    // It ends by itself with Dropped.
                    if let Some(task) = task {
                        task.detach();
                    }
                }
                // Dropping the task (and its go) cancels it; its callers get Cancelled.
                Act::Cancel(go, task) => {
                    drop(task);
                    drop(go);
                }
                Act::Log(msg, flow, fields) => (self.log)(msg, &flow, &fields),
                #[cfg(test)]
                Act::Joined(watchers) => {
                    for watcher in watchers {
                        #[expect(
                            clippy::let_underscore_must_use,
                            reason = "bounded(1) test signal: Full means already notified, Closed means dropped"
                        )]
                        let _ = watcher.try_send(());
                    }
                }
            }
        }
    }
}
