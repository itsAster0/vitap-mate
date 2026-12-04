//! Flow trace context, sync outcomes, tracked activity runs and batched fetch results.

use crate::policy::problem::{CoreError, Problem};

/// Per-action trace and attendance context passed as the first argument to every Core verb.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct FlowCtx {
    pub id: String,
    pub unattended: bool,
}

impl FlowCtx {
    pub fn attended(id: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            unattended: false,
        }
    }

    pub fn unattended(id: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            unattended: true,
        }
    }
}

/// Which sync run to execute.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum SyncKind {
    Background,
    FetchAll,
}

/// How a sync run ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum SyncOutcome {
    Done,
    StoppedAtOtp,
    Rejected,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct SyncResult {
    pub outcome: SyncOutcome,
    pub fetched: u32,
    pub failed: u32,
}

/// How a tracked activity run is going or ended; durations in ms.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum ActivityRun {
    Running,
    Done { ms: i64 },
    Failed { ms: i64, problem: Problem },
    Cancelled { ms: i64 },
}

/// One tracked VTOP work run, shown in the app bar and recent-activity sheet.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct ActivityEntry {
    pub id: u64,
    pub flow: String,
    pub label: String,
    pub started_at: i64,
    pub run: ActivityRun,
}

/// How an externally tracked run ended.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum TrackEnd {
    Done,
    Failed { problem: Problem },
    Cancelled,
}

/// A page of a batched fetch, and why it was not fetched.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct PageFetched {
    pub name: String,
    pub error: Option<CoreError>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flow_ctx_builders() {
        let ctx = FlowCtx::unattended("sync.bg");
        assert_eq!(ctx.id, "sync.bg");
        assert!(ctx.unattended);

        let attended = FlowCtx::attended("tap.refresh");
        assert_eq!(attended.id, "tap.refresh");
        assert!(!attended.unattended);
    }
}
