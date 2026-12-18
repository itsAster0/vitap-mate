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
use vtop_client::client::{Hop, HopFuture, HopResponse, Transport, TransportError};
use vtop_client::config::DEFAULT_BASE_URL;

use crate::remote::backend::Kind;
use crate::remote::consent;
use crate::{Core, Shared, traced_sync};
use vmate_domain::policy::problem::CoreError;
use vmate_domain::policy::route_plan::{Outcome, Route, RoutePlan, RouteStatus};
use vmate_domain::policy::server_code::ServerCode;

thread_local! {
    static VTOP_ONLY: std::cell::RefCell<Option<()>> = const { std::cell::RefCell::new(None) };
    static FORCED: std::cell::RefCell<Option<Route>> = const { std::cell::RefCell::new(None) };
}

/// Check every redirect before any authenticated script request leaves VtopClient.
pub(crate) async fn vtop_only<F: Future>(work: F) -> F::Output {
    crate::runtime::scoped(&VTOP_ONLY, (), work).await
}

pub(crate) async fn with_mode<F: Future>(
    mode: Option<vmate_domain::client_config::ScopeMode>,
    work: F,
) -> F::Output {
    use vmate_domain::client_config::ScopeMode;
    match mode {
        Some(ScopeMode::RouteDirect) => crate::runtime::scoped(&FORCED, Route::Direct, work).await,
        Some(ScopeMode::RouteProxy) => crate::runtime::scoped(&FORCED, Route::Proxy, work).await,
        _ => work.await,
    }
}

fn forced() -> Option<Route> {
    FORCED.with_borrow(|route| *route)
}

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

/// Bounded HTTP validator cache for `Route::Proxy` (`X-Vmate-Optimize: 1` +
/// `If-None-Match` / `304 Not Modified`), persisted to `cache/proxy_http.json` so 304 hits
/// survive Android process restarts. Cleared on sign-out (`forget`).
const PROXY_CACHE_FILE: &str = "proxy_http.json";
const PROXY_CACHE_MAX_ENTRIES: usize = 64;
const PROXY_CACHE_MAX_BYTES: usize = 512 * 1024;

#[derive(Clone, Serialize, Deserialize)]
struct StoredProxyEntry {
    key: String,
    etag: String,
    /// Trimmed HTML stored as UTF-8 string (compact on disk).
    body: String,
}

#[derive(Default)]
struct ProxyCache {
    entries: std::collections::HashMap<String, (String, Vec<u8>)>,
    order: std::collections::VecDeque<String>,
    total_bytes: usize,
}

impl ProxyCache {
    fn get(&self, key: &str) -> Option<(String, Vec<u8>)> {
        self.entries.get(key).cloned()
    }

    fn insert(&mut self, key: String, etag: String, body: Vec<u8>) {
        if body.len() > PROXY_CACHE_MAX_BYTES / 2 {
            return;
        }
        if let Some((_, old)) = self.entries.remove(&key) {
            self.total_bytes = self.total_bytes.saturating_sub(old.len());
            self.order.retain(|k| k != &key);
        }
        while self.entries.len() >= PROXY_CACHE_MAX_ENTRIES
            || self.total_bytes.saturating_add(body.len()) > PROXY_CACHE_MAX_BYTES
        {
            let Some(evict) = self.order.pop_front() else {
                break;
            };
            if let Some((_, removed)) = self.entries.remove(&evict) {
                self.total_bytes = self.total_bytes.saturating_sub(removed.len());
            }
        }
        self.total_bytes = self.total_bytes.saturating_add(body.len());
        self.order.push_back(key.clone());
        self.entries.insert(key, (etag, body));
    }

    fn snapshot_stored(&self) -> Vec<StoredProxyEntry> {
        self.order
            .iter()
            .filter_map(|key| {
                let (etag, body) = self.entries.get(key)?;
                let text = std::str::from_utf8(body).ok()?;
                Some(StoredProxyEntry {
                    key: key.clone(),
                    etag: etag.clone(),
                    body: text.to_owned(),
                })
            })
            .collect()
    }

    fn load_stored(&mut self, stored: Vec<StoredProxyEntry>) {
        self.clear();
        for entry in stored {
            self.insert(entry.key, entry.etag, entry.body.into_bytes());
        }
    }

    fn clear(&mut self) {
        self.entries.clear();
        self.order.clear();
        self.total_bytes = 0;
    }
}

