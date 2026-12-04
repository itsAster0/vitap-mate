//! The open-app stale refresher: a port of Kotlin's `StaleSweep`.
//!
//! After a quick page fetch (the session is live and the network good), at most once every
//! `SweepCooldown` minutes, while the app is shown and Auto Refresh is on, pages not on screen
//! that are older than `SweepMaxAge` hours are fetched: attendance, timetable, marks, exams and
//! the semester list as one batch (one round trip on the Server and UDP routes,
//! [`Core::fetch_pages`]), then the calendar when a day old, then mismatched attendance histories
//! one at a time. It doesn't start on a slow link, waits while anything else talks to VTOP plus
//! [`QUIET_MS`], takes [`super::Flight`]'s lanes at the lowest priority and stops at the first
//! failure, slow or dropped page so it never competes with the student.
//! Flow `sync.stale`, log src `sync.stale`.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use futures::FutureExt;
use futures::channel::oneshot;
use futures::future::{BoxFuture, Shared};

use super::flight::{FlightError, RunOpts};
use super::freshness::{FlowRun, flow_id, log, report_background_problem};
use crate::Core;
use crate::remote::route::batch::PageFetched;
use vmate_domain::policy::page_state::PageId;
use vmate_domain::policy::problem::CoreError;
use vmate_domain::policy::queue::RunKey;
use vmate_domain::policy::queue::RunSource;
use vmate_domain::policy::settings_rows::TunableKey;

/// After the student's requests finish, wait this long in case more follow.
pub(crate) const QUIET_MS: u64 = 2_000;

/// One page eligible for the sweep's batch step, in fetch order: a page, or the semester list
/// (None, [`RunKey::Semesters`]).
#[derive(Clone, Copy)]
struct BatchCandidate(Option<PageId>);

impl BatchCandidate {
    fn id(self) -> &'static str {
        self.0.map_or("semesters", PageId::name)
    }

    /// Its name in [`Core::fetch_pages`].
    fn engine_name(self) -> &'static str {
        self.0
            .and_then(crate::page_watch::spec_name)
            .unwrap_or(vtop_core::spec::SEMESTERS.name)
    }

    fn run_key(self, semester: Option<String>) -> RunKey {
        match self.0 {
            Some(page) => RunKey::Page {
                page,
                item: String::new(),
                semester,
            },
            None => RunKey::Semesters { semester },
        }
    }
}

const BATCH_CANDIDATES: [BatchCandidate; 5] = [
    BatchCandidate(Some(PageId::Attendance)),
    BatchCandidate(Some(PageId::Timetable)),
    BatchCandidate(Some(PageId::Marks)),
    BatchCandidate(Some(PageId::Exams)),
    BatchCandidate(None),
];

/// How far a sweep got: on to the next page, or stopped for a reason.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Step {
    Continue,
    Stop(String),
}

/// Cache reads and VTOP fetches for [`Sweep`]; mocked in tests.
pub(crate) trait SweepSource: Send + Sync {
    /// Engine names [`Core::fetch_pages`] accepts (`batched_pages()`).
    fn batched_pages(&self) -> Vec<String>;
    /// Cached `updated_at` (unix seconds) of a batch page (`attendance`, `timetable`, `marks`,
    /// `exams`, `semesters`).
    fn cached_at(&self, flow: &str, id: &str) -> Option<i64>;
    /// Fetches the given engine page names in one batch, returning each page's outcome.
    fn fetch_pages(
        &self,
        flow: String,
        names: Vec<String>,
    ) -> BoxFuture<'static, Result<Vec<PageFetched>, CoreError>>;
    /// The picked semester id from `semester.json`, if valid.
    fn selected_semester(&self) -> Option<String>;
    /// Refreshes `semester`'s academic calendar if old (`anyway = true`, src `"sync"`).
    fn refresh_calendar(&self, semester: String) -> BoxFuture<'static, bool>;
    /// Course keys whose attendance history is missing or behind the summary.
    fn mismatched_attendance_details(&self, flow: &str) -> Vec<String>;
    /// Fetches one course's attendance history.
    fn fetch_attendance_detail(
        &self,
        flow: String,
        key: String,
    ) -> BoxFuture<'static, Result<(), CoreError>>;
}

