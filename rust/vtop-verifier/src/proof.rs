//! `GET /proof?ticket=`: the phone's Burn-After-Proving TLS 1.2 proof of its regno (`vtop-proof`),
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
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use axum::Json;
use axum::extract::rejection::QueryRejection;
use axum::extract::ws::rejection::WebSocketUpgradeRejection;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use futures::stream::{SplitSink, SplitStream};
use futures::{SinkExt, StreamExt};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio_util::task::AbortOnDropHandle;
use tracing::Instrument;
use vmate_shared::account::account_id;
use vtop_proof::content::{Content, VTOP_HOST, binding};
use vtop_proof::protocol::{MAX_CLIENT_BYTES, MAX_SERVER_BYTES, RevealMessage};
use vtop_proof::statement::Statement;
use vtop_proof::{TrustAnchor, UnixTime, tls12};

use crate::AppState;
use crate::convex::{ConvexError, ProofDone};
use crate::queue::NoSlot;

pub const PROOF_PUBLIC: &str = "/proof";
/// The reason in a failed verdict, at most this long.
const MAX_REASON: usize = 200;
/// Longest wait for VTOP to accept the TCP connection.
const DIAL_TIMEOUT: Duration = Duration::from_secs(10);
/// Longest time the TLS relay with VTOP may stay open before VTOP closes.
const RELAY_TIMEOUT: Duration = Duration::from_secs(25);
/// Longest silence from the phone (also covers the phone's direct VTOP logout round-trip).
const IDLE_TIMEOUT: Duration = Duration::from_secs(30);
/// Hard cap on the entire relay + wait-for-reveal phase so a trickle peer cannot hold a slot.
const TOTAL_TIMEOUT: Duration = Duration::from_secs(60);
/// Largest WebSocket message the verifier takes.
const MAX_MESSAGE: usize = 256 << 10;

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

/// Tickets are Convex's random ids; this only keeps junk out of the binding and the log.
fn ticket_ok(s: &str) -> bool {
    (16..=128).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn refuse(status: StatusCode, code: &str, error: &str) -> Response {
    (status, Json(error_body(code, error))).into_response()
}

const BUSY: &str = "Too many proofs at once; try again shortly.";

async fn phase<T>(name: &'static str, work: impl Future<Output = T>) -> T {
    let started = Instant::now();
    let out = work.instrument(tracing::info_span!("phase", name)).await;
    let ms = started.elapsed().as_millis() as u64;
    tracing::info!(phase = name, ms, "proof: {name} took {ms} ms");
    out
}

/// `GET /proof?ticket=`: the phone's proof, with the ticket from `auth:proveStart`.
pub async fn public(
    State(state): State<Arc<AppState>>,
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
    if !state
        .gate
        .allow(client_address(&headers, state.proxy_hops), Instant::now())
    {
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
    // The proof's own span: the socket runs after the response. The proof names the regno.
    let span = tracing::info_span!("proof", regno = tracing::field::Empty);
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
        Err(NoSlot::Gone) => return,
        Err(NoSlot::Full | NoSlot::TimedOut) => {
            return reply(ws_tx, &error_body("proof_busy", BUSY)).await;
        }
    };
    // VTOP's TCP connection opens beside Convex's ticket lookup.
    let dial = AbortOnDropHandle::new(tokio::spawn(
        connect(state.proof.addr.clone()).in_current_span(),
    ));
    let device = match phase("ticket", state.convex.proof_ticket(&ticket)).await {
        Ok(Some(device)) if hex32(&device) => device,
        Ok(Some(_)) => {
            tracing::warn!("proof: ticket names no device id");
            return reply(ws_tx, &unavailable()).await;
        }
        Ok(None) => {
            tracing::info!("proof: ticket unknown, used or expired");
            let answer = error_body(
                "challenge_invalid",
                "Unknown, used or expired ticket; start the proof again.",
            );
            return reply(ws_tx, &answer).await;
        }
        Err(ConvexError::Busy) => {
            tracing::info!("proof: ticket: Convex is at its proof cap");
            let answer = error_body(
                "too_many_proofs",
                "The server is proving many accounts right now; try again in a minute.",
            );
            return reply(ws_tx, &answer).await;
        }
        Err(ConvexError::Unavailable(error)) => {
            tracing::warn!("proof: ticket: Convex unreachable: {error}");
            return reply(ws_tx, &unavailable()).await;
        }
    };
    let content = Content {
        host: state.proof.host.clone(),
        binding: binding(&ticket, &device),
    };
    let stmt = match content.statement() {
        Ok(stmt) => stmt,
        Err(error) => {
            tracing::warn!("proof: statement: {error}");
            return reply(ws_tx, &unavailable()).await;
        }
    };
    let dial = async { dial.await.map_err(io::Error::other)? };
    let (verdict, ws_tx) = run(&state, ws_tx, ws_rx, &stmt, dial).await;
    let answer = phase("record", record(&state, &ticket, verdict)).await;
    reply(ws_tx, &answer).await;
}

/// VTOP's TCP connection, for the TLS relay.
async fn connect(addr: String) -> io::Result<TcpStream> {
    phase("connect", async {
        let stream = tokio::time::timeout(DIAL_TIMEOUT, TcpStream::connect(&addr))
            .await
            .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "VTOP did not answer"))??;
        stream.set_nodelay(true)?;
        Ok(stream)
    })
    .await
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

