use super::super::identity::RENEW_AHEAD_MS;
use super::*;

#[derive(Default)]
struct Heard(Mutex<Vec<String>>);

impl LiveListener for Heard {
    fn on_change(&self) {
        self.0.lock().unwrap().push("change".into());
    }
    fn on_error(&self, error: LiveError) {
        self.0.lock().unwrap().push(format!("{error:?}"));
    }
}

#[test]
fn held_watches_renew_the_jwt_a_minute_early() {
    let expires = 1_000_000;
    let due = Some(expires - RENEW_AHEAD_MS);
    // Far off: it looks again within the check, to notice the watches went.
    assert_eq!(renew_in(due, 0), Some(KEEP_CHECK));
    assert_eq!(
        renew_in(due, expires - RENEW_AHEAD_MS - 5_000),
        Some(Duration::from_secs(5))
    );
    // Due, past due, or no JWT yet: renewed now.
    assert_eq!(renew_in(due, expires - RENEW_AHEAD_MS), None);
    assert_eq!(renew_in(due, expires), None);
    assert_eq!(renew_in(None, 0), None);
}

#[test]
fn renewal_coordinator_coalesces_requests_and_stops_when_watches_drop() {
    let mut renewal = Renewal::default();
    let now_ms = 10_000;
    let held_a = Arc::new(());
    let held_b = Arc::new(());
    assert!(
        renewal.watch(&held_a, "f1").is_some(),
        "first watch starts task"
    );
    assert!(
        renewal.watch(&held_b, "f2").is_none(),
        "second watch reuses task"
    );

    // Multiple unauthenticated watch failures coalesce into one immediate run and dedupe listeners.
    let listener_a: Arc<dyn LiveListener> = Arc::new(Heard::default());
    let listener_b: Arc<dyn LiveListener> = Arc::new(Heard::default());
    assert!(renewal.request_now("f1", listener_a.clone()).is_none());
    assert!(renewal.request_now("f1", listener_a.clone()).is_none());
    assert!(renewal.request_now("f2", listener_b.clone()).is_none());
    assert_eq!(renewal.pending.len(), 2);

    assert_eq!(
        renewal.decide(Some(1_000_000), 0, now_ms),
        RenewDecision::Run { flow: "f2".into() }
    );
    assert_eq!(renewal.phase, RenewPhase::Renewing);

    // Server change pokes the coordinator without spawning a second task.
    let before_signal = renewal.signal;
    renewal.poke();
    assert!(renewal.running);
    assert!(renewal.signal > before_signal);

    // No identity stops the coordinator and returns both pending listeners to notify.
    let (stop, notify) = renewal.finish(&Err(CoreError::ConsentDenied), now_ms);
    assert!(stop);
    assert_eq!(notify.len(), 2);
    assert!(!renewal.running);

    // Restarting then dropping all watches cleanly transitions to Stop.
    assert!(renewal.watch(&held_a, "f3").is_some());
    drop(held_a);
    drop(held_b);
    assert_eq!(
        renewal.decide(Some(1_000_000), 0, now_ms),
        RenewDecision::Stop
    );
    assert!(!renewal.running);
}

#[test]
fn live_listener_panics_are_caught_cleanly() {
    struct PanickingListener;
    impl LiveListener for PanickingListener {
        fn on_change(&self) {
            panic!("kotlin callback threw");
        }
        fn on_error(&self, _error: LiveError) {
            panic!("kotlin error callback threw");
        }
    }
    let listener = PanickingListener;
    tell_change(&listener);
    tell_error(&listener, LiveError::Transient);
}

#[test]
fn live_errors_say_what_the_app_does_next() {
    let status = |code, message: &str| EdgeError::Status {
        code,
        message: message.into(),
    };
    for code in [
        ServerCode::Unauthenticated,
        ServerCode::ServerError,
        ServerCode::NotFound,
        ServerCode::BadRequest,
    ] {
        assert_eq!(LiveError::from(status(code, "x")), LiveError::Transient);
    }
    assert_eq!(
        LiveError::from(status(ServerCode::DeviceRemoved, "Removed.")),
        LiveError::NoIdentity {
            message: "Removed.".into()
        }
    );
    assert_eq!(
        LiveError::from(status(ServerCode::Unknown("mailbox_full".into()), "Full.")),
        LiveError::Stopped {
            message: "Full.".into()
        }
    );
    assert_eq!(
        LiveError::from(EdgeError::Offline),
        LiveError::Stopped {
            message:
                "Can't reach Vitap Mate right now. Check your internet connection and try again."
                    .into()
        }
    );
}

#[test]
fn backwards_clock_jump_does_not_wedge_proactive_renewal() {
    let mut renewal = Renewal::default();
    let held = Arc::new(());
    assert!(renewal.watch(&held, "f.clock").is_some());

    // Simulate a transient failure at T = 10_000_000 ms (sets retry_after_ms = T + 30_000).
    let t0 = 10_000_000_i64;
    let (stop, notify) = renewal.finish(&Err(CoreError::Offline), t0);
    assert!(!stop);
    assert!(notify.is_empty());

    // Normal forward progress within KEEP_CHECK_MS still waits for the remaining backoff.
    assert!(matches!(
        renewal.decide(None, t0 + 10_000, t0 + 10_000),
        RenewDecision::Wait { duration, .. } if duration == Duration::from_millis(20_000)
    ));

    // Clock jumps backwards by 2 hours: left_ms > KEEP_CHECK_MS resets retry_after_ms instead of
    // stalling renewals for 2 hours.
    let jumped_back = t0 - 2 * 3_600_000;
    assert_eq!(
        renewal.decide(None, jumped_back, jumped_back),
        RenewDecision::Run {
            flow: "f.clock".into()
        }
    );
    assert!(renewal.retry_after_ms.is_none());
}

#[test]
fn dropping_core_releases_shared_while_renewal_coordinator_is_sleeping() {
    let fs = Arc::new(crate::store::fs::InMemoryFs::new());
    let clock = Arc::new(crate::runtime::ManualClock::at(10_000));
    let core = Core::open_simulated("/sim", fs, clock).unwrap();
    let weak_shared = Arc::downgrade(&core.shared);

    // Start the renewal coordinator sleeping on a watch with a far-future JWT due time.
    let held = Arc::new(());
    let run_id = {
        let mut state = core.shared.backend_state();
        let _ = state.auth.on_issued(
            super::super::auth::GrantKind::Refresh,
            "https://test",
            "22BCE0001",
            "jwt-test".into(),
            10_000_000,
            None,
        );
        state.renewal.watch(&held, "f.leak")
    };
    let run_id = run_id.expect("first watch starts renewal coordinator");
    run_renewal_coordinator(Arc::downgrade(&core), &core.shared, run_id);

    // Pump simulated runtime so the coordinator enters its 30s sleep.
    let _ = core.shared.runtime.step_all();
    assert!(core.shared.backend_state().renewal.running);

    // Dropping Core (even while `held` is still alive and without advancing the clock) must
    // immediately cancel the task and drop `Shared` (no Arc<Shared> cycle).
    drop(core);
    assert!(
        weak_shared.upgrade().is_none(),
        "Shared leaked after Core drop while renewal coordinator was sleeping"
    );
    drop(held);
}