struct CoreSweep(Arc<Core>);

impl SweepSource for CoreSweep {
    fn batched_pages(&self) -> Vec<String> {
        crate::remote::route::batch::batched_pages()
    }

    fn cached_at(&self, flow: &str, id: &str) -> Option<i64> {
        match BATCH_CANDIDATES.into_iter().find(|c| c.id() == id)?.0 {
            Some(page) => crate::page_watch::cached(page, &self.0, flow, "").map(|v| v.updated_at),
            None => self.0.cached_semesters(flow.into()).map(|v| v.updated_at),
        }
    }

    fn fetch_pages(
        &self,
        flow: String,
        names: Vec<String>,
    ) -> BoxFuture<'static, Result<Vec<PageFetched>, CoreError>> {
        let core = self.0.clone();
        async move { core.fetch_pages(flow, names).await }.boxed()
    }

    fn selected_semester(&self) -> Option<String> {
        self.0.selected_semester()
    }

    fn refresh_calendar(&self, semester: String) -> BoxFuture<'static, bool> {
        let core = self.0.clone();
        async move {
            core.schedule
                .freshness
                .calendar_if_old(&core, &semester, "sync", true)
                .await
        }
        .boxed()
    }

    fn mismatched_attendance_details(&self, flow: &str) -> Vec<String> {
        self.0.mismatched_attendance_details(flow.to_owned())
    }

    fn fetch_attendance_detail(
        &self,
        flow: String,
        key: String,
    ) -> BoxFuture<'static, Result<(), CoreError>> {
        let core = self.0.clone();
        async move {
            core.fetch_attendance_detail(flow, key).await?;
            Ok(())
        }
        .boxed()
    }
}

#[derive(Default)]
struct SweepState {
    running: bool,
    task: Option<smol::Task<()>>,
    #[cfg(test)]
    done: Vec<oneshot::Sender<Step>>,
}

/// Single-run coordinator for the open-app stale sweep; cooldown is gated by [`super::Tries`].
#[derive(Default)]
pub(crate) struct Sweep {
    state: Mutex<SweepState>,
}

impl Sweep {
    fn lock(&self) -> std::sync::MutexGuard<'_, SweepState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A page fetch of `ms` succeeded over a link worth judging.
    pub(crate) fn after_fetch(&self, core: &Arc<Core>, ms: i64) {
        self.after_fetch_with(core, ms, Arc::new(CoreSweep(core.clone())));
    }

    pub(crate) fn after_fetch_with(
        &self,
        core: &Arc<Core>,
        ms: i64,
        source: Arc<dyn SweepSource>,
    ) -> bool {
        let settings = core.settings();
        let quick_ms = i64::from(settings.tunable(TunableKey::SweepQuick)) * 1000;
        if ms > quick_ms
            || core.schedule.flight.slow_link()
            || !settings.auto_refresh
            || !core.events.on_screen()
        {
            return false;
        }
        let cooldown_ms = i64::from(settings.tunable(TunableKey::SweepCooldown)) * 60_000;
        let mut state = self.lock();
        if state.running {
            return false;
        }
        let Some(try_guard) = core.schedule.tries.begin(RunKey::Sweep, cooldown_ms) else {
            return false;
        };
        state.running = true;
        let core_run = core.clone();
        let id = flow_id();
        let task = core.schedule.runtime.spawn(&id.clone(), async move {
            let mut guard = SweepRunning {
                core: &core_run,
                end: None,
            };
            let end = run_sweep(&core_run, source, id).await;
            try_guard.keep();
            guard.end = Some(end);
        });
        state.task = Some(task);
        true
    }

    /// Sign-out or account switch: cancels any running sweep (its `TryGuard` drops and forgets).
    pub(crate) fn cancel(&self) {
        let task = {
            let mut state = self.lock();
            state.running = false;
            state.task.take()
        };
        drop(task);
    }

    #[cfg(test)]
    fn wait_done(&self) -> oneshot::Receiver<Step> {
        let (tx, rx) = oneshot::channel();
        let mut state = self.lock();
        if !state.running {
            let _ = tx.send(Step::Continue);
        } else {
            state.done.push(tx);
        }
        rx
    }
}

struct SweepRunning<'a> {
    core: &'a Core,
    end: Option<Step>,
}

