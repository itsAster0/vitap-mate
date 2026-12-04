use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use futures::FutureExt;
use futures::future::BoxFuture;
use smol::future::block_on;

use super::*;
use crate::events::AppEvents;
use crate::remote::consent::ConsentAsk;
use crate::runtime::{Clock, ManualClock, Runtime};
use vmate_domain::contract::ActivityEntry;
use vmate_domain::policy::handover_board::HandoverStatus;
use vmate_domain::policy::problem::Problem;
use vmate_domain::policy::settings_rows::SettingChange;

#[derive(Default)]
struct FakeState {
    calendar_at: Mutex<Option<i64>>,
    calendar_result: Mutex<Option<Result<usize, CoreError>>>,
    calendar_gate: Mutex<Option<(smol::channel::Sender<()>, smol::channel::Receiver<()>)>>,
    calendar_fetches: AtomicUsize,
    exam_days: Mutex<Vec<i32>>,
    exams_result: Mutex<Option<Result<usize, CoreError>>>,
    exams_fetches: AtomicUsize,
}

#[derive(Clone, Default)]
struct Fake(Arc<FakeState>);

impl Fake {
    fn calendar_at(&self, at: Option<i64>) {
        *self.0.calendar_at.lock().unwrap() = at;
    }

    fn calendar_answer(&self, res: Result<usize, CoreError>) {
        *self.0.calendar_result.lock().unwrap() = Some(res);
    }

    /// Next calendar fetch signals `entered` and waits until `release` closes.
    fn gate_calendar(&self) -> (smol::channel::Receiver<()>, smol::channel::Sender<()>) {
        let (entered_tx, entered_rx) = smol::channel::bounded(1);
        let (release_tx, release_rx) = smol::channel::bounded(1);
        *self.0.calendar_gate.lock().unwrap() = Some((entered_tx, release_rx));
        (entered_rx, release_tx)
    }

    fn calendar_fetches(&self) -> usize {
        self.0.calendar_fetches.load(Ordering::SeqCst)
    }

    fn set_exam_days(&self, days: Vec<i32>) {
        *self.0.exam_days.lock().unwrap() = days;
    }

    fn exams_answer(&self, res: Result<usize, CoreError>) {
        *self.0.exams_result.lock().unwrap() = Some(res);
    }

    fn exams_fetches(&self) -> usize {
        self.0.exams_fetches.load(Ordering::SeqCst)
    }
}

impl FreshnessSource for Fake {
    fn cached_calendar_at(&self, _flow: &str) -> Option<i64> {
        *self.0.calendar_at.lock().unwrap()
    }

    fn fetch_calendar(&self, _flow: String) -> BoxFuture<'static, Result<usize, CoreError>> {
        let state = self.0.clone();
        state.calendar_fetches.fetch_add(1, Ordering::SeqCst);
        async move {
            let gate = state.calendar_gate.lock().unwrap().take();
            if let Some((entered, release)) = gate {
                let _ = entered.send(()).await;
                let _ = release.recv().await;
            }
            state
                .calendar_result
                .lock()
                .unwrap()
                .clone()
                .unwrap_or(Ok(4))
        }
        .boxed()
    }

    fn has_exam_on(&self, _flow: &str, day: i32) -> bool {
        self.0.exam_days.lock().unwrap().contains(&day)
    }

    fn fetch_exams(&self, _flow: String) -> BoxFuture<'static, Result<usize, CoreError>> {
        let state = self.0.clone();
        state.exams_fetches.fetch_add(1, Ordering::SeqCst);
        async move { state.exams_result.lock().unwrap().clone().unwrap_or(Ok(6)) }.boxed()
    }
}

#[derive(Default)]
struct HeardProblems(Mutex<Vec<Problem>>);

impl AppEvents for HeardProblems {
    fn on_background_problem(&self, problem: Problem) {
        self.0.lock().unwrap().push(problem);
    }
    fn on_activity(&self, _entries: Vec<ActivityEntry>) {}
    fn on_semesters(&self, _state: vmate_domain::contract::SemesterState) {}
    fn on_sync_health(
        &self,
        _health: vmate_domain::policy::sync_health::SyncHealth,
        _paused: Option<String>,
    ) {
    }
    fn on_fetch_all(&self, _running: bool) {}
    fn on_unseen_changes(&self, _count: u32) {}
    fn on_phase(&self, _phase: vmate_domain::foundations::session_phase::AppPhase) {}
    fn on_consent(&self, _ask: ConsentAsk) {}
    fn on_handover_status(&self, _flow: String, _request_id: String, _status: HandoverStatus) {}
    fn is_flow_unattended(&self, _flow: String) -> bool {
        false
    }
}

