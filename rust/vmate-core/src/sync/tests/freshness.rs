use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use futures::FutureExt;
use futures::future::BoxFuture;
use futures_lite::future::block_on;

use super::*;
use crate::runtime::{Clock, ManualClock, Runtime};
use crate::sync::Schedule;
use vmate_domain::policy::page_state::PageData;
use vmate_domain::policy::problem::Problem;
use vmate_domain::policy::settings_rows::{SettingChange, Settings};

struct FakeFetcher {
    schedule: Schedule,
    settings: Arc<Mutex<Settings>>,
    problems: Mutex<Vec<Problem>>,
    calendar_at: Mutex<Option<i64>>,
    calendar_result: Mutex<Option<Result<usize, CoreError>>>,
    calendar_gate: Mutex<Option<(async_channel::Sender<()>, async_channel::Receiver<()>)>>,
    calendar_fetches: AtomicUsize,
    exam_days: Mutex<Vec<i32>>,
    exams_result: Mutex<Option<Result<usize, CoreError>>>,
    exams_fetches: AtomicUsize,
}

impl FakeFetcher {
    fn new(clock: &ManualClock) -> Arc<Self> {
        let settings = Arc::new(Mutex::new(Settings {
            auto_refresh: true,
            ..Settings::default()
        }));
        let settings_read = settings.clone();
        let runtime = Arc::new(Runtime::new(Arc::new(clock.clone())));
        let schedule = Schedule::with_settings(
            runtime,
            Arc::new(|_| {}),
            Arc::new(move || settings_read.lock().unwrap().clone()),
        );
        Arc::new(Self {
            schedule,
            settings,
            problems: Mutex::default(),
            calendar_at: Mutex::default(),
            calendar_result: Mutex::default(),
            calendar_gate: Mutex::default(),
            calendar_fetches: AtomicUsize::new(0),
            exam_days: Mutex::default(),
            exams_result: Mutex::default(),
            exams_fetches: AtomicUsize::new(0),
        })
    }

    fn set_setting(&self, change: SettingChange) {
        self.settings.lock().unwrap().apply(change);
    }

    fn calendar_at(&self, at: Option<i64>) {
        *self.calendar_at.lock().unwrap() = at;
    }

    fn calendar_answer(&self, res: Result<usize, CoreError>) {
        *self.calendar_result.lock().unwrap() = Some(res);
    }

    /// Next calendar fetch signals `entered` and waits until `release` closes.
    fn gate_calendar(&self) -> (async_channel::Receiver<()>, async_channel::Sender<()>) {
        let (entered_tx, entered_rx) = async_channel::bounded(1);
        let (release_tx, release_rx) = async_channel::bounded(1);
        *self.calendar_gate.lock().unwrap() = Some((entered_tx, release_rx));
        (entered_rx, release_tx)
    }

    fn calendar_fetches(&self) -> usize {
        self.calendar_fetches.load(Ordering::SeqCst)
    }

    fn set_exam_days(&self, days: Vec<i32>) {
        *self.exam_days.lock().unwrap() = days;
    }

    fn exams_answer(&self, res: Result<usize, CoreError>) {
        *self.exams_result.lock().unwrap() = Some(res);
    }

    fn exams_fetches(&self) -> usize {
        self.exams_fetches.load(Ordering::SeqCst)
    }

    fn problems(&self) -> Vec<Problem> {
        self.problems.lock().unwrap().clone()
    }
}

impl PageFetcher for FakeFetcher {
    fn schedule(&self) -> &Schedule {
        &self.schedule
    }

    fn settings(&self) -> Settings {
        self.settings.lock().unwrap().clone()
    }

    fn selected_semester(&self) -> Option<String> {
        None
    }

    fn on_screen(&self) -> bool {
        false
    }

    fn resumed(&self) -> async_channel::Receiver<()> {
        async_channel::bounded(1).1
    }

    fn mark_unattended(&self, _flow: &str, _on: bool) {}

    fn report_background_problem(&self, problem: Problem) {
        self.problems.lock().unwrap().push(problem);
    }

    fn cached_page(&self, page: &PageId, _item: &str, _flow: &str) -> Option<PageData> {
        match page {
            PageId::Calendar => (*self.calendar_at.lock().unwrap()).map(|updated_at| PageData {
                updated_at,
                count: None,
            }),
            _ => None,
        }
    }

