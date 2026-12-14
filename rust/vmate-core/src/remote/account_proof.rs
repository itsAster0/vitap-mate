//! The account proof (Burn-After-Proving over TLS 1.2): how this phone shows the server who the
//! student is without ever exposing a live VTOP session.
//!
//! 1. `auth:proveStart` hands out a one-use ticket; the phone opens `wss://<host>/proof/v2?ticket=`
//!    and fetches `/vtop/content?n=<binding>` over TLS 1.2 (`P-256` + EMS) through the verifier's
//!    raw TCP relay while capturing its ephemeral ECDHE scalar `x`.
//! 2. Before revealing `x`, the phone burns the exact proven `JSESSIONID` with VTOP
//!    (`POST /vtop/logout` + `confirm_logged_out_session` with explicit `Cookie: JSESSIONID=...`).
//!    When the raw direct HTTP transport (`Shared::http`) is available, burn hops go Direct to
//!    VTOP so the Cloudflare proxy Worker never sees the proven cookie; only if Direct cannot
//!    reach VTOP (or in host tests without `Shared::http`) does burn fall back to the session's
//!    chosen `Routed` transport (which may traverse `vmate-proxy` if the student chose Proxy).
//!    If logout fails or VTOP does not affirmatively confirm the session is dead, the prover
//!    fails closed: it shuts down the socket and drops (zeroizes) `x` without ever sending a
//!    reveal frame.
//! 3. Only after VTOP confirms the session is dead does the phone send `{"reveal":"<64-hex>"}`.
//!    The verifier replays the TLS 1.2 transcript in <1 ms, marks the ticket proved, and replies
//!    with `{"ok":true,"registrationNumber":"..."}`. The phone trades the ticket for its JWT
//!    (`auth:token`, [`crate::remote::backend`]). Local `session.json` is cleared so the next
//!    VTOP fetch lazily re-logs in over the user's chosen route.
//!
//! Kotlin carries the WebSocket ([`ProofNetwork`]), as it carries VTOP's hops (`transport.rs`);
//! without one, proving fails. The session id, scalar and ticket are never logged.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use futures::future::{Either, select};
use serde::Deserialize;
use serde_json::{Value, json};
use tracing::{info, warn};
use vtop_client::{SessionState, VtopClient, VtopError};

use crate::device::EdgeError;
use crate::remote::backend::Kind;
use crate::remote::plugins;
use crate::runtime::Stopwatch;
use crate::transport::{Header, TransportError};
use crate::{Core, SESSION};
pub use vmate_domain::host::{ProofFrame, ProofOpened};
use vmate_domain::policy::problem::CoreError;
use vmate_domain::policy::server_code::ServerCode;

/// Holds a live VTOP `JSESSIONID` / cookie header backed by
/// [`vmate_domain::foundations::secret::SecretString`] (zeroized on drop and redacted in logs).
#[derive(Clone, Debug)]
pub(crate) struct SecretString(vmate_domain::foundations::secret::SecretString);

impl SecretString {
    pub(crate) fn new(value: String) -> Self {
        Self(vmate_domain::foundations::secret::SecretString::from(value))
    }

    pub(crate) fn as_str(&self) -> &str {
        self.0.expose()
    }
}

impl std::ops::Deref for SecretString {
    type Target = str;

    fn deref(&self) -> &Self::Target {
        self.0.expose()
    }
}

/// How long opening the socket may take.
const OPEN_TIMEOUT: Duration = Duration::from_secs(10);

/// What opening an internal [`ProofNetwork`] socket gave.
pub enum ProofSocketOpened {
    Open {
        socket: Arc<dyn ProofSocket>,
    },
    /// The server refused before the upgrade: its status and `{ code, error }` body.
    Refused {
        status: u16,
        body: Vec<u8>,
    },
}

