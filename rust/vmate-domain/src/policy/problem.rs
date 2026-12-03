//! What went wrong, in words for the student: the one mapping from a [`CoreError`] to a
//! [`Problem`].

/// Why VTOP rejected an OTP submission.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum OtpRejection {
    /// Wrong or unreadable code; the challenge stays open.
    Wrong,
    /// VTOP said this code has expired; ask for a new one.
    Expired,
    /// The sign-in ended; VTOP mailed a fresh code.
    SignInEnded,
}

/// Why a forwarding call found mail forwarding off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum ForwardingOffKind {
    /// No forwarding address is saved on this phone.
    NotSetUp,
    /// Kept from v2 or missing an identity: reconnects once signed in.
    NeedsSignIn,
    /// The address was deleted on the server.
    AddressDeleted,
    /// This phone was removed from the account on the server.
    DeviceRemoved,
}

/// Why a call failed. The text field is `reason`, not `message`: Kotlin
/// exceptions already have a `message` and UniFFI would declare it twice.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Error))]
pub enum CoreError {
    Offline,
    VtopUnavailable {
        reason: String,
    },
    InvalidCredentials,
    /// A re-login during a fetch wants the emailed OTP, mailed at `issued_at` (unix seconds;
    /// None when unknown).
    OtpRequired {
        reason: String,
        issued_at: Option<u64>,
    },
    /// `submit_otp` got a wrong or expired code, or the sign-in ended; VTOP's text.
    OtpRejected {
        kind: OtpRejection,
        reason: String,
    },
    NotSignedIn,
    /// Signed in, but the phone's Keystore didn't open the saved password just now; the next
    /// call tries again.
    PasswordLocked,
    /// No semester picked yet (or VTOP no longer lists the pick).
    SemesterNeeded,
    /// The student said no (or wasn't there to ask): the VTOP session stayed on the phone.
    ConsentDenied,
    /// The student hasn't let this install share their registration number with the server.
    RegnoNotShared,
    /// This phone has no forwarding address, or the server deleted it: an OTP wait on it ends.
    ForwardingOff {
        kind: ForwardingOffKind,
        reason: String,
    },
    Other {
        reason: String,
    },
}

impl std::fmt::Display for CoreError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Offline => formatter.write_str("offline"),
            Self::InvalidCredentials => formatter.write_str("invalid credentials"),
            Self::NotSignedIn => formatter.write_str("not signed in"),
            Self::PasswordLocked => formatter.write_str("the saved password didn't open"),
            Self::SemesterNeeded => formatter.write_str("no semester picked"),
            Self::ConsentDenied => {
                formatter.write_str("Not sent: your VTOP cookie stays on the phone.")
            }
            Self::RegnoNotShared => {
                formatter.write_str("Not shared: your registration number stays on the phone.")
            }
            Self::VtopUnavailable { reason }
            | Self::OtpRequired { reason, .. }
            | Self::OtpRejected { reason, .. }
            | Self::ForwardingOff { reason, .. }
            | Self::Other { reason } => formatter.write_str(reason),
        }
    }
}

impl std::error::Error for CoreError {}

impl CoreError {
    /// The variant's name, for logs.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Offline => "Offline",
            Self::VtopUnavailable { .. } => "VtopUnavailable",
            Self::InvalidCredentials => "InvalidCredentials",
            Self::OtpRequired { .. } => "OtpRequired",
            Self::OtpRejected { .. } => "OtpRejected",
            Self::NotSignedIn => "NotSignedIn",
            Self::PasswordLocked => "PasswordLocked",
            Self::SemesterNeeded => "SemesterNeeded",
            Self::ConsentDenied => "ConsentDenied",
            Self::RegnoNotShared => "RegnoNotShared",
            Self::ForwardingOff { .. } => "ForwardingOff",
            Self::Other { .. } => "Other",
        }
    }
}

/// How a [`Problem`] looks. `SemesterNeeded`: the app shows the picker instead of a toast.
/// `ConsentDenied`: the student said no to sending their VTOP cookie (or their registration
/// number); no toast, only the problem view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum ProblemKind {
    Offline,
    VtopDown,
    SignInNeeded,
    OtpNeeded,
    OtpRejected,
    SemesterNeeded,
    ConsentDenied,
    Unexpected,
}

/// `title` and `message` (says what to do), and the `flow` it happened in. `user_initiated`: the
/// student asked for the work (a pull, a button, a retry, a submit); false for automatic work
/// (auto refresh, the sweep), which toasts only with Show background errors
/// ([`Problem::toasts`]).
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct Problem {
    pub kind: ProblemKind,
    pub title: String,
    pub message: String,
    pub flow: String,
    pub retryable: bool,
    #[cfg_attr(feature = "uniffi", uniffi(default = true))]
    pub user_initiated: bool,
}

