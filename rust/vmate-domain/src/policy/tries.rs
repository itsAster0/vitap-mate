//! Pure cooldown window tracker for automatic retries, per [`RunKey`].
//!
//! Used only by automatic work (calendar and exam-day freshness, background class-history sync,
//! open-app sweep); user-initiated runs never consult it. Time (`now_ms`) is passed in by the
//! caller so the tracker stays pure and deterministic.

use std::collections::HashMap;

use super::queue::RunKey;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Entry {
    at_ms: i64,
    id: u64,
}

/// Token identifying a started try so cancellation only forgets that exact try.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TryToken {
    pub key: RunKey,
    pub id: u64,
}

/// Pure per-[`RunKey`] cooldown state.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct TriesState {
    entries: HashMap<RunKey, Entry>,
    next_id: u64,
}

impl TriesState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether `key` was tried less than `window_ms` before `now_ms`.
    pub fn is_recent(&self, key: &RunKey, window_ms: i64, now_ms: i64) -> bool {
        if window_ms <= 0 {
            return false;
        }
        self.entries
            .get(key)
            .is_some_and(|entry| now_ms - entry.at_ms < window_ms)
    }

    /// Starts a try for `key` at `now_ms` if none happened within `window_ms`; returns `None`
    /// when inside the window. Pass the returned [`TryToken`] to [`Self::cancel`] if the try is
    /// aborted before completion, or drop it to keep the cooldown timestamp.
    pub fn begin(&mut self, key: RunKey, window_ms: i64, now_ms: i64) -> Option<TryToken> {
        if window_ms > 0
            && self
                .entries
                .get(&key)
                .is_some_and(|entry| now_ms - entry.at_ms < window_ms)
        {
            return None;
        }
        self.next_id = self.next_id.saturating_add(1);
        let id = self.next_id;
        self.entries
            .insert(key.clone(), Entry { at_ms: now_ms, id });
        Some(TryToken { key, id })
    }

    /// Forgets the try identified by `token`, leaving newer tries for the same key intact.
    pub fn cancel(&mut self, token: &TryToken) {
        if self
            .entries
            .get(&token.key)
            .is_some_and(|entry| entry.id == token.id)
        {
            self.entries.remove(&token.key);
        }
    }

    /// Forgets every recorded try (sign-out or account switch).
    pub fn forget_all(&mut self) {
        self.entries.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_blocks_retries_until_elapsed_and_is_per_key() {
        let mut tries = TriesState::new();
        let sem1 = RunKey::Calendar {
            semester: "AP1".into(),
        };
        let sem2 = RunKey::Calendar {
            semester: "AP2".into(),
        };
        let window = 15 * 60_000;
        let mut now = 0i64;

        let _first = tries.begin(sem1.clone(), window, now).expect("first try");
        assert!(tries.is_recent(&sem1, window, now));
        assert!(tries.begin(sem1.clone(), window, now).is_none());
        let _other = tries.begin(sem2.clone(), window, now).expect("other key");

        now += window - 1;
        assert!(tries.is_recent(&sem1, window, now));
        assert!(tries.begin(sem1.clone(), window, now).is_none());

        now += 1;
        assert!(!tries.is_recent(&sem1, window, now));
        assert!(tries.begin(sem1.clone(), window, now).is_some());
        assert!(tries.begin(sem1.clone(), 0, now).is_some());
        assert!(!tries.is_recent(&sem1, 0, now));
    }

    #[test]
    fn cancel_forgets_try_while_keeping_retains_it() {
        let mut tries = TriesState::new();
        let key = RunKey::Exams {
            semester: "AP1".into(),
        };
        let window = 60_000;

        let token = tries.begin(key.clone(), window, 0).expect("first");
        assert!(tries.is_recent(&key, window, 0));
        tries.cancel(&token);
        assert!(!tries.is_recent(&key, window, 0));

        let _kept = tries.begin(key.clone(), window, 0).expect("after cancel");
        assert!(tries.is_recent(&key, window, 0));
    }

    #[test]
    fn forget_all_clears_every_key_and_stale_cancel_does_not_erase_new_try() {
        let mut tries = TriesState::new();
        let key = RunKey::Sweep;
        let window = 60_000;

        let stale = tries.begin(key.clone(), window, 0).expect("first");
        tries.forget_all();
        assert!(!tries.is_recent(&key, window, 0));
        let _fresh = tries
            .begin(key.clone(), window, 0)
            .expect("after forget_all");
        tries.cancel(&stale);
        assert!(tries.is_recent(&key, window, 0));
    }
}