/// Internal network adapter for account proofs (bridged from [`crate::NetPort`]).
#[async_trait::async_trait]
pub trait ProofNetwork: Send + Sync {
    /// Opens a WebSocket to `url` (`wss://…`) with `headers` as they are. Never logs `url` (it
    /// carries the single-use ticket) or `headers`, and neither follows redirects nor retries: a
    /// ticket works once.
    async fn open(
        &self,
        url: String,
        headers: Vec<Header>,
        timeout_ms: u32,
    ) -> Result<ProofSocketOpened, TransportError>;

    /// The phone's trusted CA certificates (DER), which the OS keeps current: the proof checks
    /// VTOP's certificate against them, so the app ships no root list of its own.
    #[cfg_attr(
        not(feature = "proof"),
        expect(
            dead_code,
            reason = "only called by BurnProver when feature \"proof\" is on"
        )
    )]
    fn trust_roots(&self) -> Vec<Vec<u8>>;
}

/// One WebSocket. `send` carries raw TLS bytes as [`ProofFrame::Binary`] and the final scalar
/// reveal as [`ProofFrame::Text`]; `receive` keeps the order frames arrived in, and `shutdown`
/// makes a pending `receive` return promptly.
#[async_trait::async_trait]
pub trait ProofSocket: Send + Sync {
    /// Sends one binary or text message.
    async fn send(&self, frame: ProofFrame) -> Result<(), TransportError>;
    /// The next message; None once the socket closed.
    async fn receive(&self) -> Result<Option<ProofFrame>, TransportError>;
    /// Closes the socket (named `shutdown` rather than `close` to avoid clashing with
    /// host-language `AutoCloseable.close`).
    fn shutdown(&self);
}

/// The verifier's last message when it proved.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Proved {
    ok: bool,
    registration_number: String,
}

pub(crate) fn failed(reason: impl Into<String>) -> CoreError {
    CoreError::Other {
        reason: reason.into(),
    }
}

/// `{ code, error }` from the server as the error the account call would have given.
fn refusal(body: &[u8]) -> CoreError {
    let body: Value = serde_json::from_slice(body).unwrap_or_default();
    let text = |key| body.get(key).and_then(Value::as_str).unwrap_or_default();
    match (text("code"), text("error")) {
        ("", _) => {
            warn!(route = "proof", "verifier sent an unexpected answer");
            failed("Couldn't verify your VTOP account right now. Try again in a moment.")
        }
        (code, message) => EdgeError::Status {
            code: ServerCode::parse(code),
            message: message.into(),
        }
        .into(),
    }
}

/// A closed socket when the proof is done with it, whichever way.
struct Shut(Arc<dyn ProofSocket>);

impl Drop for Shut {
    fn drop(&mut self) {
        self.0.shutdown();
    }
}

/// Byte and frame counts across the proof WebSocket.
#[derive(Default)]
pub(crate) struct RelayCounters {
    up_msgs: AtomicU64,
    up_bytes: AtomicU64,
    down_msgs: AtomicU64,
    down_bytes: AtomicU64,
}

impl RelayCounters {
    pub(crate) fn count_up(&self, len: usize) {
        self.up_msgs.fetch_add(1, Ordering::Relaxed);
        self.up_bytes.fetch_add(len as u64, Ordering::Relaxed);
    }

    pub(crate) fn count_down(&self, len: usize) {
        self.down_msgs.fetch_add(1, Ordering::Relaxed);
        self.down_bytes.fetch_add(len as u64, Ordering::Relaxed);
    }
}

/// A proof's step timings (ms) and its traffic each way, for its one log line: numbers only,
/// never the ticket, scalar or session.
#[derive(Default)]
struct Stats {
    verify_ms: AtomicU64,
    prove_start_ms: AtomicU64,
    ws_open_ms: AtomicU64,
    relay_ms: AtomicU64,
    burn_ms: AtomicU64,
    reveal_ms: AtomicU64,
    io: RelayCounters,
}

fn since(at: Stopwatch) -> u64 {
    at.elapsed_ms()
}

impl Stats {
    fn set(field: &AtomicU64, ms: u64) {
        field.store(ms, Ordering::Relaxed);
    }

