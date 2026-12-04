use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use futures::FutureExt;
use futures::future::BoxFuture;
use smol::future::{block_on, poll_once};

use super::*;
use crate::runtime::{Clock, ManualClock, Runtime};
use crate::sync::Schedule;
use crate::sync::watch::{PageListener, PageWatch};
use vmate_domain::activity::{PageFetched, TrackEnd};
use vmate_domain::policy::page_state::{PageActivity, PageData, PageSnapshot, PageStatus};
use vmate_domain::policy::problem::Problem;
use vmate_domain::policy::settings_rows::{SettingChange, Settings};

struct FakeFetcher {
    schedule: Schedule,
    settings: Arc<Mutex<Settings>>,
    on_screen: AtomicBool,
    unattended: Mutex<HashSet<String>>,
    problems: Mutex<Vec<Problem>>,
    batched: Mutex<Vec<String>>,
    cached: Mutex<HashMap<String, PageData>>,
    batch_calls: Mutex<Vec<Vec<String>>>,
    batch_result: Mutex<Result<(), CoreError>>,
    batch_advance_ms: Mutex<u64>,
    batch_gate: Mutex<Option<(smol::channel::Sender<()>, smol::channel::Receiver<()>)>>,
    clock: ManualClock,
    semester: Mutex<Option<String>>,
    calendar_calls: AtomicUsize,
    page_fetches: Mutex<HashMap<PageId, usize>>,
    mismatched: Mutex<Vec<String>>,
    history_calls: Mutex<Vec<String>>,
    history_result: Mutex<Result<(), CoreError>>,
}

