use std::collections::HashMap;
use std::fs;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use super::*;
use crate::events::AppEvents;
use crate::remote::consent::{self, ConsentAsk};
use crate::test_edge::{Edge, keep_token, serve};
use vmate_domain::contract::ActivityEntry;
use vmate_domain::policy::handover_board::{
    AskerIp, HandoverAsker, KeyKind, Request, Wake, notification_id, push_asker,
};
use vmate_domain::policy::problem::Problem;
use vmate_domain::policy::prompt_board::CookieKind;

fn answer_of(effects: &[HandoverEffect], id: &str) -> u64 {
    let answers: Vec<u64> = (effects.iter())
        .filter_map(|effect| match effect {
            HandoverEffect::Answer {
                request_id,
                attempt,
            } if request_id == id => Some(*attempt),
            _ => None,
        })
        .collect();
    assert_eq!(answers.len(), 1, "{effects:?}");
    answers[0]
}

#[test]
fn a_push_names_who_asked_in_its_notification() {
    let core = core("asker");
    let push = data(&[
        ("requestId", "req-a"),
        ("expiresAt", "4102444800000"),
        ("keyLabel", "Chrome on MacBook"),
        ("keyVia", "extension"),
        ("ip", "203.0.113.7"),
        ("ipSeen", "1"),
    ]);
    let effects = core.handover(
        "f".into(),
        HandoverEvent::Pushed {
            data: push,
            foreground: false,
        },
    );
    let asker = HandoverAsker {
        key_label: "Chrome on MacBook".into(),
        via: KeyKind::Browser,
        ip: Some(AskerIp {
            address: "203.0.113.7".into(),
            seen: true,
        }),
    };
    assert_eq!(
        effects,
        [HandoverEffect::Notify {
            request_id: "req-a".into(),
            notification_id: notification_id("req-a"),
            expires_at: 4_102_444_800_000,
            timeout_ms: 60_000,
            asker: Some(asker),
        }]
    );
    // An AI app's push has no address; one without a label names nobody.
    let mcp = push_asker(&data(&[("keyLabel", "Claude"), ("keyVia", "mcp")]));
    assert_eq!(
        mcp,
        Some(HandoverAsker {
            key_label: "Claude".into(),
            via: KeyKind::Mcp,
            ip: None,
        })
    );
    assert_eq!(push_asker(&data(&[("ip", "203.0.113.7")])), None);
}

#[test]
fn a_push_without_a_request_id_does_nothing() {
    let core = core("no-id");
    let data = HashMap::from([("requestId".to_string(), " ".to_string())]);
    let event = HandoverEvent::Pushed {
        data,
        foreground: true,
    };
    assert_eq!(core.handover("f".into(), event), []);
    assert_eq!(core.shared.handover().len(), 0);
}

