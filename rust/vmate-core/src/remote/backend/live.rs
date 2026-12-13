//! Live subscriptions ([`Core::live_watch`]) and the single `Runtime`-scheduled JWT renewal
//! coordinator that keeps watched queries authenticated.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::Duration;

use serde_json::Value;
use tracing::{info, warn};

use super::Backend;
use super::rpc::edge_error;
use crate::device::EdgeError;
use crate::{Core, Shared};
use convex_client::CallError;
use vmate_domain::policy::problem::CoreError;
use vmate_domain::policy::server_code::ServerCode;
use vmate_domain::server::LiveError;
use vmate_domain::server::LiveTopic;

/// Hears a [`Core::live_watch`], on the socket's threads.
pub trait LiveListener: Send + Sync {
    /// The server's data changed (and once at first): read it again.
    fn on_change(&self);
    /// The watch failed; what follows is in `error`.
    fn on_error(&self, error: LiveError);
}

impl From<EdgeError> for LiveError {
    fn from(error: EdgeError) -> Self {
        match error {
            EdgeError::Status {
                code:
                    ServerCode::Unauthenticated
                    | ServerCode::ServerError
                    | ServerCode::NotFound
                    | ServerCode::BadRequest,
                ..
            } => Self::Transient,
            EdgeError::Status {
                code: ServerCode::DeviceRemoved | ServerCode::NotInvited,
                message,
            } => Self::NoIdentity { message },
            error => Self::Stopped {
                message: error.message().to_string(),
            },
        }
    }
}

/// Invokes `listener.on_change()`, logging and absorbing any panic (including Kotlin throws).
fn tell_change(listener: &dyn LiveListener) {
    if catch_unwind(AssertUnwindSafe(|| listener.on_change())).is_err() {
        warn!(event = "live_change", "live listener failed");
    }
}

/// Invokes `listener.on_error(error)`, logging and absorbing any panic (including Kotlin throws).
fn tell_error(listener: &dyn LiveListener, error: LiveError) {
    if catch_unwind(AssertUnwindSafe(|| listener.on_error(error))).is_err() {
        warn!(event = "live_error", "live listener failed");
    }
}

pub(super) struct ActiveWatch {
    backend: Arc<dyn Backend>,
    id: u64,
    /// While any is held, the JWT is renewed before it runs out ([`Renewal`]). `None` for public
    /// topics ([`LiveTopic::is_public`]), which never hold or trigger JWT renewal.
    held: Option<Arc<()>>,
    shared: Weak<Shared>,
}

/// One [`Core::live_watch`]; follows only while the app is on screen (`Core::app_shown`), and
/// stopping or dropping it unsubscribes.
pub struct LiveWatch {
    pub(super) core: Weak<Core>,
    pub(super) flow: String,
    pub(super) topic: LiveTopic,
    pub(super) path: &'static str,
    pub(super) args: Value,
    pub(super) listener: Arc<dyn LiveListener>,
    pub(super) seen_jwt_epoch: Arc<AtomicU64>,
    pub(super) watch_gen: u64,
    pub(super) stopped: AtomicBool,
    pub(super) active: Mutex<Option<ActiveWatch>>,
}

impl LiveWatch {
    pub(super) fn subscribe(&self, core: &Arc<Core>) {
        if self.stopped.load(Ordering::Acquire) {
            return;
        }
        if self
            .active
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_some()
        {
            return;
        }
        let Ok(backend) = core.backend() else {
            return;
        };
        let held = if self.topic.is_public() {
            None
        } else {
            let held = Arc::new(());
            let start_run_id = {
                let mut state = core.shared.backend_state();
                state.renewal.watch(&held, &self.flow)
            };
            if let Some(run_id) = start_run_id {
                run_renewal_coordinator(Arc::downgrade(core), &core.shared, run_id);
            }
            Some(held)
        };
        let weak_core = Arc::downgrade(core);
        let renew_flow = self.flow.clone();
        let topic = self.topic;
        let path = self.path;
        let listener = self.listener.clone();
        let seen_jwt_epoch = self.seen_jwt_epoch.clone();
        let watch_gen = self.watch_gen;
        let on_update = move |update: Result<Value, CallError>| match update {
            Ok(_) => {
                if let Some(core) = weak_core.upgrade() {
                    let mut state = core.shared.backend_state();
                    let current = state.auth.stamp().jwt_epoch;
                    seen_jwt_epoch.store(current, Ordering::Relaxed);
                    state
                        .live_changes
                        .entry(topic)
                        .and_modify(|n| *n = n.saturating_add(1))
                        .or_insert(1);
                }
                tell_change(listener.as_ref());
            }
            Err(error) => {
                let error = edge_error(path, error);
                if !topic.is_public()
                    && let Some(core) = weak_core.upgrade()
                {
                    if error.is(&ServerCode::Unauthenticated) {
                        let failed_epoch = seen_jwt_epoch.load(Ordering::Relaxed);
                        core.on_jwt_rejected(Some(failed_epoch));
                        core.request_watch_renewal(&renew_flow, listener.clone());
                    }
                    // Removed on another phone: only act if this watch belongs to the current
                    // identity generation, so a late error never wipes a newer refresh token.
                    if error.is(&ServerCode::DeviceRemoved) {
                        if !core.on_device_removed(watch_gen) {
                            return;
                        }
                        warn!(path, gen = watch_gen, "this install was removed on the server");
                    }
                }
                tell_error(listener.as_ref(), LiveError::from(error));
            }
        };
        let id = backend.watch(path, self.args.clone(), Box::new(on_update));
        info!(path, "live watch");
        let installed = {
            let mut active = self.active.lock().unwrap_or_else(PoisonError::into_inner);
            if self.stopped.load(Ordering::Acquire) || !core.events.on_screen() || active.is_some()
            {
                false
            } else {
                *active = Some(ActiveWatch {
                    backend: backend.clone(),
                    id,
                    held: held.clone(),
                    shared: Arc::downgrade(&core.shared),
                });
                true
            }
        };
        if !installed {
            backend.unwatch(id);
            let had_held = held.is_some();
            drop(held);
            if had_held {
                core.shared.backend_state().renewal.poke();
            }
        }
    }

