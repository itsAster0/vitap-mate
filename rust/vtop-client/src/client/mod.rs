//! The VTOP client. Login lives in [`auth`], the security OTP in [`otp`],
//! CAPTCHA solving in `vtop_proto::captcha`; every read page runs from its
//! `vtop_proto::spec` through [`VtopClient::fetch`], and the outing writes and
//! downloads have a module each.
//!
//! Fetchers take `&self`, so one signed-in client can serve several requests
//! at once. Login and OTP take `&mut self` because they drive a multi-step
//! flow that must not interleave with itself.

mod auth;
mod course_page;
mod email_otp;
mod hostel;
mod http;
mod otp;
mod transport;

use std::sync::{Arc, Mutex, MutexGuard};

use log::{error, info, warn};

use crate::clock::{SystemClock, VtopClock};
use crate::config::VtopConfig;
use crate::error::{VtopError, VtopResult};
use crate::inputs::{Password, RegistrationNumber, Username};
use crate::session::{
    CookieStore, ResettableJar, SessionManager, SessionState, parse_cookie_pairs,
};
use crate::types::PersistedVtopSession;
use vtop_proto::http::{Method, Request, join_url, url_parts};
use vtop_proto::machine::{Machine, Signed, Step};
use vtop_proto::spec::{PageSpec, Query};

pub use course_page::{CourseFile, CourseFileInfo, FileLink};
#[cfg(feature = "reqwest")]
pub use email_otp::EmailOtpLogin;
pub use hostel::{
    GeneralOutingApplication, OutingKind, WeekendOutingApplication, check_general_outing,
    check_weekend_outing,
};
pub use http::VITAP_INTERMEDIATE_CA_PEM;
#[cfg(feature = "reqwest")]
pub use http::https_client;
#[cfg(feature = "reqwest")]
pub(crate) fn reqwest_transport(client: reqwest::Client) -> Arc<dyn Transport> {
    Arc::new(transport::Reqwest(client))
}
pub use transport::{Hop, HopFuture, HopResponse, Transport, TransportError};

const AUTH: &str = "rust.auth";
const NETWORK: &str = "rust.network";

/// Redirects followed per request, like a browser's limit.
const MAX_REDIRECTS: usize = 10;

/// Pause before the single retry of a failed VTOP request.
const RETRY_DELAY: std::time::Duration = std::time::Duration::from_millis(400);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AuthStage {
    Idle,
    LoggingIn,
    AwaitingOtp { issued_at_unix_seconds: u64 },
}

#[derive(Debug, Clone)]
struct Credentials {
    username: Username,
    password: Password,
}

/// Mutable session data. Held behind a mutex that is never kept across an
/// `.await`, so fetchers can share one client.
#[derive(Debug)]
struct ClientState {
    session: SessionManager,
    auth_stage: AuthStage,
    /// Unix seconds of the last real password (+ OTP) login. Restoring or
    /// validating a session does not change it.
    logged_in_at: Option<u64>,
}

/// The CSRF token and registration number every authenticated POST needs.
struct AuthorizedRequest {
    csrf: String,
    registration_number: RegistrationNumber,
}

enum Jar {
    Default(Arc<ResettableJar>),
    Custom(Arc<dyn CookieStore>),
}

impl Jar {
    fn as_store(&self) -> &dyn CookieStore {
        match self {
            Self::Default(jar) => jar.as_ref(),
            Self::Custom(store) => store.as_ref(),
        }
    }
}

pub struct VtopClient {
    transport: Arc<dyn Transport>,
    config: Arc<VtopConfig>,
    jar: Jar,
    clock: Arc<dyn VtopClock>,
    credentials: Option<Credentials>,
    state: Mutex<ClientState>,
    /// Serialises session validation so concurrent fetches on a restored
    /// session hit `/vtop/content` once, not once each.
    validation: crate::sync::RwLock<()>,
    auth_flow_id: u64,
}

impl std::fmt::Debug for VtopClient {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("VtopClient")
            .field("base_url", &self.config.base_url)
            .field("authenticated", &self.is_authenticated())
            .finish_non_exhaustive()
    }
}

/// Builds a [`VtopClient`] for credentials, a saved session, or both.
#[derive(Default)]
pub struct VtopClientBuilder {
    config: VtopConfig,
    transport: Option<Arc<dyn Transport>>,
    cookies: Option<Arc<dyn CookieStore>>,
    clock: Option<Arc<dyn VtopClock>>,
}

impl std::fmt::Debug for VtopClientBuilder {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("VtopClientBuilder")
            .field("config", &self.config)
            .field("transport", &self.transport)
            .field("cookies", &self.cookies)
            .field("custom_clock", &self.clock.is_some())
            .finish()
    }
}

impl VtopClientBuilder {
    pub fn config(mut self, config: VtopConfig) -> Self {
        self.config = config;
        self
    }