impl Drop for SweepRunning<'_> {
    fn drop(&mut self) {
        let mut state = self.core.schedule.sweep.lock();
        state.running = false;
        #[cfg(test)]
        {
            let outcome = self
                .end
                .take()
                .unwrap_or_else(|| Step::Stop("cancelled".into()));
            for tx in state.done.drain(..) {
                let _ = tx.send(outcome.clone());
            }
        }
    }
}

async fn run_sweep(core: &Arc<Core>, source: Arc<dyn SweepSource>, id: String) -> Step {
    let flow = FlowRun::start_with_id(core, "sync.stale", id, true);
    let mut fetched = 0usize;
    let end = sweep_pages(core, &source, flow.id(), &mut fetched).await;
    match &end {
        Step::Continue => log(
            "info",
            "sync.stale",
            flow.id(),
            "done",
            vec![("fetched", fetched.to_string())],
        ),
        Step::Stop(reason) => log(
            "info",
            "sync.stale",
            flow.id(),
            &format!("stopped: {reason}"),
            vec![("fetched", fetched.to_string())],
        ),
    }
    flow.done();
    end
}

/// Page `id`'s saved time (`0` for none), or None when it is on screen or fresh enough.
fn due(core: &Core, id: &str, updated_at: Option<i64>) -> Option<i64> {
    // Pages on screen refresh themselves.
    if core.schedule.flight.is_shown(id) {
        return None;
    }
    let Some(at) = updated_at else {
        return Some(0);
    };
    let now_s = core.schedule.runtime.clock().now_ms() / 1000;
    let max_age_s = i64::from(core.settings().tunable(TunableKey::SweepMaxAge)) * 3600;
    (now_s - at >= max_age_s).then_some(at)
}

