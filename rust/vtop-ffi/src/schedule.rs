//! When VTOP work runs: the fetch queue ([`Flight`], deciding with [`queue::FetchQueue`]) and
//! the activity tracker ([`Activity`]), on the core's [`Runtime`].

mod activity;
mod flight;
mod freshness;
mod sweep;
#[cfg(test)]
mod tests;
mod tries;

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};

pub(crate) use activity::{Activity, ActivityPush};
#[cfg(test)]
pub(crate) use flight::RunResult;
pub(crate) use flight::{Flight, FlightError, QueueLog, RunOpts, asking};
pub(crate) use freshness::{Freshness, flow_id, log};
pub(crate) use sweep::Sweep;
pub(crate) use tries::Tries;
use vmate_domain::policy::queue::{QueueConfig, RunKey};

use crate::Core;
use crate::runtime::Runtime;
use crate::settings::SettingsStore;
use vmate_domain::policy::settings_rows::TunableKey;

/// The queue's limits and priority weights, read from their tunables at each event
/// (Settings → Developer).
fn queue_config(settings: &SettingsStore) -> QueueConfig {
    let now = settings.get();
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
        let config = Arc::new(move || queue_config(&settings));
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

#[uniffi::export]
impl Core {
    /// Cancels every queued and running fetch (Developer, the account teardown).
    pub fn cancel_fetches(&self, flow: String) {
        crate::span("cancel_fetches", &flow).in_scope(|| self.schedule.cancel_all());
    }
}
