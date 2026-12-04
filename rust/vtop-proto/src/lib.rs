//! VTOP without I/O: HTML parsers, the typed data they return, validated
//! inputs, errors, and the [`http`] request/response shapes a transport
//! carries. No async runtime, networking or TLS; the app (Kotlin, Android
//! HttpURLConnection/HttpEngine) and the server (reqwest) each bring their own
//! transport.
//!
//! Nothing here logs. Cookies, passwords, OTPs and CSRF tokens never appear
//! in a `Debug` output.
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

pub mod captcha;
pub mod course_pages;
pub mod dates;
pub mod error;
pub mod gmail;
pub mod http;
pub mod inputs;
pub mod login;
pub mod machine;
pub mod otp;
pub mod outing;
pub mod pages;
pub mod parser;
pub mod spec;
pub mod types;

pub use error::{VtopError, VtopResult};

/// VTOP's hostname.
pub const VTOP_HOST: &str = "vtop.vitap.ac.in";

/// VTOP's origin, without a trailing slash.
pub const VTOP_ORIGIN: &str = "https://vtop.vitap.ac.in";

/// The address VTOP's OTP mails come from.
pub const VTOP_OTP_SENDER: &str = "noreply.sdc@vitap.ac.in";

/// Intermediate CA VTOP sometimes fails to send in its chain.
pub const VITAP_INTERMEDIATE_CA_PEM: &str = include_str!("../assets/sectigo_dv_r36.pem");

use std::time::{SystemTime, UNIX_EPOCH};

/// Seconds since the unix epoch; 1 if the clock is before it.
pub fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(1, |elapsed| elapsed.as_secs())
}
