//! VTOP's sign-in OTP read from the student's Gmail with their own Google OAuth client (BYOK):
//! import a Desktop-app client JSON, sign in in the browser (loopback redirect with PKCE S256),
//! seal the account in [`crate::SecretBox`], and delegate all Google OAuth2 / Gmail REST calls
//! to [`vtop_client::gmail::GmailClient`] over the app's HTTP transport.
//!
//! The account (refresh token, client secret) is sealed under the exact name (`"gmail"`) and JSON
//! format Kotlin's `Gmail.kt` used, so existing linked accounts survive updates. Tokens, codes,
//! mail contents and the email address are never logged.

use std::collections::HashSet;
#[cfg(not(target_arch = "wasm32"))]
use std::io::{BufRead, BufReader, Read, Write};
#[cfg(not(target_arch = "wasm32"))]
use std::net::{TcpListener, TcpStream};
#[cfg(not(target_arch = "wasm32"))]
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, PoisonError};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tracing::{info, warn};
#[cfg(not(target_arch = "wasm32"))]
use vmate_shared::base64::Engine as _;
#[cfg(not(target_arch = "wasm32"))]
use vmate_shared::base64::engine::general_purpose::URL_SAFE_NO_PAD;
use vtop_client::client::Transport;
use vtop_client::gmail::{self as gmail_api, GmailApiError};

use crate::{Core, Shared, traced, traced_sync};
use vmate_domain::foundations::secret::SecretString;
use vmate_domain::gmail::GmailAccount;
use vmate_domain::gmail::GmailClient;
use vmate_domain::gmail::GmailError;
use vmate_domain::gmail::GmailOtp;
use vmate_domain::policy::settings_rows::{OtpSource, SettingChange};
#[cfg(not(target_arch = "wasm32"))]
use vmate_domain::policy::sync_health::SyncResume;

pub(crate) const SECRET_NAME: &str = "gmail";
const SECRET_FILE: &str = "gmail.sealed";
#[cfg(not(target_arch = "wasm32"))]
const SCOPE: &str = "https://www.googleapis.com/auth/gmail.modify";
#[cfg(not(target_arch = "wasm32"))]
const AUTH: &str = "https://accounts.google.com/o/oauth2/v2/auth";
const CLIENT_SUFFIX: &str = ".apps.googleusercontent.com";
const MAX_CLIENT_BYTES: usize = 64 * 1024;
/// Cap on the loopback OAuth redirect request line and total accepted connections.
#[cfg(not(target_arch = "wasm32"))]
const MAX_REDIRECT_LINE_BYTES: u64 = 8_192;
#[cfg(not(target_arch = "wasm32"))]
const MAX_REDIRECT_ACCEPTS: usize = 32;

/// How long the browser sign-in may take.
#[cfg(not(target_arch = "wasm32"))]
const SIGN_IN_MS: u64 = 10 * 60_000;
#[cfg(not(target_arch = "wasm32"))]
const REACHABLE_WINDOW_MS: i64 = 3 * 60_000;
#[cfg(not(target_arch = "wasm32"))]
const RETRY_BASE_MS: u64 = 2_000;
#[cfg(not(target_arch = "wasm32"))]
const RETRY_MAX_MS: u64 = 15_000;
const HTTP_TIMEOUT: Duration = Duration::from_secs(20);

/// Exact JSON shape sealed under [`SECRET_NAME`] by Kotlin's `Gmail.kt`.
#[derive(Clone, Serialize, Deserialize)]
struct StoredGmailAccount {
    email: String,
    client_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    client_secret: Option<String>,
    #[serde(default)]
    project: String,
    refresh_token: String,
    #[serde(default)]
    access_token: String,
    #[serde(default)]
    expires_at_ms: i64,
    #[serde(default = "default_true")]
    delete_after_reading: bool,
    #[serde(default)]
    grant_ends_at_ms: i64,
    #[serde(default)]
    ended: bool,
}

fn default_true() -> bool {
    true
}

/// In-memory connected Gmail account holding zeroize-on-drop secrets.
#[derive(Clone)]
struct CachedGmailAccount {
    email: String,
    client_id: String,
    client_secret: Option<SecretString>,
    project: String,
    refresh_token: SecretString,
    access_token: SecretString,
    expires_at_ms: i64,
    delete_after_reading: bool,
    grant_ends_at_ms: i64,
    ended: bool,
}

