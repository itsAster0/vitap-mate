//! Pure vitap-mate app domain: calculations, state machines, view models, and redacting secret
//! types. Zero filesystem I/O, zero networking, zero async runtime, zero wall-clock reads.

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

pub mod contract;
pub mod foundations;
pub mod pages;
pub mod policy;
