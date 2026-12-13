//! `GET /proof/v2?ticket=`: the phone's Burn-After-Proving TLS 1.2 proof of its regno (`vtop-proof`),
//! on a WebSocket the phone opens itself (Convex can't relay a socket).
//!
//! 1. The socket waits its turn for a slot ([`Queue`](crate::queue::Queue)), then uses the ticket
//!    up at Convex's [`PROOF_TICKET`](crate::convex::PROOF_TICKET), which names the device, and
//!    builds the statement bound to `(ticket, device)` before reading a byte from the phone.
//! 2. **Relay phase:** dials VTOP itself (`host:443`) and transparently relays raw TLS 1.2 bytes
//!    between the phone (`Message::Binary`) and VTOP while recording both directions up to
//!    [`MAX_CLIENT_BYTES`] / [`MAX_SERVER_BYTES`]. The verifier cannot decrypt anything yet.
//! 3. **Verify phase:** after the phone burns its VTOP `JSESSIONID` directly with VTOP and sends
//!    `{"reveal":"<64-hex>"}` as `Message::Text`, the verifier replays the TLS 1.2 key schedule,
//!    verifies VTOP's certificate chain + SKE signature + Finished MACs + `/vtop/content` policy
//!    in <1 ms, posts the verdict to [`PROOF_DONE`](crate::convex::PROOF_DONE), and answers with
//!    `{ok: true, registrationNumber}` or `{code, error}`.
//!
//! Proofs past [`PER_ADDRESS`] a minute from one address are turned away ([`ProofGate`]):
//! Convex caps proofs for everyone, and fresh device keys from one machine must not use that
//! cap up.

