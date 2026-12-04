use super::*;
use crate::runtime::ManualClock;

#[test]
fn drop_forgets_try_while_keep_retains_it() {
    let clock = ManualClock::default();
    let tries = Tries::new(Arc::new(clock));
    let key = RunKey::Exams {
        semester: "AP1".into(),
    };
    let window = 60_000;

    let guard = tries.begin(key.clone(), window).expect("first");
    assert!(tries.is_recent(&key, window));
    drop(guard);
    // Cancelled before keep: immediately eligible again.
    assert!(!tries.is_recent(&key, window));
    let guard = tries.begin(key.clone(), window).expect("after cancel");
    guard.keep();
    assert!(tries.is_recent(&key, window));
}

#[test]
fn forget_all_clears_every_key_and_stale_guard_does_not_erase_new_try() {
    let clock = ManualClock::default();
    let tries = Tries::new(Arc::new(clock));
    let key = RunKey::Sweep;
    let window = 60_000;

    let stale = tries.begin(key.clone(), window).expect("first");
    tries.forget_all();
    assert!(!tries.is_recent(&key, window));
    let fresh = tries.begin(key.clone(), window).expect("after forget_all");
    fresh.keep();
    // Dropping the old guard from before forget_all must not remove the new entry.
    drop(stale);
    assert!(tries.is_recent(&key, window));
}
