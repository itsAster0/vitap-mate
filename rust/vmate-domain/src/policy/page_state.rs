//! A watched page's identity and status, with no I/O: ports of Kotlin's `PageEvent.next`,
//! `PageActivity` and `refreshTrigger`.

use super::problem::Problem;
use vtop_analytics::biometric::BiometricDay;
use vtop_analytics::calendar::AcademicCalendar;
use vtop_analytics::course_page::{CoursePage, CourseView};
use vtop_analytics::exams::Exams;
use vtop_analytics::faculty::FacultyDirectory;
use vtop_analytics::grades_plan::{GradeHistory, Grades};
use vtop_analytics::marks::Marks;
use vtop_analytics::outing::{GeneralOuting, WeekendOuting};
use vtop_analytics::profile::Profile;
use vtop_analytics::records::{Attendance, AttendanceDetail, Timetable};

/// Every page a screen watches. [`PageId::name`] gives its id in logs, flows and queue keys.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum PageId {
    Attendance,
    /// `item`: the course key.
    AttendanceDetail,
    Timetable,
    /// `item`: the semester id, empty for the selected one (also for marks and exams).
    Calendar,
    Marks,
    Exams,
    /// `item`: the semester id.
    Grades,
    GradeHistory,
    Profile,
    Faculty,
    GeneralOuting,
    WeekendOuting,
    VacationOuting,
    /// `item`: the day (IST epoch day).
    Biometric,
    CoursePage,
    Script {
        name: String,
        semester: Option<String>,
        args: Vec<crate::ui_ir::Kv>,
    },
    /// One course part's sections and lecture plan (`class_id`: picked section, `insights`: match
    /// the student's timetable when `true`).
    CoursePageCourse {
        course_id: String,
        class_id: Option<String>,
        insights: bool,
    },
}

impl PageId {
    /// Name used in logs, flows and queue keys (`attendance_detail`).
    pub fn name(&self) -> &str {
        match self {
            Self::Script { name, .. } => name,
            Self::Attendance => "attendance",
            Self::AttendanceDetail => "attendance_detail",
            Self::Timetable => "timetable",
            Self::Calendar => "calendar",
            Self::Marks => "marks",
            Self::Exams => "exams",
            Self::Grades => "grades",
            Self::GradeHistory => "grade_history",
            Self::Profile => "profile",
            Self::Faculty => "faculty",
            Self::GeneralOuting | Self::WeekendOuting | Self::VacationOuting => "outing",
            Self::Biometric => "biometric",
            Self::CoursePage => "coursepage",
            Self::CoursePageCourse { .. } => "coursepage_course",
        }
    }

    /// Name used in sync labels and `page` log fields (`history`).
    pub const fn sync_name(&self) -> &'static str {
        match self {
            Self::Attendance => "attendance",
            Self::Script { .. } => "script",
            Self::AttendanceDetail => "history",
            Self::Timetable => "timetable",
            Self::Calendar => "calendar",
            Self::Marks => "marks",
            Self::Exams => "exams",
            Self::Grades => "grades",
            Self::GradeHistory => "grade_history",
            Self::Profile => "profile",
            Self::Faculty => "faculty",
            Self::GeneralOuting => "general_outing",
            Self::WeekendOuting => "weekend_outing",
            Self::VacationOuting => "vacation_outing",
            Self::Biometric => "biometric",
            Self::CoursePage => "course_page",
            Self::CoursePageCourse { .. } => "course_files",
        }
    }

    /// Clean student-facing label for this page.
    pub const fn display_name(&self) -> &'static str {
        match self {
            Self::Script { .. } => "Page",
            Self::Attendance => "Attendance",
            Self::AttendanceDetail => "Class history",
            Self::Timetable => "Timetable",
            Self::Calendar => "Calendar",
            Self::Marks => "Marks",
            Self::Exams => "Exams",
            Self::Grades => "Grades",
            Self::GradeHistory => "Grade history",
            Self::Profile => "Profile",
            Self::Faculty => "Faculty",
            Self::GeneralOuting => "General outing",
            Self::WeekendOuting => "Weekend outing",
            Self::VacationOuting => "Vacation request",
            Self::Biometric => "Biometric",
            Self::CoursePage => "Course page",
            Self::CoursePageCourse { .. } => "Course",
        }
    }
}