    fn fetch_page(
        self: Arc<Self>,
        page: PageId,
        _item: &str,
        _flow: String,
    ) -> BoxFuture<'static, Result<PageData, CoreError>> {
        match page {
            PageId::Calendar => {
                self.calendar_fetches.fetch_add(1, Ordering::SeqCst);
                async move {
                    let gate = self.calendar_gate.lock().unwrap().take();
                    if let Some((entered, release)) = gate {
                        let _ = entered.send(()).await;
                        let _ = release.recv().await;
                    }
                    let months = self
                        .calendar_result
                        .lock()
                        .unwrap()
                        .clone()
                        .unwrap_or(Ok(4))?;
                    Ok(PageData {
                        updated_at: self.schedule.runtime.clock().now_ms() / 1000,
                        count: i32::try_from(months).ok(),
                    })
                }
                .boxed()
            }
            PageId::Exams => {
                self.exams_fetches.fetch_add(1, Ordering::SeqCst);
                async move {
                    let papers = self.exams_result.lock().unwrap().clone().unwrap_or(Ok(6))?;
                    Ok(PageData {
                        updated_at: self.schedule.runtime.clock().now_ms() / 1000,
                        count: i32::try_from(papers).ok(),
                    })
                }
                .boxed()
            }
            _ => futures::future::ready(Err(CoreError::Offline)).boxed(),
        }
    }

    fn has_exam_on(&self, _flow: &str, day: i32) -> bool {
        self.exam_days.lock().unwrap().contains(&day)
    }
}

struct Lab {
    fake: Arc<FakeFetcher>,
    fetcher: Arc<dyn PageFetcher>,
    clock: ManualClock,
}

fn lab() -> Lab {
    let clock = ManualClock::default();
    let fake = FakeFetcher::new(&clock);
    let fetcher: Arc<dyn PageFetcher> = fake.clone();
    Lab {
        fake,
        fetcher,
        clock,
    }
}

#[test]
fn calendar_retry_once_per_15_min_per_semester() {
    let lab = lab();
    // Missing calendar: first try fails, no toast while show_background_errors is off.
    lab.fake.calendar_answer(Err(CoreError::Offline));
    assert!(!block_on(lab.fake.schedule.freshness.calendar_if_old(
        &lab.fetcher,
        "SEM1",
        "timetable",
        false,
    )));
    assert_eq!(lab.fake.calendar_fetches(), 1);
    assert!(lab.fake.problems().is_empty());

    // Within 15 min for the same semester: skipped.
    lab.clock.advance((RETRY_MS - 1) as u64);
    assert!(!block_on(lab.fake.schedule.freshness.calendar_if_old(
        &lab.fetcher,
        "SEM1",
        "timetable",
        false,
    )));
    assert_eq!(lab.fake.calendar_fetches(), 1);

    // Another semester has its own retry window.
    lab.fake.calendar_answer(Ok(5));
    assert!(block_on(lab.fake.schedule.freshness.calendar_if_old(
        &lab.fetcher,
        "SEM2",
        "timetable",
        false,
    )));
    assert_eq!(lab.fake.calendar_fetches(), 2);

    // Once 15 min pass for SEM1, it retries and succeeds.
    lab.clock.advance(1);
    assert!(block_on(lab.fake.schedule.freshness.calendar_if_old(
        &lab.fetcher,
        "SEM1",
        "timetable",
        false,
    )));
    assert_eq!(lab.fake.calendar_fetches(), 3);

    // Fresh calendar is never refetched, even with anyway = true.
    lab.clock.advance(RETRY_MS as u64);
    let now_s = lab.clock.now_ms() / 1000;
    lab.fake.calendar_at(Some(now_s - 3600));
    assert!(!block_on(lab.fake.schedule.freshness.calendar_if_old(
        &lab.fetcher,
        "SEM1",
        "attendance",
        true,
    )));
    assert_eq!(lab.fake.calendar_fetches(), 3);

    // Old calendar with Auto Refresh off: skipped unless anyway = true.
    lab.fake
        .set_setting(SettingChange::AutoRefresh { value: false });
    lab.clock.advance(25 * 3_600_000);
    assert!(!block_on(lab.fake.schedule.freshness.calendar_if_old(
        &lab.fetcher,
        "SEM1",
        "timetable",
        false,
    )));
    assert_eq!(lab.fake.calendar_fetches(), 3);
    assert!(block_on(lab.fake.schedule.freshness.calendar_if_old(
        &lab.fetcher,
        "SEM1",
        "attendance",
        true,
    )));
    assert_eq!(lab.fake.calendar_fetches(), 4);

    // With show_background_errors on, a failure pushes on_background_problem.
    lab.fake
        .set_setting(SettingChange::ShowBackgroundErrors { value: true });
    lab.clock.advance(RETRY_MS as u64);
    lab.fake.calendar_answer(Err(CoreError::Offline));
    assert!(!block_on(lab.fake.schedule.freshness.calendar_if_old(
        &lab.fetcher,
        "SEM1",
        "attendance",
        true,
    )));
    let problems = lab.fake.problems();
    assert_eq!(problems.len(), 1);
    assert!(!problems[0].user_initiated);
}

