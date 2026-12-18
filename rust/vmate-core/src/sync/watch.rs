//! A VTOP page on a screen: the cache first, then a fetch when nothing is saved, the page was
//! not fetched yet this process (with Auto Refresh on) or its data is older than `PageMaxAge`,
//! on open or when the app comes back. Fetches run through the queue ([`super::Flight`]), so
//! they outlive the screen: one shown again while its fetch runs or waits joins it. A port of
//! Kotlin's `rememberPage` and `PageHandle`; the screen reads the data itself when `updated_at`
//! changes. Each change is logged as `ui.<id>`, in the same fields as before.

#[cfg(test)]
#[path = "tests/watch.rs"]
mod tests;

use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use futures::FutureExt;
use futures::channel::oneshot;
use futures::future::{BoxFuture, Shared};
use tracing::warn;
use vtop_client::spec;

use vmate_domain::policy::page_state::{
    PageActivity, PageContent, PageData, PageEvent, PageId, PageSnapshot, PageStatus, Seen, Wake,
    next, refresh_trigger, waiting_for,
};

use super::PageFetcher;
use super::flight::{FlightError, RunOpts};
use super::freshness::{flow_id, log};
use crate::Core;
use vmate_domain::policy::problem::CoreError;
use vmate_domain::policy::problem::Problem;
use vmate_domain::policy::queue::{RunKey, RunSource};
use vmate_domain::policy::settings_rows::TunableKey;

/// One [`PageId`]'s spec and calls ([`row`]); its names are [`PageId::name`] and
/// [`PageId::sync_name`].
pub(crate) struct PageRow {
    /// The spec of a page that is one request with no arguments, with the item it has then.
    spec: Option<(&'static str, &'static str)>,
    /// The saved copy and decoded payload of the page with `item`, read in `flow` in one pass.
    cached: fn(&Core, String, String) -> Option<(PageData, PageContent)>,
    /// The page with `item` fetched (and saved) in `flow`, returning summary and decoded payload.
    fetch: FetchPageWithContent,
}

type FetchedSlot = Arc<Mutex<Option<(PageData, Option<PageContent>)>>>;

type FetchPageWithContent =
    fn(Arc<Core>, String, String) -> BoxFuture<'static, Result<(PageData, PageContent), CoreError>>;

/// A [`PageRow`]: its saved copy, its [`PageContent`] variant and its fetch (over the item `$i`),
/// and the [`PageData`] of what either gives (`$v`).
macro_rules! row {
    ($spec:expr, $variant:ident, |$c:ident, $f:ident, $i:ident|
     $cached:expr, $fetch:expr, |$v:ident| $data:expr) => {
        PageRow {
            spec: $spec,
            cached: |$c, $f, $i| {
                $cached.map(|$v| {
                    let summary = $data;
                    (summary, PageContent::$variant { data: $v })
                })
            },
            fetch: |$c, $f, $i| {
                async move {
                    let $v = $fetch.await?;
                    let summary = $data;
                    Ok((summary, PageContent::$variant { data: $v }))
                }
                .boxed()
            },
        }
    };
}

/// The page watch, sync and sweep read and fetch each page through here.
#[rustfmt::skip]
const ROWS: [PageRow; 15] = [
    row!(Some((spec::ATTENDANCE.name, "")), Attendance, |c, f, _i|
        c.cached_attendance(f), c.fetch_attendance(f), |v| data(v.updated_at, v.courses.len())),
    row!(None, AttendanceDetail, |c, f, i|
        c.cached_attendance_detail(f, i), c.fetch_attendance_detail(f, i),
        |v| data(v.updated_at, v.classes.len())),
    row!(Some((spec::TIMETABLE.name, "")), Timetable, |c, f, _i|
        c.cached_timetable(f), c.fetch_timetable(f), |v| data(v.updated_at, v.slots.len())),
    row!(Some((spec::ACADEMIC_CALENDAR.name, "")), Calendar, |c, f, i|
        c.cached_calendar(f, i), c.fetch_calendar(f, i), |v| data(v.updated_at, v.months.len())),
    row!(Some((spec::MARKS.name, "")), Marks, |c, f, i|
        c.cached_marks(f, i), c.fetch_marks(f, i), |v| data(v.updated_at, v.courses.len())),
    row!(Some((spec::EXAM_SCHEDULE.name, "")), Exams, |c, f, i|
        c.cached_exams(f, i), c.fetch_exams(f, i), |v| data(v.updated_at, exam_rows(&v))),
    row!(None, Grades, |c, f, i|
        c.cached_grades(f, i), c.fetch_grades(f, i), |v| data(v.updated_at, v.courses.len())),
    row!(Some((spec::GRADE_HISTORY.name, "")), GradeHistory, |c, f, _i|
        c.cached_grade_history(f), c.fetch_grade_history(f), |v| PageData {
            updated_at: v.updated_at,
            count: Some(v.course_count),
        }),
    row!(Some((spec::PROFILE.name, "")), Profile, |c, f, _i|
        c.cached_profile(f), c.fetch_profile(f), |v| data(v.updated_at, v.details.len())),
    row!(Some((spec::GENERAL_OUTING.name, "general")), GeneralOuting, |c, f, _i|
        c.cached_general_outing(f), c.fetch_general_outing(f),
        |v| data(v.updated_at, v.requests.len())),
    row!(Some((spec::WEEKEND_OUTING.name, "weekend")), WeekendOuting, |c, f, _i|
        c.cached_weekend_outing(f), c.fetch_weekend_outing(f),
        |v| data(v.updated_at, v.requests.len())),
    row!(None, Biometric, |c, f, i|
        day(&i).ok().and_then(|day| c.cached_biometric(f, day)), c.fetch_biometric(f, day(&i)?),
        |v| data(v.updated_at, v.punches.len())),
    row!(Some((spec::COURSE_PAGE_COURSES.name, "")), CoursePage, |c, f, _i|
        c.cached_course_page(f), c.fetch_course_page(f), |v| data(v.updated_at, v.groups.len())),
    row!(Some((spec::VACATION_OUTING.name, "vacation")), VacationOuting, |c, f, _i|
        c.cached_vacation_outing(f), c.fetch_vacation_outing(f),
        |v| data(v.updated_at, v.requests.len())),
    row!(Some((spec::FACULTY_DIRECTORY.name, "")), Faculty, |c, f, _i|
        c.cached_faculty(f), c.fetch_faculty(f), |v| data(v.updated_at, v.entries.len())),
];

