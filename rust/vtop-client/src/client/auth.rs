//! Password + CAPTCHA login and session validation.

use log::Level;

use super::{AuthStage, VtopClient, network_error, send_error};
use crate::error::{VtopError, VtopResult};
use crate::login::{self, Login, SignIn};

/// Resets `AuthStage::LoggingIn` back to `Idle` if `login` exits via an error or cancellation.
struct LoggingInGuard<'a> {
    client: &'a VtopClient,
    active: bool,
}

impl<'a> LoggingInGuard<'a> {
    fn new(client: &'a VtopClient) -> Self {
        Self {
            client,
            active: true,
        }
    }

    fn disarm(&mut self) {
        self.active = false;
    }
}

impl Drop for LoggingInGuard<'_> {
    fn drop(&mut self) {
        if self.active {
            let mut state = self.client.state();
            if matches!(state.auth_stage, AuthStage::LoggingIn) {
                state.auth_stage = AuthStage::Idle;
            }
        }
    }
}

impl VtopClient {
    fn begin_auth_flow(&mut self, reason: &str) {
        self.auth_flow_id = self.auth_flow_id.saturating_add(1);
        self.state().auth_stage = AuthStage::LoggingIn;
        self.auth_log(Level::Info, "start", reason);
    }

    fn finish_login(&self, message: &str) {
        let mut state = self.state();
        state.session.set_authenticated(true);
        state.session.set_cookie_external(false);
        state.auth_stage = AuthStage::Idle;
        state.logged_in_at = Some(self.clock.now_unix());
        drop(state);
        self.auth_log(Level::Info, "finish", message);
    }

    /// Signs in, reusing restored cookies when VTOP still accepts them and
    /// otherwise running the CAPTCHA login. Fails with
    /// [`VtopError::OTPRequired`] when VTOP wants the emailed code; follow up
    /// with [`VtopClient::submit_security_otp`].
    pub async fn login(&mut self) -> VtopResult<()> {
        let credentials = self.credentials.clone().ok_or_else(|| {
            VtopError::ConfigurationError("this client has no credentials to log in with".into())
        })?;
        self.begin_auth_flow("login requested");
        let mut guard = LoggingInGuard::new(self);

        if self.state().session.is_cookie_external() {
            self.auth_log(
                Level::Info,
                "session.restore",
                "validating restored session before fresh login",
            );
            match self.try_restore_existing_session().await {
                Ok(true) => {
                    self.state().auth_stage = AuthStage::Idle;
                    guard.disarm();
                    return Ok(());
                }
                Ok(false) => self.auth_log(
                    Level::Warn,
                    "session.restore",
                    "restored session could not be verified, falling back to full login",
                ),
                Err(error) => self.auth_log(
                    Level::Warn,
                    "session.restore",
                    format!(
                        "restored session validation failed, falling back to fresh login: {error}"
                    ),
                ),
            }
        }

        let mut machine = Login::new(
            &self.config.base_url,
            credentials.username.as_str(),
            credentials.password.as_str(),
            vtop_proto::captcha::solve_data_url,
            self.clock.now_unix(),
        );
        let result = self.run("login", &mut machine).await;
        self.auth_log(
            Level::Info,
            "login.attempt",
            format!(
                "{} login attempt(s), {} prelogin reload(s) in the last",
                machine.attempts(),
                machine.reloads()
            ),
        );
        match result? {
            SignIn::SignedIn {
                csrf,
                registration_number,
            } => {
                let mut state = self.state();
                state.session.set_csrf_token(csrf);
                state.session.set_registration_number(registration_number);
                drop(state);
                self.finish_login("login completed successfully");
                guard.disarm();
                Ok(())
            }
            SignIn::OtpRequired { csrf, issued_at } => {
                let mut state = self.state();
                if let Some(csrf) = csrf {
                    state.session.set_csrf_token(csrf);
                }
                state.auth_stage = AuthStage::AwaitingOtp {
                    issued_at_unix_seconds: issued_at,
                };
                drop(state);
                guard.disarm();
                self.auth_log(Level::Info, "otp", "security OTP verification is required");
                Err(VtopError::OTPRequired(
                    "Additional verification is required.".to_string(),
                    issued_at,
                ))
            }
        }
    }

