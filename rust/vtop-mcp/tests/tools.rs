use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use async_trait::async_trait;
use vtop_client::{SessionState, VtopError};
use vtop_mcp::bridge::{BridgeClient, Identity, SessionSource};
use vtop_mcp::tools::{Caller, with_retry};
use wiremock::matchers::{header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const KEY: &str = "vtm_0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

struct FakeSource {
    sessions: AtomicUsize,
    expires: AtomicUsize,
}

impl FakeSource {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            sessions: AtomicUsize::new(0),
            expires: AtomicUsize::new(0),
        })
    }
}

#[async_trait]
impl SessionSource for FakeSource {
    async fn whoami(&self, _key: &str) -> Result<Option<Identity>, String> {
        Ok(Some(Identity {
            registration_number: "22BCE0001".into(),
            key_label: None,
            semester_id: None,
            outings: false,
            session: false,
        }))
    }

    async fn session(&self, _key: &str, _ip: Option<&str>) -> Result<SessionState, String> {
        self.sessions.fetch_add(1, Ordering::SeqCst);
        Ok(SessionState {
            cookies: "JSESSIONID=x".into(),
            csrf_token: Some("csrf".into()),
            registration_number: Some("22BCE0001".into()),
            otp_issued_at: None,
            logged_in_at: None,
        })
    }

