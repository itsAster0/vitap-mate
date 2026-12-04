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
