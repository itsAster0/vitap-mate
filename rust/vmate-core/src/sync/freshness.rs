//! Academic calendar and exam-day freshness refreshes: ports of Kotlin's `CalendarRefresh` and
//! `ExamDayRefresh`.
//!
//! - [`Freshness::calendar_if_old`]: fetches the academic calendar again when none is saved or the
//!   saved one is older than `CalendarMaxAge` (catches holidays announced mid-semester). With Auto
//!   Refresh off only a missing calendar is fetched, unless `anyway` (after an attendance refresh
//!   or during the open-app sweep).
//! - [`Freshness::exams_if_exam_today`]: fetches the exam schedule again on a day with one of the
//!   student's papers, so a moved venue, seat or time shows. Only with Auto Refresh on and a saved
//!   schedule.
//!
//! Each serialises its own fetches and tries at most once per semester in [`RETRY_MS`]; cancelling
//! a running fetch forgets its try so the next open tries again.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use super::PageFetcher;
use super::flight::RunOpts;
use crate::Core;
use vmate_domain::policy::page_state::PageId;
use vmate_domain::policy::problem::CoreError;
use vmate_domain::policy::problem::Problem;
use vmate_domain::policy::queue::RunKey;
use vmate_domain::policy::queue::RunSource;
use vmate_domain::policy::settings_rows::TunableKey;

/// One fetch at a time, at most one try per semester in this long (offline, VTOP down).
pub(crate) const RETRY_MS: i64 = 15 * 60_000;

/// Short 8-hex flow id, matching Kotlin's `flow()`.
pub(crate) fn flow_id() -> String {
    use std::hash::{BuildHasher, Hasher};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
    hasher.write_u64(NEXT.fetch_add(1, Ordering::Relaxed));
    format!("{:08x}", hasher.finish() as u32)
}

/// Writes one structured log line into the app's log pipeline.
pub(crate) fn log(level: &str, src: &str, flow: &str, msg: &str, fields: Vec<(&str, String)>) {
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

/// Reports a failure of automatic work (calendar refresh, exam-day refresh, open-app sweep) through
/// [`crate::AppEvents::on_background_problem`], only when [`Problem::toasts`] allows it.
pub(crate) fn report_background_problem(fetcher: &dyn PageFetcher, error: &CoreError, flow: &str) {
    let problem = Problem {
        user_initiated: false,
        ..Problem::of(error, flow, false)
    };
    if problem.toasts(fetcher.settings().show_background_errors) {
        fetcher.report_background_problem(problem);
    }
}

/// One Rust-initiated flow (`<src>.calendar`, `<src>.exams`, `sync.stale`): logs `start`, `done`,
/// or `cancelled` (on drop) as Kotlin's `flow()` does, and marks unattended flows via
/// [`PageFetcher::mark_unattended`] until it ends or is dropped.
pub(crate) struct FlowRun<'a> {
    fetcher: &'a dyn PageFetcher,
    name: String,
    id: String,
    started_ms: i64,
    unattended: bool,
    armed: bool,
}

impl<'a> FlowRun<'a> {
    pub(crate) fn start_with_id(
        fetcher: &'a dyn PageFetcher,
        name: impl Into<String>,
        id: String,
        unattended: bool,
    ) -> Self {
        let name = name.into();
        let started_ms = fetcher.schedule().runtime.clock().now_ms();
        if unattended {
            fetcher.mark_unattended(&id, true);
        }
        log(
            "info",
            "flow",
            &id,
            &format!("{name} start"),
            vec![("step", name.clone()), ("ev", "start".into())],
        );
        Self {
            fetcher,
            name,
            id,
            started_ms,
            unattended,
            armed: true,
        }
    }

    pub(crate) fn id(&self) -> &str {
        &self.id
    }

    pub(crate) fn done(mut self) {
        self.armed = false;
        if self.unattended {
            self.fetcher.mark_unattended(&self.id, false);
        }
        let ms = (self.fetcher.schedule().runtime.clock().now_ms() - self.started_ms).to_string();
        log(
            "info",
            "flow",
            &self.id,
            &format!("{} done", self.name),
            vec![
                ("step", self.name.clone()),
                ("ev", "done".into()),
                ("ms", ms),
                ("outcome", "ok".into()),
            ],
        );
    }
}

