//! Account calls without an identity prove first: a real Burn-After-Proving prover in the core,
//! over a fake [`ProofNetwork`] that plays `vtop-verifier`'s `/proof` (relays raw TLS 1.2 bytes to
//! `vtop-proof`'s fake VTOP, waits for the scalar reveal after VTOP logout, verifies in <1 ms and
//! answers as the verifier does), then trades the ticket for a JWT.

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::mpsc;
use vtop_proof::UnixTime;
use vtop_proof::content::binding;
use vtop_proof::fake::{self, Page};
use vtop_proof::protocol::RevealMessage;
use vtop_proof::tls12;

use super::*;
use crate::remote::backend::Kind;
use crate::remote::consent;
use crate::test_edge::{CHALLENGE, Edge, paths, serve, signed_in};
use crate::transport::Header;
use vmate_domain::server::ProofConnectivity;

/// The verifier's part, for one proof per open.
struct FakeNetwork {
    vtop: SocketAddr,
    /// The proving install's id, as the server hands it to the verifier with the ticket.
    device: String,
    /// The URLs opened.
    opened: Mutex<Vec<String>>,
    /// Every text frame (scalar reveal) sent by the prover over any socket.
    reveals_sent: Arc<Mutex<Vec<String>>>,
    /// Opening never answers (a link gone quiet).
    hang: bool,
    /// Tokio handle so the fake verifier can spawn even when called from smol (`vtop-rt`) threads.
    rt: tokio::runtime::Handle,
    /// Optional gate to pause a proof while testing concurrent callers joining.
    gate: Mutex<Option<(smol::channel::Sender<()>, smol::channel::Receiver<()>)>>,
}

struct FakeSocket {
    to_verifier: Mutex<Option<mpsc::UnboundedSender<ProofFrame>>>,
    from_verifier: tokio::sync::Mutex<mpsc::UnboundedReceiver<ProofFrame>>,
    reveals_sent: Arc<Mutex<Vec<String>>>,
}

#[async_trait::async_trait]
impl ProofSocket for FakeSocket {
    async fn send(&self, frame: ProofFrame) -> Result<(), TransportError> {
        if let ProofFrame::Text { text } = &frame {
            self.reveals_sent.lock().unwrap().push(text.clone());
        }
        let tx = self.to_verifier.lock().unwrap().clone();
        let Some(tx) = tx else {
            return Err(TransportError::Other {
                reason: "closed".into(),
            });
        };
        tx.send(frame).map_err(|_| TransportError::Other {
            reason: "closed".into(),
        })
    }

    async fn receive(&self) -> Result<Option<ProofFrame>, TransportError> {
        Ok(self.from_verifier.lock().await.recv().await)
    }

    fn shutdown(&self) {
        let _ = self.to_verifier.lock().unwrap().take();
    }
}

fn now_unix() -> UnixTime {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    UnixTime::since_unix_epoch(Duration::from_secs(secs))
}

#[async_trait::async_trait]
impl ProofNetwork for FakeNetwork {
    fn trust_roots(&self) -> Vec<Vec<u8>> {
        Vec::new()
    }

