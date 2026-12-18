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
    /// Tokio handle so the fake verifier can spawn even when called from `vtop-rt` threads.
    rt: tokio::runtime::Handle,
    /// Optional gate to pause a proof while testing concurrent callers joining.
    gate: Mutex<Option<(async_channel::Sender<()>, async_channel::Receiver<()>)>>,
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

#[expect(
    clippy::disallowed_methods,
    reason = "test X.509 cert verification checks current wall time"
)]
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
        let ticket = url
            .split_once("/proof/v2?ticket=")
            .map(|(_, t)| t.to_string());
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
    let core = Core {
        shared: Arc::new(shared),
        ..core
    };
    core.set_feature_flags_for_test(vmate_domain::shell::FeatureFlags::all_enabled());
    core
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
    assert_eq!(opened, [format!("{ws}/proof/v2?ticket={CHALLENGE}")]);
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
        assert_eq!(token["device"]["platform"], std::env::consts::OS);
        assert!(edge.requests.iter().all(|r| r.signed));
        assert!(
            edge.requests
                .iter()
                .all(|r| r.body.get("session").is_none())
        );
    }
    let kept = core.device().refresh.unwrap();
    assert_eq!(
        (kept.token.expose(), kept.regno.as_str()),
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
    let problem = vmate_domain::policy::problem::Problem::of(&error, "f", true);
    assert_eq!(
        problem.message,
        "Couldn't finish verifying your account with VTOP. Try again in a moment."
    );
    assert!(!problem.message.contains("500") && !problem.message.contains("session"));
    let CoreError::Other { reason } = error else {
        panic!("{error:?}");
    };
    assert_eq!(
        reason,
        "Couldn't finish verifying your account with VTOP. Try again in a moment."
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
    assert_eq!(
        reason,
        "Couldn't finish verifying your account with VTOP. Try again in a moment."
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
        json!({ "code": "refresh_invalid", "error": "x" }),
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
    assert_eq!(core.device().refresh.unwrap().token.expose(), "vrt_1");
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
    assert_eq!(core.device().refresh.unwrap().token.expose(), "vrt_1");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_proof_fails_the_call_cleanly() {
    // The fake VTOP signs the session in, but sets a cookie: the prover refuses to prove it
    // locally before burning the live VTOP session.
    let (core, edge, _server, network) = setup("failed", Page::SetsCookie).await;
    let error = core.connected_apps("f".into()).await.unwrap_err();
    let problem = vmate_domain::policy::problem::Problem::of(&error, "f", true);
    assert_eq!(
        problem.message,
        "Couldn't verify your VTOP account right now. Try again in a moment."
    );
    assert!(
        !problem.message.contains("cookie") && !problem.message.contains("proof"),
        "{}",
        problem.message
    );
    let CoreError::Other { reason } = error else {
        panic!("{error:?}");
    };
    assert_eq!(
        reason,
        "Couldn't verify your VTOP account right now. Try again in a moment."
    );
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
    assert_eq!(
        error.to_string(),
        "Account verification isn't available right now. Update the app or try again later."
    );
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
    assert_eq!(
        error.to_string(),
        "Your VTOP sign-in needs to be refreshed before verifying your account. Sign in again and try again."
    );
    assert!(!error.to_string().contains("cookie") && !error.to_string().contains("proof"));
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
    assert_eq!(core.device().refresh.unwrap().token.expose(), "vrt_1");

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
    let (entered_tx, entered_rx) = async_channel::bounded(1);
    let (release_tx, release_rx) = async_channel::bounded(1);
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
    // The socket and ticket wait for VTOP's session check, so neither spends a ticket or holds
    // an idle socket when the budget is already gone.
    assert_eq!(network.opened.lock().unwrap().len(), 0);
    assert!(paths(&edge).is_empty(), "{:?}", paths(&edge));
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

type RecordedHops = Arc<Mutex<Vec<(String, String, Option<String>)>>>;
type HopResult = Result<vtop_client::client::HopResponse, vtop_client::client::TransportError>;
type HopHandler = Arc<
    dyn Fn(usize, vtop_client::client::Hop) -> futures::future::BoxFuture<'static, HopResult>
        + Send
        + Sync,
>;

/// Custom VTOP HTTP transport for burn-after-proving regression tests so each hop
/// (verify_session, logout_session, confirm_logged_out_session) can be scripted deterministically.
struct ScriptedVtopTransport {
    hops: RecordedHops,
    handler: HopHandler,
}

impl std::fmt::Debug for ScriptedVtopTransport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ScriptedVtopTransport")
    }
}

impl vtop_client::client::Transport for ScriptedVtopTransport {
    fn send(&self, hop: vtop_client::client::Hop) -> vtop_client::client::HopFuture<'_> {
        let cookie = hop
            .headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("cookie"))
            .map(|(_, v)| v.clone());
        let idx = {
            let mut hops = self.hops.lock().unwrap();
            let idx = hops.len();
            hops.push((hop.method.clone(), hop.url.clone(), cookie));
            idx
        };
        let fut = (self.handler)(idx, hop);
        Box::pin(fut)
    }
}

