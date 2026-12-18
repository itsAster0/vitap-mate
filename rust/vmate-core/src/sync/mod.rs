//! Synchronization, scheduling, page watches, freshness refreshes, open-app sweep and sync
//! health.
//!
//! Fetches VTOP's pages for background sync and More → Fetch all ([`Core::sync`]), and class
//! histories in the background ([`Core::histories_refresh`]). Log src `sync`.
//!
//! Semesters and attendance go first, then the rest through the fetch queue's lanes (several at
//! once on a fast link; Fetch all as the student's, background sync at the lowest priority). A
//! page that fails is logged and skipped; the others still run. When VTOP asks for the OTP, it
//! must be accepted (background: auto-fill alone, [`Core::solve_otp`]; Fetch all: the prompt),
//! asked once however many pages need it, or the run stops.

pub(crate) mod activity;
pub(crate) mod flight;
pub(crate) mod freshness;
pub(crate) mod health;
pub(crate) mod sweep;
pub(crate) mod tries;
pub(crate) mod watch;

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use futures::FutureExt;
use futures::future::BoxFuture;

pub(crate) use activity::{Activity, ActivityPush};
#[cfg(test)]
pub(crate) use flight::RunResult;
pub(crate) use flight::{Flight, FlightError, QueueLog, RunOpts, asking};
pub(crate) use freshness::{Freshness, flow_id, log};
pub(crate) use sweep::Sweep;
pub(crate) use tries::Tries;
pub use watch::{PageListener, PageWatch};

use crate::Core;
use crate::runtime::{Runtime, TimedOut};
use crate::settings::SettingsStore;
use vmate_domain::activity::{SyncKind, SyncOutcome, SyncResult};
use vmate_domain::policy::page_state::{PageContent, PageData, PageId};
use vmate_domain::policy::problem::{CoreError, Problem};
use vmate_domain::policy::queue::{QueueConfig, RunKey, RunSource};
use vmate_domain::policy::settings_rows::{SettingChange, Settings, TunableKey};
use vmate_domain::policy::sync_health::{PauseReason, SyncHealth};
use vtop_analytics::outing::OutingStanding;

/// The queue's limits and priority weights, read from their tunables at each event
/// (Settings → Developer).
fn queue_config(now: &Settings) -> QueueConfig {
    QueueConfig {
        fetch_lanes: now.tunable(TunableKey::FetchLanes),
        lanes_min: now.tunable(TunableKey::FetchLanesMin),
        lanes_max: now.tunable(TunableKey::FetchLanesMax),
        queue_drop_ms: i64::from(now.tunable(TunableKey::QueueDrop)) * 1000,
        slow_fetch_ms: i64::from(now.tunable(TunableKey::SlowFetch)) * 1000,
        user_weight: i64::from(now.tunable(TunableKey::QueueUserWeight)),
        shown_weight: i64::from(now.tunable(TunableKey::QueueShownWeight)),
        screen_weight: i64::from(now.tunable(TunableKey::QueueScreenWeight)),
        sync_weight: i64::from(now.tunable(TunableKey::QueueSyncWeight)),
        sweep_weight: i64::from(now.tunable(TunableKey::QueueSweepWeight)),
        history_weight: i64::from(now.tunable(TunableKey::QueueHistoryWeight)),
        waiter_weight: i64::from(now.tunable(TunableKey::QueueWaiterWeight)),
        age_weight: i64::from(now.tunable(TunableKey::QueueAgeWeight)),
    }
}

/// `fetch.queue` lines through the app's log, as Kotlin's `SingleFlight` wrote them.
fn queue_log() -> QueueLog {
    Arc::new(|msg, flow, fields| {
        let fields: HashMap<String, String> = fields
            .iter()
            .map(|(key, value)| ((*key).to_owned(), value.clone()))
            .collect();
        crate::obs::log_event(
            "info".into(),
            "fetch.queue".into(),
            Some(flow.into()),
            msg.into(),
            fields,
        );
    })
}

/// The core's executor, fetch queue, retry cooldowns, activity tracker, freshness refreshes and
/// open-app sweep.
pub(crate) struct Schedule {
    pub(crate) runtime: Arc<Runtime>,
    pub(crate) flight: Flight,
    pub(crate) tries: Tries,
    pub(crate) activity: Activity,
    pub(crate) freshness: Freshness,
    pub(crate) sweep: Sweep,
    /// Page keys a watch fetched in this process ("this screen fetched this semester"), so
    /// opening the page again doesn't fetch again with Auto Refresh on.
    fetched: Mutex<HashSet<RunKey>>,
}

impl Schedule {
    /// On `runtime`; the tracker pushes to `push`.
    pub(crate) fn on(
        runtime: Arc<Runtime>,
        push: ActivityPush,
        settings: Arc<SettingsStore>,
    ) -> Self {
        Self::with_settings(runtime, push, Arc::new(move || settings.get()))
    }

    /// On `runtime` with a dynamic settings reader (used by [`Schedule::on`] and unit tests).
    pub(crate) fn with_settings(
        runtime: Arc<Runtime>,
        push: ActivityPush,
        settings: Arc<dyn Fn() -> Settings + Send + Sync>,
    ) -> Self {
        let config = Arc::new(move || queue_config(&settings()));
        Self {
            flight: Flight::new(runtime.clone(), config, queue_log()),
            tries: Tries::new(runtime.clock().clone()),
            activity: Activity::new(runtime.clock().clone(), push),
            freshness: Freshness,
            sweep: Sweep::default(),
            runtime,
            fetched: Mutex::default(),
        }
    }

    pub(crate) fn fetched(&self, key: &RunKey) -> bool {
        self.lock_fetched().contains(key)
    }

    pub(crate) fn mark_fetched(&self, key: &RunKey) {
        self.lock_fetched().insert(key.clone());
    }