/// Every [`PageId`] without payload fields (for [`of_spec`] lookup).
const STATIC_PAGES: [PageId; 15] = [
    PageId::Attendance,
    PageId::AttendanceDetail,
    PageId::Timetable,
    PageId::Calendar,
    PageId::Marks,
    PageId::Exams,
    PageId::Grades,
    PageId::GradeHistory,
    PageId::Profile,
    PageId::GeneralOuting,
    PageId::WeekendOuting,
    PageId::Biometric,
    PageId::CoursePage,
    PageId::VacationOuting,
    PageId::Faculty,
];

/// A biometric page's item: its day.
fn day(item: &str) -> Result<i32, CoreError> {
    item.parse().map_err(|_| CoreError::Other {
        reason: format!("not a day: {item}"),
    })
}

fn row(page: &PageId) -> Option<&'static PageRow> {
    Some(match page {
        PageId::Attendance => &ROWS[0],
        PageId::AttendanceDetail => &ROWS[1],
        PageId::Timetable => &ROWS[2],
        PageId::Calendar => &ROWS[3],
        PageId::Marks => &ROWS[4],
        PageId::Exams => &ROWS[5],
        PageId::Grades => &ROWS[6],
        PageId::GradeHistory => &ROWS[7],
        PageId::Profile => &ROWS[8],
        PageId::GeneralOuting => &ROWS[9],
        PageId::WeekendOuting => &ROWS[10],
        PageId::Biometric => &ROWS[11],
        PageId::CoursePage => &ROWS[12],
        PageId::VacationOuting => &ROWS[13],
        PageId::Faculty => &ROWS[14],
        PageId::CoursePageCourse { .. } | PageId::Script { .. } => return None,
    })
}

pub(super) fn spec_name(page: &PageId) -> &str {
    match page {
        PageId::AttendanceDetail => spec::FULL_ATTENDANCE.name,
        PageId::Biometric => spec::BIOMETRIC.name,
        PageId::Grades => spec::GRADES.name,
        PageId::CoursePageCourse { .. } => spec::COURSE_PAGE_CLASSES.name,
        _ => row(page)
            .and_then(|r| r.spec)
            .map_or_else(|| page.name(), |(name, _)| name),
    }
}

/// The page (and its item) that is one request of spec `name` with no arguments.
pub(crate) fn of_spec(name: &str) -> Option<(PageId, &'static str)> {
    STATIC_PAGES.into_iter().find_map(|page| {
        row(&page)?
            .spec
            .filter(|(spec, _)| *spec == name)
            .map(|(_, item)| (page, item))
    })
}

/// The saved copy and decoded payload of `page` with `item` in a single read + analytics pass.
pub(crate) fn cached_with_content(
    page: &PageId,
    core: &Core,
    flow: &str,
    item: &str,
) -> Option<(PageData, PageContent)> {
    if matches!(page, PageId::Script { .. }) {
        return core.cached_script_page(page)?.content();
    }
    if let PageId::CoursePageCourse {
        course_id,
        class_id,
        insights,
    } = page
    {
        return core
            .cached_course_view(
                flow.to_owned(),
                course_id.clone(),
                class_id.clone(),
                *insights,
            )
            .map(|v| {
                let summary = data(v.updated_at, view_rows(&v));
                (summary, PageContent::CourseView { data: v })
            });
    }
    let row = row(page)?;
    (row.cached)(core, flow.to_owned(), item.to_owned())
}

/// The saved copy of `page` with `item`; None when there is none or it doesn't read.
pub(crate) fn cached(page: &PageId, core: &Core, flow: &str, item: &str) -> Option<PageData> {
    cached_with_content(page, core, flow, item).map(|(data, _)| data)
}

/// The decoded saved payload of `page` with `item`; None when there is none or it doesn't read.
pub(crate) fn cached_content(
    page: &PageId,
    core: &Core,
    flow: &str,
    item: &str,
) -> Option<PageContent> {
    cached_with_content(page, core, flow, item).map(|(_, content)| content)
}