use std::collections::HashMap;
use std::io;
use std::net::{IpAddr, Ipv6Addr, SocketAddr};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use axum::Json;
use axum::extract::rejection::QueryRejection;
use axum::extract::ws::rejection::WebSocketUpgradeRejection;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{ConnectInfo, Extension, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use futures::stream::{SplitSink, SplitStream};
use futures::{SinkExt, StreamExt};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tracing::Instrument;
use vmate_shared::account::account_id;
use vtop_proof::content::{Content, VTOP_HOST, binding};
use vtop_proof::protocol::{MAX_CLIENT_BYTES, MAX_SERVER_BYTES, RevealMessage};
use vtop_proof::statement::Statement;
use vtop_proof::{TrustAnchor, UnixTime, tls12};

use crate::AppState;
use crate::convex::{ConvexError, ProofDone};
use crate::queue::NoSlot;

pub const PROOF_PUBLIC: &str = "/proof/v2";
/// The reason in a failed verdict, at most this long.
const MAX_REASON: usize = 200;
/// Longest wait for VTOP to accept the TCP connection.
pub const DIAL_TIMEOUT: Duration = Duration::from_secs(10);
/// Longest time the TLS relay with VTOP may stay open before VTOP closes.
pub const RELAY_TIMEOUT: Duration = Duration::from_secs(25);
/// Longest silence from the phone (also covers the phone's direct VTOP logout round-trip).
pub const IDLE_TIMEOUT: Duration = Duration::from_secs(30);
/// Hard cap on the entire connect + relay + wait-for-reveal phase so a trickle peer cannot hold a slot.
pub const TOTAL_TIMEOUT: Duration = Duration::from_secs(60);
/// Longest wait for a single WebSocket or TCP write/close before treating the peer as stalled.
pub const WRITE_TIMEOUT: Duration = Duration::from_secs(10);
/// Largest client-to-verifier WebSocket message the verifier takes (16 KiB).
const MAX_MESSAGE: usize = 16 << 10;

/// Timeouts governing one proof session; production uses the module constants and tests may shorten them.
#[derive(Clone, Copy, Debug)]
pub struct ProofTimeouts {
    pub dial: Duration,
    pub relay: Duration,
    pub idle: Duration,
    pub total: Duration,
    pub write: Duration,
}

impl Default for ProofTimeouts {
    fn default() -> Self {
        Self {
            dial: DIAL_TIMEOUT,
            relay: RELAY_TIMEOUT,
            idle: IDLE_TIMEOUT,
            total: TOTAL_TIMEOUT,
            write: WRITE_TIMEOUT,
        }
    }
}

/// The server a proof is held to and dialed: VTOP, or a fake one in tests.
#[derive(Clone)]
pub struct ProofTarget {
    /// The server name the proof must carry.
    pub host: String,
    /// What the verifier dials (`host:443`).
    pub addr: String,
    pub anchors: Vec<TrustAnchor<'static>>,
}

impl ProofTarget {
    pub fn vtop() -> Self {
        Self {
            host: VTOP_HOST.into(),
            addr: format!("{VTOP_HOST}:443"),
            anchors: tls12::mozilla_anchors().to_vec(),
        }
    }
}

#[derive(Deserialize)]
pub struct TicketQuery {
    ticket: String,
}

fn hex32(s: &str) -> bool {
    s.len() == 32
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Tickets are Convex's 128-bit random lower-case hex ids (`randomHex(16)`).
fn ticket_ok(s: &str) -> bool {
    hex32(s)
}

fn refuse(status: StatusCode, code: &str, error: &str) -> Response {
    tracing::Span::current().record("error.type", code);
    (status, Json(error_body(code, error))).into_response()
}

const BUSY: &str = "Too many proofs at once; try again shortly.";

async fn phase<T>(name: &'static str, work: impl Future<Output = T>) -> T {
    let started = Instant::now();
    let span_name = format!("proof.{name}");
    let out = work
        .instrument(tracing::info_span!("phase", otel.name = %span_name, name))
        .await;
    let ms = started.elapsed().as_millis() as u64;
    tracing::info!(phase = name, ms, "proof: {name} took {ms} ms");
    out
}

/// `GET /proof?ticket=`: the phone's proof, with the ticket from `auth:proveStart`.
pub async fn public(
    State(state): State<Arc<AppState>>,
    peer: Option<Extension<ConnectInfo<SocketAddr>>>,
    headers: HeaderMap,
    query: Result<Query<TicketQuery>, QueryRejection>,
    upgrade: Result<WebSocketUpgrade, WebSocketUpgradeRejection>,
) -> Response {
    let bad_ticket = || {
        refuse(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "ticket is the one auth:proveStart gave.",
        )
    };
    let Ok(Query(TicketQuery { ticket })) = query else {
        return bad_ticket();
    };
    if !ticket_ok(&ticket) {
        return bad_ticket();
    }
    let Ok(upgrade) = upgrade else {
        return refuse(
            StatusCode::UPGRADE_REQUIRED,
            "upgrade_required",
            "A WebSocket is required.",
        );
    };
    let peer_addr = peer.map(|Extension(ConnectInfo(addr))| addr);
    if !state.gate.allow(
        client_address(&headers, state.proxy_hops, peer_addr),
        Instant::now(),
    ) {
        tracing::info!("proof: turned away, {PER_ADDRESS} a minute from this address");
        return refuse(
            StatusCode::TOO_MANY_REQUESTS,
            "too_many_proofs",
            "Too many proofs from this network; try again in a minute.",
        );
    }
    if !state.queue.has_room() {
        tracing::info!(
            waiting = state.queue.waiting(),
            "proof: turned away, the line is full"
        );
        return refuse(StatusCode::SERVICE_UNAVAILABLE, "proof_busy", BUSY);
    }
    // The proof's own span: the socket runs after the response. Never records raw student `regno`
    // as an OTel span attribute so PII stays out of exported traces.
    let span = tracing::info_span!(
        "proof",
        proof.outcome = tracing::field::Empty,
        error.type = tracing::field::Empty,
        otel.status_code = tracing::field::Empty,
    );
    upgrade
        .max_message_size(MAX_MESSAGE)
        .max_frame_size(MAX_MESSAGE)
        .on_upgrade(move |socket| prove_ticket(state, socket, ticket).instrument(span))
}

/// Waits for a slot, uses up `ticket`, relays TLS 1.2 + verifies the revealed scalar, records the
/// verdict at Convex, and tells the phone.
async fn prove_ticket(state: Arc<AppState>, socket: WebSocket, ticket: String) {
    let (mut ws_tx, ws_rx) = socket.split();
    let slot = phase(
        "queue_wait",
        state
            .queue
            .enter(&mut ws_tx, || Message::Ping(Default::default())),
    )
    .await;
    let _slot = match slot {
        Ok(slot) => slot,
        Err(NoSlot::Gone) => {
            tracing::Span::current().record("proof.outcome", "gone");
            return;
        }
        Err(NoSlot::Full | NoSlot::TimedOut) => {
            let current = tracing::Span::current();
            current.record("proof.outcome", "busy");
            current.record("error.type", "proof_busy");
            current.record("otel.status_code", "ERROR");
            return reply(ws_tx, &error_body("proof_busy", BUSY), state.timeouts.write).await;
        }
    };
    // Validate and consume the ticket with Convex *before* dialing VTOP, preventing
    // unauthenticated VTOP TCP dial amplification.
    let device = match phase("ticket", state.convex.proof_ticket(&ticket)).await {
        Ok(Some(device)) if hex32(&device) => device,
        Ok(Some(_)) => {
            let current = tracing::Span::current();
            current.record("proof.outcome", "invalid_device");
            current.record("error.type", "server_unavailable");
            current.record("otel.status_code", "ERROR");
            tracing::warn!("proof: ticket names no device id");
            drop(_slot);
            return reply(ws_tx, &unavailable(), state.timeouts.write).await;
        }
        Ok(None) => {
            let current = tracing::Span::current();
            current.record("proof.outcome", "challenge_invalid");
            current.record("error.type", "challenge_invalid");
            tracing::info!("proof: ticket unknown, used or expired");
            let answer = error_body(
                "challenge_invalid",
                "Unknown, used or expired ticket; start the proof again.",
            );
            drop(_slot);
            return reply(ws_tx, &answer, state.timeouts.write).await;
        }
        Err(ConvexError::Busy) => {
            let current = tracing::Span::current();
            current.record("proof.outcome", "convex_busy");
            current.record("error.type", "too_many_proofs");
            tracing::info!("proof: ticket: Convex is at its proof cap");
            let answer = error_body(
                "too_many_proofs",
                "The server is proving many accounts right now; try again in a minute.",
            );
            drop(_slot);
            return reply(ws_tx, &answer, state.timeouts.write).await;
        }
        Err(ConvexError::Unavailable(error)) => {
            let current = tracing::Span::current();
            current.record("proof.outcome", "convex_unavailable");
            current.record("error.type", "server_unavailable");
            current.record("otel.status_code", "ERROR");
            tracing::warn!("proof: ticket: Convex unreachable: {error}");
            drop(_slot);
            return reply(ws_tx, &unavailable(), state.timeouts.write).await;
        }
    };
    let content = Content {
        host: state.proof.host.clone(),
        binding: binding(&ticket, &device),
    };
    let stmt = match content.statement() {
        Ok(stmt) => stmt,
        Err(error) => {
            let current = tracing::Span::current();
            current.record("proof.outcome", "statement_error");
            current.record("error.type", "statement_error");
            current.record("otel.status_code", "ERROR");
            tracing::warn!("proof: statement: {error}");
            drop(_slot);
            return reply(ws_tx, &unavailable(), state.timeouts.write).await;
        }
    };
    let started = Instant::now();
    let dial = connect(state.proof.addr.clone(), state.timeouts.dial);
    let verdict = match tokio::time::timeout(
        state.timeouts.total,
        run(&state, &mut ws_tx, ws_rx, &stmt, dial),
    )
    .await
    {
        Ok(verdict) => verdict,
        Err(_) => failed(
            started.elapsed().as_millis() as u64,
            "proof timed out".into(),
        ),
    };
    // Release the concurrency slot before posting the verdict to Convex or replying to the phone.
    drop(_slot);
    match &verdict {
        Verdict::Proved(_) => {
            tracing::Span::current().record("proof.outcome", "proved");
        }
        Verdict::Failed(_) => {
            let current = tracing::Span::current();
            current.record("proof.outcome", "failed");
            current.record("error.type", "proof_failed");
            current.record("otel.status_code", "ERROR");
        }
    }
    let answer = phase("record", record(&state, &ticket, verdict)).await;
    reply(ws_tx, &answer, state.timeouts.write).await;
}

/// VTOP's TCP connection, for the TLS relay.
async fn connect(addr: String, timeout: Duration) -> io::Result<TcpStream> {
    let (host, port) = split_host_port(&addr);
    let span_name = format!("tcp.connect {host}");
    let span = tracing::info_span!(
        "tcp.connect",
        otel.name = %span_name,
        otel.kind = "client",
        peer.service = "vtop",
        network.transport = "tcp",
        server.address = %host,
        server.port = port.map(i64::from),
        error.type = tracing::field::Empty,
        otel.status_code = tracing::field::Empty,
    );
    phase(
        "connect",
        async {
            let result: io::Result<TcpStream> = async {
                let stream = tokio::time::timeout(timeout, TcpStream::connect(&addr))
                    .await
                    .map_err(|_| {
                        io::Error::new(io::ErrorKind::TimedOut, "VTOP did not answer")
                    })??;
                stream.set_nodelay(true)?;
                Ok(stream)
            }
            .await;
            if let Err(error) = &result {
                let current = tracing::Span::current();
                let kind = if error.kind() == io::ErrorKind::TimedOut {
                    "timeout"
                } else {
                    "connect"
                };
                current.record("error.type", kind);
                current.record("otel.status_code", "ERROR");
            }
            result
        }
        .instrument(span),
    )
    .await
}

fn split_host_port(addr: &str) -> (&str, Option<u16>) {
    if let Some((host, port)) = addr.rsplit_once(':')
        && let Ok(port) = port.parse::<u16>()
    {
        return (host.trim_matches(['[', ']']), Some(port));
    }
    (addr, None)
}

/// How a proof ended: the regno it proved, or why not.
enum Verdict {
    Proved(String),
    Failed(String),
}

/// Posts `verdict` to Convex; the phone's last message.
async fn record(state: &AppState, ticket: &str, verdict: Verdict) -> Value {
    let (done, answer) = match verdict {
        Verdict::Proved(regno) => (
            ProofDone {
                ticket: ticket.into(),
                regno: Some(regno.clone()),
                code: None,
            },
            json!({ "ok": true, "registrationNumber": regno }),
        ),
        Verdict::Failed(reason) => (
            ProofDone {
                ticket: ticket.into(),
                regno: None,
                code: Some("proof_failed".into()),
            },
            error_body(
                "proof_failed",
                &format!("VTOP's page did not prove who you are: {reason}"),
            ),
        ),
    };
    match state.convex.proof_done(&done).await {
        Ok(()) => answer,
        Err(error) => {
            let current = tracing::Span::current();
            current.record("error.type", "record_failed");
            current.record("otel.status_code", "ERROR");
            tracing::warn!("proof: verdict not recorded: {error:?}");
            unavailable()
        }
    }
}

fn error_body(code: &str, error: &str) -> Value {
    json!({ "code": code, "error": error })
}

fn unavailable() -> Value {
    error_body(
        "server_unavailable",
        "The server cannot check proofs right now; try again.",
    )
}

/// Sends `answer` as the socket's last message, then closes it, bounding both operations.
async fn reply(mut ws_tx: SplitSink<WebSocket, Message>, answer: &Value, timeout: Duration) {
    #[expect(
        clippy::let_underscore_must_use,
        reason = "the phone may have gone or stalled; Convex has the verdict either way"
    )]
    let _ = tokio::time::timeout(
        timeout,
        ws_tx.send(Message::Text(answer.to_string().into())),
    )
    .await;
    #[expect(
        clippy::let_underscore_must_use,
        reason = "the answer went, or nobody is there"
    )]
    let _ = tokio::time::timeout(timeout, ws_tx.close()).await;
}