    /// Sends every hop through `transport` instead of the default one.
    pub fn transport(mut self, transport: Arc<dyn Transport>) -> Self {
        self.transport = Some(transport);
        self
    }

    /// Keeps the session's cookies in `store` instead of a jar of its own.
    pub fn cookie_store(mut self, store: Arc<dyn CookieStore>) -> Self {
        self.cookies = Some(store);
        self
    }

    /// Uses `clock` for timestamps, cookie expiry and retry pauses instead of [`SystemClock`].
    pub fn clock(mut self, clock: Arc<dyn VtopClock>) -> Self {
        self.clock = Some(clock);
        self
    }

    fn build(self, credentials: Option<Credentials>) -> VtopResult<VtopClient> {
        let clock: Arc<dyn VtopClock> = self.clock.unwrap_or_else(|| Arc::new(SystemClock));
        let jar = match self.cookies {
            Some(store) => Jar::Custom(store),
            None => Jar::Default(Arc::new(ResettableJar::with_clock(clock.clone()))),
        };
        let transport = match self.transport {
            Some(transport) => transport,
            None => default_transport(&self.config)?,
        };
        Ok(VtopClient {
            transport,
            config: Arc::new(self.config),
            jar,
            clock,
            credentials,
            state: Mutex::new(ClientState {
                session: SessionManager::new(),
                auth_stage: AuthStage::Idle,
                logged_in_at: None,
            }),
            validation: crate::sync::RwLock::default(),
            auth_flow_id: 0,
        })
    }

    /// A client that can log in. The username is upper-cased, as VTOP expects.
    pub fn with_credentials(
        self,
        username: Username,
        password: Password,
    ) -> VtopResult<VtopClient> {
        self.build(Some(Credentials {
            username: username.to_uppercase(),
            password,
        }))
    }

    /// A client that resumes `state` and cannot log in by itself.
    ///
    /// A state carrying a CSRF token and registration number is trusted as
    /// signed in; if VTOP disagrees, the first fetch fails with
    /// [`VtopError::SessionExpired`]. A bare cookie is checked against VTOP
    /// on first use.
    pub fn with_session(self, state: &SessionState) -> VtopResult<VtopClient> {
        let client = self.build(None)?;
        client.resume_session(state)?;
        Ok(client)
    }
}

impl VtopClient {
    pub fn builder() -> VtopClientBuilder {
        VtopClientBuilder::default()
    }

    /// Replaces this client's clock (and its default cookie jar's clock, when
    /// no custom [`CookieStore`] was supplied).
    pub fn with_clock(mut self, clock: Arc<dyn VtopClock>) -> Self {
        if let Jar::Default(ref jar) = self.jar {
            jar.set_clock(clock.clone());
        }
        self.clock = clock;
        self
    }

    /// The clock this client uses for timestamps, cookie expiry and sleeps.
    pub fn clock(&self) -> &Arc<dyn VtopClock> {
        &self.clock
    }

    fn state(&self) -> MutexGuard<'_, ClientState> {
        // A panic while holding this lock cannot leave the plain data inside
        // half-updated in a way that matters, so recover instead of failing.
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn vtop_url(&self) -> VtopResult<String> {
        let url = self.config.url("/vtop");
        url_parts(&url)
            .map(|_| url.clone())
            .ok_or_else(|| VtopError::ConfigurationError(format!("invalid base URL: {url}")))
    }

    fn auth_log(&self, level: log::Level, stage: &str, message: impl AsRef<str>) {
        log::log!(
            target: AUTH,
            level,
            "auth.flow#{} {} {}",
            self.auth_flow_id,
            stage,
            message.as_ref()
        );
    }

    /// Logs a request's method and URL without its query: download URLs
    /// carry the CSRF token there.
    fn log_request(context: &str, method: &str, url: &str) {
        let url = url.split_once('?').map_or(url, |(path, _)| path);
        info!(target: NETWORK, "request {context} {method} {url}");
    }

    /// Logs which cookies are present, never their values.
    fn log_cookie_names(&self, context: &str) {
        let names = self.cookie_header().map_or_default(|header| {
            parse_cookie_pairs(&header)
                .into_iter()
                .map(|(name, _)| name)
                .collect::<Vec<_>>()
                .join(",")
        });
        let external = self.state().session.external_cookie_header().is_some();
        info!(
            target: AUTH,
            "auth.flow#{} {context}: cookies=[{names}] external_header={external}",
            self.auth_flow_id
        );
    }

    fn reset_session_state(&self) {
        self.reset_auth_state();
        self.jar.as_store().clear();
    }

    /// [`Self::reset_session_state`] without touching the cookies.
    fn reset_auth_state(&self) {
        let mut state = self.state();
        state.session.clear();
        state.auth_stage = AuthStage::Idle;
        state.logged_in_at = None;
    }

