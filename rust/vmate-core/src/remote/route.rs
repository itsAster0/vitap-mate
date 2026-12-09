//! How the app reaches VTOP (Settings → Connection):
//! - Direct: the phone signs in and fetches from VTOP itself.
//! - Proxy: the same requests through the proxy Worker (`proxy/`, compressed), whose URL the
//!   server hands out (`proxy:info`); [`Routed`] swaps the origin per hop, so cookies, redirects
//!   and the parsers never see the proxy.
//!
//! When the proxy fails it is skipped for [`vmate_domain::policy::route_plan::SKIP_S`] and the
//! request goes straight to VTOP; the student never has to change the setting to get their data.
//!
//! The policy itself is [`RoutePlan`], with no I/O; this module keeps the core's instance (in
//! [`Shared`]) and runs it.

use std::sync::{Arc, MutexGuard, PoisonError};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tracing::{info, warn};
use vtop_client::client::{Hop, HopFuture, Transport};
use vtop_client::config::DEFAULT_BASE_URL;

use crate::remote::backend::Kind;
use crate::remote::consent;
use crate::{Core, Shared, traced_sync};
use vmate_domain::policy::problem::CoreError;
use vmate_domain::policy::route_plan::{Outcome, Route, RoutePlan, RouteStatus};
use vmate_domain::policy::server_code::ServerCode;

pub(crate) const FILE: &str = "route.json";
/// The proxy's URL as the server last gave it ([`ProxyUrl`]).
const PROXY_FILE: &str = "proxy.json";
/// How long the proxy's URL is used before the server is asked again.
const PROXY_KEEP_SECS: i64 = 6 * 3600;

/// [`FILE`] on disk: `{"route":"proxy"}`.
#[derive(Default, Serialize, Deserialize)]
struct Stored {
    route: Route,
}

/// The proxy Worker's origin from `proxy:info`, for the server that gave it: in memory and, as
/// it is, [`PROXY_FILE`] on disk.
#[derive(Clone, Serialize, Deserialize)]
struct ProxyUrl {
    server: String,
    url: String,
    /// Unix seconds.
    fetched: i64,
}

/// The core's route state ([`Shared::routes`]).
#[derive(Default)]
pub(crate) struct State {
    plan: RoutePlan,
    proxy: Option<ProxyUrl>,
    /// The span and route of the last "route used" line: one line per call, not per hop.
    logged: Option<(Option<u64>, Route)>,
}

impl Shared {
    fn routes(&self) -> MutexGuard<'_, State> {
        self.route.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// [`RoutePlan::active`] now.
    fn active(&self, route: Route) -> bool {
        self.routes().plan.active(route, self.unix_now())
    }

    fn failed(&self, route: Route, reason: &str) {
        warn!(?route, reason, "route failed; skipped for 5 min");
        let outcome = Outcome::Failed(reason.to_string());
        self.routes()
            .plan
            .on_result(route, outcome, self.unix_now());
    }

    fn used(&self, route: Route) {
        let mut state = self.routes();
        let now = self.unix_now();
        state.plan.on_result(route, Outcome::Used, now);
        let span = tracing::Span::current().id().map(|id| id.into_u64());
        if state.logged != Some((span, route)) {
            state.logged = Some((span, route));
            info!(?route, "route used");
        }
    }
}

/// Loads the saved choice; called when the core opens.
pub(crate) fn load(core: &Core) {
    let chosen = core.read::<Stored>(FILE).unwrap_or_default().route;
    let server = core.forwarding_server();
    info!(?chosen, "route");
    let proxy = core
        .read::<ProxyUrl>(PROXY_FILE)
        .filter(|proxy| proxy.server == server);
    let mut state = core.shared.routes();
    state.plan.choose(chosen);
    state.proxy = proxy;
}

/// Back to Direct with nothing skipped (signed out: the next student picks their own).
pub(crate) fn forget(shared: &Shared) {
    shared.routes().plan.forget();
}

impl Core {
    /// With the Proxy route chosen, the proxy's URL from the server when none is kept or it is
    /// [`PROXY_KEEP_SECS`] old; a server without one leaves the route to fail over to Direct.
    pub(crate) async fn ensure_proxy(&self, flow: &str) {
        if !self.feature_flags().proxy {
            return;
        }
        let now = self.shared.unix_now();
        {
            let state = self.shared.routes();
            if state.plan.chosen() != Route::Proxy
                || state
                    .proxy
                    .as_ref()
                    .is_some_and(|proxy| now.saturating_sub(proxy.fetched) < PROXY_KEEP_SECS)
            {
                return;
            }
        }
        let server = self.forwarding_server();
        match self
            .public_call(flow, Kind::Query, "proxy:info", json!({}))
            .await
        {
            Ok(info) => {
                let Some(url) = info.get("url").and_then(Value::as_str) else {
                    warn!("proxy:info: unexpected answer");
                    return;
                };
                let proxy = ProxyUrl {
                    server,
                    url: url.trim_end_matches('/').to_string(),
                    fetched: now,
                };
                info!(host = consent::host(&proxy.url), "proxy url");
                self.write_plain(PROXY_FILE, &proxy);
                self.shared.routes().proxy = Some(proxy);
            }
            Err(error) if error.is(&ServerCode::ProxyUnavailable) => {
                self.shared
                    .failed(Route::Proxy, "Data saver isn't available right now");
            }
            // A URL kept from before stays in use until the server can be asked.
            Err(error) => info!(code = error.code(), "proxy url not fetched"),
        }
    }