    async fn expire(&self, _key: &str) -> Result<(), String> {
        self.expires.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}

#[tokio::test]
async fn retry_expires_and_retries_once() {
    let source = FakeSource::new();
    let calls = AtomicUsize::new(0);
    let result = with_retry(source.as_ref(), &caller(), |_client| {
        let call = calls.fetch_add(1, Ordering::SeqCst);
        async move {
            if call == 0 {
                Err(VtopError::SessionExpired)
            } else {
                Ok(5)
            }
        }
    })
    .await;
    assert_eq!(result, Ok(5));
    assert_eq!(source.sessions.load(Ordering::SeqCst), 2);
    assert_eq!(source.expires.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn retry_gives_up_after_second_expiry() {
    let source = FakeSource::new();
    let result: Result<(), String> = with_retry(source.as_ref(), &caller(), |_client| async {
        Err(VtopError::SessionExpired)
    })
    .await;
    assert_eq!(result, Err("Your VTOP sign-in expired.".to_string()));
    assert_eq!(source.sessions.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn http_error_gets_a_fresh_session() {
    // VTOP answers 404 for a session it dropped.
    let source = FakeSource::new();
    let calls = AtomicUsize::new(0);
    let result = with_retry(source.as_ref(), &caller(), |_client| {
        let call = calls.fetch_add(1, Ordering::SeqCst);
        async move {
            if call == 0 {
                Err(VtopError::VtopServerError("VTOP returned HTTP 404".into()))
            } else {
                Ok(5)
            }
        }
    })
    .await;
    assert_eq!(result, Ok(5));
    assert_eq!(source.sessions.load(Ordering::SeqCst), 2);
    assert_eq!(source.expires.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn other_errors_are_not_retried() {
    let source = FakeSource::new();
    let result: Result<(), String> = with_retry(source.as_ref(), &caller(), |_client| async {
        Err(VtopError::NetworkError)
    })
    .await;
    assert_eq!(result, Err("Network connection error".to_string()));
    assert_eq!(source.expires.load(Ordering::SeqCst), 0);
}

fn caller() -> Caller {
    Caller {
        key: KEY.into(),
        ip: None,
    }
}

fn client(server: &MockServer) -> BridgeClient {
    BridgeClient::new(
        vtop_client::client::https_client(&[]).build().unwrap(),
        server.uri(),
    )
}

#[tokio::test]
async fn ready_session_uses_the_callers_key() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/session"))
        .and(header("authorization", format!("Bearer {KEY}").as_str()))
        .respond_with(ResponseTemplate::new(200).set_body_json(
            serde_json::json!({ "status": "ready", "session": { "cookies": "A=1" }, "cookies": [] }),
        ))
        .mount(&server)
        .await;
    assert_eq!(
        client(&server).session(KEY, None).await.unwrap().cookies,
        "A=1"
    );
}

#[tokio::test]
async fn a_session_request_states_the_callers_address_with_the_internal_token() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/session"))
        .and(header("x-vtop-asker-ip", "198.51.100.4"))
        .and(header("x-vtop-internal", "internal-token"))
        .respond_with(ResponseTemplate::new(200).set_body_json(
            serde_json::json!({ "status": "ready", "session": { "cookies": "A=1" }, "cookies": [] }),
        ))
        .mount(&server)
        .await;
    let stated = client(&server).with_internal_token("internal-token".into());
    assert_eq!(
        stated
            .session(KEY, Some("198.51.100.4"))
            .await
            .unwrap()
            .cookies,
        "A=1"
    );
    // Without the token it states nothing.
    let plain = client(&server).session(KEY, Some("198.51.100.4")).await;
    assert!(plain.is_err());
    // Without an address it still proves our engine asks, so Convex serves the read tools.
    assert!(stated.session(KEY, None).await.is_err());
    let sent = server.received_requests().await.unwrap();
    assert!(sent[1].headers.get("x-vtop-asker-ip").is_none());
    assert!(sent[1].headers.get("x-vtop-internal").is_none());
    assert_eq!(
        sent[2].headers.get("x-vtop-internal").unwrap(),
        "internal-token"
    );
    assert!(sent[2].headers.get("x-vtop-asker-ip").is_none());
}

#[tokio::test]
async fn pending_session_is_polled_until_ready() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/session"))
        .respond_with(ResponseTemplate::new(202).set_body_json(
            serde_json::json!({ "status": "pending", "requestId": "r1", "pollAfterMs": 10 }),
        ))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v1/session/requests/r1"))
        .respond_with(
            ResponseTemplate::new(202).set_body_json(serde_json::json!({ "status": "pending" })),
        )
        .up_to_n_times(2)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v1/session/requests/r1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(
            serde_json::json!({ "status": "ready", "session": { "cookies": "A=phone" } }),
        ))
        .mount(&server)
        .await;
    assert_eq!(
        client(&server).session(KEY, None).await.unwrap().cookies,
        "A=phone"
    );
}

#[tokio::test]
async fn pending_error_surfaces() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(202).set_body_json(
            serde_json::json!({ "status": "pending", "requestId": "r1", "pollAfterMs": 10 }),
        ))
        .mount(&server)
        .await;
    Mock::given(method("GET")).respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
        "status": "error", "code": "phone_unreachable", "error": "phone_unreachable: Open VITAP Mate → Connected apps → Reconnect this phone."
    }))).mount(&server).await;
    let error = client(&server).session(KEY, None).await.unwrap_err();
    assert!(error.starts_with("phone_unreachable"), "{error}");
}

#[tokio::test]
async fn expired_request_is_phone_timeout() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(202).set_body_json(
            serde_json::json!({ "status": "pending", "requestId": "r1", "pollAfterMs": 10 }),
        ))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .respond_with(
            ResponseTemplate::new(410)
                .set_body_json(serde_json::json!({ "code": "request_expired", "error": "x" })),
        )
        .mount(&server)
        .await;
    let error = client(&server).session(KEY, None).await.unwrap_err();
    assert_eq!(error, vtop_mcp::bridge::PHONE_TIMEOUT_ERROR);
}

