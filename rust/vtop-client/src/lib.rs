//! VTOP client core: login, session handling, fetchers and HTML parsers.
//!
//! The parsers, types, inputs and errors live in `vtop-proto` (no I/O) and are
//! re-exported here at their old paths. `vmate-core` wraps this crate for the
//! app; `vtop-engine` and `vtop-mcp` use it on the server.
//!
//! Logging goes through the [`log`] facade with the targets `rust.auth` and
//! `rust.network`. Cookies, passwords, OTPs and CSRF tokens are never logged.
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

pub mod client;
pub mod config;
#[cfg(feature = "reqwest")]
pub mod gmail;
/// The OTP mail parser alone; the `reqwest` feature adds the Gmail client.
#[cfg(not(feature = "reqwest"))]
pub use vtop_proto::gmail;
pub mod session;
pub mod sync;

#[doc(hidden)]
pub fn solve_captcha(data_url: &str) -> Result<String, String> {
    vtop_proto::captcha::solve_data_url(data_url)
}
pub use client::VtopClient;
pub use config::VtopConfig;
pub use session::SessionState;
pub use vmate_shared::mail_seal;
pub use vmate_shared::page_dictionary;
pub use vtop_proto::{VTOP_HOST, VTOP_ORIGIN, VTOP_OTP_SENDER, VtopError, VtopResult};
pub use vtop_proto::{
    course_pages, dates, error, http, inputs, login, machine, now_unix, otp, outing, pages, parser,
    spec, types,
};