impl Drop for FlowRun<'_> {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        if self.unattended {
            self.fetcher.mark_unattended(&self.id, false);
        }
        let ms = (self.fetcher.schedule().runtime.clock().now_ms() - self.started_ms).to_string();
        log(
            "info",
            "flow",
            &self.id,
            &format!("{} cancelled", self.name),
            vec![
                ("step", self.name.clone()),
                ("ev", "cancelled".into()),
                ("ms", ms),
                ("outcome", "cancelled".into()),
            ],
        );
    }
}

/// Calendar and exam-day freshness refreshes; joins concurrent runs on [`super::Flight`] and
/// gates retries with [`super::Tries`].
#[derive(Default)]
pub(crate) struct Freshness;

impl Freshness {
    /// Fetches `semester`'s calendar if missing or older than `CalendarMaxAge`, in flow
    /// `<src>.calendar` (log src `ui.<src>`); returns true when a fresh one arrived. With Auto
    /// Refresh off only a missing calendar is fetched, unless `anyway`.
    pub(crate) async fn calendar_if_old(
        &self,
        fetcher: &Arc<dyn PageFetcher>,
        semester: &str,
        src: &str,
        anyway: bool,
    ) -> bool {
        let key = RunKey::Calendar {
            semester: semester.to_owned(),
        };
        let schedule = fetcher.schedule();
        let now_ms = schedule.runtime.clock().now_ms();
        let settings = fetcher.settings();
        let max_age_s = i64::from(settings.tunable(TunableKey::CalendarMaxAge)) * 3600;
        let age = fetcher
            .cached_at(&PageId::Calendar, "", "")
            .map(|updated_at| now_ms / 1000 - updated_at);
        if !schedule.flight.is_running(&key) {
            if let Some(age) = age
                && (age < max_age_s || !(anyway || settings.auto_refresh))
            {
                return false;
            }
            if schedule.tries.is_recent(&key, RETRY_MS) {
                return false;
            }
        }
        let id = flow_id();
        let opts = RunOpts {
            source: if src == "sync" {
                RunSource::Sync
            } else {
                RunSource::Screen
            },
            user: false,
            has_cache: age.is_some(),
            priority: None,
        };
        let fetcher_run = fetcher.clone();
        let src_owned = src.to_owned();
        let key_run = key.clone();
        let id_run = id.clone();
        let run = schedule.flight.start(key, &id, opts, async move {
            let flow = FlowRun::start_with_id(
                fetcher_run.as_ref(),
                format!("{src_owned}.calendar"),
                id_run,
                src_owned == "sync",
            );
            let id = flow.id().to_owned();
            let schedule = fetcher_run.schedule();
            let now_ms = schedule.runtime.clock().now_ms();
            let age = fetcher_run
                .cached_at(&PageId::Calendar, "", &id)
                .map(|updated_at| now_ms / 1000 - updated_at);
            let settings = fetcher_run.settings();
            let max_age_s = i64::from(settings.tunable(TunableKey::CalendarMaxAge)) * 3600;
            if let Some(age) = age
                && (age < max_age_s || !(anyway || settings.auto_refresh))
            {
                flow.done();
                return Ok(false);
            }
            let Some(retry) = schedule.tries.begin(key_run, RETRY_MS) else {
                flow.done();
                return Ok(false);
            };
            let age_s = age.map_or_else(|| "null".to_owned(), |value| value.to_string());
            let log_src = format!("ui.{src_owned}");
            let result = schedule
                .activity
                .track(
                    "Refreshing calendar",
                    &id,
                    fetcher_run
                        .clone()
                        .fetch_page(PageId::Calendar, "", id.clone()),
                )
                .await;
            retry.keep();
            let fetched = match result {
                Ok(data) => {
                    let months = data.count.unwrap_or(0);
                    log(
                        "info",
                        &log_src,
                        &id,
                        "calendar fetched",
                        vec![("months", months.to_string()), ("age_s", age_s)],
                    );
                    true
                }
                Err(error) => {
                    log(
                        "warn",
                        &log_src,
                        &id,
                        "calendar not fetched",
                        vec![("error", error.kind().to_owned()), ("age_s", age_s)],
                    );
                    report_background_problem(fetcher_run.as_ref(), &error, &id);
                    false
                }
            };
            flow.done();
            Ok(fetched)
        });
        matches!(run.result.await, Ok(true))
    }

