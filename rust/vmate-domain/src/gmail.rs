//! Gmail BYOK OAuth client, connected account, OTP, grant and error types (secrets redacted).

use std::fmt;

/// A Desktop-app OAuth client from Google Cloud's JSON.
#[derive(Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct GmailClient {
    pub id: String,
    pub secret: Option<String>,
    pub project: String,
}

impl fmt::Debug for GmailClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GmailClient")
            .field("project", &self.project)
            .field("has_secret", &self.secret.is_some())
            .finish_non_exhaustive()
    }
}

/// The connected Gmail account for OTP auto-fill.
#[derive(Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct GmailAccount {
    pub email: String,
    pub client: GmailClient,
    pub refresh_token: String,
    pub delete_after_reading: bool,
    /// When Google ends the grant (unix ms); 0 when unset.
    pub grant_ends_at_ms: i64,
    pub ended: bool,
    pub needs_reconnect: bool,
    pub days_left: Option<i64>,
}

impl fmt::Debug for GmailAccount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GmailAccount")
            .field("delete_after_reading", &self.delete_after_reading)
            .field("grant_ends_at_ms", &self.grant_ends_at_ms)
            .field("ended", &self.ended)
            .field("needs_reconnect", &self.needs_reconnect)
            .field("days_left", &self.days_left)
            .finish_non_exhaustive()
    }
}

/// An OTP code extracted from Gmail.
#[derive(Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct GmailOtp {
    pub code: String,
    pub message_id: String,
}

impl fmt::Debug for GmailOtp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GmailOtp").finish_non_exhaustive()
    }
}

/// Gmail OAuth grant handed to the server for offline sign-in.
#[derive(Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct GmailGrant {
    pub refresh_token: String,
    pub client_id: String,
    pub client_secret: Option<String>,
    pub delete_after_reading: bool,
}

impl fmt::Debug for GmailGrant {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GmailGrant")
            .field("delete_after_reading", &self.delete_after_reading)
            .field("has_secret", &self.client_secret.is_some())
            .finish_non_exhaustive()
    }
}

/// Gmail connection / OTP fetch failure.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::error)]
pub enum GmailError {
    Unreachable { reason: String },
    Offline { reason: String },
    BadFile { reason: String },
    BadJson { reason: String },
    WrongClientType { reason: String },
    BadClientId { reason: String },
    NoTokens { reason: String },
    NoScope { reason: String },
    NoEmail { reason: String },
    WrongAccount { reason: String },
    GmailOff { reason: String },
    NotConnected { reason: String },
    SignInRefused { code: String, reason: String },
    BadState { reason: String },
    Timeout { reason: String },
    Unauthorized { reason: String },
    Forbidden { status: String, reason: String },
    InvalidGrant { reason: String },
    InvalidClient { reason: String },
    Http { status: u16, reason: String },
    Ended { reason: String },
}

impl GmailError {
    pub fn id(&self) -> String {
        match self {
            Self::Unreachable { .. } => "unreachable".into(),
            Self::Offline { .. } => "offline".into(),
            Self::BadFile { .. } => "bad_file".into(),
            Self::BadJson { .. } => "bad_json".into(),
            Self::WrongClientType { .. } => "wrong_client_type".into(),
            Self::BadClientId { .. } => "bad_client_id".into(),
            Self::NoTokens { .. } => "no_tokens".into(),
            Self::NoScope { .. } => "no_scope".into(),
            Self::NoEmail { .. } => "no_email".into(),
            Self::WrongAccount { .. } => "wrong_account".into(),
            Self::GmailOff { .. } => "gmail_off".into(),
            Self::NotConnected { .. } => "not_connected".into(),
            Self::SignInRefused { code, .. } => code.clone(),
            Self::BadState { .. } => "bad_state".into(),
            Self::Timeout { .. } => "timeout".into(),
            Self::Unauthorized { .. } => "unauthorized".into(),
            Self::Forbidden { .. } => "forbidden".into(),
            Self::InvalidGrant { .. } => "invalid_grant".into(),
            Self::InvalidClient { .. } => "invalid_client".into(),
            Self::Http { status, .. } => format!("http_{status}"),
            Self::Ended { .. } => "ended".into(),
        }
    }

