//! Watches over a fake page on a manual clock; the status machine's rules are tested in
//! `vmate_domain::policy::page_state`.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use futures::FutureExt;
use futures::future::BoxFuture;
use futures_lite::future::block_on;

use super::{PageListener, PageWatch, line_fields};
use crate::Core;
use crate::runtime::{ManualClock, Runtime};
use crate::sync::{PageFetcher, RunOpts, Schedule, histories_refresh_on};
use vmate_domain::policy::page_state::{
    PageActivity, PageContent, PageData, PageId, PageSnapshot, PageStatus,
};
use vmate_domain::policy::problem::CoreError;
use vmate_domain::policy::problem::{Problem, ProblemKind};
use vmate_domain::policy::queue::RunKey;
use vmate_domain::policy::settings_rows::{SettingChange, Settings, TunableKey};

fn offline() -> Problem {
    Problem {
        kind: ProblemKind::Offline,
        title: "Offline".into(),
        message: "Connect and try again.".into(),
        flow: "f1".into(),
        retryable: true,
        user_initiated: true,
        scope: None,
    }
}

fn at(updated_at: i64) -> PageData {
    PageData {
        updated_at,
        count: None,
    }
}

fn loading() -> PageStatus {
    PageStatus::Loading { waiting: None }
}

fn stale() -> PageActivity {
    PageActivity::Stale { problem: offline() }
}

#[test]
fn log_fields_match_kotlin() {
    let shown = PageStatus::Ready {
        updated_at: 100,
        count: Some(7),
        flow: "f".into(),
        activity: stale(),
    };
    let fields = line_fields(
        "stale_kept",
        &shown,
        42,
        160,
        &[("error", "Offline".into())],
    );
    let keys: Vec<&str> = fields.iter().map(|(key, _)| *key).collect();
    assert_eq!(
        keys,
        ["state", "kind", "ms", "count", "age_s", "problem", "error"]
    );
    let values: Vec<&str> = fields.iter().map(|(_, value)| value.as_str()).collect();
    assert_eq!(
        values,
        ["stale_kept", "Ready", "42", "7", "60", "Offline", "Offline"]
    );
    let none = line_fields("no_cache", &loading(), 3, 0, &[]);
    assert_eq!(
        none.iter().map(|(key, _)| *key).collect::<Vec<_>>(),
        ["state", "kind", "ms"]
    );
}

// Watches over a lightweight fake PageFetcher (no Core, Store, or Edge).

type CachedReadHook = Box<dyn FnOnce(&str) + Send>;

/// A fake fetcher whose cache and fetch the test sets; a fetch waits for `gate` (when set) and
/// saves what it got, as the real ones do.
struct FakeFetcher {
    schedule: Schedule,
    settings: Arc<Mutex<Settings>>,
    resumed: Mutex<Vec<async_channel::Sender<()>>>,
    saved: Mutex<Option<PageData>>,
    answer: Mutex<Option<PageData>>,
    gate: Mutex<Option<async_channel::Receiver<()>>>,
    on_cached_read: Mutex<Option<CachedReadHook>>,
    fetches: AtomicUsize,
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
            resumed: Mutex::default(),
            saved: Mutex::default(),
            answer: Mutex::default(),
            gate: Mutex::default(),
            on_cached_read: Mutex::default(),
            fetches: AtomicUsize::new(0),
        })
    }

    fn set_setting(&self, change: SettingChange) {
        self.settings.lock().unwrap().apply(change);
    }

    fn notify_resumed(&self) {
        self.resumed
            .lock()
            .unwrap()
            .retain(|tx| tx.try_send(()).is_ok());
    }

    fn saved(&self, data: Option<PageData>) {
        *self.saved.lock().unwrap() = data;
    }

    fn answer(&self, updated_at: i64) {
        *self.answer.lock().unwrap() = Some(PageData {
            updated_at,
            count: Some(1),
        });
    }

    /// Fetches wait until the returned sender closes.
    fn gated(&self) -> async_channel::Sender<()> {
        let (open, wait) = async_channel::bounded(1);
        *self.gate.lock().unwrap() = Some(wait);
        open
    }

    fn fetches(&self) -> usize {
        self.fetches.load(Ordering::SeqCst)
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
        let (tx, rx) = async_channel::unbounded();
        self.resumed.lock().unwrap().push(tx);
        rx
    }

    fn mark_unattended(&self, _flow: &str, _on: bool) {}

    fn report_background_problem(&self, _problem: Problem) {}

    fn cached_page(&self, _page: &PageId, _item: &str, flow: &str) -> Option<PageData> {
        let hook = self.on_cached_read.lock().unwrap().take();
        if let Some(hook) = hook {
            hook(flow);
        }
        *self.saved.lock().unwrap()
    }

    fn cached_content(&self, _page: &PageId, _item: &str, _flow: &str) -> Option<PageContent> {
        self.saved.lock().unwrap().map(|data| PageContent::Marks {
            data: vtop_analytics::marks::Marks {
                semester_id: String::new(),
                courses: Vec::new(),
                updated_at: data.updated_at,
            },
        })
    }

    fn fetch_page(
        self: Arc<Self>,
        _page: PageId,
        _item: &str,
        _flow: String,
    ) -> BoxFuture<'static, Result<PageData, CoreError>> {
        self.fetches.fetch_add(1, Ordering::SeqCst);
        async move {
            let gate = self.gate.lock().unwrap().clone();
            if let Some(gate) = gate {
                gate.recv().await.ok();
            }
            let answer = self.answer.lock().unwrap().ok_or(CoreError::Offline)?;
            *self.saved.lock().unwrap() = Some(answer);
            Ok(answer)
        }
        .boxed()
    }
}

