//! The route policy with no I/O and no clock, as vtop-proto's page machines are: [`RoutePlan`]
//! says which route is active and keeps the skips. The caller passes `now` (unix seconds).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum Route {
    #[default]
    Direct,
    Proxy,
}

impl Route {
    /// Student-facing route label: the one owner of `"Direct"` / `"Data saver"`.
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Direct => "Direct",
            Self::Proxy => "Data saver",
        }
    }

    /// Parses a logged route token (`"Direct"`, `"Proxy"`, `"Data saver"`), ignoring case.
    pub fn parse_log(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        if trimmed.eq_ignore_ascii_case("direct") {
            Some(Self::Direct)
        } else if trimmed.eq_ignore_ascii_case("proxy")
            || trimmed.eq_ignore_ascii_case("data saver")
        {
            Some(Self::Proxy)
        } else {
            None
        }
    }
}

/// A route skipped after it failed.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct SkippedRoute {
    pub route: Route,
    /// Unix seconds.
    pub until: i64,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct RouteStatus {
    pub chosen: Route,
    /// None before VTOP answered by any route.
    pub last_use: Option<LastRouteUse>,
    pub skipped: Vec<SkippedRoute>,
    /// Seconds until the soonest skip ends (read the status again then); None without one.
    pub retry_in_secs: Option<i64>,
}

/// The route VTOP's last answer came by, and when.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct LastRouteUse {
    pub route: Route,
    /// Unix seconds.
    pub at: i64,
}

/// A [`Route`] as `route.json` spells it. Legacy values (`"server"`, `"udp"`) fall back to
/// [`Route::Direct`] on load so existing installs upgrade without error.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StoredRoute {
    #[default]
    Direct,
    Proxy,
    #[serde(other)]
    Legacy,
}

impl From<StoredRoute> for Route {
    fn from(route: StoredRoute) -> Self {
        match route {
            StoredRoute::Direct | StoredRoute::Legacy => Self::Direct,
            StoredRoute::Proxy => Self::Proxy,
        }
    }
}

impl From<Route> for StoredRoute {
    fn from(route: Route) -> Self {
        match route {
            Route::Direct => Self::Direct,
            Route::Proxy => Self::Proxy,
        }
    }
}

/// How long a failed route is skipped before it is tried again.
pub const SKIP_S: i64 = 5 * 60;

/// How a try over a route went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// VTOP's answer came by it.
    Used,
    /// It failed, for this reason.
    Failed(String),
}

/// The chosen route and the ones skipped after they failed.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RoutePlan {
    chosen: Route,
    /// `(failed_at, reason)` in unix seconds.
    skipped: BTreeMap<Route, (i64, String)>,
    last: Option<(Route, i64)>,
}

fn skip_remaining_secs(failed_at: i64, now: i64) -> Option<i64> {
    if now < failed_at {
        return None;
    }
    let elapsed = i128::from(now) - i128::from(failed_at);
    if elapsed < i128::from(SKIP_S) {
        i64::try_from(i128::from(SKIP_S) - elapsed).ok()
    } else {
        None
    }
}

fn skip_active(failed_at: i64, now: i64) -> bool {
    skip_remaining_secs(failed_at, now).is_some()
}

impl RoutePlan {
    pub const fn new() -> Self {
        Self {
            chosen: Route::Direct,
            skipped: BTreeMap::new(),
            last: None,
        }
    }

    /// The student's chosen route.
    pub const fn chosen(&self) -> Route {
        self.chosen
    }

    /// Whether `route` should be tried now: it is the chosen route and isn't skipped.
    pub fn active(&self, route: Route, now: i64) -> bool {
        self.chosen == route
            && self
                .skipped
                .get(&route)
                .is_none_or(|(failed_at, _)| !skip_active(*failed_at, now))
    }

    pub fn on_result(&mut self, route: Route, outcome: Outcome, now: i64) {
        match outcome {
            Outcome::Used => {
                self.skipped.remove(&route);
                self.last = Some((route, now));
            }
            Outcome::Failed(reason) => {
                self.skipped.insert(route, (now, reason));
            }
        }
    }

    /// `route` chosen, with earlier failures forgotten so it is tried straight away.
    pub fn choose(&mut self, route: Route) {
        self.chosen = route;
        self.skipped.clear();
    }

    /// Back to Direct with nothing skipped or used.
    pub fn forget(&mut self) {
        self.choose(Route::Direct);
        self.last = None;
    }

    pub fn status(&self, now: i64) -> RouteStatus {
        let mut active_skips: Vec<(i64, SkippedRoute)> = self
            .skipped
            .iter()
            .filter_map(|(route, (failed_at, reason))| {
                let remaining = skip_remaining_secs(*failed_at, now)?;
                Some((
                    remaining,
                    SkippedRoute {
                        route: *route,
                        until: failed_at.saturating_add(SKIP_S),
                        reason: reason.clone(),
                    },
                ))
            })
            .collect();
        active_skips.sort_by_key(|(remaining, _)| *remaining);
        let retry_in_secs = active_skips.first().map(|(remaining, _)| *remaining);
        let skipped = active_skips.into_iter().map(|(_, skip)| skip).collect();
        RouteStatus {
            chosen: self.chosen,
            last_use: self.last.map(|(route, at)| LastRouteUse { route, at }),
            retry_in_secs,
            skipped,
        }
    }
}

#[cfg(test)]
mod tests;