/// Proofs one address may start a minute. Generous: students on the campus network share one.
pub const PER_ADDRESS: u32 = 20;
/// Hard upper bound on distinct tracked addresses in [`ProofGate`].
pub const MAX_GATE_ENTRIES: usize = 10_000;
/// Maximum accepted length of a parsed client address string.
const MAX_ADDR_LEN: usize = 64;
/// Minimum interval between O(N) expiry sweeps when [`ProofGate`] is at capacity.
const PRUNE_INTERVAL: Duration = Duration::from_secs(1);

#[derive(Default)]
struct GateState {
    seen: HashMap<String, (Instant, u32)>,
    last_prune: Option<Instant>,
}

/// Proofs started per client address in the current minute, bounded to [`MAX_GATE_ENTRIES`].
#[derive(Default)]
pub struct ProofGate(Mutex<GateState>);

impl ProofGate {
    /// Counts a proof from `address` at `now`; false past [`PER_ADDRESS`] in its minute, or
    /// fail-closed when the table is at [`MAX_GATE_ENTRIES`] after pruning.
    pub fn allow(&self, address: String, now: Instant) -> bool {
        const MINUTE: Duration = Duration::from_secs(60);
        let key = canonical_gate_key(&address);
        let mut state = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((since, count)) = state.seen.get_mut(&key) {
            if now.duration_since(*since) >= MINUTE {
                (*since, *count) = (now, 0);
            }
            *count = count.saturating_add(1);
            return *count <= PER_ADDRESS;
        }
        if state.seen.len() >= MAX_GATE_ENTRIES {
            let should_prune = state
                .last_prune
                .is_none_or(|prev| now.duration_since(prev) >= PRUNE_INTERVAL);
            if should_prune {
                state
                    .seen
                    .retain(|_, (since, _)| now.duration_since(*since) < MINUTE);
                state.last_prune = Some(now);
            }
            if state.seen.len() >= MAX_GATE_ENTRIES {
                return false;
            }
        }
        state.seen.insert(key, (now, 1));
        true
    }
}