    pub async fn verify_session(&self) -> VtopResult<String> {
        let _validation = self.validation.write().await;
        self.check_authenticated_session(true)
            .await?
            .ok_or(VtopError::SessionExpired)?;
        self.registration_number()
    }

    /// Clears local auth state and the shared cookie jar (used after an out-of-band direct
    /// logout confirms VTOP ended the session).
    pub fn clear_session(&mut self) {
        self.reset_session_state();
    }

    /// Sends `POST /vtop/logout` with `_csrf` (and `authorizedID` when known) using the
    /// explicit `Cookie: JSESSIONID=<session_id>` header, never falling back to
    /// `external_cookie_header` or an empty jar, and never clearing `self.jar` on a transient
    /// 5xx before [`Self::confirm_logged_out_session`] confirms VTOP invalidated the session.
    pub async fn logout_session(&mut self, session_id: &str) -> VtopResult<()> {
        let cookie = session_cookie_header(session_id)?;
        self.logout_with_cookie(&cookie).await
    }

    /// Probes `GET /vtop/content` with the explicit `Cookie: JSESSIONID=<session_id>` header
    /// in a single raw hop (without following redirects or falling back to
    /// `external_cookie_header`/empty jar) and returns `Ok(true)` ONLY if VTOP affirmatively
    /// answers signed-out (a redirect to login, or a concrete VTOP login form without
    /// `authorizedIDX`). Returns `Ok(false)` on any authenticated or ambiguous response so
    /// burn-after-proving fails closed.
    pub async fn confirm_logged_out_session(&self, session_id: &str) -> VtopResult<bool> {
        let cookie = session_cookie_header(session_id)?;
        self.confirm_logged_out_with_cookie(&cookie).await
    }

    /// Sends `POST /vtop/logout` with `_csrf` (and `authorizedID` when known) using the
    /// current session cookies and transport, without mutating the cookie jar so
    /// [`Self::confirm_logged_out`] can verify that VTOP actually invalidated this session.
    pub async fn logout(&self) -> VtopResult<()> {
        let cookie = self.current_session_cookie();
        let Some(cookie) = cookie else {
            self.reset_auth_state();
            return Ok(());
        };
        self.logout_with_cookie(&cookie).await
    }

    /// Probes `GET /vtop/content` with the current session cookies in a single raw hop
    /// (without following redirects) and returns `Ok(true)` ONLY if VTOP affirmatively
    /// answers signed-out (a redirect to login, or a concrete VTOP login form without
    /// `authorizedIDX`). Returns `Ok(false)` if VTOP still serves an authenticated
    /// `/vtop/content` page or any ambiguous non-signed-out response, so a burn-after-proving
    /// flow fails closed.
    pub async fn confirm_logged_out(&self) -> VtopResult<bool> {
        let Some(cookie) = self.current_session_cookie() else {
            return Ok(false);
        };
        self.confirm_logged_out_with_cookie(&cookie).await
    }

    fn current_session_cookie(&self) -> Option<String> {
        let external = {
            let state = self.state();
            state
                .session
                .is_cookie_external()
                .then(|| state.session.external_cookie_header().map(str::to_owned))
                .flatten()
        };
        external.or_else(|| self.cookie_header())
    }