    fn mark_session_expired(&self, context: &str, reason: &str) {
        self.reset_session_state();
        self.auth_log(
            log::Level::Warn,
            context,
            format!("session marked expired because {reason}"),
        );
    }

    /// Makes sure the session is signed in and returns what an
    /// authenticated form post needs.
    async fn authorize(&self, context: &str) -> VtopResult<AuthorizedRequest> {
        self.ensure_authenticated_session()
            .await?
            .ok_or(VtopError::SessionExpired)?;
        let state = self.state();
        let csrf = state
            .session
            .csrf_token()
            .ok_or_else(|| missing_csrf_error(context))?;
        let registration_number = state
            .session
            .registration_number()
            .cloned()
            .ok_or(VtopError::RegistrationParsingError)?;
        Ok(AuthorizedRequest {
            csrf,
            registration_number,
        })
    }

    /// Sends `request` and returns the response as it came, retrying once
    /// after a short pause when the connection fails or VTOP answers with a
    /// 5xx. A timeout, or a 504 from the proxy giving up on VTOP, is not
    /// retried: VTOP is slow, and a second request only adds to its load.
    async fn send_retrying(&self, context: &str, request: &Request) -> VtopResult<HopResponse> {
        let retry = || async {
            self.clock.sleep(RETRY_DELAY).await;
            self.send_request(request.clone())
                .await
                .map_err(|error| send_error(&format!("{context}.retry"), error))
        };
        match self.send_request(request.clone()).await {
            Ok(response) if response.status < 500 || response.status == 504 => Ok(response),
            Ok(response) => {
                warn!(
                    target: NETWORK,
                    "{context}: VTOP returned HTTP {}, retrying once", response.status
                );
                retry().await
            }
            Err(error) if error.is_timeout() => {
                warn!(target: NETWORK, "{context}: {error}");
                Err(slow_vtop_error(context))
            }
            Err(error) if error.is_connect() => {
                warn!(target: NETWORK, "{context}: {error}, retrying once");
                retry().await
            }
            Err(error) => Err(send_error(&format!("{context}.send"), error)),
        }
    }

    /// What a signed-in request needs, signing in first when the session
    /// is not.
    async fn signed(&self, context: &str) -> VtopResult<Signed> {
        let auth = self.authorize(context).await?;
        Ok(Signed {
            base_url: self.config.base_url.trim_end_matches('/').to_string(),
            csrf: auth.csrf,
            registration_number: auth.registration_number.to_string(),
        })
    }

    /// Read page `spec` for `query`: the arguments checked, then signed in if
    /// needed and fetched and parsed.
    pub async fn fetch<T>(&self, spec: &PageSpec<T>, query: &Query<'_>) -> VtopResult<T> {
        const LARGE_EMPTY_PAGE_BYTES: usize = 12 * 1024;
        let start = (spec.build)(query)?;
        let signed = self.signed(spec.name).await?;
        let (output, max_body_bytes) = self
            .run_measured(spec.name, start(signed, self.clock.now_unix()))
            .await?;
        if max_body_bytes >= LARGE_EMPTY_PAGE_BYTES && (spec.is_empty)(&output) {
            warn!(
                target: NETWORK,
                "{}: large VTOP page ({max_body_bytes}B) parsed empty (possible VTOP layout change)",
                spec.name
            );
        }
        Ok(output)
    }

    /// Incremental academic calendar fetch: reuses `cached_entries` for past months strictly
    /// before `current_ym` (`(year, month)` 1-12) and only asks VTOP for current/future months
    /// (plus any past month absent from `cached_entries`).
    pub async fn fetch_academic_calendar_incremental(
        &self,
        semester: &str,
        cached_entries: Vec<vtop_proto::types::CalendarEntry>,
        current_ym: (u32, u32),
    ) -> VtopResult<vtop_proto::types::AcademicCalendarData> {
        let semester = vtop_proto::inputs::SemesterId::parse(semester)?;
        let signed = self
            .signed(vtop_proto::spec::ACADEMIC_CALENDAR.name)
            .await?;
        let machine = vtop_proto::pages::AcademicCalendar::incremental(
            signed,
            semester,
            self.clock.now_unix(),
            cached_entries,
            current_ym,
        );
        self.run(vtop_proto::spec::ACADEMIC_CALENDAR.name, machine)
            .await
    }

    /// Runs a `vtop-proto` machine over the transport. Each request goes through
    /// [`Self::send_retrying`] (redirects followed, cookies kept), or once
    /// when the request says so; a dead session resets the session.
    async fn run<M: Machine>(&self, context: &str, machine: M) -> VtopResult<M::Output> {
        let (output, _) = self.run_measured(context, machine).await?;
        Ok(output)
    }

