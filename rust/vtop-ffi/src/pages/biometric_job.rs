//! Wrapped's campus-times fetch job: picks a semester's missing biometric days, fetches them a
//! few VTOP requests at a time within a time budget, and decides how each worker run ends: done,
//! handed to a fresh run, retried by WorkManager, or stopped. WorkManager and notifications stay
//! in Kotlin (`BiometricFetch.kt`).

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, PoisonError};

use futures::future::join_all;
use tracing::{info, warn};
use vtop_core::types::AcademicCalendarData;

use crate::schedule::{RunOpts, asking};
use crate::{CALENDAR, Core, PAGES, traced};
use vmate_domain::pages::biometric::is_complete;
use vmate_domain::pages::calendar::SemesterCalendar;
use vmate_domain::pages::records;
use vmate_domain::policy::problem::CoreError;
use vmate_domain::policy::problem::{Problem, ProblemKind};
use vmate_domain::policy::queue::RunSource;
use vmate_domain::policy::settings_rows::TunableKey;

/// Maximum inclusive days per cached biometric range window (matches `biometric::MAX_RANGE_DAYS`).
#[cfg(test)]
const MAX_RANGE_DAYS: i32 = 14;
/// How many consecutive stalled attempts (fetching 0 days) before giving up.
const MAX_STALLS: u32 = 5;
/// Under the 10 minutes Android gives an ordinary job, with room for the days in flight.
const RUN_LIMIT_MS: i64 = 8 * 60_000;
/// Each [`Core::biometric_step`] slice, so progress updates smoothly.
const STEP_BUDGET_MS: i64 = 15_000;
/// WorkManager's first retry after a stalled run (then 60, 120, 240 s), and a fresh run's wait
/// after VTOP dropped.
const BACKOFF_SECS: u64 = 30;

/// Outcome of one [`Core::biometric_step`] slice.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum BiometricStep {
    /// Every missing day for the semester is now cached or skipped.
    Done { fetched: u32 },
    /// More days remain: the budget ran out, or VTOP dropped after some days came in.
    More { fetched: u32 },
    /// Stopped on an error (`fetched == 0` on unreachable lets WorkManager retry; sign-in errors stop).
    Failed { problem: Problem, fetched: u32 },
}

/// How a worker run ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum BiometricRun {
    /// Every missing day is in.
    Done,
    /// Hand on to a fresh run (attempt 0) after `delay_secs`: the run's time is up, or VTOP
    /// dropped after some days came in.
    Rerun { delay_secs: u64 },
    /// VTOP unreachable with nothing fetched: WorkManager retries with its backoff.
    Retry,
    /// A sign-in is needed first.
    SignIn,
    /// Unreachable [`MAX_STALLS`] runs in a row.
    GiveUp,
}

/// A worker run's end, with `done` of `total` days in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct BiometricRunEnd {
    pub outcome: BiometricRun,
    pub done: u32,
    pub total: u32,
}

/// Told `done` of `total` days as they come in, for the worker's progress and notification.
#[uniffi::export(with_foreign)]
pub trait BiometricProgress: Send + Sync {
    fn on_progress(&self, done: u32, total: u32);
}

/// WorkManager's backoff for [`BiometricRun::Retry`], in seconds.
#[uniffi::export]
pub fn biometric_backoff_secs() -> u64 {
    BACKOFF_SECS
}

/// What a worker run that ended on Offline / VTOP unavailable does next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BiometricStallNext {
    Rerun,
    Retry,
    GiveUp,
}

/// Days that failed for non-network/non-sign-in reasons in the current job, keyed by
/// `(student, semester)` so switching accounts never leaks skips.
#[derive(Default)]
pub(crate) struct Skipped(HashMap<(String, String), HashSet<i32>>);

impl Skipped {
    fn get(&self, key: &(String, String)) -> HashSet<i32> {
        self.0.get(key).cloned().unwrap_or_default()
    }

    fn insert(&mut self, key: (String, String), day: i32) {
        self.0.entry(key).or_default().insert(day);
    }

    fn clear(&mut self, key: &(String, String)) {
        self.0.remove(key);
    }
}

/// Windows of at most [`MAX_RANGE_DAYS`] inclusive days covering `days` (oldest first).
#[cfg(test)]
fn windows(days: &[i32]) -> Vec<(i32, i32)> {
    let mut sorted = days.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    let mut out: Vec<(i32, i32)> = Vec::new();
    for day in sorted {
        let covered = out
            .last()
            .is_some_and(|&(start, end)| day >= start && day <= end);
        if !covered {
            out.push((day, day + MAX_RANGE_DAYS - 1));
        }
    }
    out
}