/// Sends `answer` as the socket's last message, then closes it.
async fn reply(mut ws_tx: SplitSink<WebSocket, Message>, answer: &Value) {
    #[expect(
        clippy::let_underscore_must_use,
        reason = "the phone may have gone; Convex has the verdict either way"
    )]
    let _ = ws_tx.send(Message::Text(answer.to_string().into())).await;
    #[expect(
        clippy::let_underscore_must_use,
        reason = "the answer went, or nobody is there"
    )]
    let _ = ws_tx.close().await;
}

/// Proofs one address may start a minute. Generous: students on the campus network share one.
pub const PER_ADDRESS: u32 = 20;

/// Proofs started per client address in the current minute.
#[derive(Default)]
pub struct ProofGate(Mutex<HashMap<String, (Instant, u32)>>);

impl ProofGate {
    /// Counts a proof from `address` at `now`; false past [`PER_ADDRESS`] in its minute.
    pub fn allow(&self, address: String, now: Instant) -> bool {
        const MINUTE: Duration = Duration::from_secs(60);
        let mut seen = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if seen.len() > 10_000 {
            seen.retain(|_, (since, _)| now.duration_since(*since) < MINUTE);
        }
        let (since, count) = seen.entry(address).or_insert((now, 0));
        if now.duration_since(*since) >= MINUTE {
            (*since, *count) = (now, 0);
        }
        *count += 1;
        *count <= PER_ADDRESS
    }
}

/// The phone's address: the `X-Forwarded-For` entry `hops` from the end, written by the first
/// proxy we run (`Config::proxy_hops`); earlier ones came from the phone and can say anything.
/// Fewer entries: the first there is.
pub(crate) fn client_address(headers: &HeaderMap, hops: usize) -> String {
    let entries: Vec<&str> = headers
        .get_all("x-forwarded-for")
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect();
    let at = entries.len().saturating_sub(hops);
    entries.get(at).copied().unwrap_or("direct").to_owned()
}