    /// Sign-out or another account: every run goes, and what was fetched or tried is forgotten.
    pub(crate) fn cancel_all(&self) {
        self.sweep.cancel();
        self.tries.forget_all();
        self.flight.cancel_all();
        self.lock_fetched().clear();
    }

    fn lock_fetched(&self) -> std::sync::MutexGuard<'_, HashSet<RunKey>> {
        self.fetched.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Core {
    /// Cancels every queued and running fetch (Developer, the account teardown).
    pub fn cancel_fetches(&self, flow: String) {
        crate::span("cancel_fetches", &flow).in_scope(|| self.schedule.cancel_all());
    }
}

/// Narrow page cache, fetch and scheduling port for [`watch`], [`sweep`] and [`freshness`].
/// Implemented by [`Core`] in production and lightweight fakes in unit tests without needing
/// `Core`, `Store`, or `Edge`.
pub(crate) trait PageFetcher: Send + Sync {
    fn schedule(&self) -> &Schedule;
    fn settings(&self) -> Settings;
    fn selected_semester(&self) -> Option<String>;
    fn on_screen(&self) -> bool;
    fn resumed(&self) -> async_channel::Receiver<()>;
    fn mark_unattended(&self, flow: &str, on: bool);
    fn report_background_problem(&self, problem: Problem);

    fn otp_mark(&self) -> Option<u64> {
        Some(0)
    }

    fn skip_background(&self, _page: Option<&PageId>) -> bool {
        false
    }
    /// A remote kill-switch pauses automatic background fetching.
    fn background_sync_paused(&self) -> bool {
        false
    }

    fn otp_opened_since(&self, _mark: Option<u64>) -> bool {
        false
    }

    /// Cached summary (`updated_at` and item count) of `page` with `item`.
    fn cached_page(&self, page: &PageId, item: &str, flow: &str) -> Option<PageData>;

    /// Decoded cached payload of `page` with `item` for delta [`watch`] snapshots.
    fn cached_content(&self, _page: &PageId, _item: &str, _flow: &str) -> Option<PageContent> {
        None
    }

    /// Reads both the cached summary and decoded payload in a single pass.
    fn cached_page_with_content(
        &self,
        page: &PageId,
        item: &str,
        flow: &str,
    ) -> Option<(PageData, Option<PageContent>)> {
        let data = self.cached_page(page, item, flow)?;
        let content = self.cached_content(page, item, flow);
        Some((data, content))
    }

    /// Fetches and saves `page` with `item` in `flow`.
    fn fetch_page(
        self: Arc<Self>,
        page: PageId,
        item: &str,
        flow: String,
    ) -> BoxFuture<'static, Result<PageData, CoreError>>;

    /// Fetches and saves `page` with `item` in `flow`, returning both summary and decoded payload
    /// in a single pass when available.
    fn fetch_page_with_content(
        self: Arc<Self>,
        page: PageId,
        item: &str,
        flow: String,
    ) -> BoxFuture<'static, Result<(PageData, Option<PageContent>), CoreError>> {
        self.fetch_page(page, item, flow)
            .map(|res| res.map(|data| (data, None)))
            .boxed()
    }

    /// Cached `updated_at` (unix seconds) of the semester list.
    fn cached_semesters_at(&self, _flow: &str) -> Option<i64> {
        None
    }

    /// Fetches and saves the semester list in `flow`.
    fn fetch_semesters(
        self: Arc<Self>,
        _flow: String,
    ) -> BoxFuture<'static, Result<(), CoreError>> {
        futures::future::ready(Ok(())).boxed()
    }

    /// Course keys whose cached attendance history lags the summary.
    fn mismatched_attendance_details(&self, _flow: &str) -> Vec<String> {
        Vec::new()
    }

    /// Whether the cached exam schedule has any paper scheduled on `day` (IST epoch day).
    fn has_exam_on(&self, _flow: &str, _day: i32) -> bool {
        false
    }

    /// Cached `updated_at` (unix seconds) of `page` with `item`.
    fn cached_at(&self, page: &PageId, item: &str, flow: &str) -> Option<i64> {
        self.cached_page(page, item, flow)
            .map(|data| data.updated_at)
    }

    /// Typed fetch queue key for `page` and `item` under [`Self::selected_semester`].
    fn run_key(&self, page: PageId, item: &str) -> RunKey {
        RunKey::Page {
            page,
            item: item.to_owned(),
            semester: self.selected_semester(),
        }
    }
}

impl PageFetcher for Core {
    fn schedule(&self) -> &Schedule {
        &self.schedule
    }

    fn settings(&self) -> Settings {
        Core::settings(self)
    }

    fn selected_semester(&self) -> Option<String> {
        Core::selected_semester(self)
    }

    fn on_screen(&self) -> bool {
        self.events.on_screen()
    }

    fn resumed(&self) -> async_channel::Receiver<()> {
        self.events.resumed()
    }

    fn mark_unattended(&self, flow: &str, on: bool) {
        let mut consent = self.shared.consent();
        if on {
            consent.machine.mark_unattended(flow.to_owned());
        } else {
            consent.machine.unmark_unattended(flow);
        }
    }

    fn report_background_problem(&self, problem: Problem) {
        self.events.tell("background_problem", |listener| {
            listener.on_background_problem(problem);
        });
    }

    fn otp_mark(&self) -> Option<u64> {
        self.shared.otp.mark()
    }

    fn skip_background(&self, page: Option<&PageId>) -> bool {
        let name = page.map_or(vtop_client::spec::SEMESTERS.name, watch::spec_name);
        matches!(
            self.scope_mode(&vmate_domain::client_config::page_scope(name)),
            Some(
                vmate_domain::client_config::ScopeMode::BackgroundOff
                    | vmate_domain::client_config::ScopeMode::CacheOnly
            )
        )
    }
    fn background_sync_paused(&self) -> bool {
        use vmate_domain::client_config::{SCOPE_BACKGROUND_SYNC, ScopeMode};
        matches!(
            self.scope_mode(SCOPE_BACKGROUND_SYNC),
            Some(ScopeMode::Paused | ScopeMode::BackgroundOff | ScopeMode::CacheOnly)
        )
    }