#[test]
fn calendar_cancel_forgets_try() {
    let lab = lab();
    let (entered, _release) = lab.fake.gate_calendar();
    let fetcher = lab.fetcher.clone();
    let task = lab.fake.schedule.runtime.spawn("test.cal", async move {
        fetcher
            .schedule()
            .freshness
            .calendar_if_old(&fetcher, "SEM1", "timetable", false)
            .await
    });
    block_on(entered.recv()).unwrap();
    // Cancel mid-fetch (sign-out): cancels the Flight task, drops TryGuard and forgets SEM1.
    lab.fake.schedule.cancel_all();
    assert!(!block_on(task));
    assert_eq!(lab.fake.calendar_fetches(), 1);

    // Immediately trying again (0 ms elapsed) runs and succeeds.
    lab.fake.calendar_answer(Ok(4));
    assert!(block_on(lab.fake.schedule.freshness.calendar_if_old(
        &lab.fetcher,
        "SEM1",
        "timetable",
        false,
    )));
    assert_eq!(lab.fake.calendar_fetches(), 2);
}

#[test]
fn calendar_second_caller_joins_in_flight_fetch() {
    let lab = lab();
    lab.fake.calendar_answer(Ok(5));
    let (entered, release) = lab.fake.gate_calendar();
    let key = RunKey::Calendar {
        semester: "SEM1".into(),
    };
    let joined = lab.fake.schedule.flight.watch_joined(&key);
    let fetcher1 = lab.fetcher.clone();
    let first = lab.fake.schedule.runtime.spawn("test.cal1", async move {
        fetcher1
            .schedule()
            .freshness
            .calendar_if_old(&fetcher1, "SEM1", "timetable", false)
            .await
    });
    block_on(entered.recv()).unwrap();
    let fetcher2 = lab.fetcher.clone();
    let second = lab.fake.schedule.runtime.spawn("test.cal2", async move {
        fetcher2
            .schedule()
            .freshness
            .calendar_if_old(&fetcher2, "SEM1", "attendance", true)
            .await
    });
    block_on(joined.recv()).unwrap();
    release.close();
    assert!(block_on(first));
    assert!(block_on(second));
    assert_eq!(lab.fake.calendar_fetches(), 1);
}

#[test]
fn exam_day_only_with_paper_today_and_auto_refresh() {
    let lab = lab();
    // Set clock to an exact IST day.
    lab.clock.advance(20_000 * 86_400_000);
    let today = vtop_analytics::records::ist_day(lab.clock.now_ms());

    // No paper today -> no fetch.
    lab.fake.set_exam_days(vec![today + 1]);
    assert!(!block_on(lab.fake.schedule.freshness.exams_if_exam_today(
        &lab.fetcher,
        "SEM1",
        "timetable",
    )));
    assert_eq!(lab.fake.exams_fetches(), 0);

    // Paper today, but Auto Refresh off -> no fetch.
    lab.fake.set_exam_days(vec![today]);
    lab.fake
        .set_setting(SettingChange::AutoRefresh { value: false });
    assert!(!block_on(lab.fake.schedule.freshness.exams_if_exam_today(
        &lab.fetcher,
        "SEM1",
        "timetable",
    )));
    assert_eq!(lab.fake.exams_fetches(), 0);

    // Auto Refresh on and paper today -> fetches once, then respects RETRY_MS.
    lab.fake
        .set_setting(SettingChange::AutoRefresh { value: true });
    lab.fake.exams_answer(Ok(3));
    assert!(block_on(lab.fake.schedule.freshness.exams_if_exam_today(
        &lab.fetcher,
        "SEM1",
        "timetable",
    )));
    assert_eq!(lab.fake.exams_fetches(), 1);

    lab.clock.advance((RETRY_MS - 1) as u64);
    assert!(!block_on(lab.fake.schedule.freshness.exams_if_exam_today(
        &lab.fetcher,
        "SEM1",
        "timetable",
    )));
    assert_eq!(lab.fake.exams_fetches(), 1);

    lab.clock.advance(1);
    assert!(block_on(lab.fake.schedule.freshness.exams_if_exam_today(
        &lab.fetcher,
        "SEM1",
        "timetable",
    )));
    assert_eq!(lab.fake.exams_fetches(), 2);
}
