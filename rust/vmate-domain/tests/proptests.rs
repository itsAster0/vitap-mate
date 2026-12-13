//! Stateful `proptest` event-sequence tests for `vmate-domain` reducers and state machines,
//! explicitly including backwards clock jumps (`now < previous_now`).

use std::collections::{BTreeSet, HashMap, HashSet};

use proptest::prelude::*;
use vmate_domain::forwarding::{
    ForwardingReadiness, InboxUpdate, MailPayload, Mailbox, MailboxState, Progress, Setup,
};
use vmate_domain::policy::consent::{
    ConsentAnswer, ConsentAsk, ConsentDecision, ConsentEffect, ConsentMachine, CookieAnswer,
    CookieGateCheck, CookieKind, CookiePayload, DeniedWhy, HandoverAnswer, HandoverSheetPhase,
    RegnoAnswer, SentWhy,
};
use vmate_domain::policy::handover_board::{
    Board, HandoverAsk, HandoverEvent, HandoverStatus, Request, Start,
};
use vmate_domain::policy::page_state::{
    self, PageActivity, PageData, PageEvent, PageId, PageStatus,
};
use vmate_domain::policy::problem::{Problem, ProblemKind};
use vmate_domain::policy::queue::{
    FetchQueue, Outcome as QueueOutcome, QueueConfig, QueueEffect, QueueEvent, RunKey, RunSource,
    Slot, Ticket,
};
use vmate_domain::policy::route_plan::{Outcome, Route, RoutePlan, SKIP_S};
use vmate_domain::policy::tries::TriesState;

fn run_key_strategy() -> impl Strategy<Value = RunKey> {
    prop_oneof![
        Just(RunKey::Page {
            page: PageId::Attendance,
            item: String::new(),
            semester: Some("AP1".into()),
        }),
        Just(RunKey::Page {
            page: PageId::Marks,
            item: String::new(),
            semester: Some("AP1".into()),
        }),
        Just(RunKey::Page {
            page: PageId::Exams,
            item: String::new(),
            semester: Some("AP1".into()),
        }),
        Just(RunKey::Semesters {
            semester: Some("AP1".into()),
        }),
        Just(RunKey::Calendar {
            semester: "AP1".into(),
        }),
        Just(RunKey::Sweep),
        Just(RunKey::Proof),
        Just(RunKey::FetchAll),
        Just(RunKey::BackgroundSync),
    ]
}

fn source_strategy() -> impl Strategy<Value = RunSource> {
    prop_oneof![
        Just(RunSource::Screen),
        Just(RunSource::Sync),
        Just(RunSource::Sweep),
        Just(RunSource::History),
        Just(RunSource::Background),
    ]
}

#[derive(Debug, Clone)]
enum QueueOp {
    Start {
        key: RunKey,
        source: RunSource,
        user: bool,
        has_cache: bool,
    },
    Join {
        key: RunKey,
        source: RunSource,
        user: bool,
    },
    Leave {
        key: RunKey,
    },
    Shown {
        page: &'static str,
        on: bool,
    },
    Fetched {
        ms: i64,
    },
    Finished {
        key: RunKey,
        outcome: QueueOutcome,
    },
    CancelAll,
    ClockJump {
        delta_ms: i64,
    },
}

fn queue_op_strategy() -> impl Strategy<Value = QueueOp> {
    prop_oneof![
        (
            run_key_strategy(),
            source_strategy(),
            any::<bool>(),
            any::<bool>()
        )
            .prop_map(|(key, source, user, has_cache)| QueueOp::Start {
                key,
                source,
                user,
                has_cache,
            }),
        (run_key_strategy(), source_strategy(), any::<bool>())
            .prop_map(|(key, source, user)| { QueueOp::Join { key, source, user } }),
        run_key_strategy().prop_map(|key| QueueOp::Leave { key }),
        (
            prop_oneof![Just("attendance"), Just("marks"), Just("exams")],
            any::<bool>(),
        )
            .prop_map(|(page, on)| QueueOp::Shown { page, on }),
        (0i64..20_000).prop_map(|ms| QueueOp::Fetched { ms }),
        (
            run_key_strategy(),
            prop_oneof![
                Just(QueueOutcome::Succeeded),
                Just(QueueOutcome::Offline),
                Just(QueueOutcome::Failed),
            ],
        )
            .prop_map(|(key, outcome)| QueueOp::Finished { key, outcome }),
        Just(QueueOp::CancelAll),
        (-120_000i64..120_000).prop_map(|delta_ms| QueueOp::ClockJump { delta_ms }),
    ]
}

#[derive(Debug, Clone)]
enum ConsentOp {
    BeginCheck {
        flow: &'static str,
        kind: CookieKind,
        ask: bool,
        attended: bool,
    },
    FinishCheck {
        flow: &'static str,
        kind: CookieKind,
        answer: CookieAnswer,
    },
    CancelCheck {
        flow: &'static str,
        kind: CookieKind,
    },
    OpenCookie {
        flow: &'static str,
        kind: CookieKind,
    },
    OpenRegno {
        flow: &'static str,
    },
    OpenHandover {
        flow: &'static str,
        req_id: &'static str,
    },
    AnswerCurrent {
        answer: ConsentAnswer,
    },
    ExpireCurrent,
    UpdateHandover {
        req_id: &'static str,
        sent: bool,
    },
    AppLeft,
    ForgetKind(CookieKind),
    ForgetAll,
    ClockJump(i64),
}