/// `page` with `item` fetched and saved in `flow`, returning both summary and decoded payload.
pub(crate) fn fetch_with_content(
    page: PageId,
    core: Arc<Core>,
    flow: String,
    item: String,
) -> BoxFuture<'static, Result<(PageData, PageContent), CoreError>> {
    if matches!(page, PageId::Script { .. }) {
        return async move {
            crate::traced("script.page", &flow, async {
                core.fetch_script_page(&page)
                    .await?
                    .content()
                    .ok_or(CoreError::Offline)
            })
            .await
        }
        .boxed();
    }
    if let PageId::CoursePageCourse {
        course_id,
        class_id,
        insights,
    } = page
    {
        return async move {
            let v = core
                .fetch_course_view(flow, course_id, class_id, insights)
                .await?;
            let summary = data(v.updated_at, view_rows(&v));
            Ok((summary, PageContent::CourseView { data: v }))
        }
        .boxed();
    }
    let Some(row) = row(&page) else {
        return futures::future::ready(Err(CoreError::Other {
            reason: "unknown page".into(),
        }))
        .boxed();
    };
    (row.fetch)(core, flow, item)
}

/// `page` with `item` fetched and saved in `flow`.
pub(crate) fn fetch(
    page: PageId,
    core: Arc<Core>,
    flow: String,
    item: String,
) -> BoxFuture<'static, Result<PageData, CoreError>> {
    fetch_with_content(page, core, flow, item)
        .map(|res| res.map(|(data, _)| data))
        .boxed()
}

/// Hears a watched page's snapshots; Kotlin implements it. Called on the core's threads, in
/// order, and never after [`PageWatch::stop`].
pub trait PageListener: Send + Sync {
    fn on_snapshot(&self, snapshot: PageSnapshot);
}

fn rows(count: usize) -> Option<i32> {
    i32::try_from(count).ok()
}

fn data(updated_at: i64, count: usize) -> PageData {
    PageData {
        updated_at,
        count: rows(count),
    }
}

fn view_rows(view: &vtop_analytics::course_page::CourseView) -> usize {
    view.plan
        .as_ref()
        .map_or(view.sections.len(), |plan| plan.lectures.len())
}

fn exam_rows(exams: &vtop_analytics::exams::Exams) -> usize {
    exams.groups.iter().map(|group| group.papers.len()).sum()
}

