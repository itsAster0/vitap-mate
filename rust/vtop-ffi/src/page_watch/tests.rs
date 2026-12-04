//! Ports of Kotlin's `PageEventTest`, `PageActivityTest` and `RefreshTriggerTest`, and watches
//! over a fake page on a manual clock.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use futures::FutureExt;
use futures::future::BoxFuture;
use smol::future::block_on;

use super::{PageListener, PageSource, PageWatch, line_fields};
use crate::Core;
use crate::runtime::{ManualClock, Runtime};
use crate::schedule::RunOpts;
use vmate_domain::policy::page_state::{PageActivity, PageId, PageStatus};
use vmate_domain::policy::page_state::{
    PageData, PageEvent, Seen, Wake, next, refresh_trigger, waiting_for,
};
use vmate_domain::policy::problem::CoreError;
use vmate_domain::policy::problem::{Problem, ProblemKind};
use vmate_domain::policy::queue::RunKey;
use vmate_domain::policy::settings_rows::{SettingChange, TunableKey};

// The status machine.

fn offline() -> Problem {
    Problem {
        kind: ProblemKind::Offline,
        title: "Offline".into(),
        message: "Connect and try again.".into(),
        flow: "f1".into(),
        retryable: true,
        user_initiated: true,
    }
}

fn at(updated_at: i64) -> PageData {
    PageData {
        updated_at,
        count: None,
    }
}

fn ready(updated_at: i64, activity: PageActivity) -> PageStatus {
    PageStatus::Ready {
        updated_at,
        count: None,
        flow: "f".into(),
        activity,
    }
}

fn loading() -> PageStatus {
    PageStatus::Loading { waiting: None }
}

fn cache(updated_at: i64) -> PageEvent {
    PageEvent::CacheLoaded {
        data: at(updated_at),
        flow: "f".into(),
    }
}

fn reloaded(updated_at: i64) -> PageEvent {
    PageEvent::CacheReloaded {
        data: at(updated_at),
        flow: "f".into(),
    }
}

fn fresh(updated_at: i64) -> PageEvent {
    PageEvent::FetchSucceeded {
        data: at(updated_at),
        flow: "f".into(),
    }
}

fn after(status: PageStatus, events: impl IntoIterator<Item = PageEvent>) -> PageStatus {
    events.into_iter().fold(status, next)
}

fn refreshing(waiting: Option<&str>) -> PageActivity {
    PageActivity::Refreshing {
        waiting: waiting.map(str::to_owned),
    }
}

fn stale() -> PageActivity {
    PageActivity::Stale { problem: offline() }
}

fn waiting(text: Option<&str>) -> PageEvent {
    PageEvent::WaitingChanged(text.map(str::to_owned))
}

#[test]
fn the_cache_shows_first_then_the_fetch_refreshes_it() {
    let cached = after(loading(), [cache(10)]);
    assert_eq!(cached, ready(10, PageActivity::Idle));
    let busy = after(
        cached,
        [
            PageEvent::FetchStarted,
            waiting(Some("Waiting for Marks to finish")),
        ],
    );
    assert_eq!(
        busy,
        ready(10, refreshing(Some("Waiting for Marks to finish")))
    );
    assert_eq!(
        after(busy, [waiting(None), fresh(20)]),
        ready(20, PageActivity::Idle)
    );
}

#[test]
fn a_failure_keeps_the_cache_or_fails_with_none() {
    let failed = PageEvent::FetchFailed(offline());
    assert_eq!(
        after(
            loading(),
            [cache(10), PageEvent::FetchStarted, failed.clone()]
        ),
        ready(10, stale())
    );
    assert_eq!(
        after(loading(), [PageEvent::FetchStarted, failed]),
        PageStatus::Failed { problem: offline() }
    );
    // A retry runs: the old problem is not shown again while it does.
    assert_eq!(
        next(
            PageStatus::Failed { problem: offline() },
            PageEvent::FetchStarted
        ),
        loading()
    );
}

#[test]
fn fresh_data_is_never_overwritten_by_the_cache() {
    // A cache read that comes back late finds the fresh copy and leaves it.
    let got = after(loading(), [PageEvent::FetchStarted, fresh(20)]);
    assert_eq!(next(got.clone(), cache(10)), got);
    // Over a failed fetch, the cache shows with the problem.
    assert_eq!(
        next(PageStatus::Failed { problem: offline() }, cache(10)),
        ready(10, stale())
    );
}