impl From<StoredGmailAccount> for CachedGmailAccount {
    fn from(stored: StoredGmailAccount) -> Self {
        let client_secret = stored
            .client_secret
            .filter(|s| !s.is_empty())
            .map(SecretString::from);
        Self {
            email: stored.email,
            client_id: stored.client_id,
            client_secret,
            project: stored.project,
            refresh_token: SecretString::from(stored.refresh_token),
            access_token: SecretString::from(stored.access_token),
            expires_at_ms: stored.expires_at_ms,
            delete_after_reading: stored.delete_after_reading,
            grant_ends_at_ms: stored.grant_ends_at_ms,
            ended: stored.ended,
        }
    }
}

impl From<&CachedGmailAccount> for StoredGmailAccount {
    fn from(account: &CachedGmailAccount) -> Self {
        Self {
            email: account.email.clone(),
            client_id: account.client_id.clone(),
            client_secret: account
                .client_secret
                .as_ref()
                .map(|s| s.expose().to_owned()),
            project: account.project.clone(),
            refresh_token: account.refresh_token.expose().to_owned(),
            access_token: account.access_token.expose().to_owned(),
            expires_at_ms: account.expires_at_ms,
            delete_after_reading: account.delete_after_reading,
            grant_ends_at_ms: account.grant_ends_at_ms,
            ended: account.ended,
        }
    }
}

impl CachedGmailAccount {
    fn needs_reconnect(&self, now_ms: i64) -> bool {
        self.ended || (self.grant_ends_at_ms > 0 && now_ms >= self.grant_ends_at_ms)
    }

    fn days_left(&self, now_ms: i64) -> Option<i64> {
        (self.grant_ends_at_ms > 0).then(|| ((self.grant_ends_at_ms - now_ms) / 86_400_000).max(0))
    }

    fn to_public(&self, now_ms: i64) -> GmailAccount {
        GmailAccount {
            email: self.email.clone(),
            client: GmailClient {
                id: self.client_id.clone(),
                secret: self.client_secret.as_ref().map(|s| s.expose().to_owned()),
                project: self.project.clone(),
            },
            refresh_token: self.refresh_token.expose().to_owned(),
            delete_after_reading: self.delete_after_reading,
            grant_ends_at_ms: self.grant_ends_at_ms,
            ended: self.ended,
            needs_reconnect: self.needs_reconnect(now_ms),
            days_left: self.days_left(now_ms),
        }
    }
}

/// In-memory cached account, lazily loaded from [`crate::SecretBox`].
#[derive(Default)]
pub(crate) struct State {
    loaded: bool,
    account: Option<CachedGmailAccount>,
    #[cfg(test)]
    pub(crate) sign_in_ms_override: Option<u64>,
    #[cfg(test)]
    pub(crate) reachable_window_ms_override: Option<i64>,
}

/// Parses a Desktop-app OAuth client JSON downloaded from Google Cloud.
pub fn gmail_parse_client(bytes: Vec<u8>) -> Result<GmailClient, GmailError> {
    if bytes.is_empty() || bytes.len() > MAX_CLIENT_BYTES {
        return Err(GmailError::BadFile {
            reason: "This file isn't a Google sign-in file downloaded from Google Cloud.".into(),
        });
    }
    let json: Value = serde_json::from_slice(&bytes).map_err(|_| GmailError::BadJson {
        reason: "Couldn't read this file. Make sure you picked the JSON file downloaded from Google Cloud."
            .into(),
    })?;
    let Some(obj) = json.as_object() else {
        return Err(GmailError::BadJson {
            reason: "Couldn't read this file. Make sure you picked the JSON file downloaded from Google Cloud."
                .into(),
        });
    };
    if obj.contains_key("web") {
        return Err(GmailError::WrongClientType {
            reason:
                "Create a 'Desktop app' credential in Google Cloud, not a 'Web application' one."
                    .into(),
        });
    }
    let Some(installed) = obj.get("installed").and_then(Value::as_object) else {
        return Err(GmailError::WrongClientType {
            reason: "Pick the file downloaded for a 'Desktop app' credential in Google Cloud."
                .into(),
        });
    };
    let id = installed
        .get("client_id")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim();
    if !id.ends_with(CLIENT_SUFFIX) || id.len() <= CLIENT_SUFFIX.len() {
        return Err(GmailError::BadClientId {
            reason: "This file is missing a valid Google client ID. Download it again from Google Cloud."
                .into(),
        });
    }
    let secret = installed
        .get("client_secret")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let project = installed
        .get("project_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Google Cloud project")
        .to_owned();
    Ok(GmailClient {
        id: id.to_owned(),
        secret,
        project,
    })
}