    pub(super) fn pause(&self) {
        let taken = self
            .active
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(active) = taken {
            active.backend.unwatch(active.id);
            let had_held = active.held.is_some();
            drop(active.held);
            if had_held && let Some(shared) = active.shared.upgrade() {
                shared.backend_state().renewal.poke();
            }
        }
    }

    pub(super) fn resume(&self) {
        if self.stopped.load(Ordering::Acquire) {
            return;
        }
        if let Some(core) = self.core.upgrade() {
            self.subscribe(&core);
        }
    }
}

impl LiveWatch {
    /// No more calls to its listener once the socket's queue drains.
    pub fn stop(&self) {
        self.stopped.store(true, Ordering::Release);
        self.pause();
    }
}

impl Drop for LiveWatch {
    fn drop(&mut self) {
        self.stop();
    }
}

impl Core {
    /// Coalesces an immediate watch renewal onto the single coordinator task.
    pub(super) fn request_watch_renewal(
        self: &Arc<Self>,
        flow: &str,
        listener: Arc<dyn LiveListener>,
    ) {
        let start_run_id = self
            .shared
            .backend_state()
            .renewal
            .request_now(flow, listener);
        if let Some(run_id) = start_run_id {
            run_renewal_coordinator(Arc::downgrade(self), &self.shared, run_id);
        }
    }
}

/// How often the live-watch renewal coordinator checks again while waiting.
const KEEP_CHECK: Duration = Duration::from_secs(30);
const KEEP_CHECK_MS: i64 = 30_000;
const POST_OK_COOLDOWN_MS: i64 = 1_000;

/// Phase of the single live-watch JWT renewal coordinator.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum RenewPhase {
    #[default]
    Idle,
    Scheduled,
    Renewing,
}

/// Next step decided by [`Renewal::decide`].
#[derive(Debug, Clone, PartialEq, Eq)]
enum RenewDecision {
    Run { flow: String },
    Wait { duration: Duration, signal: u64 },
    Stop,
}

/// Single `Runtime`-scheduled coordinator for proactive JWT renewal and coalesced watch
/// `unauthenticated` recovery, using [`crate::runtime::Clock`] and a capacity-1 wake channel.
pub(super) struct Renewal {
    wake_tx: async_channel::Sender<()>,
    wake_rx: async_channel::Receiver<()>,
    phase: RenewPhase,
    watched: Vec<Weak<()>>,
    /// Immediate renewal requested by one or more watches hearing `unauthenticated`.
    renew_now: bool,
    /// Flow id for the next renewal run.
    flow: String,
    /// Listeners waiting for the outcome of an immediate renewal (notified with `no_identity`
    /// only if no identity can be taken).
    pending: Vec<Arc<dyn LiveListener>>,
    /// Backoff deadline (runtime clock ms) after a transient renewal failure or recent success.
    retry_after_ms: Option<i64>,
    /// Bumped on every wakeup signal under the state lock so sleeps never miss a wake.
    signal: u64,
    /// Monotonic id of the active coordinator task so a cancelled old task never clobbers a new one.
    run_id: u64,
    /// True while the single coordinator task is active.
    running: bool,
    /// Active coordinator task; cancelled automatically when dropped with `Core`/`Shared`.
    task: Option<async_executor::Task<()>>,
}