fn consent_op_strategy() -> impl Strategy<Value = ConsentOp> {
    let flow = prop_oneof![Just("f1"), Just("f2"), Just("")];
    let kind = prop_oneof![Just(CookieKind::Account), Just(CookieKind::Handover)];
    let req_id = prop_oneof![Just("r1"), Just("r2")];
    let cookie_ans = prop_oneof![
        Just(CookieAnswer::Deny),
        Just(CookieAnswer::Allow { remember: false }),
        Just(CookieAnswer::Allow { remember: true }),
    ];
    let answer = prop_oneof![
        Just(ConsentAnswer::Cookie {
            answer: CookieAnswer::Allow { remember: false },
        }),
        Just(ConsentAnswer::Cookie {
            answer: CookieAnswer::Allow { remember: true },
        }),
        Just(ConsentAnswer::Cookie {
            answer: CookieAnswer::Deny,
        }),
        Just(ConsentAnswer::Regno {
            answer: RegnoAnswer::Share,
        }),
        Just(ConsentAnswer::Regno {
            answer: RegnoAnswer::NotNow,
        }),
        Just(ConsentAnswer::Regno {
            answer: RegnoAnswer::Dismissed,
        }),
        Just(ConsentAnswer::Handover {
            answer: HandoverAnswer::Approve,
        }),
        Just(ConsentAnswer::Handover {
            answer: HandoverAnswer::Deny,
        }),
        Just(ConsentAnswer::Handover {
            answer: HandoverAnswer::Dismiss,
        }),
    ];
    prop_oneof![
        (flow.clone(), kind.clone(), any::<bool>(), any::<bool>()).prop_map(
            |(flow, kind, ask, attended)| ConsentOp::BeginCheck {
                flow,
                kind,
                ask,
                attended,
            }
        ),
        (flow.clone(), kind.clone(), cookie_ans)
            .prop_map(|(flow, kind, answer)| { ConsentOp::FinishCheck { flow, kind, answer } }),
        (flow.clone(), kind.clone()).prop_map(|(flow, kind)| ConsentOp::CancelCheck { flow, kind }),
        (flow.clone(), kind.clone()).prop_map(|(flow, kind)| ConsentOp::OpenCookie { flow, kind }),
        flow.clone().prop_map(|flow| ConsentOp::OpenRegno { flow }),
        (flow, req_id.clone()).prop_map(|(flow, req_id)| ConsentOp::OpenHandover { flow, req_id }),
        answer.prop_map(|answer| ConsentOp::AnswerCurrent { answer }),
        Just(ConsentOp::ExpireCurrent),
        (req_id, any::<bool>())
            .prop_map(|(req_id, sent)| ConsentOp::UpdateHandover { req_id, sent }),
        Just(ConsentOp::AppLeft),
        kind.prop_map(ConsentOp::ForgetKind),
        Just(ConsentOp::ForgetAll),
        (-300i64..300).prop_map(ConsentOp::ClockJump),
    ]
}

#[derive(Debug, Clone)]
enum BoardOp {
    Pushed {
        id: &'static str,
        expires_at: Option<i64>,
        foreground: bool,
    },
    Listed {
        id: &'static str,
        expires_at: i64,
        foreground: bool,
    },
    Tapped {
        id: &'static str,
        expires_at: Option<i64>,
    },
    Shown,
    Start {
        id: &'static str,
    },
    Finish {
        id: &'static str,
    },
    Abandon {
        id: &'static str,
    },
    ClockJump(i64),
}

fn board_op_strategy() -> impl Strategy<Value = BoardOp> {
    let id = prop_oneof![Just("req-1"), Just("req-2"), Just("req-3")];
    let expiry = prop_oneof![
        Just(i64::MAX),
        Just(i64::MIN),
        Just(0),
        900_000i64..1_200_000,
    ];
    prop_oneof![
        (id.clone(), prop::option::of(expiry.clone()), any::<bool>()).prop_map(
            |(id, expires_at, foreground)| BoardOp::Pushed {
                id,
                expires_at,
                foreground,
            }
        ),
        (id.clone(), expiry.clone(), any::<bool>()).prop_map(|(id, expires_at, foreground)| {
            BoardOp::Listed {
                id,
                expires_at,
                foreground,
            }
        }),
        (id.clone(), prop::option::of(expiry))
            .prop_map(|(id, expires_at)| BoardOp::Tapped { id, expires_at }),
        Just(BoardOp::Shown),
        id.clone().prop_map(|id| BoardOp::Start { id }),
        id.clone().prop_map(|id| BoardOp::Finish { id }),
        id.prop_map(|id| BoardOp::Abandon { id }),
        (-200_000i64..200_000).prop_map(BoardOp::ClockJump),
    ]
}

#[derive(Debug, Clone)]
enum RouteOp {
    Choose(Route),
    Used(Route),
    Failed(Route),
    Forget,
    ClockJump(i64),
}