impl FakeFetcher {
    fn new(clock: ManualClock) -> Arc<Self> {
        let settings = Arc::new(Mutex::new(Settings::default()));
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
            on_screen: AtomicBool::new(true),
            unattended: Mutex::default(),
            problems: Mutex::default(),
            batched: Mutex::new(crate::remote::route::batch::batched_pages()),
            cached: Mutex::default(),
            batch_calls: Mutex::default(),
            batch_result: Mutex::new(Ok(())),
            batch_advance_ms: Mutex::new(0),
            batch_gate: Mutex::default(),
            clock,
            semester: Mutex::new(Some("SEM1".into())),
            calendar_calls: AtomicUsize::new(0),
            page_fetches: Mutex::default(),
            mismatched: Mutex::default(),
            history_calls: Mutex::default(),
            history_result: Mutex::new(Ok(())),
        })
    }

    fn set_setting(&self, change: SettingChange) {
        self.settings.lock().unwrap().apply(change);
    }

    fn set_shown(&self, on: bool) {
        self.on_screen.store(on, Ordering::SeqCst);
    }

    fn has_unattended(&self) -> bool {
        !self.unattended.lock().unwrap().is_empty()
    }

    fn problems(&self) -> Vec<Problem> {
        self.problems.lock().unwrap().clone()
    }

    fn set_batched(&self, names: Vec<&str>) {
        *self.batched.lock().unwrap() = names.into_iter().map(str::to_owned).collect();
    }

    fn set_cached(&self, id: &str, updated_at: i64) {
        self.cached.lock().unwrap().insert(
            id.into(),
            PageData {
                updated_at,
                count: None,
            },
        );
    }

    fn set_cached_data(&self, id: &str, data: PageData) {
        self.cached.lock().unwrap().insert(id.into(), data);
    }

    fn set_batch_result(&self, res: Result<(), CoreError>) {
        *self.batch_result.lock().unwrap() = res;
    }

    fn set_batch_duration_ms(&self, ms: u64) {
        *self.batch_advance_ms.lock().unwrap() = ms;
    }

    fn gate_batch(&self) -> (smol::channel::Receiver<()>, smol::channel::Sender<()>) {
        let (entered_tx, entered_rx) = smol::channel::bounded(1);
        let (release_tx, release_rx) = smol::channel::bounded(1);
        *self.batch_gate.lock().unwrap() = Some((entered_tx, release_rx));
        (entered_rx, release_tx)
    }

    fn set_mismatched(&self, keys: Vec<&str>) {
        *self.mismatched.lock().unwrap() = keys.into_iter().map(str::to_owned).collect();
    }

    fn batch_calls(&self) -> Vec<Vec<String>> {
        self.batch_calls.lock().unwrap().clone()
    }

    fn calendar_calls(&self) -> usize {
        self.calendar_calls.load(Ordering::SeqCst)
    }

    fn page_fetches(&self, page: PageId) -> usize {
        *self.page_fetches.lock().unwrap().get(&page).unwrap_or(&0)
    }

    fn history_calls(&self) -> Vec<String> {
        self.history_calls.lock().unwrap().clone()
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
        self.semester.lock().unwrap().clone()
    }

    fn on_screen(&self) -> bool {
        self.on_screen.load(Ordering::SeqCst)
    }

    fn resumed(&self) -> smol::channel::Receiver<()> {
        smol::channel::bounded(1).1
    }

    fn mark_unattended(&self, flow: &str, on: bool) {
        let mut set = self.unattended.lock().unwrap();
        if on {
            set.insert(flow.to_owned());
        } else {
            set.remove(flow);
        }
    }

    fn report_background_problem(&self, problem: Problem) {
        self.problems.lock().unwrap().push(problem);
    }

    fn cached_page(&self, page: PageId, _item: &str, _flow: &str) -> Option<PageData> {
        self.cached.lock().unwrap().get(page.name()).copied()
    }

    fn cached_semesters_at(&self, _flow: &str) -> Option<i64> {
        self.cached
            .lock()
            .unwrap()
            .get("semesters")
            .map(|data| data.updated_at)
    }

    fn batched_pages(&self) -> Vec<String> {
        self.batched.lock().unwrap().clone()
    }

    fn fetch_pages(
        self: Arc<Self>,
        _flow: String,
        names: Vec<String>,
    ) -> BoxFuture<'static, Result<Vec<PageFetched>, CoreError>> {
        async move {
            self.batch_calls.lock().unwrap().push(names.clone());
            let gate = self.batch_gate.lock().unwrap().take();
            if let Some((entered, release)) = gate {
                let _ = entered.send(()).await;
                let _ = release.recv().await;
            }
            let advance = *self.batch_advance_ms.lock().unwrap();
            if advance > 0 {
                self.clock.advance(advance);
            }
            self.batch_result.lock().unwrap().clone()?;
            Ok(names
                .into_iter()
                .map(|name| PageFetched { name, error: None })
                .collect())
        }
        .boxed()
    }

    fn mismatched_attendance_details(&self, _flow: &str) -> Vec<String> {
        self.mismatched.lock().unwrap().clone()
    }

    fn fetch_page(
        self: Arc<Self>,
        page: PageId,
        item: &str,
        _flow: String,
    ) -> BoxFuture<'static, Result<PageData, CoreError>> {
        *self.page_fetches.lock().unwrap().entry(page).or_default() += 1;
        let item = item.to_owned();
        async move {
            match page {
                PageId::Calendar => {
                    self.calendar_calls.fetch_add(1, Ordering::SeqCst);
                    Ok(PageData {
                        updated_at: self.clock.now_ms() / 1000,
                        count: Some(4),
                    })
                }
                PageId::AttendanceDetail => {
                    self.history_calls.lock().unwrap().push(item);
                    self.history_result.lock().unwrap().clone()?;
                    Ok(PageData {
                        updated_at: self.clock.now_ms() / 1000,
                        count: Some(1),
                    })
                }
                _ => Ok(PageData {
                    updated_at: 999,
                    count: Some(1),
                }),
            }
        }
        .boxed()
    }
}

struct Lab {
    fake: Arc<FakeFetcher>,
    fetcher: Arc<dyn PageFetcher>,
    clock: ManualClock,
}

fn lab() -> Lab {
    let clock = ManualClock::default();
    // Start well past epoch so cached updated_at values are positive.
    clock.advance(100 * 3_600_000);
    let fake = FakeFetcher::new(clock.clone());
    let fetcher: Arc<dyn PageFetcher> = fake.clone();
    Lab {
        fake,
        fetcher,
        clock,
    }
}

#[test]
fn sweep_waits_for_quiet_and_idle_activity() {
    let lab = lab();
    let active = lab
        .fake
        .schedule
        .activity
        .start("f.user", "Refreshing attendance");
    assert!(lab.fake.schedule.sweep.after_fetch(&lab.fetcher, 100));
    let mut done = lab.fake.schedule.sweep.wait_done();

    // While user activity is running, advancing past QUIET_MS does not trigger the batch.
    lab.clock.advance(QUIET_MS);
    assert!(block_on(poll_once(&mut done)).is_none());
    assert!(lab.fake.batch_calls().is_empty());

    // Once activity ends, the sweep enters the QUIET_MS sleep.
    lab.fake.schedule.activity.end(active, TrackEnd::Done);
    lab.clock.wait_for_sleepers(1);
    lab.clock.advance(QUIET_MS - 1);
    assert!(block_on(poll_once(&mut done)).is_none());
    assert!(lab.fake.batch_calls().is_empty());

    // Reaching QUIET_MS runs the batch and calendar refresh.
    lab.clock.advance(1);
    assert_eq!(block_on(done).unwrap(), Step::Continue);
    assert_eq!(lab.fake.batch_calls().len(), 1);
    assert_eq!(lab.fake.calendar_calls(), 1);
}