impl Core {
    /// Loads the saved Gmail account if needed and pushes it into [`crate::shell::ShellHub`].
    pub(crate) fn push_gmail(&self) {
        let account = self
            .gmail_load()
            .map(|a| a.to_public(self.shared.runtime.clock().now_ms()));
        self.events.shell.set_gmail(account);
    }

    /// The connected Gmail account, if any; reads the sealed file on first call.
    pub fn gmail_account(&self, flow: String) -> Option<GmailAccount> {
        traced_sync("gmail_account", &flow, || {
            Ok(self
                .gmail_load()
                .map(|a| a.to_public(self.shared.runtime.clock().now_ms())))
        })
        .ok()
        .flatten()
    }

    /// Signs in with `client` in the browser (loopback redirect + PKCE S256), verifies the
    /// `@vitapstudent.ac.in` account matches `regno`, checks Gmail API access, seals the account,
    /// and selects Gmail as the OTP source.
    pub async fn gmail_connect(
        &self,
        flow: String,
        client: GmailClient,
        regno: String,
    ) -> Result<GmailAccount, GmailError> {
        let span = crate::span("gmail_connect", &flow);
        let result = crate::transport::with_flow(
            flow.clone(),
            tracing::Instrument::instrument(
                self.gmail_sign_in(&flow, client, &regno),
                span.clone(),
            ),
        )
        .await;
        match &result {
            Ok(_) => {
                span.record("outcome", "ok");
            }
            Err(error) => {
                span.record("outcome", error.id().as_str());
            }
        }
        result
    }

    /// Forgets the saved Gmail account and revokes its refresh token (best effort).
    pub async fn gmail_disconnect(&self, flow: String) {
        #[expect(
            clippy::let_underscore_must_use,
            reason = "traced already logs the call; disconnect is best-effort"
        )]
        let _ = traced("gmail_disconnect", &flow, async {
            let old = {
                let _op = self.shared.gmail_lock.lock().await;
                let existing = self.gmail_load();
                {
                    let mut state = self.shared.gmail();
                    state.loaded = true;
                    state.account = None;
                }
                self.events.shell.set_gmail(None);
                if self.settings().otp_source == Some(OtpSource::Gmail) {
                    self.settings.set(SettingChange::OtpSource { value: None });
                }
                if let Some(secrets) = &self.shared.secrets {
                    #[expect(
                        clippy::let_underscore_must_use,
                        reason = "removing the sealed file on disconnect is best-effort"
                    )]
                    let _ = secrets.remove(SECRET_NAME.into());
                } else {
                    #[expect(
                        clippy::let_underscore_must_use,
                        reason = "the sealed file may already be absent on disconnect"
                    )]
                    let _ = self.shared.fs.remove_file(&self.at(SECRET_FILE));
                }
                existing
            };
            if let Some(account) = old {
                self.gmail_revoke(&account.refresh_token).await;
            }
            info!("disconnected");
            Ok(())
        })
        .await;
    }

    /// Updates `delete_after_reading` on the connected account and re-seals it.
    pub async fn gmail_set_delete_after_reading(
        &self,
        flow: String,
        on: bool,
    ) -> Option<GmailAccount> {
        traced("gmail_set_delete_after_reading", &flow, async {
            let _op = self.shared.gmail_lock.lock().await;
            let Some(mut latest) = self.gmail_load() else {
                return Ok(None);
            };
            latest.delete_after_reading = on;
            self.gmail_save(&latest);
            Ok(Some(latest.to_public(self.shared.runtime.clock().now_ms())))
        })
        .await
        .ok()
        .flatten()
    }

    /// Looks in the mailbox for VTOP's OTP sent at or after `since_ms` (unix ms), skipping message
    /// ids in `tried`. Refreshes an expired or rejected access token once and saves it.
    pub async fn gmail_find_otp(
        &self,
        flow: String,
        since_ms: i64,
        tried: Vec<String>,
    ) -> Result<Option<GmailOtp>, GmailError> {
        let span = crate::span("gmail_find_otp", &flow);
        let result = crate::transport::with_flow(
            flow.clone(),
            tracing::Instrument::instrument(
                self.gmail_find_otp_inner(since_ms, &tried),
                span.clone(),
            ),
        )
        .await;
        match &result {
            Ok(_) => {
                span.record("outcome", "ok");
            }
            Err(error) => {
                span.record("outcome", error.id().as_str());
            }
        }
        result
    }

    /// Trashes the OTP mail, or marks it read when `delete_after_reading` is off; best effort.
    pub async fn gmail_tidy_up(&self, flow: String, otp: GmailOtp) {
        #[expect(
            clippy::let_underscore_must_use,
            reason = "tidy-up is best effort and logs its own warning"
        )]
        let _ = traced("gmail_tidy_up", &flow, async {
            let Some(account) = self.gmail_load() else {
                return Ok(());
            };
            let token = match self.gmail_token(false).await {
                Ok(token) => token,
                Err(error) => {
                    warn!(error = error.id(), "tidy up failed");
                    return Ok(());
                }
            };
            let client = match self.gmail_client() {
                Ok(client) => client,
                Err(error) => {
                    warn!(error = error.id(), "tidy up failed");
                    return Ok(());
                }
            };
            if let Err(error) = client
                .tidy_up(
                    token.expose(),
                    &otp.message_id,
                    account.delete_after_reading,
                )
                .await
                .map_err(map_api_error)
            {
                warn!(error = error.id(), "tidy up failed");
            }
            Ok(())
        })
        .await;
    }
}