    async fn logout_with_cookie(&self, cookie: &str) -> VtopResult<()> {
        let (mut csrf, mut regno) = {
            let state = self.state();
            (
                state.session.csrf_token(),
                state
                    .session
                    .registration_number()
                    .map(|n| n.as_str().to_string()),
            )
        };
        if csrf.is_none() {
            // Probe /vtop/content with the explicit cookie in a single hop without mutating
            // `self.jar`: a transient 5xx MUST fail closed and keep `self.jar` intact.
            match self.fetch_logout_csrf_single_hop(cookie).await? {
                LogoutCsrf::Found {
                    csrf: found_csrf,
                    regno: found_regno,
                } => {
                    csrf = Some(found_csrf);
                    if found_regno.is_some() {
                        regno = found_regno;
                    }
                }
                LogoutCsrf::AlreadyLoggedOut => {
                    self.state().session.set_authenticated(false);
                    return Ok(());
                }
            }
        }
        let csrf = csrf.ok_or_else(|| super::missing_csrf_error("logout"))?;
        let mut body = format!("_csrf={}", vtop_proto::http::url_encode(&csrf));
        if let Some(regno) = regno {
            body.push_str("&authorizedID=");
            body.push_str(&vtop_proto::http::url_encode(&regno));
        }
        let request = vtop_proto::http::Request::post(self.config.url("/vtop/logout"), body)
            .once()
            .header("Cookie", cookie);
        Self::log_request("logout.send", "POST", &request.url);
        let response = self
            .send_single_hop(request)
            .await
            .map_err(|error| send_error("logout.send", error))?;
        match response.status {
            504 => Err(VtopError::VtopUnavailable(
                "VTOP took too long to answer".into(),
            )),
            502 | 503 => Err(VtopError::VtopUnavailable("VTOP is down right now".into())),
            200..=399 => {
                self.state().session.set_authenticated(false);
                Ok(())
            }
            status => Err(VtopError::VtopServerError(format!(
                "VTOP returned HTTP {status} on logout"
            ))),
        }
    }

    async fn fetch_logout_csrf_single_hop(&self, cookie: &str) -> VtopResult<LogoutCsrf> {
        let request = login::content(&self.config.base_url, Some(cookie));
        Self::log_request("logout.csrf.send", "GET", &request.url);
        let response = self
            .send_single_hop(request)
            .await
            .map_err(|error| send_error("logout.csrf.send", error))?;
        match response.status {
            504 => Err(VtopError::VtopUnavailable(
                "VTOP took too long to answer".into(),
            )),
            502 | 503 => Err(VtopError::VtopUnavailable("VTOP is down right now".into())),
            500..=599 => Err(VtopError::VtopServerError(format!(
                "VTOP returned HTTP {} loading logout CSRF",
                response.status
            ))),
            301 | 302 | 303 | 307 | 308 => {
                if response
                    .header("location")
                    .is_some_and(is_logged_out_redirect)
                {
                    Ok(LogoutCsrf::AlreadyLoggedOut)
                } else {
                    Err(VtopError::VtopServerError(format!(
                        "VTOP returned unexpected HTTP {} redirect loading logout CSRF",
                        response.status
                    )))
                }
            }
            200 => {
                let response = response
                    .read()
                    .await
                    .map_err(|error| network_error("logout.csrf.body", error))?;
                let text = response.text();
                let (csrf, regno) = vtop_proto::parser::page::extract_session_fields(&text);
                if let Some(csrf) = csrf {
                    return Ok(LogoutCsrf::Found { csrf, regno });
                }
                if regno.is_none()
                    && !text.contains("authorizedIDX")
                    && (vtop_proto::machine::is_login_url(&response.url)
                        || looks_like_login_html(&text))
                {
                    return Ok(LogoutCsrf::AlreadyLoggedOut);
                }
                Err(super::missing_csrf_error("logout"))
            }
            status => Err(VtopError::VtopServerError(format!(
                "VTOP returned HTTP {status} loading logout CSRF"
            ))),
        }
    }