#[test]
fn sweep_stops_at_first_failure_slow_or_dropped() {
    // 1) Failure: stops immediately; calendar and histories don't run; toasts only when enabled.
    {
        let lab = lab();
        lab.fake.set_batch_result(Err(CoreError::Offline));
        lab.fake.set_mismatched(vec!["CSE1001.theory"]);
        lab.fake
            .set_setting(SettingChange::ShowBackgroundErrors { value: true });
        assert!(lab.fake.schedule.sweep.after_fetch(&lab.fetcher, 100));
        let done = lab.fake.schedule.sweep.wait_done();
        lab.clock.wait_for_sleepers(1);
        lab.clock.advance(QUIET_MS);
        let end = block_on(done).unwrap();
        assert!(
            matches!(&end, Step::Stop(reason) if reason.contains("failed: Offline")),
            "{end:?}"
        );
        assert_eq!(lab.fake.calendar_calls(), 0);
        assert!(lab.fake.history_calls().is_empty());
        let problems = lab.fake.problems();
        assert_eq!(problems.len(), 1);
        assert!(!problems[0].user_initiated);
    }

    // 2) Slow page: batch succeeds but exceeds SlowPage * count; stops before calendar/histories.
    {
        let lab = lab();
        let slow_page_s = u64::try_from(lab.fake.settings().tunable(TunableKey::SlowPage)).unwrap();
        // 5 pages in batch -> limit is slow_page_s * 1000 * 5.
        lab.fake.set_batch_duration_ms(slow_page_s * 1000 * 5 + 1);
        lab.fake.set_mismatched(vec!["CSE1001.theory"]);
        assert!(lab.fake.schedule.sweep.after_fetch(&lab.fetcher, 100));
        let done = lab.fake.schedule.sweep.wait_done();
        lab.clock.wait_for_sleepers(1);
        lab.clock.advance(QUIET_MS);
        let end = block_on(done).unwrap();
        assert!(
            matches!(&end, Step::Stop(reason) if reason.starts_with("network is slow")),
            "{end:?}"
        );
        assert_eq!(lab.fake.calendar_calls(), 0);
        assert!(lab.fake.history_calls().is_empty());
    }

    // 3) Dropped: lane held past QueueDrop for a cached batch -> stops without background toast.
    {
        let lab = lab();
        lab.fake
            .set_setting(SettingChange::ShowBackgroundErrors { value: true });
        lab.fake.set_setting(SettingChange::Tunable {
            key: TunableKey::FetchLanesMax,
            value: Some(1),
        });
        let stale_at = lab.clock.now_ms() / 1000 - 20 * 3600;
        for candidate in BATCH_CANDIDATES {
            lab.fake.set_cached(candidate.id(), stale_at);
        }
        let (release, hold) = smol::channel::bounded::<()>(1);
        let blocker = lab.fake.schedule.flight.start(
            RunKey::Page {
                page: PageId::Profile,
                item: String::new(),
                semester: Some("SEM1".into()),
            },
            "f.hold",
            RunOpts::default(),
            async move {
                let _ = hold.recv().await;
                Ok(())
            },
        );
        assert!(lab.fake.schedule.sweep.after_fetch(&lab.fetcher, 100));
        let done = lab.fake.schedule.sweep.wait_done();
        lab.clock.wait_for_sleepers(1);
        lab.clock.advance(QUIET_MS);
        // Wait until every sweep batch page ticket is queued in Flight.
        let attendance_key = lab.fake.run_key(PageId::Attendance, "");
        let semesters_key = RunKey::Semesters {
            semester: lab.fake.selected_semester(),
        };
        while !lab.fake.schedule.flight.is_running(&attendance_key)
            || !lab.fake.schedule.flight.is_running(&semesters_key)
        {
            std::thread::yield_now();
        }
        // Advance past QueueDrop (default 60 s), then release blocker so the queue drops the sweep.
        let drop_ms =
            u64::try_from(lab.fake.settings().tunable(TunableKey::QueueDrop)).unwrap() * 1000 + 1;
        lab.clock.advance(drop_ms);
        release.close();
        block_on(blocker.result).unwrap();
        let end = block_on(done).unwrap();
        assert!(
            matches!(&end, Step::Stop(reason) if reason.ends_with("waited too long")),
            "{end:?}"
        );
        assert!(lab.fake.batch_calls().is_empty());
        assert!(lab.fake.problems().is_empty());
    }
}