fn route_op_strategy() -> impl Strategy<Value = RouteOp> {
    let route = prop_oneof![Just(Route::Direct), Just(Route::Proxy)];
    prop_oneof![
        route.clone().prop_map(RouteOp::Choose),
        route.clone().prop_map(RouteOp::Used),
        route.prop_map(RouteOp::Failed),
        Just(RouteOp::Forget),
        (-600i64..600).prop_map(RouteOp::ClockJump),
    ]
}

#[derive(Debug, Clone)]
enum PageOp {
    CacheLoaded(i64),
    CacheReloaded(i64),
    FetchStarted,
    WaitingChanged(Option<String>),
    FetchSucceeded(i64),
    FetchFailed,
    FetchDropped,
    FetchCancelled,
}

fn page_op_strategy() -> impl Strategy<Value = PageOp> {
    prop_oneof![
        (0i64..1000).prop_map(PageOp::CacheLoaded),
        (0i64..1000).prop_map(PageOp::CacheReloaded),
        Just(PageOp::FetchStarted),
        prop::option::of(Just("Waiting for Marks".to_string())).prop_map(PageOp::WaitingChanged),
        (0i64..1000).prop_map(PageOp::FetchSucceeded),
        Just(PageOp::FetchFailed),
        Just(PageOp::FetchDropped),
        Just(PageOp::FetchCancelled),
    ]
}