#[tokio::test]
async fn whoami_maps_401_to_unknown() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/whoami"))
        .and(header("authorization", format!("Bearer {KEY}").as_str()))
        .respond_with(ResponseTemplate::new(200).set_body_json(
            serde_json::json!({ "registrationNumber": "22BCE0001", "keyLabel": "My laptop", "semesterId": "AP2026272", "keyOutings": true, "keySession": true }),
        ))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v1/whoami"))
        .respond_with(
            ResponseTemplate::new(401)
                .set_body_json(serde_json::json!({ "code": "key_unknown", "error": "x" })),
        )
        .mount(&server)
        .await;
    assert_eq!(
        client(&server).whoami(KEY).await.unwrap(),
        Some(Identity {
            registration_number: "22BCE0001".into(),
            key_label: Some("My laptop".into()),
            semester_id: Some("AP2026272".into()),
            outings: true,
            session: true,
        })
    );
    assert_eq!(client(&server).whoami("vtm_other").await.unwrap(), None);
}

/// Idempotent `GET` calls retry once after a waking 502 without a bridge error body.
#[tokio::test]
async fn bridge_client_retries_once_after_a_502() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/whoami"))
        .respond_with(ResponseTemplate::new(502))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v1/whoami"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(serde_json::json!({ "registrationNumber": "22BCE0001" })),
        )
        .mount(&server)
        .await;
    assert_eq!(
        client(&server)
            .whoami(KEY)
            .await
            .unwrap()
            .unwrap()
            .registration_number,
        "22BCE0001"
    );
    assert_eq!(server.received_requests().await.unwrap().len(), 2);
}

#[tokio::test]
async fn expire_posts_with_the_key() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/session/expire"))
        .and(header("authorization", format!("Bearer {KEY}").as_str()))
        .respond_with(ResponseTemplate::new(204))
        .expect(1)
        .mount(&server)
        .await;
    client(&server).expire(KEY).await.unwrap();
}

#[test]
fn instructions_explain_the_tools_to_an_agent() {
    use rmcp::ServerHandler;
    let tools = vtop_mcp::tools::VtopTools::new(FakeSource::new());
    let instructions = tools.get_info().instructions.unwrap_or_default();
    for needle in [
        "get_semesters",
        "marked current",
        "get_session",
        "confirmation code",
        "never confirm",
        "get_outing_pass",
        "get_course_file",
        "newest first",
        "get_courses",
        "get_course_detail",
        "DD/MM/YYYY",
        "IST",
        "embedded course",
        "FFCS",
        "Common questions",
        "no fixed limit",
        "75%",
        "Lab FATs",
        "theory classes that day",
        "theory and lab separately",
        "OD counts as present",
        "no classes run on CAT days",
        "before each CAT",
        "counts once",
        "Sunday",
        "Saturday is usually a class day",
        "L slots",
        "relative",
        "re-register",
        "credit-weighted",
        "improve the grade",
        "re-FAT",
        "Faculty names",
        "74.5%",
        "can miss",
        "100 minutes",
        "summer semester",
        "lab FAT 40",
        "8:30 pm",
        "40% in the FAT",
        "weekend outing",
        "biometric",
        "holidays",
        "get_academic_calendar",
        "phone_unreachable",
        "key_unknown",
        "rate_limited",
        "wait",
    ] {
        assert!(
            instructions.contains(needle),
            "missing {needle:?} in {instructions}"
        );
    }
}

fn semesters() -> vtop_client::types::SemesterData {
    vtop_client::types::SemesterData {
        semesters: ["AP2026273", "AP2026272", "AP2025264"]
            .iter()
            .map(|id| vtop_client::types::SemesterInfo {
                id: id.to_string(),
                name: format!("Semester {id}"),
            })
            .collect(),
        update_time: 0,
    }
}