#[test]
fn a_batch_over_the_core_runs_on_one_lane() {
    let clock = ManualClock::default();
    let (core, vtop) = crate::test_vtop::signed_in("sweep-core", &clock);
    core.events.set_shown_for_test(true);
    core.settings.set(SettingChange::Tunable {
        key: TunableKey::FetchLanesMax,
        value: Some(1),
    });
    let fetcher: Arc<dyn PageFetcher> = core.clone();
    assert!(core.schedule.sweep.after_fetch(&fetcher, 100));
    let mut done = core.schedule.sweep.wait_done();
    // Time moves only while the sweep waits for quiet (before the batch, each history).
    loop {
        if let Some(end) = block_on(poll_once(&mut done)) {
            assert_eq!(end.unwrap(), Step::Continue);
            break;
        }
        if clock.sleepers() > 0 {
            clock.advance(QUIET_MS);
        }
        std::thread::yield_now();
    }
    let asked = vtop.asked();
    // One request a page, the batch's made inside its first page's run.
    for page in ["attendance", "timetable", "marks", "exam_schedule"] {
        assert_eq!(
            asked.iter().filter(|a| *a == page).count(),
            1,
            "{page}: {asked:?}"
        );
    }
}

#[test]
fn sweep_skips_pages_on_screen() {
    let lab = lab();
    lab.fake.schedule.flight.shown("attendance", true);
    lab.fake.schedule.flight.shown("marks", true);
    lab.fake.set_mismatched(vec!["CSE1001.theory"]);
    assert!(lab.fake.schedule.sweep.after_fetch(&lab.fetcher, 100));
    let done = lab.fake.schedule.sweep.wait_done();
    lab.clock.wait_for_sleepers(1);
    lab.clock.advance(QUIET_MS);
    assert_eq!(block_on(done).unwrap(), Step::Continue);
    // Batch omitted attendance and marks; histories skipped because attendance is shown.
    assert_eq!(
        lab.fake.batch_calls(),
        vec![vec![
            "timetable".to_owned(),
            "exam_schedule".to_owned(),
            "semesters".to_owned(),
        ]]
    );
    assert!(lab.fake.history_calls().is_empty());

    // Unshow attendance, mark one history as shown, advance past cooldown: only the other runs.
    lab.fake.schedule.flight.shown("attendance", false);
    lab.fake.schedule.flight.shown("timetable", true);
    lab.fake.schedule.flight.shown("exams", true);
    lab.fake.schedule.flight.shown("semesters", true);
    let fresh_at = lab.clock.now_ms() / 1000;
    lab.fake.set_cached("attendance", fresh_at);
    lab.fake
        .schedule
        .flight
        .shown("history.CSE1001.theory", true);
    lab.fake
        .set_mismatched(vec!["CSE1001.theory", "CSE2001.theory"]);
    let cooldown_ms =
        u64::try_from(lab.fake.settings().tunable(TunableKey::SweepCooldown)).unwrap() * 60_000;
    lab.clock.advance(cooldown_ms);
    assert!(lab.fake.schedule.sweep.after_fetch(&lab.fetcher, 100));
    let done = lab.fake.schedule.sweep.wait_done();
    lab.clock.wait_for_sleepers(1);
    lab.clock.advance(QUIET_MS);
    assert_eq!(block_on(done).unwrap(), Step::Continue);
    assert_eq!(lab.fake.history_calls(), vec!["CSE2001.theory".to_owned()]);
}