/// The read pages the Worker trims and answers `304` for (`proxy/src/trim.ts`); both lists are
/// held to `vmate-shared/vectors/proxy_trim.json`. Anything else is neither asked to be trimmed
/// nor kept here: sign-in and OTP answers, outing writes, and pages whose parser reads what
/// trimming removes.
const TRIMMED_PATHS: [&str; 15] = [
    "/vtop/academics/common/StudentTimeTable",
    "/vtop/examinations/doSearchExamScheduleForStudent",
    "/vtop/examinations/doStudentMarkView",
    "/vtop/examinations/examGradeView/StudentGradeHistory",
    "/vtop/examinations/examGradeView/doStudentGradeView",
    "/vtop/examinations/examGradeView/getGradeViewDetails",
    "/vtop/getDateForSemesterPreview",
    "/vtop/getStudBioHistory",
    "/vtop/processViewAttendanceDetail",
    "/vtop/processViewCalendar",
    "/vtop/processViewStudentAttendance",
    "/vtop/processViewTimeTable",
    "/vtop/proctor/viewMessagesSendByProctor",
    "/vtop/proctor/viewProctorDetails",
    "/vtop/studentsRecord/StudentProfileAllView",
];

/// Whether `url` is one of [`TRIMMED_PATHS`], with no query.
fn is_trimmed_url(url: &str) -> bool {
    url.strip_prefix(DEFAULT_BASE_URL)
        .is_some_and(|path| TRIMMED_PATHS.contains(&path))
}

/// Canonical cache key for a VTOP POST/GET hop: strips volatile `_csrf`, `nocache`, and `x`
/// timestamps so ETags stay valid across session rotations and re-logins.
fn proxy_cache_key(hop: &Hop) -> String {
    let path = hop.url.strip_prefix(DEFAULT_BASE_URL).unwrap_or(&hop.url);
    let body_str = String::from_utf8_lossy(&hop.body);
    let mut parts: Vec<String> = Vec::new();
    if body_str.contains("Content-Disposition: form-data;") {
        // Multipart form (marks, exams, grades): extract non-volatile field name=value pairs.
        for chunk in body_str.split("name=\"") {
            let Some((name, rest)) = chunk.split_once('"') else {
                continue;
            };
            if matches!(name, "_csrf" | "nocache" | "x") {
                continue;
            }
            if let Some((_, after)) = rest.split_once("\r\n\r\n") {
                let val = after.split("\r\n--").next().unwrap_or("").trim();
                parts.push(format!("{name}={val}"));
            }
        }
    } else {
        for pair in body_str.split('&') {
            if pair.is_empty() {
                continue;
            }
            let name = pair.split_once('=').map_or(pair, |(k, _)| k);
            if matches!(name, "_csrf" | "nocache" | "x") {
                continue;
            }
            parts.push(pair.to_owned());
        }
    }
    parts.sort();
    format!("{}|{}|{}", hop.method, path, parts.join("&"))
}

/// The core's route state ([`Shared::routes`]).
#[derive(Default)]
pub(crate) struct State {
    plan: RoutePlan,
    proxy: Option<ProxyUrl>,
    /// The span and route of the last "route used" line: one line per call, not per hop.
    logged: Option<(Option<u64>, Route)>,
    /// Bounded ETag validator cache for Proxy conditional requests.
    cache: ProxyCache,
    /// On-disk persistence path (`cacheDir/proxy_http.json`).
    cache_path: Option<std::path::PathBuf>,
    /// Counts sign-outs, so a page asked for before one is not kept after it.
    sign_outs: u64,
}

impl State {
    /// Writes the cache's file. Called with the state locked, so it can't land after the removal
    /// in [`forget`].
    fn persist(&self, shared: &Shared) {
        if let Some(path) = &self.cache_path
            && let Ok(bytes) = serde_json::to_vec(&self.cache.snapshot_stored())
        {
            #[expect(
                clippy::let_underscore_must_use,
                reason = "best-effort cache persistence; in-memory cache still holds the entry"
            )]
            let _ = shared.fs.write_atomic(path, &bytes);
        }
    }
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

    /// Keeps a trimmed page for its next `If-None-Match`, unless the student has signed out since
    /// it was asked for (`sign_outs` then).
    fn keep_page(&self, sign_outs: u64, key: String, etag: String, body: Vec<u8>) {
        let mut state = self.routes();
        if state.sign_outs == sign_outs {
            state.cache.insert(key, etag, body);
            state.persist(self);
        }
    }

    #[cfg(test)]
    pub(crate) fn set_proxy_for_test(&self, url: &str, now: i64) {
        let mut state = self.routes();
        state.plan.choose(Route::Proxy);
        state.proxy = Some(ProxyUrl {
            server: "https://edge.sim".into(),
            url: url.into(),
            fetched: now,
        });
    }
}