impl Shared {
    pub(crate) fn gmail(&self) -> std::sync::MutexGuard<'_, State> {
        self.gmail.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Core {
    fn gmail_client(&self) -> Result<gmail_api::GmailClient, GmailError> {
        let transport: Arc<dyn Transport> =
            self.shared.http.clone().ok_or_else(GmailError::offline)?;
        Ok(gmail_api::GmailClient::new(transport)
            .with_timeout(HTTP_TIMEOUT)
            .with_clock(self.shared.runtime.vtop_clock()))
    }

    fn gmail_load(&self) -> Option<CachedGmailAccount> {
        {
            let state = self.shared.gmail();
            if state.loaded {
                return state.account.clone();
            }
        }
        let loaded = self.shared.secrets.as_ref().and_then(|secrets| {
            match secrets.open(SECRET_NAME.into()) {
                Ok(Some(bytes)) if !bytes.is_empty() => {
                    serde_json::from_slice::<StoredGmailAccount>(&bytes)
                        .ok()
                        .map(CachedGmailAccount::from)
                }
                Ok(_) => None,
                Err(error) => {
                    warn!(%error, "gmail secret not opened");
                    None
                }
            }
        });
        let mut state = self.shared.gmail();
        if !state.loaded {
            state.account = loaded;
            state.loaded = true;
        }
        state.account.clone()
    }

    fn gmail_save(&self, account: &CachedGmailAccount) {
        {
            let mut state = self.shared.gmail();
            state.loaded = true;
            state.account = Some(account.clone());
        }
        self.events.shell.set_gmail(Some(
            account.to_public(self.shared.runtime.clock().now_ms()),
        ));
        let Some(secrets) = &self.shared.secrets else {
            return;
        };
        let stored = StoredGmailAccount::from(account);
        match serde_json::to_vec(&stored) {
            Ok(bytes) => {
                if let Err(error) = secrets.seal(SECRET_NAME.into(), bytes) {
                    warn!(%error, "gmail secret not saved");
                }
            }
            Err(error) => warn!(%error, "gmail account not serialized"),
        }
    }

    #[cfg(target_arch = "wasm32")]
    async fn gmail_sign_in(
        &self,
        _flow: &str,
        _client: GmailClient,
        _regno: &str,
    ) -> Result<GmailAccount, GmailError> {
        Err(GmailError::SignInRefused {
            code: "web_unavailable".into(),
            reason: "Connecting Gmail directly isn't available in the web app. Use mail forwarding instead.".into(),
        })
    }

    #[cfg(not(target_arch = "wasm32"))]
    async fn gmail_sign_in(
        &self,
        flow: &str,
        client: GmailClient,
        regno: &str,
    ) -> Result<GmailAccount, GmailError> {
        let verifier = SecretString::from(random_b64(32));
        let challenge = pkce_s256(verifier.expose());
        let oauth_state = random_b64(16);

        let listener = TcpListener::bind("127.0.0.1:0").map_err(|_| GmailError::offline())?;
        let port = listener
            .local_addr()
            .map_err(|_| GmailError::offline())?
            .port();
        let redirect = format!("http://127.0.0.1:{port}");
        let scope_param = format!("openid email {SCOPE}");
        let url = format!(
            "{AUTH}?{}",
            gmail_api::encode_query(&[
                ("client_id", &client.id),
                ("redirect_uri", &redirect),
                ("response_type", "code"),
                ("scope", &scope_param),
                ("code_challenge", &challenge),
                ("code_challenge_method", "S256"),
                ("state", &oauth_state),
                ("access_type", "offline"),
                ("prompt", "consent"),
                ("hd", "vitapstudent.ac.in"),
            ])
        );
        info!(port, "sign-in opened");
        if let Some(urls) = &self.shared.urls {
            urls.open(url);
        }
        let sign_in_ms = {
            #[cfg(test)]
            {
                self.shared
                    .gmail()
                    .sign_in_ms_override
                    .unwrap_or(SIGN_IN_MS)
            }
            #[cfg(not(test))]
            {
                SIGN_IN_MS
            }
        };
        let code = SecretString::from(
            await_redirect(listener, port, oauth_state, sign_in_ms, &self.shared).await?,
        );
        let client_secret = client
            .secret
            .filter(|s| !s.is_empty())
            .map(SecretString::from);

        let api = self.gmail_client()?;
        let tokens = self
            .gmail_until_reachable(|| async {
                api.exchange_code(
                    code.expose(),
                    &client.id,
                    client_secret.as_ref().map(SecretString::expose),
                    &redirect,
                    verifier.expose(),
                )
                .await
                .map_err(map_api_error)
            })
            .await?;

        let access_token = SecretString::from(tokens.access_token);
        let refresh_token = SecretString::from(tokens.refresh_token);
        let revoke_token = if refresh_token.is_empty() {
            access_token.clone()
        } else {
            refresh_token.clone()
        };

        let finish: Result<GmailAccount, GmailError> = async {
            if access_token.is_empty() || refresh_token.is_empty() {
                return Err(GmailError::NoTokens {
                    reason: "Google didn't finish signing you in. Please try again.".into(),
                });
            }
            if !tokens.scope.split(' ').any(|s| s == SCOPE) {
                return Err(GmailError::NoScope {
                    reason: "Tick the Gmail permission on Google's screen, then try again.".into(),
                });
            }
            let email = email_from_id_token(tokens.id_token.as_deref().unwrap_or_default())
                .ok_or_else(|| GmailError::NoEmail {
                    reason: "Couldn't read your Google account's email.".into(),
                })?;
            if let Some(problem) = college_account_problem(&email, regno) {
                return Err(GmailError::WrongAccount { reason: problem });
            }
            match api.profile_email(access_token.expose()).await {
                Ok(_) => {}
                Err(GmailApiError::Forbidden { .. }) => {
                    return Err(GmailError::GmailOff {
                        reason: "Gmail didn't let the app in. Turn on the Gmail API in your project (step 2), wait a minute and connect again.".into(),
                    });
                }
                Err(error) => return Err(map_api_error(error)),
            }
            let now_ms = self.shared.runtime.clock().now_ms();
            let ends = tokens
                .refresh_token_expires_in_secs
                .map_or(0, |secs| expires_at_ms(now_ms, secs));
            let expires_ms = expires_at_ms(now_ms, tokens.expires_in_secs);
            let saved = {
                let _op = self.shared.gmail_lock.lock().await;
                let delete_after = self
                    .gmail_load()
                    .is_none_or(|prev| prev.delete_after_reading);
                let cached = CachedGmailAccount {
                    email,
                    client_id: client.id,
                    client_secret,
                    project: client.project,
                    refresh_token,
                    access_token,
                    expires_at_ms: expires_ms,
                    delete_after_reading: delete_after,
                    grant_ends_at_ms: ends,
                    ended: false,
                };
                self.gmail_save(&cached);
                cached
            };
            self.settings.set(SettingChange::OtpSource {
                value: Some(OtpSource::Gmail),
            });
            self.change_sync_health(flow, |health| health.resumed_if(SyncResume::Gmail));
            let grant_days = saved
                .days_left(now_ms)
                .map_or_else(|| "-".into(), |d| d.to_string());
            info!(grant_days, "connected");
            Ok(saved.to_public(now_ms))
        }
        .await;

        if finish.is_err() {
            self.gmail_revoke(&revoke_token).await;
        }
        finish
    }

    async fn gmail_find_otp_inner(
        &self,
        since_ms: i64,
        tried: &[String],
    ) -> Result<Option<GmailOtp>, GmailError> {
        let Some(account) = self.gmail_load() else {
            return Ok(None);
        };
        let now_ms = self.shared.runtime.clock().now_ms();
        if account.needs_reconnect(now_ms) {
            return Err(GmailError::ended());
        }
        let issued_at_secs = u64::try_from(since_ms / 1000).unwrap_or(0);
        let tried_set: HashSet<String> = tried.iter().cloned().collect();
        let api = self.gmail_client()?;
        let token = self.gmail_token(false).await?;
        let found = match api
            .find_otp(token.expose(), issued_at_secs, &tried_set)
            .await
            .map_err(map_api_error)
        {
            Err(GmailError::Unauthorized { .. }) => {
                let refreshed = self.gmail_token(true).await?;
                api.find_otp(refreshed.expose(), issued_at_secs, &tried_set)
                    .await
                    .map_err(map_api_error)?
            }
            other => other?,
        };
        Ok(found.map(|otp| GmailOtp {
            code: otp.code,
            message_id: otp.message_id,
        }))
    }

    async fn gmail_token(&self, force: bool) -> Result<SecretString, GmailError> {
        let _op = self.shared.gmail_lock.lock().await;
        let account = self.gmail_load().ok_or_else(|| GmailError::NotConnected {
            reason: "Gmail isn't connected.".into(),
        })?;
        let now_ms = self.shared.runtime.clock().now_ms();
        if !force && account.expires_at_ms > now_ms + 60_000 {
            return Ok(account.access_token);
        }
        let api = self.gmail_client()?;
        let refreshed = match api
            .refresh_token(
                account.refresh_token.expose(),
                &account.client_id,
                account.client_secret.as_ref().map(SecretString::expose),
            )
            .await
        {
            Ok(tokens) => tokens,
            Err(GmailApiError::InvalidGrant) => {
                let mut ended = account;
                ended.ended = true;
                self.gmail_save(&ended);
                info!("grant ended");
                return Err(GmailError::ended());
            }
            Err(error) => return Err(map_api_error(error)),
        };
        let mut fresh = account;
        fresh.access_token = SecretString::from(refreshed.access_token);
        fresh.expires_at_ms = expires_at_ms(
            self.shared.runtime.clock().now_ms(),
            refreshed.expires_in_secs,
        );
        self.gmail_save(&fresh);
        Ok(fresh.access_token)
    }

    #[cfg(not(target_arch = "wasm32"))]
    async fn gmail_until_reachable<T, F, Fut>(&self, mut call: F) -> Result<T, GmailError>
    where
        F: FnMut() -> Fut,
        Fut: Future<Output = Result<T, GmailError>>,
    {
        let window_ms = {
            #[cfg(test)]
            {
                self.shared
                    .gmail()
                    .reachable_window_ms_override
                    .unwrap_or(REACHABLE_WINDOW_MS)
            }
            #[cfg(not(test))]
            {
                REACHABLE_WINDOW_MS
            }
        };
        let clock = self.shared.runtime.clock();
        let deadline = clock.now_ms() + window_ms;
        let mut tries: u32 = 1;
        let mut backoff_ms = RETRY_BASE_MS;
        loop {
            match call().await {
                Ok(value) => {
                    if tries > 1 {
                        info!(tries, "reached Google");
                    }
                    return Ok(value);
                }
                Err(error @ GmailError::Unreachable { .. }) => {
                    let remaining = deadline - clock.now_ms();
                    if remaining <= 0 {
                        return Err(error);
                    }
                    let wait = backoff_ms.min(u64::try_from(remaining).unwrap_or(0));
                    clock.sleep(wait).await;
                    backoff_ms = (backoff_ms * 2).min(RETRY_MAX_MS);
                    tries = tries.saturating_add(1);
                }
                Err(error) => return Err(error),
            }
        }
    }

    async fn gmail_revoke(&self, token: &SecretString) {
        if let Ok(api) = self.gmail_client() {
            #[expect(
                clippy::let_underscore_must_use,
                reason = "revoking a Gmail token on error or disconnect is best effort"
            )]
            let _ = api.revoke_token(token.expose()).await;
        }
    }
}

