//! [`TriesState`] on the runtime's [`Clock`], shared between runs: the cooldown window for
//! automatic retries, per [`RunKey`].

use std::sync::{Arc, Mutex, PoisonError};

use vmate_domain::policy::queue::RunKey;
use vmate_domain::policy::tries::{TriesState, TryToken};

use crate::runtime::Clock;

/// Per-[`RunKey`] cooldown tracker backed by a [`Clock`].
#[derive(Clone)]
pub struct Tries {
    clock: Arc<dyn Clock>,
    state: Arc<Mutex<TriesState>>,
}

/// Keeps a [`Tries::begin`] record on [`TryGuard::keep`]; forgets it on drop (cancelled).
pub struct TryGuard {
    state: Arc<Mutex<TriesState>>,
    token: Option<TryToken>,
}

impl Tries {
    pub fn new(clock: Arc<dyn Clock>) -> Self {
        Self {
            clock,
            state: Arc::default(),
        }
    }

    fn state(&self) -> std::sync::MutexGuard<'_, TriesState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether `key` was tried less than `window_ms` ago.
    pub fn is_recent(&self, key: &RunKey, window_ms: i64) -> bool {
        self.state().is_recent(key, window_ms, self.clock.now_ms())
    }

    /// Starts a try for `key` if none happened within `window_ms`; returns `None` when inside the
    /// window. The returned [`TryGuard`] forgets the try if dropped before [`TryGuard::keep`].
    pub fn begin(&self, key: RunKey, window_ms: i64) -> Option<TryGuard> {
        let token = self.state().begin(key, window_ms, self.clock.now_ms())?;
        Some(TryGuard {
            state: self.state.clone(),
            token: Some(token),
        })
    }

    /// Forgets every recorded try (sign-out or account switch).
    pub fn forget_all(&self) {
        self.state().forget_all();
    }
}

impl TryGuard {
    /// Marks the try finished (whether it succeeded or failed): the timestamp stays for its window.
    pub fn keep(mut self) {
        self.token = None;
    }
}

impl Drop for TryGuard {
    fn drop(&mut self) {
        if let Some(token) = self.token.take() {
            (self.state.lock().unwrap_or_else(PoisonError::into_inner)).cancel(&token);
        }
    }
}

#[cfg(test)]
#[path = "tests/tries.rs"]
mod tests;