/// Loads the saved choice and Proxy ETag validator cache; called when the core opens.
pub(crate) fn load(core: &Core) {
    let chosen = core.read::<Stored>(FILE).unwrap_or_default().route;
    let server = core.forwarding_server();
    info!(?chosen, "route");
    let proxy = core
        .read::<ProxyUrl>(PROXY_FILE)
        .filter(|proxy| proxy.server == server);
    let cache_path = core.cache.join(PROXY_CACHE_FILE);
    let mut stored_cache = core
        .shared
        .fs
        .read_bytes(&cache_path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Vec<StoredProxyEntry>>(&bytes).ok())
        .unwrap_or_default();
    // Older builds also kept pages outside the list, an OTP in one's key.
    let stored = stored_cache.len();
    stored_cache.retain(|entry| {
        let path = entry.key.split('|').nth(1);
        path.is_some_and(|path| TRIMMED_PATHS.contains(&path))
    });
    let dropped = stored_cache.len() != stored;
    let mut state = core.shared.routes();
    state.plan.choose(chosen);
    state.proxy = proxy;
    state.cache_path = Some(cache_path);
    state.cache.load_stored(stored_cache);
    if dropped {
        state.persist(&core.shared);
    }
}

/// Back to Direct with nothing skipped (signed out: the next student picks their own).
pub(crate) fn forget(shared: &Shared) {
    let mut state = shared.routes();
    state.plan.forget();
    state.cache.clear();
    state.sign_outs += 1;
    if let Some(path) = &state.cache_path {
        #[expect(
            clippy::let_underscore_must_use,
            reason = "best-effort cache removal on sign-out; file may not exist"
        )]
        let _ = shared.fs.remove_file(path);
    }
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
            if forced().unwrap_or_else(|| state.plan.chosen()) != Route::Proxy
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
        retry: hop.retry,
    }
}

/// `value` with origin `from` swapped for `to`.
fn reorigin(value: &str, from: &str, to: &str) -> String {
    match value.strip_prefix(from) {
        Some(rest) => format!("{to}{rest}"),
        None => value.to_string(),
    }
}

/// Outcome of attempting one hop through the proxy Worker.
enum ProxyTry {
    /// Proxy answered for VTOP (including VTOP's own HTML 5xx).
    Answered(HopResponse),
    /// Proxy returned a JSON `502`–`504` (`vtop_unreachable` / `vtop_timeout`), proving the phone
    /// has internet. Try Direct in case only the proxy is blocked; if Direct fails to connect too,
    /// keep this outage response so VTOP isn't misreported as "No internet".
    ProxyOutage(HopResponse),
    /// No answer came back through the proxy. VTOP may still have got the request.
    Unanswered(TransportError),
}

