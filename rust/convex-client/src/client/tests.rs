use super::*;

#[test]
fn system_jitter_stays_between_half_and_all() {
    let clock = SystemClock(Instant::now());
    for _ in 0..100 {
        let delay = clock.jitter(30_000);
        assert!((15_000..=30_000).contains(&delay), "{delay}");
    }
}

#[test]
fn sync_url_points_at_api_sync() {
    assert_eq!(sync_url("https://a.example/"), "wss://a.example/api/sync");
    assert_eq!(
        sync_url("http://127.0.0.1:3210"),
        "ws://127.0.0.1:3210/api/sync"
    );
    assert_eq!(
        sync_url("wss://a.example/api/sync"),
        "wss://a.example/api/sync"
    );
}

#[test]
fn session_ids_differ() {
    assert_ne!(*random_session_id(), *random_session_id());
}

#[test]
fn push_io_caps_queue_and_rejects_send_overflow() {
    let mut io = VecDeque::new();
    let noop: Callback = Arc::new(|_| {});
    // Filling with updates stays capped at MAX_IO_QUEUE by shedding oldest updates.
    for i in 0..(MAX_IO_QUEUE + 25) {
        assert!(push_io(
            &mut io,
            Some(1),
            Io::Update(noop.clone(), Ok(Value::from(i))),
        ));
    }
    assert_eq!(io.len(), MAX_IO_QUEUE);

    // Filling with current-epoch Sends caps at MAX_IO_QUEUE and signals overflow on Send.
    io.clear();
    for i in 0..MAX_IO_QUEUE {
        assert!(push_io(
            &mut io,
            Some(2),
            Io::Send {
                epoch: 2,
                text: i.to_string(),
            },
        ));
    }
    assert!(!push_io(
        &mut io,
        Some(2),
        Io::Send {
            epoch: 2,
            text: "overflow".into(),
        },
    ));
    assert_eq!(io.len(), MAX_IO_QUEUE);

    // Stale-epoch Sends are pruned to make room for the current epoch.
    assert!(push_io(
        &mut io,
        Some(3),
        Io::Send {
            epoch: 3,
            text: "fresh".into(),
        },
    ));
    assert_eq!(io.len(), 1);
}

#[test]
fn queue_updates_does_not_advance_last_when_io_queue_is_saturated() {
    use super::super::value::ConvexValue;
    use super::super::wire::{
        LogLinesMessage, QueryId, StateModification, StateVersion, Timestamp,
    };
    use std::sync::atomic::{AtomicUsize, Ordering};

    let mut base = BaseConvexClient::new();
    let path: UdfPath = "messages:list".parse().unwrap();
    let subscriber = base.subscribe(path, Default::default());
    let _ = base
        .receive_message(ServerMessage::Transition {
            start_version: StateVersion::initial(),
            end_version: StateVersion {
                query_set: 1,
                identity: 0,
                ts: Timestamp::try_from(1u64).unwrap(),
            },
            modifications: vec![StateModification::QueryUpdated {
                query_id: QueryId::new(0),
                value: ConvexValue(serde_json::json!({ "v": 1 })),
                log_lines: LogLinesMessage(Vec::new()),
                journal: None,
            }],
            client_clock_skew: None,
            server_ts: None,
        })
        .unwrap();

    let delivered = Arc::new(AtomicUsize::new(0));
    let delivered_cb = delivered.clone();
    let mut subscriptions = HashMap::new();
    subscriptions.insert(
        SubscriptionId(1),
        Subscription {
            subscriber,
            on_update: Arc::new(move |_| {
                delivered_cb.fetch_add(1, Ordering::SeqCst);
            }),
            last: None,
        },
    );

    // Fill io with current-epoch Send items so `push_io` must reject `Io::Update`.
    let mut io = VecDeque::new();
    for i in 0..MAX_IO_QUEUE {
        assert!(push_io(
            &mut io,
            Some(1),
            Io::Send {
                epoch: 1,
                text: i.to_string(),
            },
        ));
    }

    let mut state = State {
        base,
        session_id: random_session_id(),
        link: Link::Opening {
            epoch: 1,
            socket: None,
            opened: false,
        },
        next_epoch: 1,
        connection_count: 0,
        last_close_reason: String::new(),
        backoff_ms: INITIAL_BACKOFF_MS,
        last_server_ms: 0,
        last_used_ms: 0,
        pending: 0,
        next_subscription: 2,
        subscriptions,
        auth_changed: false,
        io,
        draining: false,
        woken: false,
    };

    queue_updates(&mut state);
    assert!(
        state.subscriptions[&SubscriptionId(1)].last.is_none(),
        "dropped update must not advance subscription.last"
    );

    // Once space opens up, the next queue_updates enqueues the update and advances `last`.
    state.io.clear();
    queue_updates(&mut state);
    assert!(state.subscriptions[&SubscriptionId(1)].last.is_some());
    assert_eq!(state.io.len(), 1);
    if let Some(Io::Update(cb, update)) = state.io.pop_front() {
        cb(update);
    }
    assert_eq!(delivered.load(Ordering::SeqCst), 1);
}
