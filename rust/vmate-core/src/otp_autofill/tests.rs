//! The background solver over a fake Gmail (its HTTP) and a fake engine taking the code (a
//! server sign-in's OTP), on a manual clock. [`Lab`] serves the sheet's auto-fill tests too.

use std::fs;
use std::sync::Mutex;

use serde_json::{Value, json};
use vtop_client::SessionState;

use super::*;
use crate::events::SecretBox;
use crate::gmail::SECRET_NAME;
use crate::gmail::tests::{FakeHttp, MemorySecrets, gmail_message_json, sample_sealed_json};
use crate::host::SystemPort;
use crate::remote::consent;
use crate::remote::edge::SERVER_FILE;
use crate::runtime::{Clock, ManualClock};
use crate::test_edge::{Edge, keep_token, serve};
use crate::transport::Foreign;
use crate::{OtpVia, Shared};
use vmate_domain::contract::ProofConnectivity;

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
    fn on_platform_cleanup(&self, kind: PlatformCleanup) {
        self.0.lock().unwrap().push(kind);
    }
}

/// A core signed in on the server with VTOP's code pending, Gmail connected (so in use) and
/// answered by `http`, the engine by `edge`.
pub(crate) struct Lab {
    pub(crate) core: Arc<Core>,
    pub(crate) clock: ManualClock,
    http: Arc<FakeHttp>,
    edge: Arc<Mutex<Edge>>,
    cleanups: Arc<Cleanups>,
}

impl Lab {
    pub(crate) async fn new(name: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("vmate-core-autofill-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let edge = Arc::new(Mutex::new(Edge::default()));
        fs::write(dir.join(SERVER_FILE), serve(edge.clone()).await).unwrap();
        let clock = ManualClock::default();
        clock.advance(ISSUED * 1000);
        let secrets = Arc::new(MemorySecrets::default());
        let sealed = sample_sealed_json(false, clock.now_ms() + 3_600_000);
        secrets.seal(SECRET_NAME.into(), sealed).unwrap();
        let http = Arc::new(FakeHttp::default());
        let cleanups = Arc::new(Cleanups::default());
        let shared = Shared {
            http: Some(Arc::new(Foreign(http.clone()))),
            secrets: Some(secrets),
            system: Some(cleanups.clone()),
            ..Shared::default()
        };
        let core = Core::for_test_with_clock(&dir, shared, Arc::new(clock.clone())).into_arc();
        consent::tests::signed_in(&core);
        keep_token(&core, &core.forwarding_server());
        consent::tests::yes(&core);
        consent::tests::remember(&core, vmate_domain::policy::consent::CookieKind::Route);
        let slot = core.current().unwrap();
        slot.write()
            .await
            .begin_otp(OtpVia::Server, "code".into(), ISSUED);
        Self {
            core,
            clock,
            http,
            edge,
            cleanups,
        }
    }

    /// Gmail's next look finds nothing.
    pub(crate) fn no_mail(&self) {
        self.http.push_json(200, json!({}));
    }

    /// Gmail's next look finds `code` in message `id`, mailed now.
    pub(crate) fn mail(&self, id: &str, code: &str) {
        self.http
            .push_json(200, json!({ "messages": [{ "id": id }] }));
        let message = gmail_message_json(id, self.clock.now_ms(), code);
        self.http.push_json(200, message);
    }

    /// Gmail's next look is refused for good.
    pub(crate) fn gmail_refuses(&self) {
        self.http.push_json(403, json!({}));
    }

    /// Gmail's looks so far (each one lists the inbox).
    pub(crate) fn looks(&self) -> usize {
        let seen = self.http.seen.lock().unwrap();
        seen.iter().filter(|r| r.url.contains("/messages?")).count()
    }

    /// The engine's next answer to `path`.
    fn engine(&self, path: &str, status: u16, body: Value) {
        let mut edge = self.edge.lock().unwrap();
        let answers = edge.canned.entry(path.into()).or_default();
        answers.push_back((status, body));
    }

    /// The engine signs in with the next code it gets.
    fn takes_code(&self) {
        self.engine(
            "vtop:loginOtp",
            200,
            json!({ "status": "ok", "session": session(None) }),
        );
    }

    /// VTOP turns down the next code.
    fn turns_down_code(&self) {
        let refused = json!({ "code": "authentication_failed", "error": "Invalid OTP" });
        self.engine("vtop:loginOtp", 400, refused);
    }

    /// The codes sent to VTOP, and how many new codes were asked for. A call turned back for
    /// the clock (the lab's isn't the server's) doesn't count.
    fn sent(&self) -> (Vec<String>, usize) {
        let edge = self.edge.lock().unwrap();
        let signed = || edge.requests.iter().filter(|r| r.signed);
        let codes = signed()
            .filter(|r| r.path == "vtop:loginOtp")
            .map(|r| r.body["otp"].as_str().unwrap().to_owned())
            .collect();
        let resends = signed().filter(|r| r.path == "vtop:loginResend").count();
        (codes, resends)
    }

    pub(crate) fn cleanups(&self) -> Vec<PlatformCleanup> {
        self.cleanups.0.lock().unwrap().clone()
    }

    fn solve(&self) -> smol::Task<Option<PauseReason>> {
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

/// The session the engine hands back; `otp_issued_at`: still waiting for that code.
fn session(otp_issued_at: Option<u64>) -> SessionState {
    SessionState {
        cookies: "JSESSIONID=live".into(),
        csrf_token: Some("csrf".into()),
        registration_number: Some("22BCE0001".into()),
        otp_issued_at,
        logged_in_at: None,
    }
}

#[test]
fn a_solve_without_autofill_set_up_stops_at_once() {
    let dir = std::env::temp_dir().join(format!("vmate-core-solve-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let core = Core::for_test(&dir).into_arc();
    assert_eq!(
        smol::block_on(core.solve_otp("f", Some(1))),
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
    let resent_at = ISSUED + 180;
    lab.engine(
        "vtop:loginResend",
        200,
        json!({ "status": "otp_required", "session": session(Some(resent_at)) }),
    );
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