impl Routed {
    /// `hop` through the proxy at `proxy`.
    async fn proxied(&self, hop: &Hop, proxy: &str) -> ProxyTry {
        let cache_key = is_trimmed_url(&hop.url).then(|| proxy_cache_key(hop));
        // Held from here, so a `304` always has the page its `ETag` was sent for.
        let (kept, sign_outs) = {
            let state = self.1.routes();
            let kept = cache_key.as_deref().and_then(|key| state.cache.get(key));
            (kept, state.sign_outs)
        };

        let mut proxied = copy(hop);
        proxied.url = reorigin(&hop.url, DEFAULT_BASE_URL, proxy);
        for (name, value) in &mut proxied.headers {
            if name.eq_ignore_ascii_case("origin") || name.eq_ignore_ascii_case("referer") {
                *value = reorigin(value, DEFAULT_BASE_URL, proxy);
            }
        }
        if cache_key.is_some() {
            proxied
                .headers
                .push(("x-vmate-optimize".to_owned(), "1".to_owned()));
            if let Some((etag, _)) = &kept {
                proxied
                    .headers
                    .push(("if-none-match".to_owned(), etag.clone()));
            }
        }
        match self.0.send(proxied).await {
            // The proxy's own errors are JSON; VTOP's are HTML.
            Ok(mut response)
                if matches!(response.status, 502..=504)
                    && response
                        .header("content-type")
                        .is_some_and(|kind| kind.contains("json")) =>
            {
                response.url = reorigin(&response.url, proxy, DEFAULT_BASE_URL);
                warn!(status = response.status, "proxy returned error");
                ProxyTry::ProxyOutage(response)
            }
            Ok(response)
                if response.status == 304
                    && let Some((_, body)) = kept =>
            {
                self.1.used(Route::Proxy);
                ProxyTry::Answered(HopResponse::whole(
                    200,
                    response.headers,
                    reorigin(&response.url, proxy, DEFAULT_BASE_URL),
                    body,
                ))
            }
            Ok(mut response) => {
                response.url = reorigin(&response.url, proxy, DEFAULT_BASE_URL);
                for (name, value) in &mut response.headers {
                    if name.eq_ignore_ascii_case("location") {
                        *value = reorigin(value, proxy, DEFAULT_BASE_URL);
                    }
                }
                if response.status == 200
                    && let Some(key) = cache_key
                    && let Some(etag) = response.header("etag").map(str::to_owned)
                {
                    let status = response.status;
                    let headers = std::mem::take(&mut response.headers);
                    let url = std::mem::take(&mut response.url);
                    let body = match response.bytes().await {
                        Ok(body) => body,
                        Err(error) => return ProxyTry::Unanswered(error),
                    };
                    self.1.keep_page(sign_outs, key, etag, body.clone());
                    self.1.used(Route::Proxy);
                    return ProxyTry::Answered(HopResponse::whole(status, headers, url, body));
                }
                self.1.used(Route::Proxy);
                ProxyTry::Answered(response)
            }
            Err(error) => {
                warn!(%error, "proxy transport failed");
                self.1.failed(
                    Route::Proxy,
                    "Couldn't reach Data saver — switched to Direct",
                );
                ProxyTry::Unanswered(error)
            }
        }
    }
}

impl Transport for Routed {
    fn send(&self, hop: Hop) -> HopFuture<'_> {
        Box::pin(async move {
            if !hop.url.starts_with(&format!("{DEFAULT_BASE_URL}/")) {
                if VTOP_ONLY.with_borrow(Option::is_some) {
                    return Err(TransportError::Other("VTOP redirected off site".into()));
                }
                return self.0.send(hop).await;
            }
            // Downloads go straight to VTOP, as Android's DownloadManager does.
            let download = hop.method == "HEAD" || hop.download_to.is_some();
            // A write VTOP may have got is never sent a second time, not even over the other route:
            // an outing applied twice is two outings. (A phone can't tell a refused connection from
            // a lost one, so that is no proof it wasn't sent.)
            let send_once = !hop.retry && hop.method != "GET";
            let mut proxy_outage = None;
            let proxy_only = forced() == Some(Route::Proxy);
            if !download
                && self.1.features.load().proxy
                && forced().map_or_else(
                    || self.1.active(Route::Proxy),
                    |route| route == Route::Proxy,
                )
            {
                let proxy = self
                    .1
                    .routes()
                    .proxy
                    .as_ref()
                    .map(|proxy| proxy.url.clone());
                if let Some(proxy) = proxy {
                    match self.proxied(&hop, &proxy).await {
                        ProxyTry::Answered(response) => return Ok(response),
                        ProxyTry::ProxyOutage(response) if send_once || proxy_only => {
                            return Ok(response);
                        }
                        ProxyTry::ProxyOutage(response) => proxy_outage = Some(response),
                        ProxyTry::Unanswered(error) if send_once || proxy_only => {
                            return Err(error);
                        }
                        ProxyTry::Unanswered(_) => {}
                    }
                }
            }
            if proxy_only {
                return Err(TransportError::Other("Required proxy unavailable".into()));
            }
            match self.0.send(hop).await {
                Ok(response) => {
                    if proxy_outage.is_some() && !matches!(response.status, 502..=504) {
                        self.1.failed(
                            Route::Proxy,
                            "Data saver returned an error — switched to Direct",
                        );
                    }
                    self.1.used(Route::Direct);
                    Ok(response)
                }
                Err(error) if !error.is_timeout() => match proxy_outage {
                    Some(outage) => Ok(outage),
                    None => Err(error),
                },
                Err(error) => Err(error),
            }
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
