//! The proof route end to end: a real Burn-After-Proving prover (`vtop-proof`) over a WebSocket
//! to the verifier, which relays raw TLS 1.2 bytes to a fake VTOP (`vtop-proof::fake`), verifies
//! the revealed scalar in <1 ms, and posts the verdict to Convex; plus the slot queue on tokio's
//! paused clock.

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use axum::http::HeaderMap;
use futures::{SinkExt, StreamExt, channel::mpsc};
use serde_json::Value;
use tokio::sync::OwnedSemaphorePermit;
use tokio_tungstenite::tungstenite::{self, Message as WsMessage};
use vtop_proof::content::binding;
use vtop_proof::fake::{self, ME, Page, SID};
use vtop_proof::protocol::{MAX_CLIENT_BYTES, RevealMessage};
use vtop_proof::prover::{CapturedProof, RelayTransport, fetch_over_relay};
use vtop_proof::{ProofError, ProofResult, tls12};

use crate::AppState;
use crate::convex::{ConvexError, ConvexLink, HttpConvex, PROOF_DONE, PROOF_TICKET, ProofDone};
use crate::proof::{
    MAX_GATE_ENTRIES, PER_ADDRESS, ProofGate, ProofTarget, ProofTimeouts, client_address,
};
use crate::queue::{NoSlot, Queue};

const DEVICE: &str = "0123456789abcdef0123456789abcdef";
const TICKET: &str = "aabbccddeeff00112233445566778899";
const TOKEN: &str = "verifier-token-verifier-token-verifier";

/// Convex's proof routes: [`TICKET`] belongs to [`DEVICE`] once; verdicts are kept.
#[derive(Default)]
struct FakeConvex {
    spent: Mutex<Vec<String>>,
    done: Mutex<Vec<ProofDone>>,
    /// Convex can't be reached.
    down: bool,
    /// Convex is at its proof cap.
    busy: bool,
}

#[async_trait]
impl ConvexLink for FakeConvex {
    async fn proof_ticket(&self, ticket: &str) -> Result<Option<String>, ConvexError> {
        if self.down {
            return Err(ConvexError::Unavailable("down".into()));
        }
        if self.busy {
            return Err(ConvexError::Busy);
        }
        let mut spent = self.spent.lock().unwrap();
        if ticket != TICKET || spent.iter().any(|t| t == ticket) {
            return Ok(None);
        }
        spent.push(ticket.into());
        Ok(Some(DEVICE.into()))
    }
    async fn proof_done(&self, done: &ProofDone) -> Result<(), ConvexError> {
        self.done.lock().unwrap().push(done.clone());
        Ok(())
    }
}

/// The verifier on a local port, holding proofs to a fake VTOP, with `queue`'s slots.
async fn verifier(convex: Arc<FakeConvex>, queue: Queue) -> (SocketAddr, Arc<AppState>) {
    let vtop = fake::serve(Page::Honest).await;
    verifier_with(convex, queue, vtop.to_string(), ProofTimeouts::default()).await
}