/// `page`'s id: `attendance`, `attendance_detail`, ...
#[cfg_attr(feature = "ffi", boltffi::export)]
pub fn page_id_name(page: PageId) -> String {
    page.name().into()
}

/// What a screen shows of a page (the data itself is read by the screen when `updated_at`
/// changes). `count` and `flow` are for logs and the state dump: how many rows, and the flow
/// the data came in.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum PageStatus {
    /// Nothing to show yet (no cache; the first fetch runs). `waiting`: the fetch is queued
    /// behind other pages ("Waiting for Attendance to finish"), set after a moment.
    Loading { waiting: Option<String> },
    /// Cached or fresh data from `updated_at` (unix seconds), and what its refresh is doing.
    Ready {
        updated_at: i64,
        count: Option<i32>,
        flow: String,
        activity: PageActivity,
    },
    /// Nothing cached and the fetch failed.
    Failed { problem: Problem },
}

/// Decoded payload of a watched VTOP page, matching every variant of [`PageId`].
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum PageContent {
    Attendance { data: Attendance },
    AttendanceDetail { data: AttendanceDetail },
    Timetable { data: Timetable },
    Calendar { data: AcademicCalendar },
    Marks { data: Marks },
    Exams { data: Exams },
    Grades { data: Grades },
    GradeHistory { data: GradeHistory },
    Profile { data: Profile },
    Faculty { data: FacultyDirectory },
    GeneralOuting { data: GeneralOuting },
    WeekendOuting { data: WeekendOuting },
    VacationOuting { data: GeneralOuting },
    Biometric { data: BiometricDay },
    CoursePage { data: CoursePage },
    CourseView { data: CourseView },
    Script { json: String },
}

/// One update pushed by a page watch: always the latest [`PageStatus`], with [`PageContent`] only
/// on the initial cached push or when the cached `(semester, updated_at)` changed.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct PageSnapshot {
    pub status: PageStatus,
    pub content: Option<PageContent>,
}

/// What a ready page's refresh is doing.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum PageActivity {
    Idle,
    /// A fetch runs; `waiting` as in [`PageStatus::Loading`] while it is queued.
    Refreshing {
        waiting: Option<String>,
    },
    /// The last refresh failed with `problem`; the data was kept.
    Stale {
        problem: Problem,
    },
}

impl PageActivity {
    /// After a fetch that ended without an answer (cancelled, or dropped from the queue).
    pub fn settled(self) -> Self {
        match self {
            Self::Refreshing { .. } => Self::Idle,
            other => other,
        }
    }

    /// `text` as the refresh's `waiting`; only a running fetch waits.
    pub fn waiting(self, text: Option<String>) -> Self {
        match self {
            Self::Refreshing { .. } => Self::Refreshing { waiting: text },
            other => other,
        }
    }
}

/// A page read or fetched: when, and how many rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageData {
    pub updated_at: i64,
    pub count: Option<i32>,
}

/// What happens to a watched page; [`next`] is the status after each.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PageEvent {
    /// The saved copy, read before any fetch of the watch starts, in `flow`.
    CacheLoaded {
        data: PageData,
        flow: String,
    },
    /// A re-read of the saved copy (e.g. a background fetch landed newer data), in `flow`.
    CacheReloaded {
        data: PageData,
        flow: String,
    },
    FetchStarted,
    /// The fetch waits for a lane behind `text`, or no longer (None).
    WaitingChanged(Option<String>),
    FetchSucceeded {
        data: PageData,
        flow: String,
    },
    FetchFailed(Problem),
    /// Waited off screen too long and never ran, in `flow`.
    FetchDropped {
        flow: String,
    },
    /// Cancelled before it answered (sign-out, an account switch), in `flow`.
    FetchCancelled {
        flow: String,
    },
}

fn ready(data: PageData, flow: String, activity: PageActivity) -> PageStatus {
    PageStatus::Ready {
        updated_at: data.updated_at,
        count: data.count,
        flow,
        activity,
    }
}

