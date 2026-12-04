//! The consent and sharing types the prompts use: which cookie a server route asks for, what the
//! student answered, the stored consent and the decision a send was made under.

use std::collections::BTreeSet;
use std::fmt;

use serde::{Deserialize, Serialize};

use super::handover_board::HandoverAsk;

/// Why the VTOP session would leave the phone; each kind is remembered independently.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum CookieKind {
    /// The Server or UDP route fetching VTOP.
    Route,
    /// The server checking who the student is (Server page, Connected apps, forwarding).
    Account,
    /// A connected app asking for a live session.
    Handover,
}

impl CookieKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Route => "route",
            Self::Account => "account",
            Self::Handover => "handover",
        }
    }
}

/// On-disk format for `consent.json`: `{"remembered":["route","account","handover"]}`.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredConsent {
    #[serde(default)]
    pub remembered: BTreeSet<CookieKind>,
}

/// What leaves the phone when cookie consent is granted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum CookiePayload {
    /// Only the VTOP session cookie.
    Cookie,
    /// The VTOP session cookie and the saved password.
    CookieAndPassword,
}

/// The student's answer to a cookie dialog. Denials are never remembered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum CookieAnswer {
    Deny,
    Allow { remember: bool },
}

/// The phase of a connected app's approve sheet.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum HandoverSheetPhase {
    Asking,
    Sending,
    Sent,
    Failed { reason: String },
    Expired,
}

/// The consent prompt to show now, in the shell.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum ConsentAsk {
    #[default]
    None,
    Cookie {
        id: u64,
        flow: String,
        kind: CookieKind,
        payload: CookiePayload,
        action: String,
        server: String,
    },
    Regno {
        id: u64,
        flow: String,
    },
    Handover {
        id: u64,
        flow: String,
        ask: HandoverAsk,
        phase: HandoverSheetPhase,
    },
}

/// The student's answer to a [`ConsentAsk`], sent to `Core::consent_answer`.
/// Only the variants fitting the prompt's kind are accepted; any other is logged and treated as deny.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum ConsentAnswer {
    Send,
    Cancel,
    DontAskAgain,
    Share,
    NotNow,
    Approve,
    Deny,
}

/// Whether this install may share the signed-in student's registration number with our server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum RegnoSharing {
    /// Never asked (fresh sign-in): the first use asks.
    Unasked,
    Shared,
    /// "Not now", or turned off in Settings: a feature that needs it asks again.
    Declined,
}

/// What the registration-number sheet produced.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum RegnoAnswer {
    Share,
    NotNow,
    /// Closed without an answer (timed out, swiped away, app left): nothing changes.
    Dismissed,
}

/// When to show the registration-number sharing sheet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum RegnoAsk {
    /// After a sign-in or at open: only while never asked.
    FirstTime,
    /// A feature that needs it (a server route picked): also after a "Not now".
    ForFeature,
}

/// The log's spelling.
impl RegnoSharing {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Unasked => "unasked",
            Self::Shared => "shared",
            Self::Declined => "declined",
        }
    }
}

/// The log's spelling.
impl RegnoAnswer {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Share => "share",
            Self::NotNow => "not_now",
            Self::Dismissed => "dismissed",
        }
    }
}

/// Pure decision classification for cookie consent checks; matches stable log strings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConsentDecision {
    Sent(SentWhy),
    Denied(DeniedWhy),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SentWhy {
    /// Background run on the route the student ticked "don't ask again" for.
    RememberedUnattended,
    Remembered,
    /// A yes earlier in the same flow.
    Flow,
    Asked,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeniedWhy {
    NoGate,
    Unattended,
    /// A no earlier in the same flow.
    Flow,
    /// A quiet call with nothing remembered.
    Quiet,
    Asked,
    Error,
}

impl ConsentDecision {
    pub const fn is_sent(self) -> bool {
        matches!(self, Self::Sent(_))
    }

    /// Stable spelling used in structured logs.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Sent(SentWhy::RememberedUnattended) => "sent_remembered_unattended",
            Self::Sent(SentWhy::Remembered) => "sent_remembered",
            Self::Sent(SentWhy::Flow) => "sent_flow",
            Self::Sent(SentWhy::Asked) => "sent_asked",
            Self::Denied(DeniedWhy::NoGate) => "denied_no_gate",
            Self::Denied(DeniedWhy::Unattended) => "denied_unattended",
            Self::Denied(DeniedWhy::Flow) => "denied_flow",
            Self::Denied(DeniedWhy::Quiet) => "denied_quiet",
            Self::Denied(DeniedWhy::Asked) => "denied_asked",
            Self::Denied(DeniedWhy::Error) => "denied_error",
        }
    }
}

impl fmt::Display for ConsentDecision {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stored_consent_json_roundtrips_with_snake_case_kinds() {
        let wire = r#"{"remembered":["route","account","handover"]}"#;
        let parsed: StoredConsent = serde_json::from_str(wire).unwrap();
        assert_eq!(
            parsed.remembered,
            BTreeSet::from([CookieKind::Route, CookieKind::Account, CookieKind::Handover])
        );
        let reencoded = serde_json::to_string(&parsed).unwrap();
        assert_eq!(
            serde_json::from_str::<StoredConsent>(&reencoded).unwrap(),
            parsed
        );
    }

    #[test]
    fn stored_format_roundtrips() {
        let json = r#"{"remembered":["route","account","handover"]}"#;
        let stored: StoredConsent = serde_json::from_str(json).unwrap();
        assert_eq!(
            stored.remembered,
            BTreeSet::from([CookieKind::Route, CookieKind::Account, CookieKind::Handover])
        );
        assert_eq!(serde_json::to_string(&stored).unwrap(), json);
        assert_eq!(
            serde_json::from_str::<StoredConsent>(r#"{"remembered":[]}"#).unwrap(),
            StoredConsent::default()
        );
    }

    #[test]
    fn decisions_log_their_old_names_and_only_sent_sends() {
        use ConsentDecision::{Denied, Sent};
        let all = [
            (
                Sent(SentWhy::RememberedUnattended),
                "sent_remembered_unattended",
            ),
            (Sent(SentWhy::Remembered), "sent_remembered"),
            (Sent(SentWhy::Flow), "sent_flow"),
            (Sent(SentWhy::Asked), "sent_asked"),
            (Denied(DeniedWhy::NoGate), "denied_no_gate"),
            (Denied(DeniedWhy::Unattended), "denied_unattended"),
            (Denied(DeniedWhy::Flow), "denied_flow"),
            (Denied(DeniedWhy::Quiet), "denied_quiet"),
            (Denied(DeniedWhy::Asked), "denied_asked"),
            (Denied(DeniedWhy::Error), "denied_error"),
        ];
        for (decision, name) in all {
            assert_eq!(decision.to_string(), name);
            assert_eq!(decision.is_sent(), name.starts_with("sent"));
        }
    }
}