    async fn open(
        &self,
        url: String,
        headers: Vec<Header>,
        _timeout_ms: u32,
    ) -> Result<ProofSocketOpened, TransportError> {
        self.opened.lock().unwrap().push(url.clone());
        assert!(headers.is_empty(), "the ticket is the only credential");
        if self.hang {
            return std::future::pending().await;
        }
        let gate = self.gate.lock().unwrap().take();
        if let Some((entered, release)) = gate {
            let _ = entered.send(()).await;
            let _ = release.recv().await;
        }
        let ticket = url.split_once("/proof?ticket=").map(|(_, t)| t.to_string());
        if ticket.as_deref() != Some(CHALLENGE) {
            let body = json!({ "code": "challenge_invalid", "error": "Start again." });
            return Ok(ProofSocketOpened::Refused {
                status: 404,
                body: body.to_string().into_bytes(),
            });
        }
        let (c2s_tx, mut c2s_rx) = mpsc::unbounded_channel::<ProofFrame>();
        let (s2c_tx, s2c_rx) = mpsc::unbounded_channel::<ProofFrame>();
        let (vtop, device) = (self.vtop, self.device.clone());
        self.rt.spawn(async move {
            let stmt = fake::statement(binding(CHALLENGE, &device));
            let Ok(stream) = tokio::net::TcpStream::connect(vtop).await else {
                let _ = s2c_tx.send(ProofFrame::Text {
                    text: json!({ "code": "proof_failed", "error": "dial failed" }).to_string(),
                });
                return;
            };
            let (mut tcp_rx, mut tcp_tx_opt) = {
                let (r, w) = stream.into_split();
                (r, Some(w))
            };
            let mut transcript_c2s = Vec::new();
            let mut transcript_s2c = Vec::new();
            let mut buf = [0u8; 4096];
            let mut vtop_eof = false;
            let reveal_text = loop {
                tokio::select! {
                    n = tcp_rx.read(&mut buf), if !vtop_eof => {
                        match n {
                            Ok(0) => vtop_eof = true,
                            Ok(n) => {
                                let chunk = buf[..n].to_vec();
                                transcript_s2c.extend_from_slice(&chunk);
                                if s2c_tx.send(ProofFrame::Binary { data: chunk }).is_err() {
                                    return;
                                }
                            }
                            Err(_) => vtop_eof = true,
                        }
                    }
                    msg = c2s_rx.recv() => {
                        match msg {
                            Some(ProofFrame::Binary { data }) => {
                                transcript_c2s.extend_from_slice(&data);
                                if let Some(tcp_tx) = tcp_tx_opt.as_mut()
                                    && tcp_tx.write_all(&data).await.is_err()
                                {
                                    tcp_tx_opt = None;
                                }
                            }
                            Some(ProofFrame::Text { text }) => break text,
                            None => return,
                        }
                    }
                }
            };
            drop(tcp_tx_opt);
            drop(tcp_rx);
            let answer = match RevealMessage::from_json(&reveal_text)
                .and_then(|msg| msg.scalar())
                .and_then(|scalar| {
                    tls12::verify(
                        &transcript_c2s,
                        &transcript_s2c,
                        &scalar,
                        &stmt,
                        &fake::roots(),
                        now_unix(),
                    )
                }) {
                Ok(proven) => json!({ "ok": true, "registrationNumber": proven.page["regno"] }),
                Err(e) => json!({ "code": "proof_failed", "error": e.to_string() }),
            };
            let _ = s2c_tx.send(ProofFrame::Text {
                text: answer.to_string(),
            });
        });
        let socket = FakeSocket {
            to_verifier: Mutex::new(Some(c2s_tx)),
            from_verifier: tokio::sync::Mutex::new(s2c_rx),
            reveals_sent: self.reveals_sent.clone(),
        };
        Ok(ProofSocketOpened::Open {
            socket: Arc::new(socket),
        })
    }
}