/// Progress (`fetched > 0`) resets stalls to a fresh rerun; otherwise retry up to [`MAX_STALLS`].
pub fn biometric_after_stall(fetched: u32, attempt: u32) -> BiometricStallNext {
    if fetched > 0 {
        BiometricStallNext::Rerun
    } else if attempt + 1 >= MAX_STALLS {
        BiometricStallNext::GiveUp
    } else {
        BiometricStallNext::Retry
    }
}

fn is_sign_in(error: &CoreError) -> bool {
    matches!(
        error,
        CoreError::OtpRequired { .. } | CoreError::InvalidCredentials | CoreError::NotSignedIn
    )
}

fn is_unreachable(error: &CoreError) -> bool {
    matches!(
        error,
        CoreError::Offline | CoreError::VtopUnavailable { .. }
    )
}

enum DayOutcome {
    Done,
    SignIn(CoreError),
    Unreachable(CoreError),
    Skipped(i32),
}

#[uniffi::export]
impl Core {
    /// Fetches missing biometric days for `semester` in parallel chunks within `budget_ms`.
    /// Returns [`BiometricStep::More`] when the budget runs out or VTOP drops after partial
    /// progress, [`BiometricStep::Failed`] on sign-in errors or when VTOP is unreachable before
    /// any day succeeded, and [`BiometricStep::Done`] once no missing days remain.
    pub async fn biometric_step(
        &self,
        flow: String,
        semester: String,
        budget_ms: u64,
    ) -> BiometricStep {
        let outcome = traced("biometric_step", &flow, async {
            Ok(self.run_biometric_step(&flow, &semester, budget_ms).await)
        })
        .await;
        outcome.unwrap_or_else(|error| BiometricStep::Failed {
            problem: Problem::of(&error, &flow, false),
            fetched: 0,
        })
    }

    /// One WorkManager run of the job for `semester`: steps until every day is in or the run's
    /// time is up, telling `progress` as days come in. `total` is the job's first day count (0:
    /// count now); `attempt` is WorkManager's for this run.
    pub async fn biometric_run(
        &self,
        flow: String,
        semester: String,
        total: u32,
        attempt: u32,
        progress: Arc<dyn BiometricProgress>,
    ) -> BiometricRunEnd {
        let clock = self.shared.runtime.clock().clone();
        let started = clock.now_ms();
        let missing = || {
            let today = records::ist_day(clock.now_ms());
            let days = self.semester_missing_days(&semester, today, &HashSet::new());
            u32::try_from(days.len()).unwrap_or(u32::MAX)
        };
        let total = if total == 0 { missing() } else { total };
        let mut done = total.saturating_sub(missing());
        progress.on_progress(done, total);
        let mut fetched = 0;
        let outcome = loop {
            let elapsed = clock.now_ms() - started;
            if elapsed >= RUN_LIMIT_MS {
                break BiometricRun::Rerun { delay_secs: 0 };
            }
            let budget = (RUN_LIMIT_MS - elapsed).min(STEP_BUDGET_MS);
            let step_started = clock.now_ms();
            let step = self
                .biometric_step(flow.clone(), semester.clone(), budget.unsigned_abs())
                .await;
            match step {
                BiometricStep::Done { fetched: more } => {
                    fetched += more;
                    done = total;
                    progress.on_progress(done, total);
                    break BiometricRun::Done;
                }
                BiometricStep::More { fetched: more } => {
                    fetched += more;
                    done = total.saturating_sub(missing());
                    progress.on_progress(done, total);
                    let now = clock.now_ms();
                    if now - started >= RUN_LIMIT_MS {
                        break BiometricRun::Rerun { delay_secs: 0 };
                    }
                    // Ended before its budget: VTOP dropped after some days came in.
                    if now - step_started < budget {
                        break BiometricRun::Rerun {
                            delay_secs: BACKOFF_SECS,
                        };
                    }
                }
                BiometricStep::Failed {
                    problem,
                    fetched: more,
                } => {
                    fetched += more;
                    if matches!(
                        problem.kind,
                        ProblemKind::SignInNeeded | ProblemKind::OtpNeeded
                    ) {
                        break BiometricRun::SignIn;
                    }
                    break match biometric_after_stall(fetched, attempt) {
                        BiometricStallNext::Rerun => BiometricRun::Rerun {
                            delay_secs: BACKOFF_SECS,
                        },
                        BiometricStallNext::Retry => BiometricRun::Retry,
                        BiometricStallNext::GiveUp => BiometricRun::GiveUp,
                    };
                }
            }
        };
        info!(
            ?outcome,
            total, done, fetched, attempt, "campus times run ended"
        );
        BiometricRunEnd {
            outcome,
            done,
            total,
        }
    }
}

