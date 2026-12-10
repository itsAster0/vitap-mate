//! VTOP's semesters and the one pages show ([`SemesterState`]). Rust keeps the pick and a cache
//! per semester; the shell shows the state ([`crate::shell::ShellView::semesters`]). Nothing is
//! guessed: with no pick the app shows the picker.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use crate::Core;
use crate::sync::flight::{RunOpts, asking};
use vmate_domain::account::SemesterState;
use vmate_domain::policy::page_state::PageActivity;
use vmate_domain::policy::problem::CoreError;
use vmate_domain::policy::problem::Problem;
use vmate_domain::policy::queue::RunSource;
use vtop_analytics::records::Semesters;

#[derive(Debug, Clone)]
pub(crate) enum SemesterEvent {
    /// The cached list (None: none, e.g. after sign-out).
    CacheRead(Option<Semesters>),
    RefreshStarted,
    RefreshSucceeded(Semesters),
    RefreshFailed(Problem),
    /// The refresh stopped without an answer (its screen went).
    RefreshCancelled,
}

const REFRESHING: PageActivity = PageActivity::Refreshing { waiting: None };

pub(crate) fn next(state: SemesterState, event: SemesterEvent) -> SemesterState {
    use SemesterEvent as E;
    use SemesterState as S;
    match (state, event) {
        (state, E::CacheRead(Some(semesters))) => S::Ready {
            semesters,
            activity: match state {
                S::Ready { activity, .. } => activity,
                S::Loading => REFRESHING,
                S::Failed { problem } => PageActivity::Stale { problem },
                S::None => PageActivity::Idle,
            },
        },
        // The list went (sign-out); a refresh may still bring one.
        (S::Ready { activity, .. }, E::CacheRead(None)) => match activity {
            PageActivity::Refreshing { .. } => S::Loading,
            _ => S::None,
        },
        (state, E::CacheRead(None)) => state,
        (S::Ready { semesters, .. }, E::RefreshStarted) => S::Ready {
            semesters,
            activity: REFRESHING,
        },
        (_, E::RefreshStarted) => S::Loading,
        (_, E::RefreshSucceeded(semesters)) => S::Ready {
            semesters,
            activity: PageActivity::Idle,
        },
        (S::Ready { semesters, .. }, E::RefreshFailed(problem)) => S::Ready {
            semesters,
            activity: PageActivity::Stale { problem },
        },
        (_, E::RefreshFailed(problem)) => S::Failed { problem },
        (
            S::Ready {
                semesters,
                activity,
            },
            E::RefreshCancelled,
        ) => S::Ready {
            semesters,
            activity: activity.settled(),
        },
        (S::Loading, E::RefreshCancelled) => S::None,
        (state @ (S::None | S::Failed { .. }), E::RefreshCancelled) => state,
    }
}

/// The state, changed by one event at a time.
pub(crate) struct Choice {
    state: Mutex<SemesterState>,
}

impl Default for Choice {
    fn default() -> Self {
        Self {
            state: Mutex::new(SemesterState::None),
        }
    }
}

impl Core {
    /// Applies `event` and puts it in the shell, dropping `sync.choice.state` before calling
    /// `pick_changed` (which acquires `Core::phase` and may write `SettingsStore`).
    fn on_semesters(&self, event: SemesterEvent) -> SemesterState {
        let now = {
            let mut state = self
                .sync
                .choice
                .state
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            *state = next(std::mem::replace(&mut *state, SemesterState::None), event);
            let now = state.clone();
            self.events
                .shell
                .update(|view| view.semesters = now.clone());
            now
        };
        self.pick_changed(&now);
        now
    }

    /// The semester pages show: the pick, if the cached list still has it.
    pub(crate) fn selected_semester(&self) -> Option<String> {
        self.pick(&self.read_kept(crate::SEMESTERS)?)
    }
}

/// Ends a refresh dropped before its answer as cancelled.
struct Refreshing<'a> {
    core: &'a Core,
    armed: bool,
}

impl Drop for Refreshing<'_> {
    fn drop(&mut self) {
        if self.armed {
            self.core.on_semesters(SemesterEvent::RefreshCancelled);
        }
    }
}

impl Core {
    /// The cached list and pick (a page fetch caches the list too), without the network; the
    /// state after it (the app has been told it already).
    pub fn semester_read_cache(&self, flow: String) -> SemesterState {
        let cached = self.cached_semesters(flow);
        self.on_semesters(SemesterEvent::CacheRead(cached))
    }

    /// Fetches the list from VTOP; a failure is kept in the state.
    pub async fn semester_refresh(&self, flow: String, trigger: String) {
        let has_cache = matches!(
            *self
                .sync
                .choice
                .state
                .lock()
                .unwrap_or_else(PoisonError::into_inner),
            SemesterState::Ready { .. }
        );
        let opts = RunOpts {
            source: RunSource::Screen,
            user: trigger != "settings",
            has_cache,
            priority: None,
        };
        self.on_semesters(SemesterEvent::RefreshStarted);
        let mut guard = Refreshing {
            core: self,
            armed: true,
        };
        let fetched = self
            .schedule
            .activity
            .track(
                "Loading semesters",
                &flow,
                asking(opts, self.fetch_semesters(flow.clone())),
            )
            .await;
        guard.armed = false;
        match fetched {
            Ok(fresh) => {
                let count = fresh.items.len().to_string();
                self.on_semesters(SemesterEvent::RefreshSucceeded(fresh));
                log_ui(
                    "info",
                    &flow,
                    "fresh",
                    [("trigger", trigger), ("count", count)],
                );
            }
            Err(error) => {
                let problem = Problem::of(&error, &flow, false);
                let kind = format!("{:?}", problem.kind);
                self.on_semesters(SemesterEvent::RefreshFailed(problem));
                log_ui(
                    "warn",
                    &flow,
                    "refresh failed",
                    [("trigger", trigger), ("kind", kind)],
                );
            }
        }
    }

    /// Shows `id`'s pages from now on; false when it was the pick already.
    pub fn semester_pick(&self, flow: String, id: String) -> Result<bool, CoreError> {
        if self.selected_semester().as_deref() == Some(id.as_str()) {
            return Ok(false);
        }
        self.select_semester(flow.clone(), id.clone())?;
        self.semester_read_cache(flow.clone());
        log_ui("info", &flow, "selected", [("semester", id)]);
        Ok(true)
    }
}

/// A `ui.semesters` line, as Kotlin wrote it.
fn log_ui<const N: usize>(level: &str, flow: &str, msg: &str, fields: [(&str, String); N]) {
    let fields: HashMap<String, String> = fields
        .into_iter()
        .map(|(key, value)| (key.to_owned(), value))
        .collect();
    crate::obs::log_event(
        level.into(),
        "ui.semesters".into(),
        Some(flow.into()),
        msg.into(),
        fields,
    );
}

#[cfg(test)]
mod tests;
