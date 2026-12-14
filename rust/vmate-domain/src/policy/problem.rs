//! What went wrong, in words for the student: the one mapping from a [`CoreError`] to a
//! [`Problem`].

use vtop_proto::VtopError;

/// Why VTOP rejected an OTP submission.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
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
#[cfg_attr(feature = "ffi", boltffi::data)]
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

/// Why a call failed. The text field is `reason`, not `message`, so it never
/// clashes with Kotlin `Exception.message` across the FFI boundary.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::error)]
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
    /// Invite-only is active on the server and this student isn't on the allowlist.
    NotInvited {
        reason: String,
    },
    /// This phone has no forwarding address, or the server deleted it: an OTP wait on it ends.
    ForwardingOff {
        kind: ForwardingOffKind,
        reason: String,
    },
    /// Paused by a remote kill-switch (for example, VTOP changed a page layout on this build).
    /// Extra metadata (`notice_id`, `fix_build`, `update_url`) lives on `ShellView.client_config.paused_scopes`.
    FeaturePaused {
        scope: String,
        title: String,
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
            Self::PasswordLocked => formatter.write_str("Couldn't unlock your saved password."),
            Self::SemesterNeeded => formatter.write_str("No semester selected."),
            Self::ConsentDenied => {
                formatter.write_str("Not sent: your VTOP sign-in stays on this phone.")
            }
            Self::RegnoNotShared => {
                formatter.write_str("Not shared: your registration number stays on the phone.")
            }
            Self::VtopUnavailable { reason }
            | Self::OtpRequired { reason, .. }
            | Self::OtpRejected { reason, .. }
            | Self::NotInvited { reason }
            | Self::ForwardingOff { reason, .. }
            | Self::FeaturePaused { reason, .. }
            | Self::Other { reason } => formatter.write_str(reason),
        }
    }
}

impl std::error::Error for CoreError {}

/// Message used by `vtop-proto` (HTTP 504), `vtop-client` (socket timeout), and sync page
/// timeouts when VTOP does not answer in time.
pub const VTOP_TIMEOUT_REASON: &str = "VTOP took too long to answer";

impl CoreError {
    /// Whether classifying `error` needs a live internet reachability check (transport failure or
    /// timeout, as opposed to an explicit 502/503 outage response from VTOP).
    pub fn needs_connectivity_probe(error: &VtopError) -> bool {
        matches!(error, VtopError::NetworkError)
            || matches!(error, VtopError::VtopUnavailable(reason) if reason == VTOP_TIMEOUT_REASON)
    }

    /// Converts a [`VtopError`] using live internet reachability: when the device truly has live
    /// internet, a transport failure or timeout reaching VTOP is [`Self::VtopUnavailable`];
    /// otherwise it is [`Self::Offline`]. Explicit HTTP 502/503 outages stay
    /// [`Self::VtopUnavailable`] regardless.
    pub fn from_vtop(error: VtopError, internet_reachable: bool) -> Self {
        match error {
            VtopError::NetworkError if internet_reachable => Self::VtopUnavailable {
                reason: "VTOP can't be reached right now".into(),
            },
            VtopError::VtopUnavailable(ref reason)
                if !internet_reachable && reason == VTOP_TIMEOUT_REASON =>
            {
                Self::Offline
            }
            error => Self::from(error),
        }
    }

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
            Self::NotInvited { .. } => "NotInvited",
            Self::ForwardingOff { .. } => "ForwardingOff",
            Self::FeaturePaused { .. } => "FeaturePaused",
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

#[cfg(feature = "ffi")]
impl From<boltffi::UnexpectedFfiCallbackError> for CoreError {
    fn from(error: boltffi::UnexpectedFfiCallbackError) -> Self {
        Self::Other { reason: error.0 }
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
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum ProblemKind {
    Offline,
    VtopDown,
    SignInNeeded,
    OtpNeeded,
    OtpRejected,
    SemesterNeeded,
    ConsentDenied,
    InviteRequired,
    FeaturePaused,
    Unexpected,
}

/// `title` and `message` (says what to do), and the `flow` it happened in. `user_initiated`: the
/// student asked for the work (a pull, a button, a retry, a submit); false for automatic work
/// (auto refresh, the sweep), which toasts only with Show background errors
/// ([`Problem::toasts`]).
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct Problem {
    pub kind: ProblemKind,
    pub title: String,
    pub message: String,
    pub flow: String,
    pub retryable: bool,
    pub user_initiated: bool,
    /// For [`ProblemKind::FeaturePaused`], the exact kill-switch scope that fired.
    pub scope: Option<String>,
}

const VTOP_DOWN: &str = "This is on VTOP's side, not your connection. Try again in a few minutes.";

const UNEXPECTED: &str =
    "Something went wrong. Try again — if it keeps happening, open Details to report it.";

impl Problem {
    fn new(kind: ProblemKind, title: &str, message: impl Into<String>, flow: &str) -> Self {
        Self {
            kind,
            title: title.into(),
            message: message.into(),
            flow: flow.into(),
            retryable: true,
            user_initiated: true,
            scope: None,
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
                    if server { "Vitap Mate" } else { "VTOP" }
                ),
            ),
            // VTOP's reason ("Gateway timeout", "VTOP returned 502") is for the log, not the student.
            CoreError::VtopUnavailable { .. } => p(K::VtopDown, "VTOP isn't responding", VTOP_DOWN),
            CoreError::InvalidCredentials => p(
                K::SignInNeeded,
                "VTOP sign-in failed",
                "VTOP didn't accept your saved password. Update it in Settings → Your account.",
            )
            .not_retryable(),
            CoreError::NotSignedIn => p(
                K::SignInNeeded,
                "Sign in again",
                "You've been signed out of VTOP. Sign in again to continue.",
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
                "Pick the semester to show in Settings.",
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
                "Share your registration number with Vitap Mate to use this feature. Turn it on in Settings → Your account.",
            ),
            CoreError::NotInvited { reason } => p(
                K::InviteRequired,
                "Invite required",
                &or(
                    reason,
                    "Vitap Mate server features are currently invite-only. Your registration number isn't on the invite list yet.",
                ),
            )
            .not_retryable(),
            CoreError::FeaturePaused {
                scope,
                title,
                reason,
            } => {
                let mut problem = p(
                    K::FeaturePaused,
                    &or(title, "Temporarily paused"),
                    &or(
                        reason,
                        "This feature is temporarily paused. Please check back soon.",
                    ),
                )
                .not_retryable();
                let trimmed = scope.trim();
                if !trimmed.is_empty() {
                    problem.scope = Some(trimmed.to_owned());
                }
                problem
            }
            CoreError::Other { reason } if server => p(
                K::Unexpected,
                "Something went wrong",
                &or(reason, UNEXPECTED),
            ),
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
                "Couldn't finish loading",
                "Loading was interrupted. Pull to refresh and try again.",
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
#[cfg_attr(feature = "ffi", boltffi::export)]
pub fn problem_of(error: CoreError, flow: String, server: bool) -> Problem {
    Problem::of(&error, &flow, server)
}

/// [`Problem::toasts`] for Kotlin.
#[cfg_attr(feature = "ffi", boltffi::export)]
pub fn problem_toasts(problem: Problem, show_background_errors: bool) -> bool {
    problem.toasts(show_background_errors)
}

#[cfg(test)]
mod tests;