#[test]
fn cache_reloaded_updates_when_newer_and_ignores_older_or_same() {
    assert_eq!(next(loading(), reloaded(10)), ready(10, PageActivity::Idle));
    assert_eq!(
        next(PageStatus::Failed { problem: offline() }, reloaded(10)),
        ready(10, PageActivity::Idle)
    );
    assert_eq!(
        next(ready(10, PageActivity::Idle), reloaded(20)),
        ready(20, PageActivity::Idle)
    );
    assert_eq!(
        next(ready(10, stale()), reloaded(20)),
        ready(20, PageActivity::Idle)
    );
    assert_eq!(
        next(ready(10, refreshing(Some("Waiting"))), reloaded(20)),
        ready(20, refreshing(Some("Waiting")))
    );
    let current = ready(20, PageActivity::Idle);
    assert_eq!(next(current.clone(), reloaded(10)), current);
    assert_eq!(next(current.clone(), reloaded(20)), current);
}

#[test]
fn a_fetch_ending_without_an_answer_never_leaves_the_spinner() {
    let cancelled = PageEvent::FetchCancelled { flow: "f2".into() };
    let dropped = PageEvent::FetchDropped { flow: "f3".into() };
    // Cancelled (sign-out) or dropped with nothing shown: a problem to retry from.
    let PageStatus::Failed { problem } =
        after(loading(), [PageEvent::FetchStarted, cancelled.clone()])
    else {
        panic!("not failed");
    };
    assert_eq!(problem.flow, "f2");
    assert!(problem.retryable && !problem.user_initiated);
    assert!(matches!(
        after(loading(), [PageEvent::FetchStarted, dropped.clone()]),
        PageStatus::Failed { .. }
    ));
    // With a copy shown it settles back to it.
    let busy = ready(10, refreshing(Some("Waiting")));
    assert_eq!(
        next(busy.clone(), cancelled.clone()),
        ready(10, PageActivity::Idle)
    );
    assert_eq!(next(busy, dropped), ready(10, PageActivity::Idle));
    // A problem already shown stays.
    assert_eq!(next(ready(10, stale()), cancelled), ready(10, stale()));
}

#[test]
fn only_a_fetch_waits_for_a_lane() {
    assert_eq!(
        next(loading(), waiting(Some("Waiting"))),
        PageStatus::Loading {
            waiting: Some("Waiting".into())
        }
    );
    let failed = PageStatus::Failed { problem: offline() };
    assert_eq!(next(failed.clone(), waiting(Some("Waiting"))), failed);
    let idle = ready(10, PageActivity::Idle);
    assert_eq!(next(idle.clone(), waiting(Some("Waiting"))), idle);
}

#[test]
fn only_a_running_fetch_waits_and_settles_without_an_answer() {
    assert_eq!(
        refreshing(None).waiting(Some("Waiting".into())),
        refreshing(Some("Waiting"))
    );
    assert_eq!(refreshing(Some("Waiting")).waiting(None), refreshing(None));
    assert_eq!(
        PageActivity::Idle.waiting(Some("Waiting".into())),
        PageActivity::Idle
    );
    assert_eq!(stale().waiting(Some("Waiting".into())), stale());
    assert_eq!(refreshing(Some("Waiting")).settled(), PageActivity::Idle);
    assert_eq!(stale().settled(), stale());
    assert_eq!(PageActivity::Idle.settled(), PageActivity::Idle);
}

#[test]
fn waiting_names_one_page_or_others() {
    assert_eq!(waiting_for(&[]), None);
    assert_eq!(
        waiting_for(&["grade_history".into()]).as_deref(),
        Some("Waiting for Grade history to finish")
    );
    assert_eq!(
        waiting_for(&["marks".into(), "exams".into()]).as_deref(),
        Some("Waiting for other pages to finish")
    );
}

// refreshTrigger.

#[test]
fn nothing_shown_always_fetches_on_open() {
    let seen = Seen {
        ready: false,
        running: true,
        auto_refresh: false,
        ..Seen::default()
    };
    assert_eq!(refresh_trigger(Wake::Open, seen), Some("open"));
}