fn map_api_error(error: GmailApiError) -> GmailError {
    match error {
        GmailApiError::Unreachable(_) => GmailError::unreachable(),
        GmailApiError::Transport(_) | GmailApiError::Malformed(_) => GmailError::offline(),
        GmailApiError::Unauthorized => GmailError::Unauthorized {
            reason: "Gmail turned down the sign-in. Connect Gmail again.".into(),
        },
        GmailApiError::Forbidden { status } => {
            warn!(status, "gmail api forbidden");
            GmailError::Forbidden {
                reason: "Gmail blocked access. Reconnect Gmail in Settings and try again.".into(),
                status,
            }
        }
        GmailApiError::InvalidGrant => GmailError::InvalidGrant {
            reason: "Google disconnected Gmail. Reconnect Gmail in Settings to continue.".into(),
        },
        GmailApiError::InvalidClient => GmailError::InvalidClient {
            reason: "Google didn't recognize your setup file. Download a new one from Google Cloud and import it again."
                .into(),
        },
        GmailApiError::Http { status, .. } => {
            warn!(status, "gmail api http error");
            GmailError::Http {
                status,
                reason: "Couldn't reach Google right now. Try again in a moment.".into(),
            }
        }
    }
}

fn expires_at_ms(now_ms: i64, expires_in_secs: u64) -> i64 {
    let delta = i64::try_from(expires_in_secs)
        .unwrap_or(i64::MAX / 1000)
        .saturating_mul(1000);
    now_ms.saturating_add(delta)
}