impl Default for Renewal {
    fn default() -> Self {
        let (wake_tx, wake_rx) = async_channel::bounded(1);
        Self {
            wake_tx,
            wake_rx,
            phase: RenewPhase::Idle,
            watched: Vec::new(),
            renew_now: false,
            flow: String::new(),
            pending: Vec::new(),
            retry_after_ms: None,
            signal: 0,
            run_id: 0,
            running: false,
            task: None,
        }
    }
}

impl Renewal {
    fn bump_and_wake(&mut self) {
        self.signal = self.signal.saturating_add(1);
        #[expect(
            clippy::let_underscore_must_use,
            reason = "capacity-1 wake channel: Full means a wake is already pending"
        )]
        let _ = self.wake_tx.try_send(());
    }

    fn ensure_running(&mut self) -> Option<u64> {
        if self.phase == RenewPhase::Idle {
            self.phase = RenewPhase::Scheduled;
        }
        if !self.running {
            self.running = true;
            self.run_id = self.run_id.saturating_add(1);
            Some(self.run_id)
        } else {
            None
        }
    }

    /// Registers a held watch; returns `Some(run_id)` when the caller must start the coordinator task.
    pub(super) fn watch(&mut self, held: &Arc<()>, flow: &str) -> Option<u64> {
        self.watched.push(Arc::downgrade(held));
        if self.flow.is_empty() {
            self.flow = flow.to_owned();
        }
        let start = self.ensure_running();
        self.bump_and_wake();
        start
    }

    /// Requests an immediate coalesced renewal for a watch that heard `unauthenticated`; returns
    /// `Some(run_id)` when the caller must start the coordinator task.
    fn request_now(&mut self, flow: &str, listener: Arc<dyn LiveListener>) -> Option<u64> {
        self.renew_now = true;
        self.retry_after_ms = None;
        self.flow = flow.to_owned();
        if !self.pending.iter().any(|kept| Arc::ptr_eq(kept, &listener)) {
            self.pending.push(listener);
        }
        let start = self.ensure_running();
        self.bump_and_wake();
        start
    }

    /// Clears transient retry backoff and wakes the coordinator without spawning another task.
    pub(super) fn poke(&mut self) {
        self.retry_after_ms = None;
        self.bump_and_wake();
    }

    #[cfg(test)]
    pub(super) fn is_running(&self) -> bool {
        self.running
    }

    /// Cancels any running coordinator task (e.g. when [`Core`] drops) and returns it so the
    /// caller can drop it outside the backend state lock.
    pub(super) fn cancel(&mut self) -> Option<async_executor::Task<()>> {
        self.renew_now = false;
        self.retry_after_ms = None;
        self.pending.clear();
        self.phase = RenewPhase::Idle;
        self.running = false;
        self.bump_and_wake();
        self.task.take()
    }

    /// Pure decision for the coordinator loop's next step.
    fn decide(&mut self, due_ms: Option<i64>, now_ms: i64, clock_ms: i64) -> RenewDecision {
        self.watched.retain(|held| held.strong_count() > 0);
        if self.watched.is_empty() && !self.renew_now {
            self.phase = RenewPhase::Idle;
            self.retry_after_ms = None;
            self.pending.clear();
            self.running = false;
            return RenewDecision::Stop;
        }
        if self.renew_now {
            self.renew_now = false;
            self.retry_after_ms = None;
            self.phase = RenewPhase::Renewing;
            return RenewDecision::Run {
                flow: self.flow.clone(),
            };
        }
        if let Some(until_ms) = self.retry_after_ms {
            let left_ms = until_ms.saturating_sub(clock_ms);
            if left_ms > 0 && left_ms <= KEEP_CHECK_MS {
                self.phase = RenewPhase::Scheduled;
                return RenewDecision::Wait {
                    duration: Duration::from_millis(left_ms.unsigned_abs()),
                    signal: self.signal,
                };
            }
            // Elapsed or clock jumped backwards past the maximum backoff window.
            self.retry_after_ms = None;
        }
        if let Some(wait) = renew_in(due_ms, now_ms) {
            self.phase = RenewPhase::Scheduled;
            RenewDecision::Wait {
                duration: wait,
                signal: self.signal,
            }
        } else {
            self.phase = RenewPhase::Renewing;
            RenewDecision::Run {
                flow: self.flow.clone(),
            }
        }
    }

    /// Records the outcome of a renewal attempt; returns listeners to notify with `no_identity`
    /// when the coordinator stops for lack of identity.
    fn finish(
        &mut self,
        result: &Result<(), CoreError>,
        clock_ms: i64,
    ) -> (bool, Vec<Arc<dyn LiveListener>>) {
        let pending = std::mem::take(&mut self.pending);
        match result {
            Ok(()) => {
                self.retry_after_ms = Some(clock_ms.saturating_add(POST_OK_COOLDOWN_MS));
                self.phase = RenewPhase::Scheduled;
                (false, Vec::new())
            }
            Err(
                CoreError::NotSignedIn
                | CoreError::ConsentDenied
                | CoreError::RegnoNotShared
                | CoreError::NotInvited { .. },
            ) => {
                self.renew_now = false;
                self.retry_after_ms = None;
                self.phase = RenewPhase::Idle;
                self.running = false;
                (true, pending)
            }
            Err(_) => {
                self.retry_after_ms = Some(clock_ms.saturating_add(KEEP_CHECK_MS));
                self.phase = RenewPhase::Scheduled;
                (false, Vec::new())
            }
        }
    }
}