    fn otp_opened_since(&self, mark: Option<u64>) -> bool {
        self.shared.otp.opened_since(mark)
    }

    fn cached_page(&self, page: &PageId, item: &str, flow: &str) -> Option<PageData> {
        watch::cached(page, self, flow, item)
    }

    fn cached_content(&self, page: &PageId, item: &str, flow: &str) -> Option<PageContent> {
        watch::cached_content(page, self, flow, item)
    }

    fn cached_page_with_content(
        &self,
        page: &PageId,
        item: &str,
        flow: &str,
    ) -> Option<(PageData, Option<PageContent>)> {
        watch::cached_with_content(page, self, flow, item)
            .map(|(data, content)| (data, Some(content)))
    }

    fn fetch_page(
        self: Arc<Self>,
        page: PageId,
        item: &str,
        flow: String,
    ) -> BoxFuture<'static, Result<PageData, CoreError>> {
        watch::fetch(page, self, flow, item.to_owned())
    }

    fn fetch_page_with_content(
        self: Arc<Self>,
        page: PageId,
        item: &str,
        flow: String,
    ) -> BoxFuture<'static, Result<(PageData, Option<PageContent>), CoreError>> {
        watch::fetch_with_content(page, self, flow, item.to_owned())
            .map(|res| res.map(|(data, content)| (data, Some(content))))
            .boxed()
    }

    fn cached_semesters_at(&self, flow: &str) -> Option<i64> {
        self.cached_semesters(flow.into())
            .map(|semesters| semesters.updated_at)
    }

    fn fetch_semesters(self: Arc<Self>, flow: String) -> BoxFuture<'static, Result<(), CoreError>> {
        async move { Core::fetch_semesters(&self, flow).await.map(drop) }.boxed()
    }

    fn mismatched_attendance_details(&self, flow: &str) -> Vec<String> {
        Core::mismatched_attendance_details(self, flow.to_owned())
    }

    fn has_exam_on(&self, flow: &str, day: i32) -> bool {
        self.cached_exams(flow.to_owned(), String::new())
            .is_some_and(|exams| {
                exams
                    .groups
                    .iter()
                    .any(|group| group.papers.iter().any(|paper| paper.day == Some(day)))
            })
    }
}

/// Student-facing lowercase label for activity rows (`"Refreshing class history"`).
pub(crate) fn page_label(page: &PageId) -> &'static str {
    match page {
        PageId::Script { .. } => "page",
        PageId::Attendance => "attendance",
        PageId::AttendanceDetail => "class history",
        PageId::Timetable => "timetable",
        PageId::Calendar => "calendar",
        PageId::Marks => "marks",
        PageId::Exams => "exams",
        PageId::Grades => "grades",
        PageId::GradeHistory => "grade history",
        PageId::Profile => "profile",
        PageId::Faculty => "faculty",
        PageId::GeneralOuting => "general outing",
        PageId::WeekendOuting => "weekend outing",
        PageId::VacationOuting => "vacation request",
        PageId::Biometric => "biometric",
        PageId::CoursePage => "course page",
        PageId::CoursePageCourse { .. } => "course",
    }
}

/// One page a run fetches: the semester list, or a page with its item (see [`PageId`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SyncPage {
    Semesters,
    Page(PageId, String),
}

impl SyncPage {
    fn of(page: PageId) -> Self {
        Self::Page(page, String::new())
    }

    /// One course's sections and lecture plan, matched to the timetable as Settings say.
    fn course_files(core: &Core, id: &str) -> Self {
        Self::Page(
            PageId::CoursePageCourse {
                course_id: id.to_owned(),
                class_id: None,
                insights: core.settings().calculated_insights,
            },
            String::new(),
        )
    }

    /// The name in logs (`biometric`).
    fn name(&self) -> &'static str {
        match self {
            Self::Semesters => "semesters",
            Self::Page(page, _) => page.sync_name(),
        }
    }

    /// Student-facing lowercase label for activity rows (`"Syncing general outing"`).
    fn label(&self) -> &'static str {
        match self {
            Self::Semesters => "semesters",
            Self::Page(PageId::CoursePageCourse { .. }, _) => "course files",
            Self::Page(page, _) => page_label(page),
        }
    }

    /// The id in `page` fields (`history.<key>`).
    fn id(&self) -> String {
        match self {
            Self::Page(PageId::AttendanceDetail | PageId::Biometric, item) => {
                format!("{}.{item}", self.name())
            }
            _ => self.name().into(),
        }
    }

    /// The typed queue key, matching [`watch`].
    pub(crate) fn key(&self, core: &Core) -> RunKey {
        match self {
            Self::Semesters => RunKey::Semesters {
                semester: core.selected_semester(),
            },
            Self::Page(page, item) => core.run_key(page.clone(), item.clone()),
        }
    }
}