/// Wakes a blocking loopback `TcpListener::accept` if the sign-in future is cancelled or times out.
#[cfg(not(target_arch = "wasm32"))]
struct WakeListener {
    port: u16,
    cancelled: Arc<AtomicBool>,
    armed: bool,
}

#[cfg(not(target_arch = "wasm32"))]
impl Drop for WakeListener {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        self.cancelled.store(true, Ordering::Release);
        #[expect(
            clippy::let_underscore_must_use,
            reason = "best-effort self-connect to unblock TcpListener::accept"
        )]
        let _ = TcpStream::connect(("127.0.0.1", self.port));
    }
}

#[cfg(not(target_arch = "wasm32"))]
async fn await_redirect(
    listener: TcpListener,
    port: u16,
    expected_state: String,
    sign_in_ms: u64,
    shared: &Shared,
) -> Result<String, GmailError> {
    let cancelled = Arc::new(AtomicBool::new(false));
    let mut guard = WakeListener {
        port,
        cancelled: cancelled.clone(),
        armed: true,
    };
    let (tx, rx) = async_channel::bounded(1);
    let spawned = std::thread::Builder::new()
        .name("gmail-oauth".into())
        .spawn(move || {
            let outcome = accept_redirect(listener, &expected_state, &cancelled);
            #[expect(
                clippy::let_underscore_must_use,
                reason = "caller may have timed out and dropped the receiver"
            )]
            let _ = tx.send_blocking(outcome);
        });
    if spawned.is_err() {
        return Err(GmailError::timeout());
    }
    let result = shared.runtime.timeout(sign_in_ms, rx.recv()).await;
    match result {
        Ok(Ok(res)) => {
            guard.armed = false;
            res
        }
        _ => Err(GmailError::timeout()),
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn accept_redirect(
    listener: TcpListener,
    expected_state: &str,
    cancelled: &AtomicBool,
) -> Result<String, GmailError> {
    for _ in 0..MAX_REDIRECT_ACCEPTS {
        let Ok((mut stream, _)) = listener.accept() else {
            return Err(GmailError::timeout());
        };
        if cancelled.load(Ordering::Acquire) {
            return Err(GmailError::timeout());
        }
        #[expect(
            clippy::let_underscore_must_use,
            reason = "read timeout on loopback stream is best effort"
        )]
        let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
        let mut line = String::new();
        {
            let mut reader = BufReader::new(&stream).take(MAX_REDIRECT_LINE_BYTES);
            #[expect(
                clippy::let_underscore_must_use,
                reason = "empty or closed request line is handled as missing params"
            )]
            let _ = reader.read_line(&mut line);
        }
        let target = line.split(' ').nth(1).unwrap_or_default();
        let query_str = target.split_once('?').map_or("", |(_, q)| q);
        let params: Vec<(String, String)> = query_str
            .split('&')
            .filter_map(|part| {
                let (k, v) = part.split_once('=')?;
                Some((percent_decode(k), percent_decode(v)))
            })
            .collect();
        if params.is_empty() {
            reply_http(&mut stream, 404, "Not found");
            continue;
        }
        let find = |key: &str| {
            params
                .iter()
                .find(|(k, _)| k == key)
                .map(|(_, v)| v.as_str())
        };
        let error = find("error");
        let code = find("code");
        let done = code.is_some() && find("state") == Some(expected_state);
        reply_http(
            &mut stream,
            200,
            if done {
                "Almost done: go back to Vitap Mate to finish connecting Gmail."
            } else {
                "Google sign-in didn't finish. Go back to Vitap Mate and try again."
            },
        );
        if let Some(err) = error {
            info!(error = err, "sign-in refused");
            return Err(GmailError::sign_in_refused(err));
        }
        if !done {
            return Err(GmailError::BadState {
                reason: "Google's answer didn't match this sign-in. Try again.".into(),
            });
        }
        if let Some(code) = code {
            return Ok(code.to_owned());
        }
    }
    Err(GmailError::timeout())
}