#[test]
fn the_apps_semester_is_marked_current() {
    let value = vtop_mcp::tools::mark_current(semesters(), Some("AP2026272"));
    assert_eq!(value["current_semester_id"], "AP2026272");
    let flags: Vec<bool> = value["semesters"]
        .as_array()
        .unwrap()
        .iter()
        .map(|semester| semester["current"] == true)
        .collect();
    assert_eq!(flags, [false, true, false]);

    let named = vtop_client::types::SemesterData {
        semesters: vec![vtop_client::types::SemesterInfo {
            id: "AP2025265".into(),
            name: "Winter Semester 2025-26 Freshers".into(),
        }],
        update_time: 0,
    };
    let parsed = vtop_mcp::tools::mark_current(named, None);
    assert_eq!(parsed["semesters"][0]["season"], "Winter");
    assert_eq!(parsed["semesters"][0]["year"], "2025-26");
    assert_eq!(parsed["semesters"][0]["note"], "Freshers");
}

#[test]
fn without_the_apps_semester_the_newest_is_current() {
    for missing in [None, Some("AP1999999")] {
        let value = vtop_mcp::tools::mark_current(semesters(), missing);
        assert_eq!(value["current_semester_id"], "AP2026273", "{missing:?}");
        assert_eq!(value["semesters"][0]["current"], true);
    }
}

#[test]
fn a_session_becomes_browser_cookies() {
    let value = vtop_mcp::tools::browser_session("JSESSIONID=abc; SERVERID=s1;  ; bad");
    assert_eq!(value["url"], "https://vtop.vitap.ac.in/vtop/content");
    assert_eq!(value["cookie_header"], "JSESSIONID=abc; SERVERID=s1");
    assert_eq!(
        value["cookies"],
        serde_json::json!([
            { "name": "JSESSIONID", "value": "abc", "domain": "vtop.vitap.ac.in", "path": "/",
              "secure": true, "httpOnly": true },
            { "name": "SERVERID", "value": "s1", "domain": "vtop.vitap.ac.in", "path": "/",
              "secure": true, "httpOnly": true }
        ])
    );
}

#[tokio::test]
async fn bridge_calls_say_they_come_from_mcp() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/session/expire"))
        .and(header("x-vtop-client", "mcp"))
        .respond_with(ResponseTemplate::new(204))
        .expect(1)
        .mount(&server)
        .await;
    client(&server).expire(KEY).await.unwrap();
}

#[test]
fn biometric_range_lists_each_day_across_a_month_end() {
    use vtop_mcp::tools::biometric_days;
    let days: Vec<String> = biometric_days("30/12/2026", "02/01/2027")
        .unwrap()
        .iter()
        .map(|day| day.as_str().to_string())
        .collect();
    assert_eq!(
        days,
        ["30/12/2026", "31/12/2026", "01/01/2027", "02/01/2027"]
    );
    assert_eq!(biometric_days("29/02/2024", "29/02/2024").unwrap().len(), 1);
    assert!(biometric_days("02/01/2027", "01/01/2027").is_err());
    assert!(biometric_days("01/01/2027", "14/01/2027").is_ok());
    assert!(biometric_days("01/01/2027", "15/01/2027").is_err());
}

#[test]
fn a_confirmation_only_fits_the_request_and_key_it_was_given_for() {
    use vtop_mcp::outings::{check_confirmation, new_confirmation};
    let fields = ["Vijayawada", "home", "11-Oct-2026", "09:00"];
    let code = new_confirmation(KEY, "apply_general_outing", &fields);
    assert!(check_confirmation(&code, KEY, "apply_general_outing", &fields).is_ok());
    let changed = ["Guntur", "home", "11-Oct-2026", "09:00"];
    assert!(check_confirmation(&code, KEY, "apply_general_outing", &changed).is_err());
    assert!(check_confirmation(&code, "vtm_other", "apply_general_outing", &fields).is_err());
    assert!(check_confirmation(&code, KEY, "cancel_outing", &fields).is_err());
    assert!(check_confirmation("yes", KEY, "apply_general_outing", &fields).is_err());
    let lapsed = format!("1-{}", code.split_once('-').unwrap().1);
    assert!(check_confirmation(&lapsed, KEY, "apply_general_outing", &fields).is_err());
}