async fn verifier_with(
    convex: Arc<FakeConvex>,
    queue: Queue,
    vtop_addr: String,
    timeouts: ProofTimeouts,
) -> (SocketAddr, Arc<AppState>) {
    let state = Arc::new(AppState {
        convex,
        proof: ProofTarget {
            host: fake::HOST.into(),
            addr: vtop_addr,
            anchors: tls12::anchors_from_certs(&fake::roots()).unwrap(),
        },
        queue,
        gate: ProofGate::default(),
        proxy_hops: 1,
        timeouts,
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let app = crate::router(state.clone());
    tokio::spawn(async move {
        axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .unwrap()
    });
    (addr, state)
}

fn queue() -> Queue {
    Queue::new(4, 64, Duration::from_secs(60))
}

type Ws =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

async fn open(addr: SocketAddr, query: &str) -> Result<Ws, tungstenite::Error> {
    tokio_tungstenite::connect_async(format!("ws://{addr}/proof/v2?{query}"))
        .await
        .map(|(ws, _)| ws)
}

fn status(result: Result<Ws, tungstenite::Error>) -> u16 {
    match result {
        Err(tungstenite::Error::Http(response)) => response.status().as_u16(),
        other => panic!("expected a refusal, got {:?}", other.map(|_| ())),
    }
}

struct WsRelay {
    ws: Ws,
    early_text: Option<String>,
}

impl RelayTransport for WsRelay {
    async fn send_bytes(&mut self, bytes: &[u8]) -> ProofResult<()> {
        self.ws
            .send(WsMessage::Binary(bytes.to_vec().into()))
            .await
            .map_err(|e| ProofError::Transport(e.to_string()))
    }

    async fn recv_bytes(&mut self) -> ProofResult<Option<Vec<u8>>> {
        while let Some(msg) = self.ws.next().await {
            match msg.map_err(|e| ProofError::Transport(e.to_string()))? {
                WsMessage::Binary(bytes) => return Ok(Some(bytes.to_vec())),
                WsMessage::Text(text) => {
                    self.early_text = Some(text.to_string());
                    return Ok(None);
                }
                WsMessage::Ping(_) | WsMessage::Pong(_) => {}
                WsMessage::Close(_) => return Ok(None),
                WsMessage::Frame(_) => {}
            }
        }
        Ok(None)
    }
}

/// Runs Step 1 (relay fetch) + Step 3 (scalar reveal) over `ws` for `device` under `challenge`.
async fn prove_under(ws: Ws, challenge: &str, device: &str) -> (ProofResult<CapturedProof>, Value) {
    let mut relay = WsRelay {
        ws,
        early_text: None,
    };
    let stmt = fake::statement(binding(challenge, device));
    let fetched = fetch_over_relay(&mut relay, &stmt, SID, &fake::roots()).await;
    let verdict = match &fetched {
        Ok(captured) => {
            let reveal = RevealMessage::from_scalar(&captured.scalar)
                .to_json()
                .unwrap();
            relay.ws.send(WsMessage::Text(reveal.into())).await.unwrap();
            last_text(relay.ws).await
        }
        Err(_) => {
            if let Some(text) = relay.early_text {
                serde_json::from_str(&text).unwrap()
            } else {
                last_text(relay.ws).await
            }
        }
    };
    (fetched, verdict)
}

/// The verifier's one text message on a socket that carries no proof.
async fn last_text(mut ws: Ws) -> Value {
    while let Some(message) = ws.next().await {
        if let WsMessage::Text(text) = message.unwrap() {
            return serde_json::from_str(&text).unwrap();
        }
    }
    panic!("no answer");
}

/// Takes `n` of `queue`'s slots, as running proofs would.
async fn hold(queue: &Queue, n: usize) -> Vec<OwnedSemaphorePermit> {
    let (mut sink, _) = mpsc::unbounded::<()>();
    let mut held = Vec::new();
    for _ in 0..n {
        held.push(queue.enter(&mut sink, || ()).await.unwrap());
    }
    held
}

#[tokio::test(flavor = "multi_thread")]
async fn a_phone_proves_with_its_ticket_and_convex_gets_the_verdict() {
    let convex = Arc::new(FakeConvex::default());
    let (addr, state) = verifier(convex.clone(), queue()).await;
    let ws = open(addr, &format!("ticket={TICKET}")).await.unwrap();
    let (proved, answer) = prove_under(ws, TICKET, DEVICE).await;
    proved.unwrap();
    assert_eq!(
        answer,
        serde_json::json!({ "ok": true, "registrationNumber": ME })
    );
    assert_eq!(
        *convex.done.lock().unwrap(),
        [ProofDone {
            ticket: TICKET.into(),
            regno: Some(ME.into()),
            code: None,
        }]
    );
    assert_eq!(state.queue.free(), 4);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_proof_for_another_device_fails_at_convex_too() {
    let convex = Arc::new(FakeConvex::default());
    let (addr, _) = verifier(convex.clone(), queue()).await;
    let ws = open(addr, &format!("ticket={TICKET}")).await.unwrap();
    let (_, answer) = prove_under(ws, TICKET, "ffffffffffffffffffffffffffffffff").await;
    assert_eq!(answer["code"], "proof_failed");
    let error = answer["error"].as_str().unwrap();
    assert!(error.contains("request"), "{error}");
    let done = convex.done.lock().unwrap();
    assert_eq!(done.len(), 1);
    assert_eq!(done[0].code.as_deref(), Some("proof_failed"));
    assert_eq!(done[0].regno, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn wrong_scalar_reveal_fails_verification() {
    let convex = Arc::new(FakeConvex::default());
    let (addr, state) = verifier(convex.clone(), queue()).await;
    let ws = open(addr, &format!("ticket={TICKET}")).await.unwrap();
    let mut relay = WsRelay {
        ws,
        early_text: None,
    };
    let stmt = fake::statement(binding(TICKET, DEVICE));
    let _captured = fetch_over_relay(&mut relay, &stmt, SID, &fake::roots())
        .await
        .unwrap();
    // Send a forged scalar instead of the captured one.
    let bad_reveal = RevealMessage::from_scalar(&[0x11u8; 32]).to_json().unwrap();
    relay
        .ws
        .send(WsMessage::Text(bad_reveal.into()))
        .await
        .unwrap();
    let answer = last_text(relay.ws).await;
    assert_eq!(answer["code"], "proof_failed");
    assert!(
        answer["error"].as_str().unwrap().contains("scalar"),
        "{answer}"
    );
    let done = convex.done.lock().unwrap();
    assert_eq!(done.len(), 1);
    assert_eq!(done[0].code.as_deref(), Some("proof_failed"));
    assert_eq!(done[0].regno, None);
    assert_eq!(state.queue.free(), 4);
}

#[tokio::test(flavor = "multi_thread")]
async fn tampered_record_after_relay_fails_verification() {
    let convex = Arc::new(FakeConvex::default());
    let (addr, state) = verifier(convex.clone(), queue()).await;
    let ws = open(addr, &format!("ticket={TICKET}")).await.unwrap();
    let mut relay = WsRelay {
        ws,
        early_text: None,
    };
    let stmt = fake::statement(binding(TICKET, DEVICE));
    let captured = fetch_over_relay(&mut relay, &stmt, SID, &fake::roots())
        .await
        .unwrap();
    // Inject a forged trailing TLS application-data record after close_notify.
    let forged = vec![
        0x17, 0x03, 0x03, 0x00, 0x10, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15,
    ];
    relay
        .ws
        .send(WsMessage::Binary(forged.into()))
        .await
        .unwrap();
    let reveal = RevealMessage::from_scalar(&captured.scalar)
        .to_json()
        .unwrap();
    relay.ws.send(WsMessage::Text(reveal.into())).await.unwrap();
    let answer = last_text(relay.ws).await;
    assert_eq!(answer["code"], "proof_failed");
    assert_eq!(convex.done.lock().unwrap().len(), 1);
    assert_eq!(state.queue.free(), 4);
}

#[tokio::test(flavor = "multi_thread")]
async fn aborted_before_reveal_records_failure_and_frees_slot() {
    let convex = Arc::new(FakeConvex::default());
    let (addr, state) = verifier(convex.clone(), queue()).await;
    let ws = open(addr, &format!("ticket={TICKET}")).await.unwrap();
    let mut relay = WsRelay {
        ws,
        early_text: None,
    };
    let stmt = fake::statement(binding(TICKET, DEVICE));
    let _captured = fetch_over_relay(&mut relay, &stmt, SID, &fake::roots())
        .await
        .unwrap();
    // Prover aborts before revealing (e.g. VTOP logout confirmation failed).
    relay.ws.close(None).await.unwrap();
    drop(relay);

    // Wait for the verifier task to post the failed verdict and release the slot.
    let deadline = Instant::now() + Duration::from_secs(5);
    while convex.done.lock().unwrap().is_empty() || state.queue.free() < 4 {
        assert!(Instant::now() < deadline, "verifier did not release slot");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let done = convex.done.lock().unwrap();
    assert_eq!(done.len(), 1);
    assert_eq!(done[0].code.as_deref(), Some("proof_failed"));
    assert_eq!(done[0].regno, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn oversized_client_transcript_is_rejected() {
    let convex = Arc::new(FakeConvex::default());
    let (addr, state) = verifier(convex.clone(), queue()).await;
    let mut ws = open(addr, &format!("ticket={TICKET}")).await.unwrap();
    ws.send(WsMessage::Binary(vec![0xaa; MAX_CLIENT_BYTES + 1].into()))
        .await
        .unwrap();
    let answer = last_text(ws).await;
    assert_eq!(answer["code"], "proof_failed");
    assert!(
        answer["error"].as_str().unwrap().contains("exceeded"),
        "{answer}"
    );
    let done = convex.done.lock().unwrap();
    assert_eq!(done.len(), 1);
    assert_eq!(done[0].code.as_deref(), Some("proof_failed"));
    assert_eq!(state.queue.free(), 4);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_fifth_proof_waits_for_a_slot_and_then_runs() {
    let convex = Arc::new(FakeConvex::default());
    let (addr, state) = verifier(convex.clone(), queue()).await;
    let mut held = hold(&state.queue, 4).await;
    let ws = open(addr, &format!("ticket={TICKET}")).await.unwrap();
    let proof = tokio::spawn(prove_under(ws, TICKET, DEVICE));
    while state.queue.waiting() == 0 {
        tokio::task::yield_now().await;
    }
    // In line, it has not used its ticket up.
    assert!(convex.spent.lock().unwrap().is_empty());
    held.pop();
    let (proved, answer) = proof.await.unwrap();
    proved.unwrap();
    assert_eq!(answer["ok"], true);
    assert_eq!(state.queue.waiting(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_proof_past_the_wait_gets_proof_busy_and_keeps_its_ticket() {
    let convex = Arc::new(FakeConvex::default());
    let (addr, state) = verifier(convex.clone(), Queue::new(1, 64, Duration::ZERO)).await;
    let _held = hold(&state.queue, 1).await;
    let ws = open(addr, &format!("ticket={TICKET}")).await.unwrap();
    assert_eq!(last_text(ws).await["code"], "proof_busy");
    assert!(convex.spent.lock().unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_spent_or_unknown_ticket_is_refused_on_the_socket() {
    let convex = Arc::new(FakeConvex::default());
    convex.spent.lock().unwrap().push(TICKET.into());
    let (addr, _) = verifier(convex.clone(), queue()).await;
    for ticket in [TICKET, "fedcba9876543210fedcba9876543210"] {
        let ws = open(addr, &format!("ticket={ticket}")).await.unwrap();
        assert_eq!(last_text(ws).await["code"], "challenge_invalid");
    }
    assert!(convex.done.lock().unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn convex_down_tells_the_phone_to_try_again() {
    let convex = Arc::new(FakeConvex {
        down: true,
        ..FakeConvex::default()
    });
    let (addr, state) = verifier(convex, queue()).await;
    let ws = open(addr, &format!("ticket={TICKET}")).await.unwrap();
    assert_eq!(last_text(ws).await["code"], "server_unavailable");
    assert_eq!(state.queue.free(), 4);
}

#[tokio::test(flavor = "multi_thread")]
async fn convex_at_its_cap_tells_the_phone_too_many_proofs() {
    let convex = Arc::new(FakeConvex {
        busy: true,
        ..FakeConvex::default()
    });
    let (addr, _) = verifier(convex, queue()).await;
    let ws = open(addr, &format!("ticket={TICKET}")).await.unwrap();
    assert_eq!(last_text(ws).await["code"], "too_many_proofs");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_route_needs_a_good_ticket_and_room_in_line() {
    let convex = Arc::new(FakeConvex::default());
    let (addr, state) = verifier(convex.clone(), Queue::new(1, 0, Duration::from_secs(60))).await;
    for bad in [
        String::new(),
        "ticket=short".into(),
        "ticket=tk_Q2hhbGxlbmdlLXRpY2tldA".into(),
        "ticket=AABBCCDDEEFF00112233445566778899".into(),
        "ticket=has%20a%20space-in-it-here".into(),
        format!("ticket={}", "a".repeat(33)),
    ] {
        assert_eq!(status(open(addr, &bad).await), 400, "{bad}");
    }
    let held = hold(&state.queue, 1).await;
    // No place in line: refused before the upgrade, as before the line.
    assert_eq!(status(open(addr, &format!("ticket={TICKET}")).await), 503);
    drop(held);
    // So the ticket still works.
    assert!(convex.spent.lock().unwrap().is_empty());
}

#[test]
fn an_address_gets_its_proofs_a_minute_and_the_proxys_entry_counts() {
    let gate = ProofGate::default();
    let start = Instant::now();
    for _ in 0..PER_ADDRESS {
        assert!(gate.allow("10.0.0.1".into(), start));
    }
    assert!(!gate.allow("10.0.0.1".into(), start));
    assert!(gate.allow("10.0.0.2".into(), start), "another address");
    assert!(gate.allow("10.0.0.1".into(), start + Duration::from_secs(60)));
    let mut headers = HeaderMap::new();
    headers.insert("x-forwarded-for", "1.2.3.4, 10.0.0.1".parse().unwrap());
    assert_eq!(client_address(&headers, 1, None), "10.0.0.1");
    assert_eq!(client_address(&headers, 2, None), "1.2.3.4");
    assert_eq!(client_address(&headers, 3, None), "1.2.3.4");
    assert_eq!(client_address(&HeaderMap::new(), 1, None), "direct");
}

#[test]
fn proof_gate_caps_burst_masks_ipv6_and_uses_peer_ip_when_hops_is_zero() {
    let gate = ProofGate::default();
    let start = Instant::now();

    // 1. hops == 0 must use the actual peer IP and ignore X-Forwarded-For.
    let mut spoofed = HeaderMap::new();
    spoofed.insert("x-forwarded-for", "9.9.9.9".parse().unwrap());
    let peer_a: SocketAddr = "203.0.113.10:40000".parse().unwrap();
    let peer_b: SocketAddr = "203.0.113.11:40001".parse().unwrap();
    assert_eq!(client_address(&spoofed, 0, Some(peer_a)), "203.0.113.10");
    assert_eq!(client_address(&spoofed, 0, Some(peer_b)), "203.0.113.11");

    // 2. IPv6 addresses in the same /64 share one rate-limit bucket.
    let v6_a = "2001:db8:abcd:1234::1".to_string();
    let v6_b = "2001:db8:abcd:1234:ffff:ffff:ffff:ffff".to_string();
    for _ in 0..PER_ADDRESS {
        assert!(gate.allow(v6_a.clone(), start));
    }
    assert!(
        !gate.allow(v6_b, start),
        "different host in same IPv6 /64 must share rate limit"
    );

    // 3. Overlong or malformed address strings are normalized and bounded.
    let mut garbage_headers = HeaderMap::new();
    garbage_headers.insert("x-forwarded-for", "x".repeat(200).parse().unwrap());
    assert_eq!(
        client_address(&garbage_headers, 1, Some(peer_a)),
        "203.0.113.10"
    );

    // 4. >10k distinct IP burst: fills up to MAX_GATE_ENTRIES, then fails closed without
    //    unbounded growth or O(N) retain thrashing, and recovers after the minute window.
    let burst_gate = ProofGate::default();
    for i in 0..MAX_GATE_ENTRIES {
        let ip = format!("10.{}.{}.{}", (i >> 16) & 0xff, (i >> 8) & 0xff, i & 0xff);
        assert!(burst_gate.allow(ip, start), "entry {i} should fit");
    }
    // 10,001st..10,500th unique IPs in the same second fail closed immediately.
    for i in MAX_GATE_ENTRIES..(MAX_GATE_ENTRIES + 500) {
        let ip = format!("11.{}.{}.{}", (i >> 16) & 0xff, (i >> 8) & 0xff, i & 0xff);
        assert!(
            !burst_gate.allow(ip, start),
            "burst entry {i} must fail closed at capacity"
        );
    }
    // Existing IP already in the table still works up to PER_ADDRESS.
    assert!(burst_gate.allow("10.0.0.0".into(), start));
    // After 61 seconds, stale entries are pruned and new IPs are accepted again.
    assert!(burst_gate.allow("192.0.2.1".into(), start + Duration::from_secs(61)));
}

#[tokio::test(flavor = "multi_thread")]
async fn unknown_ticket_never_dials_vtop() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let vtop_addr = listener.local_addr().unwrap();
    let dials = Arc::new(AtomicUsize::new(0));
    let dials_bg = dials.clone();
    tokio::spawn(async move {
        while let Ok((_sock, _)) = listener.accept().await {
            dials_bg.fetch_add(1, Ordering::SeqCst);
        }
    });

    let convex = Arc::new(FakeConvex::default());
    let (addr, _) = verifier_with(
        convex,
        queue(),
        vtop_addr.to_string(),
        ProofTimeouts::default(),
    )
    .await;
    let ws = open(addr, "ticket=fedcba9876543210fedcba9876543210")
        .await
        .unwrap();
    assert_eq!(last_text(ws).await["code"], "challenge_invalid");
    assert_eq!(
        dials.load(Ordering::SeqCst),
        0,
        "verifier must not dial VTOP before Convex validates the ticket"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn idle_timeout_fires_and_empty_binary_frames_do_not_reset_it() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let vtop_addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let Ok((_sock, _)) = listener.accept().await else {
            return;
        };
        tokio::time::sleep(Duration::from_secs(5)).await;
    });

    let convex = Arc::new(FakeConvex::default());
    let timeouts = ProofTimeouts {
        dial: Duration::from_secs(2),
        relay: Duration::from_secs(5),
        idle: Duration::from_millis(120),
        total: Duration::from_secs(5),
        write: Duration::from_secs(2),
    };
    let (addr, state) =
        verifier_with(convex.clone(), queue(), vtop_addr.to_string(), timeouts).await;
    let mut ws = open(addr, &format!("ticket={TICKET}")).await.unwrap();
    // Spam empty binary frames faster than `idle`: they MUST NOT reset the idle timer.
    for _ in 0..4 {
        if ws.send(WsMessage::Binary(Vec::new().into())).await.is_err() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(45)).await;
    }
    let answer = last_text(ws).await;
    assert_eq!(answer["code"], "proof_failed");
    assert!(
        answer["error"]
            .as_str()
            .unwrap()
            .contains("timed out waiting for prover"),
        "{answer}"
    );
    assert_eq!(state.queue.free(), 4);
}

#[tokio::test(flavor = "multi_thread")]
async fn relay_timeout_fires_when_vtop_never_closes() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let vtop_addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let Ok((_sock, _)) = listener.accept().await else {
            return;
        };
        tokio::time::sleep(Duration::from_secs(5)).await;
    });

    let convex = Arc::new(FakeConvex::default());
    let timeouts = ProofTimeouts {
        dial: Duration::from_secs(2),
        relay: Duration::from_millis(100),
        idle: Duration::from_secs(5),
        total: Duration::from_secs(5),
        write: Duration::from_secs(2),
    };
    let (addr, state) = verifier_with(convex, queue(), vtop_addr.to_string(), timeouts).await;
    let ws = open(addr, &format!("ticket={TICKET}")).await.unwrap();
    let answer = last_text(ws).await;
    assert_eq!(answer["code"], "proof_failed");
    assert!(
        answer["error"]
            .as_str()
            .unwrap()
            .contains("VTOP relay timed out"),
        "{answer}"
    );
    assert_eq!(state.queue.free(), 4);
}

#[tokio::test(flavor = "multi_thread")]
async fn total_timeout_stops_trickle_peer() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let vtop_addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let Ok((mut sock, _)) = listener.accept().await else {
            return;
        };
        use tokio::io::AsyncReadExt;
        let mut buf = [0u8; 64];
        while let Ok(n) = sock.read(&mut buf).await {
            if n == 0 {
                break;
            }
        }
    });

    let convex = Arc::new(FakeConvex::default());
    let timeouts = ProofTimeouts {
        dial: Duration::from_secs(2),
        relay: Duration::from_secs(5),
        idle: Duration::from_millis(120),
        total: Duration::from_millis(180),
        write: Duration::from_secs(2),
    };
    let (addr, state) = verifier_with(convex, queue(), vtop_addr.to_string(), timeouts).await;
    let mut ws = open(addr, &format!("ticket={TICKET}")).await.unwrap();
    // Trickle 1 byte every 50 ms (faster than `idle = 120ms`) until `total = 180ms` fires.
    let trickler = tokio::spawn(async move {
        for _ in 0..8 {
            if ws.send(WsMessage::Binary(vec![0x16].into())).await.is_err() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        ws
    });
    let ws = trickler.await.unwrap();
    let answer = last_text(ws).await;
    assert_eq!(answer["code"], "proof_failed");
    assert!(
        answer["error"]
            .as_str()
            .unwrap()
            .contains("proof timed out"),
        "{answer}"
    );
    assert_eq!(state.queue.free(), 4);
}

#[tokio::test(start_paused = true)]
async fn stalled_queue_ping_writer_times_out_and_frees_queue_place() {
    use std::pin::Pin;
    use std::task::{Context, Poll};

    struct StalledSink;
    impl futures::Sink<()> for StalledSink {
        type Error = ();
        fn poll_ready(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<Result<(), ()>> {
            Poll::Pending
        }
        fn start_send(self: Pin<&mut Self>, _item: ()) -> Result<(), ()> {
            Ok(())
        }
        fn poll_flush(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<Result<(), ()>> {
            Poll::Pending
        }
        fn poll_close(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<Result<(), ()>> {
            Poll::Pending
        }
    }

    let queue = Queue::new(1, 8, Duration::from_secs(60));
    let _held = hold(&queue, 1).await;
    let mut sink = StalledSink;
    let started = tokio::time::Instant::now();
    let outcome = queue.enter(&mut sink, || ()).await.map(|_| ());
    assert_eq!(outcome, Err(NoSlot::Gone));
    // Fires at PING_EVERY (10s) + PING_WRITE_TIMEOUT (5s) = 15s, well before queue_wait (60s).
    assert_eq!(
        started.elapsed(),
        crate::queue::PING_EVERY + crate::queue::PING_WRITE_TIMEOUT
    );
    assert_eq!(queue.waiting(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn hops_zero_rate_limits_by_real_peer_ip_ignoring_spoofed_xff() {
    let vtop = fake::serve(Page::Honest).await;
    let convex = Arc::new(FakeConvex::default());
    let state = Arc::new(AppState {
        convex,
        proof: ProofTarget {
            host: fake::HOST.into(),
            addr: vtop.to_string(),
            anchors: tls12::anchors_from_certs(&fake::roots()).unwrap(),
        },
        queue: Queue::new(1, 0, Duration::from_secs(1)),
        gate: ProofGate::default(),
        proxy_hops: 0,
        timeouts: ProofTimeouts::default(),
    });
    let _held = hold(&state.queue, 1).await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let app = crate::router(state.clone());
    tokio::spawn(async move {
        axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .unwrap()
    });

    // Send PER_ADDRESS + 1 requests with distinct spoofed X-Forwarded-For headers:
    // the first PER_ADDRESS pass the gate (and hit 503 queue full), and the next MUST hit 429
    // because hops == 0 keys by the actual peer IP (127.0.0.1), ignoring X-Forwarded-For.
    for i in 0..=PER_ADDRESS {
        let req = tungstenite::http::Request::builder()
            .uri(format!("ws://{addr}/proof/v2?ticket={TICKET}"))
            .header("host", addr.to_string())
            .header("connection", "Upgrade")
            .header("upgrade", "websocket")
            .header("sec-websocket-version", "13")
            .header("sec-websocket-key", "dGhlIHNhbXBsZSBub25jZQ==")
            .header("x-forwarded-for", format!("198.51.100.{}", i + 1))
            .body(())
            .unwrap();
        let code = status(
            tokio_tungstenite::connect_async(req)
                .await
                .map(|(ws, _)| ws),
        );
        if i < PER_ADDRESS {
            assert_eq!(code, 503, "request {i} should pass gate and hit queue full");
        } else {
            assert_eq!(
                code, 429,
                "request {i} should be rate limited by real peer IP despite rotating XFF"
            );
        }
    }
}

/// A waiting socket's pings: the sink, and what it got (dropped, the sink fails).
fn pinged() -> (mpsc::UnboundedSender<()>, mpsc::UnboundedReceiver<()>) {
    mpsc::unbounded()
}

#[tokio::test(start_paused = true)]
async fn the_line_pings_the_fifth_until_a_slot_frees_then_hands_it_over() {
    let queue = Arc::new(queue());
    let mut held = hold(&queue, 4).await;
    let (mut sink, mut pings) = pinged();
    let fifth = tokio::spawn({
        let queue = queue.clone();
        async move { queue.enter(&mut sink, || ()).await.map(|_| ()) }
    });
    tokio::time::sleep(Duration::from_secs(25)).await;
    assert_eq!(queue.waiting(), 1);
    assert!(pings.next().await.is_some() && pings.next().await.is_some());
    assert!(pings.try_recv().is_err(), "two pings in 25 s");
    held.pop();
    assert_eq!(fifth.await.unwrap(), Ok(()));
    assert_eq!(queue.waiting(), 0);
}

#[tokio::test(start_paused = true)]
async fn the_line_gives_up_after_the_wait_and_refuses_when_full() {
    let queue = Queue::new(4, 1, Duration::from_secs(60));
    let _held = hold(&queue, 4).await;
    let (mut sink, _pings) = pinged();
    let (mut other, _other_pings) = pinged();
    let started = tokio::time::Instant::now();
    let (waited, full) = tokio::join!(queue.enter(&mut sink, || ()), async {
        // The first is in line by now; a second finds it full.
        tokio::task::yield_now().await;
        assert!(!queue.has_room());
        queue.enter(&mut other, || ()).await.map(|_| ())
    });
    assert_eq!(waited.map(|_| ()), Err(NoSlot::TimedOut));
    assert_eq!(full, Err(NoSlot::Full));
    assert_eq!(started.elapsed(), Duration::from_secs(60));
    assert!(queue.has_room());
}

#[tokio::test(start_paused = true)]
async fn the_line_lets_a_gone_phone_go() {
    let queue = Queue::new(1, 8, Duration::from_secs(60));
    let _held = hold(&queue, 1).await;
    let (mut sink, pings) = pinged();
    drop(pings);
    assert_eq!(
        queue.enter(&mut sink, || ()).await.map(|_| ()),
        Err(NoSlot::Gone)
    );
    assert_eq!(queue.waiting(), 0);
}

/// Convex's side of the HTTP calls: the paths, the token and the answers it can give.
#[tokio::test]
async fn http_convex_speaks_convexs_proof_routes() {
    use wiremock::matchers::{body_json, header, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path(PROOF_TICKET))
        .and(header("authorization", format!("Bearer {TOKEN}")))
        .and(body_json(serde_json::json!({ "ticket": TICKET })))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(serde_json::json!({ "device": DEVICE })),
        )
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path(PROOF_TICKET))
        .and(body_json(serde_json::json!({ "ticket": "tk_gone" })))
        .respond_with(
            ResponseTemplate::new(404)
                .set_body_json(serde_json::json!({ "code": "challenge_invalid", "error": "gone" })),
        )
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path(PROOF_TICKET))
        .and(body_json(serde_json::json!({ "ticket": "tk_busy" })))
        .respond_with(ResponseTemplate::new(429))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path(PROOF_DONE))
        .and(body_json(
            serde_json::json!({ "ticket": TICKET, "regno": ME }),
        ))
        .respond_with(ResponseTemplate::new(204))
        .mount(&server)
        .await;
    let convex = HttpConvex {
        http: vtop_client::client::https_client(&[]).build().unwrap(),
        base_url: server.uri(),
        token: TOKEN.into(),
    };
    assert_eq!(convex.proof_ticket(TICKET).await, Ok(Some(DEVICE.into())));
    assert_eq!(convex.proof_ticket("tk_gone").await, Ok(None));
    assert_eq!(convex.proof_ticket("tk_busy").await, Err(ConvexError::Busy));
    let proved = ProofDone {
        ticket: TICKET.into(),
        regno: Some(ME.into()),
        code: None,
    };
    assert_eq!(convex.proof_done(&proved).await, Ok(()));
    // Anything else, here wiremock's 404 for an unmatched body, is an error.
    let failed = ProofDone {
        regno: None,
        code: Some("proof_failed".into()),
        ..proved
    };
    assert!(convex.proof_done(&failed).await.is_err());
}