#[cfg(not(target_arch = "wasm32"))]
fn reply_http(stream: &mut TcpStream, status: u16, text: &str) {
    let status_text = if status == 200 { "OK" } else { "Not Found" };
    let html = format!(
        "<!doctype html><meta name=viewport content=\"width=device-width\"><body style=\"font:18px sans-serif;padding:24px\">{text}</body>"
    );
    let response = format!(
        "HTTP/1.1 {status} {status_text}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{html}",
        html.len()
    );
    #[expect(
        clippy::let_underscore_must_use,
        reason = "best-effort HTTP reply to the browser redirect tab"
    )]
    let _ = stream.write_all(response.as_bytes());
    #[expect(
        clippy::let_underscore_must_use,
        reason = "best-effort flush of HTTP reply"
    )]
    let _ = stream.flush();
}

/// Validates a VIT-AP college Gmail address holding `regno`.
#[cfg(not(target_arch = "wasm32"))]
fn college_account_problem(email: &str, regno: &str) -> Option<String> {
    if !email.to_ascii_lowercase().ends_with("@vitapstudent.ac.in") {
        return Some("Use your @vitapstudent.ac.in Google account.".into());
    }
    let local = email.split('@').next().unwrap_or_default();
    let from_email: String = local
        .split('.')
        .rev()
        .find(|part| !part.is_empty())
        .unwrap_or_default()
        .to_ascii_lowercase()
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect();
    let expected: String = regno
        .to_ascii_lowercase()
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect();
    if expected.is_empty() || !from_email.ends_with(&expected) {
        return Some(format!(
            "Use the college Google account with your registration number ({regno})."
        ));
    }
    None
}