/// Normalizes an IP address for rate limiting: IPv4 verbatim, IPv4-mapped IPv6 unwrapped to IPv4,
/// and native IPv6 masked to `/64` so one host cannot evade rate limits across its subnet.
fn normalize_ip(ip: IpAddr) -> String {
    match ip {
        IpAddr::V4(v4) => v4.to_string(),
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                v4.to_string()
            } else {
                let s = v6.segments();
                Ipv6Addr::new(s[0], s[1], s[2], s[3], 0, 0, 0, 0).to_string()
            }
        }
    }
}

/// Parses and normalizes an IP or `ip:port` string up to [`MAX_ADDR_LEN`] bytes.
fn normalize_address(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_ADDR_LEN {
        return None;
    }
    let unbracketed = trimmed
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(trimmed);
    if let Ok(ip) = unbracketed.parse::<IpAddr>() {
        return Some(normalize_ip(ip));
    }
    if let Ok(sa) = trimmed.parse::<SocketAddr>() {
        return Some(normalize_ip(sa.ip()));
    }
    None
}

fn canonical_gate_key(address: &str) -> String {
    if let Some(norm) = normalize_address(address) {
        return norm;
    }
    if address == "direct" {
        return "direct".to_owned();
    }
    "invalid".to_owned()
}

/// The phone's address: when `hops == 0`, ignores `X-Forwarded-For` and uses the actual peer IP.
/// When `hops > 0`, takes the `X-Forwarded-For` entry `hops` from the end, written by the first
/// proxy we run (`Config::proxy_hops`); earlier ones came from the phone and can say anything.
/// Invalid or absent headers fall back to the peer IP (or `"direct"` when no peer is attached).
pub(crate) fn client_address(headers: &HeaderMap, hops: usize, peer: Option<SocketAddr>) -> String {
    let fallback = || {
        peer.map(|sa| normalize_ip(sa.ip()))
            .unwrap_or_else(|| "direct".to_owned())
    };
    if hops == 0 {
        return fallback();
    }
    let entries: Vec<&str> = headers
        .get_all("x-forwarded-for")
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect();
    let at = entries.len().saturating_sub(hops);
    entries
        .get(at)
        .and_then(|entry| normalize_address(entry))
        .unwrap_or_else(fallback)
}

