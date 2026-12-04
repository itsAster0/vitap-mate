//! Account calls without an identity prove first: a real tlsn prover in the core, over a fake
//! [`ProofNetwork`] that plays the engine's `/proof` (it checks the ticket, verifies against
//! vtop-tlsn's fake VTOP and answers as the engine does), then trade the ticket for a JWT.

#[cfg(feature = "proof")]
use std::net::SocketAddr;
#[cfg(feature = "proof")]
use std::sync::{Arc, Mutex};

#[cfg(feature = "proof")]
use serde_json::{Value, json};
#[cfg(feature = "proof")]
use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream, ReadHalf, WriteHalf};
#[cfg(feature = "proof")]
use tokio_util::compat::TokioAsyncReadCompatExt;
#[cfg(feature = "proof")]
use vtop_tlsn::content::binding;
#[cfg(feature = "proof")]
use vtop_tlsn::fake::{self, Page};
#[cfg(feature = "proof")]
use vtop_tlsn::session::{self, MAX_MESSAGE};

use super::*;
#[cfg(feature = "proof")]
use crate::remote::backend::Kind;
#[cfg(feature = "proof")]
use crate::remote::consent;
#[cfg(feature = "proof")]
use crate::test_edge::{CHALLENGE, Edge, paths, serve, signed_in};
#[cfg(feature = "proof")]
use crate::transport::Header;

/// The engine's part, for one proof per open.
#[cfg(feature = "proof")]
struct FakeNetwork {
    vtop: SocketAddr,
    /// The proving install's id, as the server hands it to the engine with the ticket.
    device: String,
    /// The URLs opened.
    opened: Mutex<Vec<String>>,
    /// Opening never answers (a link gone quiet).
    hang: bool,
    /// Tokio handle so the fake verifier can spawn even when called from smol (`vtop-rt`) threads.
    rt: tokio::runtime::Handle,
    /// Optional gate to pause a proof while testing concurrent callers joining.
    gate: Mutex<Option<(smol::channel::Sender<()>, smol::channel::Receiver<()>)>>,
}

#[cfg(feature = "proof")]
struct FakeSocket {
    rx: tokio::sync::Mutex<ReadHalf<DuplexStream>>,
    tx: tokio::sync::Mutex<WriteHalf<DuplexStream>>,
    last: tokio::sync::Mutex<Option<tokio::sync::oneshot::Receiver<String>>>,
}

#[cfg(feature = "proof")]
#[async_trait::async_trait]
impl ProofSocket for FakeSocket {
    async fn send(&self, data: Vec<u8>) -> Result<(), TransportError> {
        assert!(data.len() <= MAX_MESSAGE);
        let mut tx = self.tx.lock().await;
        tx.write_all(&data)
            .await
            .map_err(|e| TransportError::Other {
                reason: e.to_string(),
            })
    }

    async fn receive(&self) -> Result<Option<ProofFrame>, TransportError> {
        let mut buf = vec![0; 64 << 10];
        let n = self.rx.lock().await.read(&mut buf).await.unwrap_or(0);
        if n > 0 {
            buf.truncate(n);
            return Ok(Some(ProofFrame::Binary { data: buf }));
        }
        // The engine's end of the pipe is gone: its answer comes last.
        let Some(last) = self.last.lock().await.take() else {
            return Ok(None);
        };
        Ok(last.await.ok().map(|text| ProofFrame::Text { text }))
    }

    fn shutdown(&self) {}
}

#[cfg(feature = "proof")]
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
    ) -> Result<ProofOpened, TransportError> {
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
            return Ok(ProofOpened::Refused {
                status: 404,
                body: body.to_string().into_bytes(),
            });
        }
        let (phone, engine) = tokio::io::duplex(1 << 20);
        let (last_tx, last_rx) = tokio::sync::oneshot::channel();
        let (vtop, device) = (self.vtop, self.device.clone());
        self.rt.spawn(async move {
            let stmt = fake::statement(binding(CHALLENGE, &device));
            let dial = async move {
                tokio::net::TcpStream::connect(vtop)
                    .await
                    .map(|s| s.compat())
            };
            let proven = session::verify(
                engine.compat(),
                &stmt,
                fake::roots(),
                dial,
                tokio::time::sleep,
            )
            .await;
            let last = match proven {
                Ok(proven) => json!({ "ok": true, "registrationNumber": proven.page["regno"] }),
                Err(e) => json!({ "code": "proof_failed", "error": format!("{e:#}") }),
            };
            last_tx.send(last.to_string()).unwrap();
        });
        let (rx, tx) = tokio::io::split(phone);
        let socket = FakeSocket {
            rx: rx.into(),
            tx: tx.into(),
            last: Some(last_rx).into(),
        };
        Ok(ProofOpened::Open {
            socket: Arc::new(socket),
        })
    }
}

