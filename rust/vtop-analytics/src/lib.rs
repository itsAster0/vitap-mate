//! Pure VIT-AP academic calculators, view models, diffs and wrapped analytics.
//! Zero filesystem I/O, zero networking, zero async runtime, zero wall-clock reads.

#![cfg_attr(not(feature = "ffi"), forbid(unsafe_code))]
#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::indexing_slicing,
        clippy::string_slice,
        clippy::panic
    )
)]

#[cfg(feature = "ffi")]
boltffi::scaffolding!();

pub mod biometric;
pub mod calendar;
pub mod calendar_diff;
pub mod changes_diff;
pub mod course_page;
pub mod exams;
pub mod faculty;
pub mod grades_plan;
pub mod marks;
pub mod outing;
pub mod profile;
pub mod records;
pub mod wrapped;
