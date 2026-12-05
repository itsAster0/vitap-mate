use super::*;
use crate::Parts;
use crate::config::Config;
use crate::fakes::{FakeLogin, FakeRefresher, FakeVerifier, STALE_OTP, session as cookies_session};
use axum::body::Body;
use axum::http::Request;
use http_body_util::BodyExt;
use serde_json::Value;
use std::sync::atomic::Ordering;
use tower::ServiceExt;

const RELAY: &str = "relay-secret-relay-secret-relay-secret";
const WRONG: &str = "wrong-secret-wrong-secret-wrong-secret";
const REG: &str = "22BCE0001";

fn engine_app(login: FakeLogin) -> (axum::Router, Arc<AppState>) {
    engine_app_with(Arc::new(login), Arc::default())
}

fn engine_app_with(
    login: Arc<FakeLogin>,
    gmail: Arc<FakeRefresher>,
) -> (axum::Router, Arc<AppState>) {
    let config = Config::from_lookup(|name| match name {
        "VAULT_KEY" => Some("AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=".into()),
        "CONVEX_URL" => Some("https://edge.example".into()),
        "INTERNAL_TOKEN" => Some(RELAY.into()),
        "OTP_WAIT_SECS" => Some("2".into()),
        "PORT" => Some("8080".into()),
        _ => None,
    })
    .unwrap();
    let state = Arc::new(AppState::new(
        config,
        Parts {
            forwarded_login: login,
            verifier: Arc::new(FakeVerifier),
            gmail,
        },
    ));
    (crate::router(state.clone()), state)
}