    async fn run_measured<M: Machine>(
        &self,
        context: &str,
        mut machine: M,
    ) -> VtopResult<(M::Output, usize)> {
        let mut step = machine.start();
        // The last answer's status: a VTOP error after a 5xx resets the
        // session, as it always has; one the machine found in a page does
        // not.
        let mut last_status = 0;
        let mut max_body_bytes = 0usize;
        loop {
            let request = match step {
                Step::Send(request) => request,
                Step::Done(Ok(output)) => return Ok((output, max_body_bytes)),
                Step::Done(Err(error)) => {
                    let expired = matches!(error, VtopError::SessionExpired)
                        || (matches!(error, VtopError::VtopServerError(_)) && last_status >= 500);
                    if expired {
                        self.mark_session_expired(context, &format!("VTOP answered: {error}"));
                    } else {
                        warn!(target: NETWORK, "{context}: {error}");
                    }
                    return Err(error);
                }
            };
            let method = match request.method {
                Method::Get => "GET",
                Method::Post => "POST",
                Method::Head => "HEAD",
            };
            Self::log_request(&format!("{context}.send"), method, &request.url);
            let answer = async {
                let response = if request.retry {
                    self.send_retrying(context, &request).await?
                } else {
                    self.send_request(request)
                        .await
                        .map_err(|error| send_error(&format!("{context}.send"), error))?
                };
                response
                    .read()
                    .await
                    .map_err(|error| send_error(&format!("{context}.body"), error))
            }
            .await;
            let response = match answer {
                Ok(response) => response,
                Err(error) => {
                    return machine
                        .unanswered()
                        .map(|output| (output, max_body_bytes))
                        .ok_or(error);
                }
            };
            last_status = response.status;
            if response.status == 200 {
                max_body_bytes = max_body_bytes.max(response.body.len());
            }
            step = machine.feed(response);
        }
    }

    /// Sends a request with this session's cookies and follows redirects,
    /// storing every `Set-Cookie` along the way. Each hop goes through the
    /// [`Transport`] (shared between sessions, one warm connection pool), so
    /// cookies and the default headers are added here. An explicit `Cookie`
    /// header on the request wins over the jar for the first hop. Logs the
    /// answer: host, path, status, size when known and time, redirects
    /// included; or the failure.
    pub(super) async fn send_request(
        &self,
        request: Request,
    ) -> Result<HopResponse, TransportError> {
        self.send_to(request, None).await
    }

