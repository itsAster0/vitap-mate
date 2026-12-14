//! Wall clock and sleep abstraction for `vtop-client`, so callers (and
//! deterministic simulation tests) can drive cookie expiry, page timestamps,
//! login timestamps and retry pauses without wall-clock time or OS timer
//! threads.

use std::future::Future;
use std::pin::Pin;
#[cfg(target_arch = "wasm32")]
use std::time::Duration;
#[cfg(not(target_arch = "wasm32"))]
use std::time::{Duration, SystemTime, UNIX_EPOCH};
#[cfg(target_arch = "wasm32")]
use web_time::{SystemTime, UNIX_EPOCH};

/// Seconds since the unix epoch; 1 if the system clock is before it.
pub fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(1, |elapsed| elapsed.as_secs())
}

/// Clock and sleep source injected into [`crate::VtopClient`],
/// [`crate::session::ResettableJar`] and [`crate::gmail::GmailClient`].
pub trait VtopClock: Send + Sync {
    /// Current wall time as seconds since the unix epoch.
    fn now_unix(&self) -> u64;
    /// Resolves after `dur` has elapsed on this clock.
    fn sleep(&self, dur: Duration) -> Pin<Box<dyn Future<Output = ()> + Send>>;
}

/// Real wall clock backed by `SystemTime::now()` and [`crate::sync::sleep`].
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemClock;

impl VtopClock for SystemClock {
    fn now_unix(&self) -> u64 {
        now_unix()
    }

    fn sleep(&self, dur: Duration) -> Pin<Box<dyn Future<Output = ()> + Send>> {
        Box::pin(crate::sync::sleep(dur))
    }
}