    pub fn unreachable() -> Self {
        Self::Unreachable {
            reason: "Couldn't reach Google. Check your connection.".into(),
        }
    }

    pub fn offline() -> Self {
        Self::Offline {
            reason: "Couldn't reach Google. Check your connection.".into(),
        }
    }

    pub fn ended() -> Self {
        Self::Ended {
            reason: "Google disconnected Gmail (unverified Google projects expire every 7 days). Reconnect in Settings → Account & semester → OTP auto-fill.".into(),
        }
    }

    pub fn timeout() -> Self {
        Self::Timeout {
            reason: "Google sign-in took too long. Try again.".into(),
        }
    }

    pub fn sign_in_refused(error: &str) -> Self {
        let reason = match error {
            "access_denied" => {
                "Google denied access. Make sure your college email is added as a test user (step 4 of the guide), then try again."
            }
            "invalid_client" | "unauthorized_client" => {
                "Google didn't recognise your OAuth client. Check the file you imported and try again."
            }
            _ => "Google sign-in didn't finish. Please try again.",
        };
        Self::SignInRefused {
            code: error.into(),
            reason: reason.into(),
        }
    }
}

impl fmt::Display for GmailError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let reason = match self {
            Self::Unreachable { reason }
            | Self::Offline { reason }
            | Self::BadFile { reason }
            | Self::BadJson { reason }
            | Self::WrongClientType { reason }
            | Self::BadClientId { reason }
            | Self::NoTokens { reason }
            | Self::NoScope { reason }
            | Self::NoEmail { reason }
            | Self::WrongAccount { reason }
            | Self::GmailOff { reason }
            | Self::NotConnected { reason }
            | Self::SignInRefused { reason, .. }
            | Self::BadState { reason }
            | Self::Timeout { reason }
            | Self::Unauthorized { reason }
            | Self::Forbidden { reason, .. }
            | Self::InvalidGrant { reason }
            | Self::InvalidClient { reason }
            | Self::Http { reason, .. }
            | Self::Ended { reason } => reason,
        };
        f.write_str(reason)
    }
}

impl std::error::Error for GmailError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gmail_secrets_are_redacted_in_debug() {
        let gmail = GmailAccount {
            email: "student@vitapstudent.ac.in".into(),
            client: GmailClient {
                id: "123.apps.googleusercontent.com".into(),
                secret: Some("gmail-client-secret".into()),
                project: "demo".into(),
            },
            refresh_token: "gmail-refresh-secret".into(),
            delete_after_reading: true,
            grant_ends_at_ms: 0,
            ended: false,
            needs_reconnect: false,
            days_left: None,
        };
        let gmail_dbg = format!("{gmail:?}");
        assert!(!gmail_dbg.contains("gmail-client-secret"));
        assert!(!gmail_dbg.contains("gmail-refresh-secret"));
    }

    #[test]
    fn gmail_errors_use_clean_copy_and_preserve_ids() {
        let ended = GmailError::ended();
        assert_eq!(ended.id(), "ended");
        assert_eq!(
            ended.to_string(),
            "Google disconnected Gmail (unverified Google projects expire every 7 days). Reconnect in Settings → Account & semester → OTP auto-fill."
        );

        let denied = GmailError::sign_in_refused("access_denied");
        assert_eq!(denied.id(), "access_denied");
        assert_eq!(
            denied.to_string(),
            "Google denied access. Make sure your college email is added as a test user (step 4 of the guide), then try again."
        );

        let refused = GmailError::sign_in_refused("invalid_request");
        assert_eq!(refused.id(), "invalid_request");
        assert_eq!(
            refused.to_string(),
            "Google sign-in didn't finish. Please try again."
        );
        assert!(!refused.to_string().contains("invalid_request"));
    }
}