/// Ensures `renewal.running` is never left stuck true if the coordinator task exits, cancels, or
/// unwinds unexpectedly. Holds a `Weak<Shared>` so the task never forms a strong reference cycle
/// with `Shared -> backend -> renewal -> task`.
struct RunningGuard {
    shared: Weak<Shared>,
    run_id: u64,
}

impl Drop for RunningGuard {
    fn drop(&mut self) {
        if let Some(shared) = self.shared.upgrade() {
            let mut state = shared.backend_state();
            if state.renewal.run_id == self.run_id {
                state.renewal.phase = RenewPhase::Idle;
                state.renewal.running = false;
            }
        }
    }
}

/// Runs the single live-watch JWT renewal coordinator task on `shared.runtime` until no watches
/// remain, no identity is available, or the [`Core`] is dropped.
pub(super) fn run_renewal_coordinator(core: Weak<Core>, shared: &Arc<Shared>, run_id: u64) {
    let runtime = shared.runtime.clone();
    let weak_shared = Arc::downgrade(shared);
    let clock = shared.runtime.clock().clone();
    let task = runtime.spawn("convex-keep-jwt", async move {
        let _guard = RunningGuard {
            shared: weak_shared.clone(),
            run_id,
        };
        loop {
            let Some(strong) = core.upgrade() else {
                return;
            };
            let Some(task_shared) = weak_shared.upgrade() else {
                return;
            };
            let now_ms = strong.server_now_ms();
            let clock_ms = clock.now_ms();
            let (decision, wake_rx) = {
                let mut state = task_shared.backend_state();
                let due = state.auth.renew_due_ms();
                (
                    state.renewal.decide(due, now_ms, clock_ms),
                    state.renewal.wake_rx.clone(),
                )
            };
            match decision {
                RenewDecision::Stop => return,
                RenewDecision::Wait { duration, signal } => {
                    // Drop strong Core and Shared references before sleeping so Core/Shared can
                    // drop immediately without waiting for the sleep timer.
                    drop(strong);
                    // Drain any stale wake, then recheck `signal` under lock so no wake is lost.
                    while wake_rx.try_recv().is_ok() {}
                    let still_same_signal = task_shared.backend_state().renewal.signal == signal;
                    drop(task_shared);
                    if still_same_signal {
                        let wait_ms = u64::try_from(duration.as_millis()).unwrap_or(u64::MAX);
                        futures_lite::future::or(clock.sleep(wait_ms), async {
                            #[expect(
                                clippy::let_underscore_must_use,
                                reason = "channel closure simply ends the wait"
                            )]
                            let _ = wake_rx.recv().await;
                        })
                        .await;
                    }
                }
                RenewDecision::Run { flow } => {
                    let renewed = strong.identity(&flow, "live watch renewal", false).await;
                    match &renewed {
                        Ok(()) => {}
                        Err(
                            CoreError::NotSignedIn
                            | CoreError::ConsentDenied
                            | CoreError::RegnoNotShared
                            | CoreError::NotInvited { .. },
                        ) => {
                            info!("live watches: no identity, stops following");
                        }
                        Err(error) => warn!(%error, "live watches: no new jwt"),
                    }
                    let (stop, notify) = task_shared
                        .backend_state()
                        .renewal
                        .finish(&renewed, clock.now_ms());
                    drop(strong);
                    drop(task_shared);
                    for listener in notify {
                        tell_error(
                            listener.as_ref(),
                            LiveError::NoIdentity {
                                message: "Sign in again to get live updates.".into(),
                            },
                        );
                    }
                    if stop {
                        return;
                    }
                }
            }
        }
    });
    let mut state = shared.backend_state();
    if state.renewal.run_id == run_id && state.renewal.running {
        let old = state.renewal.task.replace(task);
        drop(state);
        drop(old);
    } else {
        drop(state);
        drop(task);
    }
}

/// How long the coordinator waits before checking again, for a JWT due for renewal at `due`
/// (none held: at once) at `now` (both unix ms); None: renew now.
fn renew_in(due: Option<i64>, now: i64) -> Option<Duration> {
    let left = due? - now;
    (left > 0).then(|| Duration::from_millis(left.unsigned_abs()).min(KEEP_CHECK))
}

#[cfg(test)]
mod tests;