/// The status after `event`. A loading page always has its cache read or a fetch going, so a
/// fetch that ends without an answer and nothing to show fails rather than spinning on. Fresh
/// data always wins; the cache only fills a page that has none.
pub fn next(status: PageStatus, event: PageEvent) -> PageStatus {
    use PageStatus as S;
    match (status, event) {
        (S::Loading { .. }, PageEvent::CacheLoaded { data, flow }) => {
            ready(data, flow, PageActivity::Idle)
        }
        (S::Failed { problem }, PageEvent::CacheLoaded { data, flow }) => {
            ready(data, flow, PageActivity::Stale { problem })
        }
        (ready @ S::Ready { .. }, PageEvent::CacheLoaded { .. }) => ready,
        (S::Loading { .. } | S::Failed { .. }, PageEvent::CacheReloaded { data, flow }) => {
            ready(data, flow, PageActivity::Idle)
        }
        (
            S::Ready {
                updated_at,
                count,
                flow: current_flow,
                activity,
            },
            PageEvent::CacheReloaded { data, flow },
        ) => {
            if data.updated_at > updated_at {
                let activity = match activity {
                    PageActivity::Refreshing { waiting } => PageActivity::Refreshing { waiting },
                    PageActivity::Idle | PageActivity::Stale { .. } => PageActivity::Idle,
                };
                ready(data, flow, activity)
            } else {
                S::Ready {
                    updated_at,
                    count,
                    flow: current_flow,
                    activity,
                }
            }
        }
        (
            S::Ready {
                updated_at,
                count,
                flow,
                ..
            },
            PageEvent::FetchStarted,
        ) => S::Ready {
            updated_at,
            count,
            flow,
            activity: PageActivity::Refreshing { waiting: None },
        },
        (_, PageEvent::FetchStarted) => S::Loading { waiting: None },
        (S::Loading { .. }, PageEvent::WaitingChanged(waiting)) => S::Loading { waiting },
        (
            S::Ready {
                updated_at,
                count,
                flow,
                activity,
            },
            PageEvent::WaitingChanged(text),
        ) => S::Ready {
            updated_at,
            count,
            flow,
            activity: activity.waiting(text),
        },
        (failed @ S::Failed { .. }, PageEvent::WaitingChanged(_)) => failed,
        (_, PageEvent::FetchSucceeded { data, flow }) => ready(data, flow, PageActivity::Idle),
        (
            S::Ready {
                updated_at,
                count,
                flow,
                ..
            },
            PageEvent::FetchFailed(problem),
        ) => S::Ready {
            updated_at,
            count,
            flow,
            activity: PageActivity::Stale { problem },
        },
        (_, PageEvent::FetchFailed(problem)) => S::Failed { problem },
        (status, PageEvent::FetchDropped { flow } | PageEvent::FetchCancelled { flow }) => {
            settled(status, &flow)
        }
    }
}

/// A fetch ended without an answer: a ready page keeps its data, one with nothing shows "Not
/// Loaded" (not the student's doing, so no toast by default).
fn settled(status: PageStatus, flow: &str) -> PageStatus {
    match status {
        PageStatus::Ready {
            updated_at,
            count,
            flow,
            activity,
        } => PageStatus::Ready {
            updated_at,
            count,
            flow,
            activity: activity.settled(),
        },
        PageStatus::Loading { .. } => PageStatus::Failed {
            problem: Problem::not_loaded(flow),
        },
        failed @ PageStatus::Failed { .. } => failed,
    }
}

/// What wakes a watch's refresh: the screen opened, or the app came back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wake {
    Open,
    Resume,
}

/// What a wake decides from. `ready`: something is shown; `running`: its fetch still runs (the
/// screen left mid-fetch); `fetched`: a watch fetched the selected semester already; `stale`:
/// older than `PageMaxAge`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Seen {
    pub ready: bool,
    pub running: bool,
    pub auto_refresh: bool,
    pub fetched: bool,
    pub stale: bool,
}

impl Default for Seen {
    fn default() -> Self {
        Self {
            ready: true,
            running: false,
            auto_refresh: true,
            fetched: true,
            stale: false,
        }
    }
}

/// Why a watch fetches on `wake`, or None for no fetch.
pub fn refresh_trigger(wake: Wake, seen: Seen) -> Option<&'static str> {
    match wake {
        Wake::Resume => (seen.auto_refresh && seen.stale).then_some("resume"),
        // Nothing to show: always fetch.
        Wake::Open if !seen.ready => Some("open"),
        // Join it (no request) to show its result.
        Wake::Open if seen.running => Some("rejoin"),
        Wake::Open if !seen.auto_refresh => None,
        Wake::Open if !seen.fetched => Some("open"),
        Wake::Open if seen.stale => Some("stale"),
        Wake::Open => None,
    }
}

