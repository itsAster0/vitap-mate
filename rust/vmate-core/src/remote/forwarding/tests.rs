use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use vmate_shared::device_sig;

use super::*;
use crate::remote::consent;
use crate::remote::edge::SERVER_FILE;
use crate::test_edge::{Edge, ID, keep_token, now, paths, serve, signed_in};
use vmate_domain::forwarding::{
    ConfirmBy, ConfirmFrom, ForwardingHint, ForwardingReadiness, GmailConfirmation, SetupStep,
};

struct TestDir(PathBuf);

impl TestDir {
    fn new(name: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("vmate-core-fwd-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn path(&self) -> &std::path::Path {
        &self.0
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn seal(core: &Core, edge: &Arc<Mutex<Edge>>, payload: Value) {
    let key = core.device().seal_key;
    edge.lock().unwrap().sealed =
        Some(mail_seal::seal(&key, ID, payload.to_string().as_bytes()).unwrap());
}

fn state(forwarding: &Forwarding) -> &'static str {
    match forwarding {
        Forwarding::Off { .. } => "off",
        Forwarding::Waiting { .. } => "waiting",
        Forwarding::On { .. } => "on",
    }
}

fn confirmation(forwarding: &Forwarding) -> Option<GmailConfirmation> {
    match forwarding {
        Forwarding::Waiting { confirmation, .. } | Forwarding::On { confirmation, .. } => {
            confirmation.clone()
        }
        Forwarding::Off { .. } => None,
    }
}

fn last_mail_at(forwarding: &Forwarding) -> Option<i64> {
    match forwarding {
        Forwarding::Off { .. } => None,
        Forwarding::Waiting { last_mail_at, .. } | Forwarding::On { last_mail_at, .. } => {
            *last_mail_at
        }
    }
}

fn last_otp_at(forwarding: &Forwarding) -> Option<i64> {
    match forwarding {
        Forwarding::On { last_otp_at, .. } => *last_otp_at,
        _ => None,
    }
}

fn mailbox(id: &str) -> Mailbox {
    Mailbox {
        server: "https://vmate.aster0.dev".into(),
        id: id.into(),
        address: format!("otp+{id}@vmate.aster0.dev"),
    }
}

fn readiness(forwarding: &Forwarding) -> ForwardingReadiness {
    match forwarding {
        Forwarding::Off { readiness, .. }
        | Forwarding::Waiting { readiness, .. }
        | Forwarding::On { readiness, .. } => *readiness,
    }
}

fn step(forwarding: &Forwarding) -> Option<SetupStep> {
    match forwarding {
        Forwarding::Waiting { step, .. } => Some(*step),
        _ => None,
    }
}

fn hint(forwarding: &Forwarding) -> Option<ForwardingHint> {
    match forwarding {
        Forwarding::On { hint, .. } => hint.clone(),
        _ => None,
    }
}

async fn forwarding_core(name: &str) -> (Core, Arc<Mutex<Edge>>, TestDir, String) {
    let dir = TestDir::new(name);
    let edge = Arc::new(Mutex::new(Edge::default()));
    let url = serve(edge.clone()).await;
    fs::write(dir.path().join(SERVER_FILE), url.clone() + "\n").unwrap();
    let core = signed_in(dir.path(), url.clone());
    keep_token(&core, &url);
    core.set_up_forwarding("f".into()).await.unwrap();
    (core, edge, dir, url)
}

#[tokio::test]
async fn sets_up_checks_fetches_and_turns_off() {
    let dir = TestDir::new("lifecycle");
    let edge = Arc::new(Mutex::new(Edge::default()));
    let url = serve(edge.clone()).await;
    fs::write(dir.path().join(SERVER_FILE), url.clone() + "\n").unwrap();
    let core = signed_in(dir.path(), url.clone());
    keep_token(&core, &url);

    assert_eq!(state(&core.forwarding_status("f".into())), "off");
    assert!(matches!(
        core.fetch_forwarded_otp("f".into(), 0).await,
        Err(CoreError::ForwardingOff {
            kind: ForwardingOffKind::NotSetUp,
            ..
        })
    ));

    let set_up = core.set_up_forwarding("f-setup".into()).await.unwrap();
    let Forwarding::Waiting {
        address, sender, ..
    } = &set_up
    else {
        panic!("{set_up:?}");
    };
    assert_eq!(address, "otp+k3f9x2ab7q@vmate.aster0.dev");
    assert_eq!(sender, vmate_domain::forwarding::VTOP_OTP_SENDER);
    {
        let edge = edge.lock().unwrap();
        let reqs: Vec<&str> = edge.requests.iter().map(|r| r.path.as_str()).collect();
        assert_eq!(reqs, ["auth:token", "mail:register"]);
        assert!(edge.requests.iter().all(|r| r.flow == "f-setup"));
        assert_eq!(edge.requests[1].body, json!({}));
    }
    // Idempotent when already set up.
    core.set_up_forwarding("f".into()).await.unwrap();
    assert_eq!(edge.lock().unwrap().requests.len(), 2);

    // Check before any mail arrives.
    let checked = core.check_forwarding("f".into()).await.unwrap();
    assert_eq!(state(&checked), "waiting");
    assert_eq!(state(&core.mark_forwarding_done("f".into())), "waiting");
    assert_eq!(
        edge.lock().unwrap().requests.last().unwrap().body,
        json!({ "id": ID })
    );

    // Sealed confirmation decrypts and verifies college sender via saved regno.
    seal(
        &core,
        &edge,
        json!({ "kind": "gmail_confirm", "code": "981234567", "link": null, "requester": "a.22bce0001@vitapstudent.ac.in", "sentAt": 1_700_000_000 }),
    );
    let checked = core.check_forwarding("f".into()).await.unwrap();
    let confirm = confirmation(&checked).unwrap();
    assert_eq!(
        (
            state(&checked),
            confirm.from,
            last_mail_at(&checked),
            last_otp_at(&checked)
        ),
        (
            "waiting",
            ConfirmFrom::CollegeInbox,
            Some(1_700_000_000),
            None
        )
    );
    assert_eq!(
        confirm.confirm_by,
        ConfirmBy::Code {
            code: "981234567".into()
        }
    );
    assert_eq!(core.fetch_forwarded_otp("f".into(), 0).await, Ok(None));

    // Sealed OTP promotes to On, enforces recency window, and keeps secrets out of forwarding.json.
    let sent = now();
    seal(
        &core,
        &edge,
        json!({ "kind": "otp", "code": "401295", "sentAt": sent }),
    );
    assert_eq!(
        core.fetch_forwarded_otp("f".into(), sent - 30).await,
        Ok(Some("401295".into()))
    );
    assert_eq!(
        core.fetch_forwarded_otp("f".into(), sent + 120).await,
        Ok(None)
    );
    let status = core.forwarding_status("f".into());
    assert_eq!((state(&status), last_otp_at(&status)), ("on", Some(sent)));
    let saved = fs::read_to_string(dir.path().join(FILE)).unwrap();
    assert!(!saved.contains("secret") && !saved.contains("seed"));

    // Turn off removes local file and sends mail:remove.
    core.turn_off_forwarding("f-off".into()).await.unwrap();
    {
        let edge = edge.lock().unwrap();
        let last = edge.requests.last().unwrap();
        assert_eq!(
            (last.path.as_str(), last.flow.as_str()),
            ("mail:remove", "f-off")
        );
        assert_eq!(last.body, json!({ "id": ID, "everywhere": false }));
    }
    assert_eq!(state(&core.forwarding_status("f".into())), "off");
    assert!(!dir.path().join(FILE).exists());

    // Deleted on server: mail:join receives fromId and returns null -> forgotten as AddressDeleted.
    core.set_up_forwarding("f".into()).await.unwrap();
    edge.lock().unwrap().gone = true;
    assert!(matches!(
        core.check_forwarding("f".into()).await,
        Err(CoreError::ForwardingOff {
            kind: ForwardingOffKind::AddressDeleted,
            ..
        })
    ));
    assert_eq!(state(&core.forwarding_status("f".into())), "off");
    let edge = edge.lock().unwrap();
    let join = edge
        .requests
        .iter()
        .rev()
        .find(|r| r.path == "mail:join")
        .unwrap();
    assert_eq!(join.body, json!({ "fromId": ID }));
    assert_eq!(
        edge.requests
            .iter()
            .filter(|r| r.path == "auth:token")
            .count(),
        1
    );
    assert!(edge.requests.iter().all(|r| r.signed));
}

#[tokio::test]
async fn setup_guards_sign_in_proof_demo_offline_and_device_sig() {
    // Requires VTOP sign-in.
    let dir = TestDir::new("guards");
    let core = Core::for_test(dir.path());
    assert_eq!(
        core.set_up_forwarding("f".into()).await,
        Err(CoreError::NotSignedIn)
    );
    assert!(!dir.path().join(FILE).exists());

    // Demo account refuses without contacting server.
    let edge = Arc::new(Mutex::new(Edge::default()));
    let url = serve(edge.clone()).await;
    fs::write(dir.path().join(SERVER_FILE), &url).unwrap();
    let client = vtop_client::VtopClient::builder()
        .with_session(&vtop_client::SessionState {
            cookies: String::new(),
            csrf_token: None,
            registration_number: None,
            otp_issued_at: None,
            logged_in_at: None,
        })
        .unwrap();
    core.install(crate::Session::for_test(
        client,
        crate::Account {
            username: crate::demo::USERNAME.into(),
            password: crate::demo::PASSWORD.into(),
            registration_number: None,
        },
    ));
    assert!(matches!(
        core.set_up_forwarding("f-demo".into()).await,
        Err(CoreError::Other { .. })
    ));
    assert!(edge.lock().unwrap().requests.is_empty());

    // Signed-in real student without token or proof network fails before sending anything.
    let real = signed_in(dir.path(), url.clone());
    let gate = consent::tests::no(&real);
    assert!(matches!(
        real.set_up_forwarding("f".into()).await,
        Err(CoreError::Other { .. })
    ));
    assert_eq!(gate.asks(), 0);
    assert!(edge.lock().unwrap().requests.is_empty());

    // Device signature binds signed_call to this install's key.
    real.signed_call("f", Kind::Mutation, "auth:proveStart", &json!({}))
        .await
        .unwrap();
    assert!(edge.lock().unwrap().requests[0].signed);
    let key = device_sig::public_key(real.device().seed.expose()).unwrap();
    let other = device_sig::generate_seed();
    let sig = device_sig::sign(&other, "CALL", "/auth:proveStart", now(), b"{}").unwrap();
    assert!(!device_sig::verify(
        &key,
        &sig,
        "CALL",
        "/auth:proveStart",
        now(),
        b"{}"
    ));

    // Offline preserves saved address across check and turn-off.
    let off_dir = TestDir::new("offline");
    let off_core = Core::for_test(off_dir.path());
    off_core
        .dev_set_forwarding_server("f".into(), Some("http://127.0.0.1:9".into()))
        .unwrap();
    off_core.set_feature_flags_for_test(vmate_domain::shell::FeatureFlags::all_enabled());
    off_core.write(
        FILE,
        &json!({ "server": "http://127.0.0.1:9", "id": ID, "address": "a@b" }),
    );
    keep_token(&off_core, "http://127.0.0.1:9");
    assert_eq!(
        off_core.check_forwarding("f".into()).await,
        Err(CoreError::Offline)
    );
    assert_eq!(
        off_core.turn_off_forwarding("f".into()).await,
        Err(CoreError::Offline)
    );
    assert_eq!(state(&off_core.forwarding_status("f".into())), "waiting");
}

#[tokio::test]
async fn queued_leave_and_server_sign_out_ordering() {
    // Local sign-out queues mail:leave, retries after 500, and waits when identity is absent.
    let (core, edge, dir, url) = forwarding_core("leave").await;
    core.sign_out_here("f-out");
    assert!(!dir.path().join(FILE).exists() && dir.path().join(LEAVE_FILE).exists());
    edge.lock().unwrap().canned.insert(
        "mail:leave".into(),
        [(
            500,
            json!({ "code": "server_error", "error": "Try again." }),
        )]
        .into(),
    );
    core.leave_old_forwarding("f".into()).await.unwrap();
    assert!(dir.path().join(LEAVE_FILE).exists());

    // Without identity, queued leave waits until an identity is available.
    core.forget_identity();
    core.leave_old_forwarding("f".into()).await.unwrap();
    assert!(dir.path().join(LEAVE_FILE).exists());
    keep_token(&core, &url);
    core.leave_old_forwarding("f-leave".into()).await.unwrap();
    assert!(!dir.path().join(LEAVE_FILE).exists());
    {
        let edge = edge.lock().unwrap();
        let last = edge.requests.last().unwrap();
        assert_eq!(
            (last.path.as_str(), last.flow.as_str(), &last.body),
            ("mail:leave", "f-leave", &json!({ "id": ID }))
        );
    }
    let count = edge.lock().unwrap().requests.len();
    core.leave_old_forwarding("f".into()).await.unwrap();
    assert_eq!(edge.lock().unwrap().requests.len(), count);

    // Server sign-out leaves mailbox first, then calls auth:signOut, leaving nothing queued.
    let (c2, e2, d2, _) = forwarding_core("signout").await;
    e2.lock()
        .unwrap()
        .canned
        .insert("auth:signOut".into(), [(200, Value::Null)].into());
    c2.sign_out_of_server("f-s".into(), true).await.unwrap();
    let sent = paths(&e2);
    let tail: Vec<&str> = sent
        .iter()
        .rev()
        .take(2)
        .rev()
        .map(String::as_str)
        .collect();
    assert_eq!(tail, ["mail:leave", "auth:signOut"]);
    assert_eq!(
        e2.lock().unwrap().requests.last().unwrap().body,
        json!({ "everywhere": true })
    );
    assert!(!d2.path().join(FILE).exists() && c2.device().refresh.is_none());
    c2.sign_out_here("f-out");
    assert!(!d2.path().join(LEAVE_FILE).exists());

    // Full sign-out still signs out locally if auth:signOut fails.
    let (c3, e3, d3, _) = forwarding_core("signout-fail").await;
    e3.lock().unwrap().canned.insert(
        "auth:signOut".into(),
        [(
            500,
            json!({ "code": "server_error", "error": "Try again." }),
        )]
        .into(),
    );
    c3.sign_out("f-all".into(), false).await;
    assert!(c3.signed_in_user("f".into()).is_none() && !d3.path().join(FILE).exists());
    let sent = paths(&e3);
    assert!(
        sent.iter().position(|p| p == "mail:leave").unwrap()
            < sent.iter().position(|p| p == "auth:signOut").unwrap()
    );
}

#[tokio::test]
async fn needs_rejoin_inbox_check_phones_and_local_leave() {
    let dir = TestDir::new("rejoin");
    let edge = Arc::new(Mutex::new(Edge::default()));
    let url = serve(edge.clone()).await;
    fs::write(dir.path().join(SERVER_FILE), url.clone() + "\n").unwrap();
    let core = signed_in(dir.path(), url.clone());
    keep_token(&core, &url);
    let write_rejoin = |id: &str| {
        core.write(
            FILE,
            &json!({
                "server": url, "id": id, "address": format!("otp+{ID}@vmate.aster0.dev"),
                "owner_claimed": true, "ready": true, "last_mail_at": 5, "last_otp_at": 5,
            }),
        );
    };
    let joined_reply = json!({ "id": ID, "address": format!("otp+{ID}@vmate.aster0.dev") });

    // (a) Ok(inbox) while NeedsRejoin promotes straight to Joined keeping setup.
    write_rejoin(ID);
    assert_eq!(state(&core.forwarding_status("f".into())), "waiting");
    core.pull("f").await.unwrap();
    assert!(matches!(
        core.mailbox_state(),
        MailboxState::Joined {
            setup: Setup::Active {
                last_otp_at: Some(5),
                ..
            },
            ..
        }
    ));

    // (b) 404 MailboxNotFound during OTP pull rejoins via mail:join (never mail:register) and retries inbox.
    write_rejoin(ID);
    {
        let mut e = edge.lock().unwrap();
        e.requests.clear();
        e.canned.insert(
            "mail:inbox".into(),
            [(404, json!({ "code": ServerCode::MailboxNotFound.as_str(), "error": "No such forwarding address." }))].into(),
        );
        e.canned.insert(
            "mail:join".into(),
            [(200, joined_reply.clone()), (200, joined_reply)].into(),
        );
    }
    assert_eq!(core.fetch_forwarded_otp("f".into(), 0).await, Ok(None));
    assert_eq!(paths(&edge), ["mail:inbox", "mail:join", "mail:inbox"]);
    assert_eq!(edge.lock().unwrap().requests[1].body, json!({}));
    assert_eq!(last_otp_at(&core.forwarding_status("f".into())), Some(5));
    // Already joined: keep_forwarding asks nothing.
    core.keep_forwarding("f".into()).await.unwrap();
    assert_eq!(paths(&edge).len(), 3);

    // (c) Account holds another address: keep_forwarding moves to it and resets setup.
    write_rejoin("zzzzzzzzzz");
    core.keep_forwarding("f".into()).await.unwrap();
    let moved = core.forwarding_status("f".into());
    assert_eq!(
        (
            core.saved_mailbox().unwrap().1.as_str(),
            state(&moved),
            last_mail_at(&moved)
        ),
        (ID, "waiting", None)
    );

    // (d) mail:devices 404 while NeedsRejoin reports NeedsSignIn and keeps the address on disk.
    write_rejoin(ID);
    edge.lock().unwrap().canned.insert(
        "mail:devices".into(),
        [(404, json!({ "code": ServerCode::MailboxNotFound.as_str(), "error": "No such forwarding address." }))].into(),
    );
    assert!(matches!(
        core.forwarding_phones("f".into()).await,
        Err(CoreError::ForwardingOff {
            kind: ForwardingOffKind::NeedsSignIn,
            ..
        })
    ));
    assert!(core.saved_mailbox().is_some());

    // (e) mail:join returning null forgets address as AddressDeleted.
    edge.lock()
        .unwrap()
        .canned
        .insert("mail:join".into(), [(200, Value::Null)].into());
    assert!(matches!(
        core.check_forwarding("f".into()).await,
        Err(CoreError::ForwardingOff {
            kind: ForwardingOffKind::AddressDeleted,
            ..
        })
    ));
    assert_eq!(core.mailbox_state(), MailboxState::Off);

    // (f) Unauthenticated while NeedsRejoin keeps address on pull / delete-everywhere,
    // but allows local turn-off.
    write_rejoin(ID);
    core.forget_identity();
    assert!(matches!(
        core.pull("f").await,
        Err(CoreError::ForwardingOff {
            kind: ForwardingOffKind::NeedsSignIn,
            ..
        })
    ));
    assert!(core.leave_forwarding("f", true).await.is_err());
    assert!(matches!(
        core.mailbox_state(),
        MailboxState::NeedsRejoin { .. }
    ));
    core.turn_off_forwarding("f".into()).await.unwrap();
    assert_eq!(core.mailbox_state(), MailboxState::Off);
}

#[tokio::test]
async fn moved_address_device_removed_and_sign_out_race() {
    let (core, edge, _dir, url) = forwarding_core("moved").await;

    // Moved on server -> follows new address with fresh setup; deleted -> AddressDeleted.
    {
        let mut e = edge.lock().unwrap();
        e.gone = true;
        e.moved_to = Some("zzzzzzzzzz".into());
    }
    assert!(matches!(
        core.fetch_forwarded_otp("f".into(), 0).await,
        Err(CoreError::Other { .. })
    ));
    assert_eq!(
        core.mailbox_state(),
        MailboxState::Joined {
            mailbox: Mailbox {
                server: url.clone(),
                id: "zzzzzzzzzz".into(),
                address: "otp+zzzzzzzzzz@vmate.aster0.dev".into()
            },
            setup: Setup::NEW,
        }
    );
    edge.lock().unwrap().moved_to = None;
    assert!(matches!(
        core.fetch_forwarded_otp("f".into(), 0).await,
        Err(CoreError::ForwardingOff {
            kind: ForwardingOffKind::AddressDeleted,
            ..
        })
    ));
    assert_eq!(core.mailbox_state(), MailboxState::Off);

    // DeviceRemoved forgets address; missing identity reports NeedsSignIn.
    edge.lock().unwrap().gone = false;
    core.set_up_forwarding("f".into()).await.unwrap();
    edge.lock().unwrap().canned.insert(
        "mail:inbox".into(),
        [(403, json!({ "code": ServerCode::DeviceRemoved.as_str(), "error": "This phone was removed." }))].into(),
    );
    assert!(matches!(
        core.check_forwarding("f".into()).await,
        Err(CoreError::ForwardingOff {
            kind: ForwardingOffKind::DeviceRemoved,
            ..
        })
    ));
    assert_eq!(core.mailbox_state(), MailboxState::Off);

    keep_token(&core, &url);
    core.set_up_forwarding("f".into()).await.unwrap();
    core.forget_identity();
    assert!(matches!(
        core.check_forwarding("f".into()).await,
        Err(CoreError::ForwardingOff {
            kind: ForwardingOffKind::NeedsSignIn,
            ..
        })
    ));

    // Sign-out racing with save_new_mailbox queues leave; existing mailbox is not overwritten.
    core.forget_forwarding(ID);
    let slot = core.current().unwrap();
    let username = slot.read().await.account.username.clone();
    core.uninstall();
    assert_eq!(
        core.save_new_mailbox(&slot, mailbox(ID)),
        Err(CoreError::NotSignedIn)
    );
    assert_eq!(core.mailbox_state(), MailboxState::Off);
    assert_eq!(core.read::<Vec<LeaveEntry>>(LEAVE_FILE).unwrap()[0].id, ID);
    core.put(crate::Signed::In {
        slot: slot.clone(),
        username,
    });
    core.save_new_mailbox(&slot, mailbox("zzzzzzzzzz")).unwrap();
    core.save_new_mailbox(&slot, mailbox(ID)).unwrap();
    assert_eq!(core.saved_mailbox().unwrap().1, "zzzzzzzzzz");
}

#[tokio::test]
async fn confirmation_progress_ignore_and_confirmed_at_roundtrip() {
    let (core, edge, dir, _url) = forwarding_core("progress").await;
    let seal_box = |payload: Value| {
        mail_seal::seal(&core.device().seal_key, ID, payload.to_string().as_bytes()).unwrap()
    };

    // Stale progress file is wiped when a new mailbox is saved.
    let slot = core.current().unwrap();
    core.forget_forwarding(ID);
    core.write(
        PROGRESS_FILE,
        &Progress {
            id: ID.into(),
            confirm_opened_at: Some(999),
            ..Progress::default()
        },
    );
    core.save_new_mailbox(&slot, mailbox(ID)).unwrap();
    assert!(!dir.path().join(PROGRESS_FILE).exists());

    // Older server omitting confirmedAt stays at AddAddress; server sending confirmedAt advances to Filter.
    edge.lock().unwrap().canned.insert(
        "mail:inbox".into(),
        [
            (200, json!({ "sealed": null })),
            (200, json!({ "sealed": null, "confirmation": null, "confirmedAt": 1_700_000_000, "lastOtpAt": null })),
        ]
        .into(),
    );
    let old = core.check_forwarding("f".into()).await.unwrap();
    assert_eq!(
        (step(&old), readiness(&old)),
        (
            Some(SetupStep::AddAddress),
            ForwardingReadiness::NeedsConfirmation
        )
    );
    let by_ts = core.check_forwarding("f".into()).await.unwrap();
    assert_eq!(
        (
            step(&by_ts),
            readiness(&by_ts),
            last_mail_at(&by_ts),
            confirmation(&by_ts)
        ),
        (
            Some(SetupStep::Filter),
            ForwardingReadiness::NeedsFilter,
            Some(1_700_000_000),
            None
        )
    );

    // Ignoring a wrong confirmation is local-only and returns to Filter; mark_done then turns On.
    seal(
        &core,
        &edge,
        json!({ "kind": "gmail_confirm", "code": "222", "link": null, "requester": "wrong@gmail.com", "sentAt": 1_700_000_100 }),
    );
    let wrong = core.check_forwarding("f".into()).await.unwrap();
    assert_eq!(
        (step(&wrong), confirmation(&wrong).unwrap().from),
        (Some(SetupStep::Confirm), ConfirmFrom::Unknown)
    );
    let reqs_before = edge.lock().unwrap().requests.len();
    assert_eq!(
        step(&core.ignore_forwarding_confirm("f".into())),
        Some(SetupStep::Filter)
    );
    assert_eq!(edge.lock().unwrap().requests.len(), reqs_before);
    assert_eq!(state(&core.mark_forwarding_done("f".into())), "on");

    // Typed OTP hint persists in progress file and clears on dismiss; forwarding.json stays compatible.
    assert_eq!(
        hint(&core.note_typed_otp("f".into(), 20)),
        Some(ForwardingHint::TypedOtp { at: 20 })
    );
    assert_eq!(hint(&core.dismiss_forwarding_hint("f".into())), None);
    let stored: StoredMailbox =
        serde_json::from_slice(&fs::read(dir.path().join(FILE)).unwrap()).unwrap();
    assert!(
        stored.ready && stored.confirmation.is_none() && dir.path().join(PROGRESS_FILE).exists()
    );

    // Newer confirmation while On is shown, persists in progress, hides on open, and is superseded by OTP.
    let newer = seal_box(json!({
        "kind": "gmail_confirm", "code": "123456789",
        "link": "https://mail-settings.google.com/mail/vf-abc",
        "requester": "a.22bce0001@vitapstudent.ac.in", "sentAt": 1_700_000_200,
    }));
    edge.lock().unwrap().canned.insert(
        "mail:inbox".into(),
        [
            (200, json!({ "sealed": newer, "confirmation": null, "confirmedAt": 1_700_000_200, "lastOtpAt": 1_700_000_100 })),
            (200, json!({ "sealed": null, "confirmation": newer, "confirmedAt": 1_700_000_200, "lastOtpAt": 1_700_000_100 })),
        ]
        .into(),
    );
    let shown = confirmation(&core.check_forwarding("f".into()).await.unwrap()).unwrap();
    assert_eq!(
        (shown.sent_at, shown.from),
        (1_700_000_200, ConfirmFrom::CollegeInbox)
    );
    assert_eq!(
        confirmation(&core.opened_forwarding_confirm("f".into())),
        None
    );
    assert_eq!(
        confirmation(&core.check_forwarding("f".into()).await.unwrap()),
        None
    );

    // Turning off removes progress file alongside forwarding.json.
    core.turn_off_forwarding("f".into()).await.unwrap();
    assert!(!dir.path().join(PROGRESS_FILE).exists());
}

#[tokio::test]
async fn mail_regno_reads_core_sources_without_keystore_or_cross_student_leak() {
    let dir = TestDir::new("regno");
    let edge = Arc::new(Mutex::new(Edge::default()));
    let url = serve(edge.clone()).await;
    let core = signed_in(dir.path(), url.clone());
    core.write(
        FILE,
        &json!({
            "server": url, "id": ID, "address": format!("otp+{ID}@vmate.aster0.dev"),
            "joined": true, "ready": false, "last_mail_at": 10,
            "confirmation": { "code": "1", "link": null, "requester": "a.22bce0001@vitapstudent.ac.in", "sent_at": 10 }
        }),
    );
    let from = || {
        confirmation(&core.forwarding_status("f".into()))
            .unwrap()
            .from
    };

    // No VTOP regno saved anywhere -> NotSaid.
    assert_eq!(from(), ConfirmFrom::NotSaid);

    // Fallback: refresh token on this server.
    keep_token(&core, &url);
    assert_eq!(from(), ConfirmFrom::CollegeInbox);
    core.forget_identity();

    // Fallback: cached profile.json.
    let profile_path = dir.path().join(PAGES).join(spec::PROFILE.file);
    fs::create_dir_all(profile_path.parent().unwrap()).unwrap();
    fs::write(
        &profile_path,
        json!({ "name": "A", "registration_number": "22BCE0001", "vit_email": "",
            "program": "", "school": "", "photo": "", "update_time": 0, "sections": [] })
        .to_string(),
    )
    .unwrap();
    assert_eq!(from(), ConfirmFrom::CollegeInbox);
    fs::remove_file(&profile_path).unwrap();

    // Fallback: session.json matching username.
    fs::write(
        dir.path().join(crate::SESSION),
        json!({ "username": "22BCE0001", "registration_number": "22BCE0001" }).to_string(),
    )
    .unwrap();
    assert_eq!(from(), ConfirmFrom::CollegeInbox);
    fs::remove_file(dir.path().join(crate::SESSION)).unwrap();

    // Fallback: sealed account.json without opening Keystore, and no leak across rename_student.
    fs::write(
        dir.path().join(crate::ACCOUNT),
        json!({ "username": "22BCE0001", "sealed": "unreadable", "registration_number": "22BCE0001" }).to_string(),
    )
    .unwrap();
    assert_eq!(from(), ConfirmFrom::CollegeInbox);

    keep_token(&core, &url);
    let slot = core.current().unwrap();
    core.rename_student(&slot, "22BCE9999");
    assert_eq!(from(), ConfirmFrom::NotSaid);
}