    /// Sends a single HTTP hop with this session's cookies without following redirects
    /// or mutating the cookie jar from `Set-Cookie` headers.
    pub(super) async fn send_single_hop(
        &self,
        request: Request,
    ) -> Result<HopResponse, TransportError> {
        #[cfg(not(target_arch = "wasm32"))]
        let started = std::time::Instant::now();
        #[cfg(target_arch = "wasm32")]
        let started = web_time::Instant::now();
        let place = |url: &str| {
            url_parts(url).map_or_else(String::new, |(_, host, path)| format!("{host}{path}"))
        };
        let method = match request.method {
            Method::Get => "GET",
            Method::Post => "POST",
            Method::Head => "HEAD",
        };
        let retry = request.retry;
        let (url, mut headers, body) = (request.url, request.headers, request.body);
        if !headers
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case("cookie"))
            && let Some(cookies) = self.jar.as_store().header_for(&url)
        {
            headers.push(("cookie".to_string(), cookies));
        }
        let hop = self.hop(method, url.clone(), headers, body, retry);
        let response = match self.transport.send(hop).await {
            Ok(response) => response,
            Err(error) => {
                warn!(
                    target: NETWORK,
                    "failed {} {}ms: {error}",
                    place(&url),
                    started.elapsed().as_millis()
                );
                return Err(error);
            }
        };
        let size = response
            .content_length()
            .map_or(String::new(), |bytes| format!(" {bytes}B"));
        info!(
            target: NETWORK,
            "response {} {}{size} {}ms",
            place(&response.url),
            response.status,
            started.elapsed().as_millis()
        );
        Ok(response)
    }

    /// [`Self::send_request`], each hop's body going to the file
    /// `download_to` when the transport can write it there.
    async fn send_to(
        &self,
        request: Request,
        download_to: Option<&std::path::Path>,
    ) -> Result<HopResponse, TransportError> {
        #[cfg(not(target_arch = "wasm32"))]
        let started = std::time::Instant::now();
        #[cfg(target_arch = "wasm32")]
        let started = web_time::Instant::now();
        let place = |url: &str| {
            url_parts(url).map_or_else(String::new, |(_, host, path)| format!("{host}{path}"))
        };
        let mut method = match request.method {
            Method::Get => "GET",
            Method::Post => "POST",
            Method::Head => "HEAD",
        };
        let retry = request.retry;
        let (mut url, mut headers, mut body) = (request.url, request.headers, request.body);
        let mut hops = 0;
        loop {
            if !headers
                .iter()
                .any(|(name, _)| name.eq_ignore_ascii_case("cookie"))
                && let Some(cookies) = self.jar.as_store().header_for(&url)
            {
                headers.push(("cookie".to_string(), cookies));
            }
            let mut hop = self.hop(method, url.clone(), headers, body, retry);
            hop.download_to = download_to.map(std::path::Path::to_path_buf);
            let response = match self.transport.send(hop).await {
                Ok(response) => response,
                Err(error) => {
                    warn!(
                        target: NETWORK,
                        "failed {} {}ms: {error}",
                        place(&url),
                        started.elapsed().as_millis()
                    );
                    return Err(error);
                }
            };
            let set_cookies: Vec<&str> = response
                .headers
                .iter()
                .filter(|(name, _)| name.eq_ignore_ascii_case("set-cookie"))
                .map(|(_, value)| value.as_str())
                .collect();
            if !set_cookies.is_empty() {
                self.jar.as_store().set_cookies(&url, &set_cookies);
            }

            // 307/308 would need the original body again; VTOP only uses
            // 301/302/303, which continue as a GET (a HEAD stays a HEAD).
            let next = (matches!(response.status, 301..=303) && hops < MAX_REDIRECTS)
                .then(|| response.header("location"))
                .flatten()
                .and_then(|location| join_url(&url, location));
            let Some(next) = next else {
                let size = response
                    .content_length()
                    .map_or(String::new(), |bytes| format!(" {bytes}B"));
                info!(
                    target: NETWORK,
                    "response {} {}{size} {}ms",
                    place(&response.url),
                    response.status,
                    started.elapsed().as_millis()
                );
                return Ok(response);
            };
            hops += 1;
            let method_next = if method == "HEAD" { "HEAD" } else { "GET" };
            (method, url, headers, body) = (method_next, next, Vec::new(), Vec::new());
        }
    }

    /// One [`Hop`]: `headers` (names in lower case), then the default
    /// headers they lack.
    fn hop(
        &self,
        method: &str,
        url: String,
        headers: Vec<(String, String)>,
        body: Vec<u8>,
        retry: bool,
    ) -> Hop {
        let mut headers: Vec<(String, String)> = headers
            .into_iter()
            .map(|(name, value)| (name.to_ascii_lowercase(), value))
            .collect();
        for (name, value) in http::DEFAULT_HEADERS {
            if !headers.iter().any(|(present, _)| present == name) {
                headers.push((name.to_string(), value.to_string()));
            }
        }
        Hop {
            method: method.to_string(),
            url,
            headers,
            body,
            timeout: self.config.request_timeout,
            connect_timeout: self.config.connect_timeout,
            download_to: None,
            retry,
        }
    }

    /// Sends `request` (redirects followed, no retry) with its body going
    /// to the file `to`: the transport writes it there when it can (the
    /// app's), else it streams here. Returns the head, the body's first
    /// bytes and its size; the caller checks them and removes `to` when the
    /// answer is not the file. Nothing stays at `to` when sending fails.
    pub(super) async fn download(
        &self,
        context: &str,
        request: Request,
        to: &std::path::Path,
    ) -> VtopResult<(vtop_proto::http::Response, u64)> {
        Self::log_request(context, "GET", &request.url);
        let result = async {
            let mut response = self
                .send_to(request, Some(to))
                .await
                .map_err(|error| send_error(&format!("{context}.send"), error))?;
            let mut head = response.head();
            let size = match response.saved_size() {
                Some(size) => size,
                None => {
                    use std::io::Write;
                    let io =
                        |error: std::io::Error| network_error(&format!("{context}.file"), error);
                    let mut file = std::fs::File::create(to).map_err(io)?;
                    let mut size = 0u64;
                    while let Some(chunk) = response
                        .chunk()
                        .await
                        .map_err(|error| send_error(&format!("{context}.chunk"), error))?
                    {
                        file.write_all(&chunk).map_err(io)?;
                        size += chunk.len() as u64;
                    }
                    file.sync_all().map_err(io)?;
                    size
                }
            };
            head.body = first_bytes(to, 8);
            Ok((head, size))
        }
        .await;
        if result.is_err() {
            #[expect(
                clippy::let_underscore_must_use,
                reason = "the download's error is the one returned; the file may not exist"
            )]
            let _ = std::fs::remove_file(to);
        }
        result
    }

    // ---- session import / export ----------------------------------------

    /// Adds cookies from outside the client (saved session, WebView bridge,
    /// server request) and marks the session as needing validation.
    pub fn import_cookie_header(&self, cookie: &str) -> VtopResult<()> {
        if cookie.trim().is_empty() {
            return Ok(());
        }
        let url = self.vtop_url()?;
        let pairs = parse_cookie_pairs(cookie);
        if pairs.is_empty() {
            self.jar.as_store().set_cookies(&url, &[cookie]);
        } else {
            let lines: Vec<String> = pairs
                .into_iter()
                .map(|(name, value)| format!("{name}={value}"))
                .collect();
            self.jar
                .as_store()
                .set_cookies(&url, &lines.iter().map(String::as_str).collect::<Vec<_>>());
        }
        self.state()
            .session
            .set_external_cookie_header(cookie.to_string());
        Ok(())
    }

    /// The `Cookie` header this client would send to VTOP.
    pub fn cookie_header(&self) -> Option<String> {
        self.vtop_url()
            .ok()
            .and_then(|url| self.jar.as_store().header_for(&url))
    }

    /// Restores a session saved by [`Self::export_persisted_session`].
    ///
    /// When the snapshot carries the CSRF token and registration number the
    /// session is trusted as signed in straight away (no `/vtop/content`
    /// round trip); if VTOP has dropped it, the first fetch fails with
    /// [`VtopError::SessionExpired`]. Older snapshots with only cookies are
    /// validated on first use. A snapshot without cookies keeps the ones in
    /// the cookie store (one that outlives the client, as the app's).
    pub fn restore_persisted_session(&self, session: &PersistedVtopSession) -> VtopResult<()> {
        self.auth_log(
            log::Level::Info,
            "session.restore",
            "restoring persisted session",
        );
        let snapshot = SessionState {
            cookies: session.cookies.clone().unwrap_or_default(),
            csrf_token: session.csrf_token.clone(),
            registration_number: session.registration_number.clone(),
            otp_issued_at: None,
            logged_in_at: session.logged_in_at,
        };
        self.resume(&snapshot, session.cookies.is_none())?;
        self.log_cookie_names("restore_session_snapshot");
        Ok(())
    }

    pub fn export_persisted_session(&self, saved_at_epoch_ms: u64) -> PersistedVtopSession {
        let state = self.session_state();
        PersistedVtopSession {
            username: self
                .credentials
                .as_ref()
                .map_or_default(|credentials| credentials.username.as_str().to_string()),
            saved_at_epoch_ms,
            cookies: (!state.cookies.is_empty()).then_some(state.cookies),
            csrf_token: state.csrf_token,
            registration_number: state.registration_number,
            logged_in_at: state.logged_in_at,
        }
    }

    /// A portable snapshot of this session for a stateless caller to keep.
    pub fn session_state(&self) -> SessionState {
        let cookies = self.cookie_header().unwrap_or_default();
        let state = self.state();
        SessionState {
            cookies,
            csrf_token: state.session.csrf_token(),
            registration_number: state
                .session
                .registration_number()
                .map(|number| number.as_str().to_string()),
            otp_issued_at: match state.auth_stage {
                AuthStage::AwaitingOtp {
                    issued_at_unix_seconds,
                } => Some(issued_at_unix_seconds),
                _ => None,
            },
            logged_in_at: state.logged_in_at,
        }
    }

    /// Replaces this client's session with `snapshot` (for example one the
    /// engine logged in for). With a CSRF token and registration number
    /// the session is trusted as signed in; with a pending OTP it waits for
    /// [`Self::submit_security_otp`]; with only cookies it is validated on
    /// first use.
    pub fn resume_session(&self, snapshot: &SessionState) -> VtopResult<()> {
        self.resume(snapshot, false)
    }

    /// [`Self::resume_session`]; with `keep_cookies`, the store's cookies
    /// stay and `snapshot.cookies` is not read.
    fn resume(&self, snapshot: &SessionState, keep_cookies: bool) -> VtopResult<()> {
        let registration_number = snapshot
            .registration_number
            .as_deref()
            .map(RegistrationNumber::parse)
            .transpose()?;
        if keep_cookies {
            self.reset_auth_state();
        } else {
            self.reset_session_state();
            self.import_cookie_header(&snapshot.cookies)?;
        }
        let mut state = self.state();
        state.logged_in_at = snapshot.logged_in_at;
        if let Some(csrf) = snapshot.csrf_token.clone() {
            state.session.set_csrf_token(csrf);
        }
        if let Some(issued_at_unix_seconds) = snapshot.otp_issued_at {
            state.session.set_cookie_external(false);
            state.auth_stage = AuthStage::AwaitingOtp {
                issued_at_unix_seconds,
            };
        } else if let Some(registration_number) = registration_number {
            state.session.set_registration_number(registration_number);
            // Without a CSRF token the cookies are checked with VTOP before use; the regno
            // stays known either way.
            if snapshot.csrf_token.is_some() {
                state.session.set_authenticated(true);
            }
        }
        Ok(())
    }

    /// Unix seconds of the last real login on this session, if known.
    pub fn logged_in_at(&self) -> Option<u64> {
        self.state().logged_in_at
    }

    /// Unix seconds at which the pending security OTP was issued, when a login waits for one.
    /// Unlike [`Self::session_state`] it reads no cookies.
    pub fn otp_issued_at(&self) -> Option<u64> {
        let stage = self.state().auth_stage;
        match stage {
            AuthStage::AwaitingOtp {
                issued_at_unix_seconds,
            } => Some(issued_at_unix_seconds),
            _ => None,
        }
    }

    // ---- simple accessors ------------------------------------------------

    pub fn is_authenticated(&self) -> bool {
        self.state().session.is_authenticated()
    }

    pub fn registration_number(&self) -> VtopResult<String> {
        self.state()
            .session
            .registration_number()
            .map(|number| number.as_str().to_string())
            .ok_or(VtopError::RegistrationParsingError)
    }

    /// The raw `Cookie` header bytes. With `check`, fails unless signed in.
    pub fn cookie_bytes(&self, check: bool) -> VtopResult<Vec<u8>> {
        if check && !self.is_authenticated() {
            return Err(VtopError::SessionExpired);
        }
        Ok(self.cookie_header().map_or_default(String::into_bytes))
    }

    #[cfg(all(test, feature = "reqwest"))]
    fn set_registration_number_for_test(&self, value: &str) {
        if let Ok(number) = RegistrationNumber::parse(value) {
            self.state().session.set_registration_number(number);
        }
    }
}

