//! The background solver over a fake Gmail and fake VTOP (both over [`LabHttp`]), on a manual
//! clock. [`Lab`] serves the sheet's auto-fill tests too.

use std::collections::VecDeque;
use std::fs;
use std::sync::Mutex;

use serde_json::{Value, json};
use vtop_client::SessionState;

use super::*;
use crate::Shared;
use crate::events::SecretBox;
use crate::gmail::SECRET_NAME;
use crate::gmail::tests::{MemorySecrets, gmail_message_json, sample_sealed_json};
use crate::host::NetPort;
use crate::host::SystemPort;
use crate::remote::account_proof::{ProofFrame, ProofOpened};
use crate::remote::consent;
use crate::runtime::{Clock, ManualClock};
use crate::transport::{Header, HttpRequest, HttpResponse, NetTransport, TransportError};
use vmate_domain::server::ProofConnectivity;

/// When the pending code was mailed (unix seconds): the lab's clock starts here.
pub(crate) const ISSUED: u64 = 1_763_700_000;

/// The platform's clean-ups asked for, in order.
#[derive(Default)]
pub(crate) struct Cleanups(Mutex<Vec<PlatformCleanup>>);

impl SystemPort for Cleanups {
    fn open_url(&self, _url: String) {}
    fn connectivity(&self) -> ProofConnectivity {
        ProofConnectivity {
            unmetered: false,
            validated: false,
            cellular: false,
        }
    }
    fn trust_roots(&self) -> Vec<Vec<u8>> {
        Vec::new()
    }
    fn factory_pack(&self) -> Option<Vec<u8>> {
        Some(crate::script::test_factory_pack().to_vec())
    }

    fn on_platform_cleanup(&self, kind: PlatformCleanup) {
        self.0.lock().unwrap().push(kind);
    }
}

/// Routes Gmail and VTOP HTTP calls to independent canned queues.
#[derive(Default)]
struct LabHttp {
    gmail_seen: Mutex<Vec<HttpRequest>>,
    gmail_responses: Mutex<VecDeque<Result<HttpResponse, TransportError>>>,
    vtop_seen: Mutex<Vec<HttpRequest>>,
    vtop_responses: Mutex<VecDeque<Result<HttpResponse, TransportError>>>,
}

impl LabHttp {
    fn push_gmail_json(&self, status: u16, body: Value) {
        self.gmail_responses
            .lock()
            .unwrap()
            .push_back(Ok(HttpResponse {
                status,
                headers: Vec::new(),
                url: String::new(),
                body: body.to_string().into_bytes(),
                saved_size: None,
            }));
    }

    fn push_vtop(&self, status: u16, url: &str, headers: Vec<Header>, body: impl Into<Vec<u8>>) {
        self.vtop_responses
            .lock()
            .unwrap()
            .push_back(Ok(HttpResponse {
                status,
                headers,
                url: url.to_owned(),
                body: body.into(),
                saved_size: None,
            }));
    }
}

#[async_trait::async_trait]
impl NetPort for LabHttp {
    async fn http_send(&self, request: HttpRequest) -> Result<HttpResponse, TransportError> {
        let (seen, responses) = if request.url.contains("vtop.vitap.ac.in") {
            (&self.vtop_seen, &self.vtop_responses)
        } else {
            (&self.gmail_seen, &self.gmail_responses)
        };
        seen.lock().unwrap().push(request);
        responses.lock().unwrap().pop_front().unwrap_or_else(|| {
            Err(TransportError::Other {
                reason: "no canned response".into(),
            })
        })
    }

    fn ws_open(&self, _id: u64, _url: String) {}
    fn ws_send(&self, _id: u64, _text: String) -> bool {
        false
    }
    fn ws_disconnect(&self, _id: u64) {}
    async fn proof_ws_open(
        &self,
        _url: String,
        _headers: Vec<Header>,
        _timeout_ms: u32,
    ) -> Result<ProofOpened, TransportError> {
        Err(TransportError::Other {
            reason: "unused".into(),
        })
    }
    async fn proof_ws_send(&self, _id: u64, _frame: ProofFrame) -> Result<(), TransportError> {
        Err(TransportError::Other {
            reason: "unused".into(),
        })
    }
    async fn proof_ws_receive(&self, _id: u64) -> Result<Option<ProofFrame>, TransportError> {
        Ok(None)
    }
    fn proof_ws_shutdown(&self, _id: u64) {}
}

