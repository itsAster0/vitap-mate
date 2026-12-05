//! How background sync stands ([`SyncHealth`]) and why it paused ([`PauseReason`]), with no
//! I/O: the settings store keeps them as `sync_paused` (a [`PauseReason`] id) and
//! `sync_otp_misses`.

use super::problem::ForwardingOffKind;

/// Why background sync is paused: [`PauseReason::text`] is shown ("Paused: …"),
/// [`PauseReason::id`] is saved.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum PauseReason {
    NotSetUp,
    GmailReconnect,
    GmailRefused { code: Option<String> },
    NoCode,
    CodeRefused,
    ForwardingOff { kind: Option<ForwardingOffKind> },
    PasswordRejected,
    OtpFailed,
}

const GMAIL_REFUSED: &str = "gmail_refused";
const FORWARDING_OFF: &str = "forwarding_off";

impl PauseReason {
    /// The refusal's code, trimmed; None when blank.
    fn clean(code: Option<&str>) -> Option<&str> {
        code.map(str::trim).filter(|code| !code.is_empty())
    }

    pub fn id(&self) -> String {
        match self {
            Self::NotSetUp => "not_set_up".into(),
            Self::GmailReconnect => "gmail_reconnect".into(),
            Self::GmailRefused { code } => match Self::clean(code.as_deref()) {
                Some(code) => format!("{GMAIL_REFUSED}:{code}"),
                None => GMAIL_REFUSED.into(),
            },
            Self::NoCode => "no_code".into(),
            Self::CodeRefused => "code_refused".into(),
            Self::ForwardingOff { kind } => match kind {
                None => FORWARDING_OFF.into(),
                Some(kind) => format!("{FORWARDING_OFF}:{}", kind_id(*kind)),
            },
            Self::PasswordRejected => "password_rejected".into(),
            Self::OtpFailed => "otp_failed".into(),
        }
    }

    pub fn text(&self) -> String {
        match self {
            Self::NotSetUp => "OTP auto-fill isn't set up".into(),
            Self::GmailReconnect => "Gmail needs reconnecting".into(),
            Self::GmailRefused { code } => match Self::clean(code.as_deref()) {
                Some(_) => {
                    "Gmail blocked access. Reconnect Gmail in Settings → Account & semester → OTP auto-fill."
                        .into()
                }
                None => "Gmail blocked access. Reconnect Gmail to resume.".into(),
            },
            Self::NoCode => "No code came in time".into(),
            Self::CodeRefused => "VTOP didn't take the code".into(),
            Self::ForwardingOff { kind } => match kind {
                None | Some(ForwardingOffKind::NotSetUp) => "Mail forwarding is off".into(),
                Some(ForwardingOffKind::NeedsSignIn) => {
                    "Sign in to VTOP to reconnect mail forwarding.".into()
                }
                Some(ForwardingOffKind::AddressDeleted) => {
                    "Your forwarding address was deleted. Set up mail forwarding again to resume."
                        .into()
                }
                Some(ForwardingOffKind::DeviceRemoved) => {
                    "This phone was removed from your account. Sign in again".into()
                }
            },
            Self::PasswordRejected => {
                "VTOP didn't accept your password. Update it in Your account.".into()
            }
            Self::OtpFailed => {
                "Couldn't auto-fill the OTP. Check your OTP auto-fill settings.".into()
            }
        }
    }

    /// Connecting Gmail again clears it.
    pub fn gmail(&self) -> bool {
        matches!(self, Self::GmailReconnect | Self::GmailRefused { .. })
    }