fn page_display_name(id: &str) -> String {
    let known = match id {
        "attendance" => PageId::Attendance.display_name(),
        "attendance_detail" | "history" => PageId::AttendanceDetail.display_name(),
        "timetable" => PageId::Timetable.display_name(),
        "calendar" => PageId::Calendar.display_name(),
        "marks" => PageId::Marks.display_name(),
        "exams" => PageId::Exams.display_name(),
        "grades" => PageId::Grades.display_name(),
        "grade_history" => PageId::GradeHistory.display_name(),
        "grade_details" => "Grade details",
        "profile" => PageId::Profile.display_name(),
        "faculty" => PageId::Faculty.display_name(),
        "outing" => "Outings",
        "general_outing" => PageId::GeneralOuting.display_name(),
        "weekend_outing" => PageId::WeekendOuting.display_name(),
        "vacation_outing" => PageId::VacationOuting.display_name(),
        "biometric" | "biometric_range" => PageId::Biometric.display_name(),
        "coursepage" | "course_page" => PageId::CoursePage.display_name(),
        "coursepage_course" | "course_view" => "Course",
        "course_files" => "Course files",
        "semesters" => "Semesters",
        _ => {
            let name = id.replace('_', " ");
            let mut chars = name.chars();
            return chars
                .next()
                .map_or_default(|first| first.to_uppercase().chain(chars).collect());
        }
    };
    known.into()
}

/// "Waiting for Attendance to finish" behind the page ids holding the lanes; None with none.
pub fn waiting_for(pages: &[String]) -> Option<String> {
    match pages {
        [] => None,
        [page] => Some(format!("Waiting for {} to finish", page_display_name(page))),
        _ => Some("Waiting for other pages to finish".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::policy::problem::ProblemKind;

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
        let got = after(loading(), [PageEvent::FetchStarted, fresh(20)]);
        assert_eq!(next(got.clone(), cache(10)), got);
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
        let busy = ready(10, refreshing(Some("Waiting")));
        assert_eq!(
            next(busy.clone(), cancelled.clone()),
            ready(10, PageActivity::Idle)
        );
        assert_eq!(next(busy, dropped), ready(10, PageActivity::Idle));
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
            waiting_for(&["attendance_detail".into()]).as_deref(),
            Some("Waiting for Class history to finish")
        );
        assert_eq!(
            waiting_for(&["coursepage_course".into()]).as_deref(),
            Some("Waiting for Course to finish")
        );
        assert_eq!(
            waiting_for(&["coursepage".into()]).as_deref(),
            Some("Waiting for Course page to finish")
        );
        assert_eq!(
            waiting_for(&["marks".into(), "exams".into()]).as_deref(),
            Some("Waiting for other pages to finish")
        );
    }

    #[test]
    fn refresh_trigger_rules() {
        assert_eq!(
            refresh_trigger(
                Wake::Open,
                Seen {
                    ready: false,
                    running: true,
                    auto_refresh: false,
                    ..Seen::default()
                }
            ),
            Some("open")
        );
        assert_eq!(
            refresh_trigger(
                Wake::Open,
                Seen {
                    running: true,
                    auto_refresh: false,
                    stale: true,
                    ..Seen::default()
                }
            ),
            Some("rejoin")
        );
        assert_eq!(
            refresh_trigger(
                Wake::Open,
                Seen {
                    auto_refresh: false,
                    fetched: false,
                    stale: true,
                    ..Seen::default()
                }
            ),
            None
        );
        assert_eq!(
            refresh_trigger(
                Wake::Open,
                Seen {
                    fetched: false,
                    stale: true,
                    ..Seen::default()
                }
            ),
            Some("open")
        );
        let old = Seen {
            stale: true,
            ..Seen::default()
        };
        assert_eq!(refresh_trigger(Wake::Open, old), Some("stale"));
        assert_eq!(refresh_trigger(Wake::Open, Seen::default()), None);
        assert_eq!(refresh_trigger(Wake::Resume, old), Some("resume"));
        assert_eq!(refresh_trigger(Wake::Resume, Seen::default()), None);
        assert_eq!(
            refresh_trigger(
                Wake::Resume,
                Seen {
                    auto_refresh: false,
                    ..old
                }
            ),
            None
        );
    }
}
