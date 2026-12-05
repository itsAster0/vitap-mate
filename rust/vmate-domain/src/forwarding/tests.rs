use serde_json::{Value, json};
use vtop_proto::types::StudentProfile;

use super::*;

const ID: &str = "k3f9x2ab7q";

fn forwarding_off() -> Forwarding {
    Forwarding::Off {
        sender: VTOP_OTP_SENDER.into(),
        readiness: ForwardingReadiness::Off,
        uses: ForwardingReadiness::Off.uses(),
    }
}

fn forwarding_waiting(step: SetupStep) -> Forwarding {
    Forwarding::Waiting {
        address: "otp+x@vmate.aster0.dev".into(),
        sender: VTOP_OTP_SENDER.into(),
        confirmation: None,
        last_mail_at: Some(10),
        readiness: ForwardingReadiness::NeedsFilter,
        uses: ForwardingReadiness::NeedsFilter.uses(),
        step,
        college_mail: None,
    }
}

fn forwarding_on(
    hint: Option<ForwardingHint>,
    confirmation: Option<GmailConfirmation>,
) -> Forwarding {
    Forwarding::On {
        address: "otp+x@vmate.aster0.dev".into(),
        sender: VTOP_OTP_SENDER.into(),
        last_otp_at: Some(20),
        last_mail_at: Some(20),
        readiness: ForwardingReadiness::Ready,
        uses: ForwardingReadiness::Ready.uses(),
        hint,
        confirmation,
        college_mail: None,
    }
}

fn mailbox(id: &str) -> Mailbox {
    Mailbox {
        server: "https://vmate.aster0.dev".into(),
        id: id.into(),
        address: format!("otp+{id}@vmate.aster0.dev"),
    }
}

fn confirm(sent_at: i64) -> MailPayload {
    MailPayload::GmailConfirm {
        code: Some("981234567".into()),
        link: Some("https://evil.example/mail/vf-x".into()),
        requester: None,
        sent_at,
    }
}

fn parse(stored: Value) -> Result<MailboxState, &'static str> {
    MailboxState::try_from(serde_json::from_value::<StoredMailbox>(stored).unwrap())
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

fn confirmation(forwarding: &Forwarding) -> Option<GmailConfirmation> {
    match forwarding {
        Forwarding::Waiting { confirmation, .. } | Forwarding::On { confirmation, .. } => {
            confirmation.clone()
        }
        Forwarding::Off { .. } => None,
    }
}

#[test]
fn phase_busy_finish_and_quiet_check_rules() {
    let idle = ForwardingPhase::Idle {
        status: Some(forwarding_waiting(SetupStep::Filter)),
    };
    let busy = idle.start(ForwardingOp::TurnOff).unwrap();
    assert_eq!(busy.busy(), Some(ForwardingOp::TurnOff));
    assert_eq!(busy.start(ForwardingOp::Setup), None);
    for op in [
        ForwardingOp::Confirm,
        ForwardingOp::IgnoreConfirm,
        ForwardingOp::Dismiss,
        ForwardingOp::MarkDone,
    ] {
        assert_eq!(idle.start(op), None, "{op:?}");
    }
    let shown = busy.shown(forwarding_off());
    assert_eq!(
        shown,
        ForwardingPhase::Busy {
            op: ForwardingOp::TurnOff,
            status: Some(forwarding_off())
        }
    );
    assert_eq!(
        shown.finish(),
        ForwardingPhase::Idle {
            status: Some(forwarding_off())
        }
    );

    let c = GmailConfirmation {
        confirm_by: ConfirmBy::Link {
            link: "https://mail.google.com/c".into(),
        },
        requester: Some("a@vitapstudent.ac.in".into()),
        sent_at: 30,
        from: ConfirmFrom::CollegeInbox,
    };
    assert!(forwarding_waiting(SetupStep::Filter).worth_quiet_check());
    assert!(!forwarding_waiting(SetupStep::Rejoining).worth_quiet_check());
    assert!(!forwarding_on(None, None).worth_quiet_check());
    assert!(forwarding_on(Some(ForwardingHint::TypedOtp { at: 30 }), None).worth_quiet_check());
    assert!(forwarding_on(None, Some(c)).worth_quiet_check());
    assert!(!forwarding_off().worth_quiet_check());
}