/// What a run reads and fetches; the core's pages, or a test's.
pub(crate) trait SyncSource: Send + Sync {
    fn fetch(&self, flow: String, page: SyncPage) -> BoxFuture<'static, Result<(), CoreError>>;
    /// Reads the cached semester list into the choice; the pick.
    fn read_semesters(&self, flow: &str) -> Option<String>;
    /// Course keys whose history no longer matches the attendance summary.
    fn mismatched(&self, flow: &str) -> Vec<String>;
    /// Biometric days from `from` to `to` cached after they ended.
    fn complete_days(&self, flow: &str, from: i32, to: i32) -> HashSet<i32>;
    /// The course parts in the cached course page.
    fn course_ids(&self, flow: &str) -> Vec<String>;
    /// A trip ahead is pending in the cached outings.
    fn pending_outing(&self, flow: &str) -> bool;
    /// Per-kind pending outing flags `[general, weekend, vacation]`; defaults to `pending_outing`
    /// for fakes that don't distinguish outing kinds.
    fn pending_outings(&self, flow: &str) -> [bool; 3] {
        let any = self.pending_outing(flow);
        [any, any, any]
    }
    /// Cached `updated_at` (unix seconds) of `page`, when known on disk; None forces a fetch.
    fn cached_at(&self, _flow: &str, _page: &SyncPage) -> Option<i64> {
        None
    }
    /// Whether the cached exam schedule has any paper scheduled today or tomorrow (IST).
    fn exam_soon(&self, _flow: &str, _today: i32) -> bool {
        false
    }
    /// Drops the half-done sign-in waiting on a code nobody gives.
    fn cancel_otp(&self, flow: String) -> BoxFuture<'static, ()>;
    /// Gets the OTP mailed at `issued_at` (unix seconds; None when unknown) accepted for a
    /// `kind` run: true once VTOP took one, false to stop the run.
    fn otp(&self, flow: String, kind: SyncKind, issued_at: Option<u64>)
    -> BoxFuture<'static, bool>;
}

struct CoreSource(Arc<Core>);

impl SyncSource for CoreSource {
    fn fetch(&self, flow: String, page: SyncPage) -> BoxFuture<'static, Result<(), CoreError>> {
        let core = self.0.clone();
        match page {
            SyncPage::Semesters => {
                async move { core.fetch_semesters(flow).await.map(drop) }.boxed()
            }
            SyncPage::Page(page, item) => watch::fetch(page, core, flow, item)
                .map(|got| got.map(drop))
                .boxed(),
        }
    }

    fn read_semesters(&self, flow: &str) -> Option<String> {
        self.0.semester_read_cache(flow.into());
        self.0.selected_semester()
    }

    fn mismatched(&self, flow: &str) -> Vec<String> {
        self.0.mismatched_attendance_details(flow.into())
    }

    fn complete_days(&self, flow: &str, from: i32, to: i32) -> HashSet<i32> {
        self.0
            .cached_biometric_range(flow.into(), from, to)
            .into_iter()
            .filter(|day| day.complete)
            .map(|day| day.day)
            .collect()
    }

    fn course_ids(&self, flow: &str) -> Vec<String> {
        self.0
            .cached_course_page(flow.into())
            .map_or_default(|page| page.groups)
            .into_iter()
            .flat_map(|group| group.parts.into_iter().map(|part| part.id))
            .collect()
    }

    fn pending_outing(&self, flow: &str) -> bool {
        self.pending_outings(flow).into_iter().any(|p| p)
    }

    fn pending_outings(&self, flow: &str) -> [bool; 3] {
        let has_pending = |requests: Option<Vec<vtop_analytics::outing::OutingRequest>>| {
            requests
                .into_iter()
                .flatten()
                .any(|r| r.standing == OutingStanding::Pending && r.highlight.is_some())
        };
        [
            has_pending(
                self.0
                    .cached_general_outing(flow.into())
                    .map(|o| o.requests),
            ),
            has_pending(
                self.0
                    .cached_weekend_outing(flow.into())
                    .map(|o| o.requests),
            ),
            has_pending(
                self.0
                    .cached_vacation_outing(flow.into())
                    .map(|o| o.requests),
            ),
        ]
    }

    fn cached_at(&self, flow: &str, page: &SyncPage) -> Option<i64> {
        match page {
            SyncPage::Semesters => self
                .0
                .cached_semesters(flow.into())
                .map(|semesters| semesters.updated_at),
            SyncPage::Page(page, item) => {
                watch::cached(page, &self.0, flow, item).map(|data| data.updated_at)
            }
        }
    }

    fn exam_soon(&self, flow: &str, today: i32) -> bool {
        self.0
            .cached_exams(flow.into(), String::new())
            .is_some_and(|exams| {
                exams.groups.iter().any(|group| {
                    group
                        .papers
                        .iter()
                        .any(|paper| paper.day.is_some_and(|d| d >= today && d <= today + 1))
                })
            })
    }

    fn cancel_otp(&self, flow: String) -> BoxFuture<'static, ()> {
        let core = self.0.clone();
        async move {
            #[expect(
                clippy::let_underscore_must_use,
                reason = "nothing pending, or signed out meanwhile, is fine: the call logged it"
            )]
            let _ = core.cancel_otp(flow).await;
        }
        .boxed()
    }

    fn otp(
        &self,
        flow: String,
        kind: SyncKind,
        issued_at: Option<u64>,
    ) -> BoxFuture<'static, bool> {
        let core = self.0.clone();
        async move {
            match kind {
                // The fetches wait for the prompt themselves; one that still wanted the code
                // waits again (the prompt stayed open past their wait), or stops once closed.
                SyncKind::FetchAll => core.await_otp(flow).await.is_ok(),
                SyncKind::Background => {
                    let why = core.solve_otp(&flow, issued_at).await;
                    let solved = why.is_none();
                    core.sync_health_after_otp(flow, why);
                    solved
                }
            }
        }
        .boxed()
    }
}

/// The newest `n` of the 14 days to `today` not in `complete`, newest first; today always
/// counts.
pub(crate) fn biometric_days(today: i32, complete: &HashSet<i32>, n: usize) -> Vec<i32> {
    (today - 13..=today)
        .rev()
        .filter(|day| *day == today || !complete.contains(day))
        .take(n)
        .collect()
}

/// The id after `last` in `ids`, wrapping round; the first when `last` is gone.
pub(crate) fn next_after(ids: &[String], last: Option<&str>) -> Option<String> {
    if ids.is_empty() {
        return None;
    }
    let at = last
        .and_then(|last| ids.iter().position(|id| id == last))
        .map_or(0, |at| (at + 1) % ids.len());
    ids.get(at).cloned()
}

/// Why a run stopped before its end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stop {
    /// VTOP turned the password down: every other page would be too.
    Rejected,
    /// The OTP wasn't given.
    Otp,
    Cancelled,
}

