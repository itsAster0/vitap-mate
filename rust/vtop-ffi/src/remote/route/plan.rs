//! The route policy with no I/O and no clock, as vtop-proto's page machines are: [`RoutePlan`]
//! says which route to try and keeps the skips, and [`ServerFetch`] steps a server page through
//! consent, the fetch and one sign-in again. The caller passes `now` (unix seconds) and runs the
//! steps.

use std::collections::BTreeMap;

use super::{LastRouteUse, Route, RouteStatus, SkippedRoute};

/// How long a failed route is skipped before it is tried again.
pub(super) const SKIP_S: i64 = 5 * 60;

/// How a try over a route went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Outcome {
    /// VTOP's answer came by it.
    Used,
    /// It failed, for this reason.
    Failed(String),
}

/// The chosen route and the ones skipped after they failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct RoutePlan {
    pub(super) chosen: Route,
    skipped: BTreeMap<Route, (i64, String)>,
    last: Option<(Route, i64)>,
}

impl RoutePlan {
    pub(super) const fn new() -> Self {
        Self {
            chosen: Route::Direct,
            skipped: BTreeMap::new(),
            last: None,
        }
    }

    /// Whether `route` should be tried now: the chosen one covers it (UDP falls back to the
    /// HTTPS server route) and it isn't skipped.
    pub(super) fn active(&self, route: Route, now: i64) -> bool {
        let chosen = self.chosen == route || (self.chosen == Route::Udp && route == Route::Server);
        chosen
            && self
                .skipped
                .get(&route)
                .is_none_or(|(until, _)| *until <= now)
    }

    /// The server route a page goes by first (UDP, then HTTPS), or None for the phone.
    pub(super) fn next(&self, now: i64) -> Option<Route> {
        [Route::Udp, Route::Server]
            .into_iter()
            .find(|route| self.active(*route, now))
    }

    pub(super) fn on_result(&mut self, route: Route, outcome: Outcome, now: i64) {
        match outcome {
            Outcome::Used => {
                self.skipped.remove(&route);
                self.last = Some((route, now));
            }
            Outcome::Failed(reason) => {
                self.skipped.insert(route, (now + SKIP_S, reason));
            }
        }
    }

    /// `route` chosen, with earlier failures forgotten so it is tried straight away.
    pub(super) fn choose(&mut self, route: Route) {
        self.chosen = route;
        self.skipped.clear();
    }

    /// Back to Direct with nothing skipped or used.
    pub(super) fn forget(&mut self) {
        self.choose(Route::Direct);
        self.last = None;
    }

    pub(super) fn status(&self, now: i64) -> RouteStatus {
        let mut skipped: Vec<SkippedRoute> = self
            .skipped
            .iter()
            .filter(|(_, (until, _))| *until > now)
            .map(|(route, (until, reason))| SkippedRoute {
                route: *route,
                until: *until,
                reason: reason.clone(),
            })
            .collect();
        skipped.sort_by_key(|skip| skip.until);
        RouteStatus {
            chosen: self.chosen,
            last_use: self.last.map(|(route, at)| LastRouteUse { route, at }),
            retry_in_secs: skipped.first().map(|skip| skip.until - now),
            skipped,
        }
    }
}

/// The edge's answer as [`ServerError`]: the session ran out, the server has no such function
/// (it is older than the app), or the server part failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ServerError {
    Expired,
    NotFound,
    Failed(String),
}

impl ServerError {
    /// Why the route is skipped for it.
    fn reason(self) -> Option<String> {
        match self {
            Self::Expired => None,
            Self::NotFound => Some("the server has no such function".into()),
            Self::Failed(reason) => Some(reason),
        }
    }
}

/// What a server page does next.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Next {
    /// Ask the student whether the session may go to the server.
    Ask,
    Fetch,
    /// Sign in on the server with the saved password.
    Relogin,
    /// Skip the server route for this reason; the phone fetches.
    Fail(String),
    /// The phone fetches, with nothing skipped.
    GiveUp,
}

/// A server page: asked once, fetched, and on an expired session signed in again once and
/// fetched again.
#[derive(Debug, Default)]
pub(super) struct ServerFetch {
    relogged: bool,
}

impl ServerFetch {
    /// The first step; a pending OTP, or a registration number the student hasn't shared (the
    /// server fetches as them, `identity_shared` false), sends nothing, asks nothing and skips
    /// nothing.
    pub(super) fn start(otp_pending: bool, identity_shared: bool) -> Next {
        if otp_pending || !identity_shared {
            Next::GiveUp
        } else {
            Next::Ask
        }
    }

    /// A no goes to the phone and skips nothing, so the next fetch asks again.
    pub(super) fn consented(&self, yes: bool) -> Next {
        if yes { Next::Fetch } else { Next::GiveUp }
    }

    pub(super) fn fetched(&mut self, error: ServerError) -> Next {
        match error {
            ServerError::Expired if !self.relogged => {
                self.relogged = true;
                Next::Relogin
            }
            error => error.reason().map_or(Next::GiveUp, Next::Fail),
        }
    }

    pub(super) fn relogged(&self, result: Result<(), ServerError>) -> Next {
        match result {
            Ok(()) => Next::Fetch,
            Err(error) => error.reason().map_or(Next::GiveUp, Next::Fail),
        }
    }
}

#[cfg(test)]
mod tests;