#[test]
fn a_fetch_still_running_is_rejoined_even_with_auto_refresh_off() {
    let seen = Seen {
        running: true,
        auto_refresh: false,
        stale: true,
        ..Seen::default()
    };
    assert_eq!(refresh_trigger(Wake::Open, seen), Some("rejoin"));
}

#[test]
fn auto_refresh_off_leaves_the_cache_on_open() {
    let seen = Seen {
        auto_refresh: false,
        fetched: false,
        stale: true,
        ..Seen::default()
    };
    assert_eq!(refresh_trigger(Wake::Open, seen), None);
}

#[test]
fn a_semester_not_fetched_yet_fetches_on_open() {
    let seen = Seen {
        fetched: false,
        stale: true,
        ..Seen::default()
    };
    assert_eq!(refresh_trigger(Wake::Open, seen), Some("open"));
}

#[test]
fn old_data_fetches_on_open_and_fresh_data_does_not() {
    let old = Seen {
        stale: true,
        ..Seen::default()
    };
    assert_eq!(refresh_trigger(Wake::Open, old), Some("stale"));
    assert_eq!(refresh_trigger(Wake::Open, Seen::default()), None);
}

#[test]
fn coming_back_fetches_only_old_data_with_auto_refresh_on() {
    let old = Seen {
        stale: true,
        ..Seen::default()
    };
    assert_eq!(refresh_trigger(Wake::Resume, old), Some("resume"));
    assert_eq!(refresh_trigger(Wake::Resume, Seen::default()), None);
    let off = Seen {
        auto_refresh: false,
        ..old
    };
    assert_eq!(refresh_trigger(Wake::Resume, off), None);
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

// Watches over a fake page.

/// A page whose cache and fetch the test sets; a fetch waits for `gate` (when set) and saves
/// what it got, as the real ones do.
#[derive(Clone, Default)]
struct Fake(Arc<FakeState>);

#[derive(Default)]
struct FakeState {
    saved: Mutex<Option<PageData>>,
    answer: Mutex<Option<PageData>>,
    gate: Mutex<Option<smol::channel::Receiver<()>>>,
    fetches: AtomicUsize,
}

impl Fake {
    fn saved(&self, data: Option<PageData>) {
        *self.0.saved.lock().unwrap() = data;
    }

    fn answer(&self, updated_at: i64) {
        *self.0.answer.lock().unwrap() = Some(PageData {
            updated_at,
            count: Some(1),
        });
    }

    /// Fetches wait until the returned sender closes.
    fn gated(&self) -> smol::channel::Sender<()> {
        let (open, wait) = smol::channel::bounded(1);
        *self.0.gate.lock().unwrap() = Some(wait);
        open
    }

    fn fetches(&self) -> usize {
        self.0.fetches.load(Ordering::SeqCst)
    }
}

impl PageSource for Fake {
    fn cached(&self, _flow: &str) -> Option<PageData> {
        *self.0.saved.lock().unwrap()
    }

    fn fetch(&self, _flow: String) -> BoxFuture<'static, Result<PageData, CoreError>> {
        let state = self.0.clone();
        state.fetches.fetch_add(1, Ordering::SeqCst);
        async move {
            let gate = state.gate.lock().unwrap().clone();
            if let Some(gate) = gate {
                gate.recv().await.ok();
            }
            let answer = state.answer.lock().unwrap().ok_or(CoreError::Offline)?;
            *state.saved.lock().unwrap() = Some(answer);
            Ok(answer)
        }
        .boxed()
    }
}

/// Every status, in order.
struct Heard(smol::channel::Sender<PageStatus>);

impl PageListener for Heard {
    fn on_status(&self, status: PageStatus) {
        self.0.try_send(status).unwrap();
    }
}

struct Lab {
    core: Arc<Core>,
    clock: ManualClock,
    page: Fake,
}