fn network_error(context: &str, error: impl std::fmt::Display) -> VtopError {
    // These errors carry the URL but never headers or bodies.
    error!(target: NETWORK, "{context}: {error}");
    VtopError::NetworkError
}

fn slow_vtop_error(context: &str) -> VtopError {
    unavailable(context, "VTOP took too long to answer")
}

fn unavailable(context: &str, reason: &str) -> VtopError {
    error!(target: NETWORK, "{context}: {reason}");
    VtopError::VtopUnavailable(reason.to_string())
}

/// A request that got no answer. A timeout is VTOP being slow; anything
/// else may be the phone's own connection.
fn send_error(context: &str, error: TransportError) -> VtopError {
    // The error never carries the URL (its query can hold the CSRF token);
    // the context says which request it was.
    if error.is_timeout() {
        warn!(target: NETWORK, "{context}: {error}");
        return slow_vtop_error(context);
    }
    network_error(context, error)
}

/// Up to `count` bytes from the start of the file at `path`.
fn first_bytes(path: &std::path::Path, count: u64) -> Vec<u8> {
    use std::io::Read;
    let mut bytes = Vec::new();
    if let Ok(file) = std::fs::File::open(path) {
        #[expect(
            clippy::let_underscore_must_use,
            reason = "a short or failed read leaves the bytes read so far, which is all this needs"
        )]
        let _ = file.take(count).read_to_end(&mut bytes);
    }
    bytes
}