/// A core signed in as [`ME`] with the fake VTOP's session, its server the mock one, and
/// account proofs going to the fake VTOP through a [`FakeNetwork`].
#[cfg(feature = "proof")]
async fn setup(name: &str, page: Page) -> (Core, Arc<Mutex<Edge>>, String, Arc<FakeNetwork>) {
    let dir = std::env::temp_dir().join(format!("vtop-ffi-proof-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let edge = Arc::new(Mutex::new(Edge::default()));
    let server = serve(edge.clone()).await;
    std::fs::write(dir.join(crate::remote::edge::SERVER_FILE), &server).unwrap();
    let core = signed_in(&dir, server.clone());
    let network = Arc::new(FakeNetwork {
        vtop: fake::serve(page).await,
        device: core.registration().0,
        opened: Mutex::default(),
        hang: name.starts_with("hang"),
        rt: tokio::runtime::Handle::current(),
        gate: Mutex::default(),
    });
    let core = on_network(core, Some(network.clone()));
    (core, edge, server, network)
}

/// `core` with its proofs going through `network` to the fake VTOP (the server state starts
/// over: the session and the files stay).
#[cfg(feature = "proof")]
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

#[cfg(feature = "proof")]
fn can(edge: &Arc<Mutex<Edge>>, path: &str, status: u16, body: Value) {
    let mut edge = edge.lock().unwrap();
    edge.canned
        .entry(path.into())
        .or_default()
        .push_back((status, body));
}

#[cfg(feature = "proof")]
const VIEW: &str = r#"{ "thisPhone": true, "keys": [] }"#;

#[cfg(feature = "proof")]
fn view(edge: &Arc<Mutex<Edge>>) {
    can(
        edge,
        "account:view",
        200,
        serde_json::from_str(VIEW).unwrap(),
    );
}

#[cfg(feature = "proof")]
#[tokio::test(flavor = "multi_thread")]
async fn no_identity_proves_and_trades_the_ticket_for_a_jwt() {
    let (core, edge, server, network) = setup("proves", Page::Honest).await;
    let gate = consent::tests::no(&core);
    view(&edge);
    view(&edge);
    assert!(core.connected_apps("f".into()).await.unwrap().linked);
    assert_eq!(gate.asks(), 0);
    let ws = server.replacen("http://", "ws://", 1);
    let opened = network.opened.lock().unwrap().clone();
    assert_eq!(opened, [format!("{ws}/proof?ticket={CHALLENGE}")]);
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

#[cfg(feature = "proof")]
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

#[cfg(feature = "proof")]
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

#[cfg(feature = "proof")]
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_proof_fails_the_call_cleanly() {
    // The fake VTOP signs the session in, but sets a cookie: the prover refuses to prove it.
    let (core, edge, _server, _) = setup("failed", Page::SetsCookie).await;
    let error = core.connected_apps("f".into()).await.unwrap_err();
    let CoreError::Other { reason } = error else {
        panic!("{error:?}");
    };
    assert!(
        reason.starts_with("Could not prove who you are"),
        "{reason}"
    );
    assert!(reason.contains("sets a cookie"), "{reason}");
    assert_eq!(paths(&edge), ["auth:proveStart"]);
    assert!(core.device().refresh.is_none());
}

#[cfg(feature = "proof")]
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

#[cfg(feature = "proof")]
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

#[cfg(feature = "proof")]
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

#[cfg(feature = "proof")]
fn wifi() -> crate::remote::backend::ProofConnectivity {
    crate::remote::backend::ProofConnectivity {
        unmetered: true,
        validated: true,
        cellular: false,
    }
}

#[test]
fn proof_network_policy_respects_unmetered_validated_and_cellular() {
    use crate::remote::backend::ProofConnectivity;
    // Unmetered always allowed.
    assert!(
        ProofConnectivity {
            unmetered: true,
            validated: false,
            cellular: true,
        }
        .allows_proof(false)
    );
    // Validated non-cellular allowed even with cellular off.
    assert!(
        ProofConnectivity {
            unmetered: false,
            validated: true,
            cellular: false,
        }
        .allows_proof(false)
    );
    // Metered cellular allowed only when ProofOnCellular is on.
    let cellular = ProofConnectivity {
        unmetered: false,
        validated: true,
        cellular: true,
    };
    assert!(!cellular.allows_proof(false));
    assert!(cellular.allows_proof(true));
    // Unvalidated metered network rejected even with cellular on.
    assert!(
        !ProofConnectivity {
            unmetered: false,
            validated: false,
            cellular: false,
        }
        .allows_proof(true)
    );
}

#[cfg(feature = "proof")]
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

#[cfg(feature = "proof")]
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

#[cfg(feature = "proof")]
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

#[cfg(feature = "proof")]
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
    // The socket waits for VTOP's session check, so the engine never holds an idle one.
    assert_eq!(network.opened.lock().unwrap().len(), 0);
    assert_eq!(paths(&edge), ["auth:proveStart"]);
    assert!(core.device().refresh.is_none());
}

#[cfg(feature = "proof")]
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

#[test]
fn queued_pieces_join_into_messages_of_at_most_the_cap() {
    let (tx, mut rx) = mpsc::unbounded::<Vec<u8>>();
    for _ in 0..3 {
        tx.unbounded_send(vec![1; 30 << 10]).unwrap();
    }
    tx.unbounded_send(vec![2; 10]).unwrap();
    let cap = plugins::identity_prover().max_message();
    let (mut message, mut held) = (rx.try_recv().unwrap(), None);
    join_ready(&mut rx, &mut message, &mut held, cap);
    assert_eq!(message.len(), 60 << 10);
    let mut message = held.take().unwrap();
    join_ready(&mut rx, &mut message, &mut held, cap);
    assert_eq!(message.len(), (30 << 10) + 10);
    assert!(held.is_none());
    drop(tx);
    assert!(rx.try_recv().is_err());
}