fn lab(name: &str) -> Lab {
    let dir = std::env::temp_dir().join(format!("vtop-ffi-watch-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let clock = ManualClock::default();
    let core = Core::for_test(&dir);
    let runtime = Arc::new(Runtime::new(Arc::new(clock.clone())));
    let (events, schedule) = crate::events::wired_on(runtime, core.settings.clone());
    Lab {
        core: Core {
            events,
            schedule,
            ..core
        }
        .into_arc(),
        clock,
        page: Fake::default(),
    }
}

impl Lab {
    fn open(&self) -> (Arc<PageWatch>, smol::channel::Receiver<PageStatus>) {
        self.open_page(PageId::Marks, "")
    }

    fn open_page(
        &self,
        page: PageId,
        item: &str,
    ) -> (Arc<PageWatch>, smol::channel::Receiver<PageStatus>) {
        let (heard, statuses) = smol::channel::unbounded();
        let watch = PageWatch::open(
            self.core.clone(),
            "f.open",
            page,
            item,
            Arc::new(self.page.clone()),
            Arc::new(Heard(heard)),
        );
        (watch, statuses)
    }

    /// [`Lab::open`], once its fetch holds a lane (it shows Loading a moment before).
    fn open_fetching(&self) -> (Arc<PageWatch>, smol::channel::Receiver<PageStatus>) {
        let flight = &self.core.schedule.flight;
        let marks = self.core.run_key(PageId::Marks, "");
        let changes = flight.watch_running();
        let opened = self.open();
        while !flight.is_running(&marks) {
            block_on(changes.recv()).unwrap();
        }
        opened
    }

    /// Waits until nothing runs under `key`.
    fn settle(&self, key: &RunKey) {
        let flight = &self.core.schedule.flight;
        let changes = flight.watch_running();
        while flight.is_running(key) {
            block_on(changes.recv()).unwrap();
        }
    }
}

/// The next status that matches.
fn until(
    statuses: &smol::channel::Receiver<PageStatus>,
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
    let lab = lab("open");
    lab.page.answer(100);
    let (watch, statuses) = lab.open();
    assert_eq!(watch.key(), "marks//null");
    until(&statuses, is_loading);
    until(&statuses, is_ready_at(100));
    block_on(watch.opened.clone());
    assert_eq!(lab.page.fetches(), 1);
    assert!(
        lab.core
            .schedule
            .fetched(&lab.core.run_key(PageId::Marks, ""))
    );
}

#[test]
fn open_rejoins_running_fetch_without_second_request() {
    let lab = lab("rejoin");
    lab.page.answer(100);
    let gate = lab.page.gated();
    let (first, statuses) = lab.open_fetching();
    until(&statuses, is_loading);
    // The tab goes mid-fetch; the fetch runs on.
    first.stop();
    lab.page.saved(Some(at(50)));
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
    assert_eq!(lab.page.fetches(), 1);
    block_on(again.opened.clone());
}

#[test]
fn open_within_just_fetched_skips_request() {
    let lab = lab("just");
    let marks = lab.core.run_key(PageId::Marks, "");
    lab.page.answer(100);
    let gate = lab.page.gated();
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
    assert_eq!(lab.page.fetches(), 1);
    assert!(lab.core.schedule.fetched(&marks));
}

#[test]
fn resume_fetches_only_when_stale_and_auto_refresh() {
    let lab = lab("resume");
    lab.page.saved(Some(at(0)));
    lab.core
        .schedule
        .mark_fetched(&lab.core.run_key(PageId::Marks, ""));
    // The app was shown and left.
    lab.core.app_shown("f".into(), true);
    lab.core.app_shown("f".into(), false);
    let (watch, statuses) = lab.open();
    block_on(watch.opened.clone());
    // Fresh at open: nothing fetched. Back 7 h later (PageMaxAge is 6): fetched.
    lab.clock.advance(7 * 3_600_000);
    lab.page.answer(25_200);
    lab.core.app_shown("f".into(), true);
    until(&statuses, is_ready_at(25_200));
    assert_eq!(lab.page.fetches(), 1);
}

#[test]
fn waiting_text_after_300ms_names_running_page() {
    let lab = lab("waiting");
    lab.core.settings.set(SettingChange::Tunable {
        key: TunableKey::FetchLanesMax,
        value: Some(1),
    });
    let (open, hold) = smol::channel::bounded::<()>(1);
    let blocker = lab.core.schedule.flight.start(
        lab.core.run_key(PageId::Attendance, ""),
        "f.b",
        RunOpts::default(),
        async move {
            hold.recv().await.ok();
            Ok(at(1))
        },
    );
    lab.page.answer(100);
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
    let lab = lab("close");
    let marks = lab.core.run_key(PageId::Marks, "");
    lab.page.answer(100);
    let gate = lab.page.gated();
    let (watch, statuses) = lab.open_fetching();
    until(&statuses, is_loading);
    watch.stop();
    gate.close();
    lab.settle(&marks);
    assert!(statuses.is_empty());
    // The fetch still counted: it ran to the end in the queue.
    assert!(lab.core.schedule.flight.succeeded_within(&marks, 60_000));
}

#[test]
fn cancel_all_turns_loading_into_not_loaded_without_toast() {
    let lab = lab("cancel");
    lab.page.answer(100);
    let _gate = lab.page.gated();
    let (_watch, statuses) = lab.open_fetching();
    until(&statuses, is_loading);
    lab.core.schedule.cancel_all();
    let PageStatus::Failed { problem } =
        until(&statuses, |s| matches!(s, PageStatus::Failed { .. }))
    else {
        unreachable!();
    };
    assert_eq!(problem.title, "Not loaded");
    assert!(!problem.toasts(false));
}

#[test]
fn reload_cache_updates_without_fetching() {
    let lab = lab("reload-cache");
    lab.page.saved(Some(at(100)));
    lab.core
        .schedule
        .mark_fetched(&lab.core.run_key(PageId::AttendanceDetail, "CSE1001.theory"));
    let (watch, statuses) = lab.open_page(PageId::AttendanceDetail, "CSE1001.theory");
    block_on(watch.opened.clone());
    until(&statuses, is_ready_at(100));
    assert_eq!(lab.page.fetches(), 0);

    // Background fetch writes a newer copy; reload_cache picks it up with no VTOP fetch.
    lab.page.saved(Some(at(200)));
    watch.reload_cache("f.cache".into());
    until(&statuses, is_ready_at(200));
    assert_eq!(lab.page.fetches(), 0);

    // Same timestamp again: no redundant status push and no fetch.
    watch.reload_cache("f.cache2".into());
    assert!(statuses.is_empty());
    assert_eq!(lab.page.fetches(), 0);
}

#[test]
fn user_refresh_joins_same_watch_auto_fetch_and_promotes_problem() {
    let lab = lab("same-watch-join");
    let marks = lab.core.run_key(PageId::Marks, "");
    let gate = lab.page.gated();
    // Automatic fetch on open starts (will fail with Offline because no answer is set).
    let (watch, statuses) = lab.open_fetching();
    until(&statuses, is_loading);
    let joined = lab.core.schedule.flight.watch_joined(&marks);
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
    assert_eq!(lab.page.fetches(), 1);
    block_on(watch.opened.clone());
}

#[test]
fn page_watch_and_history_sync_share_one_in_flight_request_and_refetch_after() {
    let lab = lab("history-join");
    let key = lab.core.run_key(PageId::AttendanceDetail, "CSE1001.theory");
    let fetch_via_fake = |page: Fake| {
        Arc::new(move |flow: String, _course: String| {
            let page = page.clone();
            async move { page.fetch(flow).await.map(drop) }.boxed()
        })
    };

    // 1) History sync starts first (gated); PageWatch opens and joins the single request.
    lab.page.answer(100);
    let gate = lab.page.gated();
    let changes = lab.core.schedule.flight.watch_running();
    let core_sync = lab.core.clone();
    let fake_sync = lab.page.clone();
    let history_thread = std::thread::spawn(move || {
        block_on(core_sync.histories_refresh_with(
            "f.hist".into(),
            "attendance".into(),
            None,
            vec!["CSE1001.theory".into()],
            fetch_via_fake(fake_sync),
        ))
    });
    while !lab.core.schedule.flight.is_running(&key) {
        block_on(changes.recv()).unwrap();
    }
    let joined = lab.core.schedule.flight.watch_joined(&key);
    let (watch, statuses) = lab.open_page(PageId::AttendanceDetail, "CSE1001.theory");
    until(&statuses, is_loading);
    block_on(joined.recv()).unwrap();
    gate.close();
    assert_eq!(history_thread.join().unwrap(), vec!["CSE1001.theory"]);
    until(&statuses, is_ready_at(100));
    block_on(watch.opened.clone());
    assert_eq!(lab.page.fetches(), 1);

    // 2) Immediately after it finished (0 ms elapsed), user reload makes a new request;
    // a concurrent history sync joins it so still only one new VTOP request runs.
    lab.page.answer(200);
    let gate2 = lab.page.gated();
    let changes2 = lab.core.schedule.flight.watch_running();
    let watch_ref = watch.clone();
    let reload_thread = std::thread::spawn(move || {
        block_on(watch_ref.refresh("f.btn".into(), "button".into(), true))
    });
    while !lab.core.schedule.flight.is_running(&key) {
        block_on(changes2.recv()).unwrap();
    }
    let joined2 = lab.core.schedule.flight.watch_joined(&key);
    let core_sync2 = lab.core.clone();
    let fake_sync2 = lab.page.clone();
    let history_thread2 = std::thread::spawn(move || {
        block_on(core_sync2.histories_refresh_with(
            "f.hist2".into(),
            "attendance".into(),
            None,
            vec!["CSE1001.theory".into()],
            fetch_via_fake(fake_sync2),
        ))
    });
    block_on(joined2.recv()).unwrap();
    gate2.close();
    reload_thread.join().unwrap().unwrap();
    assert_eq!(history_thread2.join().unwrap(), vec!["CSE1001.theory"]);
    until(&statuses, is_ready_at(200));
    assert_eq!(lab.page.fetches(), 2);

    // 3) Immediately after that finishes, another user reload makes a third request.
    lab.page.answer(300);
    *lab.page.0.gate.lock().unwrap() = None;
    block_on(watch.refresh("f.btn2".into(), "button".into(), true)).unwrap();
    until(&statuses, is_ready_at(300));
    assert_eq!(lab.page.fetches(), 3);
}

// Every VTOP request goes through the queue (`Core::page`), whoever asks.

use crate::schedule::asking;
use crate::test_vtop::{SEMESTER, Vtop, signed_in};
use vmate_domain::policy::queue::RunSource;

fn watch(core: &Arc<Core>, page: PageId) -> (Arc<PageWatch>, smol::channel::Receiver<PageStatus>) {
    watch_item(core, page, "")
}

fn watch_item(
    core: &Arc<Core>,
    page: PageId,
    item: &str,
) -> (Arc<PageWatch>, smol::channel::Receiver<PageStatus>) {
    let (heard, statuses) = smol::channel::unbounded();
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
        format!(
            "biometric:{}",
            vmate_domain::pages::biometric::vtop_date(20_000)
        )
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
        .map(|day| {
            format!(
                "biometric:{}",
                vmate_domain::pages::biometric::vtop_date(day)
            )
        })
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
        include_str!("../../../vtop-proto/tests/fixtures/grade_view.expected.json"),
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
        name: vtop_core::spec::GRADE_DETAILS.name,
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
) -> (smol::channel::Sender<()>, crate::schedule::RunResult<()>) {
    core.settings.set(SettingChange::Tunable {
        key: TunableKey::FetchLanesMax,
        value: Some(1),
    });
    let (release, hold) = smol::channel::bounded::<()>(1);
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
        vtop_core::spec::SEMESTERS.name,
        // Pages with arguments, reached through a row's item: AttendanceDetail, Grades (the
        // semester), Biometric (the day), CoursePageCourse (classes and plans).
        vtop_core::spec::FULL_ATTENDANCE.name,
        vtop_core::spec::GRADES.name,
        vtop_core::spec::BIOMETRIC.name,
        vtop_core::spec::COURSE_PAGE_CLASSES.name,
        vtop_core::spec::COURSE_PAGE_DETAIL.name,
        // One course's breakdown, fetched when it is opened in Grades.
        vtop_core::spec::GRADE_DETAILS.name,
        // Saved by Profile's fetch.
        vtop_core::spec::MENTOR.name,
    ];
    for name in vtop_core::spec::names() {
        assert_ne!(
            super::of_spec(name).is_some(),
            without_row.contains(&name),
            "{name}: give it a PageId row, or list it here with why not"
        );
    }
}
