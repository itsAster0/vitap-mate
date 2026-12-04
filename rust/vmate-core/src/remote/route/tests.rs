use std::fs;
use std::sync::Mutex;

use serde_json::Value;
use vtop_client::client::HopResponse;

use super::*;
use crate::test_edge::{Edge, serve};

#[test]
fn an_expired_otp_is_told_by_its_code() {
    let refused = |code: &str, message: &str| {
        let error = EdgeError::Status {
            code: ServerCode::parse(code),
            message: message.into(),
        };
        match otp_refusal(error) {
            CoreError::OtpRejected { kind, .. } => Some(kind),
            _ => None,
        }
    };
    use vmate_domain::policy::problem::OtpRejection::{Expired, Wrong};
    assert_eq!(refused("otp_expired", "Session timed out"), Some(Expired));
    assert_eq!(refused("authentication_failed", "Invalid OTP"), Some(Wrong));
    // An older engine's.
    assert_eq!(
        refused("authentication_failed", "OTP has expired"),
        Some(Expired)
    );
    assert_eq!(refused("server_error", "OTP has expired"), None);
}

#[test]
fn route_and_proxy_files_keep_their_format() {
    for (route, file) in [
        (Route::Direct, r#"{"route":"direct"}"#),
        (Route::Proxy, r#"{"route":"proxy"}"#),
        (Route::Server, r#"{"route":"server"}"#),
        (Route::Udp, r#"{"route":"udp"}"#),
    ] {
        let stored = Stored {
            route: route.into(),
        };
        assert_eq!(serde_json::to_string(&stored).unwrap(), file);
        let read: Stored = serde_json::from_str(file).unwrap();
        assert_eq!(Route::from(read.route), route);
    }
    let proxy =
        r#"{"server":"https://vmate.aster0.dev","url":"https://proxy.example","fetched":5}"#;
    let read: ProxyUrl = serde_json::from_str(proxy).unwrap();
    assert_eq!(serde_json::to_string(&read).unwrap(), proxy);
}

/// A signed-in core on `route`, its server the test edge.
pub(super) async fn core_on(name: &str, route: Route) -> (Core, Arc<Mutex<Edge>>) {
    let dir = std::env::temp_dir().join(format!("vmate-core-route-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let edge = Arc::new(Mutex::new(Edge::default()));
    fs::write(
        dir.join(crate::remote::edge::SERVER_FILE),
        serve(edge.clone()).await,
    )
    .unwrap();
    let core = Core::for_test(dir);
    consent::tests::signed_in(&core);
    crate::test_edge::keep_token(&core, &core.forwarding_server());
    core.set_route("f".into(), route).unwrap();
    load(&core);
    (core, edge)
}

/// Page `attendance` on `route` with the student saying no.
async fn denied(name: &str, route: Route) -> (Core, Arc<Mutex<Edge>>) {
    let (core, edge) = core_on(name, route).await;
    let gate = consent::tests::no(&core);
    let page = transport::with_flow(
        "f".into(),
        core.server_page::<Value>("attendance", Some("AP1"), &[]),
    )
    .await;
    assert!(page.is_none(), "the phone fetches");
    assert_eq!(gate.asks(), 1);
    (core, edge)
}

#[tokio::test]
async fn server_route_falls_back_to_direct_when_denied() {
    let (_core, edge) = denied("server", Route::Server).await;
    assert!(edge.lock().unwrap().requests.is_empty());
}

#[tokio::test]
async fn denied_route_is_not_skipped() {
    let (core, _edge) = denied("skip", Route::Server).await;
    let status = core.route_status("f".into());
    assert_eq!(status.chosen, Route::Server);
    assert!(status.skipped.is_empty());
    assert!(core.shared.active(Route::Server));
}

#[tokio::test]
async fn udp_never_sends_the_session_when_denied() {
    // No `/v1/udp` for the gateway either.
    let (_core, edge) = denied("udp", Route::Udp).await;
    assert!(edge.lock().unwrap().requests.is_empty());
}

#[tokio::test]
async fn relogin_password_never_leaves_when_denied() {
    let (_core, edge) = denied("relogin", Route::Server).await;
    // A server re-login is the `vtop:login` action; denied, nothing goes at all.
    let edge = edge.lock().unwrap();
    assert!(!edge.requests.iter().any(|r| r.path == "vtop:login"));
    assert!(edge.requests.is_empty());
}

#[tokio::test]
async fn otp_pending_sends_nothing_and_cleared_otp_still_asks() {
    let (core, edge) = core_on("otp-race", Route::Server).await;
    let gate = consent::tests::no(&core);
    let slot = core.current().unwrap();
    slot.write()
        .await
        .begin_otp(crate::OtpVia::Phone, "code".into(), 7);
    let fetch = || {
        transport::with_flow(
            "f".into(),
            core.server_page::<Value>("attendance", Some("AP1"), &[]),
        )
    };
    assert!(fetch().await.is_none());
    assert_eq!(gate.asks(), 0, "nothing to send while the code is pending");
    slot.write().await.mark_signed_in(); // Another flow's code went in.
    assert!(fetch().await.is_none());
    assert_eq!(gate.asks(), 1, "the send after it is asked about");
    assert!(edge.lock().unwrap().requests.is_empty());
}

#[tokio::test]
async fn server_otp_denied_is_consent_denied() {
    let (core, edge) = core_on("otp", Route::Server).await;
    let gate = consent::tests::no(&core);
    let slot = core.current().unwrap();
    let challenge_id = slot
        .write()
        .await
        .begin_otp(crate::OtpVia::Server, "code".into(), 7);
    let sent = core
        .server_otp(&slot, challenge_id, Some("123456"), "f")
        .await;
    assert_eq!(sent, Err(CoreError::ConsentDenied));
    assert_eq!(gate.asks(), 1);
    assert!(edge.lock().unwrap().requests.is_empty());
}

#[tokio::test]
async fn a_server_resend_gives_the_new_code_s_time_and_the_code_goes_on() {
    let (core, edge) = core_on("otp-resend", Route::Server).await;
    let _gate = consent::tests::yes(&core);
    let slot = core.current().unwrap();
    slot.write()
        .await
        .begin_otp(crate::OtpVia::Server, "code".into(), 7);
    let session = SessionState {
        cookies: "JSESSIONID=pending".into(),
        csrf_token: Some("csrf".into()),
        registration_number: None,
        otp_issued_at: Some(1_795_600_800),
        logged_in_at: None,
    };
    edge.lock()
        .unwrap()
        .canned
        .entry("vtop:loginResend".into())
        .or_default()
        .push_back((200, json!({ "status": "otp_required", "session": session })));

    let sent_at = core.resend_otp("login.resend_otp".into()).await;
    assert_eq!(sent_at, Ok(Some(1_795_600_800)));
    {
        let session = slot.read().await;
        assert_eq!(session.otp_sent_at(), Some(1_795_600_800));
        assert!(
            session.server_otp_challenge().is_some(),
            "still waiting for it"
        );
    }

    // The code goes through the engine too, without deadlocking on the session's lock.
    let signed_in = SessionState {
        cookies: "JSESSIONID=live".into(),
        csrf_token: Some("csrf".into()),
        registration_number: Some("22BCE0001".into()),
        otp_issued_at: None,
        logged_in_at: None,
    };
    edge.lock()
        .unwrap()
        .canned
        .entry("vtop:loginOtp".into())
        .or_default()
        .push_back((200, json!({ "status": "ok", "session": signed_in })));
    let submitted = core.submit_otp("login.submit_otp".into(), "123456".into());
    assert_eq!(submitted.await, Ok(()));
    assert!(!slot.read().await.is_awaiting_otp());
}

#[tokio::test]
async fn server_otp_rejects_stale_challenge_and_udp_adopt_clears_otp() {
    let (core, edge) = core_on("otp-stale", Route::Server).await;
    let _gate = consent::tests::yes(&core);
    let slot = core.current().unwrap();
    let first = slot
        .write()
        .await
        .begin_otp(crate::OtpVia::Server, "first".into(), 7);
    // A newer challenge replaces the first before the stale submit lands.
    let _second = slot
        .write()
        .await
        .begin_otp(crate::OtpVia::Server, "second".into(), 8);
    let sent = core.server_otp(&slot, first, Some("123456"), "f").await;
    assert!(
        matches!(
            sent,
            Err(CoreError::OtpRejected {
                kind: vmate_domain::policy::problem::OtpRejection::SignInEnded,
                ..
            })
        ),
        "{sent:?}"
    );
    assert!(edge.lock().unwrap().requests.is_empty());

    // Adopting a UDP-renewed session clears the pending OTP phase.
    let renewed = serde_json::to_string(&SessionState {
        cookies: "JSESSIONID=fresh".into(),
        csrf_token: Some("csrf-fresh".into()),
        registration_number: Some("22BCE0001".into()),
        otp_issued_at: None,
        logged_in_at: Some(core.shared.unix_now().unsigned_abs()),
    })
    .unwrap();
    core.adopt_renewed(&renewed, Some(&slot)).await;
    let session = slot.read().await;
    assert!(!session.is_awaiting_otp());
    assert_eq!(session.logins, 1);
}

/// Answers every hop with 200, or the proxy's JSON 502 when it is down, and keeps its URL.
#[derive(Debug, Default)]
struct Hops {
    urls: Mutex<Vec<String>>,
    /// The proxy's own failure for hops to it.
    proxy_down: bool,
}

impl Transport for Hops {
    fn send(&self, hop: Hop) -> HopFuture<'_> {
        self.urls.lock().unwrap().push(hop.url.clone());
        let down = self.proxy_down && hop.url.starts_with(PROXY);
        Box::pin(async move {
            Ok(if down {
                let json = vec![("content-type".into(), "application/json".into())];
                HopResponse::whole(502, json, hop.url, b"{}".to_vec())
            } else {
                HopResponse::whole(200, Vec::new(), hop.url, Vec::new())
            })
        })
    }
}

const PROXY: &str = "https://proxy.test";

/// Three VTOP hops in one flow on the Proxy route; the URLs they went to. With `yes`, the
/// student says yes; `proxy` is the URL the server gave; the core is returned for its state.
async fn three_hops(yes: bool, proxy: Option<&str>, proxy_down: bool) -> (Vec<String>, Core) {
    let core = Core::for_test(std::env::temp_dir());
    let gate = consent::tests::install(&core, true, !yes);
    {
        let mut state = core.shared.routes();
        state.plan.choose(Route::Proxy);
        state.server = "https://edge.test".into();
        state.proxy = proxy.map(|url| ProxyUrl {
            server: "https://edge.test".into(),
            url: url.into(),
            fetched: core.shared.unix_now(),
        });
    }
    let hops = Arc::new(Hops {
        proxy_down,
        ..Hops::default()
    });
    let routed = Routed(hops.clone(), core.shared.clone());
    transport::with_flow("f".into(), async {
        for _ in 0..3 {
            let hop = Hop {
                method: "GET".into(),
                url: format!("{DEFAULT_BASE_URL}/vtop/content"),
                headers: Vec::new(),
                body: Vec::new(),
                timeout: std::time::Duration::from_secs(1),
                connect_timeout: std::time::Duration::from_secs(1),
                download_to: None,
            };
            let response = routed.send(hop).await.unwrap();
            assert!(
                response.url.starts_with(DEFAULT_BASE_URL),
                "{}",
                response.url
            );
        }
    })
    .await;
    if proxy.is_some() {
        assert_eq!(gate.asks(), 1);
    }
    let urls = hops.urls.lock().unwrap().clone();
    (urls, core)
}

fn skipped(core: &Core) -> Vec<Route> {
    let status = core.shared.routes().plan.status(core.shared.unix_now());
    status.skipped.iter().map(|skip| skip.route).collect()
}

#[tokio::test]
async fn proxy_asks_once_per_flow() {
    let (urls, _core) = three_hops(true, Some(PROXY), false).await;
    assert!(
        urls.iter()
            .all(|url| url.starts_with(&format!("{PROXY}/vtop/")))
    );
}

#[tokio::test]
async fn proxy_denied_goes_straight_to_vtop() {
    let (urls, core) = three_hops(false, Some(PROXY), false).await;
    assert!(urls.iter().all(|url| url.starts_with(DEFAULT_BASE_URL)));
    assert!(skipped(&core).is_empty());
}

#[tokio::test]
async fn a_failed_proxy_is_skipped_for_direct() {
    let (urls, core) = three_hops(true, Some(PROXY), true).await;
    // One try at the proxy, then every hop straight to VTOP.
    assert_eq!(urls.iter().filter(|url| url.starts_with(PROXY)).count(), 1);
    assert_eq!(urls.len(), 4);
    assert_eq!(skipped(&core), [Route::Proxy]);
}

#[tokio::test]
async fn no_proxy_from_the_server_goes_direct() {
    let (urls, core) = three_hops(true, None, false).await;
    assert!(urls.iter().all(|url| url.starts_with(DEFAULT_BASE_URL)));
    // Not skipped: the proxy may just not have been asked for yet.
    assert!(skipped(&core).is_empty());
}

#[test]
fn origins_swap_only_at_the_start() {
    assert_eq!(
        reorigin(
            "https://vtop.vitap.ac.in/vtop/login",
            DEFAULT_BASE_URL,
            PROXY
        ),
        "https://proxy.test/vtop/login"
    );
    assert_eq!(
        reorigin("/vtop/content", PROXY, DEFAULT_BASE_URL),
        "/vtop/content"
    );
}