impl Core {
    fn semester_missing_days(
        &self,
        semester: &str,
        today_ist: i32,
        skipped: &HashSet<i32>,
    ) -> Vec<i32> {
        let path = format!("{PAGES}/{semester}/{CALENDAR}");
        let class_days = self
            .read_kept::<AcademicCalendarData>(&path)
            .map_or_default(|data| SemesterCalendar::of(&data).class_days());
        class_days
            .into_iter()
            .filter(|&day| day <= today_ist && !skipped.contains(&day))
            .filter(|&day| {
                self.cached_day(day)
                    .is_none_or(|data| !is_complete(day, &data))
            })
            .collect()
    }

    async fn run_biometric_step(
        &self,
        flow: &str,
        semester: &str,
        budget_ms: u64,
    ) -> BiometricStep {
        let clock = self.shared.runtime.clock().clone();
        let started_ms = clock.now_ms();
        let today = records::ist_day(started_ms);
        let student = self.student().unwrap_or_default();
        let skip_key = (student, semester.to_owned());

        let skipped = self
            .shared
            .biometric_skipped
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&skip_key);
        let missing = self.semester_missing_days(semester, today, &skipped);
        if missing.is_empty() {
            self.shared
                .biometric_skipped
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clear(&skip_key);
            return BiometricStep::Done { fetched: 0 };
        }

        if let Err(error) = self.ensure_fresh_session(flow.to_owned(), 900).await {
            return BiometricStep::Failed {
                problem: Problem::of(&error, flow, false),
                fetched: 0,
            };
        }

        let settings = self.settings();
        let batch_size =
            usize::try_from(settings.tunable(TunableKey::CampusFetchAtOnce).max(1)).unwrap_or(1);
        let gap_ms =
            u64::try_from(settings.tunable(TunableKey::CampusFetchGap).max(0)).unwrap_or(0) * 1000;

        let mut fetched: u32 = 0;
        let chunks: Vec<&[i32]> = missing.chunks(batch_size).collect();
        let last_idx = chunks.len().saturating_sub(1);

        for (idx, chunk) in chunks.into_iter().enumerate() {
            if fetched > 0 && clock.now_ms().saturating_sub(started_ms) >= budget_ms as i64 {
                info!(fetched, "biometric step budget reached");
                return BiometricStep::More { fetched };
            }

            // Each day through the fetch queue as a background run, so the student's taps go first.
            let background = RunOpts {
                source: RunSource::Background,
                user: false,
                has_cache: false,
                priority: None,
            };
            let outcomes = join_all(chunk.iter().map(|&day| async move {
                match asking(background, self.fetch_day(day)).await {
                    Ok(_) => DayOutcome::Done,
                    Err(error) if is_sign_in(&error) => DayOutcome::SignIn(error),
                    Err(error) if is_unreachable(&error) => DayOutcome::Unreachable(error),
                    Err(error) => {
                        warn!(day, error = error.kind(), "campus day skipped");
                        DayOutcome::Skipped(day)
                    }
                }
            }))
            .await;

            let mut sign_in_err: Option<CoreError> = None;
            let mut unreachable_err: Option<CoreError> = None;
            for outcome in outcomes {
                match outcome {
                    DayOutcome::Done => fetched = fetched.saturating_add(1),
                    DayOutcome::Skipped(day) => {
                        self.shared
                            .biometric_skipped
                            .lock()
                            .unwrap_or_else(PoisonError::into_inner)
                            .insert(skip_key.clone(), day);
                    }
                    DayOutcome::SignIn(error) => {
                        if sign_in_err.is_none() {
                            sign_in_err = Some(error);
                        }
                    }
                    DayOutcome::Unreachable(error) => {
                        if unreachable_err.is_none() {
                            unreachable_err = Some(error);
                        }
                    }
                }
            }

            if let Some(error) = sign_in_err {
                return BiometricStep::Failed {
                    problem: Problem::of(&error, flow, false),
                    fetched,
                };
            }
            if let Some(error) = unreachable_err {
                if fetched > 0 {
                    info!(fetched, "biometric step partial drop");
                    return BiometricStep::More { fetched };
                }
                return BiometricStep::Failed {
                    problem: Problem::of(&error, flow, false),
                    fetched: 0,
                };
            }

            if idx < last_idx {
                if clock.now_ms().saturating_sub(started_ms) >= budget_ms as i64 {
                    info!(fetched, "biometric step budget reached");
                    return BiometricStep::More { fetched };
                }
                if gap_ms > 0 {
                    clock.sleep(gap_ms).await;
                }
                if clock.now_ms().saturating_sub(started_ms) >= budget_ms as i64 {
                    info!(fetched, "biometric step budget reached");
                    return BiometricStep::More { fetched };
                }
            }
        }

        self.shared
            .biometric_skipped
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clear(&skip_key);
        info!(fetched, "biometric step done");
        BiometricStep::Done { fetched }
    }
}

#[cfg(test)]
mod tests;