    /// The proof's line, `outcome` "proved" or why not; `auth:token`'s time is on the
    /// "server identity" line after it.
    fn log(&self, outcome: &str, ms: u64) {
        let get = |field: &AtomicU64| field.load(Ordering::Relaxed);
        info!(
            route = "proof",
            outcome,
            ms,
            verify_session_ms = get(&self.verify_ms),
            prove_start_ms = get(&self.prove_start_ms),
            ws_open_ms = get(&self.ws_open_ms),
            relay_ms = get(&self.relay_ms),
            burn_ms = get(&self.burn_ms),
            reveal_ms = get(&self.reveal_ms),
            up_msgs = get(&self.io.up_msgs),
            up_bytes = get(&self.io.up_bytes),
            down_msgs = get(&self.io.down_msgs),
            down_bytes = get(&self.io.down_bytes),
            "proof timings"
        );
    }
}

impl Core {
    /// Proves the signed-in student's regno to the server within `budget`: the ticket, now
    /// proved, for `auth:token`. The regno is the one VTOP named for this session (a proof for
    /// anyone else fails).
    pub(crate) async fn prove_account(
        &self,
        flow: &str,
        budget: Duration,
    ) -> Result<String, CoreError> {
        let stats = Stats::default();
        let started = Stopwatch::start();
        let proving = std::pin::pin!(self.prove_with(flow, &stats));
        let budget_ms = u64::try_from(budget.as_millis()).unwrap_or(u64::MAX);
        let deadline = self.shared.runtime.sleep(budget_ms);
        let (out, outcome) = match select(proving, deadline).await {
            Either::Left((out, _)) => {
                let outcome = match &out {
                    Ok(_) => "proved",
                    Err(CoreError::Offline) => "offline",
                    Err(_) => "failed",
                };
                (out, outcome)
            }
            Either::Right(_) => (
                Err(failed(
                    "Verifying your account took too long. Check your connection and try again.",
                )),
                "timed out",
            ),
        };
        stats.log(outcome, since(started));
        out
    }