/// The `ui.<id>` line's fields for `status` after `what`, as Kotlin's `PageHandle.log` wrote
/// them: `state`, `kind`, `ms` since open, `count` and `age_s` when ready, `problem` when one
/// shows, then `extra`.
fn line_fields(
    what: &str,
    status: &PageStatus,
    ms: i64,
    now_s: i64,
    extra: &[(&'static str, String)],
) -> Vec<(&'static str, String)> {
    let mut fields = vec![("state", what.to_owned())];
    let (kind, problem) = match status {
        PageStatus::Loading { .. } => ("Loading", None),
        PageStatus::Ready { activity, .. } => (
            "Ready",
            match activity {
                PageActivity::Stale { problem } => Some(problem),
                _ => None,
            },
        ),
        PageStatus::Failed { problem } => ("Failed", Some(problem)),
    };
    fields.push(("kind", kind.into()));
    fields.push(("ms", ms.to_string()));
    if let PageStatus::Ready {
        updated_at, count, ..
    } = status
    {
        if let Some(count) = count {
            fields.push(("count", count.to_string()));
        }
        fields.push(("age_s", (now_s - updated_at).to_string()));
    }
    if let Some(problem) = problem {
        fields.push(("problem", format!("{:?}", problem.kind)));
    }
    fields.extend(extra.iter().cloned());
    fields
}

/// Upper bound on queued snapshots per watch so a stalled listener cannot grow memory unboundedly.
const MAX_PENDING_SNAPSHOTS: usize = 64;

struct QueuedSnapshot {
    seq: u64,
    snapshot: PageSnapshot,
}

struct Watching {
    generation: u64,
    ticket_id: u64,
    user: bool,
}

struct WatchState {
    status: PageStatus,
    /// Last `(semester, updated_at)` whose [`PageContent`] was delivered to the listener.
    delivered: Option<(Option<String>, i64)>,
    /// Monotonic sequence number for snapshots enqueued for ordered delivery.
    seq: u64,
    /// Snapshots waiting for the single delivery task, in strict transition order.
    pending: VecDeque<QueuedSnapshot>,
    /// Monotonic generation stamped on each new driver so a superseded driver cannot clobber a
    /// newer driver's status after returning from an unlocked cache read.
    watching_gen: u64,
    /// While this watch is driving status events for an active [`Flight`] run.
    watching_flow: Option<Watching>,
    tasks: Vec<async_executor::Task<()>>,
    shown: bool,
    closed: bool,
    /// Dropped on [`PageWatch::stop`] to wake any in-flight `fetch_in` / `note_waiting`.
    close_tx: Option<async_channel::Sender<()>>,
}

impl WatchState {
    fn assert_invariants(&self) {
        if self.closed {
            debug_assert!(
                self.pending.is_empty(),
                "closed PageWatch must not retain pending snapshots"
            );
            debug_assert!(
                self.watching_flow.is_none(),
                "closed PageWatch must not watch a flow"
            );
        }
        if matches!(
            self.status,
            PageStatus::Loading { .. } | PageStatus::Failed { .. }
        ) {
            debug_assert!(
                self.delivered.is_none(),
                "non-Ready PageWatch must not retain a delivered content version"
            );
        }
    }
}

/// One screen's page ([`Core::page_watch`]).
pub struct PageWatch {
    fetcher: Arc<dyn PageFetcher>,
    page: PageId,
    item: String,
    /// The page, its item and the semester: fetches with the same key are one.
    key: RunKey,
    listener: Arc<dyn PageListener>,
    opened_ms: i64,
    /// Short-lived state lock; never held across disk I/O, analytics, or JNI callbacks.
    state: Mutex<WatchState>,
    /// Coalescing capacity-1 wake channel for the single ordered delivery task.
    deliver_tx: async_channel::Sender<()>,
    /// Closed when [`PageWatch::stop`] drops `close_tx`.
    closed_rx: async_channel::Receiver<()>,
    /// Ends when the open sequence did (the cache, the just-fetched check, the open fetch).
    #[cfg_attr(not(test), expect(dead_code, reason = "tests wait on it"))]
    opened: Shared<BoxFuture<'static, ()>>,
}

impl Core {
    /// Watches `page` (with `item`, see [`PageId`]) for a screen: reads the cache now in
    /// `flow` (`<id>.open`), then fetches as the open rules say and follows the app coming
    /// back. Stop it when the screen goes.
    pub fn page_watch(
        self: Arc<Self>,
        flow: String,
        page: PageId,
        item: String,
        listener: Arc<dyn PageListener>,
    ) -> Arc<PageWatch> {
        let fetcher: Arc<dyn PageFetcher> = self;
        PageWatch::open(fetcher, &flow, page, &item, listener)
    }
}

impl Core {
    /// The typed fetch queue key for `page` (and `item`) under the picked semester.
    pub(crate) fn run_key(&self, page: PageId, item: impl Into<String>) -> RunKey {
        RunKey::Page {
            page,
            item: item.into(),
            semester: self.selected_semester(),
        }
    }
}

impl PageWatch {
    /// Fetches fresh data in `flow` (`<id>.refresh`); `trigger` says why (`pull`, `button`,
    /// `retry`, ...); `user` false for automatic ones (their failure doesn't toast by default).
    /// A refresh while one runs joins it. Err only for a fetch that failed (the status shows
    /// it); a dropped or cancelled one is Ok.
    pub async fn refresh(
        self: Arc<Self>,
        flow: String,
        trigger: String,
        user: bool,
    ) -> Result<(), CoreError> {
        self.fetch_in(&flow, &trigger, user).await
    }

    /// Re-reads the saved copy without fetching (e.g. a background fetch landed newer data).
    pub fn reload_cache(&self, flow: String) {
        if self.lock().closed {
            return;
        }
        let semester = self.fetcher.selected_semester();
        let Some((data, content)) = self
            .fetcher
            .cached_page_with_content(&self.page, &self.item, &flow)
        else {
            return;
        };
        let changed = {
            let mut state = self.lock();
            if state.closed {
                return;
            }
            let status = next(
                state.status.clone(),
                PageEvent::CacheReloaded {
                    data,
                    flow: flow.clone(),
                },
            );
            if status != state.status {
                state.status = status.clone();
                self.enqueue(&mut state, status.clone(), semester, content);
                Some(status)
            } else {
                None
            }
        };
        if let Some(status) = changed {
            self.write_line("reloaded", &flow, &status, &[]);
        }
    }

    /// The screen shows the page (`on`) or not: its waiting fetch moves up or down.
    pub fn shown(&self, on: bool) {
        {
            let mut state = self.lock();
            if state.closed || state.shown == on {
                return;
            }
            state.shown = on;
        }
        self.fetcher.schedule().flight.shown(self.page.name(), on);
    }

    /// The screen went: nothing more is told, and its fetch runs on in the queue alone. (Named
    /// `stop` rather than `close` to avoid clashing with host-language `AutoCloseable.close`.)
    pub fn stop(&self) {
        let (tasks, shown, close_tx) = {
            let mut state = self.lock();
            if state.closed {
                return;
            }
            state.closed = true;
            state.watching_flow = None;
            state.pending.clear();
            state.assert_invariants();
            (
                std::mem::take(&mut state.tasks),
                state.shown,
                state.close_tx.take(),
            )
        };
        self.deliver_tx.close();
        drop(close_tx);
        if shown {
            self.fetcher
                .schedule()
                .flight
                .shown(self.page.name(), false);
        }
        drop(tasks);
    }

    /// The queue key: `<id>/<item>/<semester>`.
    pub fn key(&self) -> String {
        self.key.to_string()
    }

    /// Test-only: current [`PageStatus`] of this watch.
    #[cfg(test)]
    pub(crate) fn status(&self) -> PageStatus {
        self.lock().status.clone()
    }

    /// Test-only: number of snapshots currently queued for delivery.
    #[cfg(test)]
    pub(crate) fn pending_len(&self) -> usize {
        self.lock().pending.len()
    }

    /// Test-only: resolves once the watch's initial open sequence completes.
    #[cfg(test)]
    pub(crate) fn wait_opened(&self) -> Shared<BoxFuture<'static, ()>> {
        self.opened.clone()
    }
}

impl PageWatch {
    pub(crate) fn open(
        fetcher: Arc<dyn PageFetcher>,
        flow: &str,
        page: PageId,
        item: &str,
        listener: Arc<dyn PageListener>,
    ) -> Arc<Self> {
        let key = fetcher.run_key(page.clone(), item);
        let (done, opened) = oneshot::channel::<()>();
        let (close_tx, closed_rx) = async_channel::bounded(1);
        let (deliver_tx, deliver_rx) = async_channel::bounded(1);
        let watch = Arc::new(Self {
            opened_ms: fetcher.schedule().runtime.clock().now_ms(),
            fetcher,
            page,
            item: item.to_owned(),
            key,
            listener,
            state: Mutex::new(WatchState {
                status: PageStatus::Loading { waiting: None },
                delivered: None,
                seq: 0,
                pending: VecDeque::new(),
                watching_gen: 0,
                watching_flow: None,
                tasks: Vec::new(),
                shown: false,
                closed: false,
                close_tx: Some(close_tx),
            }),
            deliver_tx,
            closed_rx,
            opened: opened.map(|_| ()).boxed().shared(),
        });
        watch.read_cache(flow);
        let deliver_weak = Arc::downgrade(&watch);
        let deliver_task = watch.fetcher.schedule().runtime.spawn(flow, async move {
            let mut last_seq = 0u64;
            while deliver_rx.recv().await.is_ok() {
                loop {
                    let Some(watch) = deliver_weak.upgrade() else {
                        return;
                    };
                    let next_item = {
                        let mut state = watch.lock();
                        if state.closed {
                            return;
                        }
                        state.pending.pop_front()
                    };
                    let Some(QueuedSnapshot { seq, snapshot }) = next_item else {
                        break;
                    };
                    debug_assert!(
                        seq > last_seq,
                        "PageWatch delivered snapshot out of order: seq={seq}, last={last_seq}"
                    );
                    last_seq = seq;
                    if catch_unwind(AssertUnwindSafe(|| watch.listener.on_snapshot(snapshot)))
                        .is_err()
                    {
                        warn!(page = watch.page.name(), "page listener failed");
                    }
                }
            }
        });
        let weak = Arc::downgrade(&watch);
        let resumed = watch.fetcher.resumed();
        let open_task = watch.fetcher.schedule().runtime.spawn(flow, async move {
            if let Some(watch) = weak.upgrade() {
                watch.on_open().await;
            }
            #[expect(
                clippy::let_underscore_must_use,
                reason = "only tests wait for the open sequence"
            )]
            let _ = done.send(());
            while resumed.recv().await.is_ok() {
                let Some(watch) = weak.upgrade() else { break };
                watch.on_resume().await;
            }
        });
        {
            let mut state = watch.lock();
            if !state.closed {
                state.tasks.push(deliver_task);
                state.tasks.push(open_task);
            }
        }
        watch
    }

    fn lock(&self) -> MutexGuard<'_, WatchState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn now_ms(&self) -> i64 {
        self.fetcher.schedule().runtime.clock().now_ms()
    }

    fn is_ready(&self) -> bool {
        matches!(self.lock().status, PageStatus::Ready { .. })
    }

    /// Staleness window in seconds for this watched page: slow-changing pages (timetable,
    /// calendar, grades, grade history, profile, course list) stay fresh for at least
    /// `CalendarMaxAge` (24 h default), while dynamic pages use `PageMaxAge` (6 h default).
    fn max_age_s(&self) -> i64 {
        let settings = self.fetcher.settings();
        let page_s = i64::from(settings.tunable(TunableKey::PageMaxAge)) * 3600;
        let slow = matches!(
            self.page,
            PageId::Timetable
                | PageId::Calendar
                | PageId::Grades
                | PageId::GradeHistory
                | PageId::Profile
                | PageId::CoursePage
        );
        if slow {
            let cal_s = i64::from(settings.tunable(TunableKey::CalendarMaxAge)) * 3600;
            page_s.max(cal_s)
        } else {
            page_s
        }
    }

    /// Ready data older than [`Self::max_age_s`] is fetched again on open and on return.
    fn is_stale(&self) -> bool {
        let max_s = self.max_age_s();
        let now_s = self.now_ms() / 1000;
        matches!(self.lock().status, PageStatus::Ready { updated_at, .. } if now_s - updated_at > max_s)
    }

    /// Cached `updated_at` (unix seconds) when this watch is Ready.
    fn ready_updated_at(&self) -> Option<i64> {
        match self.lock().status {
            PageStatus::Ready { updated_at, .. } => Some(updated_at),
            _ => None,
        }
    }

    /// Shows the cached copy, before any fetch.
    fn read_cache(&self, flow: &str) {
        let semester = self.fetcher.selected_semester();
        match self
            .fetcher
            .cached_page_with_content(&self.page, &self.item, flow)
        {
            Some((data, content)) => self.on_with_content(
                PageEvent::CacheLoaded {
                    data,
                    flow: flow.into(),
                },
                "cached",
                flow,
                &[],
                semester,
                content,
            ),
            None => self.log("no_cache", flow, &[]),
        }
    }

    /// The open fetch: a fetch that finished while the screen was away—or a fresh on-disk
    /// cached copy still within this page's max age after a cold process restart—counts as
    /// already fetched, avoiding redundant VTOP hits on Android process kills.
    async fn on_open(self: &Arc<Self>) {
        let schedule = self.fetcher.schedule();
        let settings = self.fetcher.settings();
        let ready = self.is_ready();
        let just_ms = i64::from(settings.tunable(TunableKey::JustFetched)) * 60_000;
        let fresh_on_disk = self.ready_updated_at().is_some_and(|updated_at| {
            let now_s = self.now_ms() / 1000;
            let age = now_s - updated_at;
            updated_at > 0 && age >= 0 && age <= self.max_age_s()
        });
        if !schedule.fetched(&self.key)
            && ready
            && (schedule.flight.succeeded_within(&self.key, just_ms) || fresh_on_disk)
        {
            schedule.mark_fetched(&self.key);
        }
        let seen = Seen {
            ready,
            running: ready && schedule.flight.is_running(&self.key),
            auto_refresh: settings.auto_refresh,
            fetched: schedule.fetched(&self.key),
            stale: self.is_stale(),
        };
        if let Some(trigger) = refresh_trigger(Wake::Open, seen) {
            self.refresh_flow(trigger).await;
            let fresh = matches!(
                self.lock().status,
                PageStatus::Ready { ref activity, .. } if !matches!(activity, PageActivity::Stale { .. })
            );
            if fresh {
                schedule.mark_fetched(&self.key);
            }
        }
    }

    /// Back in the app after a while: old data is fetched again.
    async fn on_resume(self: &Arc<Self>) {
        let seen = Seen {
            auto_refresh: self.fetcher.settings().auto_refresh,
            stale: self.is_stale(),
            ..Seen::default()
        };
        if let Some(trigger) = refresh_trigger(Wake::Resume, seen) {
            self.refresh_flow(trigger).await;
        }
    }

    /// An automatic refresh in a new `<id>.refresh` flow, logged as Kotlin's `flow()` does.
    async fn refresh_flow(self: &Arc<Self>, trigger: &str) {
        let name = format!("{}.refresh", self.page.name());
        let flow = flow_id();
        let started = self.now_ms();
        let step = |ev: &str| vec![("step", name.clone()), ("ev", ev.to_owned())];
        log(
            "info",
            "flow",
            &flow,
            &format!("{name} start"),
            step("start"),
        );
        // A watch stopped meanwhile drops this future: say so, as Kotlin's `flow()` does.
        let cancelled = Cancelled {
            watch: self,
            flow: &flow,
            name: &name,
            started,
            armed: true,
        };
        let result = self.fetch_in(&flow, trigger, false).await;
        cancelled.disarm();
        let ms = (self.now_ms() - started).to_string();
        match result {
            Ok(()) => {
                let mut fields = step("done");
                fields.extend([("ms", ms), ("outcome", "ok".into())]);
                log("info", "flow", &flow, &format!("{name} done"), fields);
            }
            Err(error) => {
                let mut fields = step("failed");
                fields.extend([("ms", ms), ("outcome", error.kind().into())]);
                let msg = format!("{name} failed: {}", error.kind());
                log("warn", "flow", &flow, &msg, fields);
            }
        }
    }

    /// One fetch at a time via [`super::Flight`]: joins an active run (started by this
    /// watch, another watch, sweep, or sync), promoting it when `user` is true; its failure, if any.
    async fn fetch_in(
        self: &Arc<Self>,
        flow: &str,
        trigger: &str,
        user: bool,
    ) -> Result<(), CoreError> {
        let got: FetchedSlot = Arc::default();
        let flight = &self.fetcher.schedule().flight;
        // Register with `Flight` and update `watching_flow` in one `WatchState` critical section
        // so a concurrent join cannot race with `finish_driver` (missing `user` promotion or
        // re-driving a completed run), while keeping task wakeup and queue logging outside locks.
        let (run, acts, started_line) = {
            let mut state = self.lock();
            if state.closed {
                return Ok(());
            }
            let has_cache = matches!(state.status, PageStatus::Ready { .. });
            let opts = RunOpts {
                source: RunSource::Screen,
                user,
                has_cache,
                priority: None,
            };
            let (run, acts) = flight.prepare(
                self.key.clone(),
                flow,
                opts,
                self.download(flow.to_owned(), got.clone()),
            );
            // Either this watch is already driving status updates for `run` (a second refresh on
            // the same screen), or this call becomes the driver for `run`.
            let started_line = if let Some(active) = &mut state.watching_flow
                && active.ticket_id == run.ticket_id
            {
                active.user |= user;
                None
            } else {
                state.watching_gen = state.watching_gen.saturating_add(1);
                let generation = state.watching_gen;
                state.watching_flow = Some(Watching {
                    generation,
                    ticket_id: run.ticket_id,
                    user,
                });
                let what = if matches!(state.status, PageStatus::Ready { .. }) {
                    "refreshing"
                } else {
                    "fetching"
                };
                state.status = next(state.status.clone(), PageEvent::FetchStarted);
                let status = state.status.clone();
                self.enqueue(&mut state, status.clone(), None, None);
                Some((generation, what, status))
            };
            (run, acts, started_line)
        };
        acts.perform();
        let Some((watching_gen, what, status)) = started_line else {
            self.log(
                "join",
                flow,
                &[
                    ("trigger", trigger.to_owned()),
                    ("running", run.flow.clone()),
                ],
            );
            let outcome = futures_lite::future::or(async { Some(run.result.await) }, async {
                self.closed_rx.recv().await.ok();
                None
            })
            .await;
            return match outcome {
                Some(Err(FlightError::Failed(error))) => Err(error),
                _ => Ok(()),
            };
        };
        self.write_line(what, flow, &status, &[("trigger", trigger.to_owned())]);
        let _guard = WatchingGuard {
            watch: self,
            generation: watching_gen,
        };
        if run.joined {
            let extra = [
                ("trigger", trigger.to_owned()),
                ("running", run.flow.clone()),
            ];
            self.log("join", flow, &extra);
        }
        let outcome = futures_lite::future::or(
            async {
                let (_, outcome) =
                    futures::join!(self.note_waiting(run.started.clone()), run.result.clone());
                Some(outcome)
            },
            async {
                self.closed_rx.recv().await.ok();
                None
            },
        )
        .await;
        let Some(outcome) = outcome else {
            return Ok(());
        };
        match outcome {
            Ok(()) => {
                // Keep `watching_flow` stamped across the unlocked disk read so we can atomically
                // verify ownership and apply the terminal event inside one critical section.
                let semester = self.fetcher.selected_semester();
                let fetched = got
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .take()
                    .or_else(|| {
                        self.fetcher
                            .cached_page_with_content(&self.page, &self.item, &run.flow)
                    });
                let fetched = fetched.map(|(data, content)| {
                    let content = content.or_else(|| {
                        self.fetcher
                            .cached_content(&self.page, &self.item, &run.flow)
                    });
                    (data, content)
                });
                let run_flow = run.flow;
                self.finish_driver(watching_gen, flow, move |_state, _asked| match fetched {
                    Some((data, content)) => (
                        PageEvent::FetchSucceeded {
                            data,
                            flow: run_flow,
                        },
                        "fresh",
                        Vec::new(),
                        semester,
                        content,
                    ),
                    None => (
                        PageEvent::FetchDropped { flow: run_flow },
                        "dropped",
                        Vec::new(),
                        None,
                        None,
                    ),
                });
                Ok(())
            }
            Err(FlightError::Cancelled) => {
                let run_flow = run.flow;
                self.finish_driver(watching_gen, flow, move |_state, _asked| {
                    (
                        PageEvent::FetchCancelled { flow: run_flow },
                        "cancelled",
                        Vec::new(),
                        None,
                        None,
                    )
                });
                Ok(())
            }
            // Waited off screen past QueueDrop: the cached copy stays, no problem.
            Err(FlightError::Dropped) => {
                let run_flow = run.flow;
                self.finish_driver(watching_gen, flow, move |_state, _asked| {
                    (
                        PageEvent::FetchDropped { flow: run_flow },
                        "dropped",
                        Vec::new(),
                        None,
                        None,
                    )
                });
                Ok(())
            }
            Err(FlightError::Failed(error)) => {
                let run_flow = run.flow;
                let problem_base = Problem::of(&error, &run_flow, false);
                let error_kind = error.kind().to_owned();
                self.finish_driver(watching_gen, flow, move |state, asked| {
                    let problem = Problem {
                        user_initiated: asked,
                        ..problem_base
                    };
                    let what = if matches!(state.status, PageStatus::Ready { .. }) {
                        "stale_kept"
                    } else {
                        "failed"
                    };
                    let extra = vec![("error", error_kind), ("user", asked.to_string())];
                    (PageEvent::FetchFailed(problem), what, extra, None, None)
                });
                Err(error)
            }
        }
    }

    /// One fetch of the page, with what follows from it once (however many watches wait for
    /// it). A re-login that wants the OTP waits for it in Rust (the prompt opens), then goes on.
    fn download(
        &self,
        flow: String,
        got: FetchedSlot,
    ) -> impl Future<Output = Result<(), CoreError>> + Send + 'static {
        let fetcher = self.fetcher.clone();
        let page = self.page.clone();
        let item = self.item.clone();
        let label = format!("Refreshing {}", super::page_label(&self.page));
        async move {
            let clock = fetcher.schedule().runtime.clock().clone();
            let start = clock.now_ms();
            let prompts = fetcher.otp_mark();
            let fetched = fetcher
                .schedule()
                .activity
                .track(
                    &label,
                    &flow,
                    fetcher
                        .clone()
                        .fetch_page_with_content(page.clone(), &item, flow.clone()),
                )
                .await?;
            let ms = clock.now_ms() - start;
            // A fetch that waited for the student's code says nothing about the link. (The
            // queue's lanes hear of each request itself, in `Core::page`.)
            if !fetcher.otp_opened_since(prompts) {
                fetcher.schedule().sweep.after_fetch(&fetcher, ms);
            }
            if page == PageId::Attendance
                && let Some(semester) = fetcher.selected_semester()
            {
                let fetcher_cal = fetcher.clone();
                fetcher
                    .schedule()
                    .runtime
                    .spawn("attendance.calendar", async move {
                        fetcher_cal
                            .schedule()
                            .freshness
                            .calendar_if_old(&fetcher_cal, &semester, "attendance", true)
                            .await;
                    })
                    .detach();
            }
            *got.lock().unwrap_or_else(PoisonError::into_inner) = Some(fetched);
            Ok(())
        }
    }

    /// Still waiting for a lane after a moment: says which pages hold them until `started`.
    async fn note_waiting(&self, started: Shared<BoxFuture<'static, bool>>) {
        let noted = AtomicBool::new(false);
        let flight = &self.fetcher.schedule().flight;
        let note = async {
            self.fetcher.schedule().runtime.clock().sleep(300).await;
            noted.store(true, Ordering::SeqCst);
            let changes = flight.watch_running();
            loop {
                self.waiting(waiting_for(&flight.running_pages()));
                if changes.recv().await.is_err() {
                    futures::future::pending::<()>().await;
                }
            }
        };
        futures_lite::future::or(
            async {
                started.await;
            },
            note,
        )
        .await;
        if noted.load(Ordering::SeqCst) {
            self.waiting(None);
        }
    }

    fn waiting(&self, text: Option<String>) {
        let mut state = self.lock();
        if state.closed {
            return;
        }
        let status = next(state.status.clone(), PageEvent::WaitingChanged(text));
        if status != state.status {
            state.status = status.clone();
            self.enqueue(&mut state, status, None, None);
        }
    }

    /// Atomically clears `watching_flow` and applies the terminal event iff `watching_gen` is
    /// still the active driver, preventing a superseded driver from overwriting a newer driver's
    /// status after returning from an unlocked cache read.
    fn finish_driver(
        &self,
        watching_gen: u64,
        flow: &str,
        build: impl FnOnce(
            &WatchState,
            bool,
        ) -> (
            PageEvent,
            &'static str,
            Vec<(&'static str, String)>,
            Option<String>,
            Option<PageContent>,
        ),
    ) {
        let logged = {
            let mut state = self.lock();
            if state.closed {
                return;
            }
            let Some(active) = state
                .watching_flow
                .take_if(|active| active.generation == watching_gen)
            else {
                return;
            };
            let (event, what, extra, semester, content) = build(&state, active.user);
            state.status = next(state.status.clone(), event);
            let status = state.status.clone();
            self.enqueue(&mut state, status.clone(), semester, content);
            Some((what, status, extra))
        };
        if let Some((what, status, extra)) = logged {
            self.write_line(what, flow, &status, &extra);
        }
    }

    /// `event` applied with pre-decoded `content` (read outside the lock), logged and queued.
    fn on_with_content(
        &self,
        event: PageEvent,
        what: &str,
        flow: &str,
        extra: &[(&'static str, String)],
        semester: Option<String>,
        content: Option<PageContent>,
    ) {
        let status = {
            let mut state = self.lock();
            if state.closed {
                return;
            }
            state.status = next(state.status.clone(), event);
            let status = state.status.clone();
            self.enqueue(&mut state, status.clone(), semester, content);
            status
        };
        self.write_line(what, flow, &status, extra);
    }

    fn log(&self, what: &str, flow: &str, extra: &[(&'static str, String)]) {
        let status = self.lock().status.clone();
        self.write_line(what, flow, &status, extra);
    }

    fn write_line(
        &self,
        what: &str,
        flow: &str,
        status: &PageStatus,
        extra: &[(&'static str, String)],
    ) {
        let now = self.now_ms();
        let fields = line_fields(what, status, now - self.opened_ms, now / 1000, extra);
        log(
            "info",
            &format!("ui.{}", self.page.name()),
            flow,
            what,
            fields,
        );
    }

    /// Queues a snapshot for the single ordered delivery task, attaching decoded content only on
    /// initial cached delivery or when `(semester, updated_at)` changed. Runs purely in memory
    /// under `state` so no disk I/O, analytics, or JNI callback ever executes while locked.
    fn enqueue(
        &self,
        state: &mut WatchState,
        status: PageStatus,
        semester: Option<String>,
        content: Option<PageContent>,
    ) {
        let attached = match &status {
            PageStatus::Ready { updated_at, .. } => {
                let version = (semester, *updated_at);
                if state.delivered.as_ref() == Some(&version) {
                    None
                } else {
                    if content.is_some() {
                        state.delivered = Some(version);
                    }
                    content
                }
            }
            PageStatus::Loading { .. } | PageStatus::Failed { .. } => {
                state.delivered = None;
                None
            }
        };
        state.seq = state.seq.saturating_add(1);
        let seq = state.seq;
        if state.pending.len() >= MAX_PENDING_SNAPSHOTS {
            if let Some(pos) = state
                .pending
                .iter()
                .position(|q| q.snapshot.content.is_none())
            {
                state.pending.remove(pos);
            } else {
                state.pending.pop_front();
            }
        }
        state.pending.push_back(QueuedSnapshot {
            seq,
            snapshot: PageSnapshot {
                status,
                content: attached,
            },
        });
        state.assert_invariants();
        #[expect(
            clippy::let_underscore_must_use,
            reason = "capacity-1 wake channel: Full means delivery is already scheduled"
        )]
        let _ = self.deliver_tx.try_send(());
    }
}

/// Clears [`WatchState::watching_flow`] if the driver future is dropped before finishing.
struct WatchingGuard<'a> {
    watch: &'a PageWatch,
    generation: u64,
}

impl Drop for WatchingGuard<'_> {
    fn drop(&mut self) {
        let mut state = self.watch.lock();
        if state
            .watching_flow
            .as_ref()
            .is_some_and(|active| active.generation == self.generation)
        {
            state.watching_flow = None;
        }
    }
}

/// Logs `<name> cancelled` for an automatic refresh flow dropped before it ended.
struct Cancelled<'a> {
    watch: &'a PageWatch,
    flow: &'a str,
    name: &'a str,
    started: i64,
    armed: bool,
}

impl Cancelled<'_> {
    fn disarm(mut self) {
        self.armed = false;
    }
}

impl Drop for Cancelled<'_> {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        let fields = vec![
            ("step", self.name.to_owned()),
            ("ev", "cancelled".to_owned()),
            ("ms", (self.watch.now_ms() - self.started).to_string()),
            ("outcome", "cancelled".to_owned()),
        ];
        let msg = format!("{} cancelled", self.name);
        log("info", "flow", self.flow, &msg, fields);
    }
}