    pub fn route_status(&self, flow: String) -> RouteStatus {
        #[expect(
            clippy::let_underscore_must_use,
            reason = "traced_sync already logs the error"
        )]
        let _ = traced_sync("route_status", &flow, || Ok(()));
        self.shared.routes().plan.status(self.shared.unix_now())
    }

    /// Saves the choice; earlier failures are forgotten so it is tried straight away.
    pub fn set_route(&self, flow: String, route: Route) -> Result<(), CoreError> {
        traced_sync("set_route", &flow, || {
            if route == Route::Proxy && !self.feature_flags().proxy {
                return Err(CoreError::Other {
                    reason: "Data saver isn't available right now.".into(),
                });
            }
            self.try_write(FILE, &Stored { route })?;
            self.shared.routes().plan.choose(route);
            info!(?route, "route chosen");
            Ok(())
        })
    }
}

/// Sends VTOP's hops through the proxy while that route is on, else (or when the proxy fails)
/// straight to VTOP; downloads always go straight to VTOP. Holds its core's [`Shared`], for the
/// plan and the proxy's URL.
pub(crate) struct Routed(pub(crate) Arc<dyn Transport>, pub(crate) Arc<Shared>);

impl std::fmt::Debug for Routed {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_tuple("Routed").field(&self.0).finish()
    }
}

/// `hop` again; [`Hop`] isn't `Clone`.
fn copy(hop: &Hop) -> Hop {
    Hop {
        method: hop.method.clone(),
        url: hop.url.clone(),
        headers: hop.headers.clone(),
        body: hop.body.clone(),
        timeout: hop.timeout,
        connect_timeout: hop.connect_timeout,
        download_to: hop.download_to.clone(),
    }
}

/// `value` with origin `from` swapped for `to`.
fn reorigin(value: &str, from: &str, to: &str) -> String {
    match value.strip_prefix(from) {
        Some(rest) => format!("{to}{rest}"),
        None => value.to_string(),
    }
}

impl Routed {
    /// `hop` through the proxy at `proxy`; None when the proxy itself failed (then Direct).
    async fn proxied(
        &self,
        hop: &Hop,
        proxy: &str,
    ) -> Option<Result<vtop_client::client::HopResponse, vtop_client::client::TransportError>> {
        let mut proxied = copy(hop);
        proxied.url = reorigin(&hop.url, DEFAULT_BASE_URL, proxy);
        for (name, value) in &mut proxied.headers {
            if name.eq_ignore_ascii_case("origin") || name.eq_ignore_ascii_case("referer") {
                *value = reorigin(value, DEFAULT_BASE_URL, proxy);
            }
        }
        match self.0.send(proxied).await {
            // The proxy's own errors are JSON; VTOP's are HTML.
            Ok(response)
                if matches!(response.status, 502..=504)
                    && response
                        .header("content-type")
                        .is_some_and(|kind| kind.contains("json")) =>
            {
                warn!(status = response.status, "proxy returned error");
                self.1.failed(
                    Route::Proxy,
                    "Data saver returned an error — switched to Direct",
                );
                None
            }
            Ok(mut response) => {
                response.url = reorigin(&response.url, proxy, DEFAULT_BASE_URL);
                for (name, value) in &mut response.headers {
                    if name.eq_ignore_ascii_case("location") {
                        *value = reorigin(value, proxy, DEFAULT_BASE_URL);
                    }
                }
                self.1.used(Route::Proxy);
                Some(Ok(response))
            }
            Err(error) => {
                warn!(%error, "proxy transport failed");
                self.1.failed(
                    Route::Proxy,
                    "Couldn't reach Data saver — switched to Direct",
                );
                None
            }
        }
    }
}

impl Transport for Routed {
    fn send(&self, hop: Hop) -> HopFuture<'_> {
        Box::pin(async move {
            if !hop.url.starts_with(&format!("{DEFAULT_BASE_URL}/")) {
                return self.0.send(hop).await;
            }
            // Downloads go straight to VTOP, as Android's DownloadManager does.
            let download = hop.method == "HEAD" || hop.download_to.is_some();
            if !download && self.1.features.load().proxy && self.1.active(Route::Proxy) {
                let proxy = self
                    .1
                    .routes()
                    .proxy
                    .as_ref()
                    .map(|proxy| proxy.url.clone());
                if let Some(proxy) = proxy
                    && let Some(response) = self.proxied(&hop, &proxy).await
                {
                    return response;
                }
            }
            let response = self.0.send(hop).await;
            if response.is_ok() {
                self.1.used(Route::Direct);
            }
            response
        })
    }

    fn pause(
        &self,
        duration: std::time::Duration,
    ) -> std::pin::Pin<Box<dyn Future<Output = ()> + Send + '_>> {
        self.0.pause(duration)
    }
}

#[cfg(test)]
mod tests;