fn missing_csrf_error(context: &str) -> VtopError {
    warn!(target: AUTH, "{context}: CSRF token is missing, session needs validation");
    VtopError::SessionExpired
}

/// The transport a client gets when none is given: reqwest on a shared
/// pool, with the `reqwest` feature.
pub fn default_transport(config: &VtopConfig) -> VtopResult<Arc<dyn Transport>> {
    #[cfg(feature = "reqwest")]
    return Ok(Arc::new(transport::Reqwest(http::shared_client(config)?)));
    #[cfg(not(feature = "reqwest"))]
    {
        let _ = config;
        Err(VtopError::ConfigurationError(
            "no HTTP transport: set one, or build vtop-client with `reqwest`".into(),
        ))
    }
}

/// Against a mock VTOP over reqwest, so with the `reqwest` feature (on in
/// `cargo test --workspace`).
#[cfg(all(test, feature = "reqwest"))]
mod tests;

#[cfg(test)]
mod clock_tests {
    use std::collections::VecDeque;
    use std::future::Future;
    use std::pin::Pin;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use super::*;
    use crate::clock::VtopClock;
    use crate::spec::{ATTENDANCE, Query};

    struct FakeClock {
        now: AtomicU64,
        sleeps: Mutex<Vec<Duration>>,
    }

    impl FakeClock {
        fn new(now: u64) -> Arc<Self> {
            Arc::new(Self {
                now: AtomicU64::new(now),
                sleeps: Mutex::new(Vec::new()),
            })
        }

        fn advance_secs(&self, secs: u64) {
            self.now.fetch_add(secs, Ordering::SeqCst);
        }

        fn sleeps(&self) -> Vec<Duration> {
            self.sleeps.lock().unwrap().clone()
        }
    }

    impl VtopClock for FakeClock {
        fn now_unix(&self) -> u64 {
            self.now.load(Ordering::SeqCst)
        }