/// Every status, in order.
struct Heard(async_channel::Sender<PageStatus>);

impl PageListener for Heard {
    fn on_snapshot(&self, snapshot: PageSnapshot) {
        self.0.try_send(snapshot.status).unwrap();
    }
}

/// Every full snapshot (status + delta content), in order.
struct HeardSnapshots(async_channel::Sender<PageSnapshot>);

impl PageListener for HeardSnapshots {
    fn on_snapshot(&self, snapshot: PageSnapshot) {
        self.0.try_send(snapshot).unwrap();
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

impl Lab {
    fn open(&self) -> (Arc<PageWatch>, async_channel::Receiver<PageStatus>) {
        self.open_page(PageId::Marks, "")
    }

    fn open_page(
        &self,
        page: PageId,
        item: &str,
    ) -> (Arc<PageWatch>, async_channel::Receiver<PageStatus>) {
        let (heard, statuses) = async_channel::unbounded();
        let watch = PageWatch::open(
            self.fetcher.clone(),
            "f.open",
            page,
            item,
            Arc::new(Heard(heard)),
        );
        (watch, statuses)
    }

    /// [`Lab::open`], once its fetch holds a lane (it shows Loading a moment before).
    fn open_fetching(&self) -> (Arc<PageWatch>, async_channel::Receiver<PageStatus>) {
        let flight = &self.fake.schedule.flight;
        let marks = self.fake.run_key(PageId::Marks, "");
        let changes = flight.watch_running();
        let opened = self.open();
        while !flight.is_running(&marks) {
            block_on(changes.recv()).unwrap();
        }
        opened
    }

    /// Waits until nothing runs under `key`.
    fn settle(&self, key: &RunKey) {
        let flight = &self.fake.schedule.flight;
        let changes = flight.watch_running();
        while flight.is_running(key) {
            block_on(changes.recv()).unwrap();
        }
    }
}

/// The next status that matches.
fn until(
    statuses: &async_channel::Receiver<PageStatus>,
    wanted: impl Fn(&PageStatus) -> bool,
) -> PageStatus {
    loop {
        let status = block_on(statuses.recv()).unwrap();
        if wanted(&status) {
            return status;
        }
    }
}

fn is_ready_at(updated_at: i64) -> impl Fn(&PageStatus) -> bool {
    move |status| matches!(status, PageStatus::Ready { updated_at: at, activity: PageActivity::Idle, .. } if *at == updated_at)
}

fn is_loading(status: &PageStatus) -> bool {
    matches!(status, PageStatus::Loading { waiting: None })
}

#[test]
fn open_reads_cache_then_fetches_when_none() {
    let lab = lab();
    lab.fake.answer(100);
    let (watch, statuses) = lab.open();
    assert_eq!(watch.key(), "marks//null");
    until(&statuses, is_loading);
    until(&statuses, is_ready_at(100));
    block_on(watch.opened.clone());
    assert_eq!(lab.fake.fetches(), 1);
    assert!(
        lab.fake
            .schedule
            .fetched(&lab.fake.run_key(PageId::Marks, ""))
    );
}

#[test]
fn open_rejoins_running_fetch_without_second_request() {
    let lab = lab();
    lab.fake.answer(100);
    let gate = lab.fake.gated();
    let (first, statuses) = lab.open_fetching();
    until(&statuses, is_loading);
    // The tab goes mid-fetch; the fetch runs on.
    first.stop();
    lab.fake.saved(Some(at(50)));
    let (again, statuses) = lab.open();
    until(&statuses, |s| {
        matches!(
            s,
            PageStatus::Ready {
                activity: PageActivity::Refreshing { .. },
                ..
            }
        )
    });
    gate.close();
    until(&statuses, is_ready_at(100));
    assert_eq!(lab.fake.fetches(), 1);
    block_on(again.opened.clone());
}

#[test]
fn open_within_just_fetched_skips_request() {
    let lab = lab();
    let marks = lab.fake.run_key(PageId::Marks, "");
    lab.fake.answer(100);
    let gate = lab.fake.gated();
    let (first, statuses) = lab.open_fetching();
    until(&statuses, is_loading);
    first.stop();
    gate.close();
    lab.settle(&marks);
    // Shown again: the cache is that fetch's result, so no second request.
    let (again, statuses) = lab.open();
    block_on(again.opened.clone());
    assert_eq!(
        block_on(statuses.recv()).unwrap(),
        PageStatus::Ready {
            updated_at: 100,
            count: Some(1),
            flow: "f.open".into(),
            activity: PageActivity::Idle,
        }
    );
    assert!(statuses.is_empty());
    assert_eq!(lab.fake.fetches(), 1);
    assert!(lab.fake.schedule.fetched(&marks));
}

#[test]
fn resume_fetches_only_when_stale_and_auto_refresh() {
    let lab = lab();
    lab.fake.saved(Some(at(0)));
    lab.fake
        .schedule
        .mark_fetched(&lab.fake.run_key(PageId::Marks, ""));
    let (watch, statuses) = lab.open();
    block_on(watch.opened.clone());
    // Fresh at open: nothing fetched. Back 7 h later (PageMaxAge is 6): fetched.
    lab.clock.advance(7 * 3_600_000);
    lab.fake.answer(25_200);
    lab.fake.notify_resumed();
    until(&statuses, is_ready_at(25_200));
    assert_eq!(lab.fake.fetches(), 1);
}

#[test]
fn waiting_text_after_300ms_names_running_page() {
    let lab = lab();
    lab.fake.set_setting(SettingChange::Tunable {
        key: TunableKey::FetchLanesMax,
        value: Some(1),
    });
    let (open, hold) = async_channel::bounded::<()>(1);
    let blocker = lab.fake.schedule.flight.start(
        lab.fake.run_key(PageId::Attendance, ""),
        "f.b",
        RunOpts::default(),
        async move {
            hold.recv().await.ok();
            Ok(at(1))
        },
    );
    lab.fake.answer(100);
    let (_watch, statuses) = lab.open();
    until(&statuses, is_loading);
    lab.clock.wait_for_sleepers(1);
    lab.clock.advance(300);
    assert_eq!(
        until(&statuses, |s| matches!(
            s,
            PageStatus::Loading { waiting: Some(_) }
        )),
        PageStatus::Loading {
            waiting: Some("Waiting for Attendance to finish".into())
        }
    );
    open.close();
    block_on(blocker.result).unwrap();
    until(&statuses, is_loading);
    until(&statuses, is_ready_at(100));
}

#[test]
fn close_stops_all_listener_calls() {
    let lab = lab();
    let marks = lab.fake.run_key(PageId::Marks, "");
    lab.fake.answer(100);
    let gate = lab.fake.gated();
    let (watch, statuses) = lab.open_fetching();
    until(&statuses, is_loading);
    watch.stop();
    gate.close();
    lab.settle(&marks);
    assert!(statuses.is_empty());
    // The fetch still counted: it ran to the end in the queue.
    assert!(lab.fake.schedule.flight.succeeded_within(&marks, 60_000));
}

#[test]
fn cancel_all_turns_loading_into_not_loaded_without_toast() {
    let lab = lab();
    lab.fake.answer(100);
    let _gate = lab.fake.gated();
    let (_watch, statuses) = lab.open_fetching();
    until(&statuses, is_loading);
    lab.fake.schedule.cancel_all();
    let PageStatus::Failed { problem } =
        until(&statuses, |s| matches!(s, PageStatus::Failed { .. }))
    else {
        unreachable!();
    };
    assert_eq!(problem.title, "Couldn't finish loading");
    assert!(!problem.toasts(false));
}

#[test]
fn reload_cache_updates_without_fetching() {
    let lab = lab();
    lab.fake.saved(Some(at(100)));
    lab.fake
        .schedule
        .mark_fetched(&lab.fake.run_key(PageId::AttendanceDetail, "CSE1001.theory"));
    let (watch, statuses) = lab.open_page(PageId::AttendanceDetail, "CSE1001.theory");
    block_on(watch.opened.clone());
    until(&statuses, is_ready_at(100));
    assert_eq!(lab.fake.fetches(), 0);

    // Background fetch writes a newer copy; reload_cache picks it up with no VTOP fetch.
    lab.fake.saved(Some(at(200)));
    watch.reload_cache("f.cache".into());
    until(&statuses, is_ready_at(200));
    assert_eq!(lab.fake.fetches(), 0);

    // Same timestamp again: no redundant status push and no fetch.
    watch.reload_cache("f.cache2".into());
    assert!(statuses.is_empty());
    assert_eq!(lab.fake.fetches(), 0);
}

#[test]
fn user_refresh_joins_same_watch_auto_fetch_and_promotes_problem() {
    let lab = lab();
    let marks = lab.fake.run_key(PageId::Marks, "");
    let gate = lab.fake.gated();
    // Automatic fetch on open starts (will fail with Offline because no answer is set).
    let (watch, statuses) = lab.open_fetching();
    until(&statuses, is_loading);
    let joined = lab.fake.schedule.flight.watch_joined(&marks);
    let watch_pull = watch.clone();
    let pull = std::thread::spawn(move || {
        block_on(watch_pull.refresh("f.pull".into(), "pull".into(), true))
    });
    block_on(joined.recv()).unwrap();
    gate.close();
    assert_eq!(pull.join().unwrap(), Err(CoreError::Offline));
    let PageStatus::Failed { problem } =
        until(&statuses, |s| matches!(s, PageStatus::Failed { .. }))
    else {
        unreachable!();
    };
    assert!(problem.user_initiated, "user pull promoted the joined run");
    assert!(statuses.is_empty(), "no duplicate status pushes");
    assert_eq!(lab.fake.fetches(), 1);
    block_on(watch.opened.clone());
}

#[test]
fn page_watch_and_history_sync_share_one_in_flight_request_and_refetch_after() {
    let lab = lab();
    let key = lab.fake.run_key(PageId::AttendanceDetail, "CSE1001.theory");

    // 1) History sync starts first (gated); PageWatch opens and joins the single request.
    lab.fake.answer(100);
    let gate = lab.fake.gated();
    let changes = lab.fake.schedule.flight.watch_running();
    let fetcher_sync = lab.fetcher.clone();
    let history_thread = std::thread::spawn(move || {
        block_on(histories_refresh_on(
            &fetcher_sync,
            "f.hist".into(),
            "attendance".into(),
            None,
            vec!["CSE1001.theory".into()],
        ))
    });
    while !lab.fake.schedule.flight.is_running(&key) {
        block_on(changes.recv()).unwrap();
    }
    let joined = lab.fake.schedule.flight.watch_joined(&key);
    let (watch, statuses) = lab.open_page(PageId::AttendanceDetail, "CSE1001.theory");
    until(&statuses, is_loading);
    block_on(joined.recv()).unwrap();
    gate.close();
    assert_eq!(history_thread.join().unwrap(), vec!["CSE1001.theory"]);
    until(&statuses, is_ready_at(100));
    block_on(watch.opened.clone());
    assert_eq!(lab.fake.fetches(), 1);

    // 2) Immediately after it finished (0 ms elapsed), user reload makes a new request;
    // a concurrent history sync joins it so still only one new VTOP request runs.
    lab.fake.answer(200);
    let gate2 = lab.fake.gated();
    let changes2 = lab.fake.schedule.flight.watch_running();
    let watch_ref = watch.clone();
    let reload_thread = std::thread::spawn(move || {
        block_on(watch_ref.refresh("f.btn".into(), "button".into(), true))
    });
    while !lab.fake.schedule.flight.is_running(&key) {
        block_on(changes2.recv()).unwrap();
    }
    let joined2 = lab.fake.schedule.flight.watch_joined(&key);
    let fetcher_sync2 = lab.fetcher.clone();
    let history_thread2 = std::thread::spawn(move || {
        block_on(histories_refresh_on(
            &fetcher_sync2,
            "f.hist2".into(),
            "attendance".into(),
            None,
            vec!["CSE1001.theory".into()],
        ))
    });
    block_on(joined2.recv()).unwrap();
    gate2.close();
    reload_thread.join().unwrap().unwrap();
    assert_eq!(history_thread2.join().unwrap(), vec!["CSE1001.theory"]);
    until(&statuses, is_ready_at(200));
    assert_eq!(lab.fake.fetches(), 2);

    // 3) Immediately after that finishes, another user reload makes a third request.
    lab.fake.answer(300);
    *lab.fake.gate.lock().unwrap() = None;
    block_on(
        watch
            .clone()
            .refresh("f.btn2".into(), "button".into(), true),
    )
    .unwrap();
    until(&statuses, is_ready_at(300));
    assert_eq!(lab.fake.fetches(), 3);
}

// Every VTOP request goes through the queue (`Core::page`), whoever asks.

use crate::sync::asking;
use crate::test_vtop::{SEMESTER, Vtop, signed_in};
use vmate_domain::policy::queue::RunSource;

fn watch(core: &Arc<Core>, page: PageId) -> (Arc<PageWatch>, async_channel::Receiver<PageStatus>) {
    watch_item(core, page, "")
}

fn watch_item(
    core: &Arc<Core>,
    page: PageId,
    item: &str,
) -> (Arc<PageWatch>, async_channel::Receiver<PageStatus>) {
    let (heard, statuses) = async_channel::unbounded();
    let watch = core
        .clone()
        .page_watch("f.open".into(), page, item.into(), Arc::new(Heard(heard)));
    (watch, statuses)
}

#[test]
fn a_direct_fetch_of_a_day_joins_the_screens_fetch_of_it() {
    let clock = ManualClock::default();
    let (core, vtop) = signed_in("join-day", &clock);
    let day = 20_400;
    let key = core.run_key(PageId::Biometric, day.to_string());
    let open = vtop.shut();
    let (_watch, statuses) = watch_item(&core, PageId::Biometric, &day.to_string());
    assert!(entered(&vtop).starts_with("biometric"));
    // The biometric job (or Wrapped) asks for the same day: same key, so it joins.
    let joined = core.schedule.flight.watch_joined(&key);
    let direct = core.schedule.runtime.spawn("f.job", {
        let core = core.clone();
        async move { core.fetch_biometric("f.job".into(), day).await }
    });
    block_on(joined.recv()).unwrap();
    open.close();
    assert_eq!(block_on(direct).unwrap().day, day);
    until(&statuses, is_ready);
    let asked = vtop.asked();
    assert_eq!(
        asked.iter().filter(|a| a.starts_with("biometric")).count(),
        1,
        "{asked:?}"
    );
}

fn is_ready(status: &PageStatus) -> bool {
    matches!(status, PageStatus::Ready { .. })
}

/// The next request `vtop` hears.
fn entered(vtop: &Vtop) -> String {
    block_on(vtop.entered.recv()).unwrap()
}

#[test]
fn a_direct_fetch_and_a_page_watch_share_one_request() {
    let clock = ManualClock::default();
    let (core, vtop) = signed_in("join-direct", &clock);
    let key = core.run_key(PageId::Attendance, "");
    assert_eq!(key.to_string(), format!("attendance//{SEMESTER}"));
    let open = vtop.shut();
    // Kotlin's own fetch (Wrapped's) first; the screen opened meanwhile joins it.
    let direct = core.schedule.runtime.spawn("f.direct", {
        let core = core.clone();
        async move { core.fetch_attendance("f.direct".into()).await }
    });
    assert_eq!(entered(&vtop), "attendance");
    let joined = core.schedule.flight.watch_joined(&key);
    let (_watch, statuses) = watch(&core, PageId::Attendance);
    block_on(joined.recv()).unwrap();
    open.close();
    assert!(!block_on(direct).unwrap().courses.is_empty());
    until(&statuses, is_ready);
    // Counted alone: the calendar check that follows attendance may have asked too.
    let asked = vtop.asked();
    assert_eq!(
        asked.iter().filter(|a| *a == "attendance").count(),
        1,
        "{asked:?}"
    );
}

#[test]
fn a_direct_fetch_joins_the_page_watch_and_gets_its_page() {
    let clock = ManualClock::default();
    let (core, vtop) = signed_in("join-watch", &clock);
    let key = core.run_key(PageId::Attendance, "");
    let open = vtop.shut();
    let (_watch, statuses) = watch(&core, PageId::Attendance);
    assert_eq!(entered(&vtop), "attendance");
    let joined = core.schedule.flight.watch_joined(&key);
    let direct = core.schedule.runtime.spawn("f.direct", {
        let core = core.clone();
        async move { core.fetch_attendance("f.direct".into()).await }
    });
    block_on(joined.recv()).unwrap();
    open.close();
    // The request inside the watch's run left its page for the caller that joined.
    assert!(!block_on(direct).unwrap().courses.is_empty());
    until(&statuses, is_ready);
    // Counted alone: the calendar check that follows attendance may have asked too.
    let asked = vtop.asked();
    assert_eq!(
        asked.iter().filter(|a| *a == "attendance").count(),
        1,
        "{asked:?}"
    );
}

/// A request for `day`'s punches waits in the queue (or runs).
fn day_queued(core: &Core, day: i32) -> bool {
    let key = core.run_key(PageId::Biometric, day.to_string());
    core.schedule.flight.is_running(&key)
}

#[test]
fn a_tap_overtakes_the_biometric_jobs_waiting_days() {
    let clock = ManualClock::default();
    let (core, vtop) = signed_in("biometric", &clock);
    core.settings.set(SettingChange::Tunable {
        key: TunableKey::FetchLanesMax,
        value: Some(1),
    });
    let open = vtop.shut();
    let job = |day: i32| {
        let core = core.clone();
        let background = RunOpts {
            source: RunSource::Background,
            user: false,
            has_cache: false,
            priority: None,
        };
        core.schedule.runtime.spawn("f.job", {
            let core = core.clone();
            asking(
                background,
                async move { core.fetch_day(day).await.map(drop) },
            )
        })
    };
    // The job's first day takes the one lane; its next waits.
    let first = job(20_000);
    assert_eq!(
        entered(&vtop),
        format!("biometric:{}", vtop_analytics::biometric::vtop_date(20_000))
    );
    let second = job(20_001);
    while !day_queued(&core, 20_001) {
        std::thread::yield_now();
    }
    // The student opens a day: it goes before the job's waiting one.
    let tap = core.schedule.runtime.spawn("f.tap", {
        let core = core.clone();
        async move { core.fetch_biometric("f.tap".into(), 20_002).await.map(drop) }
    });
    while !day_queued(&core, 20_002) {
        std::thread::yield_now();
    }
    open.close();
    for run in [first, tap, second] {
        block_on(run).unwrap();
    }
    let days: Vec<String> = [20_000, 20_002, 20_001]
        .map(|day| format!("biometric:{}", vtop_analytics::biometric::vtop_date(day)))
        .into();
    assert_eq!(vtop.asked(), days);
}

#[test]
fn grade_details_wait_for_a_lane() {
    let clock = ManualClock::default();
    let (core, vtop) = signed_in("details", &clock);
    let semester = "AP2025261";
    let grades = core.at(format!(
        "{}/{semester}/{}",
        crate::PAGES,
        crate::pages::grades::GRADES
    ));
    std::fs::create_dir_all(grades.parent().unwrap()).unwrap();
    std::fs::write(
        grades,
        include_str!("../../../../vtop-proto/tests/fixtures/grade_view.expected.json"),
    )
    .unwrap();
    let (release, blocker) = hold_lane_with_a_page(&core);
    let details = core.schedule.runtime.spawn("f.details", {
        let core = core.clone();
        async move {
            core.fetch_grade_details(
                "f.details".into(),
                semester.into(),
                "AP2025261000123".into(),
            )
            .await
            .map(drop)
        }
    });
    let key = RunKey::Spec {
        name: vtop_client::spec::GRADE_DETAILS.name,
        args: "AP2025261000123".into(),
        semester: Some(semester.into()),
    };
    while !core.schedule.flight.is_running(&key) {
        std::thread::yield_now();
    }
    assert!(vtop.asked().is_empty(), "queued behind the lane");
    release.close();
    block_on(blocker).unwrap();
    block_on(details).unwrap();
    assert_eq!(vtop.asked(), ["grade_details:AP2025261000123"]);
}

/// Holds the only lane with a page run until the sender closes.
fn hold_lane_with_a_page(
    core: &Arc<Core>,
) -> (async_channel::Sender<()>, crate::sync::RunResult<()>) {
    core.settings.set(SettingChange::Tunable {
        key: TunableKey::FetchLanesMax,
        value: Some(1),
    });
    let (release, hold) = async_channel::bounded::<()>(1);
    let blocker = core.schedule.flight.start(
        core.run_key(PageId::Profile, ""),
        "f.hold",
        RunOpts::default(),
        async move {
            hold.recv().await.ok();
            Ok(())
        },
    );
    (release, blocker.result)
}

/// Each spec is a [`PageId`] row's one request, or listed here with why it has no row of its own.
#[test]
fn every_spec_has_a_page_row_or_a_reason() {
    let without_row = [
        // The semester list: read with the timetable's machine, not a page on screen.
        vtop_client::spec::SEMESTERS.name,
        // Pages with arguments, reached through a row's item: AttendanceDetail, Grades (the
        // semester), Biometric (the day), CoursePageCourse (classes and plans).
        vtop_client::spec::FULL_ATTENDANCE.name,
        vtop_client::spec::GRADES.name,
        vtop_client::spec::BIOMETRIC.name,
        vtop_client::spec::COURSE_PAGE_CLASSES.name,
        vtop_client::spec::COURSE_PAGE_DETAIL.name,
        // One course's breakdown, fetched when it is opened in Grades.
        vtop_client::spec::GRADE_DETAILS.name,
        // One faculty member's profile, fetched on demand when opened from Faculty or Timetable.
        vtop_client::spec::FACULTY_DETAIL.name,
        // Saved by Profile's fetch.
        vtop_client::spec::MENTOR.name,
    ];
    for name in vtop_client::spec::names() {
        assert_ne!(
            super::of_spec(name).is_some(),
            without_row.contains(&name),
            "{name}: give it a PageId row, or list it here with why not"
        );
    }
}

#[test]
fn delta_snapshots_send_content_only_when_version_changes() {
    let lab = lab();
    lab.fake.saved(Some(at(50)));
    lab.fake.answer(100);
    let gate = lab.fake.gated();
    let (tx, snapshots) = async_channel::unbounded();
    let watch = PageWatch::open(
        lab.fetcher.clone(),
        "f.open",
        PageId::Marks,
        "",
        Arc::new(HeardSnapshots(tx)),
    );

    // 1) Initial cached push delivers content for updated_at = 50.
    let first = block_on(snapshots.recv()).unwrap();
    assert!(matches!(
        first.status,
        PageStatus::Ready {
            updated_at: 50,
            activity: PageActivity::Idle,
            ..
        }
    ));
    assert!(matches!(
        first.content,
        Some(PageContent::Marks { ref data }) if data.updated_at == 50
    ));

    // 2) Refreshing while cache is unchanged omits content (delta None).
    let refreshing = block_on(snapshots.recv()).unwrap();
    assert!(matches!(
        refreshing.status,
        PageStatus::Ready {
            updated_at: 50,
            activity: PageActivity::Refreshing { .. },
            ..
        }
    ));
    assert!(refreshing.content.is_none());

    // 3) Fetch completes with updated_at = 100 -> delivers new content.
    gate.close();
    let fresh = block_on(snapshots.recv()).unwrap();
    assert!(matches!(
        fresh.status,
        PageStatus::Ready {
            updated_at: 100,
            activity: PageActivity::Idle,
            ..
        }
    ));
    assert!(matches!(
        fresh.content,
        Some(PageContent::Marks { ref data }) if data.updated_at == 100
    ));
    block_on(watch.opened.clone());

    // 4) Failed refresh keeps cache and sends Stale with content: None.
    *lab.fake.answer.lock().unwrap() = None;
    *lab.fake.gate.lock().unwrap() = None;
    assert_eq!(
        block_on(watch.clone().refresh("f.fail".into(), "pull".into(), true)),
        Err(CoreError::Offline)
    );
    let refreshing2 = block_on(snapshots.recv()).unwrap();
    assert!(matches!(
        refreshing2.status,
        PageStatus::Ready {
            updated_at: 100,
            activity: PageActivity::Refreshing { .. },
            ..
        }
    ));
    assert!(refreshing2.content.is_none());
    let stale = block_on(snapshots.recv()).unwrap();
    assert!(matches!(
        stale.status,
        PageStatus::Ready {
            updated_at: 100,
            activity: PageActivity::Stale { .. },
            ..
        }
    ));
    assert!(stale.content.is_none());

    // 5) reload_cache with newer timestamp (200) delivers new content.
    lab.fake.saved(Some(at(200)));
    watch.reload_cache("f.reload".into());
    let reloaded = block_on(snapshots.recv()).unwrap();
    assert!(matches!(
        reloaded.status,
        PageStatus::Ready {
            updated_at: 200,
            activity: PageActivity::Idle,
            ..
        }
    ));
    assert!(matches!(
        reloaded.content,
        Some(PageContent::Marks { ref data }) if data.updated_at == 200
    ));
}

#[test]
fn listener_callback_may_reenter_watch_without_deadlocking() {
    let lab = lab();
    lab.fake.saved(Some(at(50)));
    lab.fake
        .schedule
        .mark_fetched(&lab.fake.run_key(PageId::Marks, ""));

    let watch_slot: Arc<Mutex<Option<Arc<PageWatch>>>> = Arc::default();
    let (done_tx, done_rx) = async_channel::bounded(1);

    struct Reentrant {
        watch: Arc<Mutex<Option<Arc<PageWatch>>>>,
        done: async_channel::Sender<()>,
    }

    impl PageListener for Reentrant {
        fn on_snapshot(&self, _snapshot: PageSnapshot) {
            if let Some(watch) = self.watch.lock().unwrap().as_ref() {
                watch.shown(true);
                watch.stop();
            }
            let _ = self.done.try_send(());
        }
    }

    let watch = PageWatch::open(
        lab.fetcher.clone(),
        "f.reenter",
        PageId::Marks,
        "",
        Arc::new(Reentrant {
            watch: watch_slot.clone(),
            done: done_tx,
        }),
    );
    *watch_slot.lock().unwrap() = Some(watch.clone());
    block_on(done_rx.recv()).unwrap();
    // If WatchState had been held across on_snapshot, calling shown()/stop() above would deadlock.
    watch.stop();
}

#[test]
fn superseded_driver_does_not_overwrite_newer_refresh_or_data() {
    let lab = lab();
    lab.fake.saved(Some(at(50)));
    lab.fake
        .schedule
        .mark_fetched(&lab.fake.run_key(PageId::Marks, ""));
    let (watch, statuses) = lab.open();
    block_on(watch.opened.clone());
    assert!(matches!(
        block_on(statuses.recv()).unwrap(),
        PageStatus::Ready {
            updated_at: 50,
            activity: PageActivity::Idle,
            ..
        }
    ));

    // Start an external run R1 that Driver 1 joins, so Driver 1 must read the cache unlocked on
    // completion.
    let (r1_open, r1_wait) = async_channel::bounded::<()>(1);
    let fake_r1 = lab.fake.clone();
    let _ext = lab.fake.schedule.flight.start(
        lab.fake.run_key(PageId::Marks, ""),
        "f.ext1",
        RunOpts::default(),
        async move {
            let _ = r1_wait.recv().await;
            fake_r1.saved(Some(at(100)));
            Ok(())
        },
    );

    // Pause Driver 1 inside its unlocked cache read after R1 completes.
    let (entered_tx, entered_rx) = std::sync::mpsc::channel::<()>();
    let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
    *lab.fake.on_cached_read.lock().unwrap() = Some(Box::new(move |flow| {
        if flow == "f.ext1" {
            let _ = entered_tx.send(());
            let _ = release_rx.recv();
        }
    }));

    let d1_watch = watch.clone();
    let d1 =
        std::thread::spawn(move || block_on(d1_watch.refresh("f.d1".into(), "pull".into(), true)));
    // Wait until Driver 1 has moved the watch to Refreshing.
    assert!(matches!(
        block_on(statuses.recv()).unwrap(),
        PageStatus::Ready {
            updated_at: 50,
            activity: PageActivity::Refreshing { .. },
            ..
        }
    ));

    // Finish R1 so Driver 1 enters its unlocked cache read and pauses there.
    r1_open.close();
    entered_rx.recv().unwrap();

    // While Driver 1 is paused in disk read, Driver 2 starts a brand-new fetch R2 (updated_at=200).
    let r2_gate = lab.fake.gated();
    lab.fake.answer(200);
    let d2_watch = watch.clone();
    let d2 =
        std::thread::spawn(move || block_on(d2_watch.refresh("f.d2".into(), "pull".into(), true)));
    // Wait for Driver 2 to start R2 (fetch count becomes 1).
    while lab.fake.fetches() == 0 {
        std::thread::yield_now();
    }

    // Release Driver 1's disk read while R2 is still in flight: Driver 1 must NOT overwrite
    // Driver 2's Refreshing status with Idle(100).
    let _ = release_tx.send(());
    d1.join().unwrap().unwrap();
    assert!(
        matches!(
            watch.status(),
            PageStatus::Ready {
                activity: PageActivity::Refreshing { .. },
                ..
            }
        ),
        "stale Driver 1 clobbered Driver 2's Refreshing status: {:?}",
        watch.status()
    );

    // Finish R2 and verify Driver 2 lands updated_at = 200.
    r2_gate.close();
    d2.join().unwrap().unwrap();
    assert!(
        matches!(
            watch.status(),
            PageStatus::Ready {
                updated_at: 200,
                activity: PageActivity::Idle,
                ..
            }
        ),
        "expected Driver 2's updated_at=200, got {:?}",
        watch.status()
    );
    watch.stop();
}
