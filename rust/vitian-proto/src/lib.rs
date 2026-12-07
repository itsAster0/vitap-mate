//! VITian-AP's app API without I/O: its crypto and headers, the request and response shapes, and
//! mappers into the frozen page types of [`vtop_proto::types`], so a page saved from VITian reads
//! like the one VTOP gave. The API is described in `rust/VITIAN_API_COMPLETE.md`.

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

pub mod crypto;
pub mod map;
pub mod wire;

pub use crypto::build_headers;
pub use map::{
    fill_marks_faculty, map_attendance, map_exam_schedule, map_full_attendance, map_marks,
    map_mentor, map_semesters, map_timetable,
};
pub use wire::{AuthRequest, Endpoint, VitianAttendanceMeta, decode};

/// The server, with its trailing slash: paths are appended as they are.
pub const VITIAN_ORIGIN: &str = "https://mobileapp.vitap.ac.in/";

/// Where every [`AuthRequest`] is posted.
pub const APP_LOGIN_PATH: &str = "login/vitian/appLogin";

/// Where signed-in calls live, unless `submitOtp` names another place.
pub const DEFAULT_URL_PATH: &str = "api/vitian/";

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum VitianError {
    #[error("the VITian session has expired")]
    SessionExpired,
    #[error("VITian is unavailable")]
    ServiceUnavailable,
    #[error("VITian answered HTTP {0}")]
    Status(u16),
    /// The server's own words, empty when it gave none (a wrong OTP).
    #[error("VITian refused the request: {0}")]
    Rejected(String),
    #[error("VITian's answer could not be decrypted")]
    Decrypt,
    #[error("VITian's answer could not be read: {0}")]
    Parse(String),
    #[error("too long to encrypt for VITian")]
    TooLong,
    #[error("no random bytes")]
    Random,
}

impl From<serde_json::Error> for VitianError {
    fn from(error: serde_json::Error) -> Self {
        let text = error.to_string();
        // serde quotes the value it tripped on, which may be the student's: only a missing
        // field's name is safe to log.
        Self::Parse(if text.starts_with("missing field") {
            text
        } else {
            format!("line {} column {}", error.line(), error.column())
        })
    }
}
