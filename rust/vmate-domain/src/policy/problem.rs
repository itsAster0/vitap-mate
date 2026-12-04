//! What went wrong, in words for the student: the one mapping from a [`CoreError`] to a
//! [`Problem`] (texts from the Flutter app's `app_errors.dart` and `common_toast.dart`).

use vtop_proto::VtopError;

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
    /// No semester picked yet (or VTOP no longer lists the pick): the
    /// student picks one from `Core::fetch_semesters` first.
    SemesterNeeded,
    /// The student said no (or wasn't there to ask): the VTOP session stayed on the phone.
    ConsentDenied,
    /// The student hasn't let this install share their registration number with the server
    /// (`remote/regno.rs`): no server identity is taken.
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

impl From<VtopError> for CoreError {
    fn from(error: VtopError) -> Self {
        match error {
            VtopError::NetworkError => Self::Offline,
            VtopError::VtopUnavailable(reason) => Self::VtopUnavailable { reason },
            VtopError::InvalidCredentials => Self::InvalidCredentials,
            VtopError::OTPRequired(reason, issued_at) => Self::OtpRequired {
                reason,
                issued_at: Some(issued_at),
            },
            VtopError::OtpExpired(reason) => Self::OtpRejected {
                kind: OtpRejection::Expired,
                reason,
            },
            error => Self::Other {
                reason: error.to_string(),
            },
        }
    }
}

#[cfg(feature = "uniffi")]
impl From<uniffi::UnexpectedUniFFICallbackError> for CoreError {
    fn from(error: uniffi::UnexpectedUniFFICallbackError) -> Self {
        Self::Other {
            reason: error.reason,
        }
    }
}

impl From<std::io::Error> for CoreError {
    fn from(error: std::io::Error) -> Self {
        Self::Other {
            reason: error.to_string(),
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

const VTOP_DOWN: &str = "This is on VTOP's side, not your connection. Try again in a few minutes.";

const UNEXPECTED: &str =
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
            CoreError::VtopUnavailable { .. } => p(
                K::VtopDown,
                "VTOP isn't responding",
                VTOP_DOWN,
            ),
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
            CoreError::Other { .. } => p(K::Unexpected, "Something went wrong", UNEXPECTED),
            CoreError::ForwardingOff { .. } => p(K::Unexpected, "Something went wrong", UNEXPECTED),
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

/// [`Problem::of`] for Kotlin, which passes the `CoreException` it caught.
#[cfg_attr(feature = "uniffi", uniffi::export)]
pub fn problem_of(error: CoreError, flow: String, server: bool) -> Problem {
    Problem::of(&error, &flow, server)
}

/// [`Problem::toasts`] for Kotlin.
#[cfg_attr(feature = "uniffi", uniffi::export)]
pub fn problem_toasts(problem: Problem, show_background_errors: bool) -> bool {
    problem.toasts(show_background_errors)
}

#[cfg(test)]
mod tests;
