#![forbid(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::indexing_slicing,
        clippy::panic,
        clippy::string_slice
    )
)]
//! One sandbox per script context. Hosts supply time, log routing and a
//! validated, in-memory pack. No filesystem or network access is exposed.

mod host;
mod loader;
pub mod protocol;
mod sandbox;
pub mod ui;

pub use host::{ScriptLogSink, TracingSink};
pub use loader::PackSource;
pub use sandbox::{Capabilities, FixedClock, LocalBytecode, ScriptClock, Vm, VmProfile};