        fn sleep(&self, dur: Duration) -> Pin<Box<dyn Future<Output = ()> + Send>> {
            self.sleeps.lock().unwrap().push(dur);
            self.now.fetch_add(dur.as_secs(), Ordering::SeqCst);
            Box::pin(async {})
        }
    }

    #[derive(Debug)]
    struct QueueTransport {
        responses: Mutex<VecDeque<HopResponse>>,
    }

    impl QueueTransport {
        fn new(responses: Vec<HopResponse>) -> Arc<Self> {
            Arc::new(Self {
                responses: Mutex::new(responses.into()),
            })
        }
    }

    impl Transport for QueueTransport {
        fn send(&self, _hop: Hop) -> HopFuture<'_> {
            let resp = self
                .responses
                .lock()
                .unwrap()
                .pop_front()
                .expect("queued response");
            Box::pin(async move { Ok(resp) })
        }
    }

    #[tokio::test]
    async fn fake_clock_drives_page_update_time_cookie_expiry_and_retry_sleep() {
        let clock = FakeClock::new(1_800_000_000);
        let attendance_html = r#"<table><tr><th>h</th></tr>
<tr><td>1</td><td>PC</td><td>Maths</td><td>MAT1001</td><td>Dr X</td><td>10</td><td>12</td><td>83%</td><td>0</td><td>-</td>
<td><a onclick="javascript:processViewAttendanceDetail('AP2026','22BCE0001','AP2026001','ETH');">view</a></td></tr></table>"#;
        let transport = QueueTransport::new(vec![
            HopResponse::whole(
                503,
                Vec::new(),
                "https://portal.example/vtop/processViewStudentAttendance".into(),
                Vec::new(),
            ),
            HopResponse::whole(
                200,
                vec![(
                    "Set-Cookie".into(),
                    "SHORT=v1; Path=/vtop; Max-Age=60".into(),
                )],
                "https://portal.example/vtop/processViewStudentAttendance".into(),
                attendance_html.as_bytes().to_vec(),
            ),
        ]);

        let client = VtopClient::builder()
            .config(VtopConfig {
                base_url: "https://portal.example".into(),
                ..VtopConfig::default()
            })
            .transport(transport)
            .with_session(&SessionState {
                cookies: "JSESSIONID=abc".into(),
                csrf_token: Some("csrf-1".into()),
                registration_number: Some("22BCE0001".into()),
                otp_issued_at: None,
                logged_in_at: None,
            })
            .unwrap()
            .with_clock(clock.clone());

        assert_eq!(client.clock().now_unix(), 1_800_000_000);

        let data = client
            .fetch(&ATTENDANCE, &Query::for_semester("AP2026"))
            .await
            .unwrap();
        assert_eq!(data.update_time, 1_800_000_000);
        assert_eq!(data.records.len(), 1);
        assert_eq!(clock.sleeps(), vec![RETRY_DELAY]);
        assert!(client.cookie_header().unwrap().contains("SHORT=v1"));

        // Advancing the fake clock expires the cookie without real waiting.
        clock.advance_secs(60);
        assert!(!client.cookie_header().unwrap().contains("SHORT=v1"));
    }

    #[tokio::test]
    async fn fake_clock_drives_logged_in_at_and_otp_resend_fallback() {
        let clock = FakeClock::new(1_850_000_000);
        let content_html = r#"<html><input name="_csrf" value="csrf-2">
<input type="hidden" name="authorizedIDX" value="22BCE0001"></html>"#;
        let transport = QueueTransport::new(vec![
            // resend_security_otp response with no Date header -> falls back to fake clock
            HopResponse::whole(
                200,
                Vec::new(),
                "https://portal.example/vtop/resendSecurityOtp".into(),
                br#"{"status":"SENT"}"#.to_vec(),
            ),
            // submit_security_otp landing directly on /vtop/content
            HopResponse::whole(
                200,
                Vec::new(),
                "https://portal.example/vtop/content".into(),
                content_html.as_bytes().to_vec(),
            ),
        ]);

        let mut client = VtopClient::builder()
            .config(VtopConfig {
                base_url: "https://portal.example".into(),
                ..VtopConfig::default()
            })
            .transport(transport)
            .clock(clock.clone())
            .with_session(&SessionState {
                cookies: "JSESSIONID=otp".into(),
                csrf_token: Some("csrf-otp".into()),
                registration_number: None,
                otp_issued_at: Some(1_849_999_900),
                logged_in_at: None,
            })
            .unwrap();

        let resent_at = client.resend_security_otp().await.unwrap();
        assert_eq!(resent_at, 1_850_000_000);

        clock.advance_secs(15);
        client.submit_security_otp("123456").await.unwrap();
        assert_eq!(client.logged_in_at(), Some(1_850_000_015));
    }
}