/// The OTP rounds of one run: pages that run into it together share one ask.
#[derive(Default)]
struct OtpRounds {
    /// Codes accepted.
    rounds: u32,
    /// One wasn't given; the run stops.
    stopped: bool,
}

/// Progress counters shared with `RunKey::FetchAll` so sign-out cancellation reports what landed.
#[derive(Default)]
struct SyncCounts {
    fetched: AtomicU32,
    failed: AtomicU32,
}

/// One run's state.
struct Run {
    core: Arc<Core>,
    source: Arc<dyn SyncSource>,
    flow: String,
    label: &'static str,
    kind: SyncKind,
    page_timeout_ms: Option<u64>,
    counts: Arc<SyncCounts>,
    rounds: async_lock::Mutex<OtpRounds>,
}

/// How a queued page ended.
#[derive(Clone)]
enum Fetched {
    Ok,
    TimedOut,
}

impl Run {
    fn counts(&self) -> [(&'static str, String); 2] {
        [
            (
                "fetched",
                self.counts.fetched.load(Ordering::SeqCst).to_string(),
            ),
            (
                "failed",
                self.counts.failed.load(Ordering::SeqCst).to_string(),
            ),
        ]
    }

    /// `page` through the queue; one OTP round at most, after which it is fetched again.
    async fn page(&self, page: SyncPage) -> Result<(), Stop> {
        if self.kind == SyncKind::Background
            && self.core.skip_background(match &page {
                SyncPage::Semesters => None,
                SyncPage::Page(id, _) => Some(id),
            })
        {
            return Ok(());
        }
        for attempt in 0..2 {
            let round = self.rounds.lock().await.rounds;
            match self.queued(&page).await {
                Ok(Fetched::Ok) => {
                    self.counts.fetched.fetch_add(1, Ordering::SeqCst);
                    return Ok(());
                }
                Ok(Fetched::TimedOut) => {
                    self.counts.failed.fetch_add(1, Ordering::SeqCst);
                    self.record_biometric_retry(&page);
                    sync_log(
                        "warn",
                        "sync",
                        &self.flow,
                        "page timed out",
                        [("page", page.id())],
                    );
                    return Ok(());
                }
                Err(FlightError::Failed(CoreError::InvalidCredentials)) => {
                    return Err(Stop::Rejected);
                }
                Err(FlightError::Failed(CoreError::OtpRequired { issued_at, .. })) => {
                    if attempt > 0 {
                        return Err(Stop::Otp);
                    }
                    let mut rounds = self.rounds.lock().await;
                    if rounds.stopped {
                        return Err(Stop::Otp);
                    }
                    if rounds.rounds == round {
                        let solved = self.source.otp(self.flow.clone(), self.kind, issued_at);
                        if !solved.await {
                            rounds.stopped = true;
                            return Err(Stop::Otp);
                        }
                        rounds.rounds = rounds.rounds.saturating_add(1);
                    }
                }
                Err(FlightError::Cancelled) => return Err(Stop::Cancelled),
                Err(error) => {
                    self.counts.failed.fetch_add(1, Ordering::SeqCst);
                    self.record_biometric_retry(&page);
                    let kind = match &error {
                        FlightError::Failed(error) => error.kind(),
                        FlightError::Dropped => "Dropped",
                        FlightError::Cancelled => "Cancelled",
                    };
                    sync_log(
                        "warn",
                        "sync",
                        &self.flow,
                        &format!("page failed: {kind}"),
                        [("page", page.id())],
                    );
                    return Ok(());
                }
            }
        }
        Ok(())
    }

    /// One try of `page` once it has a lane, tracked as `<label> <page>`, within the page
    /// timeout.
    async fn queued(&self, page: &SyncPage) -> Result<Fetched, FlightError> {
        let core = self.core.clone();
        let source = self.source.clone();
        let page_owned = page.clone();
        let (flow, timeout) = (self.flow.clone(), self.page_timeout_ms);
        let label = format!("{} {}", self.label, page.label());
        let everything = self.kind == SyncKind::FetchAll;
        let fetch_all_status = everything.then(|| format!("Updating {}…", page.label()));
        let opts = RunOpts {
            source: RunSource::Sync,
            user: everything,
            has_cache: false,
            priority: None,
        };
        let timed_out = Arc::new(AtomicBool::new(false));
        let timed_out_run = timed_out.clone();
        let work = async move {
            if let Some(status) = fetch_all_status {
                core.events
                    .shell
                    .update(|view| view.fetch_all_status = Some(status));
            }
            core.schedule
                .activity
                .track(&label, &flow, async {
                    let fetch = source.fetch(flow.clone(), page_owned);
                    let Some(ms) = timeout else {
                        return fetch.await;
                    };
                    match core.schedule.runtime.timeout(ms, fetch).await {
                        Ok(fetched) => fetched,
                        Err(TimedOut) => {
                            let err = core
                                .vtop_error(crate::VtopError::VtopUnavailable(
                                    vmate_domain::policy::problem::VTOP_TIMEOUT_REASON.into(),
                                ))
                                .await;
                            if !matches!(err, CoreError::Offline) {
                                timed_out_run.store(true, Ordering::SeqCst);
                            }
                            Err(err)
                        }
                    }
                })
                .await
        };
        let key = page.key(&self.core);
        let run = self.core.schedule.flight.start(key, &self.flow, opts, work);
        let outcome = if run.joined
            && let Some(ms) = timeout
        {
            if run.started.await {
                match self.core.schedule.runtime.timeout(ms, run.result).await {
                    Ok(outcome) => outcome,
                    Err(TimedOut) => return Ok(Fetched::TimedOut),
                }
            } else {
                run.result.await
            }
        } else {
            run.result.await
        };
        match outcome {
            Ok(()) => Ok(Fetched::Ok),
            Err(FlightError::Failed(_)) if timed_out.load(Ordering::SeqCst) => {
                Ok(Fetched::TimedOut)
            }
            Err(error) => Err(error),
        }
    }

    /// Whether `page` is due for a background sync run at `now_s` given its minimum cadence
    /// `max_age_s` (in seconds). `FetchAll` always returns true.
    fn bg_due(&self, page: &SyncPage, now_s: i64, max_age_s: i64) -> bool {
        if self.kind == SyncKind::FetchAll {
            return true;
        }
        match self.source.cached_at(&self.flow, page) {
            None => true,
            Some(updated_at) => now_s.saturating_sub(updated_at) >= max_age_s,
        }
    }

    /// Every page in order; Err when the run stopped.
    async fn pages(&self) -> Result<(), Stop> {
        const HOUR: i64 = 3_600;
        const DAY: i64 = 86_400;
        let everything = self.kind == SyncKind::FetchAll;
        let settings = self.core.settings();
        let now_ms = self.core.schedule.runtime.clock().now_ms();
        let now_s = now_ms / 1000;
        let today = vtop_analytics::records::ist_day(now_ms);
        let muted = |kind| !everything && settings.notify_off.contains(&kind);
        let just_fetched_s = i64::from(settings.tunable(TunableKey::JustFetched)) * 60;
        // Attendance skips only if foreground already refreshed it recently (within max(1h, JustFetched)).
        let att_min_age_s = HOUR.max(just_fetched_s);

        // Semesters and attendance first: the pick and the histories to fetch come from them.
        if self.bg_due(&SyncPage::Semesters, now_s, 7 * DAY) {
            self.page(SyncPage::Semesters).await?;
        }
        let selected = self.source.read_semesters(&self.flow);
        if self.bg_due(&SyncPage::of(PageId::Attendance), now_s, att_min_age_s) {
            self.page(SyncPage::of(PageId::Attendance)).await?;
        }
        let flow = self.flow.as_str();
        let mut pages: Vec<SyncPage> = self
            .source
            .mismatched(flow)
            .into_iter()
            .map(|key| SyncPage::Page(PageId::AttendanceDetail, key))
            .collect();

        let cal_max_age_s = i64::from(settings.tunable(TunableKey::CalendarMaxAge)) * HOUR;
        let exam_max_age_s = if self.source.exam_soon(flow, today) {
            att_min_age_s
        } else {
            12 * HOUR
        };
        let scheduled: [(PageId, vtop_analytics::changes_diff::ChangeKind, i64); 4] = [
            (
                PageId::Timetable,
                vtop_analytics::changes_diff::ChangeKind::Timetable,
                DAY,
            ),
            (
                PageId::Marks,
                vtop_analytics::changes_diff::ChangeKind::Marks,
                6 * HOUR,
            ),
            (
                PageId::Exams,
                vtop_analytics::changes_diff::ChangeKind::Exams,
                exam_max_age_s,
            ),
            (
                PageId::Calendar,
                vtop_analytics::changes_diff::ChangeKind::Calendar,
                cal_max_age_s,
            ),
        ];
        for (page_id, kind, max_age_s) in scheduled {
            let sync_page = SyncPage::of(page_id);
            if !muted(kind) && self.bg_due(&sync_page, now_s, max_age_s) {
                pages.push(sync_page);
            }
        }
        if !muted(vtop_analytics::changes_diff::ChangeKind::Grades) {
            if let Some(semester) = selected {
                let grades = SyncPage::Page(PageId::Grades, semester);
                if self.bg_due(&grades, now_s, DAY) {
                    pages.push(grades);
                }
            }
            let history = SyncPage::of(PageId::GradeHistory);
            if self.bg_due(&history, now_s, 7 * DAY) {
                pages.push(history);
            }
        }
        // Recent biometric days not final yet, so campus times build up over the semester.
        // Today refreshes at most every 6h in background; older incomplete days once per 12h.
        let complete = self.source.complete_days(flow, today - 13, today);
        let days = settings.tunable(TunableKey::SyncBiometricDays);
        let days = biometric_days(today, &complete, usize::try_from(days).unwrap_or(0));
        for day in days {
            let bio_page = SyncPage::Page(PageId::Biometric, day.to_string());
            let max_age_s = if day == today { 6 * HOUR } else { 12 * HOUR };
            let in_cooldown = !everything
                && self
                    .core
                    .schedule
                    .tries
                    .is_recent(&bio_page.key(&self.core), BIOMETRIC_RETRY_MS);
            if !in_cooldown && self.bg_due(&bio_page, now_s, max_age_s) {
                pages.push(bio_page);
            }
        }
        if everything {
            pages.extend([PageId::Profile, PageId::CoursePage].map(SyncPage::of));
        } else if !muted(vtop_analytics::changes_diff::ChangeKind::Files)
            && let Some(id) = self.next_course()
        {
            // One course's lecture plan a run, in turn, so new files reach the inbox.
            let course = SyncPage::course_files(&self.core, &id);
            if self.bg_due(&course, now_s, 12 * HOUR) {
                pages.push(course);
            }
        }
        // Outings while a trip ahead is pending, fetching only the kind(s) with pending trips.
        if !muted(vtop_analytics::changes_diff::ChangeKind::Outing) {
            let pending = if everything {
                [true, true, true]
            } else {
                self.source.pending_outings(flow)
            };
            let kinds = [
                (pending[0], PageId::GeneralOuting, "general"),
                (pending[1], PageId::WeekendOuting, "weekend"),
                (pending[2], PageId::VacationOuting, "vacation"),
            ];
            for (due, page_id, item) in kinds {
                if due {
                    let outing = SyncPage::Page(page_id, item.into());
                    if self.bg_due(&outing, now_s, att_min_age_s) {
                        pages.push(outing);
                    }
                }
            }
        }
        // The rest at once; the lanes keep them in this order.
        futures::future::try_join_all(pages.into_iter().map(|page| self.page(page))).await?;
        Ok(())
    }

    /// The course part after the one checked last ([`vmate_domain::policy::settings_rows::Settings::sync_course`]).
    fn next_course(&self) -> Option<String> {
        let ids = self.source.course_ids(&self.flow);
        let last = self.core.settings().sync_course;
        let next = next_after(&ids, last.as_deref())?;
        self.core.settings.set(SettingChange::SyncCourse {
            value: Some(next.clone()),
        });
        Some(next)
    }

    /// Cools down a failing biometric day in background sync so consecutive retries don't hammer
    /// VTOP's biometric endpoint when it is slow or unreachable.
    fn record_biometric_retry(&self, page: &SyncPage) {
        if self.kind == SyncKind::Background
            && matches!(page, SyncPage::Page(PageId::Biometric, _))
            && let Some(guard) = self
                .core
                .schedule
                .tries
                .begin(page.key(&self.core), BIOMETRIC_RETRY_MS)
        {
            guard.keep();
        }
    }
}

/// Shows the shell a `FetchAll` run ended or was cancelled.
struct FetchAllEvent<'a>(&'a Core);

