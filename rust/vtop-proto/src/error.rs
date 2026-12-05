use serde::Serialize;

/// Every failure the VTOP client can report.
///
/// The variants and their payloads are part of the Dart API (mirrored by the
/// FFI crate), so add new variants rather than reshaping existing ones.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, thiserror::Error)]
pub enum VtopError {
    #[error("Network connection error")]
    NetworkError,
    #[error("VTOP server error: {0}")]
    VtopServerError(String),
    #[error("Authentication failed: {0}")]
    AuthenticationFailed(String),
    #[error("Couldn't read your registration number from VTOP.")]
    RegistrationParsingError,
    #[error("Invalid username or password")]
    InvalidCredentials,
    #[error("Your VTOP sign-in expired.")]
    SessionExpired,
    #[error("Couldn't read VTOP's response.")]
    ParseError(String),
    #[error("{0}")]
    ConfigurationError(String),
    #[error("Captcha verification required")]
    CaptchaRequired,
    #[error("Invalid response from server")]
    InvalidResponse,
    /// VTOP wants the emailed security OTP. Carries a message and the unix
    /// time (seconds) the challenge was issued.
    #[error("Verification code required: {0}")]
    OTPRequired(String, u64),
    /// VTOP is down or too slow to answer, as opposed to the phone being
    /// offline. Carries what happened, worded for the user.
    #[error("VTOP is unavailable: {0}")]
    VtopUnavailable(String),
    /// VTOP said the submitted security OTP has expired; carries VTOP's text.
    #[error("OTP expired: {0}")]
    OtpExpired(String),
}

pub type VtopResult<T> = Result<T, VtopError>;