/// A core signed in as [`ME`] with the fake VTOP's session, its server the mock one, and
/// account proofs going to the fake VTOP through a [`FakeNetwork`].
async fn setup(name: &str, page: Page) -> (Core, Arc<Mutex<Edge>>, String, Arc<FakeNetwork>) {
    let dir = std::env::temp_dir().join(format!("vmate-core-proof-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let edge = Arc::new(Mutex::new(Edge::default()));
    let server = serve(edge.clone()).await;
    std::fs::write(dir.join(crate::remote::edge::SERVER_FILE), &server).unwrap();
    let core = signed_in(&dir, server.clone());
    // Seed a persisted session.json so we can verify burn-after-proving removes it.
    std::fs::write(dir.join(SESSION), b"{}").unwrap();
    let network = Arc::new(FakeNetwork {
        vtop: fake::serve(page).await,
        device: core.registration().0,
        opened: Mutex::default(),
        reveals_sent: Arc::default(),
        hang: name.starts_with("hang"),
        rt: tokio::runtime::Handle::current(),
        gate: Mutex::default(),
    });
    let core = on_network(core, Some(network.clone()));
    (core, edge, server, network)
}

/// `core` with its proofs going through `network` to the fake VTOP (the server state starts
/// over: the session and the files stay).
fn on_network(core: Core, network: Option<Arc<FakeNetwork>>) -> Core {
    let shared = crate::Shared {
        proof: network.map(|n| n as Arc<dyn ProofNetwork>),
        proof_target: Mutex::new(Some((fake::HOST.into(), fake::roots()))),
        events: core.events.clone(),
        runtime: core.schedule.runtime.clone(),
        settings: Some(core.settings.clone()),
        ..Default::default()
    };
    Core {
        shared: Arc::new(shared),
        ..core
    }
}

fn can(edge: &Arc<Mutex<Edge>>, path: &str, status: u16, body: Value) {
    let mut edge = edge.lock().unwrap();
    edge.canned
        .entry(path.into())
        .or_default()
        .push_back((status, body));
}

const VIEW: &str = r#"{ "thisPhone": true, "keys": [] }"#;

fn view(edge: &Arc<Mutex<Edge>>) {
    can(
        edge,
        "account:view",
        200,
        serde_json::from_str(VIEW).unwrap(),
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn no_identity_proves_burns_session_lazily_and_trades_ticket_for_jwt() {
    let (core, edge, server, network) = setup("proves", Page::Honest).await;
    let gate = consent::tests::no(&core);
    view(&edge);
    view(&edge);
    assert!(core.connected_apps("f".into()).await.unwrap().linked);
    assert_eq!(gate.asks(), 0);
    let ws = server.replacen("http://", "ws://", 1);
    let opened = network.opened.lock().unwrap().clone();
    assert_eq!(opened, [format!("{ws}/proof?ticket={CHALLENGE}")]);
    // Exactly one reveal frame went out, only after VTOP logout + confirmation.
    assert_eq!(network.reveals_sent.lock().unwrap().len(), 1);
    // VTOP saw verify_session (/vtop/content), logout (/vtop/logout), confirm_logged_out
    // (/vtop/content -> 302), and NO eager re-login!
    {
        let edge = edge.lock().unwrap();
        assert!(edge.vtop_logged_out);
        assert_eq!(
            edge.vtop_paths,
            ["/vtop/content", "/vtop/logout", "/vtop/content"]
        );
    }
    // Local persisted session.json was cleared and the in-memory client is unauthenticated
    // so the next VTOP fetch lazily re-logs in over the user's chosen route.
    assert!(!core.at(SESSION).exists());
    {
        let slot = core.current().unwrap();
        let session = slot.read().await;
        assert!(!session.client.is_authenticated());
        #[expect(
            clippy::disallowed_methods,
            reason = "test verifying local cookies were cleared after burn"
        )]
        let cookies = session.client.cookie_header();
        assert!(cookies.is_none());
    }
    // Connected apps reads whether the server can wake this phone too.
    assert_eq!(
        paths(&edge),
        [
            "auth:proveStart",
            "auth:token",
            "account:view",
            "devices:info"
        ]
    );
    {
        let edge = edge.lock().unwrap();
        let token = &edge.requests[1].body;
        assert_eq!(token["ticket"], CHALLENGE);
        assert_eq!(token["device"]["platform"], "android");
        assert!(edge.requests.iter().all(|r| r.signed));
        assert!(
            edge.requests
                .iter()
                .all(|r| r.body.get("session").is_none())
        );
    }
    let kept = core.device().refresh.unwrap();
    assert_eq!(
        (kept.token.as_str(), kept.regno.as_str()),
        ("vrt_1", "22BCE0001")
    );
    // The next call goes with the JWT: no second proof.
    core.connected_apps("f2".into()).await.unwrap();
    assert_eq!(network.opened.lock().unwrap().len(), 1);
    assert_eq!(paths(&edge).len(), 6);
}

#[tokio::test(flavor = "multi_thread")]
async fn burn_logout_failure_aborts_and_sends_zero_reveal_frames() {
    let (core, edge, _server, network) = setup("burn-logout-500", Page::Honest).await;
    edge.lock().unwrap().vtop_logout_status = Some(500);

    let error = core.connected_apps("f".into()).await.unwrap_err();
    let CoreError::Other { reason } = error else {
        panic!("{error:?}");
    };
    assert!(
        reason.starts_with("Could not prove who you are"),
        "{reason}"
    );
    // HARD INVARIANT: scalar is NEVER revealed when logout fails.
    assert!(
        network.reveals_sent.lock().unwrap().is_empty(),
        "must send zero reveal frames when logout fails"
    );
    assert_eq!(paths(&edge), ["auth:proveStart"]);
    assert!(core.device().refresh.is_none());
    assert!(core.at(SESSION).exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn burn_confirm_still_logged_in_aborts_and_sends_zero_reveal_frames() {
    let (core, edge, _server, network) = setup("burn-confirm-200", Page::Honest).await;
    // VTOP answers 302 to /vtop/logout, but /vtop/content still serves 200 OK with authorizedIDX!
    edge.lock().unwrap().vtop_logout_ignored = true;

    let error = core.connected_apps("f".into()).await.unwrap_err();
    let CoreError::Other { reason } = error else {
        panic!("{error:?}");
    };
    assert!(
        reason.starts_with("Could not prove who you are"),
        "{reason}"
    );
    // HARD INVARIANT: scalar is NEVER revealed unless VTOP confirms logout.
    assert!(
        network.reveals_sent.lock().unwrap().is_empty(),
        "must send zero reveal frames when confirm_logged_out returns false"
    );
    assert_eq!(paths(&edge), ["auth:proveStart"]);
    assert!(core.device().refresh.is_none());
    assert_eq!(
        edge.lock().unwrap().vtop_paths,
        ["/vtop/content", "/vtop/logout", "/vtop/content"]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refused_refresh_token_is_dropped_and_proved_again_once() {
    let (core, edge, server, network) = setup("refused", Page::Honest).await;
    crate::test_edge::keep_token(&core, &server);
    can(
        &edge,
        "auth:token",
        401,
        json!({ "code": "refresh_reused", "error": "x" }),
    );
    view(&edge);
    core.connected_apps("f".into()).await.unwrap();
    assert_eq!(network.opened.lock().unwrap().len(), 1);
    assert_eq!(
        paths(&edge),
        [
            "auth:token",
            "auth:proveStart",
            "auth:token",
            "account:view",
            "devices:info"
        ]
    );
    assert_eq!(core.device().refresh.unwrap().token, "vrt_1");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_lost_token_answer_trades_the_ticket_in_again_without_a_second_proof() {
    let (core, edge, _server, network) = setup("lost", Page::Honest).await;
    can(
        &edge,
        "auth:token",
        500,
        json!({ "code": "server_error", "error": "x" }),
    );
    core.connected_apps("f".into()).await.unwrap_err();
    view(&edge);
    core.connected_apps("f2".into()).await.unwrap();
    assert_eq!(network.opened.lock().unwrap().len(), 1);
    assert_eq!(
        paths(&edge),
        [
            "auth:proveStart",
            "auth:token",
            "auth:token",
            "account:view",
            "devices:info"
        ]
    );
    assert_eq!(edge.lock().unwrap().requests[2].body["ticket"], CHALLENGE);
    assert_eq!(core.device().refresh.unwrap().token, "vrt_1");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_proof_fails_the_call_cleanly() {
    // The fake VTOP signs the session in, but sets a cookie: the prover refuses to prove it
    // locally before burning the live VTOP session.
    let (core, edge, _server, network) = setup("failed", Page::SetsCookie).await;
    let error = core.connected_apps("f".into()).await.unwrap_err();
    let CoreError::Other { reason } = error else {
        panic!("{error:?}");
    };
    assert!(
        reason.starts_with("Could not prove who you are"),
        "{reason}"
    );
    assert!(reason.contains("sets a cookie"), "{reason}");
    assert!(network.reveals_sent.lock().unwrap().is_empty());
    assert!(!edge.lock().unwrap().vtop_logged_out);
    assert_eq!(paths(&edge), ["auth:proveStart"]);
    assert!(core.device().refresh.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn the_engines_refusal_and_a_missing_network_are_clear_errors() {
    let (core, edge, _server, _) = setup("refusal", Page::Honest).await;
    let other = json!({ "ticket": "ffffffffffffffffffffffffffffffff" });
    can(&edge, "auth:proveStart", 200, other);
    let error = core.connected_apps("f".into()).await.unwrap_err();
    assert_eq!(error.to_string(), "Start again.");

    let core = on_network(core, None);
    let error = core.connected_apps("f".into()).await.unwrap_err();
    assert!(error.to_string().contains("cannot open"), "{error}");
    assert!(core.device().refresh.is_none());
    assert!(!paths(&edge).contains(&"auth:token".to_string()));
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unasked_call_never_proves() {
    let (core, edge, _server, network) = setup("unasked", Page::Honest).await;
    let unasked = core
        .account_call("f", Kind::Query, "account:view", "Test", false, json!({}))
        .await;
    assert!(matches!(unasked, Err(CoreError::ConsentDenied)));
    assert!(network.opened.lock().unwrap().is_empty());
    assert!(edge.lock().unwrap().requests.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_session_id_the_proof_cannot_carry_fails_before_the_server() {
    let (core, edge, _server, network) = setup("bad-cookie", Page::Honest).await;
    let slot = core.current().unwrap();
    slot.read()
        .await
        .client
        .import_cookie_header("JSESSIONID=abc")
        .unwrap();
    let error = core.connected_apps("f".into()).await.unwrap_err();
    assert!(
        error.to_string().contains("not one the proof can carry"),
        "{error}"
    );
    assert!(network.opened.lock().unwrap().is_empty());
    assert!(paths(&edge).is_empty());
}

fn wifi() -> ProofConnectivity {
    ProofConnectivity {
        unmetered: true,
        validated: true,
        cellular: false,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_background_proof_gets_the_refresh_token_once() {
    let (core, edge, _server, network) = setup("background", Page::Honest).await;
    let core = core.into_arc();
    let gate = consent::tests::no(&core);
    assert!(
        core.clone()
            .prove_in_background_within("f".into(), wifi(), Duration::from_secs(120))
            .await
            .unwrap()
    );
    assert_eq!(gate.asks(), 0, "no session leaves the phone");
    assert_eq!(paths(&edge), ["auth:proveStart", "auth:token"]);
    assert_eq!(core.device().refresh.unwrap().token, "vrt_1");

    // With the refresh token kept, the next open proves nothing and asks the server nothing.
    assert!(
        !core
            .prove_in_background_within("f".into(), wifi(), Duration::from_secs(120))
            .await
            .unwrap()
    );
    assert_eq!(network.opened.lock().unwrap().len(), 1);
    assert_eq!(paths(&edge).len(), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_second_background_proof_joins_the_running_one() {
    let (core, edge, _server, network) = setup("background-join", Page::Honest).await;
    let core = core.into_arc();
    let (entered_tx, entered_rx) = smol::channel::bounded(1);
    let (release_tx, release_rx) = smol::channel::bounded(1);
    *network.gate.lock().unwrap() = Some((entered_tx, release_rx));
    let joined = core
        .schedule
        .flight
        .watch_joined(&vmate_domain::policy::queue::RunKey::Proof);
    let first = tokio::spawn({
        let core = core.clone();
        async move {
            core.prove_in_background_within("f1".into(), wifi(), Duration::from_secs(120))
                .await
        }
    });
    entered_rx.recv().await.unwrap();
    let second = tokio::spawn({
        let core = core.clone();
        async move {
            core.prove_in_background_within("f2".into(), wifi(), Duration::from_secs(120))
                .await
        }
    });
    joined.recv().await.unwrap();
    release_tx.close();
    assert!(first.await.unwrap().unwrap());
    assert!(second.await.unwrap().unwrap());
    assert_eq!(network.opened.lock().unwrap().len(), 1);
    assert_eq!(paths(&edge), ["auth:proveStart", "auth:token"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_background_proof_with_a_token_kept_does_nothing() {
    let (core, edge, server, network) = setup("background-kept", Page::Honest).await;
    let core = core.into_arc();
    crate::test_edge::keep_token(&core, &server);
    assert!(
        !core
            .prove_in_background_within("f".into(), wifi(), Duration::from_secs(120))
            .await
            .unwrap()
    );
    assert!(network.opened.lock().unwrap().is_empty());
    assert!(paths(&edge).is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_background_proof_out_of_time_fails_and_keeps_nothing() {
    let (core, edge, _server, network) = setup("hang-background", Page::Honest).await;
    let core = core.into_arc();
    let error = core
        .clone()
        .prove_in_background_within("f".into(), wifi(), Duration::from_millis(0))
        .await
        .unwrap_err();
    assert!(error.to_string().contains("took too long"), "{error}");
    // The socket waits for VTOP's session check, so the verifier never holds an idle one.
    assert_eq!(network.opened.lock().unwrap().len(), 0);
    assert_eq!(paths(&edge), ["auth:proveStart"]);
    assert!(core.device().refresh.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_call_started_during_a_background_proof_waits_for_its_jwt() {
    let (core, edge, _server, network) = setup("background-wait", Page::Honest).await;
    let core = core.into_arc();
    view(&edge);
    let (background, call) = futures::join!(
        core.clone()
            .prove_in_background_within("f".into(), wifi(), Duration::from_secs(120)),
        core.connected_apps("g".into())
    );
    call.unwrap();
    // Whichever took the turn first proved; the other used its JWT.
    let _ = background.unwrap();
    assert_eq!(network.opened.lock().unwrap().len(), 1);
    assert_eq!(
        paths(&edge),
        [
            "auth:proveStart",
            "auth:token",
            "account:view",
            "devices:info"
        ]
    );
}