struct Lab {
    core: Arc<Core>,
    clock: ManualClock,
    fake: Fake,
    problems: Arc<HeardProblems>,
}

fn lab(name: &str) -> Lab {
    let dir = std::env::temp_dir().join(format!("vtop-ffi-fresh-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let clock = ManualClock::default();
    let core = Core::for_test(&dir);
    let runtime = Arc::new(Runtime::new(Arc::new(clock.clone())));
    let (events, schedule) = crate::events::wired_on(runtime, core.settings.clone());
    let core = Core {
        events,
        schedule,
        ..core
    }
    .into_arc();
    let problems = Arc::new(HeardProblems::default());
    core.set_events(problems.clone());
    Lab {
        core,
        clock,
        fake: Fake::default(),
        problems,
    }
}

#[test]
fn calendar_retry_once_per_15_min_per_semester() {
    let lab = lab("retry");
    let fake = Arc::new(lab.fake.clone());
    // Missing calendar: first try fails, no toast while show_background_errors is off.
    lab.fake.calendar_answer(Err(CoreError::Offline));
    assert!(!block_on(lab.core.schedule.freshness.calendar_if_old_with(
        &lab.core,
        fake.clone(),
        "SEM1",
        "timetable",
        false,
    )));
    assert_eq!(lab.fake.calendar_fetches(), 1);
    assert!(lab.problems.0.lock().unwrap().is_empty());

    // Within 15 min for the same semester: skipped.
    lab.clock.advance((RETRY_MS - 1) as u64);
    assert!(!block_on(lab.core.schedule.freshness.calendar_if_old_with(
        &lab.core,
        fake.clone(),
        "SEM1",
        "timetable",
        false,
    )));
    assert_eq!(lab.fake.calendar_fetches(), 1);

    // Another semester has its own retry window.
    lab.fake.calendar_answer(Ok(5));
    assert!(block_on(lab.core.schedule.freshness.calendar_if_old_with(
        &lab.core,
        fake.clone(),
        "SEM2",
        "timetable",
        false,
    )));
    assert_eq!(lab.fake.calendar_fetches(), 2);

    // Once 15 min pass for SEM1, it retries and succeeds.
    lab.clock.advance(1);
    assert!(block_on(lab.core.schedule.freshness.calendar_if_old_with(
        &lab.core,
        fake.clone(),
        "SEM1",
        "timetable",
        false,
    )));
    assert_eq!(lab.fake.calendar_fetches(), 3);

    // Fresh calendar is never refetched, even with anyway = true.
    lab.clock.advance(RETRY_MS as u64);
    let now_s = lab.clock.now_ms() / 1000;
    lab.fake.calendar_at(Some(now_s - 3600));
    assert!(!block_on(lab.core.schedule.freshness.calendar_if_old_with(
        &lab.core,
        fake.clone(),
        "SEM1",
        "attendance",
        true,
    )));
    assert_eq!(lab.fake.calendar_fetches(), 3);

    // Old calendar with Auto Refresh off: skipped unless anyway = true.
    lab.core
        .settings
        .set(SettingChange::AutoRefresh { value: false });
    lab.clock.advance(25 * 3_600_000);
    assert!(!block_on(lab.core.schedule.freshness.calendar_if_old_with(
        &lab.core,
        fake.clone(),
        "SEM1",
        "timetable",
        false,
    )));
    assert_eq!(lab.fake.calendar_fetches(), 3);
    assert!(block_on(lab.core.schedule.freshness.calendar_if_old_with(
        &lab.core,
        fake.clone(),
        "SEM1",
        "attendance",
        true,
    )));
    assert_eq!(lab.fake.calendar_fetches(), 4);

    // With show_background_errors on, a failure pushes on_background_problem.
    lab.core
        .settings
        .set(SettingChange::ShowBackgroundErrors { value: true });
    lab.clock.advance(RETRY_MS as u64);
    lab.fake.calendar_answer(Err(CoreError::Offline));
    assert!(!block_on(lab.core.schedule.freshness.calendar_if_old_with(
        &lab.core,
        fake,
        "SEM1",
        "attendance",
        true,
    )));
    assert_eq!(lab.problems.0.lock().unwrap().len(), 1);
    assert!(!lab.problems.0.lock().unwrap()[0].user_initiated);
}

#[test]
fn calendar_cancel_forgets_try() {
    let lab = lab("cancel");
    let (entered, _release) = lab.fake.gate_calendar();
    let core = lab.core.clone();
    let fake = Arc::new(lab.fake.clone());
    let task = lab.core.schedule.runtime.spawn("test.cal", {
        let fake = fake.clone();
        async move {
            core.schedule
                .freshness
                .calendar_if_old_with(&core, fake, "SEM1", "timetable", false)
                .await
        }
    });
    block_on(entered.recv()).unwrap();
    // Cancel mid-fetch (sign-out): cancels the Flight task, drops TryGuard and forgets SEM1.
    lab.core.schedule.cancel_all();
    assert!(!block_on(task));
    assert_eq!(lab.fake.calendar_fetches(), 1);

    // Immediately trying again (0 ms elapsed) runs and succeeds.
    lab.fake.calendar_answer(Ok(4));
    assert!(block_on(lab.core.schedule.freshness.calendar_if_old_with(
        &lab.core,
        fake,
        "SEM1",
        "timetable",
        false,
    )));
    assert_eq!(lab.fake.calendar_fetches(), 2);
}

#[test]
fn calendar_second_caller_joins_in_flight_fetch() {
    let lab = lab("cal-join");
    lab.fake.calendar_answer(Ok(5));
    let (entered, release) = lab.fake.gate_calendar();
    let key = RunKey::Calendar {
        semester: "SEM1".into(),
    };
    let joined = lab.core.schedule.flight.watch_joined(&key);
    let fake = Arc::new(lab.fake.clone());
    let first = lab.core.schedule.runtime.spawn("test.cal1", {
        let core = lab.core.clone();
        let fake = fake.clone();
        async move {
            core.schedule
                .freshness
                .calendar_if_old_with(&core, fake, "SEM1", "timetable", false)
                .await
        }
    });
    block_on(entered.recv()).unwrap();
    let second = lab.core.schedule.runtime.spawn("test.cal2", {
        let core = lab.core.clone();
        async move {
            core.schedule
                .freshness
                .calendar_if_old_with(&core, fake, "SEM1", "attendance", true)
                .await
        }
    });
    block_on(joined.recv()).unwrap();
    release.close();
    assert!(block_on(first));
    assert!(block_on(second));
    assert_eq!(lab.fake.calendar_fetches(), 1);
}

#[test]
fn exam_day_only_with_paper_today_and_auto_refresh() {
    let lab = lab("exams");
    let fake = Arc::new(lab.fake.clone());
    // Set clock to an exact IST day.
    lab.clock.advance(20_000 * 86_400_000);
    let today = vmate_domain::pages::records::ist_day(lab.clock.now_ms());

    // No paper today -> no fetch.
    lab.fake.set_exam_days(vec![today + 1]);
    assert!(!block_on(
        lab.core.schedule.freshness.exams_if_exam_today_with(
            &lab.core,
            fake.clone(),
            "SEM1",
            "timetable",
        )
    ));
    assert_eq!(lab.fake.exams_fetches(), 0);

    // Paper today, but Auto Refresh off -> no fetch.
    lab.fake.set_exam_days(vec![today]);
    lab.core
        .settings
        .set(SettingChange::AutoRefresh { value: false });
    assert!(!block_on(
        lab.core.schedule.freshness.exams_if_exam_today_with(
            &lab.core,
            fake.clone(),
            "SEM1",
            "timetable",
        )
    ));
    assert_eq!(lab.fake.exams_fetches(), 0);

    // Auto Refresh on and paper today -> fetches once, then respects RETRY_MS.
    lab.core
        .settings
        .set(SettingChange::AutoRefresh { value: true });
    lab.fake.exams_answer(Ok(3));
    assert!(block_on(
        lab.core.schedule.freshness.exams_if_exam_today_with(
            &lab.core,
            fake.clone(),
            "SEM1",
            "timetable",
        )
    ));
    assert_eq!(lab.fake.exams_fetches(), 1);

    lab.clock.advance((RETRY_MS - 1) as u64);
    assert!(!block_on(
        lab.core.schedule.freshness.exams_if_exam_today_with(
            &lab.core,
            fake.clone(),
            "SEM1",
            "timetable",
        )
    ));
    assert_eq!(lab.fake.exams_fetches(), 1);

    lab.clock.advance(1);
    assert!(block_on(
        lab.core
            .schedule
            .freshness
            .exams_if_exam_today_with(&lab.core, fake, "SEM1", "timetable",)
    ));
    assert_eq!(lab.fake.exams_fetches(), 2);
}
