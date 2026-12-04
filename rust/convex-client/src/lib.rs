//! A Convex sync client on a caller-supplied WebSocket, with no async runtime: `base_client`
//! is the sync state machine and `client` drives it from the socket's callbacks and one timer
//! thread.

#![forbid(unsafe_code)]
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

mod base_client;
mod client;
mod socket;
pub mod value;
pub mod wire;

#[cfg(test)]
mod tests;

pub use client::{CallError, ConvexClient, Served, SubscriptionId};
pub use socket::{ConvexNetwork, ConvexSocket, ConvexSocketListener};