fn data(pairs: &[(&str, &str)]) -> HashMap<String, String> {
    (pairs.iter())
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

fn core(name: &str) -> Core {
    let dir = std::env::temp_dir().join(format!("vtop-ffi-handover-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    Core::for_test(dir)
}

/// A core on a fake server that takes answers, and its server.
async fn answering(name: &str) -> (Core, Arc<Mutex<Edge>>) {
    let core = core(name);
    let edge = Arc::new(Mutex::new(Edge::default()));
    let server = serve(edge.clone()).await;
    fs::write(core.at(crate::remote::edge::SERVER_FILE), &server).unwrap();
    keep_token(&core, &server);
    (core, edge)
}

fn answers(edge: &Arc<Mutex<Edge>>) -> Vec<Value> {
    let edge = edge.lock().unwrap();
    (edge.requests.iter())
        .filter(|request| request.path == "sessions:answer")
        .map(|request| request.body.clone())
        .collect()
}

/// A request on screen, far from expiry, being answered: its attempt.
fn on_screen(core: &Core, id: &str) -> u64 {
    answer_of(
        &core
            .shared
            .handover()
            .arrived(id, Some(i64::MAX / 2), Wake::Shown, 0),
        id,
    )
}

#[tokio::test]
async fn a_request_is_answered_once() {
    let (core, edge) = answering("once").await;
    let attempt = on_screen(&core, "r1");
    // Signed out (no session in this core): the server hears why, the caller gets the error.
    let answered = core
        .answer_handover("f".into(), "r1".into(), attempt, 60)
        .await;
    assert_eq!(answered, Err(CoreError::NotSignedIn));
    // A second run of the same attempt (a duplicate effect) sends nothing.
    let again = core
        .answer_handover("f".into(), "r1".into(), attempt, 60)
        .await;
    assert_eq!(again, Ok(()));
    assert_eq!(
        answers(&edge),
        [json!({ "requestId": "r1", "error": "The phone is signed out of VTOP." })]
    );
    assert!(matches!(
        core.shared.handover().get("r1"),
        Some(Request::Done { .. })
    ));
}

#[tokio::test]
async fn an_expired_request_is_not_answered() {
    let (core, edge) = answering("expired").await;
    let attempt = answer_of(
        &core
            .shared
            .handover()
            .arrived("r1", Some(10_000), Wake::Shown, 0),
        "r1",
    );
    // The phone's clock is far past 10 s after the epoch.
    let answered = core
        .answer_handover("f".into(), "r1".into(), attempt, 60)
        .await;
    assert_eq!(answered, Ok(()));
    assert_eq!(answers(&edge), Vec::<Value>::new());
}

/// Shows the consent dialog and never answers it.
struct Unanswered(AtomicU32);

impl AppEvents for Unanswered {
    fn on_background_problem(&self, _problem: Problem) {}
    fn on_activity(&self, _entries: Vec<ActivityEntry>) {}
    fn on_consent(&self, ask: ConsentAsk) {
        if !matches!(ask, ConsentAsk::None) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }
    fn on_handover_status(&self, _flow: String, _request_id: String, _status: HandoverStatus) {}
    fn is_flow_unattended(&self, _flow: String) -> bool {
        false
    }
    fn on_semesters(&self, _state: vmate_domain::contract::SemesterState) {}
    fn on_sync_health(
        &self,
        _health: vmate_domain::policy::sync_health::SyncHealth,
        _paused: Option<String>,
    ) {
    }
    fn on_fetch_all(&self, _running: bool) {}
    fn on_unseen_changes(&self, _count: u32) {}
    fn on_phase(&self, _phase: vmate_domain::foundations::session_phase::AppPhase) {}
}

#[tokio::test]
async fn past_its_limit_the_answer_is_dropped_and_only_the_timeout_sent() {
    let (core, edge) = answering("timeout").await;
    consent::tests::signed_in(&core);
    let gate = Arc::new(Unanswered(AtomicU32::new(0)));
    core.events.set_shown_for_test(true);
    core.set_events(gate.clone());
    let attempt = on_screen(&core, "r1");

    let answered = core
        .answer_handover("f".into(), "r1".into(), attempt, 0)
        .await;
    assert_eq!(
        answered,
        Err(CoreError::Other {
            reason: TIMEOUT.into()
        })
    );
    assert_eq!(gate.0.load(Ordering::SeqCst), 1, "the student was asked");
    // The server hears it as any other reason the phone has no words of its own for.
    let error = format!("The phone couldn't get a session: {TIMEOUT}");
    assert_eq!(
        answers(&edge),
        [json!({ "requestId": "r1", "error": error })]
    );
    assert!(matches!(
        core.shared.handover().get("r1"),
        Some(Request::Done { .. })
    ));
    // Nothing remembered: the dialog never answered.
    assert!(
        !core
            .shared
            .consent()
            .remembered
            .contains(&CookieKind::Handover)
    );
}

#[tokio::test]
async fn an_answer_the_app_cancels_frees_the_request() {
    let (core, edge) = answering("cancelled").await;
    consent::tests::signed_in(&core);
    core.events.set_shown_for_test(true);
    core.set_events(Arc::new(Unanswered(AtomicU32::new(0))));
    let attempt = on_screen(&core, "r1");
    {
        let answer = core.answer_handover("f".into(), "r1".into(), attempt, 60);
        let mut answer = std::pin::pin!(answer);
        assert!(futures::poll!(answer.as_mut()).is_pending(), "asking");
    }
    assert_eq!(core.shared.handover().get("r1"), None, "asked again later");
    assert_eq!(answers(&edge), Vec::<Value>::new());
}