    async fn confirm_logged_out_with_cookie(&self, cookie: &str) -> VtopResult<bool> {
        let request = login::content(&self.config.base_url, Some(cookie));
        Self::log_request("confirm_logged_out.send", "GET", &request.url);
        let response = self
            .send_single_hop(request)
            .await
            .map_err(|error| send_error("confirm_logged_out.send", error))?;
        match response.status {
            504 => Err(VtopError::VtopUnavailable(
                "VTOP took too long to answer".into(),
            )),
            502 | 503 => Err(VtopError::VtopUnavailable("VTOP is down right now".into())),
            500..=599 => Err(VtopError::VtopServerError(format!(
                "VTOP returned HTTP {} checking logout",
                response.status
            ))),
            301 | 302 | 303 | 307 | 308 => {
                if response
                    .header("location")
                    .is_some_and(is_logged_out_redirect)
                {
                    self.reset_session_state();
                    Ok(true)
                } else {
                    Ok(false)
                }
            }
            200 => {
                let response = response
                    .read()
                    .await
                    .map_err(|error| network_error("confirm_logged_out.body", error))?;
                let text = response.text();
                let (_, regno) = vtop_proto::parser::page::extract_session_fields(&text);
                if regno.is_some() || text.contains("authorizedIDX") {
                    return Ok(false);
                }
                if vtop_proto::machine::is_login_url(&response.url) || looks_like_login_html(&text)
                {
                    self.reset_session_state();
                    return Ok(true);
                }
                Ok(false)
            }
            _ => Ok(false),
        }
    }

    /// Loads `/vtop/content` with the current cookies. On success, stores the
    /// page's CSRF token and registration number and marks the session
    /// signed in. A bounce to the login page clears the session and returns
    /// `Ok(false)`.
    pub(super) async fn validate_authenticated_session(&self) -> VtopResult<bool> {
        self.check_authenticated_session(false).await
    }

    /// As [`Self::validate_authenticated_session`]; with
    /// `server_error_is_error`, an HTTP 5xx is `VtopServerError` instead of
    /// an expired session, so callers can tell an outage from a dead login.
    async fn check_authenticated_session(&self, server_error_is_error: bool) -> VtopResult<bool> {
        self.log_cookie_names("validate_authenticated_session.before_request");
        let external_header = {
            let state = self.state();
            state
                .session
                .is_cookie_external()
                .then(|| state.session.external_cookie_header().map(str::to_owned))
                .flatten()
        };
        let request = login::content(&self.config.base_url, external_header.as_deref());
        Self::log_request("validate_authenticated_session.send", "GET", &request.url);
        let response = self
            .send_request(request)
            .await
            .map_err(|error| send_error("validate_authenticated_session.send", error))?
            .read()
            .await
            .map_err(|error| network_error("validate_authenticated_session.text", error))?;
        let checked =
            login::read_content(&response, server_error_is_error).inspect_err(|error| {
                log::warn!(target: super::NETWORK, "validate_authenticated_session: {error}");
            })?;
        let Some((csrf, registration_number)) = checked else {
            self.mark_session_expired(
                "validate_authenticated_session",
                &format!("VTOP returned HTTP {} at {}", response.status, response.url),
            );
            return Ok(false);
        };
        let mut state = self.state();
        state.session.set_csrf_token(csrf);
        state.session.set_registration_number(registration_number);
        state.session.set_authenticated(true);
        Ok(true)
    }

    /// True when the session is signed in, validating restored cookies with
    /// VTOP first if needed.
    pub(super) async fn ensure_authenticated_session(&self) -> VtopResult<bool> {
        if self.has_usable_session() {
            return Ok(true);
        }
        let _validation = self.validation.write().await;
        // Another request may have validated while this one waited.
        if self.has_usable_session() {
            return Ok(true);
        }
        let (authenticated, external) = {
            let state = self.state();
            (
                state.session.is_authenticated(),
                state.session.is_cookie_external(),
            )
        };
        if authenticated {
            log::info!(
                target: super::AUTH,
                "authenticated session is missing CSRF token or registration number, refreshing from VTOP content"
            );
            return self.validate_authenticated_session().await;
        }
        if !external {
            return Ok(false);
        }
        self.try_restore_existing_session().await
    }

    fn has_usable_session(&self) -> bool {
        let state = self.state();
        state.session.is_authenticated()
            && state.session.csrf_token().is_some()
            && state.session.registration_number().is_some()
    }

    async fn try_restore_existing_session(&self) -> VtopResult<bool> {
        if matches!(self.validate_authenticated_session().await, Ok(true)) {
            self.state().session.set_cookie_external(false);
            self.auth_log(
                Level::Info,
                "session.restore",
                "restored session validation succeeded",
            );
            return Ok(true);
        }

        self.auth_log(
            Level::Warn,
            "session.restore",
            "restored session was not accepted by VTOP",
        );
        self.reset_session_state();
        Ok(false)
    }
}

