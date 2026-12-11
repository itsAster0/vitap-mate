use std::fs;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use super::*;
use crate::remote::consent::tests::{TestGate, install};
use crate::remote::regno;
use crate::test_edge::{Edge, keep_token, paths, serve, signed_in};
use vmate_domain::policy::consent::RegnoAnswer;
use vmate_domain::server::LiveTopic;

/// A signed-in core that said Share, on a fake server, with the student on screen.
async fn setup(name: &str) -> (Core, Arc<Mutex<Edge>>, String, Arc<TestGate>) {
    let dir =
        std::env::temp_dir().join(format!("vmate-core-feedback-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let edge = Arc::new(Mutex::new(Edge::default()));
    let server = serve(edge.clone()).await;
    let core = signed_in(&dir, server.clone());
    let gate = install(&core, true, false);
    (core, edge, server, gate)
}

fn can(edge: &Arc<Mutex<Edge>>, path: &str, status: u16, body: Value) {
    let mut edge = edge.lock().unwrap();
    edge.canned
        .entry(path.into())
        .or_default()
        .push_back((status, body));
}

/// `feedback:list` as the contract shows it.
fn listed() -> Value {
    json!({
        "registrationNumber": "22BCE0001",
        "unreadCount": 1,
        "threads": [{
            "id": "t1",
            "shortId": "FB7K2M",
            "category": "bug",
            "title": "Marks page is empty",
            "status": "replied",
            "diagnostics": {
                "appVersion": "3.2.9", "buildCode": 3002900, "route": "Direct",
                "platform": "Android", "osVersion": "15"
            },
            "lastMessagePreview": "Fixed in the next update",
            "lastSender": "dev",
            "unread": true,
            "messageCount": 2,
            "createdAt": 1733900000,
            "updatedAt": 1733900500,
            "messages": [
                { "id": "m1", "sender": "student", "body": "It shows nothing", "createdAt": 1733900000 },
                { "id": "m2", "sender": "dev", "body": "Fixed in the next update", "createdAt": 1733900500 }
            ]
        }]
    })
}

fn diagnostics() -> FeedbackDiagnostics {
    FeedbackDiagnostics {
        app_version: "3.2.9".into(),
        build_code: 3_002_900,
        route: "Direct".into(),
        platform: "Android".into(),
        os_version: "15".into(),
    }
}

#[test]
fn the_inbox_reads_from_the_wire() {
    let want = FeedbackInbox {
        registration_number: "22BCE0001".into(),
        unread_count: 1,
        threads: vec![FeedbackThread {
            id: "t1".into(),
            short_id: "FB7K2M".into(),
            category: FeedbackCategory::Bug,
            title: "Marks page is empty".into(),
            status: FeedbackStatus::Replied,
            diagnostics: Some(diagnostics()),
            logs_attached: false,
            last_message_preview: "Fixed in the next update".into(),
            last_sender: FeedbackSender::Dev,
            unread: true,
            message_count: 2,
            created_at: 1_733_900_000,
            updated_at: 1_733_900_500,
            messages: vec![
                FeedbackMessage {
                    id: "m1".into(),
                    sender: FeedbackSender::Student,
                    body: "It shows nothing".into(),
                    created_at: 1_733_900_000,
                },
                FeedbackMessage {
                    id: "m2".into(),
                    sender: FeedbackSender::Dev,
                    body: "Fixed in the next update".into(),
                    created_at: 1_733_900_500,
                },
            ],
        }],
    };
    assert_eq!(inbox(listed()), Ok(want));
}

#[test]
fn an_inbox_from_a_newer_server_still_reads() {
    let mut newer = listed();
    let thread = &mut newer["threads"][0];
    thread["diagnostics"] = Value::Null;
    thread["status"] = json!("shelved");
    thread["category"] = json!("praise");
    thread["votes"] = json!(3);
    let read = inbox(newer).unwrap();
    assert_eq!(read.threads[0].diagnostics, None);
    assert_eq!(read.threads[0].status, FeedbackStatus::Open);
    assert_eq!(read.threads[0].category, FeedbackCategory::Other);
    // Without its threads it is a broken answer, not an empty inbox.
    assert!(inbox(json!({ "registrationNumber": "22BCE0001", "unreadCount": 0 })).is_err());
}

#[test]
fn diagnostics_roundtrip_the_wire() {
    let sent = json!(FeedbackDiagnosticsWire::from(diagnostics()));
    assert_eq!(sent, listed()["threads"][0]["diagnostics"]);
    let back: FeedbackDiagnosticsWire = serde_json::from_value(sent).unwrap();
    assert_eq!(FeedbackDiagnostics::from(back), diagnostics());
}

#[tokio::test]
async fn calls_go_as_the_student_with_their_payloads() {
    let (core, edge, server, _) = setup("payloads").await;
    keep_token(&core, &server);
    can(&edge, "feedback:list", 200, listed());
    let made = json!({ "id": "t1", "shortId": "FB7K2M" });
    can(&edge, "feedback:create", 200, made.clone());
    can(&edge, "feedback:create", 200, made);
    can(&edge, "feedback:reply", 200, Value::Null);
    can(&edge, "feedback:markRead", 200, Value::Null);

    let inbox = core.feedback_list("f-list".into()).await.unwrap();
    assert_eq!(inbox.threads.len(), 1);
    let created = core
        .feedback_create(
            "f-create".into(),
            FeedbackCategory::Vtop,
            " Marks page is empty ".into(),
            "It shows nothing\n".into(),
            Some(diagnostics()),
            false,
        )
        .await;
    assert_eq!(
        created,
        Ok(FeedbackCreated {
            id: "t1".into(),
            short_id: "FB7K2M".into()
        })
    );
    core.feedback_create(
        "f-bare".into(),
        FeedbackCategory::Feature,
        "Dark icons".into(),
        "Please".into(),
        None,
        false,
    )
    .await
    .unwrap();
    core.feedback_reply("f-reply".into(), "t1".into(), " Thanks ".into())
        .await
        .unwrap();
    core.feedback_mark_read("f-read".into(), "t1".into())
        .await
        .unwrap();

    let edge = edge.lock().unwrap();
    let sent: Vec<_> = (edge.requests.iter().skip(1))
        .map(|r| (r.path.as_str(), r.flow.as_str(), r.body.clone()))
        .collect();
    assert_eq!(
        sent,
        [
            // A query carries no flow, so it shares the live watch's subscription.
            ("feedback:list", "", json!({})),
            (
                "feedback:create",
                "f-create",
                json!({
                    "category": "vtop",
                    "title": "Marks page is empty",
                    "body": "It shows nothing",
                    "diagnostics": listed()["threads"][0]["diagnostics"],
                })
            ),
            // Absent, not null: the server's validator takes no null.
            (
                "feedback:create",
                "f-bare",
                json!({ "category": "feature", "title": "Dark icons", "body": "Please" })
            ),
            (
                "feedback:reply",
                "f-reply",
                json!({ "threadId": "t1", "body": "Thanks" })
            ),
            ("feedback:markRead", "f-read", json!({ "threadId": "t1" })),
        ]
    );
    assert!(edge.requests.iter().all(|r| r.signed));
}

#[tokio::test]
async fn blank_text_is_refused_before_anything_is_sent() {
    let (core, edge, server, _) = setup("blank").await;
    keep_token(&core, &server);
    for (title, body) in [(" ", "Body"), ("Title", "\n\t")] {
        let refused = core
            .feedback_create(
                "f".into(),
                FeedbackCategory::Bug,
                title.into(),
                body.into(),
                None,
                false,
            )
            .await;
        assert!(matches!(refused, Err(CoreError::Other { .. })), "{title:?}");
    }
    let refused = core
        .feedback_reply("f".into(), "t1".into(), "  ".into())
        .await;
    assert!(matches!(refused, Err(CoreError::Other { .. })));
    assert!(paths(&edge).is_empty());
}

#[tokio::test]
async fn refusals_keep_the_servers_words() {
    let (core, edge, server, _) = setup("refused").await;
    keep_token(&core, &server);
    let refusal = json!({ "code": "bad_request", "error": "That message is too long." });
    can(&edge, "feedback:reply", 400, refusal);
    assert_eq!(
        core.feedback_reply("f".into(), "t1".into(), "Hi".into())
            .await,
        Err(CoreError::Other {
            reason: "That message is too long.".into()
        })
    );
}

#[tokio::test]
async fn peek_never_asks_while_the_regno_is_not_shared() {
    let (core, edge, server, gate) = setup("peek-unshared").await;
    keep_token(&core, &server);
    regno::forget(&core);
    // On screen with an answer ready: only the peek's own restraint keeps the sheet away.
    gate.regno_answers
        .lock()
        .unwrap()
        .push_back(RegnoAnswer::NotNow);
    assert_eq!(core.feedback_unread_peek("f-peek".into()).await, Ok(0));
    assert_eq!(gate.regno_asks.load(Ordering::SeqCst), 0);
    assert!(paths(&edge).is_empty(), "nothing reached the server");
    // Opening the inbox does ask.
    assert_eq!(
        core.feedback_list("f-open".into()).await,
        Err(CoreError::RegnoNotShared)
    );
    assert_eq!(gate.regno_asks.load(Ordering::SeqCst), 1);
    assert!(paths(&edge).is_empty());
}

#[tokio::test]
async fn peek_is_the_unread_count_once_there_is_an_identity() {
    let (core, edge, server, gate) = setup("peek").await;
    assert_eq!(core.feedback_unread_peek("f".into()).await, Ok(0));
    assert!(paths(&edge).is_empty(), "no identity: nothing is sent");
    keep_token(&core, &server);
    // A server without feedback yet.
    assert_eq!(core.feedback_unread_peek("f".into()).await, Ok(0));
    can(&edge, "feedback:list", 200, listed());
    assert_eq!(core.feedback_unread_peek("f".into()).await, Ok(1));
    assert_eq!(gate.regno_asks.load(Ordering::SeqCst), 0);
    edge.lock().unwrap().offline = true;
    assert_eq!(
        core.feedback_unread_peek("f".into()).await,
        Err(CoreError::Offline)
    );
}

#[tokio::test]
async fn the_live_topic_follows_the_list() {
    struct Quiet;
    impl crate::LiveListener for Quiet {
        fn on_change(&self) {}
        fn on_error(&self, _error: vmate_domain::server::LiveError) {}
    }
    let (core, edge, server, _) = setup("live").await;
    let core = core.into_arc();
    core.app_shown("f".into(), true);
    keep_token(&core, &server);
    can(&edge, "feedback:list", 200, listed());
    let watch = core
        .clone()
        .live_watch("f-w".into(), LiveTopic::Feedback, Arc::new(Quiet))
        .await
        .unwrap();
    assert_eq!(core.live_changes("f".into(), LiveTopic::Feedback), 1);
    assert_eq!(paths(&edge), ["auth:token", "feedback:list"]);
    assert_eq!(edge.lock().unwrap().requests[1].body, json!({}));
    watch.stop();
}

#[tokio::test]
async fn include_logs_attaches_recent_log_tail_only_when_opted_in() {
    let (core, edge, server, _) = setup("logs").await;
    keep_token(&core, &server);
    let logs_dir = core.cache.join("logs");
    fs::create_dir_all(&logs_dir).unwrap();
    fs::write(
        logs_dir.join("app.jsonl"),
        "{\"t\":1,\"msg\":\"first\"}\n{\"t\":2,\"msg\":\"second\"}\n",
    )
    .unwrap();
    let made = json!({ "id": "t1", "shortId": "FB7K2M" });
    can(&edge, "feedback:create", 200, made.clone());
    can(&edge, "feedback:create", 200, made);

    core.feedback_create(
        "f-no-logs".into(),
        FeedbackCategory::Bug,
        "No logs".into(),
        "Details".into(),
        Some(diagnostics()),
        false,
    )
    .await
    .unwrap();
    core.feedback_create(
        "f-with-logs".into(),
        FeedbackCategory::Bug,
        "With logs".into(),
        "Details".into(),
        Some(diagnostics()),
        true,
    )
    .await
    .unwrap();

    let edge = edge.lock().unwrap();
    assert_eq!(edge.requests[1].body.get("logs"), None);
    assert_eq!(
        edge.requests[2].body.get("logs"),
        Some(&json!(
            "{\"t\":1,\"msg\":\"first\"}\n{\"t\":2,\"msg\":\"second\"}"
        ))
    );
}
