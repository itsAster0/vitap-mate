//! The open-app stale refresher: a port of Kotlin's `StaleSweep`.
//!
//! After a quick page fetch (the session is live and the network good), at most once every
//! `SweepCooldown` minutes, while the app is shown and Auto Refresh is on, pages not on screen
//! that are older than `SweepMaxAge` hours are fetched one by one (attendance, timetable, marks,
//! exams and the semester list), then the calendar when a day old, then mismatched attendance
//! histories one at a time. It doesn't start on a slow link, waits while anything else talks to
//! VTOP plus [`QUIET_MS`], takes [`super::Flight`]'s lanes at the lowest priority and stops at the
//! first failure, slow or dropped page so it never competes with the student.
//! Flow `sync.stale`, log src `sync.stale`.

use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use futures::FutureExt;
#[cfg(test)]
use futures::channel::oneshot;
use futures::future::BoxFuture;

use super::PageFetcher;
use super::flight::{FlightError, RunOpts};
use super::freshness::{FlowRun, flow_id, log, report_background_problem};
use vmate_domain::policy::page_state::PageId;
use vmate_domain::policy::problem::CoreError;
use vmate_domain::policy::queue::{RunKey, RunSource};
use vmate_domain::policy::settings_rows::TunableKey;

/// After the student's requests finish, wait this long in case more follow.
pub(crate) const QUIET_MS: u64 = 2_000;

/// One page eligible for the sweep, in fetch order: a page, or the semester list
/// (None, [`RunKey::Semesters`]).
#[derive(Clone)]
struct SweepCandidate(Option<PageId>);

impl SweepCandidate {
    fn id(&self) -> &'static str {
        self.0.as_ref().map_or("semesters", PageId::name)
    }

    fn label(&self) -> &'static str {
        match &self.0 {
            Some(PageId::Attendance) => "Refreshing attendance",
            Some(PageId::Timetable) => "Refreshing timetable",
            Some(PageId::Marks) => "Refreshing marks",
            Some(PageId::Exams) => "Refreshing exams",
            _ => "Refreshing semesters",
        }
    }

    fn run_key(&self, semester: Option<String>) -> RunKey {
        match &self.0 {
            Some(page) => RunKey::Page {
                page: page.clone(),
                item: String::new(),
                semester,
            },
            None => RunKey::Semesters { semester },
        }
    }
}

const SWEEP_CANDIDATES: [SweepCandidate; 5] = [
    SweepCandidate(Some(PageId::Attendance)),
    SweepCandidate(Some(PageId::Timetable)),
    SweepCandidate(Some(PageId::Marks)),
    SweepCandidate(Some(PageId::Exams)),
    SweepCandidate(None),
];

/// How far a sweep got: on to the next page, or stopped for a reason.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Step {
    Continue,
    Stop(String),
}

