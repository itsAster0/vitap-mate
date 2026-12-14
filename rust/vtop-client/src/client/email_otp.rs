//! Login that answers VTOP's security OTP by itself: from a code source,
//! or (feature `reqwest`) from Gmail.

#[cfg(feature = "reqwest")]
use std::collections::HashSet;
use std::future::Future;
#[cfg(target_arch = "wasm32")]
use std::time::Duration;
#[cfg(not(target_arch = "wasm32"))]
use std::time::{Duration, Instant};
#[cfg(target_arch = "wasm32")]
use web_time::Instant;

use log::Level;

use super::VtopClient;
use crate::error::{VtopError, VtopResult};
#[cfg(feature = "reqwest")]
use crate::gmail::{self, GmailAccess, GmailOtpError};

/// What [`VtopClient::login_with_gmail_otp`] did.
#[cfg(feature = "reqwest")]
#[derive(Debug)]
pub struct EmailOtpLogin {
    /// `Ok` when signed in. `Err(OTPRequired)` when the OTP still has to be
    /// entered (Gmail had no usable email); the session is then waiting for
    /// [`VtopClient::submit_security_otp`] as after a plain login.
    pub result: VtopResult<()>,
    /// Why Gmail could not supply the OTP, if it was asked.
    pub gmail_error: Option<GmailOtpError>,
}

#[cfg(feature = "reqwest")]
impl VtopClient {
    /// Logs in, and if VTOP asks for the emailed security OTP, reads it from
    /// Gmail with `gmail` (waiting up to `wait` for the email) and submits
    /// it. A code VTOP rejects is skipped and the next email is tried.
    pub async fn login_with_gmail_otp(
        &mut self,
        gmail: Option<&GmailAccess>,
        wait: Duration,
    ) -> EmailOtpLogin {
        let (message, issued_at) = match self.login().await {
            Err(VtopError::OTPRequired(message, issued_at)) => (message, issued_at),
            other => {
                return EmailOtpLogin {
                    result: other,
                    gmail_error: None,
                };
            }
        };
        let otp_required = || Err(VtopError::OTPRequired(message.clone(), issued_at));
        let Some(gmail) = gmail else {
            return EmailOtpLogin {
                result: otp_required(),
                gmail_error: None,
            };
        };

        let deadline = Instant::now() + wait;
        let mut tried = HashSet::new();
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            let found = match gmail::wait_for_otp(gmail, issued_at, remaining, &tried).await {
                Ok(found) => found,
                Err(error) => {
                    self.auth_log(
                        Level::Info,
                        "otp.gmail",
                        format!("no OTP from Gmail: {}", error.code()),
                    );
                    return EmailOtpLogin {
                        result: otp_required(),
                        gmail_error: Some(error),
                    };
                }
            };
            match self.submit_security_otp(&found.code).await {
                Ok(()) => {
                    gmail::tidy_up(gmail, &found.message_id).await;
                    self.auth_log(Level::Info, "otp.gmail", "OTP read from Gmail and accepted");
                    return EmailOtpLogin {
                        result: Ok(()),
                        gmail_error: None,
                    };
                }
                // An older email's code: VTOP rejects it and the challenge
                // stays open, so look for a newer one.
                Err(VtopError::AuthenticationFailed(_)) if !remaining.is_zero() => {
                    tried.insert(found.message_id);
                }
                Err(error) => {
                    return EmailOtpLogin {
                        result: Err(error),
                        gmail_error: None,
                    };
                }
            }
        }
    }
}

impl VtopClient {
    /// Logs in, and if VTOP asks for the emailed security OTP, asks
    /// `next_code` for one (with when the OTP was issued, how long is left,
    /// and the codes VTOP already rejected) and submits it, until VTOP takes
    /// one or `wait` runs out. `Err(OTPRequired)` when no code came: the
    /// session is then waiting for [`VtopClient::submit_security_otp`].
    pub async fn login_with_otp_from<F, Fut>(
        &mut self,
        wait: Duration,
        mut next_code: F,
    ) -> VtopResult<()>
    where
        F: FnMut(u64, Duration, Vec<String>) -> Fut,
        Fut: Future<Output = Option<String>>,
    {
        let (message, issued_at) = match self.login().await {
            Err(VtopError::OTPRequired(message, issued_at)) => (message, issued_at),
            other => return other,
        };
        let deadline = Instant::now() + wait;
        let mut tried = Vec::new();
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(VtopError::OTPRequired(message, issued_at));
            }
            let Some(code) = next_code(issued_at, remaining, tried.clone()).await else {
                self.auth_log(Level::Info, "otp.forwarded", "no OTP arrived in time");
                return Err(VtopError::OTPRequired(message, issued_at));
            };
            match self.submit_security_otp(&code).await {
                Ok(()) => {
                    self.auth_log(Level::Info, "otp.forwarded", "forwarded OTP accepted");
                    return Ok(());
                }
                // An older mail's code: the challenge stays open.
                Err(VtopError::AuthenticationFailed(_)) => tried.push(code),
                Err(error) => return Err(error),
            }
        }
    }
}