    /// Reads a saved id, or migrates the display text an older app saved.
    pub fn parse(saved: &str) -> Self {
        let simple = [
            Self::NotSetUp,
            Self::GmailReconnect,
            Self::NoCode,
            Self::CodeRefused,
            Self::PasswordRejected,
            Self::OtpFailed,
        ];
        if let Some(reason) = simple
            .into_iter()
            .find(|reason| reason.id() == saved || reason.text() == saved)
        {
            return reason;
        }
        if saved == "VTOP turned down your password" {
            return Self::PasswordRejected;
        }
        if saved == "The OTP couldn't be filled in" {
            return Self::OtpFailed;
        }
        if saved == GMAIL_REFUSED
            || saved == "Gmail refused the request"
            || saved.starts_with("Gmail blocked access.")
        {
            return Self::GmailRefused { code: None };
        }
        if let Some(code) = saved.strip_prefix(&format!("{GMAIL_REFUSED}:")) {
            return Self::GmailRefused {
                code: Some(code.into()),
            };
        }
        if saved == FORWARDING_OFF || saved == "Mail forwarding is off" {
            return Self::ForwardingOff { kind: None };
        }
        if let Some(kind) = saved.strip_prefix(&format!("{FORWARDING_OFF}:")) {
            return Self::ForwardingOff {
                kind: parse_kind(kind),
            };
        }
        // One-time migration for older apps that saved free-text failure messages.
        let lower = saved.to_lowercase();
        let kind = |kind| Self::ForwardingOff { kind: Some(kind) };
        if let Some(code) = saved.strip_prefix("Gmail refused:") {
            Self::GmailRefused {
                code: Some(code.trim().into()),
            }
        } else if saved.starts_with("Gmail refused") {
            Self::GmailRefused { code: None }
        } else if lower.contains("removed from your account") {
            kind(ForwardingOffKind::DeviceRemoved)
        } else if lower.contains("no longer exists") || lower.contains("was deleted") {
            kind(ForwardingOffKind::AddressDeleted)
        } else if lower.contains("reconnects once") || lower.contains("reconnect mail forwarding") {
            kind(ForwardingOffKind::NeedsSignIn)
        } else if lower.contains("forwarding") {
            kind(ForwardingOffKind::NotSetUp)
        } else {
            Self::OtpFailed
        }
    }
}

fn kind_id(kind: ForwardingOffKind) -> &'static str {
    match kind {
        ForwardingOffKind::NotSetUp => "not_set_up",
        ForwardingOffKind::NeedsSignIn => "needs_sign_in",
        ForwardingOffKind::AddressDeleted => "address_deleted",
        ForwardingOffKind::DeviceRemoved => "device_removed",
    }
}

fn parse_kind(raw: &str) -> Option<ForwardingOffKind> {
    [
        ForwardingOffKind::NotSetUp,
        ForwardingOffKind::NeedsSignIn,
        ForwardingOffKind::AddressDeleted,
        ForwardingOffKind::DeviceRemoved,
    ]
    .into_iter()
    .find(|kind| kind_id(*kind) == raw)
}

/// How background sync stands: `Active` counts the runs in a row whose OTP code never came;
/// `Paused` says why, until a run goes through (runs still try while paused).
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum SyncHealth {
    Active { otp_misses: u32 },
    Paused { reason: PauseReason },
}

/// Runs in a row whose code never came before sync pauses.
const MISSES_TO_PAUSE: u32 = 2;

impl SyncHealth {
    pub const OK: Self = Self::Active { otp_misses: 0 };

    /// After a run's OTP auto-fill: `why` is its failure, None when the code went through
    /// (which says nothing until the run ends). VTOP mails late at times, so one code that
    /// never came is only that run's luck; [`MISSES_TO_PAUSE`] in a row pause.
    pub fn after_otp(self, why: Option<PauseReason>) -> Self {
        let Some(reason) = why else { return self };
        if reason != PauseReason::NoCode {
            return Self::Paused { reason };
        }
        match self {
            Self::Active { otp_misses } if otp_misses + 1 < MISSES_TO_PAUSE => Self::Active {
                otp_misses: otp_misses + 1,
            },
            _ => Self::Paused {
                reason: PauseReason::NoCode,
            },
        }
    }

    /// Active again when paused for a reason `cleared` covers (the student fixed it).
    pub fn resumed_if(self, cleared: SyncResume) -> Self {
        match &self {
            Self::Paused { reason } if cleared.covers(reason) => Self::OK,
            _ => self,
        }
    }

    /// From the saved values: `paused` (None or empty when not), `misses` the count.
    pub fn parse(paused: Option<&str>, misses: i32) -> Self {
        match paused.filter(|paused| !paused.is_empty()) {
            Some(saved) => Self::Paused {
                reason: PauseReason::parse(saved),
            },
            None => Self::Active {
                otp_misses: u32::try_from(misses).unwrap_or(0),
            },
        }
    }

    /// The saved values, as [`SyncHealth::parse`] reads them.
    pub fn stored(&self) -> (Option<String>, i32) {
        match self {
            Self::Active { otp_misses } => (None, i32::try_from(*otp_misses).unwrap_or(i32::MAX)),
            Self::Paused { reason } => (Some(reason.id()), 0),
        }
    }
}

/// What the student fixed, for `Core::sync_health_resume_if`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum SyncResume {
    /// Connected Gmail again.
    Gmail,
    /// Saved a new password.
    PasswordRejected,
}

impl SyncResume {
    pub fn covers(self, reason: &PauseReason) -> bool {
        match self {
            Self::Gmail => reason.gmail(),
            Self::PasswordRejected => *reason == PauseReason::PasswordRejected,
        }
    }
}

impl Default for SyncHealth {
    fn default() -> Self {
        Self::OK
    }
}

#[cfg(test)]
mod tests;