impl Drop for FetchAllEvent<'_> {
    fn drop(&mut self) {
        self.0.events.shell.update(|view| {
            view.fetch_all_running = false;
            view.fetch_all_status = None;
        });
    }
}

impl Core {
    /// [`Core::sync`] over `source`. Both [`SyncKind::FetchAll`] and [`SyncKind::Background`] run
    /// through [`Flight`] (`RunKey::FetchAll` / `RunKey::BackgroundSync`) so a second caller joins
    /// the running one instead of stacking duplicate VTOP fetches.
    pub(crate) async fn sync_with(
        self: Arc<Self>,
        flow: String,
        kind: SyncKind,
        page_timeout_ms: Option<u64>,
        source: Arc<dyn SyncSource>,
    ) -> SyncResult {
        if kind == SyncKind::Background && self.background_sync_paused() {
            sync_log("info", "sync", &flow, "skipped: background sync paused", []);
            return SyncResult {
                outcome: SyncOutcome::Done,
                fetched: 0,
                failed: 0,
            };
        }
        if kind == SyncKind::FetchAll {
            let core = self.clone();
            let flow_run = flow.clone();
            let opts = RunOpts {
                source: RunSource::Sync,
                user: true,
                has_cache: false,
                priority: None,
            };
            let run = self
                .schedule
                .flight
                .start(RunKey::FetchAll, &flow, opts, async move {
                    let counts = Arc::new(SyncCounts::default());
                    *core
                        .sync
                        .fetch_all_counts
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner) = counts.clone();
                    core.events.shell.update(|view| {
                        view.fetch_all_running = true;
                        view.fetch_all_status = Some("Starting…".into());
                    });
                    let _done = FetchAllEvent(&core);
                    Ok(core
                        .clone()
                        .run_sync_now(flow_run, kind, page_timeout_ms, source, counts)
                        .await)
                });
            return match run.result.await {
                Ok(result) => result,
                Err(FlightError::Cancelled | FlightError::Dropped) => {
                    let counts = self
                        .sync
                        .fetch_all_counts
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .clone();
                    SyncResult {
                        outcome: SyncOutcome::Cancelled,
                        fetched: counts.fetched.load(Ordering::SeqCst),
                        failed: counts.failed.load(Ordering::SeqCst),
                    }
                }
                Err(FlightError::Failed(_)) => SyncResult {
                    outcome: SyncOutcome::Failed,
                    fetched: 0,
                    failed: 0,
                },
            };
        }
        let core = self.clone();
        let flow_run = flow.clone();
        let opts = RunOpts {
            source: RunSource::Sync,
            user: false,
            has_cache: false,
            priority: None,
        };
        let run = self
            .schedule
            .flight
            .start(RunKey::BackgroundSync, &flow, opts, async move {
                Ok(core
                    .run_sync_now(
                        flow_run,
                        kind,
                        page_timeout_ms,
                        source,
                        Arc::new(SyncCounts::default()),
                    )
                    .await)
            });
        match run.result.await {
            Ok(result) => result,
            Err(FlightError::Cancelled | FlightError::Dropped) => SyncResult {
                outcome: SyncOutcome::Cancelled,
                fetched: 0,
                failed: 0,
            },
            Err(FlightError::Failed(_)) => SyncResult {
                outcome: SyncOutcome::Failed,
                fetched: 0,
                failed: 0,
            },
        }
    }

    async fn run_sync_now(
        self: Arc<Self>,
        flow: String,
        kind: SyncKind,
        page_timeout_ms: Option<u64>,
        source: Arc<dyn SyncSource>,
        counts: Arc<SyncCounts>,
    ) -> SyncResult {
        // Background runs never ask: consent uses the chosen route only with its "Don't ask
        // again" ticked, else Direct.
        let _unattended =
            (kind == SyncKind::Background).then(|| self.events.mark_unattended(flow.clone()));
        let run = Run {
            core: self.clone(),
            source,
            flow: flow.clone(),
            label: match kind {
                SyncKind::Background => "Syncing",
                SyncKind::FetchAll => "Updating",
            },
            kind,
            page_timeout_ms,
            counts,
            rounds: async_lock::Mutex::default(),
        };
        let outcome = match run.pages().await {
            Ok(()) => {
                sync_log("info", "sync", &flow, "done", run.counts());
                SyncOutcome::Done
            }
            Err(Stop::Rejected) => {
                sync_log(
                    "info",
                    "sync",
                    &flow,
                    "stopped: password rejected",
                    run.counts(),
                );
                SyncOutcome::Rejected
            }
            Err(Stop::Otp) => {
                run.source.cancel_otp(flow.clone()).await;
                sync_log("info", "sync", &flow, "stopped at the otp", run.counts());
                SyncOutcome::StoppedAtOtp
            }
            Err(Stop::Cancelled) => {
                sync_log("info", "sync", &flow, "cancelled", run.counts());
                SyncOutcome::Cancelled
            }
        };
        let fetched = run.counts.fetched.load(Ordering::SeqCst);
        if kind == SyncKind::Background {
            match outcome {
                SyncOutcome::Rejected => {
                    self.change_sync_health(&flow, |_| SyncHealth::Paused {
                        reason: PauseReason::PasswordRejected,
                    });
                }
                // A run that fetched nothing (offline, VTOP down) says nothing about auto-fill.
                SyncOutcome::Done if fetched > 0 => {
                    self.change_sync_health(&flow, |_| SyncHealth::OK);
                }
                _ => {}
            }
        }
        SyncResult {
            outcome,
            fetched,
            failed: run.counts.failed.load(Ordering::SeqCst),
        }
    }
}