    async fn prove_with(&self, flow: &str, stats: &Stats) -> Result<String, CoreError> {
        let prover = plugins::identity_prover();
        prover.check_available()?;
        let network = (self.shared.proof.clone()).ok_or_else(|| {
            failed("Account verification isn't available right now. Update the app or try again later.")
        })?;
        let device = self.registration().0;

        // Verify (or re-login) with VTOP *before* capturing `slot`, validating the 32-hex
        // JSESSIONID, or requesting a rate-limited ticket: a stale or malformed cookie refreshes
        // via re-login instead of failing early, and an unprovable cookie spends no ticket.
        let (regno, session_id) = {
            let at = Stopwatch::start();
            #[expect(
                clippy::disallowed_methods,
                reason = "the session id goes only into the TLS request to VTOP and is burned before scalar reveal"
            )]
            let checked = signed_in!(self, |client| async {
                let regno = client.verify_session().await?;
                Ok::<_, VtopError>((
                    regno,
                    SecretString::new(client.cookie_header().unwrap_or_default()),
                ))
            });
            Stats::set(&stats.verify_ms, since(at));
            let (regno, cookies) = checked?;
            let session_id = prover.session_id(&cookies).ok_or_else(|| {
                warn!(route = "proof", "VTOP session cookie is not provable");
                failed(
                    "Your VTOP sign-in needs to be refreshed before verifying your account. Sign in again and try again.",
                )
            })?;
            (regno, session_id)
        };
        let slot = self.current()?;

        let ticket = {
            let at = Stopwatch::start();
            let start = self
                .signed_call(flow, Kind::Mutation, "auth:proveStart", &json!({}))
                .await;
            Stats::set(&stats.prove_start_ms, since(at));
            // Only URL-safe characters: it goes in the query as it is.
            start?
                .get("ticket")
                .and_then(Value::as_str)
                .filter(|t| {
                    (16..=128).contains(&t.len())
                        && t.bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
                })
                .ok_or_else(|| {
                    warn!(route = "proof", "auth:proveStart returned no valid ticket");
                    failed("Couldn't start account verification. Try again in a moment.")
                })?
                .to_string()
        };
        let prepared = prover.prepare(self, &ticket, &device, session_id.clone())?;
        let shut = {
            let url = format!(
                "{}/proof/v2?ticket={ticket}",
                self.forwarding_server()
                    .trim_end_matches('/')
                    .replacen("https://", "wss://", 1)
                    .replacen("http://", "ws://", 1)
            );
            let at = Stopwatch::start();
            let opened = network
                .open(url, Vec::new(), OPEN_TIMEOUT.as_millis() as u32)
                .await;
            Stats::set(&stats.ws_open_ms, since(at));
            let opened = opened.map_err(|error| match error {
                TransportError::Connect { .. } | TransportError::Timeout { .. } => {
                    CoreError::Offline
                }
                TransportError::Other { reason } => {
                    warn!(
                        route = "proof",
                        reason = reason.as_str(),
                        "proof socket open failed"
                    );
                    failed("Lost connection while verifying your account. Try again.")
                }
            })?;
            let socket = match opened {
                ProofSocketOpened::Open { socket } => socket,
                ProofSocketOpened::Refused { status, body } => {
                    info!(status, route = "proof", "proof refused");
                    return Err(refusal(&body));
                }
            };
            Shut(socket)
        };
        let socket = shut.0.clone();
        let started = Stopwatch::start();

        // Step 1: Fetch /vtop/content over TLS 1.2 through the verifier's raw TCP relay and
        // verify the response locally before burning the live VTOP session.
        let relay_started = Stopwatch::start();
        let captured = prepared.fetch(socket.clone(), &stats.io).await;
        Stats::set(&stats.relay_ms, since(relay_started));
        let captured = match captured {
            Ok(captured) => captured,
            Err(error) => {
                socket.shutdown();
                drop(shut);
                let ms = since(started);
                warn!(
                    ms,
                    route = "proof",
                    error = error.message.as_str(),
                    "proof relay failed"
                );
                // The prover's own refusal is the cause; otherwise an early verifier answer
                // (e.g. challenge_invalid, proof_busy) says why better than a closed relay.
                return Err(match error.early_text {
                    Some(text)
                        if !error.refused && serde_json::from_str::<Proved>(&text).is_err() =>
                    {
                        refusal(text.as_bytes())
                    }
                    _ => failed(
                        "Couldn't verify your VTOP account right now. Try again in a moment.",
                    ),
                });
            }
        };
        let local_regno = captured.regno().map(str::to_owned);
        if local_regno
            .as_deref()
            .is_none_or(|found| !found.eq_ignore_ascii_case(&regno))
        {
            socket.shutdown();
            drop(captured);
            drop(shut);
            warn!(
                ms = since(started),
                route = "proof",
                "relayed page names another student"
            );
            return Err(failed(
                "You're signed into a different VTOP account. Sign in again and try again.",
            ));
        }

        // Step 2: Single-burn cookie directly with VTOP via the user's chosen Direct/Proxy route.
        // HARD INVARIANT (fail-closed): NEVER reveal the scalar unless VTOP affirmatively confirms
        // the JSESSIONID is dead.
        let burn_started = Stopwatch::start();
        let burned = self.burn_proven_session(&slot, &session_id, prover).await;
        Stats::set(&stats.burn_ms, since(burn_started));
        if let Err(error) = burned {
            socket.shutdown();
            drop(captured);
            drop(shut);
            warn!(
                ms = since(started),
                route = "proof",
                %error,
                "proof aborted: VTOP session burn did not confirm logout"
            );
            return Err(error);
        }

        // Step 3: Reveal the ephemeral P-256 scalar x (consumes and zeroizes `captured`).
        let reveal_started = Stopwatch::start();
        let reveal_json = captured.into_reveal_json()?;
        stats.io.count_up(reveal_json.len());
        if let Err(error) = socket.send(ProofFrame::Text { text: reveal_json }).await {
            let early = recv_verdict(&socket, &stats.io).await;
            Stats::set(&stats.reveal_ms, since(reveal_started));
            drop(shut);
            let ms = since(started);
            warn!(ms, route = "proof", %error, "proof reveal send failed");
            return Err(match early {
                Some(text) if serde_json::from_str::<Proved>(&text).is_err() => {
                    refusal(text.as_bytes())
                }
                _ => failed("Lost connection while verifying your account. Try again."),
            });
        }

        // Step 4: Read the verifier's verdict.
        let last = recv_verdict(&socket, &stats.io).await;
        Stats::set(&stats.reveal_ms, since(reveal_started));
        drop(shut);
        let ms = since(started);
        // The reveal went out, so the verifier has the scalar; its answer was lost on the way
        // (a weak link). `auth:token` says whether it held, rather than a new proof.
        let Some(last) = last else {
            warn!(ms, route = "proof", "proof sent, its answer lost");
            return Ok(ticket);
        };
        let proved = match serde_json::from_str::<Proved>(&last) {
            Ok(proved) if proved.ok => proved,
            _ => {
                info!(ms, route = "proof", "proof refused");
                return Err(refusal(last.as_bytes()));
            }
        };
        if !proved.registration_number.eq_ignore_ascii_case(&regno) {
            warn!(ms, route = "proof", "proof names another student");
            return Err(failed(
                "You're signed into a different VTOP account. Sign in again and try again.",
            ));
        }
        Ok(ticket)
    }

    /// Burns the exact proven VTOP `JSESSIONID` and confirms VTOP invalidated it, clearing local
    /// persisted `session.json` so the next VTOP fetch lazily re-logs in. Fails closed on any
    /// logout or confirmation error.
    ///
    /// Transport policy: when `self.shared.http` (the raw Direct transport, bypassing
    /// [`crate::remote::route::Routed`]) is available, burn hops go **Direct** to VTOP so the
    /// Cloudflare proxy Worker never sees the proven `JSESSIONID`. Only when Direct cannot reach
    /// VTOP (or in host tests where `self.shared.http` is `None`) does burn fall back to
    /// `session.client` (which uses the student's chosen `Routed` transport; if Proxy is active,
    /// `vmate-proxy` will see `Cookie: JSESSIONID=...` on the logout/confirm hops).
    async fn burn_proven_session(
        &self,
        slot: &Arc<crate::Slot>,
        proven_session_id: &str,
        prover: &dyn plugins::IdentityProver,
    ) -> Result<(), CoreError> {
        if !self.is_current(slot) {
            return Err(CoreError::NotSignedIn);
        }
        let mut session = slot.write().await;
        if !self.is_current(slot) {
            return Err(CoreError::NotSignedIn);
        }
        #[expect(
            clippy::disallowed_methods,
            reason = "read here only to confirm the proven session id is the one being burned"
        )]
        let current_cookies = SecretString::new(session.client.cookie_header().unwrap_or_default());
        if prover
            .session_id(&current_cookies)
            .is_none_or(|id| id.as_str() != proven_session_id)
        {
            warn!(route = "proof", "VTOP session changed before logout");
            return Err(failed(
                "Your VTOP sign-in changed during verification. Try again.",
            ));
        }

        // Remove persisted `SESSION` if this future is cancelled (e.g. outer `budget` fires)
        // after `POST /vtop/logout` was sent or succeeded, so a burned session is never left on
        // disk. Disarmed only if `logout_session` explicitly fails before ending the session.
        struct BurnCleanup<'a> {
            core: &'a Core,
            armed: bool,
        }
        impl Drop for BurnCleanup<'_> {
            fn drop(&mut self) {
                if self.armed {
                    self.core.remove_file(SESSION);
                }
            }
        }
        let mut cleanup = BurnCleanup {
            core: self,
            armed: true,
        };

        // Prefer burning directly over `self.shared.http` when present (and not in proxy-only
        // mode) so the Cloudflare Proxy Worker does not observe `JSESSIONID` during logout.
        if self.shared.proxy_only_origin.is_none()
            && let Some(direct_transport) = self.shared.http.clone()
        {
            #[expect(
                clippy::disallowed_methods,
                reason = "read here only to copy CSRF/regno into a direct VTOP logout client; never sent to our servers"
            )]
            let state = session.client.session_state();
            let snapshot = SessionState {
                cookies: format!("JSESSIONID={proven_session_id}"),
                csrf_token: state.csrf_token,
                registration_number: state.registration_number,
                otp_issued_at: None,
                logged_in_at: state.logged_in_at,
            };
            if let Ok(mut direct_client) = VtopClient::builder()
                .config(crate::dev::vtop_config(&self.shared))
                .transport(direct_transport)
                .clock(self.shared.runtime.vtop_clock())
                .with_session(&snapshot)
            {
                match direct_client.logout_session(proven_session_id).await {
                    Ok(()) => {
                        self.remove_file(SESSION);
                        session.client.clear_session();
                        let dead = direct_client
                            .confirm_logged_out_session(proven_session_id)
                            .await
                            .map_err(|error| {
                                warn!(route = "proof", %error, "could not confirm direct VTOP logout");
                                failed(
                                    "Couldn't finish verifying your account with VTOP. Try again in a moment.",
                                )
                            })?;
                        if !dead {
                            warn!(
                                route = "proof",
                                "direct VTOP burn did not confirm session ended"
                            );
                            return Err(failed(
                                "Couldn't finish verifying your account with VTOP. Try again in a moment.",
                            ));
                        }
                        cleanup.armed = false;
                        return Ok(());
                    }
                    Err(VtopError::NetworkError | VtopError::VtopUnavailable(_)) => {
                        warn!(
                            route = "proof",
                            "direct VTOP burn unreachable; falling back to chosen route"
                        );
                    }
                    Err(error) => {
                        cleanup.armed = false;
                        warn!(route = "proof", %error, "could not end VTOP session directly");
                        return Err(failed(
                            "Couldn't finish verifying your account with VTOP. Try again in a moment.",
                        ));
                    }
                }
            }
        }

        if let Err(error) = session.client.logout_session(proven_session_id).await {
            cleanup.armed = false;
            warn!(route = "proof", %error, "could not end VTOP session");
            return Err(failed(
                "Couldn't finish verifying your account with VTOP. Try again in a moment.",
            ));
        }
        // VTOP accepted logout: clear `SESSION` and the in-memory client/cookie store immediately
        // so an outer timeout or confirmation error never leaves the burned session dirty.
        self.remove_file(SESSION);
        session.client.clear_session();
        let dead = session
            .client
            .confirm_logged_out_session(proven_session_id)
            .await
            .map_err(|error| {
                warn!(route = "proof", %error, "could not confirm VTOP logout");
                failed("Couldn't finish verifying your account with VTOP. Try again in a moment.")
            })?;
        if !dead {
            warn!(route = "proof", "VTOP did not confirm session ended");
            return Err(failed(
                "Couldn't finish verifying your account with VTOP. Try again in a moment.",
            ));
        }
        cleanup.armed = false;
        Ok(())
    }
}

/// Reads until the verifier's text verdict arrives or the socket closes.
async fn recv_verdict(socket: &Arc<dyn ProofSocket>, counters: &RelayCounters) -> Option<String> {
    loop {
        match socket.receive().await {
            Ok(Some(ProofFrame::Text { text })) => return Some(text),
            Ok(Some(ProofFrame::Binary { data })) => counters.count_down(data.len()),
            Ok(None) | Err(_) => return None,
        }
    }
}

#[cfg(all(test, feature = "proof"))]
pub(crate) mod tests;
