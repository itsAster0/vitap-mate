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
#[path = "tests/tries.rs"]
mod tests;