#[test]
fn otps_are_valid_and_recent() {
    let otp = |text: &str| serde_json::from_str::<MailPayload>(text).unwrap();
    let fresh = otp(r#"{"kind":"otp","code":"401295","sentAt":1000}"#);
    assert_eq!(fresh.otp_since(1000, 0), Some("401295"));
    assert_eq!(fresh.otp_since(1003, VTOP_SLACK_SECS), Some("401295"));
    assert_eq!(fresh.otp_since(1006, VTOP_SLACK_SECS), None);
    assert_eq!(
        fresh.otp_since(1000 + CLOCK_SKEW_SECS, CLOCK_SKEW_SECS),
        Some("401295")
    );
    assert_eq!(
        fresh.otp_since(1001 + CLOCK_SKEW_SECS, CLOCK_SKEW_SECS),
        None
    );
    assert_eq!(
        otp(r#"{"kind":"otp","code":"jut94h+J*N","sentAt":1000}"#).otp_since(1000, 0),
        Some("jut94h+J*N")
    );
    assert_eq!(
        otp(r#"{"kind":"otp","code":"xK$R4K33fR","sentAt":1000}"#).otp_since(1000, 0),
        Some("xK$R4K33fR")
    );
    assert_eq!(
        otp(r#"{"kind":"otp","code":"12345","sentAt":1000}"#).otp_since(0, 0),
        None
    );
    assert_eq!(
        otp(r#"{"kind":"otp","code":"bad otp","sentAt":1000}"#).otp_since(0, 0),
        None
    );
    let confirm = otp(
        r#"{"kind":"gmail_confirm","code":null,"link":"https://mail-settings.google.com/mail/vf-x","requester":null,"sentAt":5}"#,
    );
    assert_eq!(
        (confirm.kind(), confirm.otp_since(0, 0)),
        ("gmail_confirm", None)
    );
    assert!(serde_json::from_str::<MailPayload>(r#"{"kind":"other","sentAt":1}"#).is_err());

    assert_eq!(otp_window(Some(1000), 500), (1000, VTOP_SLACK_SECS));
    assert_eq!(otp_window(None, 500), (500, CLOCK_SKEW_SECS));
}

#[test]
fn opens_only_gmail_confirm_links() {
    let ok = "https://mail-settings.google.com/mail/vf-%5BAN%5D-abc";
    assert_eq!(gmail_link(ok).as_deref(), Some(ok));
    assert!(gmail_link("https://google.com/mail/vf-x").is_some());
    for bad in [
        "http://mail.google.com/mail/vf-x",
        "https://mail.google.com.evil.example/mail/vf-x",
        "https://evilgoogle.com/mail/vf-x",
        "https://user@mail.google.com/mail/vf-x",
        "https://mail.google.com/other",
        "intent://mail.google.com/mail/vf-x",
        "https://www.google.com/mail/vf-/../../url?q=https://evil.example",
        "https://www.google.com/mail/vf-x\\..\\..\\url",
        "https://mail.google.com/mail/vf-",
    ] {
        assert_eq!(gmail_link(bad), None, "{bad}");
    }
}

#[test]
fn tells_who_confirmed() {
    let profile: StudentProfile = serde_json::from_value(json!({
        "name": "A", "registration_number": "22BCE0001", "vit_email": "odd.name@vitapstudent.ac.in",
        "program": "", "school": "", "photo": "", "update_time": 0,
        "sections": [{ "title": "PERSONAL", "groups": [{ "title": "", "fields": [
            { "label": "Email", "value": "Me@Gmail.com, other@x.in" } ] }] }],
    }))
    .unwrap();
    let p = Some(&profile);
    let r = Some("22BCE0001");
    let mut padded = profile.clone();
    padded.vit_email = "  odd.name@vitapstudent.ac.in \n".into();

    for (requester, regno, prof, expected) in [
        (
            Some("a.22bce0001@vitapstudent.ac.in"),
            r,
            None,
            ConfirmFrom::CollegeInbox,
        ),
        (
            Some(" Ann <A.22BCE0001@VITAPSTUDENT.AC.IN> "),
            r,
            None,
            ConfirmFrom::CollegeInbox,
        ),
        (
            Some("odd.name@vitapstudent.ac.in"),
            None,
            p,
            ConfirmFrom::CollegeInbox,
        ),
        (
            Some("odd.name@vitapstudent.ac.in"),
            None,
            Some(&padded),
            ConfirmFrom::CollegeInbox,
        ),
        (
            Some("b.22bce0002@vitapstudent.ac.in"),
            r,
            p,
            ConfirmFrom::Unknown,
        ),
        (Some("me@gmail.com"), r, p, ConfirmFrom::OwnOther),
        (Some("someone@gmail.com"), r, p, ConfirmFrom::Unknown),
        (Some("someone@gmail.com"), r, None, ConfirmFrom::Unknown),
        (None, r, p, ConfirmFrom::NotSaid),
        (Some("  "), r, p, ConfirmFrom::NotSaid),
        (
            Some("a.22bce0001@vitapstudent.ac.in"),
            None,
            None,
            ConfirmFrom::NotSaid,
        ),
        (
            Some("someone@gmail.com"),
            Some("   "),
            None,
            ConfirmFrom::NotSaid,
        ),
    ] {
        assert_eq!(confirm_from(requester, regno, prof), expected);
    }
}

#[test]
fn stored_files_of_every_version_read_and_drop_foreign_links() {
    let base = json!({ "server": "https://vmate.aster0.dev", "id": ID, "address": "a@b" });
    let with = |extra: Value| {
        let mut file = base.clone();
        file.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        file
    };
    let m = Mailbox {
        server: "https://vmate.aster0.dev".into(),
        id: ID.into(),
        address: "a@b".into(),
    };
    assert_eq!(
        parse(base.clone()),
        Ok(MailboxState::NeedsRejoin {
            mailbox: m.clone(),
            kept: Setup::NEW
        })
    );
    assert_eq!(
        parse(with(
            json!({ "owner_claimed": true, "ready": true, "last_mail_at": 5, "last_otp_at": 5 })
        )),
        Ok(MailboxState::NeedsRejoin {
            mailbox: m.clone(),
            kept: Setup::Active {
                last_mail_at: Some(5),
                last_otp_at: Some(5),
                confirmation: None
            }
        })
    );
    let conf = json!({ "code": "1", "link": null, "requester": null, "sent_at": 7 });
    let waiting = parse(with(
        json!({ "joined": true, "last_mail_at": 7, "confirmation": conf }),
    ))
    .unwrap();
    assert!(matches!(
        &waiting,
        MailboxState::Joined {
            setup: Setup::Waiting {
                confirmation: Some(_),
                last_mail_at: Some(7)
            },
            ..
        }
    ));
    assert_eq!(
        parse(with(
            json!({ "joined": true, "ready": true, "confirmation": conf })
        )),
        Ok(MailboxState::Joined {
            mailbox: m.clone(),
            setup: Setup::Active {
                last_mail_at: None,
                last_otp_at: None,
                confirmation: None
            }
        })
    );
    assert!(matches!(
        parse(with(json!({ "joined": true, "last_otp_at": 9 }))),
        Ok(MailboxState::Joined {
            setup: Setup::Active { .. },
            ..
        })
    ));
    assert!(parse(json!({ "server": "s", "id": "", "address": "a@b" })).is_err());

    // Pre-signed v1 file with secret/private_key is rejected by deny_unknown_fields.
    let legacy = json!({
        "server": "https://vmate-api.aster0.dev", "id": ID, "address": "a@b",
        "secret": "ms_x", "private_key": "pk", "device_id": "d", "device_secret": "ds", "ready": true,
    });
    assert!(serde_json::from_value::<StoredMailbox>(legacy).is_err());

    // Roundtrip preserves backwards-compatible wire shape.
    for state in [
        waiting,
        MailboxState::NeedsRejoin {
            mailbox: m.clone(),
            kept: Setup::Active {
                last_mail_at: Some(5),
                last_otp_at: Some(5),
                confirmation: None,
            },
        },
        MailboxState::Joined {
            mailbox: m,
            setup: Setup::NEW,
        },
    ] {
        let stored = serde_json::to_value(state.stored().unwrap()).unwrap();
        assert!(stored.get("owner_claimed").is_none());
        assert!(stored["joined"].is_boolean() && stored["ready"].is_boolean());
        assert_eq!(parse(stored), Ok(state));
    }
    assert_eq!(MailboxState::Off.stored(), None);

    // Kept Gmail link roundtrips; foreign link from an older app is dropped on read.
    let file = json!({
        "server": "s", "id": "i", "address": "a@b", "joined": true, "ready": false,
        "last_mail_at": 10, "last_otp_at": null,
        "confirmation": {
            "code": "981234567",
            "link": "https://mail-settings.google.com/mail/vf-abc",
            "requester": "me@vitapstudent.ac.in",
            "sent_at": 10,
        },
    });
    let state = parse(file.clone()).unwrap();
    let MailboxState::Joined {
        setup: Setup::Waiting {
            confirmation: Some(kept),
            ..
        },
        ..
    } = &state
    else {
        panic!("{state:?}");
    };
    assert!(matches!(kept.confirm_by, ConfirmBy::CodeAndLink { .. }));
    assert_eq!(serde_json::to_value(state.stored().unwrap()).unwrap(), file);
    let mut foreign = file;
    foreign["confirmation"]["link"] = json!("https://evil.example/mail/vf-x");
    foreign["confirmation"]["code"] = json!(null);
    let MailboxState::Joined {
        setup: Setup::Waiting {
            confirmation: Some(kept),
            ..
        },
        ..
    } = parse(foreign).unwrap()
    else {
        panic!("not waiting");
    };
    assert_eq!(kept.confirm_by, ConfirmBy::Neither);
}

#[test]
fn readiness_uses_and_setup_stages() {
    use ForwardingReadiness::*;
    let m = mailbox(ID);
    let active = Setup::Active {
        last_mail_at: Some(5),
        last_otp_at: Some(5),
        confirmation: None,
    };
    let confirmed = Setup::NEW.mail(&confirm(10));
    let cases = [
        (MailboxState::Off, Off, (false, false)),
        (
            MailboxState::Joined {
                mailbox: m.clone(),
                setup: Setup::NEW,
            },
            NeedsConfirmation,
            (true, false),
        ),
        (
            MailboxState::NeedsRejoin {
                mailbox: m.clone(),
                kept: active,
            },
            NeedsConfirmation,
            (true, false),
        ),
        (
            MailboxState::Joined {
                mailbox: m.clone(),
                setup: confirmed.clone(),
            },
            NeedsFilter,
            (true, true),
        ),
        (
            MailboxState::Joined {
                mailbox: m,
                setup: confirmed.mark_done(),
            },
            Ready,
            (true, true),
        ),
    ];
    for (state, expected_readiness, expected_uses) in cases {
        let v = view(&state);
        assert_eq!(readiness(&v), expected_readiness);
        let u = expected_readiness.uses();
        assert_eq!((u.usable_for_autofill, u.ready_for_sync), expected_uses);
    }
}

#[test]
fn setup_moves_only_forward() {
    let waiting = Setup::NEW.mail(&confirm(10));
    let Setup::Waiting {
        confirmation: Some(shown),
        last_mail_at: Some(10),
    } = &waiting
    else {
        panic!("{waiting:?}");
    };
    assert_eq!(
        shown.confirm_by,
        ConfirmBy::Code {
            code: "981234567".into()
        }
    );
    assert_eq!(Setup::NEW.mark_done(), Setup::NEW);
    let done = waiting.clone().mark_done();
    assert_eq!(
        done,
        Setup::Active {
            last_mail_at: Some(10),
            last_otp_at: None,
            confirmation: None
        }
    );
    // Re-reading the kept confirmation once working does not regress state.
    assert_eq!(done.clone().mail(&confirm(10)), done);
    let working = waiting.mail(&MailPayload::Otp {
        code: "401295".into(),
        sent_at: 20,
    });
    assert_eq!(
        working,
        Setup::Active {
            last_mail_at: Some(20),
            last_otp_at: Some(20),
            confirmation: None
        }
    );
    assert_eq!(working.clone().otp_at(15), working);
}

#[test]
fn needs_rejoin_and_unjoined_transitions() {
    let active = Setup::Active {
        last_mail_at: Some(5),
        last_otp_at: Some(5),
        confirmation: None,
    };
    let kept = MailboxState::NeedsRejoin {
        mailbox: mailbox(ID),
        kept: active.clone(),
    };
    assert!(matches!(
        view(&kept),
        Forwarding::Waiting {
            last_mail_at: None,
            confirmation: None,
            step: SetupStep::Rejoining,
            ..
        }
    ));

    let (rejoined, apply) = kept.clone().rejoined(ID, mailbox(ID));
    assert_eq!(apply, RejoinApply::KeptAddress);
    assert!(matches!(view(&rejoined), Forwarding::On { .. }));
    assert_eq!(
        kept.clone().rejoined(ID, mailbox("zzzzzzzzzz")),
        (
            MailboxState::Joined {
                mailbox: mailbox("zzzzzzzzzz"),
                setup: Setup::NEW
            },
            RejoinApply::MovedAddress
        )
    );
    assert_eq!(
        MailboxState::Off.rejoined(ID, mailbox(ID)),
        (MailboxState::Off, RejoinApply::Unchanged)
    );
    assert_eq!(
        kept.clone().rejoined("other", mailbox(ID)),
        (kept.clone(), RejoinApply::Unchanged)
    );
    assert_eq!(
        kept.clone().with_setup("other", |setup| setup.otp_at(99)),
        kept
    );

    let joined = MailboxState::Joined {
        mailbox: mailbox(ID),
        setup: active,
    };
    assert_eq!(joined.unjoined(), kept);
    assert_eq!(kept.clone().unjoined(), kept);
    assert_eq!(MailboxState::Off.unjoined(), MailboxState::Off);
}

#[test]
fn step_and_typed_otp_hint_transitions() {
    let fresh = MailboxState::Joined {
        mailbox: mailbox(ID),
        setup: Setup::NEW,
    };
    let none = Progress::default();
    assert_eq!(step(&view_with(&fresh, &none)), Some(SetupStep::AddAddress));
    let confirmed = fresh.with_setup(ID, |s| s.mail(&confirm(100)));
    assert_eq!(
        step(&view_with(&confirmed, &none)),
        Some(SetupStep::Confirm)
    );
    let opened = Progress {
        id: ID.into(),
        confirm_opened_at: Some(100),
        ..Progress::default()
    };
    assert_eq!(
        step(&view_with(&confirmed, &opened)),
        Some(SetupStep::Filter)
    );
    let again = confirmed.with_setup(ID, |s| s.mail(&confirm(200)));
    assert_eq!(step(&view_with(&again, &opened)), Some(SetupStep::Confirm));
    let other = Progress {
        id: "other".into(),
        confirm_opened_at: Some(999),
        ..Progress::default()
    };
    assert_eq!(step(&view_with(&again, &other)), Some(SetupStep::Confirm));
    let rejoining = MailboxState::NeedsRejoin {
        mailbox: mailbox(ID),
        kept: Setup::NEW,
    };
    assert_eq!(
        step(&view_with(&rejoining, &none)),
        Some(SetupStep::Rejoining)
    );

    // Typed OTP hint never lowers readiness, clears on forwarded OTP (including small clock slack)
    // or dismiss, and reappears on a later typed OTP.
    let on = MailboxState::Joined {
        mailbox: mailbox(ID),
        setup: Setup::Active {
            last_mail_at: Some(50),
            last_otp_at: Some(50),
            confirmation: None,
        },
    };
    let typed = Progress {
        id: ID.into(),
        typed_otp_at: Some(60),
        ..Progress::default()
    };
    let v = view_with(&on, &typed);
    assert_eq!(
        (hint(&v), readiness(&v)),
        (
            Some(ForwardingHint::TypedOtp { at: 60 }),
            ForwardingReadiness::Ready
        )
    );
    assert_eq!(
        hint(&view_with(
            &on.clone().with_setup(ID, |s| s.otp_at(70)),
            &typed
        )),
        None
    );
    let typed_100 = Progress {
        id: ID.into(),
        typed_otp_at: Some(100),
        ..Progress::default()
    };
    assert_eq!(
        hint(&view_with(
            &on.clone().with_setup(ID, |s| s.otp_at(98)),
            &typed_100
        )),
        None
    );
    let dismissed = Progress {
        dismissed_at: Some(60),
        ..typed
    };
    assert_eq!(hint(&view_with(&on, &dismissed)), None);
    let later = Progress {
        typed_otp_at: Some(80),
        ..dismissed
    };
    assert_eq!(
        hint(&view_with(&on, &later)),
        Some(ForwardingHint::TypedOtp { at: 80 })
    );
}

#[test]
fn apply_inbox_ordering_and_confirmation_monotonicity() {
    let newer = Setup::NEW.mail(&confirm(200));
    assert_eq!(newer.clone().mail(&confirm(100)), newer);
    let active = Setup::Active {
        last_mail_at: Some(100),
        last_otp_at: Some(100),
        confirmation: None,
    }
    .mail(&confirm(200));
    assert_eq!(active.clone().mail(&confirm(150)), active);

    let state = MailboxState::Joined {
        mailbox: mailbox(ID),
        setup: Setup::NEW,
    };
    let after = state.apply_inbox(
        ID,
        &InboxUpdate {
            kept_confirmation: None,
            latest: Some(confirm(200)),
            confirmed_at: Some(200),
            last_otp_at: Some(100),
        },
    );
    assert_eq!(confirmation(&view(&after)).map(|c| c.sent_at), Some(200));
    assert!(matches!(view(&after), Forwarding::On { .. }));

    let superseded = after.apply_inbox(
        ID,
        &InboxUpdate {
            kept_confirmation: Some(confirm(200)),
            latest: None,
            confirmed_at: Some(200),
            last_otp_at: Some(350),
        },
    );
    assert_eq!(confirmation(&view(&superseded)), None);
}

#[test]
fn mark_done_refuses_at_confirm_and_progress_timestamps_are_monotone_and_saturating() {
    let waiting = MailboxState::Joined {
        mailbox: mailbox(ID),
        setup: Setup::NEW.mail(&confirm(100)),
    };
    let mut progress = Progress::default().for_id(ID);
    let (still_waiting, outcome) = waiting.clone().mark_done(&progress);
    assert_eq!(
        (outcome, still_waiting),
        (MarkDoneOutcome::ConfirmNotOpened, waiting.clone())
    );

    assert!(progress.note_confirm_opened(&waiting));
    assert_eq!(progress.confirm_opened_at, Some(100));
    let (active, outcome) = waiting.mark_done(&progress);
    assert_eq!(outcome, MarkDoneOutcome::MarkedDone);
    assert!(matches!(
        active,
        MailboxState::Joined {
            setup: Setup::Active { .. },
            ..
        }
    ));

    assert!(!progress.note_typed_otp(&active, 0));
    assert!(!progress.note_typed_otp(&active, -42));
    assert!(!progress.note_typed_otp(&MailboxState::Off, 200));
    assert!(progress.note_typed_otp(&active, 200));
    assert!(!progress.note_typed_otp(&active, 150));
    assert_eq!(progress.typed_otp_at, Some(200));
    assert!(progress.dismiss_hint());
    assert_eq!(progress.dismissed_at, Some(200));
    assert!(!progress.dismiss_hint());

    progress.confirm_opened_at = Some(500);
    progress.ignored_confirm_at = Some(500);
    let with_old = active.apply_inbox(
        ID,
        &InboxUpdate {
            latest: Some(confirm(250)),
            ..InboxUpdate::default()
        },
    );
    assert!(!progress.note_confirm_opened(&with_old));
    assert!(!progress.note_confirm_ignored(&with_old));
    assert_eq!(
        (progress.confirm_opened_at, progress.ignored_confirm_at),
        (Some(500), Some(500))
    );

    // Boundary timestamp math saturates without overflowing.
    let otp = MailPayload::Otp {
        code: "401295".into(),
        sent_at: i64::MIN,
    };
    assert_eq!(otp.otp_since(i64::MIN, VTOP_SLACK_SECS), Some("401295"));
    let max_on = MailboxState::Joined {
        mailbox: mailbox(ID),
        setup: Setup::Active {
            last_mail_at: Some(i64::MAX),
            last_otp_at: Some(i64::MAX),
            confirmation: None,
        },
    };
    let typed = Progress {
        id: ID.into(),
        typed_otp_at: Some(i64::MAX),
        ..Progress::default()
    };
    assert_eq!(hint(&view_with(&max_on, &typed)), None);
}

#[test]
fn resolve_mail_regno_priority_and_cross_student_isolation() {
    let base = MailRegnoInput {
        student: Some("22BCE0001"),
        current_server: "https://vmate.aster0.dev/",
        demo_username: "DEMO2026",
        ..MailRegnoInput::default()
    };
    assert_eq!(resolve_mail_regno(base), None);
    assert_eq!(
        resolve_mail_regno(MailRegnoInput {
            refresh_server: Some("https://other.example"),
            refresh_regno: Some("22BCE0001"),
            ..base
        }),
        None
    );
    assert_eq!(
        resolve_mail_regno(MailRegnoInput {
            refresh_server: Some("https://vmate.aster0.dev"),
            refresh_regno: Some(" 22BCE0001 "),
            ..base
        }),
        Some("22BCE0001".into())
    );
    assert_eq!(
        resolve_mail_regno(MailRegnoInput {
            refresh_server: Some("https://vmate.aster0.dev"),
            refresh_regno: Some("DEMO2026"),
            ..base
        }),
        None
    );
    assert_eq!(
        resolve_mail_regno(MailRegnoInput {
            account_username: Some("22bce0001"),
            account_regno: Some("ACC1"),
            session_username: Some("22BCE0001"),
            session_regno: Some("SES1"),
            profile_regno: Some("PRO1"),
            ..base
        }),
        Some("ACC1".into())
    );
    assert_eq!(
        resolve_mail_regno(MailRegnoInput {
            student: Some("22BCE9999"),
            account_username: Some("22BCE0001"),
            account_regno: Some("22BCE0001"),
            refresh_server: Some("https://vmate.aster0.dev"),
            refresh_regno: Some("22BCE0001"),
            ..base
        }),
        None
    );
}

#[test]
fn pull_leave_and_rejoin_error_decision_rules() {
    assert_eq!(
        pull_error_action(Some(&ServerCode::MailboxNotFound), false),
        PullErrorAction::TryRejoin
    );
    assert!(matches!(
        pull_error_action(Some(&ServerCode::MailboxNotFound), true),
        PullErrorAction::Fail(CoreError::Other { .. })
    ));
    assert!(matches!(
        pull_error_action(Some(&ServerCode::Unauthenticated), false),
        PullErrorAction::Fail(CoreError::ForwardingOff {
            kind: ForwardingOffKind::NeedsSignIn,
            ..
        })
    ));
    assert!(matches!(
        pull_error_action(Some(&ServerCode::DeviceRemoved), false),
        PullErrorAction::ForgetAndFail(CoreError::ForwardingOff {
            kind: ForwardingOffKind::DeviceRemoved,
            ..
        })
    ));
    assert_eq!(pull_error_action(None, false), PullErrorAction::Passthrough);

    assert_eq!(
        after_rejoin_action(RejoinOutcome::Joined),
        AfterRejoinAction::RetryInbox
    );
    assert!(matches!(
        after_rejoin_action(RejoinOutcome::Later),
        AfterRejoinAction::Fail(CoreError::ForwardingOff {
            kind: ForwardingOffKind::NeedsSignIn,
            ..
        })
    ));
    assert!(matches!(
        after_rejoin_action(RejoinOutcome::NoAddress),
        AfterRejoinAction::ForgetAndFail(CoreError::ForwardingOff {
            kind: ForwardingOffKind::AddressDeleted,
            ..
        })
    ));

    assert_eq!(
        leave_error_action(Some(&ServerCode::MailboxNotFound), false, true),
        LeaveErrorAction::ForgetAlreadyGone
    );
    assert_eq!(
        leave_error_action(Some(&ServerCode::DeviceRemoved), false, false),
        LeaveErrorAction::ForgetAlreadyGone
    );
    assert_eq!(
        leave_error_action(Some(&ServerCode::Unauthenticated), true, false),
        LeaveErrorAction::ForgetNotOnAddress
    );
    assert_eq!(
        leave_error_action(Some(&ServerCode::Unauthenticated), true, true),
        LeaveErrorAction::Fail
    );
    assert_eq!(
        leave_error_action(Some(&ServerCode::Unauthenticated), false, false),
        LeaveErrorAction::Fail
    );

    let entry = LeaveEntry {
        server: "https://vmate.aster0.dev".into(),
        id: ID.into(),
    };
    assert_eq!(
        decide_queued_leave(&entry, Some(ID), "https://vmate.aster0.dev"),
        QueuedLeaveAction::DropActive
    );
    assert_eq!(
        decide_queued_leave(&entry, None, "https://other.example"),
        QueuedLeaveAction::DropOtherServer
    );
    assert_eq!(
        decide_queued_leave(&entry, None, "https://vmate.aster0.dev"),
        QueuedLeaveAction::Send
    );
}