enum LogoutCsrf {
    Found { csrf: String, regno: Option<String> },
    AlreadyLoggedOut,
}

fn session_cookie_header(session_id: &str) -> VtopResult<String> {
    let valid = !session_id.is_empty()
        && session_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.');
    if !valid {
        return Err(VtopError::ConfigurationError(
            "invalid JSESSIONID for explicit logout".into(),
        ));
    }
    Ok(format!("JSESSIONID={session_id}"))
}

fn is_logged_out_redirect(location: &str) -> bool {
    if vtop_proto::machine::is_login_url(location) {
        return true;
    }
    let path = location.split_once("://").map_or(location, |(_, rest)| {
        rest.find('/')
            .and_then(|at| rest.get(at..))
            .unwrap_or_default()
    });
    let lower = path.to_ascii_lowercase();
    lower.starts_with("/vtop/open/page") || lower.starts_with("/vtop/session")
}

/// Concrete VTOP login form markers only: generic error pages mentioning "login" or "sign in"
/// must never be misclassified as a confirmed logout.
fn looks_like_login_html(html: &str) -> bool {
    let lower = html.to_ascii_lowercase();
    lower.contains("vtoploginform")
        || lower.contains("/vtop/prelogin/setup")
        || lower.contains("action=\"/vtop/login")
        || lower.contains("action='/vtop/login")
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::sync::{Arc, Mutex};

    use super::*;
    use crate::client::transport::{Hop, HopFuture, HopResponse, Transport, TransportError};
    use crate::config::VtopConfig;
    use crate::inputs::{Password, Username};
    use crate::session::SessionState;

    #[derive(Debug)]
    struct FailingTransport;

    impl Transport for FailingTransport {
        fn send(&self, _hop: Hop) -> HopFuture<'_> {
            Box::pin(async { Err(TransportError::Connect("offline".into())) })
        }

        fn pause(
            &self,
            _duration: std::time::Duration,
        ) -> std::pin::Pin<Box<dyn Future<Output = ()> + Send + '_>> {
            Box::pin(async {})
        }
    }

    #[derive(Debug)]
    struct ScriptedTransport {
        responses: Mutex<VecDeque<HopResponse>>,
        cookies_seen: Mutex<Vec<Option<String>>>,
    }

    impl ScriptedTransport {
        fn new(responses: Vec<HopResponse>) -> Arc<Self> {
            Arc::new(Self {
                responses: Mutex::new(responses.into()),
                cookies_seen: Mutex::new(Vec::new()),
            })
        }
    }

    impl Transport for ScriptedTransport {
        fn send(&self, hop: Hop) -> HopFuture<'_> {
            let cookie = hop
                .headers
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case("cookie"))
                .map(|(_, v)| v.clone());
            self.cookies_seen.lock().unwrap().push(cookie);
            let resp = self
                .responses
                .lock()
                .unwrap()
                .pop_front()
                .expect("scripted response");
            Box::pin(async move { Ok(resp) })
        }
    }

    #[tokio::test]
    async fn failed_login_resets_auth_stage_to_idle() {
        let mut client = VtopClient::builder()
            .transport(Arc::new(FailingTransport))
            .with_credentials(
                Username::parse("22BCE0001").unwrap(),
                Password::parse("pw").unwrap(),
            )
            .unwrap();
        assert!(client.login().await.is_err());
        assert_eq!(client.state().auth_stage, AuthStage::Idle);
    }

    #[tokio::test]
    async fn explicit_logout_and_confirm_ignore_stale_external_cookie_header() {
        let transport = ScriptedTransport::new(vec![
            HopResponse::whole(
                302,
                vec![("Location".into(), "/vtop/login".into())],
                "https://portal.example/vtop/logout".into(),
                Vec::new(),
            ),
            HopResponse::whole(
                302,
                vec![("Location".into(), "/vtop/login".into())],
                "https://portal.example/vtop/content".into(),
                Vec::new(),
            ),
        ]);
        let mut client = VtopClient::builder()
            .config(VtopConfig {
                base_url: "https://portal.example".into(),
                ..VtopConfig::default()
            })
            .transport(transport.clone())
            .with_session(&SessionState {
                cookies: "JSESSIONID=STALE000000000000000000000000000".into(),
                csrf_token: Some("csrf-1".into()),
                registration_number: Some("22BCE0001".into()),
                otp_issued_at: None,
                logged_in_at: None,
            })
            .unwrap();
        // Force a stale external header that disagrees with the real session id.
        client
            .import_cookie_header("JSESSIONID=STALE000000000000000000000000000")
            .unwrap();

        let real_sid = "0123456789ABCDEF0123456789ABCDEF";
        client.logout_session(real_sid).await.unwrap();
        assert!(client.confirm_logged_out_session(real_sid).await.unwrap());
        assert_eq!(
            *transport.cookies_seen.lock().unwrap(),
            vec![
                Some(format!("JSESSIONID={real_sid}")),
                Some(format!("JSESSIONID={real_sid}")),
            ]
        );
    }

    #[tokio::test]
    async fn logout_session_with_missing_csrf_and_transient_500_fails_closed_and_keeps_jar() {
        let transport = ScriptedTransport::new(vec![HopResponse::whole(
            500,
            Vec::new(),
            "https://portal.example/vtop/content".into(),
            b"Internal Server Error".to_vec(),
        )]);
        let sid = "0123456789ABCDEF0123456789ABCDEF";
        let mut client = VtopClient::builder()
            .config(VtopConfig {
                base_url: "https://portal.example".into(),
                ..VtopConfig::default()
            })
            .transport(transport.clone())
            .with_session(&SessionState {
                cookies: format!("JSESSIONID={sid}"),
                csrf_token: None,
                registration_number: Some("22BCE0001".into()),
                otp_issued_at: None,
                logged_in_at: None,
            })
            .unwrap();

        let err = client.logout_session(sid).await.unwrap_err();
        assert!(matches!(err, VtopError::VtopServerError(_)), "{err:?}");
        // Must NOT wipe the cookie jar on a transient 500!
        assert_eq!(
            client.cookie_header().as_deref(),
            Some("JSESSIONID=0123456789ABCDEF0123456789ABCDEF")
        );
        assert_eq!(
            *transport.cookies_seen.lock().unwrap(),
            vec![Some(format!("JSESSIONID={sid}"))]
        );
    }

    #[tokio::test]
    async fn confirm_logged_out_rejects_http_200_error_page_mentioning_login() {
        let error_html =
            b"<html><body><h1>Service Error</h1><p>Please login again later.</p></body></html>";
        let transport = ScriptedTransport::new(vec![HopResponse::whole(
            200,
            vec![("Content-Type".into(), "text/html".into())],
            "https://portal.example/vtop/content".into(),
            error_html.to_vec(),
        )]);
        let sid = "0123456789ABCDEF0123456789ABCDEF";
        let client = VtopClient::builder()
            .config(VtopConfig {
                base_url: "https://portal.example".into(),
                ..VtopConfig::default()
            })
            .transport(transport)
            .with_session(&SessionState {
                cookies: format!("JSESSIONID={sid}"),
                csrf_token: Some("csrf-1".into()),
                registration_number: Some("22BCE0001".into()),
                otp_issued_at: None,
                logged_in_at: None,
            })
            .unwrap();

        assert!(!client.confirm_logged_out_session(sid).await.unwrap());
        assert!(client.cookie_header().is_some());
    }

    #[test]
    fn looks_like_login_html_requires_concrete_vtop_markers() {
        assert!(looks_like_login_html(
            r#"<form id="vtopLoginForm" method="post"></form>"#
        ));
        assert!(looks_like_login_html(
            r#"<form action="/vtop/prelogin/setup"></form>"#
        ));
        assert!(looks_like_login_html(
            r#"<form action="/vtop/login">Sign in</form>"#
        ));
        assert!(!looks_like_login_html(
            r#"<html><body><h1>500 Error</h1><p>Please login or sign in again.</p></body></html>"#
        ));
        assert!(!looks_like_login_html(
            r#"<html><body>Session timed out error</body></html>"#
        ));
    }

    #[tokio::test]
    async fn verify_session_uses_rotated_jar_cookie_after_external_resume() {
        let content_html = br#"<html><input name="_csrf" value="csrf-2"><input type="hidden" name="authorizedIDX" value="22BCE0001"></html>"#;
        let transport = ScriptedTransport::new(vec![
            HopResponse::whole(
                200,
                vec![
                    ("Content-Type".into(), "text/html".into()),
                    ("Set-Cookie".into(), "JSESSIONID=ROTATED; Path=/".into()),
                ],
                "https://portal.example/vtop/content".into(),
                content_html.to_vec(),
            ),
            HopResponse::whole(
                200,
                vec![("Content-Type".into(), "text/html".into())],
                "https://portal.example/vtop/content".into(),
                content_html.to_vec(),
            ),
        ]);
        // Bare external cookie resume: first verify sends the external cookie, receives
        // a rotated Set-Cookie into the jar, and marks the session authenticated.
        let client = VtopClient::builder()
            .config(VtopConfig {
                base_url: "https://portal.example".into(),
                ..VtopConfig::default()
            })
            .transport(transport.clone())
            .with_session(&SessionState {
                cookies: "JSESSIONID=INITIAL".into(),
                csrf_token: None,
                registration_number: None,
                otp_issued_at: None,
                logged_in_at: None,
            })
            .unwrap();

        assert_eq!(client.verify_session().await.unwrap(), "22BCE0001");
        assert!(client.is_authenticated());
        assert!(!client.state().session.is_cookie_external());
        assert_eq!(client.state().session.external_cookie_header(), None);

        // Second verify_session must use the rotated jar cookie, never the stale initial header.
        assert_eq!(client.verify_session().await.unwrap(), "22BCE0001");
        assert_eq!(
            *transport.cookies_seen.lock().unwrap(),
            vec![
                Some("JSESSIONID=INITIAL".into()),
                Some("JSESSIONID=ROTATED".into()),
            ]
        );
    }

    #[tokio::test]
    async fn verify_session_after_authenticated_resume_does_not_shadow_rotated_cookie() {
        let content_html = br#"<html><input name="_csrf" value="csrf-2"><input type="hidden" name="authorizedIDX" value="22BCE0001"></html>"#;
        let transport = ScriptedTransport::new(vec![
            HopResponse::whole(
                200,
                vec![
                    ("Content-Type".into(), "text/html".into()),
                    ("Set-Cookie".into(), "JSESSIONID=ROTATED; Path=/".into()),
                ],
                "https://portal.example/vtop/content".into(),
                content_html.to_vec(),
            ),
            HopResponse::whole(
                200,
                vec![("Content-Type".into(), "text/html".into())],
                "https://portal.example/vtop/content".into(),
                content_html.to_vec(),
            ),
        ]);
        // Authenticated resume (has csrf_token + registration_number): set_authenticated(true)
        // clears external_cookie_header immediately so subsequent rotations are never shadowed.
        let client = VtopClient::builder()
            .config(VtopConfig {
                base_url: "https://portal.example".into(),
                ..VtopConfig::default()
            })
            .transport(transport.clone())
            .with_session(&SessionState {
                cookies: "JSESSIONID=INITIAL".into(),
                csrf_token: Some("csrf-1".into()),
                registration_number: Some("22BCE0001".into()),
                otp_issued_at: None,
                logged_in_at: None,
            })
            .unwrap();

        assert!(client.is_authenticated());
        assert_eq!(client.state().session.external_cookie_header(), None);

        assert_eq!(client.verify_session().await.unwrap(), "22BCE0001");
        assert_eq!(client.verify_session().await.unwrap(), "22BCE0001");
        assert_eq!(
            *transport.cookies_seen.lock().unwrap(),
            vec![
                Some("JSESSIONID=INITIAL".into()),
                Some("JSESSIONID=ROTATED".into()),
            ]
        );
    }
}
