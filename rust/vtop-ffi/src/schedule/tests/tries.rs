use super::*;
use crate::runtime::ManualClock;

#[test]
fn window_blocks_retries_until_elapsed_and_is_per_key() {
    let clock = ManualClock::default();
    let tries = Tries::new(Arc::new(clock.clone()));
    let sem1 = RunKey::Calendar {
        semester: "AP1".into(),
    };
    let sem2 = RunKey::Calendar {
        semester: "AP2".into(),
    };
    let window = 15 * 60_000;

    let guard = tries.begin(sem1.clone(), window).expect("first try");
    assert!(tries.is_recent(&sem1, window));
    assert!(tries.begin(sem1.clone(), window).is_none());
    // Different key has its own window.
    let other = tries.begin(sem2.clone(), window).expect("other key");
    guard.keep();
    other.keep();

    clock.advance((window - 1) as u64);
    assert!(tries.is_recent(&sem1, window));
    assert!(tries.begin(sem1.clone(), window).is_none());

    clock.advance(1);
    assert!(!tries.is_recent(&sem1, window));
    tries
        .begin(sem1.clone(), window)
        .expect("past window")
        .keep();
    // A zero window never blocks.
    tries.begin(sem1.clone(), 0).expect("zero window").keep();
    assert!(!tries.is_recent(&sem1, 0));
}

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