#[derive(Default)]
struct SweepState {
    running: bool,
    task: Option<async_executor::Task<()>>,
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
    pub(crate) fn after_fetch(&self, fetcher: &Arc<dyn PageFetcher>, ms: i64) -> bool {
        let schedule = fetcher.schedule();
        let settings = fetcher.settings();
        let quick_ms = i64::from(settings.tunable(TunableKey::SweepQuick)) * 1000;
        if ms > quick_ms
            || schedule.flight.slow_link()
            || !settings.auto_refresh
            || !fetcher.on_screen()
            || fetcher.background_sync_paused()
        {
            return false;
        }
        let cooldown_ms = i64::from(settings.tunable(TunableKey::SweepCooldown)) * 60_000;
        let mut state = self.lock();
        if state.running {
            return false;
        }
        let Some(try_guard) = schedule.tries.begin(RunKey::Sweep, cooldown_ms) else {
            return false;
        };
        state.running = true;
        let fetcher_run = fetcher.clone();
        let id = flow_id();
        let task = schedule.runtime.spawn(&id.clone(), async move {
            let mut guard = SweepRunning {
                fetcher: fetcher_run.as_ref(),
                end: None,
            };
            let end = run_sweep(&fetcher_run, id).await;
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
    fetcher: &'a dyn PageFetcher,
    end: Option<Step>,
}

impl Drop for SweepRunning<'_> {
    fn drop(&mut self) {
        let mut state = self.fetcher.schedule().sweep.lock();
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

async fn run_sweep(fetcher: &Arc<dyn PageFetcher>, id: String) -> Step {
    let flow = FlowRun::start_with_id(fetcher.as_ref(), "sync.stale", id, true);
    let mut fetched = 0usize;
    let end = sweep_pages(fetcher, flow.id(), &mut fetched).await;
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
fn due(fetcher: &dyn PageFetcher, id: &str, updated_at: Option<i64>) -> Option<i64> {
    // Pages on screen refresh themselves.
    if fetcher.schedule().flight.is_shown(id) {
        return None;
    }
    let Some(at) = updated_at else {
        return Some(0);
    };
    let now_s = fetcher.schedule().runtime.clock().now_ms() / 1000;
    let base_max_age_s = i64::from(fetcher.settings().tunable(TunableKey::SweepMaxAge)) * 3600;
    // Semesters change only a few times a year; sweeping them weekly avoids wasted hits.
    let max_age_s = if id == "semesters" {
        base_max_age_s.max(7 * 86_400)
    } else {
        base_max_age_s
    };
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
    fetcher: &Arc<dyn PageFetcher>,
    flow: &str,
    key: RunKey,
    id: &str,
    label: &str,
    at: i64,
    fetched: &mut usize,
    fetch: BoxFuture<'static, Result<(), CoreError>>,
) -> Step {
    let schedule = fetcher.schedule();
    schedule.activity.wait_idle().await;
    schedule.runtime.clock().sleep(QUIET_MS).await;
    if !fetcher.settings().auto_refresh || !fetcher.on_screen() {
        return Step::Stop("app left or auto refresh off".into());
    }
    let opts = RunOpts {
        source: RunSource::Sweep,
        user: false,
        has_cache: at != 0,
        priority: None,
    };
    let fetcher_run = fetcher.clone();
    let label_owned = label.to_owned();
    let flow_owned = flow.to_owned();
    let elapsed = Arc::new(AtomicI64::new(-1));
    let elapsed_run = elapsed.clone();
    let queued_at = schedule.runtime.clock().now_ms();
    let run = schedule.flight.start(key, flow, opts, async move {
        let schedule = fetcher_run.schedule();
        let clock = schedule.runtime.clock();
        let start = clock.now_ms();
        schedule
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
            report_background_problem(fetcher.as_ref(), &error, flow);
            return Step::Stop(format!("{id} failed: {}", error.kind()));
        }
    }
    let ms = match elapsed.load(Ordering::SeqCst) {
        ms if ms >= 0 => ms,
        // Joined another caller's fetch: measure how long we waited for it.
        _ => (schedule.runtime.clock().now_ms() - queued_at).max(0),
    };
    *fetched += 1;
    let now_s = schedule.runtime.clock().now_ms() / 1000;
    let age = if at == 0 {
        "null".to_owned()
    } else {
        (now_s - at).to_string()
    };
    log(
        "info",
        "sync.stale",
        flow,
        &format!("fetched {id}"),
        vec![
            ("page", id.to_owned()),
            ("ms", ms.to_string()),
            ("age_s", age),
        ],
    );
    let slow_limit = i64::from(fetcher.settings().tunable(TunableKey::SlowPage)) * 1000;
    if ms > slow_limit {
        Step::Stop(format!("network is slow ({ms} ms for {id})"))
    } else {
        Step::Continue
    }
}

async fn sweep_pages(fetcher: &Arc<dyn PageFetcher>, flow: &str, fetched: &mut usize) -> Step {
    let semester = fetcher.selected_semester();
    for candidate in SWEEP_CANDIDATES {
        if fetcher.skip_background(candidate.0.as_ref()) {
            continue;
        }
        let cached_at = match &candidate.0 {
            Some(page) => fetcher.cached_at(page, "", flow),
            None => fetcher.cached_semesters_at(flow),
        };
        let Some(at) = due(fetcher.as_ref(), candidate.id(), cached_at) else {
            continue;
        };
        let fetch = match &candidate.0 {
            Some(page) => fetcher
                .clone()
                .fetch_page(page.clone(), "", flow.to_owned())
                .map(|res| res.map(drop))
                .boxed(),
            None => fetcher.clone().fetch_semesters(flow.to_owned()),
        };
        let step = run_step(
            fetcher,
            flow,
            candidate.run_key(semester.clone()),
            candidate.id(),
            candidate.label(),
            at,
            fetched,
            fetch,
        )
        .await;
        if let Step::Stop(reason) = step {
            return Step::Stop(reason);
        }
    }
    if let Some(semester) = semester
        && !fetcher.skip_background(Some(&PageId::Calendar))
    {
        fetcher
            .schedule()
            .freshness
            .calendar_if_old(fetcher, &semester, "sync", true)
            .await;
    }
    if !fetcher.skip_background(Some(&PageId::AttendanceDetail))
        && !fetcher
            .schedule()
            .flight
            .is_shown(PageId::Attendance.name())
    {
        for key in fetcher.mismatched_attendance_details(flow) {
            let id = format!("history.{key}");
            let Some(at) = due(fetcher.as_ref(), &id, None) else {
                continue;
            };
            let flight_key = fetcher.run_key(PageId::AttendanceDetail, &key);
            let step = run_step(
                fetcher,
                flow,
                flight_key,
                &id,
                "Refreshing class history",
                at,
                fetched,
                fetcher
                    .clone()
                    .fetch_page(PageId::AttendanceDetail, &key, flow.to_owned())
                    .map(|res| res.map(drop))
                    .boxed(),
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
