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
pub mod clock;
pub mod config;
pub mod gmail;
pub mod session;
pub mod sync;

#[doc(hidden)]
pub fn solve_captcha(data_url: &str) -> Result<String, String> {
    vtop_proto::captcha::solve_data_url(data_url)
}
pub use client::VtopClient;
pub use clock::{SystemClock, VtopClock, now_unix};
pub use config::VtopConfig;
pub use session::SessionState;
pub use vmate_shared::mail_seal;
pub use vtop_proto::{VTOP_HOST, VTOP_ORIGIN, VTOP_OTP_SENDER, VtopError, VtopResult};
pub use vtop_proto::{
    course_pages, dates, error, http, inputs, login, machine, otp, outing, pages, parser, spec,
    types,
};