#[test]
fn sweep_needs_quick_fetch_fast_link_auto_refresh_and_shown() {
    let lab = lab();
    let quick_ms = i64::from(lab.fake.settings().tunable(TunableKey::SweepQuick)) * 1000;

    // 1) Fetch slower than SweepQuick -> refused.
    assert!(
        !lab.fake
            .schedule
            .sweep
            .after_fetch(&lab.fetcher, quick_ms + 1)
    );

    // 2) Slow link (UDP) -> refused; recover with 3 fast non-UDP fetches.
    lab.fake.schedule.flight.fetched("f", 100, true);
    assert!(lab.fake.schedule.flight.slow_link());
    assert!(!lab.fake.schedule.sweep.after_fetch(&lab.fetcher, 100));
    for _ in 0..3 {
        lab.fake.schedule.flight.fetched("f", 100, false);
    }
    assert!(!lab.fake.schedule.flight.slow_link());

    // 3) Auto Refresh off -> refused.
    lab.fake
        .set_setting(SettingChange::AutoRefresh { value: false });
    assert!(!lab.fake.schedule.sweep.after_fetch(&lab.fetcher, 100));
    lab.fake
        .set_setting(SettingChange::AutoRefresh { value: true });

    // 4) App not on screen -> refused.
    lab.fake.set_shown(false);
    assert!(!lab.fake.schedule.sweep.after_fetch(&lab.fetcher, 100));
    lab.fake.set_shown(true);

    // 5) All 4 met -> starts, and cooldown blocks an immediate second run.
    assert!(lab.fake.schedule.sweep.after_fetch(&lab.fetcher, quick_ms));
    let done = lab.fake.schedule.sweep.wait_done();
    lab.clock.wait_for_sleepers(1);
    // App leaves during QUIET_MS -> stops without fetching.
    lab.fake.set_shown(false);
    lab.clock.advance(QUIET_MS);
    assert_eq!(
        block_on(done).unwrap(),
        Step::Stop("app left or auto refresh off".into())
    );
    assert!(lab.fake.batch_calls().is_empty());

    // Still within cooldown -> refused even after returning to screen.
    lab.fake.set_shown(true);
    assert!(!lab.fake.schedule.sweep.after_fetch(&lab.fetcher, 100));

    // Past cooldown -> starts again.
    let cooldown_ms =
        u64::try_from(lab.fake.settings().tunable(TunableKey::SweepCooldown)).unwrap() * 60_000;
    lab.clock.advance(cooldown_ms);
    assert!(lab.fake.schedule.sweep.after_fetch(&lab.fetcher, 100));
    let done = lab.fake.schedule.sweep.wait_done();
    lab.clock.wait_for_sleepers(1);
    lab.clock.advance(QUIET_MS);
    assert_eq!(block_on(done).unwrap(), Step::Continue);
    assert_eq!(lab.fake.batch_calls().len(), 1);
}

#[test]
fn batch_uses_only_batched_pages() {
    // Every real sweep candidate is in batched_pages().
    let real_batched: HashSet<String> = crate::remote::route::batch::batched_pages()
        .into_iter()
        .collect();
    for candidate in BATCH_CANDIDATES {
        assert!(
            real_batched.contains(candidate.engine_name()),
            "{} missing from batched_pages()",
            candidate.engine_name()
        );
    }

    // When only a subset is batched, the sweep sends only those in BATCH_CANDIDATES order.
    let lab = lab();
    lab.fake.set_batched(vec!["marks", "attendance"]);
    let ran_unattended = Arc::new(AtomicBool::new(false));
    assert!(lab.fake.schedule.sweep.after_fetch(&lab.fetcher, 100));
    let done = lab.fake.schedule.sweep.wait_done();
    lab.clock.wait_for_sleepers(1);
    // While sweep runs, its flow is marked unattended.
    if lab.fake.has_unattended() {
        ran_unattended.store(true, Ordering::SeqCst);
    }
    lab.clock.advance(QUIET_MS);
    assert_eq!(block_on(done).unwrap(), Step::Continue);
    assert!(ran_unattended.load(Ordering::SeqCst));
    assert!(!lab.fake.has_unattended());
    assert_eq!(
        lab.fake.batch_calls(),
        vec![vec!["attendance".to_owned(), "marks".to_owned()]]
    );
}