#[derive(Debug, Clone)]
enum MailboxOp {
    Join(&'static str),
    ApplyInbox {
        id: &'static str,
        confirmed_at: Option<i64>,
        last_otp_at: Option<i64>,
        confirm_sent_at: Option<i64>,
    },
    OpenConfirm,
    MarkDone,
    Unjoin,
    Promote(&'static str),
    Rejoin {
        from: &'static str,
        to: &'static str,
    },
    Forget(&'static str),
}

fn mailbox_op_strategy() -> impl Strategy<Value = MailboxOp> {
    let id = prop_oneof![Just("m1"), Just("m2")];
    prop_oneof![
        id.clone().prop_map(MailboxOp::Join),
        (
            id.clone(),
            prop::option::of(1i64..1000),
            prop::option::of(1i64..1000),
            prop::option::of(1i64..1000),
        )
            .prop_map(|(id, confirmed_at, last_otp_at, confirm_sent_at)| {
                MailboxOp::ApplyInbox {
                    id,
                    confirmed_at,
                    last_otp_at,
                    confirm_sent_at,
                }
            }),
        Just(MailboxOp::OpenConfirm),
        Just(MailboxOp::MarkDone),
        Just(MailboxOp::Unjoin),
        id.clone().prop_map(MailboxOp::Promote),
        (id.clone(), id.clone()).prop_map(|(from, to)| MailboxOp::Rejoin { from, to }),
        id.prop_map(MailboxOp::Forget),
    ]
}

fn sample_problem() -> Problem {
    Problem {
        kind: ProblemKind::Offline,
        title: "Offline".into(),
        message: "Try again".into(),
        flow: "f".into(),
        retryable: true,
        user_initiated: true,
        scope: None,
    }
}

fn mailbox(id: &str) -> Mailbox {
    Mailbox {
        server: "https://vmate.example".into(),
        id: id.into(),
        address: format!("{id}@mail.vmate.example"),
    }
}

proptest! {
    #[test]
    fn fetch_queue_stateful_invariants_with_backwards_clock_jumps(
        ops in prop::collection::vec(queue_op_strategy(), 1..60),
    ) {
        let config = QueueConfig {
            fetch_lanes: 2,
            lanes_min: 1,
            lanes_max: 4,
            queue_drop_ms: 10_000,
            slow_fetch_ms: 4_000,
            ..QueueConfig::DEFAULT
        };
        let mut queue = FetchQueue::default();
        let mut now = 1_000_000i64;
        let mut started_ids: HashSet<u64> = HashSet::new();
        let mut dropped_ids: HashSet<u64> = HashSet::new();
        let mut tickets: HashMap<u64, (RunKey, bool, bool)> = HashMap::new();

        for op in ops {
            let mut is_cancel_all = false;
            let mut expected_cancelled: BTreeSet<u64> = BTreeSet::new();
            let effects = match op {
                QueueOp::Start { key, source, user, has_cache } => {
                    if queue.active(&key).is_none() {
                        let id = queue.next_id();
                        tickets.insert(id, (key.clone(), user, has_cache));
                        let ticket = Ticket {
                            id,
                            key,
                            flow: "f".into(),
                            source,
                            priority: None,
                            user,
                            has_cache,
                            waiters: 1,
                            at: now,
                            logged: false,
                        };
                        let step = queue.next(QueueEvent::Start(ticket), now, config);
                        queue = step.queue;
                        step.effects
                    } else {
                        Vec::new()
                    }
                }
                QueueOp::Join { key, source, user } => {
                    if user && let Some(active) = queue.active(&key)
                        && let Some(meta) = tickets.get_mut(&active.id)
                    {
                        meta.1 = true;
                    }
                    let step = queue.next(
                        QueueEvent::Join {
                            key,
                            source,
                            priority: None,
                            user,
                        },
                        now,
                        config,
                    );
                    queue = step.queue;
                    step.effects
                }
                QueueOp::Leave { key } => {
                    if let Some(id) = queue.active(&key).map(|t| t.id) {
                        let step = queue.next(QueueEvent::Leave { ticket_id: id, key }, now, config);
                        queue = step.queue;
                        step.effects
                    } else {
                        Vec::new()
                    }
                }
                QueueOp::Shown { page, on } => {
                    let step = queue.next(
                        QueueEvent::Shown {
                            page: page.into(),
                            on,
                        },
                        now,
                        config,
                    );
                    queue = step.queue;
                    step.effects
                }
                QueueOp::Fetched { ms } => {
                    let step = queue.next(
                        QueueEvent::Fetched {
                            flow: "f".into(),
                            ms,
                        },
                        now,
                        config,
                    );
                    queue = step.queue;
                    step.effects
                }
                QueueOp::Finished { key, outcome } => {
                    if let Some(id) = queue.active(&key).map(|t| t.id) {
                        let step = queue.next(
                            QueueEvent::Finished {
                                ticket_id: id,
                                key,
                                flow: "f".into(),
                                outcome,
                            },
                            now,
                            config,
                        );
                        queue = step.queue;
                        step.effects
                    } else {
                        Vec::new()
                    }
                }
                QueueOp::CancelAll => {
                    is_cancel_all = true;
                    expected_cancelled = queue
                        .slots()
                        .keys()
                        .filter_map(|key| queue.active(key).map(|t| t.id))
                        .collect();
                    let step = queue.next(QueueEvent::CancelAll, now, config);
                    queue = step.queue;
                    step.effects
                }
                QueueOp::ClockJump { delta_ms } => {
                    now = now.saturating_add(delta_ms);
                    Vec::new()
                }
            };

            if is_cancel_all {
                let mut cancelled = BTreeSet::new();
                for effect in effects {
                    match effect {
                        QueueEffect::Cancel(id) => {
                            prop_assert!(cancelled.insert(id), "duplicate Cancel({id})");
                        }
                        other => prop_assert!(false, "unexpected effect on CancelAll: {other:?}"),
                    }
                }
                prop_assert_eq!(cancelled, expected_cancelled);
                prop_assert!(queue.slots().is_empty());
            } else {
                for effect in effects {
                    match effect {
                        QueueEffect::Go(id) => {
                            prop_assert!(started_ids.insert(id), "ticket {id} started twice");
                            prop_assert!(
                                !dropped_ids.contains(&id),
                                "ticket {id} was both dropped and started"
                            );
                            prop_assert!(
                                queue.slots().values().any(|slot| matches!(
                                    slot,
                                    Slot::Running { ticket, .. } if ticket.id == id
                                )),
                                "Go({id}) ticket is not Running"
                            );
                        }
                        QueueEffect::Drop(id) => {
                            prop_assert!(dropped_ids.insert(id), "ticket {id} dropped twice");
                            prop_assert!(
                                !started_ids.contains(&id),
                                "ticket {id} was both started and dropped"
                            );
                            let (key, was_user, had_cache) =
                                tickets.get(&id).expect("dropped ticket exists");
                            prop_assert!(!*was_user, "user ticket {id} was dropped");
                            prop_assert!(*had_cache, "uncached ticket {id} was dropped");
                            prop_assert!(
                                !queue.is_shown(key.page()),
                                "on-screen ticket {id} was dropped"
                            );
                            prop_assert!(
                                !queue.slots().values().any(|slot| matches!(
                                    slot,
                                    Slot::Queued { ticket, .. } | Slot::Running { ticket, .. }
                                        if ticket.id == id
                                )),
                                "Drop({id}) ticket remained active"
                            );
                        }
                        QueueEffect::Cancel(id) => {
                            prop_assert!(false, "unexpected Cancel({id}) outside CancelAll");
                        }
                        QueueEffect::Log { msg, fields, .. } => {
                            prop_assert!(
                                matches!(msg, "queued" | "started" | "dropped" | "lanes"),
                                "unexpected queue log msg: {msg}"
                            );
                            prop_assert!(!fields.is_empty());
                        }
                    }
                }
            }

            // Invariants after every step.
            prop_assert!(queue.recent_fetches().len() <= 3);
            if queue.lanes() > 0 {
                prop_assert!((config.lanes_min..=config.lanes_max).contains(&queue.lanes()));
            }
            for &count in queue.on_screen().values() {
                prop_assert!(count > 0);
            }
            let running_laned = queue
                .slots()
                .values()
                .filter(|slot| matches!(slot, Slot::Running { ticket, .. } if ticket.key.uses_lane()))
                .count() as i32;
            prop_assert!(running_laned <= config.lanes_max);

            // Backwards clock jump must never keep `succeeded_within` true.
            for (key, slot) in queue.slots() {
                if let Slot::Cooldown { succeeded_at } = slot {
                    prop_assert!(!queue.succeeded_within(key, 60_000, succeeded_at.saturating_sub(1)));
                }
            }
        }
    }

    #[test]
    fn consent_machine_stateful_invariants_and_backwards_clock_ttl(
        ops in prop::collection::vec(consent_op_strategy(), 1..60),
        back_kind in prop_oneof![Just(CookieKind::Account), Just(CookieKind::Handover)],
        back_allow in any::<bool>(),
        recorded_at in -1_000_000i64..1_000_000,
        back_jump in 1i64..100_000,
    ) {
        let mut machine = ConsentMachine::default();
        let mut now_s = 10_000i64;
        let mut last_pushed = ConsentAsk::None;
        let mut pending_cookie_waiters: HashSet<u64> = HashSet::new();
        let mut pending_regno: Option<u64> = None;
        let mut pending_handover: Option<u64> = None;
        let mut in_flight_waiters: HashMap<(String, CookieKind), Vec<u64>> = HashMap::new();

        for op in ops {
            let mut effects: Vec<ConsentEffect> = Vec::new();
            let mut new_regno: Option<u64> = None;
            let mut new_handover: Option<u64> = None;

            match op {
                ConsentOp::BeginCheck { flow, kind, ask, attended } => {
                    let check = machine.begin_cookie_check(flow, kind, ask, true, attended, now_s);
                    if flow.is_empty() {
                        prop_assert_eq!(
                            check,
                            CookieGateCheck::Decided(ConsentDecision::Denied(DeniedWhy::NoGate))
                        );
                    } else if !attended {
                        prop_assert_eq!(
                            check,
                            CookieGateCheck::Decided(ConsentDecision::Denied(DeniedWhy::Unattended))
                        );
                    } else if machine.is_remembered(kind) {
                        prop_assert_eq!(
                            check,
                            CookieGateCheck::Decided(ConsentDecision::Sent(SentWhy::Remembered))
                        );
                    }
                    match check {
                        CookieGateCheck::AskLeader => {
                            let prev = in_flight_waiters.insert((flow.to_owned(), kind), Vec::new());
                            prop_assert!(prev.is_none(), "AskLeader while already in flight");
                        }
                        CookieGateCheck::WaitInFlight { waiter_id } => {
                            in_flight_waiters
                                .get_mut(&(flow.to_owned(), kind))
                                .expect("WaitInFlight without leader")
                                .push(waiter_id);
                        }
                        CookieGateCheck::Decided(_) => {}
                    }
                }
                ConsentOp::FinishCheck { flow, kind, answer } => {
                    let finished = machine.finish_cookie_check(flow, kind, answer, now_s);
                    let expected_waiters = in_flight_waiters
                        .remove(&(flow.to_owned(), kind))
                        .unwrap_or_default();
                    prop_assert_eq!(finished.waiter_ids, expected_waiters);
                    prop_assert_eq!(
                        finished.save_remembered,
                        matches!(answer, CookieAnswer::Allow { remember: true })
                    );
                    let allow = matches!(answer, CookieAnswer::Allow { .. });
                    prop_assert_eq!(finished.leader_decision.is_sent(), allow);
                    prop_assert_eq!(finished.waiter_decision.is_sent(), allow);
                }
                ConsentOp::CancelCheck { flow, kind } => {
                    let cancelled = machine.cancel_cookie_check(flow, kind);
                    let expected_waiters = in_flight_waiters
                        .remove(&(flow.to_owned(), kind))
                        .unwrap_or_default();
                    prop_assert_eq!(cancelled, expected_waiters);
                }
                ConsentOp::OpenCookie { flow, kind } => {
                    let opened = machine.open_cookie_prompt(
                        flow,
                        kind,
                        CookiePayload::Cookie,
                        "sync",
                        "vmate.example",
                    );
                    prop_assert!(
                        pending_cookie_waiters.insert(opened.waiter_id),
                        "duplicate cookie waiter id"
                    );
                    effects = opened.effects;
                }
                ConsentOp::OpenRegno { flow } => {
                    let opened = machine.open_regno_prompt(flow);
                    new_regno = Some(opened.prompt_id);
                    effects = opened.effects;
                }
                ConsentOp::OpenHandover { flow, req_id } => {
                    let ask = HandoverAsk {
                        request_id: req_id.into(),
                        asker: None,
                        asked_at: Some(now_s * 1000),
                        expires_at: Some((now_s + 120) * 1000),
                        server: "vmate.example".into(),
                    };
                    let opened = machine.open_handover_prompt(flow, ask);
                    new_handover = Some(opened.prompt_id);
                    effects = opened.effects;
                }
                ConsentOp::AnswerCurrent { answer } => {
                    let id = match machine.current_ask() {
                        ConsentAsk::Cookie { id, .. }
                        | ConsentAsk::Regno { id, .. }
                        | ConsentAsk::Handover { id, .. } => Some(id),
                        ConsentAsk::None => None,
                    };
                    if let Some(id) = id {
                        effects = machine.answer(id, answer);
                    }
                }
                ConsentOp::ExpireCurrent => {
                    if let ConsentAsk::Handover { id, phase, .. } = machine.current_ask() {
                        effects = machine.expire_handover_prompt(id);
                        if phase == HandoverSheetPhase::Asking && pending_handover == Some(id) {
                            pending_handover = None;
                        }
                    }
                }
                ConsentOp::UpdateHandover { req_id, sent } => {
                    let status = if sent {
                        HandoverStatus::Sent
                    } else {
                        HandoverStatus::Failed {
                            reason: "err".into(),
                        }
                    };
                    effects = machine.update_handover_status("f", req_id, &status);
                }
                ConsentOp::AppLeft => {
                    effects = machine.on_app_left();
                    prop_assert_eq!(machine.cookie_prompt_count(), 0);
                    let cleared = !matches!(
                        machine.current_ask(),
                        ConsentAsk::Cookie { .. }
                            | ConsentAsk::Regno { .. }
                            | ConsentAsk::Handover {
                                phase: HandoverSheetPhase::Asking,
                                ..
                            }
                    );
                    prop_assert!(cleared, "open prompt remained after on_app_left");
                }
                ConsentOp::ForgetKind(kind) => machine.forget_kind(kind),
                ConsentOp::ForgetAll => machine.forget_all(),
                ConsentOp::ClockJump(delta) => {
                    now_s = now_s.saturating_add(delta);
                }
            }

            for effect in effects {
                match effect {
                    ConsentEffect::Push(ask) => {
                        prop_assert_ne!(&ask, &last_pushed, "redundant Push effect");
                        last_pushed = ask;
                    }
                    ConsentEffect::ResolveCookie { waiter_ids, .. } => {
                        prop_assert!(!waiter_ids.is_empty(), "empty ResolveCookie");
                        for wid in waiter_ids {
                            prop_assert!(
                                pending_cookie_waiters.remove(&wid),
                                "cookie waiter {wid} resolved unknown or twice"
                            );
                        }
                    }
                    ConsentEffect::ResolveRegno { prompt_id, .. } => {
                        prop_assert_eq!(pending_regno, Some(prompt_id));
                        pending_regno = None;
                    }
                    ConsentEffect::ResolveHandover { prompt_id, .. } => {
                        prop_assert_eq!(pending_handover, Some(prompt_id));
                        pending_handover = None;
                    }
                    ConsentEffect::Log(_) => {}
                }
            }
            if let Some(id) = new_regno {
                prop_assert!(pending_regno.is_none(), "replaced regno prompt was not resolved");
                pending_regno = Some(id);
            }
            if let Some(id) = new_handover {
                prop_assert!(
                    pending_handover.is_none(),
                    "replaced handover prompt was not resolved"
                );
                pending_handover = Some(id);
            }
            prop_assert_eq!(
                &last_pushed,
                &machine.current_ask(),
                "pushed ConsentAsk diverged from machine.current_ask()"
            );
        }

        // Backwards clock jump must immediately expire an unremembered flow grant (no TTL hang).
        machine.forget_all();
        let back_answer = if back_allow {
            CookieAnswer::Allow { remember: false }
        } else {
            CookieAnswer::Deny
        };
        let finished = machine.finish_cookie_check("f-back", back_kind, back_answer, recorded_at);
        prop_assert_eq!(finished.leader_decision.is_sent(), back_allow);
        prop_assert!(!finished.save_remembered);
        let check = machine.begin_cookie_check(
            "f-back",
            back_kind,
            false,
            true,
            true,
            recorded_at.saturating_sub(back_jump),
        );
        prop_assert_eq!(
            check,
            CookieGateCheck::Decided(ConsentDecision::Denied(DeniedWhy::Quiet))
        );
    }

    #[test]
    fn handover_board_stateful_invariants_under_untrusted_times_and_clock_jumps(
        ops in prop::collection::vec(board_op_strategy(), 1..60),
    ) {
        let mut board = Board::default();
        let mut now = 1_000_000i64;
        let mut highest_attempt = 0u64;

        for op in ops {
            let effects = match op {
                BoardOp::Pushed { id, expires_at, foreground } => {
                    let mut data = HashMap::from([("requestId".to_string(), id.to_string())]);
                    if let Some(exp) = expires_at {
                        data.insert("expiresAt".into(), exp.to_string());
                    }
                    board.handle_event(HandoverEvent::Pushed { data, foreground }, now).1
                }
                BoardOp::Listed { id, expires_at, foreground } => {
                    board
                        .handle_event(
                            HandoverEvent::Listed {
                                request_id: id.into(),
                                expires_at,
                                foreground,
                                asker: None,
                            },
                            now,
                        )
                        .1
                }
                BoardOp::Tapped { id, expires_at } => {
                    board
                        .handle_event(
                            HandoverEvent::Tapped {
                                request_id: id.into(),
                                expires_at,
                            },
                            now,
                        )
                        .1
                }
                BoardOp::Shown => board.handle_event(HandoverEvent::Shown, now).1,
                BoardOp::Start { id } => {
                    if let Some(Request::Answering { attempt, expires_at }) = board.get(id) {
                        let res = board.start(id, attempt, now);
                        if now < expires_at {
                            prop_assert_eq!(res, Start::Run);
                        } else {
                            prop_assert_eq!(res, Start::Expired);
                        }
                    }
                    Vec::new()
                }
                BoardOp::Finish { id } => {
                    if let Some(Request::Answering { attempt, .. }) = board.get(id) {
                        prop_assert!(board.finish(id, attempt, now));
                        prop_assert!(!board.finish(id, attempt, now));
                    }
                    Vec::new()
                }
                BoardOp::Abandon { id } => {
                    if let Some(Request::Answering { attempt, .. }) = board.get(id) {
                        board.abandon(id, attempt, now);
                    }
                    Vec::new()
                }
                BoardOp::ClockJump(delta) => {
                    now = now.saturating_add(delta);
                    Vec::new()
                }
            };

            for effect in effects {
                match effect {
                    vmate_domain::policy::handover_board::HandoverEffect::Notify {
                        timeout_ms,
                        ..
                    } => {
                        prop_assert!((1_000..=60_000).contains(&timeout_ms));
                    }
                    vmate_domain::policy::handover_board::HandoverEffect::Answer {
                        attempt,
                        ..
                    } => {
                        prop_assert!(attempt > highest_attempt);
                        highest_attempt = attempt;
                    }
                    vmate_domain::policy::handover_board::HandoverEffect::Cancel { .. } => {}
                }
            }
        }
    }

    #[test]
    fn route_plan_stateful_invariants_and_no_backwards_clock_lockup(
        ops in prop::collection::vec(route_op_strategy(), 1..60),
    ) {
        let mut plan = RoutePlan::new();
        let mut now = 100_000i64;

        for op in ops {
            match op {
                RouteOp::Choose(route) => {
                    plan.choose(route);
                    prop_assert!(plan.active(route, now));
                }
                RouteOp::Used(route) => {
                    plan.on_result(route, Outcome::Used, now);
                    if plan.chosen() == route {
                        prop_assert!(plan.active(route, now));
                    }
                }
                RouteOp::Failed(route) => {
                    plan.on_result(route, Outcome::Failed("502".into()), now);
                    prop_assert!(!plan.active(route, now));
                    // Backwards jump does not permanently lock out the route.
                    if plan.chosen() == route {
                        prop_assert!(plan.active(route, now.saturating_sub(1)));
                        prop_assert!(plan.active(route, now.saturating_add(SKIP_S)));
                    }
                }
                RouteOp::Forget => {
                    plan.forget();
                    prop_assert_eq!(&plan, &RoutePlan::new());
                }
                RouteOp::ClockJump(delta) => {
                    now = now.saturating_add(delta);
                }
            }

            let other = match plan.chosen() {
                Route::Direct => Route::Proxy,
                Route::Proxy => Route::Direct,
            };
            prop_assert!(!plan.active(other, now));

            let status = plan.status(now);
            prop_assert_eq!(status.chosen, plan.chosen());
            if status.skipped.is_empty() {
                prop_assert_eq!(status.retry_in_secs, None);
            } else {
                let retry = status.retry_in_secs.unwrap();
                prop_assert!((1..=SKIP_S).contains(&retry));
            }
        }
    }

    #[test]
    fn page_state_never_regresses_once_ready_and_always_settles_on_cancel_or_drop(
        ops in prop::collection::vec(page_op_strategy(), 1..60),
    ) {
        let mut status = PageStatus::Loading { waiting: None };
        let mut ever_ready = false;

        for op in ops {
            let prev = status.clone();
            let event = match op {
                PageOp::CacheLoaded(ts) => PageEvent::CacheLoaded {
                    data: PageData {
                        updated_at: ts,
                        count: Some(1),
                    },
                    flow: "f".into(),
                },
                PageOp::CacheReloaded(ts) => PageEvent::CacheReloaded {
                    data: PageData {
                        updated_at: ts,
                        count: Some(1),
                    },
                    flow: "f".into(),
                },
                PageOp::FetchStarted => PageEvent::FetchStarted,
                PageOp::WaitingChanged(w) => PageEvent::WaitingChanged(w),
                PageOp::FetchSucceeded(ts) => PageEvent::FetchSucceeded {
                    data: PageData {
                        updated_at: ts,
                        count: Some(2),
                    },
                    flow: "f".into(),
                },
                PageOp::FetchFailed => PageEvent::FetchFailed(sample_problem()),
                PageOp::FetchDropped => PageEvent::FetchDropped { flow: "f".into() },
                PageOp::FetchCancelled => PageEvent::FetchCancelled { flow: "f".into() },
            };

            let is_settled_event = matches!(
                event,
                PageEvent::FetchDropped { .. } | PageEvent::FetchCancelled { .. }
            );
            let is_cache_loaded = matches!(event, PageEvent::CacheLoaded { .. });
            let is_cache_reloaded = matches!(event, PageEvent::CacheReloaded { .. });

            status = page_state::next(status, event);

            if ever_ready {
                let still_ready = matches!(status, PageStatus::Ready { .. });
                prop_assert!(still_ready, "ready page regressed to {status:?}");
            }
            if is_cache_loaded && matches!(prev, PageStatus::Ready { .. }) {
                prop_assert_eq!(&status, &prev);
            }
            if is_cache_reloaded
                && let (
                    PageStatus::Ready { updated_at: before, .. },
                    PageStatus::Ready { updated_at: after, .. },
                ) = (&prev, &status)
            {
                prop_assert!(after >= before);
            }
            if is_settled_event {
                let settled_cleanly = !matches!(
                    status,
                    PageStatus::Loading { .. }
                        | PageStatus::Ready {
                            activity: PageActivity::Refreshing { .. },
                            ..
                        }
                );
                prop_assert!(settled_cleanly, "page remained spinning after drop/cancel: {status:?}");
            }
            if matches!(status, PageStatus::Ready { .. }) {
                ever_ready = true;
            }
        }
    }

    #[test]
    fn mailbox_state_stateful_invariants_and_storage_roundtrip(
        ops in prop::collection::vec(mailbox_op_strategy(), 1..50),
    ) {
        let mut state = MailboxState::Off;
        let mut progress = Progress::default();

        for op in ops {
            match op {
                MailboxOp::Join(id) => {
                    state = MailboxState::Joined {
                        mailbox: mailbox(id),
                        setup: Setup::NEW,
                    };
                }
                MailboxOp::ApplyInbox {
                    id,
                    confirmed_at,
                    last_otp_at,
                    confirm_sent_at,
                } => {
                    let update = InboxUpdate {
                        kept_confirmation: confirm_sent_at.map(|sent_at| {
                            MailPayload::GmailConfirm {
                                code: Some("123456".into()),
                                link: None,
                                requester: None,
                                sent_at,
                            }
                        }),
                        latest: None,
                        confirmed_at,
                        last_otp_at,
                    };
                    state = state.apply_inbox(id, &update);
                    if let Some(current_id) = state.id()
                        && let Some(next_progress) =
                            progress.sync_newer_confirmation(current_id, state.newer_confirmation())
                    {
                        progress = next_progress;
                    }
                }
                MailboxOp::OpenConfirm => {
                    let _ = progress.note_confirm_opened(&state);
                }
                MailboxOp::MarkDone => {
                    let (next, _) = state.mark_done(&progress);
                    state = next;
                    if let Some(current_id) = state.id()
                        && let Some(next_progress) =
                            progress.sync_newer_confirmation(current_id, state.newer_confirmation())
                    {
                        progress = next_progress;
                    }
                }
                MailboxOp::Unjoin => {
                    state = state.unjoined();
                }
                MailboxOp::Promote(id) => {
                    let (next, _) = state.promote_joined(id);
                    state = next;
                }
                MailboxOp::Rejoin { from, to } => {
                    let (next, _) = state.rejoined(from, mailbox(to));
                    state = next;
                    if let Some(current_id) = state.id()
                        && let Some(next_progress) =
                            progress.sync_newer_confirmation(current_id, state.newer_confirmation())
                    {
                        progress = next_progress;
                    }
                }
                MailboxOp::Forget(id) => {
                    let (next, _) = state.forget_if_id(id);
                    state = next;
                }
            }

            // Invariants after every transition.
            match &state {
                MailboxState::Off => {
                    prop_assert_eq!(state.readiness(), ForwardingReadiness::Off);
                    prop_assert_eq!(state.stored(), None);
                }
                MailboxState::NeedsRejoin { .. } => {
                    prop_assert_eq!(state.readiness(), ForwardingReadiness::NeedsConfirmation);
                    let stored = state.stored().expect("NeedsRejoin has stored form");
                    let roundtripped =
                        MailboxState::from_stored(stored, &progress).expect("valid stored");
                    prop_assert_eq!(roundtripped.id(), state.id());
                    prop_assert!(roundtripped.is_needs_rejoin());
                    prop_assert_eq!(roundtripped.readiness(), state.readiness());
                }
                MailboxState::Joined { .. } => {
                    let stored = state.stored().expect("Joined has stored form");
                    let roundtripped =
                        MailboxState::from_stored(stored, &progress).expect("valid stored");
                    prop_assert_eq!(roundtripped.id(), state.id());
                    prop_assert!(roundtripped.is_joined());
                    prop_assert_eq!(roundtripped.readiness(), state.readiness());
                    prop_assert_eq!(roundtripped.confirmation(), state.confirmation());
                }
            }
        }
    }

    #[test]
    fn tries_state_never_locks_up_on_backwards_clock_jump(
        deltas in prop::collection::vec(-120_000i64..120_000, 1..50),
        window_ms in -1_000i64..60_000,
    ) {
        let mut tries = TriesState::new();
        let key = RunKey::Sweep;
        let mut now = 1_000_000i64;
        let mut last_kept_at: Option<i64> = None;

        for (i, delta) in deltas.into_iter().enumerate() {
            now = now.saturating_add(delta);
            let expected_recent = window_ms > 0
                && last_kept_at
                    .is_some_and(|at| now >= at && now.saturating_sub(at) < window_ms);
            prop_assert_eq!(tries.is_recent(&key, window_ms, now), expected_recent);

            let token = tries.begin(key.clone(), window_ms, now);
            prop_assert_eq!(token.is_none(), expected_recent);
            if let Some(tok) = token {
                if i % 3 == 0 {
                    tries.cancel(&tok);
                    last_kept_at = None;
                } else {
                    last_kept_at = Some(now);
                }
            }
        }
    }
}
