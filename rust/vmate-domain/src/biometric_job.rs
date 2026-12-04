//! Incremental biometric backfill worker step and run outcomes.

use crate::policy::problem::Problem;

/// Outcome of one incremental biometric backfill slice.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum BiometricStep {
    Done { fetched: u32 },
    More { fetched: u32 },
    Failed { problem: Problem, fetched: u32 },
}

/// How a biometric WorkManager run ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum BiometricRun {
    Done,
    Rerun { delay_secs: u64 },
    Retry,
    SignIn,
    GiveUp,
}

/// Summary of a biometric worker run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct BiometricRunEnd {
    pub outcome: BiometricRun,
    pub done: u32,
    pub total: u32,
}