#[cfg(not(target_arch = "wasm32"))]
fn email_from_id_token(id_token: &str) -> Option<String> {
    let payload_b64 = id_token.split('.').nth(1)?;
    let bytes = URL_SAFE_NO_PAD
        .decode(payload_b64.trim_end_matches('='))
        .ok()?;
    let json: Value = serde_json::from_slice(&bytes).ok()?;
    let email = json.get("email")?.as_str()?.trim();
    (!email.is_empty()).then(|| email.to_owned())
}

#[cfg(not(target_arch = "wasm32"))]
fn random_b64(bytes: usize) -> String {
    let seed = vmate_shared::device_sig::generate_seed();
    if bytes == 32 {
        return seed;
    }
    let decoded = URL_SAFE_NO_PAD.decode(&seed).unwrap_or_default();
    let slice = decoded.get(..bytes).unwrap_or(&decoded);
    URL_SAFE_NO_PAD.encode(slice)
}

#[cfg(not(target_arch = "wasm32"))]
fn pkce_s256(verifier: &str) -> String {
    let hex_hash = vmate_shared::tokens::hash(verifier);
    let bytes = hex_decode(&hex_hash);
    URL_SAFE_NO_PAD.encode(bytes)
}

#[cfg(not(target_arch = "wasm32"))]
fn hex_decode(hex: &str) -> Vec<u8> {
    let (pairs, _) = hex.as_bytes().as_chunks::<2>();
    let mut out = Vec::with_capacity(pairs.len());
    for &[h, l] in pairs {
        if let (Some(hi), Some(lo)) = (hex_nibble(h), hex_nibble(l)) {
            out.push((hi << 4) | lo);
        }
    }
    out
}

#[cfg(not(target_arch = "wasm32"))]
fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let Some(&b) = bytes.get(i) else { break };
        if b == b'+' {
            out.push(b' ');
            i += 1;
        } else if b == b'%'
            && let (Some(&h), Some(&l)) = (bytes.get(i + 1), bytes.get(i + 2))
            && let (Some(hi), Some(lo)) = (hex_nibble(h), hex_nibble(l))
        {
            out.push((hi << 4) | lo);
            i += 3;
        } else {
            out.push(b);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
pub(crate) mod tests;
