//! Cooldown window for automatic retries, per [`RunKey`].
//!
//! Used only by automatic work (calendar and exam-day freshness, background class-history sync,
//! open-app sweep); user-initiated runs never consult it.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use super::RunKey;
use crate::runtime::Clock;

struct Entry {
    at_ms: i64,
    id: u64,
}

#[derive(Default)]
struct State {
    entries: HashMap<RunKey, Entry>,
    next_id: u64,
}

/// Per-[`RunKey`] cooldown tracker backed by a [`Clock`].
#[derive(Clone)]
pub(crate) struct Tries {
    clock: Arc<dyn Clock>,
    state: Arc<Mutex<State>>,
}

/// Keeps a [`Tries::begin`] record on [`TryGuard::keep`]; forgets it on drop (cancelled).
pub(crate) struct TryGuard {
    state: Arc<Mutex<State>>,
    key: Option<RunKey>,
    id: u64,
}

impl Tries {
    pub(crate) fn new(clock: Arc<dyn Clock>) -> Self {
        Self {
            clock,
            state: Arc::default(),
        }
    }

    /// Whether `key` was tried less than `window_ms` ago.
    pub(crate) fn is_recent(&self, key: &RunKey, window_ms: i64) -> bool {
        if window_ms <= 0 {
            return false;
        }
        let now = self.clock.now_ms();
        let state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state
            .entries
            .get(key)
            .is_some_and(|entry| now - entry.at_ms < window_ms)
    }

    /// Starts a try for `key` if none happened within `window_ms`; returns `None` when inside the
    /// window. The returned [`TryGuard`] forgets the try if dropped before [`TryGuard::keep`].
    pub(crate) fn begin(&self, key: RunKey, window_ms: i64) -> Option<TryGuard> {
        let now = self.clock.now_ms();
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        if window_ms > 0
            && state
                .entries
                .get(&key)
                .is_some_and(|entry| now - entry.at_ms < window_ms)
        {
            return None;
        }
        state.next_id = state.next_id.saturating_add(1);
        let id = state.next_id;
        state.entries.insert(key.clone(), Entry { at_ms: now, id });
        Some(TryGuard {
            state: self.state.clone(),
            key: Some(key),
            id,
        })
    }

    /// Forgets every recorded try (sign-out or account switch).
    pub(crate) fn forget_all(&self) {
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entries
            .clear();
    }
}

impl TryGuard {
    /// Marks the try finished (whether it succeeded or failed): the timestamp stays for its window.
    pub(crate) fn keep(mut self) {
        self.key = None;
    }
}

impl Drop for TryGuard {
    fn drop(&mut self) {
        let Some(key) = self.key.take() else {
            return;
        };
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        if state
            .entries
            .get(&key)
            .is_some_and(|entry| entry.id == self.id)
        {
            state.entries.remove(&key);
        }
    }
}

#[cfg(test)]
mod tests {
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
        tries.begin(sem1, window).expect("past window").keep();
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

    #[test]
    fn zero_window_never_blocks() {
        let clock = ManualClock::default();
        let tries = Tries::new(Arc::new(clock));
        tries.begin(RunKey::Sweep, 0).expect("first").keep();
        assert!(!tries.is_recent(&RunKey::Sweep, 0));
        tries.begin(RunKey::Sweep, 0).expect("second").keep();
    }
}