async fn post(app: &axum::Router, uri: &str, auth: &str, body: Value) -> (StatusCode, Value) {
    let request = Request::builder()
        .method("POST")
        .uri(uri)
        .header("content-type", "application/json")
        .header("authorization", format!("Bearer {auth}"))
        .body(Body::from(body.to_string()))
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

#[tokio::test]
async fn every_route_needs_the_shared_secret() {
    let (app, _) = engine_app(FakeLogin::default());
    for uri in [
        vmate_shared::engine::SESSION,
        vmate_shared::engine::SEAL,
        vmate_shared::engine::LOGIN,
        vmate_shared::engine::MCP_EVICT,
        vmate_shared::engine::MAIL_OWNER,
    ] {
        let (status, _) = post(&app, uri, "wrong", json!({})).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{uri}");
    }
}

#[tokio::test]
async fn fresh_cookies_name_their_owner_and_come_back_sealed() {
    let (app, state) = engine_app(FakeLogin::default());
    let (status, body) = post(
        &app,
        vmate_shared::engine::SESSION,
        RELAY,
        json!({"cookies": "REG=23abc4567"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["status"], "valid");
    assert_eq!(body["registrationNumber"], "23ABC4567");
    assert_eq!(body["cookies"], "REG=23abc4567");
    assert_eq!(
        body["ownerHash"],
        owner_hash(&state.config.vault_key, "23ABC4567")
    );

    // The sealed copy checks out for that account only.
    let sealed = body["sealedSession"].as_str().unwrap();
    let (_, body) = post(
        &app,
        vmate_shared::engine::SESSION,
        RELAY,
        json!({"sealedSession": sealed, "account": "23ABC4567"}),
    )
    .await;
    assert_eq!(body["status"], "valid");
    assert_eq!(body["cookies"], "REG=23abc4567");
    let (_, body) = post(
        &app,
        vmate_shared::engine::SESSION,
        RELAY,
        json!({"sealedSession": sealed, "account": "24MIC0000"}),
    )
    .await;
    assert_eq!(body["status"], "expired");
    assert!(body.get("cookies").is_none());
}

#[tokio::test]
async fn session_check_omits_sealed_session_when_seal_is_false() {
    let (app, state) = engine_app(FakeLogin::default());
    let (status, body) = post(
        &app,
        vmate_shared::engine::SESSION,
        RELAY,
        json!({"cookies": "REG=23abc4567", "seal": false}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["status"], "valid");
    assert_eq!(body["registrationNumber"], "23ABC4567");
    assert_eq!(body["cookies"], "REG=23abc4567");
    assert_eq!(
        body["ownerHash"],
        owner_hash(&state.config.vault_key, "23ABC4567")
    );
    assert!(body.get("sealedSession").is_none());

    // Explicit `seal: true` still returns `sealedSession`.
    let (status, body) = post(
        &app,
        vmate_shared::engine::SESSION,
        RELAY,
        json!({"cookies": "REG=23abc4567", "seal": true}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(body["sealedSession"].is_string());
}

#[tokio::test]
async fn mcp_evict_route_requires_internal_token_and_drops_cached_sessions() {
    use async_trait::async_trait;
    use std::sync::atomic::AtomicUsize;
    use std::time::Duration;
    use vtop_mcp::bridge::{CachedSessions, Identity, SessionSource};

    #[derive(Default)]
    struct StubSource {
        sessions: AtomicUsize,
    }

    #[async_trait]
    impl SessionSource for StubSource {
        async fn whoami(&self, _key: &str) -> Result<Option<Identity>, String> {
            Ok(Some(Identity {
                registration_number: REG.into(),
                key_label: None,
                semester_id: None,
                outings: false,
                session: false,
            }))
        }
        async fn session(&self, key: &str, _ip: Option<&str>) -> Result<SessionState, String> {
            let n = self.sessions.fetch_add(1, Ordering::SeqCst);
            Ok(cookies_session(&format!("{key}-{n}")))
        }
        async fn expire(&self, _key: &str) -> Result<(), String> {
            Ok(())
        }
    }

    let inner = Arc::new(StubSource::default());
    let sessions = Arc::new(CachedSessions::new(inner.clone(), Duration::from_secs(300)));
    let (_mcp, evictor) =
        vtop_mcp::mcp_router_with_evictor(sessions.clone(), Duration::from_secs(300));
    let config = Config::from_lookup(|name| match name {
        "VAULT_KEY" => Some("AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=".into()),
        "CONVEX_URL" => Some("https://edge.example".into()),
        "INTERNAL_TOKEN" => Some(RELAY.into()),
        "OTP_WAIT_SECS" => Some("2".into()),
        "PORT" => Some("8080".into()),
        _ => None,
    })
    .unwrap();
    let state = Arc::new(
        AppState::new(
            config,
            Parts {
                forwarded_login: Arc::new(FakeLogin::default()),
                verifier: Arc::new(FakeVerifier),
                gmail: Arc::new(FakeRefresher::default()),
            },
        )
        .with_mcp_evictor(evictor),
    );
    let app = crate::router(state);

    // Populate the RAM cache for two keys.
    let s1 = sessions.session("vtm_key1", None).await.unwrap();
    let s2 = sessions.session("vtm_key2", None).await.unwrap();
    assert_eq!(sessions.session("vtm_key1", None).await.unwrap(), s1);
    assert_eq!(inner.sessions.load(Ordering::SeqCst), 2);

    // Wrong token is rejected.
    let (status, _) = post(
        &app,
        vmate_shared::engine::MCP_EVICT,
        WRONG,
        json!({"keyHashes": [tokens::hash("vtm_key1")]}),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // Internal token evicts only the named key hash.
    let (status, body) = post(
        &app,
        vmate_shared::engine::MCP_EVICT,
        RELAY,
        json!({"keyHashes": [tokens::hash("vtm_key1")]}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["evicted"], 1);

    assert_eq!(sessions.session("vtm_key2", None).await.unwrap(), s2);
    assert_ne!(sessions.session("vtm_key1", None).await.unwrap(), s1);
    assert_eq!(inner.sessions.load(Ordering::SeqCst), 3);
}

/// Convex asks for a proved regno's owner hash: the same hash the session check gives, so the
/// accounts' stored hashes keep matching.
#[tokio::test]
async fn a_proved_regno_gets_the_owner_hash_of_its_sessions() {
    let (app, state) = engine_app(FakeLogin::default());
    let ask = |regno: &str| json!({ "registrationNumber": regno });
    let (status, body) = post(&app, OWNER_HASH, RELAY, ask(" 23abc4567 ")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body["ownerHash"],
        owner_hash(&state.config.vault_key, "23ABC4567")
    );
    // Pinned for the all-zero test key, as Convex stores it.
    assert_eq!(
        body["ownerHash"],
        "943f2cf09a99e88ac7f3a1da32010f9709b1cf3b523708eabe6dc7eeaab5cd62"
    );
    assert_eq!(
        post(&app, OWNER_HASH, RELAY, ask(" ")).await.0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        post(&app, OWNER_HASH, WRONG, ask("23ABC4567")).await.0,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn dead_and_unreachable_sessions() {
    let (app, state) = engine_app(FakeLogin::default());
    let (_, body) = post(
        &app,
        vmate_shared::engine::SESSION,
        RELAY,
        json!({"cookies": "JSESSIONID=x"}),
    )
    .await;
    assert_eq!(body["status"], "expired");
    // Fresh cookies VTOP cannot be asked about are not vouched for.
    let (_, body) = post(
        &app,
        vmate_shared::engine::SESSION,
        RELAY,
        json!({"cookies": "REG=A; down"}),
    )
    .await;
    assert_eq!(body["status"], "unknown");
    assert!(body.get("cookies").is_none());
    // A cached one is handed back as it is, with its CSRF token.
    let mut cached = cookies_session("REG=A; down");
    cached.csrf_token = Some("csrf-1".into());
    let sealed = state.accounts_sealer().seal_json("accounts/A", &cached);
    let (_, body) = post(
        &app,
        vmate_shared::engine::SESSION,
        RELAY,
        json!({"sealedSession": sealed, "account": "a"}),
    )
    .await;
    assert_eq!(body["status"], "unknown");
    assert_eq!(body["cookies"], "REG=A; down");
    assert_eq!(body["csrfToken"], "csrf-1");
    let (status, _) = post(&app, vmate_shared::engine::SESSION, RELAY, json!({})).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

async fn sealed_vault(app: &axum::Router, account: &str) -> String {
    let (status, body) = post(
        app,
        vmate_shared::engine::SEAL,
        RELAY,
        json!({"account": account, "username": "student123", "password": "pw"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    body["sealedVault"].as_str().unwrap().to_string()
}

/// One sign-in step; the outcome when it is done.
async fn step(app: &axum::Router, body: Value) -> Value {
    let (status, body) = post(app, vmate_shared::engine::LOGIN, RELAY, body).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body
}

fn done(body: Value) -> LoginOutcome {
    serde_json::from_value(body).expect("a finished sign-in")
}

#[tokio::test]
async fn a_forwarded_sign_in_stops_at_the_otp_and_resumes_with_the_mail() {
    let login = Arc::new(FakeLogin::default());
    let (app, state) = engine_app_with(login.clone(), Arc::default());
    let vault = sealed_vault(&app, REG).await;
    let waiting = step(
        &app,
        json!({"account": REG, "sealedVault": vault, "forwarding": true}),
    )
    .await;
    assert_eq!(waiting["status"], "otp_needed");
    // VTOP mailed the code at 1000 (the fake's clock); its clock may run behind.
    assert_eq!(waiting["since"], 1_000 - CLOCK_SLACK_SECS);
    let resume = |waiting: &Value, code: &str| json!({"account": REG, "sealedState": waiting["sealedState"], "otp": code});
    // An older mail's code leaves it waiting, and is not sent twice.
    let again = step(&app, resume(&waiting, STALE_OTP)).await;
    assert_eq!(again["status"], "otp_needed");
    let calls = login.calls();
    let again = step(&app, resume(&again, STALE_OTP)).await;
    assert_eq!(
        (again["status"].as_str(), login.calls()),
        (Some("otp_needed"), calls)
    );
    let LoginOutcome::Ok {
        cookies,
        sealed_session,
        ..
    } = done(step(&app, resume(&again, "123456")).await)
    else {
        panic!("not signed in");
    };
    assert_eq!(cookies, "JSESSIONID=fresh");
    let opened: SessionState = state
        .accounts_sealer()
        .open_json(&format!("accounts/{REG}"), &sealed_session)
        .unwrap();
    assert_eq!(opened.cookies, "JSESSIONID=fresh");
    // The waiting sign-in opens for its own account only, and emits a structured error code.
    let theirs =
        json!({"account": "23ABC4567", "sealedState": waiting["sealedState"], "otp": "123456"});
    assert!(matches!(
        done(step(&app, theirs).await),
        LoginOutcome::Failed {
            code: Some(code),
            reason
        } if code == "login_expired" && !reason.contains("login_expired:")
    ));
    for bad in [
        json!({"account": REG}),
        json!({"account": "", "sealedVault": vault}),
        json!({"account": REG, "sealedVault": vault, "sealedState": waiting["sealedState"], "otp": "123456"}),
    ] {
        let (status, _) = post(&app, vmate_shared::engine::LOGIN, RELAY, bad).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }
}

#[test]
fn login_stepped_wire_roundtrips_every_variant() {
    let cases = [
        (
            LoginStepped::Ok {
                cookies: "JSESSIONID=a".into(),
                sealed_session: "s".into(),
                csrf_token: Some("c".into()),
            },
            json!({"status": "ok", "cookies": "JSESSIONID=a", "sealedSession": "s", "csrfToken": "c"}),
        ),
        (
            LoginStepped::Ok {
                cookies: "JSESSIONID=a".into(),
                sealed_session: "s".into(),
                csrf_token: None,
            },
            json!({"status": "ok", "cookies": "JSESSIONID=a", "sealedSession": "s"}),
        ),
        (
            LoginStepped::InvalidCredentials,
            json!({"status": "invalid_credentials"}),
        ),
        (
            LoginStepped::VaultUnusable,
            json!({"status": "vault_unusable"}),
        ),
        (
            LoginStepped::ForwardingRequired,
            json!({"status": "forwarding_required"}),
        ),
        (
            LoginStepped::GmailRevoked {
                sealed_vault: "v".into(),
            },
            json!({"status": "gmail_revoked", "sealedVault": "v"}),
        ),
        (
            LoginStepped::Failed {
                code: Some("otp_not_found".into()),
                reason: "the OTP mail did not arrive".into(),
            },
            json!({"status": "failed", "code": "otp_not_found", "reason": "the OTP mail did not arrive"}),
        ),
        (
            LoginStepped::Failed {
                code: None,
                reason: "legacy".into(),
            },
            json!({"status": "failed", "reason": "legacy"}),
        ),
        (
            LoginStepped::OtpNeeded {
                sealed_state: "st".into(),
                since: 1234,
            },
            json!({"status": "otp_needed", "sealedState": "st", "since": 1234}),
        ),
    ];
    for (variant, expected) in cases {
        let wire = serde_json::to_value(&variant).unwrap();
        assert_eq!(wire, expected);
        let decoded: LoginStepped = serde_json::from_value(wire).unwrap();
        assert!(decoded == variant);
    }
}

#[tokio::test]
async fn rejected_and_foreign_credentials() {
    let (app, _) = engine_app(FakeLogin::answering(Err(LoginError::InvalidCredentials)));
    let vault = sealed_vault(&app, REG).await;
    let body = json!({"account": REG, "sealedVault": vault, "forwarding": true});
    assert!(done(step(&app, body).await) == LoginOutcome::InvalidCredentials);

    // Credentials sealed for one account do not open for another, and
    // ones that sign in someone else are not used.
    let (app, _) = engine_app(FakeLogin::default());
    let other = sealed_vault(&app, "23ABC4567").await;
    let body = json!({"account": REG, "sealedVault": other, "forwarding": true});
    assert!(done(step(&app, body).await) == LoginOutcome::VaultUnusable);
    let waiting = step(
        &app,
        json!({"account": "23ABC4567", "sealedVault": other, "forwarding": true}),
    )
    .await;
    let body =
        json!({"account": "23ABC4567", "sealedState": waiting["sealedState"], "otp": "123456"});
    assert!(done(step(&app, body).await) == LoginOutcome::VaultUnusable);
}

#[tokio::test]
async fn owner_check_names_the_owner_by_hash() {
    let (app, state) = engine_app(FakeLogin::default());
    let (status, body) = post(
        &app,
        vmate_shared::engine::MAIL_OWNER,
        RELAY,
        json!({"cookies": "REG=23abc4567"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body["ownerHash"],
        owner_hash(&state.config.vault_key, "23ABC4567")
    );
    assert_eq!(body["registrationNumber"], "23ABC4567");
    let (status, _) = post(
        &app,
        vmate_shared::engine::MAIL_OWNER,
        RELAY,
        json!({"cookies": "JSESSIONID=x"}),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn old_vaults_keep_their_gmail_grant() {
    let (_, state) = engine_app(FakeLogin::default());
    let old = json!({"username": "u", "password": "p",
        "gmail": {"refresh_token": "r", "client_id": "c"}});
    let sealed = state.accounts_sealer().seal_json("accounts/A", &old);
    let vault: Vault = state
        .accounts_sealer()
        .open_json("accounts/A", &sealed)
        .unwrap();
    assert_eq!(
        (vault.username.as_str(), vault.password.as_str()),
        ("u", "p")
    );
    let grant = vault.gmail.unwrap();
    assert_eq!(
        (grant.refresh_token.as_str(), grant.client_id.as_str()),
        ("r", "c")
    );
}

async fn gmail_vault(app: &axum::Router, gmail: Value) -> String {
    let (status, body) = post(
        app,
        vmate_shared::engine::SEAL,
        RELAY,
        json!({"account": REG, "username": "student123", "password": "pw", "gmail": gmail}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    body["sealedVault"].as_str().unwrap().to_string()
}

fn opened(state: &AppState, sealed: &str) -> Vault {
    state
        .accounts_sealer()
        .open_json(&format!("accounts/{REG}"), sealed)
        .unwrap()
}

#[tokio::test]
async fn gmail_access_is_sealed_with_the_credentials() {
    let (app, state) = engine_app(FakeLogin::default());
    let sealed = gmail_vault(
        &app,
        json!({"refreshToken": " r ", "clientId": "c", "clientSecret": "s", "deleteAfterReading": true}),
    )
    .await;
    let grant = opened(&state, &sealed).gmail.unwrap();
    assert_eq!(grant.refresh_token, "r");
    assert_eq!(grant.client_secret.as_deref(), Some("s"));
    assert!(grant.delete_after_reading);
    // A grant without a token is not kept.
    let sealed = gmail_vault(&app, json!({"refreshToken": "", "clientId": "c"})).await;
    assert!(opened(&state, &sealed).gmail.is_none());
}

async fn sign_in_once(
    login: Arc<FakeLogin>,
    gmail: Arc<FakeRefresher>,
    grant: Option<Value>,
    forwarding: bool,
) -> (Value, Arc<AppState>) {
    let (app, state) = engine_app_with(login, gmail);
    let vault = match grant {
        Some(grant) => gmail_vault(&app, grant).await,
        None => sealed_vault(&app, REG).await,
    };
    let body = json!({"account": REG, "sealedVault": vault, "forwarding": forwarding});
    (step(&app, body).await, state)
}

#[tokio::test]
async fn without_forwarding_gmail_reads_the_otp() {
    let gmail = Arc::new(FakeRefresher::default());
    let login = Arc::new(FakeLogin::answering(Err(LoginError::InvalidCredentials)));
    let (outcome, _) = sign_in_once(
        login.clone(),
        gmail.clone(),
        Some(json!({"refreshToken": "r", "clientId": "c"})),
        false,
    )
    .await;
    assert!(done(outcome) == LoginOutcome::InvalidCredentials);
    assert_eq!(gmail.calls.load(Ordering::SeqCst), 1);
    assert_eq!(login.calls(), 1);
}

#[tokio::test]
async fn forwarding_comes_before_gmail() {
    let gmail = Arc::new(FakeRefresher::default());
    let (outcome, _) = sign_in_once(
        Arc::new(FakeLogin::default()),
        gmail.clone(),
        Some(json!({"refreshToken": "r", "clientId": "c"})),
        true,
    )
    .await;
    assert_eq!(outcome["status"], "otp_needed");
    assert_eq!(gmail.calls.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn gmail_picked_on_the_phone_skips_forwarding() {
    let gmail = Arc::new(FakeRefresher::default());
    let login = Arc::new(FakeLogin::answering(Err(LoginError::InvalidCredentials)));
    let (app, state) = engine_app_with(login.clone(), gmail.clone());
    let (_, body) = post(
        &app,
        vmate_shared::engine::SEAL,
        RELAY,
        json!({"account": REG, "username": "student123", "password": "pw", "otp": "gmail",
            "gmail": {"refreshToken": "r", "clientId": "c"}}),
    )
    .await;
    let vault = body["sealedVault"].as_str().unwrap();
    assert_eq!(opened(&state, vault).otp, Some(OtpMethod::Gmail));
    let body = json!({"account": REG, "sealedVault": vault, "forwarding": true});
    assert!(done(step(&app, body).await) == LoginOutcome::InvalidCredentials);
    assert_eq!(gmail.calls.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn revoked_gmail_access_is_dropped_and_the_password_kept() {
    let login = Arc::new(FakeLogin::default());
    let (outcome, state) = sign_in_once(
        login.clone(),
        Arc::new(FakeRefresher {
            revoked: true,
            ..FakeRefresher::default()
        }),
        Some(json!({"refreshToken": "r", "clientId": "c"})),
        false,
    )
    .await;
    let LoginOutcome::GmailRevoked { sealed_vault } = done(outcome) else {
        panic!("not revoked");
    };
    let vault = opened(&state, &sealed_vault);
    assert_eq!(
        (vault.username.as_str(), vault.password.as_str()),
        ("student123", "pw")
    );
    assert!(vault.gmail.is_none());
    // VTOP was not asked: it would have mailed an OTP nobody reads.
    assert_eq!(login.calls(), 0);
}

#[tokio::test]
async fn neither_forwarding_nor_gmail_means_no_server_sign_in() {
    let login = Arc::new(FakeLogin::default());
    let (outcome, _) = sign_in_once(login.clone(), Arc::default(), None, false).await;
    assert!(done(outcome) == LoginOutcome::ForwardingRequired);
    assert_eq!(login.calls(), 0);
}

#[tokio::test]
async fn answers_are_brotli_for_callers_that_take_it() {
    let (app, _) = engine_app(FakeLogin::default());
    let request = Request::builder()
        .method("POST")
        .uri(vmate_shared::engine::SESSION)
        .header("content-type", "application/json")
        .header("authorization", format!("Bearer {RELAY}"))
        .header("accept-encoding", "br, gzip")
        .body(Body::from(
            json!({ "cookies": cookies_session(REG) }).to_string(),
        ))
        .unwrap();
    let response = app.oneshot(request).await.unwrap();
    assert_eq!(response.headers()["content-encoding"], "br");
}

thread_local! {
    /// What this thread's log lines are written into, while a test reads them.
    static CAPTURED: std::cell::RefCell<Option<Vec<u8>>> = const { std::cell::RefCell::new(None) };
}

/// Writes into this thread's `CAPTURED`, if it is capturing.
struct ThreadCapture;

impl std::io::Write for ThreadCapture {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        CAPTURED.with_borrow_mut(|captured| {
            if let Some(buffer) = captured {
                buffer.extend_from_slice(bytes);
            }
        });
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// The access line of one `/healthz` call with these headers, as logged.
///
/// One global subscriber rather than a scoped one per test: a scoped one
/// races the other tests' threads, which cache the access callsite as off
/// while no subscriber is set. The test runtime runs on this thread, so the
/// thread-local buffer gets exactly this call's lines.
async fn access_line(headers: &[(&str, &str)]) -> String {
    static GLOBAL: std::sync::Once = std::sync::Once::new();
    GLOBAL.call_once(|| {
        let subscriber = tracing_subscriber::fmt()
            .with_ansi(false)
            .with_writer(|| ThreadCapture)
            .finish();
        tracing::subscriber::set_global_default(subscriber)
            .expect("no other test sets a global subscriber");
    });
    CAPTURED.with_borrow_mut(|captured| *captured = Some(Vec::new()));
    let (app, _) = engine_app(FakeLogin::default());
    let mut request = Request::builder().uri("/healthz");
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let response = app
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = CAPTURED.with_borrow_mut(Option::take).unwrap_or_default();
    String::from_utf8(bytes).unwrap()
}

#[tokio::test]
async fn access_line_carries_the_callers_flow_and_regno() {
    let line = access_line(&[("x-vtop-flow", "sync-3f2a:1"), ("x-vtop-regno", REG)]).await;
    assert!(
        line.contains(&format!("request{{flow=sync-3f2a:1 regno={REG}}}")),
        "{line}"
    );
    assert!(line.contains("GET /healthz 200"), "{line}");
}

#[tokio::test]
async fn trace_headers_that_are_not_short_and_plain_are_left_out() {
    let long = "f".repeat(65);
    let line = access_line(&[("x-vtop-flow", &long), ("x-vtop-regno", "22BCE 0001\"")]).await;
    assert!(!line.contains("flow="), "{line}");
    assert!(!line.contains("regno="), "{line}");
    assert!(line.contains("GET /healthz 200"), "{line}");
}

#[test]
fn trace_value_takes_only_short_plain_values() {
    let value = |text: &str| axum::http::HeaderValue::from_str(text).unwrap();
    assert_eq!(
        crate::trace_value(Some(&value("a-b_c.d:1")), 64).as_deref(),
        Some("a-b_c.d:1")
    );
    assert_eq!(crate::trace_value(Some(&value("abc")), 2), None);
    for bad in ["", "a b", "a/b", "ünï", "x=1"] {
        let header = axum::http::HeaderValue::from_bytes(bad.as_bytes()).unwrap();
        assert_eq!(crate::trace_value(Some(&header), 64), None, "{bad}");
    }
    assert_eq!(crate::trace_value(None, 64), None);
}

#[tokio::test]
async fn mcp_inherits_body_limit_compression_and_access_log() {
    use async_trait::async_trait;
    use std::time::Duration;
    use vtop_mcp::bridge::{Identity, SessionSource};

    const MCP_KEY: &str = "vtm_secret_key_must_not_appear_in_logs";

    struct OkSource;
    #[async_trait]
    impl SessionSource for OkSource {
        async fn whoami(&self, key: &str) -> Result<Option<Identity>, String> {
            Ok((key == MCP_KEY).then(|| Identity {
                registration_number: REG.into(),
                key_label: None,
                semester_id: None,
                outings: false,
                session: false,
            }))
        }
        async fn session(&self, _key: &str, _ip: Option<&str>) -> Result<SessionState, String> {
            Err("unused".into())
        }
        async fn expire(&self, _key: &str) -> Result<(), String> {
            Ok(())
        }
    }

    let (_, state) = engine_app(FakeLogin::default());
    let mcp = vtop_mcp::mcp_router(Arc::new(OkSource), Duration::from_secs(60));
    let app = crate::router_with_mcp(state, mcp);

    // 1. Valid MCP request works and gets brotli compression when accepted.
    let tools_list_body = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/list",
        "params": {
            "_meta": {
                "io.modelcontextprotocol/protocolVersion": "2026-07-28",
                "io.modelcontextprotocol/clientInfo": { "name": "test", "version": "1.0" },
                "io.modelcontextprotocol/clientCapabilities": {}
            }
        }
    })
    .to_string();
    let request = Request::builder()
        .method("POST")
        .uri("/mcp")
        .header("content-type", "application/json")
        .header("accept", "application/json, text/event-stream")
        .header("accept-encoding", "br, gzip")
        .header("host", "mcp.example")
        .header("mcp-protocol-version", "2026-07-28")
        .header("mcp-method", "tools/list")
        .header("authorization", format!("Bearer {MCP_KEY}"))
        .body(Body::from(tools_list_body.clone()))
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["content-encoding"], "br");

    // 2. Oversized body (> 64 KiB) on `/mcp` is rejected with 413 Payload Too Large.
    let oversized = "a".repeat(crate::MAX_BODY_BYTES + 1);
    let request = Request::builder()
        .method("POST")
        .uri("/mcp")
        .header("content-type", "application/json")
        .header("accept", "application/json, text/event-stream")
        .header("authorization", format!("Bearer {MCP_KEY}"))
        .body(Body::from(oversized))
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);

    // 3. `/mcp/<key>` goes through `access_log` and never logs the secret key.
    let _ = access_line(&[]).await;
    CAPTURED.with_borrow_mut(|captured| *captured = Some(Vec::new()));
    let request = Request::builder()
        .method("POST")
        .uri(format!("/mcp/{MCP_KEY}"))
        .header("content-type", "application/json")
        .header("accept", "application/json, text/event-stream")
        .header("host", "mcp.example")
        .header("mcp-protocol-version", "2026-07-28")
        .header("mcp-method", "tools/list")
        .body(Body::from(tools_list_body))
        .unwrap();
    let response = app.oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = CAPTURED.with_borrow_mut(Option::take).unwrap_or_default();
    let line = String::from_utf8(bytes).unwrap();
    assert!(line.contains("POST "), "{line}");
    assert!(line.contains(" 200 "), "{line}");
    assert!(
        !line.contains(MCP_KEY),
        "access log must never contain the MCP key: {line}"
    );
}

#[tokio::test]
async fn concurrency_limit_and_request_timeout_protect_the_router() {
    use async_trait::async_trait;
    use std::time::Duration;
    use tokio::sync::Notify;

    struct BlockingVerifier {
        entered: Arc<Notify>,
        release: Arc<Notify>,
    }

    #[async_trait]
    impl crate::verify::SessionVerifier for BlockingVerifier {
        async fn registration_number(
            &self,
            _session: &SessionState,
        ) -> Result<String, VerifyError> {
            self.entered.notify_one();
            self.release.notified().await;
            Ok(REG.into())
        }
    }

    let entered = Arc::new(Notify::new());
    let release = Arc::new(Notify::new());
    let config = Config::from_lookup(|name| match name {
        "VAULT_KEY" => Some("AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=".into()),
        "CONVEX_URL" => Some("https://edge.example".into()),
        "INTERNAL_TOKEN" => Some(RELAY.into()),
        "OTP_WAIT_SECS" => Some("2".into()),
        "PORT" => Some("8080".into()),
        _ => None,
    })
    .unwrap();
    let state = Arc::new(AppState::new(
        config,
        Parts {
            forwarded_login: Arc::new(FakeLogin::default()),
            verifier: Arc::new(BlockingVerifier {
                entered: entered.clone(),
                release: release.clone(),
            }),
            gmail: Arc::new(FakeRefresher::default()),
        },
    ));

    // Concurrency limit of 1 rejects a second concurrent request with 503.
    let limited = crate::build_router(
        state.clone(),
        None,
        crate::RouterLimits {
            max_body_bytes: crate::MAX_BODY_BYTES,
            max_in_flight: 1,
            request_timeout: Duration::from_secs(5),
        },
    );
    let first_app = limited.clone();
    let first = tokio::spawn(async move {
        post(
            &first_app,
            vmate_shared::engine::SESSION,
            RELAY,
            json!({ "cookies": "REG=22BCE0001" }),
        )
        .await
    });
    entered.notified().await;

    // Even while `max_in_flight` is saturated, `/healthz` bypasses the limit and returns 200.
    let health = limited
        .clone()
        .oneshot(
            Request::builder()
                .uri("/healthz")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(health.status(), StatusCode::OK);

    // A second protected request while saturated is rejected with 503.
    let (second_status, second_body) = post(
        &limited,
        vmate_shared::engine::SESSION,
        RELAY,
        json!({ "cookies": "REG=22BCE0001" }),
    )
    .await;
    assert_eq!(second_status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(second_body["code"], "overloaded");

    release.notify_one();
    assert_eq!(first.await.unwrap().0, StatusCode::OK);

    // After the permit is released, the next protected request succeeds.
    release.notify_one();
    let (after_status, _) = post(
        &limited,
        vmate_shared::engine::SESSION,
        RELAY,
        json!({ "cookies": "REG=22BCE0001" }),
    )
    .await;
    assert_eq!(after_status, StatusCode::OK);

    // Outer timeout returns 504 Gateway Timeout on a stalled handler.
    let timed = crate::build_router(
        state,
        None,
        crate::RouterLimits {
            max_body_bytes: crate::MAX_BODY_BYTES,
            max_in_flight: 4,
            request_timeout: Duration::from_millis(30),
        },
    );
    let (status, body) = post(
        &timed,
        vmate_shared::engine::SESSION,
        RELAY,
        json!({ "cookies": "REG=22BCE0001" }),
    )
    .await;
    assert_eq!(status, StatusCode::GATEWAY_TIMEOUT);
    assert_eq!(body["code"], "request_timeout");
}

#[test]
fn router_request_timeout_scales_with_otp_wait() {
    use std::time::Duration;

    let make = |otp_wait_secs: &str| {
        Config::from_lookup(|name| match name {
            "VAULT_KEY" => Some("AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=".into()),
            "CONVEX_URL" => Some("https://edge.example".into()),
            "INTERNAL_TOKEN" => Some(RELAY.into()),
            "OTP_WAIT_SECS" => Some(otp_wait_secs.into()),
            "PORT" => Some("8080".into()),
            _ => None,
        })
        .unwrap()
    };

    // Short OTP wait stays at the 90s minimum floor.
    assert_eq!(
        crate::RouterLimits::for_config(&make("2")).request_timeout,
        Duration::from_secs(90)
    );
    // 45s OTP wait gets 60s of headroom (105s total) so slow OAuth/VTOP hops aren't truncated.
    assert_eq!(
        crate::RouterLimits::for_config(&make("45")).request_timeout,
        Duration::from_secs(105)
    );
}

#[tokio::test]
async fn body_limit_distinguishes_stream_read_error_from_oversized_body() {
    use axum::body::Bytes;
    use http_body_util::{BodyExt as _, Full, Limited};

    let (app, _) = engine_app(FakeLogin::default());

    // A mid-stream body read error (e.g. client disconnect) returns 400 Bad Request,
    // NOT a false 413 Payload Too Large.
    let broken_body = Limited::new(Full::from(Bytes::from_static(b"hello")), 1).map_err(|_| {
        std::io::Error::new(std::io::ErrorKind::ConnectionReset, "client disconnected")
    });
    let broken_req = Request::builder()
        .method("POST")
        .uri(vmate_shared::engine::SESSION)
        .header("content-type", "application/json")
        .header("authorization", format!("Bearer {RELAY}"))
        .body(Body::new(broken_body))
        .unwrap();
    let broken_resp = app.clone().oneshot(broken_req).await.unwrap();
    assert_eq!(broken_resp.status(), StatusCode::BAD_REQUEST);

    // An oversized body without a Content-Length header still returns 413 Payload Too Large.
    let oversized_req = Request::builder()
        .method("POST")
        .uri(vmate_shared::engine::SESSION)
        .header("content-type", "application/json")
        .header("authorization", format!("Bearer {RELAY}"))
        .body(Body::from(vec![b'a'; crate::MAX_BODY_BYTES + 1]))
        .unwrap();
    let oversized_resp = app.oneshot(oversized_req).await.unwrap();
    assert_eq!(oversized_resp.status(), StatusCode::PAYLOAD_TOO_LARGE);
}