    /// Fetches `semester`'s exam schedule when Auto Refresh is on and the saved schedule has a
    /// paper today (IST), in flow `<src>.exams` (log src `ui.<src>`); returns true when a fresh
    /// schedule arrived.
    pub(crate) async fn exams_if_exam_today(
        &self,
        fetcher: &Arc<dyn PageFetcher>,
        semester: &str,
        src: &str,
    ) -> bool {
        let key = RunKey::Exams {
            semester: semester.to_owned(),
        };
        let schedule = fetcher.schedule();
        if !schedule.flight.is_running(&key) {
            if !fetcher.settings().auto_refresh {
                return false;
            }
            let today = vtop_analytics::records::ist_day(schedule.runtime.clock().now_ms());
            if !fetcher.has_exam_on("", today) {
                return false;
            }
            if schedule.tries.is_recent(&key, RETRY_MS) {
                return false;
            }
        }
        let id = flow_id();
        let opts = RunOpts {
            source: RunSource::Screen,
            user: false,
            has_cache: true,
            priority: None,
        };
        let fetcher_run = fetcher.clone();
        let src_owned = src.to_owned();
        let key_run = key.clone();
        let id_run = id.clone();
        let run = schedule.flight.start(key, &id, opts, async move {
            if !fetcher_run.settings().auto_refresh {
                return Ok(false);
            }
            let flow = FlowRun::start_with_id(
                fetcher_run.as_ref(),
                format!("{src_owned}.exams"),
                id_run,
                false,
            );
            let id = flow.id().to_owned();
            let schedule = fetcher_run.schedule();
            let today = vtop_analytics::records::ist_day(schedule.runtime.clock().now_ms());
            if !fetcher_run.has_exam_on(&id, today) {
                flow.done();
                return Ok(false);
            }
            let Some(retry) = schedule.tries.begin(key_run, RETRY_MS) else {
                flow.done();
                return Ok(false);
            };
            let log_src = format!("ui.{src_owned}");
            let result = schedule
                .activity
                .track(
                    "Refreshing exams",
                    &id,
                    fetcher_run
                        .clone()
                        .fetch_page(PageId::Exams, "", id.clone()),
                )
                .await;
            retry.keep();
            let fetched = match result {
                Ok(data) => {
                    let papers = data.count.unwrap_or(0);
                    log(
                        "info",
                        &log_src,
                        &id,
                        "exams fetched (exam day)",
                        vec![("papers", papers.to_string())],
                    );
                    true
                }
                Err(error) => {
                    log(
                        "warn",
                        &log_src,
                        &id,
                        "exams not fetched",
                        vec![("error", error.kind().to_owned())],
                    );
                    report_background_problem(fetcher_run.as_ref(), &error, &id);
                    false
                }
            };
            flow.done();
            Ok(fetched)
        });
        matches!(run.result.await, Ok(true))
    }
}

#[cfg(test)]
#[path = "tests/freshness.rs"]
mod tests;

// The timetable asks for these itself: only with calculated insights on, and it reads its days
// again when one returns true. Each opens its own flow (`timetable.calendar`, `timetable.exams`).
impl Core {
    /// The semester's calendar fetched again when old; true when a fresh one arrived.
    pub async fn timetable_calendar_if_old(self: Arc<Self>, semester: String) -> bool {
        let fetcher: Arc<dyn PageFetcher> = self.clone();
        self.schedule
            .freshness
            .calendar_if_old(&fetcher, &semester, "timetable", false)
            .await
    }

    /// The exam schedule fetched again on a day with a paper; true when a fresh one arrived.
    pub async fn timetable_exams_if_exam_today(self: Arc<Self>, semester: String) -> bool {
        let fetcher: Arc<dyn PageFetcher> = self.clone();
        self.schedule
            .freshness
            .exams_if_exam_today(&fetcher, &semester, "timetable")
            .await
    }
}