pub const VTOP_DOWN: &str =
    "This is on VTOP's side, not your connection. Try again in a few minutes.";

pub const UNEXPECTED: &str =
    "Something went wrong. Try again; if it keeps happening, open Details and share the log.";

impl Problem {
    fn new(kind: ProblemKind, title: &str, message: impl Into<String>, flow: &str) -> Self {
        Self {
            kind,
            title: title.into(),
            message: message.into(),
            flow: flow.into(),
            retryable: true,
            user_initiated: true,
        }
    }

    fn not_retryable(mut self) -> Self {
        self.retryable = false;
        self
    }

    /// `error` in flow `flow`. `server`: the call went to our server, not VTOP, so its failures
    /// don't blame VTOP.
    pub fn of(error: &CoreError, flow: &str, server: bool) -> Self {
        use ProblemKind as K;
        let p = |kind, title, message: &str| Self::new(kind, title, message, flow);
        let or = |text: &str, fallback: &str| {
            let text = text.trim();
            if text.is_empty() { fallback } else { text }.to_owned()
        };
        match error {
            CoreError::Offline => p(
                K::Offline,
                "No internet connection",
                &format!(
                    "Couldn't reach {}. Check your internet connection and try again.",
                    if server { "vitapmate" } else { "VTOP" }
                ),
            ),
            // VTOP's reason ("Gateway timeout", "VTOP returned 502") is for the log, not the student.
            CoreError::VtopUnavailable { .. } => {
                p(K::VtopDown, "VTOP isn't responding", VTOP_DOWN)
            }
            CoreError::InvalidCredentials => p(
                K::SignInNeeded,
                "VTOP sign-in failed",
                "VTOP didn't accept your saved password. Update it in Settings, under Your account.",
            )
            .not_retryable(),
            CoreError::NotSignedIn => p(
                K::SignInNeeded,
                "Sign in again",
                "You've been signed out of VTOP. Sign in again to carry on.",
            )
            .not_retryable(),
            CoreError::PasswordLocked => p(
                K::Unexpected,
                "Couldn't unlock your password",
                "Your phone didn't unlock the saved password just now. Try again in a moment.",
            ),
            CoreError::OtpRequired { .. } => p(
                K::OtpNeeded,
                "Verify your sign-in",
                "Enter the OTP VTOP sent to your registered email.",
            ),
            CoreError::OtpRejected { reason, .. } => p(
                K::OtpRejected,
                "OTP not accepted",
                &or(
                    reason,
                    "That OTP didn't work. Check the code, or ask for a new one, and try again.",
                ),
            ),
            CoreError::SemesterNeeded => p(
                K::SemesterNeeded,
                "Choose your semester",
                "Pick the semester to show in Settings → Account & semester.",
            )
            .not_retryable(),
            CoreError::ConsentDenied => p(
                K::ConsentDenied,
                "Not sent",
                "Your VTOP sign-in stays on this phone.",
            ),
            // A "Not now" on the registration number's sheet: as quiet as the session's no.
            CoreError::RegnoNotShared => p(
                K::ConsentDenied,
                "Not shared",
                "This needs your registration number shared with vitapmate. Share it from Settings → Account & semester → Your account.",
            ),
            CoreError::Other { reason } if server => {
                p(K::Unexpected, "Something went wrong", &or(reason, UNEXPECTED))
            }
            CoreError::Other { .. } | CoreError::ForwardingOff { .. } => {
                p(K::Unexpected, "Something went wrong", UNEXPECTED)
            }
        }
    }

    /// A page that stopped loading before it finished (cancelled, or dropped from the queue).
    pub fn not_loaded(flow: &str) -> Self {
        Self {
            user_initiated: false,
            ..Self::new(
                ProblemKind::Unexpected,
                "Not loaded",
                "This page stopped loading before it finished. Try again.",
                flow,
            )
        }
    }