/// A course is tried at most once in this long per semester.
const HISTORY_RETRY_MS: i64 = 15 * 60_000;

/// A failing biometric day in background sync is retried at most once in this long.
const BIOMETRIC_RETRY_MS: i64 = 15 * 60_000;

/// Sync state on the core: the semester choice, the health lock and active `FetchAll` counters.
#[derive(Default)]
pub(crate) struct SyncState {
    pub(crate) choice: crate::semester_choice::Choice,
    pub(crate) health: Mutex<()>,
    fetch_all_counts: Mutex<Arc<SyncCounts>>,
}

/// Fetches class histories of `keys` over `fetcher`, each course queued through [`Flight`] and
/// gated per semester by [`Tries`].
pub(crate) async fn histories_refresh_on(
    fetcher: &Arc<dyn PageFetcher>,
    flow: String,
    src: String,
    semester: Option<String>,
    keys: Vec<String>,
) -> Vec<String> {
    let try_key = |key: &str| {
        semester.as_ref().map(|sem| RunKey::Page {
            page: PageId::AttendanceDetail,
            item: key.to_owned(),
            semester: Some(sem.clone()),
        })
    };
    let schedule = fetcher.schedule();
    let due: Vec<String> = keys
        .into_iter()
        .filter(|key| {
            let flight_key = fetcher.run_key(PageId::AttendanceDetail, key);
            if schedule.flight.is_running(&flight_key) {
                return true;
            }
            try_key(key).is_none_or(|tk| !schedule.tries.is_recent(&tk, HISTORY_RETRY_MS))
        })
        .collect();
    if due.is_empty() {
        return Vec::new();
    }
    let ui = format!("ui.{src}");
    sync_log(
        "info",
        &ui,
        &flow,
        "histories to fetch",
        [("courses", due.len().to_string())],
    );
    let count = due.len().to_string();
    let mut arrived = Vec::new();
    for key in due {
        let flight_key = fetcher.run_key(PageId::AttendanceDetail, &key);
        let try_guard = if schedule.flight.is_running(&flight_key) {
            None
        } else if let Some(tk) = try_key(&key) {
            let Some(guard) = schedule.tries.begin(tk, HISTORY_RETRY_MS) else {
                continue;
            };
            Some(guard)
        } else {
            None
        };
        let opts = RunOpts {
            source: RunSource::History,
            user: false,
            has_cache: false,
            priority: None,
        };
        let fetcher_run = fetcher.clone();
        let flow_run = flow.clone();
        let key_run = key.clone();
        let run = schedule.flight.start(flight_key, &flow, opts, async move {
            fetcher_run
                .schedule()
                .activity
                .track("Refreshing class history", &flow_run, async {
                    fetcher_run
                        .clone()
                        .fetch_page(PageId::AttendanceDetail, &key_run, flow_run.clone())
                        .await
                        .map(drop)
                })
                .await
        });
        match run.result.await {
            Ok(()) => {
                if let Some(guard) = try_guard {
                    guard.keep();
                }
                arrived.push(key);
            }
            Err(FlightError::Failed(error)) => {
                if let Some(guard) = try_guard {
                    guard.keep();
                }
                sync_log(
                    "warn",
                    &ui,
                    &flow,
                    "history not fetched",
                    [("course", key), ("error", error.kind().into())],
                );
            }
            Err(FlightError::Dropped) => {}
            Err(FlightError::Cancelled) => break,
        }
    }
    sync_log(
        "info",
        &ui,
        &flow,
        "histories fetched",
        [("fetched", arrived.len().to_string()), ("due", count)],
    );
    arrived
}

