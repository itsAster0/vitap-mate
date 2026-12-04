//! Formats the app and the engine share with each other and with the backend.
//! The backend is TypeScript and keeps its own copy of what it needs
//! (`backend/convex/lib/`); a change here must be made there too. No
//! I/O, so it builds for every target.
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

pub mod account;
pub mod device_sig;
pub mod engine;
pub mod mail_seal;
pub mod mailbox;
pub mod tokens;

/// For the app's Convex client, which reads `{ "$bytes": base64 }` values.
pub use base64;