    /// Whether this shows as a toast: never for an OTP, semester or consent prompt (they have
    /// their own UI), and automatic work's only with `show_background_errors`.
    pub fn toasts(&self, show_background_errors: bool) -> bool {
        !matches!(
            self.kind,
            ProblemKind::SemesterNeeded
                | ProblemKind::OtpNeeded
                | ProblemKind::OtpRejected
                | ProblemKind::ConsentDenied
        ) && (self.user_initiated || show_background_errors)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn other(reason: &str) -> CoreError {
        CoreError::Other {
            reason: reason.into(),
        }
    }

    fn down(reason: &str) -> CoreError {
        CoreError::VtopUnavailable {
            reason: reason.into(),
        }
    }

    fn rejected(reason: &str) -> CoreError {
        CoreError::OtpRejected {
            kind: OtpRejection::Wrong,
            reason: reason.into(),
        }
    }

    fn kind(error: CoreError) -> ProblemKind {
        Problem::of(&error, "f1", false).kind
    }

    #[test]
    fn every_core_error_has_a_kind() {
        use ProblemKind as K;
        assert_eq!(kind(CoreError::Offline), K::Offline);
        assert_eq!(kind(down("VTOP returned 502")), K::VtopDown);
        assert_eq!(kind(CoreError::InvalidCredentials), K::SignInNeeded);
        assert_eq!(kind(CoreError::NotSignedIn), K::SignInNeeded);
        let otp = CoreError::OtpRequired {
            reason: "otp sent".into(),
            issued_at: None,
        };
        assert_eq!(kind(otp), K::OtpNeeded);
        assert_eq!(kind(rejected("Invalid OTP")), K::OtpRejected);
        assert_eq!(kind(CoreError::SemesterNeeded), K::SemesterNeeded);
        assert_eq!(kind(other("parse error")), K::Unexpected);
        let off = CoreError::ForwardingOff {
            kind: ForwardingOffKind::NotSetUp,
            reason: "off".into(),
        };
        let off = Problem::of(&off, "f1", false);
        assert_eq!(off.kind, K::Unexpected);
        assert_eq!(off.title, "Something went wrong");
    }

    #[test]
    fn carries_the_flow_and_retryable() {
        let p = Problem::of(&CoreError::Offline, "abc123", false);
        assert_eq!(p.flow, "abc123");
        assert!(p.retryable);
        assert!(!Problem::of(&CoreError::InvalidCredentials, "x", false).retryable);
        assert!(!Problem::of(&CoreError::NotSignedIn, "x", false).retryable);
    }

    #[test]
    fn vtop_down_keeps_vtops_reason_out_of_the_message() {
        for reason in ["VTOP returned 502.", "  Gateway timeout...  ", "  "] {
            let p = Problem::of(&down(reason), "f", false);
            assert_eq!(
                (p.title.as_str(), p.message.as_str()),
                ("VTOP isn't responding", VTOP_DOWN)
            );
        }
    }

    #[test]
    fn otp_rejected_shows_vtop_text_or_a_default() {
        assert_eq!(
            Problem::of(&rejected(" Invalid OTP "), "f", false).message,
            "Invalid OTP"
        );
        assert!(
            Problem::of(&rejected(""), "f", false)
                .message
                .starts_with("That OTP didn't work")
        );
    }

    #[test]
    fn only_user_initiated_problems_toast_unless_background_errors_are_on() {
        let offline = Problem::of(&CoreError::Offline, "f", false);
        let otp = Problem::of(
            &CoreError::OtpRequired {
                reason: "otp sent".into(),
                issued_at: None,
            },
            "f",
            false,
        );
        let background = |p: &Problem| Problem {
            user_initiated: false,
            ..p.clone()
        };
        assert!(offline.toasts(false));
        assert!(!background(&offline).toasts(false));
        assert!(!otp.toasts(false));
        assert!(background(&offline).toasts(true));
        assert!(!background(&otp).toasts(true));
    }

    #[test]
    fn unexpected_never_shows_internals() {
        let p = Problem::of(&other("serde: missing field `x` at line 3"), "f", false);
        assert!(!p.message.contains("serde"));
    }

    #[test]
    fn server_failures_blame_the_server_and_keep_their_flow() {
        let offline = Problem::of(&CoreError::Offline, "s1", true);
        assert_eq!(offline.flow, "s1");
        assert!(offline.message.contains("vitapmate") && !offline.message.contains("VTOP"));
        assert_eq!(
            Problem::of(&other(" Proof rejected "), "s2", true).message,
            "Proof rejected"
        );
        assert!(
            Problem::of(&other(""), "s3", true)
                .message
                .starts_with("Something went wrong")
        );
    }

    #[test]
    fn server_other_shows_reason() {
        let server = Problem::of(&other("Rate limited"), "s", true);
        assert_eq!(
            (server.title.as_str(), server.message.as_str()),
            ("Something went wrong", "Rate limited")
        );
        let vtop = Problem::of(&other("Rate limited"), "s", false);
        assert_eq!(
            (vtop.title.as_str(), vtop.message.as_str()),
            ("Something went wrong", UNEXPECTED)
        );
    }

    #[test]
    fn not_loaded_is_quiet_and_retryable() {
        let p = Problem::not_loaded("f");
        assert_eq!(p.title, "Not loaded");
        assert!(p.retryable && !p.user_initiated);
        assert!(!p.toasts(false));
    }
}