impl Core {
    /// Fetches VTOP's pages in `flow`: semesters and attendance first, then the rest through
    /// the queue. Each page gets `page_timeout_ms` once it has a lane (None: the transports'
    /// own timeouts). A background run is unattended and fills in the OTP by itself; Fetch all
    /// waits for the prompt.
    pub async fn sync(
        self: Arc<Self>,
        flow: String,
        kind: SyncKind,
        page_timeout_ms: Option<u64>,
    ) -> SyncResult {
        let source = Arc::new(CoreSource(self.clone()));
        self.sync_with(flow, kind, page_timeout_ms, source).await
    }

    /// Fetches the class histories of `keys` in `flow` (`<src>.histories`, log src `ui.<src>`);
    /// with `semester`, each course at most once per 15 minutes in it. The keys that arrived.
    pub async fn histories_refresh(
        self: Arc<Self>,
        flow: String,
        src: String,
        semester: Option<String>,
        keys: Vec<String>,
    ) -> Vec<String> {
        let fetcher: Arc<dyn PageFetcher> = self;
        histories_refresh_on(&fetcher, flow, src, semester, keys).await
    }
}

/// A line through the app's log, as Kotlin's `Log` wrote it.
fn sync_log<const N: usize>(
    level: &str,
    src: &str,
    flow: &str,
    msg: &str,
    fields: [(&str, String); N],
) {
    let fields: HashMap<String, String> = fields
        .into_iter()
        .map(|(key, value)| (key.to_owned(), value))
        .collect();
    crate::obs::log_event(
        level.into(),
        src.into(),
        Some(flow.into()),
        msg.into(),
        fields,
    );
}

#[cfg(test)]
mod tests;
