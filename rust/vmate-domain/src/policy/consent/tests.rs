use super::*;
use crate::policy::handover_board::{AskerIp, HandoverAsker};

fn sample_handover(request_id: &str) -> HandoverAsk {
    HandoverAsk {
        request_id: request_id.into(),
        asker: Some(HandoverAsker {
            key_label: "Claude".into(),
            via: KeyKind::Mcp,
            ip: Some(AskerIp {
                address: "1.2.3.4".into(),
                seen: true,
            }),
        }),
        asked_at: Some(100),
        expires_at: Some(120_100),
        server: "vmate.aster0.dev".into(),
    }
}

fn pushed_ask(effects: &[ConsentEffect]) -> Option<&ConsentAsk> {
    effects.iter().find_map(|effect| match effect {
        ConsentEffect::Push(ask) => Some(ask),
        _ => None,
    })
}

#[test]
fn stored_consent_json_roundtrips_and_ignores_legacy_route() {
    let wire = r#"{"remembered":["account","handover"]}"#;
    let parsed: StoredConsent = serde_json::from_str(wire).unwrap();
    assert_eq!(
        parsed.remembered,
        BTreeSet::from([CookieKind::Account, CookieKind::Handover])
    );
    assert_eq!(serde_json::to_string(&parsed).unwrap(), wire);

    // Legacy `consent.json` with `"route"` ignores it cleanly without failing.
    let legacy: StoredConsent =
        serde_json::from_str(r#"{"remembered":["route","account","handover"]}"#).unwrap();
    assert_eq!(
        legacy.remembered,
        BTreeSet::from([CookieKind::Account, CookieKind::Handover])
    );
    let route_only: StoredConsent = serde_json::from_str(r#"{"remembered":["route"]}"#).unwrap();
    assert_eq!(route_only, StoredConsent::default());

    assert_eq!(
        serde_json::from_str::<StoredConsent>(r#"{"remembered":[]}"#).unwrap(),
        StoredConsent::default()
    );
}

#[test]
fn decisions_log_their_old_names_and_only_sent_sends() {
    use ConsentDecision::{Denied, Sent};
    let all = [
        (Sent(SentWhy::Remembered), "sent_remembered"),
        (Sent(SentWhy::Flow), "sent_flow"),
        (Sent(SentWhy::Asked), "sent_asked"),
        (Denied(DeniedWhy::NoGate), "denied_no_gate"),
        (Denied(DeniedWhy::Unattended), "denied_unattended"),
        (Denied(DeniedWhy::Flow), "denied_flow"),
        (Denied(DeniedWhy::Quiet), "denied_quiet"),
        (Denied(DeniedWhy::Asked), "denied_asked"),
        (Denied(DeniedWhy::Error), "denied_error"),
    ];
    for (decision, name) in all {
        assert_eq!(decision.to_string(), name);
        assert_eq!(decision.is_sent(), name.starts_with("sent"));
    }
}

#[test]
fn hosts_drop_the_scheme_and_path() {
    assert_eq!(host("https://vmate.aster0.dev/"), "vmate.aster0.dev");
    assert_eq!(
        host("https://convex-site.aster0.dev/auth?x=1"),
        "convex-site.aster0.dev"
    );
    assert_eq!(host("vmate.aster0.dev"), "vmate.aster0.dev");
}

#[test]
fn wait_and_handover_timeouts_clamp_bounds() {
    assert_eq!(wait_ms(60), 60_000);
    assert_eq!(wait_ms(0), 1_000);
    assert_eq!(wait_ms(-5), 1_000);
    assert_eq!(handover_timeout_ms(60_000, None, 1_000), 60_000);
    assert_eq!(handover_timeout_ms(60_000, Some(1_500), 1_000), 500);
    assert_eq!(handover_timeout_ms(60_000, Some(900), 1_000), 0);
    assert_eq!(handover_timeout_ms(1_000, Some(90_000), 1_000), 1_000);
}

#[test]
fn no_gate_empty_flow_and_unattended_gate_rules() {
    let mut m = ConsentMachine::default();
    assert_eq!(
        m.begin_cookie_check("f", CookieKind::Account, true, false, false, 100),
        CookieGateCheck::Decided(ConsentDecision::Denied(DeniedWhy::NoGate))
    );
    assert_eq!(
        m.begin_cookie_check("", CookieKind::Account, true, true, true, 100),
        CookieGateCheck::Decided(ConsentDecision::Denied(DeniedWhy::NoGate))
    );
    // Unattended denies even when remembered: account checks and handovers need the student.
    m.remember(CookieKind::Account);
    m.remember(CookieKind::Handover);
    assert_eq!(
        m.begin_cookie_check("f", CookieKind::Account, true, true, false, 100),
        CookieGateCheck::Decided(ConsentDecision::Denied(DeniedWhy::Unattended))
    );
    assert_eq!(
        m.begin_cookie_check("f", CookieKind::Handover, true, true, false, 100),
        CookieGateCheck::Decided(ConsentDecision::Denied(DeniedWhy::Unattended))
    );
    // Handover gate never allows unattended even if remembered.
    assert_eq!(
        m.check_handover("", true, true),
        HandoverGateCheck::Decided(ConsentDecision::Denied(DeniedWhy::NoGate))
    );
    assert_eq!(
        m.check_handover("f", false, false),
        HandoverGateCheck::Decided(ConsentDecision::Denied(DeniedWhy::NoGate))
    );
    assert_eq!(
        m.check_handover("f", true, false),
        HandoverGateCheck::Decided(ConsentDecision::Denied(DeniedWhy::Unattended))
    );
    assert_eq!(
        m.check_handover("f", true, true),
        HandoverGateCheck::Decided(ConsentDecision::Sent(SentWhy::Remembered))
    );
    m.forget_kind(CookieKind::Handover);
    assert_eq!(m.check_handover("f", true, true), HandoverGateCheck::Ask);
}

#[test]
fn flow_grants_cover_quiet_calls_expire_after_window_and_do_not_remember_deny() {
    let mut m = ConsentMachine::default();
    // Quiet call with no prior grant never asks.
    assert_eq!(
        m.begin_cookie_check("f1", CookieKind::Handover, false, true, true, 100),
        CookieGateCheck::Decided(ConsentDecision::Denied(DeniedWhy::Quiet))
    );
    // Leader asks, follower coalesces.
    assert_eq!(
        m.begin_cookie_check("f1", CookieKind::Handover, true, true, true, 100),
        CookieGateCheck::AskLeader
    );
    let CookieGateCheck::WaitInFlight { waiter_id } =
        m.begin_cookie_check("f1", CookieKind::Handover, true, true, true, 100)
    else {
        panic!("expected WaitInFlight");
    };
    let done = m.finish_cookie_check(
        "f1",
        CookieKind::Handover,
        CookieAnswer::Allow { remember: false },
        100,
    );
    assert_eq!(done.leader_decision, ConsentDecision::Sent(SentWhy::Asked));
    assert_eq!(done.waiter_decision, ConsentDecision::Sent(SentWhy::Flow));
    assert_eq!(done.waiter_ids, vec![waiter_id]);
    assert!(!done.save_remembered);
    assert!(!m.is_remembered(CookieKind::Handover));

    // Within FLOW_GRANT_S, even a quiet call rides on the flow grant; another flow still asks.
    assert_eq!(
        m.begin_cookie_check(
            "f1",
            CookieKind::Handover,
            false,
            true,
            true,
            100 + FLOW_GRANT_S - 1
        ),
        CookieGateCheck::Decided(ConsentDecision::Sent(SentWhy::Flow))
    );
    assert_eq!(
        m.begin_cookie_check("f2", CookieKind::Handover, true, true, true, 100),
        CookieGateCheck::AskLeader
    );
    // Cancel leader f2 -> frees slot.
    assert!(m.cancel_cookie_check("f2", CookieKind::Handover).is_empty());

    // At FLOW_GRANT_S, the flow grant expires.
    assert_eq!(
        m.begin_cookie_check(
            "f1",
            CookieKind::Handover,
            false,
            true,
            true,
            100 + FLOW_GRANT_S
        ),
        CookieGateCheck::Decided(ConsentDecision::Denied(DeniedWhy::Quiet))
    );

    // Denial covers its flow only and is never remembered.
    assert_eq!(
        m.begin_cookie_check("f3", CookieKind::Account, true, true, true, 300),
        CookieGateCheck::AskLeader
    );
    let denied = m.finish_cookie_check("f3", CookieKind::Account, CookieAnswer::Deny, 300);
    assert_eq!(
        denied.leader_decision,
        ConsentDecision::Denied(DeniedWhy::Asked)
    );
    assert_eq!(
        denied.waiter_decision,
        ConsentDecision::Denied(DeniedWhy::Flow)
    );
    assert!(!denied.save_remembered);
    assert!(!m.is_remembered(CookieKind::Account));
    assert_eq!(
        m.begin_cookie_check("f3", CookieKind::Account, true, true, true, 310),
        CookieGateCheck::Decided(ConsentDecision::Denied(DeniedWhy::Flow))
    );

    // Forgetting one kind clears only that kind's remembered tick and flow grant.
    m.remember(CookieKind::Handover);
    m.remember(CookieKind::Account);
    m.forget_kind(CookieKind::Account);
    assert_eq!(m.remembered(), vec![CookieKind::Handover]);
    assert_eq!(
        m.begin_cookie_check("f3", CookieKind::Account, false, true, true, 310),
        CookieGateCheck::Decided(ConsentDecision::Denied(DeniedWhy::Quiet))
    );
}

#[test]
fn cookie_prompts_coalesce_by_payload_and_action_and_drop_waiters_cleanly() {
    let mut m = ConsentMachine::default();
    let first = m.open_cookie_prompt(
        "f1",
        CookieKind::Account,
        CookiePayload::Cookie,
        "Check server account",
        "vmate.aster0.dev",
    );
    assert_eq!(m.cookie_prompt_count(), 1);
    assert!(matches!(
        pushed_ask(&first.effects),
        Some(ConsentAsk::Cookie { id, .. }) if *id == first.prompt_id
    ));
    // Identical tuple coalesces onto the same prompt with no extra push or shown log.
    let second = m.open_cookie_prompt(
        "f2",
        CookieKind::Account,
        CookiePayload::Cookie,
        "Check server account",
        "vmate.aster0.dev",
    );
    assert_eq!(second.prompt_id, first.prompt_id);
    assert_ne!(second.waiter_id, first.waiter_id);
    assert!(second.effects.is_empty());
    assert_eq!(m.cookie_prompt_count(), 1);

    // Different payload stays separate, queued behind the first.
    let with_pw = m.open_cookie_prompt(
        "f3",
        CookieKind::Account,
        CookiePayload::CookieAndPassword,
        "Check server account",
        "vmate.aster0.dev",
    );
    assert_ne!(with_pw.prompt_id, first.prompt_id);
    assert_eq!(m.cookie_prompt_count(), 2);
    assert!(pushed_ask(&with_pw.effects).is_none());

    // Different action stays separate too.
    let delete = m.open_cookie_prompt(
        "f4",
        CookieKind::Account,
        CookiePayload::Cookie,
        "Delete account",
        "vmate.aster0.dev",
    );
    assert_eq!(m.cookie_prompt_count(), 3);

    // Dropping one of two waiters keeps the dialog up.
    assert!(
        m.drop_cookie_waiter(first.prompt_id, first.waiter_id)
            .is_empty()
    );
    assert_eq!(m.cookie_prompt_count(), 3);

    // Answering the first resolves only the remaining waiter and advances to the second prompt.
    let answered = m.answer(
        first.prompt_id,
        ConsentAnswer::Cookie {
            answer: CookieAnswer::Allow { remember: false },
        },
    );
    assert!(answered.contains(&ConsentEffect::ResolveCookie {
        waiter_ids: vec![second.waiter_id],
        answer: CookieAnswer::Allow { remember: false },
    }));
    assert!(matches!(
        pushed_ask(&answered),
        Some(ConsentAsk::Cookie {
            id,
            payload: CookiePayload::CookieAndPassword,
            ..
        }) if *id == with_pw.prompt_id
    ));

    // Dropping the sole waiter of the second removes it and advances to the third.
    let dropped = m.drop_cookie_waiter(with_pw.prompt_id, with_pw.waiter_id);
    assert!(matches!(
        pushed_ask(&dropped),
        Some(ConsentAsk::Cookie { id, action, .. })
            if *id == delete.prompt_id && action == "Delete account"
    ));

    // Wrong answer kind is treated as Deny and emits UnexpectedAnswer.
    let wrong_answer = ConsentAnswer::Handover {
        answer: HandoverAnswer::Approve,
    };
    let wrong = m.answer(delete.prompt_id, wrong_answer);
    assert!(
        wrong.contains(&ConsentEffect::Log(ConsentUiLog::UnexpectedAnswer {
            id: delete.prompt_id,
            prompt: "cookie",
            answer: wrong_answer,
        }))
    );
    assert!(wrong.contains(&ConsentEffect::ResolveCookie {
        waiter_ids: vec![delete.waiter_id],
        answer: CookieAnswer::Deny,
    }));
    assert_eq!(pushed_ask(&wrong), Some(&ConsentAsk::None));
}

#[test]
fn prompt_priority_handover_lifecycle_and_app_left_rules() {
    let mut m = ConsentMachine::default();
    let regno = m.open_regno_prompt("f-regno");
    assert!(matches!(
        m.current_ask(),
        ConsentAsk::Regno { id, .. } if id == regno.prompt_id
    ));
    // Cookie prompt takes priority over regno.
    let cookie = m.open_cookie_prompt(
        "f-cookie",
        CookieKind::Account,
        CookiePayload::Cookie,
        "Load",
        "vmate.aster0.dev",
    );
    assert!(matches!(
        m.current_ask(),
        ConsentAsk::Cookie { id, .. } if id == cookie.prompt_id
    ));
    // Active handover asking takes priority over cookie.
    let handover = m.open_handover_prompt("f-ho", sample_handover("req-1"));
    assert!(matches!(
        m.current_ask(),
        ConsentAsk::Handover {
            id,
            phase: HandoverSheetPhase::Asking,
            ..
        } if id == handover.prompt_id
    ));

    // Approving moves handover to Sending (lower priority than cookie) and resolves waiter.
    let approved = m.answer(
        handover.prompt_id,
        ConsentAnswer::Handover {
            answer: HandoverAnswer::Approve,
        },
    );
    assert!(approved.contains(&ConsentEffect::ResolveHandover {
        prompt_id: handover.prompt_id,
        approved: true,
    }));
    assert!(matches!(
        pushed_ask(&approved),
        Some(ConsentAsk::Cookie { id, .. }) if *id == cookie.prompt_id
    ));

    // Status update while Sending advances to Sent.
    let _ = m.update_handover_status("f-ho", "req-1", &HandoverStatus::Sent);

    // App leaving cancels cookie and regno, but preserves the Sent handover sheet!
    let left = m.on_app_left();
    assert!(left.contains(&ConsentEffect::ResolveCookie {
        waiter_ids: vec![cookie.waiter_id],
        answer: CookieAnswer::Deny,
    }));
    assert!(left.contains(&ConsentEffect::ResolveRegno {
        prompt_id: regno.prompt_id,
        answer: RegnoAnswer::Dismissed,
    }));
    assert!(matches!(
        pushed_ask(&left),
        Some(ConsentAsk::Handover {
            id,
            phase: HandoverSheetPhase::Sent,
            ..
        }) if *id == handover.prompt_id
    ));

    // Closing the finished handover sheet clears it.
    let closed = m.answer(
        handover.prompt_id,
        ConsentAnswer::Handover {
            answer: HandoverAnswer::Dismiss,
        },
    );
    assert_eq!(pushed_ask(&closed), Some(&ConsentAsk::None));

    // Asking handover expires on timeout and cancels on app left before expiry.
    let h2 = m.open_handover_prompt("f-ho2", sample_handover("req-2"));
    let expired = m.expire_handover_prompt(h2.prompt_id);
    assert!(matches!(
        pushed_ask(&expired),
        Some(ConsentAsk::Handover {
            phase: HandoverSheetPhase::Expired,
            ..
        })
    ));
    let h3 = m.open_handover_prompt("f-ho3", sample_handover("req-3"));
    // Replacing an Expired handover does NOT emit a spurious ResolveHandover.
    assert!(
        !h3.effects
            .iter()
            .any(|e| matches!(e, ConsentEffect::ResolveHandover { .. }))
    );
    let left2 = m.on_app_left();
    assert!(left2.contains(&ConsentEffect::ResolveHandover {
        prompt_id: h3.prompt_id,
        approved: false,
    }));
    assert_eq!(pushed_ask(&left2), Some(&ConsentAsk::None));
}

#[test]
fn newer_regno_replaces_older_and_wrong_regno_answer_dismisses() {
    let mut m = ConsentMachine::default();
    let first = m.open_regno_prompt("f1");
    let second = m.open_regno_prompt("f2");
    assert!(second.effects.contains(&ConsentEffect::ResolveRegno {
        prompt_id: first.prompt_id,
        answer: RegnoAnswer::Dismissed,
    }));
    let wrong_answer = ConsentAnswer::Cookie {
        answer: CookieAnswer::Allow { remember: false },
    };
    let wrong = m.answer(second.prompt_id, wrong_answer);
    assert!(
        wrong.contains(&ConsentEffect::Log(ConsentUiLog::UnexpectedAnswer {
            id: second.prompt_id,
            prompt: "regno",
            answer: wrong_answer,
        }))
    );
    assert!(wrong.contains(&ConsentEffect::ResolveRegno {
        prompt_id: second.prompt_id,
        answer: RegnoAnswer::Dismissed,
    }));
    assert_eq!(pushed_ask(&wrong), Some(&ConsentAsk::None));
}
