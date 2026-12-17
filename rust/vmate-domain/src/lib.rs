//! Pure vitap-mate app domain: state machines, view models, app-specific parsers and redacting
//! secret types. Zero filesystem I/O, zero networking, zero async runtime, zero wall-clock reads.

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

pub mod account;
pub mod activity;
pub mod biometric_job;
pub mod client_config;
pub mod community;
pub mod dev;
pub mod feedback;
pub mod forwarding;
pub mod foundations;
pub mod gmail;
pub mod guides;
pub mod host;
pub mod now;
pub mod pack_state;
pub mod pages;
pub mod policy;
pub mod server;
pub mod shell;
pub mod ui_ir;
pub mod vitian;
pub mod widget_ir;
