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

/// Canonical course component kind across VTOP's short codes (`ETH`, `ELA`, `LO`, `EPJ`, `PJT`,
/// `TH`) and display names (`Embedded Theory`, `Embedded Lab`, `Lab Only`, `Embedded Project`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CourseTypeKind {
    Theory,
    Lab,
    Project,
}

/// Classifies a VTOP course type string into [`CourseTypeKind`].
pub fn classify_course_type(raw: &str) -> CourseTypeKind {
    let upper = raw.trim().to_ascii_uppercase();
    if matches!(upper.as_str(), "EPJ" | "PJT") || upper.contains("PROJECT") {
        CourseTypeKind::Project
    } else if matches!(upper.as_str(), "ELA" | "LO")
        || upper.ends_with("LA")
        || upper.contains("LAB")
    {
        CourseTypeKind::Lab
    } else {
        CourseTypeKind::Theory
    }
}

/// Student-facing label for a VTOP course type code (`ETH` → `"Theory"`, `ELA` → `"Lab"`,
/// `EPJ` → `"Project"`, `SS` → `"Soft skills"`, else trimmed raw text).
pub fn course_type_label(raw: &str) -> String {
    match raw.trim().to_ascii_uppercase().as_str() {
        "TH" | "ETH" => "Theory".to_string(),
        "LO" | "ELA" => "Lab".to_string(),
        "EPJ" | "PJT" => "Project".to_string(),
        "SS" => "Soft skills".to_string(),
        _ => raw.trim().to_string(),
    }
}

/// VTOP's hostname.
pub const VTOP_HOST: &str = "vtop.vitap.ac.in";

/// VTOP's origin, without a trailing slash.
pub const VTOP_ORIGIN: &str = "https://vtop.vitap.ac.in";

/// The address VTOP's OTP mails come from.
pub const VTOP_OTP_SENDER: &str = "noreply.sdc@vitap.ac.in";

/// Intermediate CA VTOP sometimes fails to send in its chain.
pub const VITAP_INTERMEDIATE_CA_PEM: &str = include_str!("../assets/sectigo_dv_r36.pem");