/// Helper to build a `Core` backed by a scripted VTOP transport + real Burn-After-Proving fake
/// verifier (`FakeNetwork`), with a seeded `SESSION` file on disk.
async fn setup_scripted_vtop(
    name: &str,
    initial_session: SessionState,
    handler: impl Fn(usize, vtop_client::client::Hop) -> futures::future::BoxFuture<'static, HopResult>
    + Send
    + Sync
    + 'static,
) -> (Core, Arc<Mutex<Edge>>, Arc<FakeNetwork>, RecordedHops) {
    let dir = std::env::temp_dir().join(format!("vmate-core-proof-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let edge = Arc::new(Mutex::new(Edge::default()));
    let server = serve(edge.clone()).await;
    std::fs::write(dir.join(crate::remote::edge::SERVER_FILE), &server).unwrap();
    std::fs::write(dir.join(SESSION), b"{}").unwrap();

    let hops = Arc::new(Mutex::new(Vec::new()));
    let transport = Arc::new(ScriptedVtopTransport {
        hops: hops.clone(),
        handler: Arc::new(handler),
    });
    let client = VtopClient::builder()
        .config(vtop_client::VtopConfig {
            base_url: "https://vtop.test".into(),
            ..vtop_client::VtopConfig::default()
        })
        .transport(transport)
        .with_session(&initial_session)
        .unwrap();
    let session = crate::Session::for_test(
        client,
        crate::Account {
            username: "22BCE0001".into(),
            password: "pw".into(),
            registration_number: None,
        },
    );
    let core = Core::for_test(&dir);
    core.install(session);
    crate::remote::regno::tests::shared(&core, "22BCE0001");

    let network = Arc::new(FakeNetwork {
        vtop: fake::serve(Page::Honest).await,
        device: core.registration().0,
        opened: Mutex::default(),
        reveals_sent: Arc::default(),
        hang: false,
        rt: tokio::runtime::Handle::current(),
        gate: Mutex::default(),
    });
    let core = on_network(core, Some(network.clone()));
    (core, edge, network, hops)
}

const SIGNED_IN_HTML: &str = r#"<html><input name="_csrf" value="csrf-1"><input type="hidden" name="authorizedIDX" value="22BCE0001"></html>"#;

#[tokio::test(flavor = "multi_thread")]
async fn burn_ignores_stale_external_cookie_header_and_uses_exact_proven_sid() {
    let sid = fake::SID;
    let initial = SessionState {
        cookies: format!("JSESSIONID={sid}"),
        csrf_token: Some("csrf-1".into()),
        registration_number: Some("22BCE0001".into()),
        otp_issued_at: None,
        logged_in_at: None,
    };
    let (core, edge, network, hops) = setup_scripted_vtop("stale-ext", initial, |idx, hop| {
        Box::pin(async move {
            let resp = match idx {
                0 => vtop_client::client::HopResponse::whole(
                    200,
                    vec![("Content-Type".into(), "text/html".into())],
                    hop.url,
                    SIGNED_IN_HTML.as_bytes().to_vec(),
                ),
                1 | 2 => vtop_client::client::HopResponse::whole(
                    302,
                    vec![("Location".into(), "/vtop/login".into())],
                    hop.url,
                    Vec::new(),
                ),
                other => panic!("unexpected hop #{other}: {}", hop.url),
            };
            Ok(resp)
        })
    })
    .await;

    // Seed a stale external cookie header first, then restore the real jar cookie.
    {
        let slot = core.current().unwrap();
        let session = slot.read().await;
        session
            .client
            .import_cookie_header("JSESSIONID=FFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFF")
            .unwrap();
        // Now import the real proven session cookie into the jar; even if an external header was
        // present before verify_session, burn_proven_session must send the exact proven SID.
        session
            .client
            .import_cookie_header(&format!("JSESSIONID={sid}"))
            .unwrap();
    }

    view(&edge);
    assert!(core.connected_apps("f".into()).await.unwrap().linked);
    assert_eq!(network.reveals_sent.lock().unwrap().len(), 1);
    let recorded = hops.lock().unwrap().clone();
    assert_eq!(recorded.len(), 3);
    assert_eq!(recorded[1].0, "POST");
    assert!(recorded[1].1.ends_with("/vtop/logout"));
    assert_eq!(
        recorded[1].2.as_deref(),
        Some(&*format!("JSESSIONID={sid}"))
    );
    assert_eq!(recorded[2].0, "GET");
    assert!(recorded[2].1.ends_with("/vtop/content"));
    assert_eq!(
        recorded[2].2.as_deref(),
        Some(&*format!("JSESSIONID={sid}"))
    );
    assert!(!core.at(SESSION).exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn burn_with_missing_csrf_and_transient_500_fails_closed_with_zero_reveals() {
    let sid = fake::SID;
    let initial = SessionState {
        cookies: format!("JSESSIONID={sid}"),
        csrf_token: Some("csrf-1".into()),
        registration_number: Some("22BCE0001".into()),
        otp_issued_at: None,
        logged_in_at: None,
    };
    let (core, edge, network, _hops) = setup_scripted_vtop("csrf-none-500", initial, |idx, hop| {
        Box::pin(async move {
            let resp = match idx {
                // verify_session succeeds, returning a page whose csrf is populated, then
                // POST /vtop/logout returns transient 500 (and if csrf were absent, GET
                // /vtop/content also returns 500).
                0 => vtop_client::client::HopResponse::whole(
                    200,
                    vec![("Content-Type".into(), "text/html".into())],
                    hop.url,
                    SIGNED_IN_HTML.as_bytes().to_vec(),
                ),
                _ => vtop_client::client::HopResponse::whole(
                    500,
                    Vec::new(),
                    hop.url,
                    b"Internal Server Error".to_vec(),
                ),
            };
            Ok(resp)
        })
    })
    .await;

    let error = core.connected_apps("f".into()).await.unwrap_err();
    assert_eq!(
        error.to_string(),
        "Couldn't finish verifying your account with VTOP. Try again in a moment."
    );
    assert!(!error.to_string().contains("500"));
    // HARD INVARIANT: 0 reveal frames when logout returns 500.
    assert!(network.reveals_sent.lock().unwrap().is_empty());
    assert_eq!(paths(&edge), ["auth:proveStart"]);
    assert!(core.device().refresh.is_none());
    // Also directly verify burn_proven_session when csrf is explicitly None + transient 500.
    {
        let slot = core.current().unwrap();
        let session = slot.read().await;
        session
            .client
            .resume_session(&SessionState {
                cookies: format!("JSESSIONID={sid}"),
                csrf_token: None,
                registration_number: Some("22BCE0001".into()),
                otp_issued_at: None,
                logged_in_at: None,
            })
            .unwrap();
    }
    let prover = plugins::identity_prover();
    let slot = core.current().unwrap();
    let err = core
        .burn_proven_session(&slot, sid, prover)
        .await
        .unwrap_err();
    assert_eq!(
        err.to_string(),
        "Couldn't finish verifying your account with VTOP. Try again in a moment."
    );
    assert!(!err.to_string().contains("500") && !err.to_string().contains("session"));
    // Jar must still hold the cookie (never wiped on a transient 500!).
    #[expect(
        clippy::disallowed_methods,
        reason = "test verifying jar was not cleared on transient 500"
    )]
    let kept_cookie = slot.read().await.client.cookie_header();
    assert_eq!(kept_cookie.as_deref(), Some(&*format!("JSESSIONID={sid}")));
}

#[tokio::test(flavor = "multi_thread")]
async fn burn_http_200_error_page_mentioning_login_fails_closed_with_zero_reveals() {
    let sid = fake::SID;
    let initial = SessionState {
        cookies: format!("JSESSIONID={sid}"),
        csrf_token: Some("csrf-1".into()),
        registration_number: Some("22BCE0001".into()),
        otp_issued_at: None,
        logged_in_at: None,
    };
    let (core, edge, network, _hops) =
        setup_scripted_vtop("200-error-login", initial, |idx, hop| {
            Box::pin(async move {
                let resp = match idx {
                    // 0: verify_session -> signed in
                    0 => vtop_client::client::HopResponse::whole(
                        200,
                        vec![("Content-Type".into(), "text/html".into())],
                        hop.url,
                        SIGNED_IN_HTML.as_bytes().to_vec(),
                    ),
                    // 1: POST /vtop/logout -> 302
                    1 => vtop_client::client::HopResponse::whole(
                        302,
                        vec![("Location".into(), "/vtop/login".into())],
                        hop.url,
                        Vec::new(),
                    ),
                    // 2: GET /vtop/content -> HTTP 200 generic error page containing "login"
                    2 => vtop_client::client::HopResponse::whole(
                        200,
                        vec![("Content-Type".into(), "text/html".into())],
                        hop.url,
                        b"<html><body><h1>Temporary Error</h1><p>Please login again later.</p></body></html>"
                            .to_vec(),
                    ),
                    other => panic!("unexpected hop #{other}: {}", hop.url),
                };
                Ok(resp)
            })
        })
        .await;

    let error = core.connected_apps("f".into()).await.unwrap_err();
    assert_eq!(
        error.to_string(),
        "Couldn't finish verifying your account with VTOP. Try again in a moment."
    );
    // HARD INVARIANT: HTTP 200 error page mentioning "login" MUST NOT be treated as logged out.
    assert!(
        network.reveals_sent.lock().unwrap().is_empty(),
        "must send zero reveal frames on ambiguous 200 error page mentioning 'login'"
    );
    assert_eq!(paths(&edge), ["auth:proveStart"]);
    assert!(core.device().refresh.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn burn_clears_session_file_even_if_outer_budget_fires_after_logout_succeeded() {
    let sid = fake::SID;
    let initial = SessionState {
        cookies: format!("JSESSIONID={sid}"),
        csrf_token: Some("csrf-1".into()),
        registration_number: Some("22BCE0001".into()),
        otp_issued_at: None,
        logged_in_at: None,
    };
    let (core, _edge, network, _hops) =
        setup_scripted_vtop("budget-after-logout", initial, |idx, hop| {
            Box::pin(async move {
                match idx {
                    0 => Ok(vtop_client::client::HopResponse::whole(
                        200,
                        vec![("Content-Type".into(), "text/html".into())],
                        hop.url,
                        SIGNED_IN_HTML.as_bytes().to_vec(),
                    )),
                    // Logout succeeds on VTOP...
                    1 => Ok(vtop_client::client::HopResponse::whole(
                        302,
                        vec![("Location".into(), "/vtop/login".into())],
                        hop.url,
                        Vec::new(),
                    )),
                    // ...then confirm_logged_out_session hangs past the outer budget!
                    2 => std::future::pending().await,
                    other => panic!("unexpected hop #{other}: {}", hop.url),
                }
            })
        })
        .await;

    assert!(core.at(SESSION).exists());
    let err = core
        .prove_account("f", Duration::from_millis(400))
        .await
        .unwrap_err();
    assert!(err.to_string().contains("took too long"), "{err}");
    assert!(network.reveals_sent.lock().unwrap().is_empty());
    // Even though the outer budget cancelled burn mid-confirm, SESSION and the in-memory client
    // must both be cleared.
    assert!(!core.at(SESSION).exists());
    {
        let slot = core.current().unwrap();
        let session = slot.read().await;
        assert!(!session.client.is_authenticated());
        #[expect(
            clippy::disallowed_methods,
            reason = "test verifying local cookies were cleared after logout succeeded"
        )]
        let cookies = session.client.cookie_header();
        assert!(cookies.is_none());
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn direct_burn_clears_session_client_when_logout_succeeds_but_confirm_fails() {
    let sid = fake::SID;
    let initial = SessionState {
        cookies: format!("JSESSIONID={sid}"),
        csrf_token: Some("csrf-1".into()),
        registration_number: Some("22BCE0001".into()),
        otp_issued_at: None,
        logged_in_at: None,
    };
    let (core, _edge, network, routed_hops) =
        setup_scripted_vtop("direct-burn-confirm-err", initial, |idx, hop| {
            Box::pin(async move {
                match idx {
                    // verify_session runs on the routed session client.
                    0 => Ok(vtop_client::client::HopResponse::whole(
                        200,
                        vec![("Content-Type".into(), "text/html".into())],
                        hop.url,
                        SIGNED_IN_HTML.as_bytes().to_vec(),
                    )),
                    other => panic!("unexpected routed hop #{other}: {}", hop.url),
                }
            })
        })
        .await;

    // Attach a raw direct HTTP transport (`shared.http`): logout succeeds (302), confirm fails (500).
    let direct_hops: RecordedHops = Arc::new(Mutex::new(Vec::new()));
    let direct_transport = Arc::new(ScriptedVtopTransport {
        hops: direct_hops.clone(),
        handler: Arc::new(|idx, hop| {
            Box::pin(async move {
                match idx {
                    0 => Ok(vtop_client::client::HopResponse::whole(
                        302,
                        vec![("Location".into(), "/vtop/login".into())],
                        hop.url,
                        Vec::new(),
                    )),
                    1 => Ok(vtop_client::client::HopResponse::whole(
                        500,
                        Vec::new(),
                        hop.url,
                        b"Internal Server Error".to_vec(),
                    )),
                    other => panic!("unexpected direct hop #{other}: {}", hop.url),
                }
            })
        }),
    });
    let shared = crate::Shared {
        http: Some(direct_transport),
        proof: core.shared.proof.clone(),
        proof_target: Mutex::new(Some((fake::HOST.into(), fake::roots()))),
        events: core.events.clone(),
        runtime: core.schedule.runtime.clone(),
        settings: Some(core.settings.clone()),
        ..Default::default()
    };
    let core = Core {
        shared: Arc::new(shared),
        ..core
    };

    assert!(core.at(SESSION).exists());
    let err = core
        .prove_account("f", Duration::from_secs(30))
        .await
        .unwrap_err();
    assert_eq!(
        err.to_string(),
        "Couldn't finish verifying your account with VTOP. Try again in a moment."
    );
    assert!(!err.to_string().contains("500") && !err.to_string().contains("logout"));
    // HARD INVARIANT: scalar is never revealed when confirm fails.
    assert!(network.reveals_sent.lock().unwrap().is_empty());
    // Direct transport handled logout + confirm; routed transport only handled verify_session.
    assert_eq!(routed_hops.lock().unwrap().len(), 1);
    assert_eq!(direct_hops.lock().unwrap().len(), 2);
    // Both persisted SESSION and session.client (auth state + cookie jar) must be cleared.
    assert!(!core.at(SESSION).exists());
    {
        let slot = core.current().unwrap();
        let session = slot.read().await;
        assert!(!session.client.is_authenticated());
        #[expect(
            clippy::disallowed_methods,
            reason = "test verifying session.client cookies were cleared after direct logout"
        )]
        let cookies = session.client.cookie_header();
        assert!(cookies.is_none());
    }
}