#[test]
fn sweep_history_joins_shared_flight_key_and_refetches_after() {
    let lab = lab();
    let fresh_at = lab.clock.now_ms() / 1000;
    for candidate in BATCH_CANDIDATES {
        lab.fake.set_cached(candidate.id(), fresh_at);
    }
    lab.fake.set_mismatched(vec!["CSE1001.theory"]);
    let key = lab.fake.run_key(PageId::AttendanceDetail, "CSE1001.theory");
    assert_eq!(key.to_string(), "attendance_detail/CSE1001.theory/SEM1");

    // Hold an in-flight run on the unified key (without holding activity so sweep enters Flight).
    let (release, hold) = smol::channel::bounded::<()>(1);
    let held =
        lab.fake
            .schedule
            .flight
            .start(key.clone(), "f.other", RunOpts::default(), async move {
                let _ = hold.recv().await;
                Ok(())
            });
    assert!(lab.fake.schedule.sweep.after_fetch(&lab.fetcher, 100));
    let joined = lab.fake.schedule.flight.watch_joined(&key);
    let done = lab.fake.schedule.sweep.wait_done();
    lab.clock.wait_for_sleepers(1);
    lab.clock.advance(QUIET_MS);
    block_on(joined.recv()).unwrap();
    release.close();
    block_on(held.result).unwrap();
    assert_eq!(block_on(done).unwrap(), Step::Continue);
    // Sweep joined the in-flight run instead of making a second VTOP request.
    assert!(lab.fake.history_calls().is_empty());

    // Once finished, the next fetch under that key runs afresh.
    let ran = Arc::new(AtomicBool::new(false));
    let ran_flag = ran.clone();
    let next = lab
        .fake
        .schedule
        .flight
        .start(key, "f.after", RunOpts::default(), async move {
            ran_flag.store(true, Ordering::SeqCst);
            Ok(())
        });
    assert!(!next.joined);
    block_on(next.result).unwrap();
    assert!(ran.load(Ordering::SeqCst));
}

#[test]
fn sweep_batch_page_joins_page_watch_fetch() {
    // 1) PageWatch/single-page attendance fetch is in flight -> sweep batch omits attendance
    //    and joins that run (one attendance request).
    {
        let lab = lab();
        let att_key = lab.fake.run_key(PageId::Attendance, "");
        let (release, hold) = smol::channel::bounded::<()>(1);
        let held = lab.fake.schedule.flight.start(
            att_key.clone(),
            "f.watch",
            RunOpts::default(),
            async move {
                let _ = hold.recv().await;
                Ok(())
            },
        );
        let joined = lab.fake.schedule.flight.watch_joined(&att_key);
        assert!(lab.fake.schedule.sweep.after_fetch(&lab.fetcher, 100));
        let done = lab.fake.schedule.sweep.wait_done();
        lab.clock.wait_for_sleepers(1);
        lab.clock.advance(QUIET_MS);
        block_on(joined.recv()).unwrap();
        release.close();
        block_on(held.result).unwrap();
        assert_eq!(block_on(done).unwrap(), Step::Continue);
        // Sweep fetched the other 4 pages in one batch and did NOT refetch attendance.
        assert_eq!(
            lab.fake.batch_calls(),
            vec![vec![
                "timetable".to_owned(),
                "marks".to_owned(),
                "exam_schedule".to_owned(),
                "semesters".to_owned(),
            ]]
        );
    }

    // 2) Sweep batch starts first -> a PageWatch opening attendance joins the sweep's
    //    Flight run instead of sending a second attendance request.
    {
        struct Heard(smol::channel::Sender<PageStatus>);
        impl PageListener for Heard {
            fn on_snapshot(&self, snapshot: PageSnapshot) {
                let _ = self.0.try_send(snapshot.status);
            }
        }

        let lab = lab();
        let att_key = lab.fake.run_key(PageId::Attendance, "");
        let (entered, release) = lab.fake.gate_batch();
        assert!(lab.fake.schedule.sweep.after_fetch(&lab.fetcher, 100));
        let done = lab.fake.schedule.sweep.wait_done();
        lab.clock.wait_for_sleepers(1);
        lab.clock.advance(QUIET_MS);
        block_on(entered.recv()).unwrap();

        let joined = lab.fake.schedule.flight.watch_joined(&att_key);
        let (tx, rx) = smol::channel::unbounded();
        let _watch = PageWatch::open(
            lab.fetcher.clone(),
            "f.open",
            PageId::Attendance,
            "",
            Arc::new(Heard(tx)),
        );
        block_on(joined.recv()).unwrap();
        // Simulate the batch saving attendance to disk before finishing.
        lab.fake.set_cached_data(
            PageId::Attendance.name(),
            PageData {
                updated_at: 500,
                count: Some(4),
            },
        );
        release.close();
        assert_eq!(block_on(done).unwrap(), Step::Continue);
        loop {
            let status = block_on(rx.recv()).unwrap();
            if matches!(
                status,
                PageStatus::Ready {
                    updated_at: 500,
                    activity: PageActivity::Idle,
                    ..
                }
            ) {
                break;
            }
        }
        assert_eq!(lab.fake.page_fetches(PageId::Attendance), 0);
        assert_eq!(lab.fake.batch_calls().len(), 1);
    }
}