/// Relays raw TLS 1.2 bytes between the phone and VTOP while recording both directions, waits for
/// the phone's scalar reveal after VTOP logout, and verifies the transcript in <1 ms.
async fn run<D>(
    state: &AppState,
    mut ws_tx: SplitSink<WebSocket, Message>,
    mut ws_rx: SplitStream<WebSocket>,
    stmt: &Statement,
    dial: D,
) -> (Verdict, SplitSink<WebSocket, Message>)
where
    D: Future<Output = io::Result<TcpStream>>,
{
    let started = Instant::now();
    let stream = match dial.await {
        Ok(stream) => stream,
        Err(error) => {
            let ms = started.elapsed().as_millis() as u64;
            return (failed(ms, format!("could not reach VTOP: {error}")), ws_tx);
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

    let relay_deadline = tokio::time::Instant::now() + RELAY_TIMEOUT;
    let total_deadline = tokio::time::Instant::now() + TOTAL_TIMEOUT;
    let idle = tokio::time::sleep(IDLE_TIMEOUT);
    tokio::pin!(idle);

    let reveal_text: Result<String, String> = loop {
        tokio::select! {
            () = tokio::time::sleep_until(total_deadline) => {
                break Err("proof timed out".into());
            }
            () = tokio::time::sleep_until(relay_deadline), if !vtop_eof => {
                break Err("VTOP relay timed out".into());
            }
            () = &mut idle => {
                break Err("timed out waiting for prover".into());
            }
            read = tcp_rx.read(&mut buf), if !vtop_eof => {
                match read {
                    Ok(0) => {
                        vtop_eof = true;
                        idle.as_mut().reset(tokio::time::Instant::now() + IDLE_TIMEOUT);
                    }
                    Ok(n) => {
                        idle.as_mut().reset(tokio::time::Instant::now() + IDLE_TIMEOUT);
                        if transcript_s2c.len().saturating_add(n) > MAX_SERVER_BYTES {
                            break Err(format!(
                                "server transcript exceeded {MAX_SERVER_BYTES} bytes"
                            ));
                        }
                        let chunk = &buf[..n];
                        transcript_s2c.extend_from_slice(chunk);
                        out_frames += 1;
                        if ws_tx.send(Message::Binary(chunk.to_vec().into())).await.is_err() {
                            break Err("prover disconnected during relay".into());
                        }
                    }
                    Err(error) => {
                        if transcript_s2c.is_empty() {
                            break Err(format!("VTOP relay read failed: {error}"));
                        }
                        // VTOP occasionally resets TCP right after sending close_notify.
                        vtop_eof = true;
                    }
                }
            }
            frame = ws_rx.next() => {
                match frame {
                    Some(Ok(Message::Binary(bytes))) => {
                        idle.as_mut().reset(tokio::time::Instant::now() + IDLE_TIMEOUT);
                        if bytes.is_empty() {
                            continue;
                        }
                        if transcript_c2s.len().saturating_add(bytes.len()) > MAX_CLIENT_BYTES {
                            break Err(format!(
                                "client transcript exceeded {MAX_CLIENT_BYTES} bytes"
                            ));
                        }
                        transcript_c2s.extend_from_slice(&bytes);
                        in_messages += 1;
                        if let Some(tx) = tcp_tx.as_mut()
                            && tx.write_all(&bytes).await.is_err()
                        {
                            // VTOP may have already closed after sending close_notify while the
                            // phone's own close_notify was in flight.
                            tcp_tx = None;
                        }
                    }
                    Some(Ok(Message::Text(text))) => {
                        break Ok(text.to_string());
                    }
                    Some(Ok(Message::Ping(_) | Message::Pong(_))) => {}
                    Some(Ok(Message::Close(_))) | None => {
                        break Err("prover closed connection before scalar reveal".into());
                    }
                    Some(Err(error)) => {
                        break Err(format!("websocket error: {error}"));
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
    let verified = reveal_text.and_then(|text| {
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
    let verdict = match verified.map(|proven| proven.page.get("regno").cloned()) {
        Ok(Some(regno)) => {
            let regno = account_id(&regno);
            tracing::Span::current().record("regno", tracing::field::display(&regno));
            tracing::info!(verify_us, "proof: verified in {ms} ms");
            Verdict::Proved(regno)
        }
        Ok(None) => failed(ms, "no registration number in the proof".into()),
        Err(reason) => failed(ms, reason),
    };
    (verdict, ws_tx)
}

fn failed(ms: u64, mut reason: String) -> Verdict {
    // The reason names a step and a status line, never the session or scalar.
    reason.truncate(reason.floor_char_boundary(MAX_REASON));
    tracing::info!("proof: none after {ms} ms: {reason}");
    Verdict::Failed(reason)
}