/// Waits for idle activity and [`QUIET_MS`], then runs `fetch` through [`super::Flight`] under
/// `key` at background priority. Stops on app leave, auto-refresh off, drop, cancel, error, or
/// slow page.
#[expect(
    clippy::too_many_arguments,
    reason = "internal step helper passing queue key and log id separately"
)]
async fn run_step(
    core: &Arc<Core>,
    flow: &str,
    key: RunKey,
    id: &str,
    label: &str,
    ats: &[i64],
    fetched: &mut usize,
    fetch: BoxFuture<'static, Result<(), CoreError>>,
) -> Step {
    core.schedule.activity.wait_idle().await;
    core.schedule.runtime.clock().sleep(QUIET_MS).await;
    if !core.settings().auto_refresh || !core.events.on_screen() {
        return Step::Stop("app left or auto refresh off".into());
    }
    let opts = RunOpts {
        source: RunSource::Sweep,
        user: false,
        has_cache: ats.iter().all(|&at| at != 0),
        priority: None,
    };
    let core_run = core.clone();
    let label_owned = label.to_owned();
    let flow_owned = flow.to_owned();
    let elapsed = Arc::new(AtomicI64::new(-1));
    let elapsed_run = elapsed.clone();
    let queued_at = core.schedule.runtime.clock().now_ms();
    let run = core.schedule.flight.start(key, flow, opts, async move {
        let clock = core_run.schedule.runtime.clock();
        let start = clock.now_ms();
        core_run
            .schedule
            .activity
            .track(&label_owned, &flow_owned, fetch)
            .await?;
        elapsed_run.store(clock.now_ms() - start, Ordering::SeqCst);
        Ok(())
    });
    match run.result.await {
        Ok(()) => {}
        Err(FlightError::Dropped) => return Step::Stop(format!("{id} waited too long")),
        Err(FlightError::Cancelled) => return Step::Stop(format!("{id} cancelled")),
        Err(FlightError::Failed(error)) => {
            report_background_problem(core, &error, flow);
            return Step::Stop(format!("{id} failed: {}", error.kind()));
        }
    }
    let ms = match elapsed.load(Ordering::SeqCst) {
        ms if ms >= 0 => ms,
        // Joined another caller's fetch: measure how long we waited for it.
        _ => (core.schedule.runtime.clock().now_ms() - queued_at).max(0),
    };
    *fetched += ats.len();
    let now_s = core.schedule.runtime.clock().now_ms() / 1000;
    let ages = ats
        .iter()
        .map(|&at| {
            if at == 0 {
                "null".to_owned()
            } else {
                (now_s - at).to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(",");
    log(
        "info",
        "sync.stale",
        flow,
        &format!("fetched {id}"),
        vec![
            ("page", id.to_owned()),
            ("ms", ms.to_string()),
            ("age_s", ages),
        ],
    );
    let slow_limit =
        i64::from(core.settings().tunable(TunableKey::SlowPage)) * 1000 * (ats.len() as i64);
    if ms > slow_limit {
        Step::Stop(format!("network is slow ({ms} ms for {} pages)", ats.len()))
    } else {
        Step::Continue
    }
}

type SharedBatchOutcome =
    Shared<BoxFuture<'static, Result<HashMap<String, Result<(), CoreError>>, CoreError>>>;

/// Runs `batch` through [`super::Flight`] under each page's own [`RunKey`], so any screen fetch
/// joins the sweep and vice versa, while owned pages still share one [`SweepSource::fetch_pages`]
/// batch request.
async fn run_batch(
    core: &Arc<Core>,
    source: &Arc<dyn SweepSource>,
    flow: &str,
    batch: &[(BatchCandidate, i64)],
    fetched: &mut usize,
) -> Step {
    core.schedule.activity.wait_idle().await;
    core.schedule.runtime.clock().sleep(QUIET_MS).await;
    if !core.settings().auto_refresh || !core.events.on_screen() {
        return Step::Stop("app left or auto refresh off".into());
    }
    let ids: Vec<&str> = batch.iter().map(|(c, _)| c.id()).collect();
    let id = ids.join("+");
    let label = format!("Refreshing {}", ids.join(", "));
    let ats: Vec<i64> = batch.iter().map(|(_, at)| *at).collect();
    let semester = core.selected_semester();
    let queued_at = core.schedule.runtime.clock().now_ms();
    let elapsed = Arc::new(AtomicI64::new(-1));
    let shared_batch: Arc<Mutex<Option<SharedBatchOutcome>>> = Arc::default();
    let (ready_tx, ready_rx) = oneshot::channel::<Arc<Vec<(RunKey, String)>>>();
    let ready_rx = ready_rx.map(Result::ok).boxed().shared();

    let mut owned: Vec<(RunKey, String)> = Vec::new();
    let mut runs = Vec::with_capacity(batch.len());
    for &(candidate, at) in batch {
        let key = candidate.run_key(semester.clone());
        let opts = RunOpts {
            source: RunSource::Sweep,
            user: false,
            has_cache: at != 0,
            priority: None,
        };
        let core_run = core.clone();
        let source_run = source.clone();
        let shared = shared_batch.clone();
        let ready = ready_rx.clone();
        let elapsed_run = elapsed.clone();
        let label_owned = label.clone();
        let flow_owned = flow.to_owned();
        let engine_name = candidate.engine_name().to_owned();
        let run = core
            .schedule
            .flight
            .start(key.clone(), flow, opts, async move {
                let Some(owned) = ready.await else {
                    return Ok(());
                };
                let batch_fut = {
                    let mut slot = shared.lock().unwrap_or_else(PoisonError::into_inner);
                    slot.get_or_insert_with(|| {
                        let active_names: Vec<String> = owned
                            .iter()
                            .filter(|(k, _)| core_run.schedule.flight.is_running(k))
                            .map(|(_, name)| name.clone())
                            .collect();
                        let core_batch = core_run.clone();
                        let source_batch = source_run.clone();
                        let label_batch = label_owned.clone();
                        let flow_batch = flow_owned.clone();
                        let elapsed_batch = elapsed_run.clone();
                        async move {
                            if active_names.is_empty() {
                                return Ok(HashMap::new());
                            }
                            let clock = core_batch.schedule.runtime.clock();
                            let start = clock.now_ms();
                            let pages = core_batch
                                .schedule
                                .activity
                                .track(
                                    &label_batch,
                                    &flow_batch,
                                    source_batch.fetch_pages(flow_batch.clone(), active_names),
                                )
                                .await?;
                            elapsed_batch.store(clock.now_ms() - start, Ordering::SeqCst);
                            let mut map = HashMap::with_capacity(pages.len());
                            for page in pages {
                                let res = match page.error {
                                    Some(err) => Err(err),
                                    None => Ok(()),
                                };
                                map.insert(page.name, res);
                            }
                            Ok(map)
                        }
                        .boxed()
                        .shared()
                    })
                    .clone()
                };
                let map = batch_fut.await?;
                map.get(&engine_name).cloned().unwrap_or(Ok(()))
            });
        if !run.joined {
            owned.push((key, candidate.engine_name().to_owned()));
        }
        runs.push(run.result);
    }
    #[expect(
        clippy::let_underscore_must_use,
        reason = "no receivers when every page joined an in-flight run"
    )]
    let _ = ready_tx.send(Arc::new(owned));

    let outcomes = futures::future::join_all(runs).await;
    for outcome in outcomes {
        match outcome {
            Ok(()) => {}
            Err(FlightError::Dropped) => return Step::Stop(format!("{id} waited too long")),
            Err(FlightError::Cancelled) => return Step::Stop(format!("{id} cancelled")),
            Err(FlightError::Failed(error)) => {
                report_background_problem(core, &error, flow);
                return Step::Stop(format!("{id} failed: {}", error.kind()));
            }
        }
    }
    let ms = match elapsed.load(Ordering::SeqCst) {
        ms if ms >= 0 => ms,
        // Every page joined another caller's fetch: measure how long we waited.
        _ => (core.schedule.runtime.clock().now_ms() - queued_at).max(0),
    };
    *fetched += ats.len();
    let now_s = core.schedule.runtime.clock().now_ms() / 1000;
    let ages = ats
        .iter()
        .map(|&at| {
            if at == 0 {
                "null".to_owned()
            } else {
                (now_s - at).to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(",");
    log(
        "info",
        "sync.stale",
        flow,
        &format!("fetched {id}"),
        vec![
            ("page", id.clone()),
            ("ms", ms.to_string()),
            ("age_s", ages),
        ],
    );
    let slow_limit =
        i64::from(core.settings().tunable(TunableKey::SlowPage)) * 1000 * (ats.len() as i64);
    if ms > slow_limit {
        Step::Stop(format!("network is slow ({ms} ms for {} pages)", ats.len()))
    } else {
        Step::Continue
    }
}

async fn sweep_pages(
    core: &Arc<Core>,
    source: &Arc<dyn SweepSource>,
    flow: &str,
    fetched: &mut usize,
) -> Step {
    // Only pages Rust batches (route/batch.rs); the calendar refreshes on its own below.
    let batched: HashSet<String> = source.batched_pages().into_iter().collect();
    let batch: Vec<(BatchCandidate, i64)> = BATCH_CANDIDATES
        .iter()
        .copied()
        .filter(|candidate| {
            let ok = batched.contains(candidate.engine_name());
            if !ok {
                log(
                    "warn",
                    "sync.batch",
                    flow,
                    &format!("{} is not batched in Rust", candidate.engine_name()),
                    vec![("page", candidate.id().to_owned())],
                );
            }
            ok
        })
        .filter_map(|candidate| {
            due(core, candidate.id(), source.cached_at(flow, candidate.id()))
                .map(|at| (candidate, at))
        })
        .collect();
    if !batch.is_empty() {
        let step = run_batch(core, source, flow, &batch, fetched).await;
        if let Step::Stop(reason) = step {
            return Step::Stop(reason);
        }
    }
    if let Some(semester) = source.selected_semester() {
        source.refresh_calendar(semester).await;
    }
    if !core.schedule.flight.is_shown(PageId::Attendance.name()) {
        for key in source.mismatched_attendance_details(flow) {
            let id = format!("history.{key}");
            let Some(at) = due(core, &id, None) else {
                continue;
            };
            let flight_key = core.run_key(PageId::AttendanceDetail, &key);
            let step = run_step(
                core,
                flow,
                flight_key,
                &id,
                "Refreshing class history",
                &[at],
                fetched,
                source.fetch_attendance_detail(flow.to_owned(), key),
            )
            .await;
            if let Step::Stop(reason) = step {
                return Step::Stop(reason);
            }
        }
    }
    Step::Continue
}

#[cfg(test)]
#[path = "tests/sweep.rs"]
mod tests;