enum RelayEvent {
    Done(Result<String, String>),
    VtopEof,
    VtopBytes(Vec<u8>),
    ClientBytes(Vec<u8>),
    Ignore,
}

/// Relays raw TLS 1.2 bytes between the phone and VTOP while recording both directions, waits for
/// the phone's scalar reveal after VTOP logout, and verifies the transcript in <1 ms.
async fn run<D>(
    state: &AppState,
    ws_tx: &mut SplitSink<WebSocket, Message>,
    mut ws_rx: SplitStream<WebSocket>,
    stmt: &Statement,
    dial: D,
) -> Verdict
where
    D: Future<Output = io::Result<TcpStream>>,
{
    let started = Instant::now();
    let stream = match dial.await {
        Ok(stream) => stream,
        Err(error) => {
            let ms = started.elapsed().as_millis() as u64;
            return failed(ms, format!("could not reach VTOP: {error}"));
        }
    };
    let (mut tcp_rx, tcp_tx) = stream.into_split();
    let mut tcp_tx = Some(tcp_tx);
    let mut transcript_c2s = Vec::new();
    let mut transcript_s2c = Vec::new();
    let mut in_messages = 0u64;
    let mut out_frames = 0u64;
    let mut buf = [0u8; 8192];
    let mut vtop_eof = false;

    let timeouts = state.timeouts;
    let total = tokio::time::sleep(timeouts.total);
    let relay = tokio::time::sleep(timeouts.relay);
    let idle = tokio::time::sleep(timeouts.idle);
    tokio::pin!(total);
    tokio::pin!(relay);
    tokio::pin!(idle);

    let reveal_text: Result<String, String> = loop {
        // Keep all writes outside `tokio::select!` so no write future is ever cancelled mid-flight.
        let event = tokio::select! {
            () = &mut total => RelayEvent::Done(Err("proof timed out".into())),
            () = &mut relay, if !vtop_eof => RelayEvent::Done(Err("VTOP relay timed out".into())),
            () = &mut idle => RelayEvent::Done(Err("timed out waiting for prover".into())),
            read = tcp_rx.read(&mut buf), if !vtop_eof => {
                match read {
                    Ok(0) => RelayEvent::VtopEof,
                    Ok(n) => {
                        match buf.get(..n) {
                            Some(chunk) => RelayEvent::VtopBytes(chunk.to_vec()),
                            None => RelayEvent::Done(Err("VTOP read slice out of bounds".into())),
                        }
                    }
                    Err(error) => {
                        if transcript_s2c.is_empty() {
                            RelayEvent::Done(Err(format!("VTOP relay read failed: {error}")))
                        } else {
                            // VTOP occasionally resets TCP right after sending close_notify.
                            RelayEvent::VtopEof
                        }
                    }
                }
            }
            frame = ws_rx.next() => {
                match frame {
                    Some(Ok(Message::Binary(bytes))) => {
                        if bytes.is_empty() {
                            RelayEvent::Ignore
                        } else {
                            RelayEvent::ClientBytes(bytes.to_vec())
                        }
                    }
                    Some(Ok(Message::Text(text))) => RelayEvent::Done(Ok(text.to_string())),
                    Some(Ok(Message::Ping(_) | Message::Pong(_))) => RelayEvent::Ignore,
                    Some(Ok(Message::Close(_))) | None => {
                        RelayEvent::Done(Err("prover closed connection before scalar reveal".into()))
                    }
                    Some(Err(error)) => {
                        RelayEvent::Done(Err(format!("websocket error: {error}")))
                    }
                }
            }
        };

        match event {
            RelayEvent::Done(result) => break result,
            RelayEvent::Ignore => {}
            RelayEvent::VtopEof => {
                vtop_eof = true;
                idle.as_mut()
                    .reset(tokio::time::Instant::now() + timeouts.idle);
            }
            RelayEvent::VtopBytes(chunk) => {
                idle.as_mut()
                    .reset(tokio::time::Instant::now() + timeouts.idle);
                if transcript_s2c.len().saturating_add(chunk.len()) > MAX_SERVER_BYTES {
                    break Err(format!(
                        "server transcript exceeded {MAX_SERVER_BYTES} bytes"
                    ));
                }
                transcript_s2c.extend_from_slice(&chunk);
                out_frames += 1;
                match tokio::time::timeout(
                    timeouts.write,
                    ws_tx.send(Message::Binary(chunk.into())),
                )
                .await
                {
                    Ok(Ok(())) => {}
                    Ok(Err(_)) => break Err("prover disconnected during relay".into()),
                    Err(_) => break Err("timed out writing to prover".into()),
                }
            }
            RelayEvent::ClientBytes(bytes) => {
                idle.as_mut()
                    .reset(tokio::time::Instant::now() + timeouts.idle);
                if transcript_c2s.len().saturating_add(bytes.len()) > MAX_CLIENT_BYTES {
                    break Err(format!(
                        "client transcript exceeded {MAX_CLIENT_BYTES} bytes"
                    ));
                }
                transcript_c2s.extend_from_slice(&bytes);
                in_messages += 1;
                if let Some(tx) = tcp_tx.as_mut() {
                    match tokio::time::timeout(timeouts.write, tx.write_all(&bytes)).await {
                        Ok(Ok(())) => {}
                        Ok(Err(_)) => {
                            // VTOP may have already closed after sending close_notify while the
                            // phone's own close_notify was in flight.
                            tcp_tx = None;
                        }
                        Err(_) => {
                            break Err("timed out writing to VTOP".into());
                        }
                    }
                }
            }
        }
    };
    drop(tcp_tx);
    drop(tcp_rx);

    let in_bytes = transcript_c2s.len() as u64;
    let out_bytes = transcript_s2c.len() as u64;
    let verify_started = Instant::now();
    let verify_span = tracing::info_span!(
        "tls12.verify",
        in_bytes,
        out_bytes,
        error.type = tracing::field::Empty,
        otel.status_code = tracing::field::Empty,
    );
    let verified = verify_span.in_scope(|| {
        let result = reveal_text.and_then(|text| {
            let msg = RevealMessage::from_json(&text).map_err(|e| e.to_string())?;
            let scalar = msg.scalar().map_err(|e| e.to_string())?;
            tls12::verify_with_anchors(
                &transcript_c2s,
                &transcript_s2c,
                &scalar,
                stmt,
                &state.proof.anchors,
                UnixTime::now(),
            )
            .map_err(|e| e.to_string())
        });
        if result.is_err() {
            let current = tracing::Span::current();
            current.record("error.type", "verify_failed");
            current.record("otel.status_code", "ERROR");
        }
        result
    });
    let verify_us = verify_started.elapsed().as_micros() as u64;
    let ms = started.elapsed().as_millis() as u64;
    tracing::info!(
        ms,
        verify_us,
        in_messages,
        in_bytes,
        out_frames,
        out_bytes,
        "proof: session over"
    );
    match verified.map(|proven| proven.page.get("regno").cloned()) {
        Ok(Some(regno)) => {
            let regno = account_id(&regno);
            tracing::info!(verify_us, "proof: verified in {ms} ms");
            Verdict::Proved(regno)
        }
        Ok(None) => failed(ms, "no registration number in the proof".into()),
        Err(reason) => failed(ms, reason),
    }
}

fn failed(ms: u64, mut reason: String) -> Verdict {
    // The reason names a step and a status line, never the session or scalar.
    reason.truncate(reason.floor_char_boundary(MAX_REASON));
    tracing::info!("proof: none after {ms} ms: {reason}");
    Verdict::Failed(reason)
}
