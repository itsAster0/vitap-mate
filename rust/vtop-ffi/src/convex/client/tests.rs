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