/// Extracts the `otpCode` field from VTOP's multipart form body.
fn multipart_otp(body: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(body);
    let (_, rest) = text.split_once("name=\"otpCode\"")?;
    let (_, value) = rest.split_once("\r\n\r\n")?;
    let code = value.split("\r\n").next()?.trim();
    (!code.is_empty()).then(|| code.to_owned())
}

const SIGNED_IN_CONTENT: &str = r#"<html><input name="_csrf" value="csrf2"><input type="hidden" name="authorizedIDX" value="22BCE0001"></html>"#;

/// A core signed in with VTOP's security OTP pending, Gmail connected (so in use) and
/// answered by `http`, and VTOP OTP requests answered by `http` too.
pub(crate) struct Lab {
    pub(crate) core: Arc<Core>,
    pub(crate) clock: ManualClock,
    http: Arc<LabHttp>,
    cleanups: Arc<Cleanups>,
}

impl Lab {
    pub(crate) async fn new(name: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("vmate-core-autofill-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let clock = ManualClock::default();
        clock.advance(ISSUED * 1000);
        let secrets = Arc::new(MemorySecrets::default());
        let sealed = sample_sealed_json(false, clock.now_ms() + 3_600_000);
        secrets.seal(SECRET_NAME.into(), sealed).unwrap();
        let http = Arc::new(LabHttp::default());
        let cleanups = Arc::new(Cleanups::default());
        let shared = Shared {
            http: Some(Arc::new(NetTransport(http.clone()))),
            secrets: Some(secrets),
            system: Some(cleanups.clone()),
            ..Shared::default()
        };
        let core = Core::for_test_with_clock(&dir, shared, Arc::new(clock.clone())).into_arc();
        consent::tests::signed_in(&core);
        let slot = core.current().unwrap();
        {
            let mut session = slot.write().await;
            session
                .client
                .resume_session(&SessionState {
                    cookies: "JSESSIONID=pending".into(),
                    csrf_token: Some("csrf".into()),
                    registration_number: None,
                    otp_issued_at: Some(ISSUED),
                    logged_in_at: None,
                })
                .unwrap();
            session.begin_otp("code".into(), ISSUED);
        }
        Self {
            core,
            clock,
            http,
            cleanups,
        }
    }

    /// Gmail's next look finds nothing.
    pub(crate) fn no_mail(&self) {
        self.http.push_gmail_json(200, json!({}));
    }

    /// Gmail's next look finds `code` in message `id`, mailed now.
    pub(crate) fn mail(&self, id: &str, code: &str) {
        self.http
            .push_gmail_json(200, json!({ "messages": [{ "id": id }] }));
        let message = gmail_message_json(id, self.clock.now_ms(), code);
        self.http.push_gmail_json(200, message);
    }

    /// Gmail's next look is refused for good.
    pub(crate) fn gmail_refuses(&self) {
        self.http.push_gmail_json(403, json!({}));
    }

    /// Gmail's looks so far (each one lists the inbox).
    pub(crate) fn looks(&self) -> usize {
        let seen = self.http.gmail_seen.lock().unwrap();
        seen.iter().filter(|r| r.url.contains("/messages?")).count()
    }

    /// VTOP accepts the next code and confirms the session on `/vtop/content`.
    pub(crate) fn takes_code(&self) {
        self.http.push_vtop(
            200,
            "https://vtop.vitap.ac.in/vtop/validateSecurityOtp",
            Vec::new(),
            json!({ "status": "SUCCESS" }).to_string(),
        );
        self.http.push_vtop(
            200,
            "https://vtop.vitap.ac.in/vtop/content",
            Vec::new(),
            SIGNED_IN_CONTENT,
        );
    }

    /// VTOP turns down the next code.
    fn turns_down_code(&self) {
        self.http.push_vtop(
            200,
            "https://vtop.vitap.ac.in/vtop/validateSecurityOtp",
            Vec::new(),
            json!({ "status": "INVALID", "message": "Invalid OTP" }).to_string(),
        );
    }

    /// VTOP mails a new code at `ISSUED + 180` when resend is called.
    pub(crate) fn resends(&self) {
        self.http.push_vtop(
            200,
            "https://vtop.vitap.ac.in/vtop/resendSecurityOtp",
            vec![Header {
                name: "Date".into(),
                // Unix 1_763_700_180 == ISSUED + 180.
                value: "Fri, 21 Nov 2025 04:43:00 GMT".into(),
            }],
            json!({ "status": "SUCCESS" }).to_string(),
        );
    }

    /// The codes sent to VTOP, and how many new codes were asked for.
    pub(crate) fn sent(&self) -> (Vec<String>, usize) {
        let seen = self.http.vtop_seen.lock().unwrap();
        let codes = seen
            .iter()
            .filter(|r| r.url.contains("validateSecurityOtp"))
            .filter_map(|r| multipart_otp(&r.body))
            .collect();
        let resends = seen
            .iter()
            .filter(|r| r.url.contains("resendSecurityOtp"))
            .count();
        (codes, resends)
    }

    pub(crate) fn cleanups(&self) -> Vec<PlatformCleanup> {
        self.cleanups.0.lock().unwrap().clone()
    }

    fn solve(&self) -> async_executor::Task<Option<PauseReason>> {
        let core = self.core.clone();
        self.core
            .shared
            .runtime
            .spawn("f", async move { core.solve_otp("f", Some(ISSUED)).await })
    }

    /// Waits for the solver's next wait between looks (its deadline and the interval).
    fn until_waiting(&self) {
        self.clock.wait_for_sleepers(2);
    }
}

#[test]
fn a_solve_without_autofill_set_up_stops_at_once() {
    let dir = std::env::temp_dir().join(format!("vmate-core-solve-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let core = Core::for_test(&dir).into_arc();
    assert_eq!(
        futures_lite::future::block_on(core.solve_otp("f", Some(1))),
        Some(PauseReason::NotSetUp)
    );
}

#[tokio::test]
async fn a_code_the_second_look_finds_is_sent_and_ends_the_solve() {
    let lab = Lab::new("second").await;
    lab.no_mail();
    lab.mail("m1", "123456");
    lab.takes_code();
    let solve = lab.solve();
    lab.until_waiting();
    assert_eq!(lab.looks(), 1);
    lab.clock.advance(3_000);
    assert_eq!(solve.await, None);
    assert_eq!(lab.sent(), (vec!["123456".to_owned()], 0));
    assert_eq!(lab.looks(), 2);
}

#[tokio::test]
async fn a_code_vtop_turned_down_is_never_sent_again() {
    let lab = Lab::new("rejected").await;
    lab.mail("m1", "111111");
    lab.turns_down_code();
    // The same code in a newer mail, then the right one.
    lab.mail("m2", "111111");
    lab.mail("m3", "222222");
    lab.takes_code();
    let solve = lab.solve();
    for _ in 0..2 {
        lab.until_waiting();
        lab.clock.advance(3_000);
    }
    assert_eq!(solve.await, None);
    assert_eq!(
        lab.sent(),
        (vec!["111111".to_owned(), "222222".to_owned()], 0)
    );
}

#[tokio::test]
async fn gmail_refusing_stops_the_solve_and_has_settings_read_again() {
    let lab = Lab::new("refused").await;
    lab.gmail_refuses();
    assert_eq!(
        lab.solve().await,
        Some(PauseReason::GmailRefused {
            code: Some("forbidden".into())
        })
    );
    assert_eq!(lab.cleanups(), [PlatformCleanup::MailSourcesChanged]);
    assert_eq!(lab.sent(), (vec![], 0));
}

#[tokio::test]
async fn no_code_before_the_resent_one_expires_too_stops_the_solve() {
    let lab = Lab::new("expired").await;
    lab.resends();
    // Gmail has no answer: every look fails as offline, which is worth another.
    let solve = lab.solve();
    lab.until_waiting();
    lab.clock.advance(180_000);
    lab.until_waiting();
    assert_eq!(lab.sent(), (vec![], 1), "one new code asked for");
    lab.clock.advance(180_000);
    assert_eq!(solve.await, Some(PauseReason::NoCode));
    assert_eq!(lab.sent(), (vec![], 1));
    assert!(lab.cleanups().is_empty());
}
