//! Pure, clock-injected unified prompt board for Cookie consent, Regno sharing, Handover approval,
//! and OTP verification prompts.
//!
//! All time is passed in by the caller as `now_ms: i64` (unix milliseconds). Zero async, zero I/O,
//! zero global statics.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::{Deserialize, Serialize};

use super::handover_board::{HandoverAsk, HandoverStatus};

/// Default wait before a Cookie / Regno / Handover prompt times out (matches `TunableKey::CookieAsk`).
pub const DEFAULT_COOKIE_WAIT_MS: i64 = 60_000;
/// How long an interactive cookie consent answer covers subsequent asks in the same flow.
pub const FLOW_GRANT_MS: i64 = 120_000;
/// How long an emailed VTOP OTP code stays valid before Resend unlocks.
pub const OTP_LIFETIME_SECS: u32 = 180;
/// How long a waiting call waits on an open OTP prompt before giving up with `OtpRequired`.
pub const OTP_WAIT_TIMEOUT_MS: i64 = 10 * 60 * 1_000;
/// Expected digit length of a VTOP security OTP code.
pub const OTP_CODE_LEN: usize = 6;

const DEFAULT_OTP_MESSAGE: &str = "VTOP sent a 6-digit code to your registered email.";
const EXPIRED_OTP_MESSAGE: &str = "The code expired. Ask for a new one to continue.";
const RESENT_OTP_MESSAGE: &str = "VTOP sent a new code to your registered email.";
const REDACTED: &str = "[REDACTED]";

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

/// Discriminant for [`Prompt`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum PromptKind {
    Cookie,
    Regno,
    Handover,
    Otp,
}

/// The single active interactive prompt surfaced in `ShellView::prompt`.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum Prompt {
    Cookie {
        id: u64,
        flow: String,
        kind: CookieKind,
        payload: CookiePayload,
        action: String,
        server: String,
        expires_at_ms: i64,
    },
    Regno {
        id: u64,
        flow: String,
        expires_at_ms: i64,
    },
    Handover {
        id: u64,
        flow: String,
        ask: HandoverAsk,
        phase: HandoverSheetPhase,
        expires_at_ms: i64,
    },
    Otp {
        id: u64,
        flow: String,
        message: String,
        issued_at: u64,
        remaining_secs: u32,
        submitting: bool,
        resending: bool,
        can_resend: bool,
        takes_code: bool,
        will_auto_resend: bool,
        error: Option<String>,
        round: u32,
    },
}

impl Prompt {
    pub const fn id(&self) -> u64 {
        match self {
            Self::Cookie { id, .. }
            | Self::Regno { id, .. }
            | Self::Handover { id, .. }
            | Self::Otp { id, .. } => *id,
        }
    }

    pub const fn kind(&self) -> PromptKind {
        match self {
            Self::Cookie { .. } => PromptKind::Cookie,
            Self::Regno { .. } => PromptKind::Regno,
            Self::Handover { .. } => PromptKind::Handover,
            Self::Otp { .. } => PromptKind::Otp,
        }
    }

    pub fn flow(&self) -> &str {
        match self {
            Self::Cookie { flow, .. }
            | Self::Regno { flow, .. }
            | Self::Handover { flow, .. }
            | Self::Otp { flow, .. } => flow,
        }
    }
}

/// The student's response to an active [`Prompt`].
#[derive(Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum PromptReply {
    Cookie { allow: bool, remember: bool },
    Regno { share: bool },
    Handover { approve: bool },
    OtpSubmit { code: String },
    OtpResend,
    OtpCancel,
}

impl fmt::Debug for PromptReply {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cookie { allow, remember } => f
                .debug_struct("Cookie")
                .field("allow", allow)
                .field("remember", remember)
                .finish(),
            Self::Regno { share } => f.debug_struct("Regno").field("share", share).finish(),
            Self::Handover { approve } => f
                .debug_struct("Handover")
                .field("approve", approve)
                .finish(),
            Self::OtpSubmit { .. } => f
                .debug_struct("OtpSubmit")
                .field("code", &REDACTED)
                .finish(),
            Self::OtpResend => f.write_str("OtpResend"),
            Self::OtpCancel => f.write_str("OtpCancel"),
        }
    }
}

/// Input for [`PromptBoard::ask_cookie`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AskCookie {
    pub flow: String,
    pub unattended: bool,
    pub kind: CookieKind,
    pub payload: CookiePayload,
    pub action: String,
    pub server: String,
    /// When `false` (quiet call), never prompts: only remembered or flow-granted consent passes.
    pub ask: bool,
}

/// Input for [`PromptBoard::ask_regno`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AskRegno {
    pub flow: String,
    pub unattended: bool,
    pub ask: RegnoAsk,
    pub current_sharing: RegnoSharing,
}

/// Input for [`PromptBoard::ask_handover`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AskHandover {
    pub flow: String,
    pub unattended: bool,
    pub ask: HandoverAsk,
}

/// Input for [`PromptBoard::open_otp`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenOtp {
    pub flow: String,
    pub unattended: bool,
    pub session_id: u64,
    pub message: String,
    pub issued_at: u64,
    pub autofill: bool,
}

/// How an OTP waiter's wait ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OtpWaitOutcome {
    Accepted,
    Cancelled,
    TimedOut,
    SessionClosed,
}

/// Ordered effects emitted by [`PromptBoard`] for the runtime driver to execute outside the lock.
#[derive(Clone, PartialEq, Eq)]
pub enum PromptEffect {
    /// The visible front prompt changed (or cleared to `None`).
    PromptChanged(Option<Prompt>),
    /// The remembered [`CookieKind`] set changed and must be persisted to `consent.json`.
    PersistRemembered(BTreeSet<CookieKind>),
    /// Resolve an awaiting cookie-consent waiter.
    ResolveCookie {
        waiter_id: u64,
        decision: ConsentDecision,
    },
    /// Resolve an awaiting regno-sharing waiter.
    ResolveRegno { waiter_id: u64, answer: RegnoAnswer },
    /// Resolve an awaiting handover-approval waiter.
    ResolveHandover { waiter_id: u64, approved: bool },
    /// Resolve an awaiting OTP waiter.
    ResolveOtp {
        waiter_id: u64,
        outcome: OtpWaitOutcome,
    },
    /// Submit `code` to VTOP for OTP prompt `id`.
    SubmitOtp { id: u64, code: String },
    /// Request a fresh OTP from VTOP for OTP prompt `id`.
    ResendOtp { id: u64 },
    /// Cancel the pending VTOP OTP challenge for OTP prompt `id`.
    CancelOtp { id: u64 },
    /// A hand-typed OTP was accepted while mail forwarding is the selected source.
    NoteTypedOtp { at_secs: u64 },
}

impl fmt::Debug for PromptEffect {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PromptChanged(prompt) => f.debug_tuple("PromptChanged").field(prompt).finish(),
            Self::PersistRemembered(set) => f.debug_tuple("PersistRemembered").field(set).finish(),
            Self::ResolveCookie {
                waiter_id,
                decision,
            } => f
                .debug_struct("ResolveCookie")
                .field("waiter_id", waiter_id)
                .field("decision", decision)
                .finish(),
            Self::ResolveRegno { waiter_id, answer } => f
                .debug_struct("ResolveRegno")
                .field("waiter_id", waiter_id)
                .field("answer", answer)
                .finish(),
            Self::ResolveHandover {
                waiter_id,
                approved,
            } => f
                .debug_struct("ResolveHandover")
                .field("waiter_id", waiter_id)
                .field("approved", approved)
                .finish(),
            Self::ResolveOtp { waiter_id, outcome } => f
                .debug_struct("ResolveOtp")
                .field("waiter_id", waiter_id)
                .field("outcome", outcome)
                .finish(),
            Self::SubmitOtp { id, .. } => f
                .debug_struct("SubmitOtp")
                .field("id", id)
                .field("code", &REDACTED)
                .finish(),
            Self::ResendOtp { id } => f.debug_struct("ResendOtp").field("id", id).finish(),
            Self::CancelOtp { id } => f.debug_struct("CancelOtp").field("id", id).finish(),
            Self::NoteTypedOtp { at_secs } => f
                .debug_struct("NoteTypedOtp")
                .field("at_secs", at_secs)
                .finish(),
        }
    }
}

/// Result of [`PromptBoard::ask_cookie`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CookieAskOutcome {
    Immediate(ConsentDecision),
    Wait {
        prompt_id: u64,
        waiter_id: u64,
        effects: Vec<PromptEffect>,
    },
}

/// Result of [`PromptBoard::ask_regno`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RegnoAskOutcome {
    /// Answered without prompting (already shared, skipped, unattended, or already declined in flow).
    Immediate(RegnoSharing),
    Wait {
        prompt_id: u64,
        waiter_id: u64,
        effects: Vec<PromptEffect>,
    },
}

/// Result of [`PromptBoard::ask_handover`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HandoverAskOutcome {
    Immediate(ConsentDecision),
    Wait {
        prompt_id: u64,
        waiter_id: u64,
        effects: Vec<PromptEffect>,
    },
}

/// Result of [`PromptBoard::open_otp`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OtpOpenOutcome {
    /// Unattended, off-screen, or no listener: never opens a prompt.
    Unattended,
    Wait {
        prompt_id: u64,
        waiter_id: u64,
        effects: Vec<PromptEffect>,
    },
}

struct CookieEntry {
    id: u64,
    flow: String,
    kind: CookieKind,
    payload: CookiePayload,
    action: String,
    server: String,
    expires_at_ms: i64,
    /// `(waiter_id, waiter_flow)` in arrival order; index 0 is the leader.
    waiters: Vec<(u64, String)>,
}

struct RegnoEntry {
    id: u64,
    flow: String,
    expires_at_ms: i64,
    waiters: Vec<(u64, String)>,
}

struct HandoverEntry {
    id: u64,
    flow: String,
    ask: HandoverAsk,
    phase: HandoverSheetPhase,
    expires_at_ms: i64,
    waiters: Vec<u64>,
}

struct OtpEntry {
    id: u64,
    session_id: u64,
    flow: String,
    message: String,
    issued_at: u64,
    code_expires_at_ms: i64,
    expired: bool,
    submitting_code: Option<String>,
    resending: bool,
    round: u32,
    autofill: bool,
    auto_resent: bool,
    rejected: BTreeSet<String>,
    autofilled: BTreeSet<String>,
    error: Option<String>,
    /// `(waiter_id, deadline_ms)`
    waiters: Vec<(u64, i64)>,
}

impl OtpEntry {
    fn remaining_secs(&self, now_ms: i64) -> u32 {
        if self.expired || self.resending {
            return 0;
        }
        let left_ms = self.code_expires_at_ms.saturating_sub(now_ms).max(0);
        // Ceiling to whole seconds so a brand-new 180_000 ms prompt displays 180 and drops to 0 at expiry.
        let secs = (left_ms + 999) / 1_000;
        u32::try_from(secs)
            .unwrap_or(OTP_LIFETIME_SECS)
            .min(OTP_LIFETIME_SECS)
    }

    fn will_auto_resend(&self) -> bool {
        self.autofill && !self.auto_resent
    }

    fn to_prompt(&self, now_ms: i64) -> Prompt {
        let remaining_secs = self.remaining_secs(now_ms);
        let submitting = self.submitting_code.is_some();
        let resending = self.resending;
        let is_expired = self.expired || (!resending && remaining_secs == 0);
        Prompt::Otp {
            id: self.id,
            flow: self.flow.clone(),
            message: self.message.clone(),
            issued_at: self.issued_at,
            remaining_secs,
            submitting,
            resending,
            can_resend: is_expired && !submitting && !resending,
            takes_code: !submitting && !resending,
            will_auto_resend: self.will_auto_resend(),
            error: self.error.clone(),
            round: self.round,
        }
    }
}

/// Pure, clock-injected unified prompt state machine.
pub struct PromptBoard {
    has_listener: bool,
    app_shown: bool,
    cookie_wait_ms: i64,
    remembered: BTreeSet<CookieKind>,
    /// `(flow, kind) -> (answered_at_ms, allowed)`
    flow_grants: BTreeMap<(String, CookieKind), (i64, bool)>,
    /// Flows where the student already said Not Now / Dismissed to regno sharing.
    regno_declined_flows: BTreeSet<String>,
    next_id: u64,
    next_waiter: u64,
    cookies: Vec<CookieEntry>,
    regno: Option<RegnoEntry>,
    handover: Option<HandoverEntry>,
    otp: Option<OtpEntry>,
    last_shown: Option<Prompt>,
}

impl Default for PromptBoard {
    fn default() -> Self {
        Self::new()
    }
}

impl PromptBoard {
    pub fn new() -> Self {
        Self {
            has_listener: false,
            app_shown: false,
            cookie_wait_ms: DEFAULT_COOKIE_WAIT_MS,
            remembered: BTreeSet::new(),
            flow_grants: BTreeMap::new(),
            regno_declined_flows: BTreeSet::new(),
            next_id: 0,
            next_waiter: 0,
            cookies: Vec::new(),
            regno: None,
            handover: None,
            otp: None,
            last_shown: None,
        }
    }

    pub fn set_has_listener(&mut self, has_listener: bool) {
        self.has_listener = has_listener;
    }

    pub fn set_cookie_wait_ms(&mut self, wait_ms: i64) {
        self.cookie_wait_ms = wait_ms.max(1_000);
    }

    pub fn load_remembered(&mut self, remembered: BTreeSet<CookieKind>) {
        self.remembered = remembered;
    }

    pub fn remembered(&self) -> Vec<CookieKind> {
        self.remembered.iter().copied().collect()
    }

    pub fn remember(&mut self, kind: CookieKind) -> Vec<PromptEffect> {
        if self.remembered.insert(kind) {
            vec![PromptEffect::PersistRemembered(self.remembered.clone())]
        } else {
            Vec::new()
        }
    }

    pub fn forget(&mut self, kind: CookieKind) -> Vec<PromptEffect> {
        let changed = self.remembered.remove(&kind);
        self.flow_grants.retain(|(_, k), _| *k != kind);
        if changed {
            vec![PromptEffect::PersistRemembered(self.remembered.clone())]
        } else {
            Vec::new()
        }
    }

    pub fn reset_remembered(&mut self) -> Vec<PromptEffect> {
        let changed = !self.remembered.is_empty();
        self.remembered.clear();
        self.flow_grants.clear();
        self.regno_declined_flows.clear();
        if changed {
            vec![PromptEffect::PersistRemembered(self.remembered.clone())]
        } else {
            Vec::new()
        }
    }

    pub fn is_app_shown(&self) -> bool {
        self.app_shown
    }

    /// Monotonic mark for judging whether an OTP prompt opened during a fetch (`None` while open).
    pub fn otp_mark(&self) -> Option<u64> {
        self.otp.is_none().then_some(self.next_id)
    }

    /// Whether an OTP prompt was open at `mark` or opened since.
    pub fn otp_opened_since(&self, mark: Option<u64>) -> bool {
        mark.is_none_or(|m| self.otp.is_some() || self.next_id != m)
    }

    /// The highest-priority active prompt at `now_ms`, if any.
    ///
    /// Priority: `Otp` > `Handover(Asking)` > `Cookie` (FIFO) > `Regno` > `Handover(status)`.
    pub fn current(&self, now_ms: i64) -> Option<Prompt> {
        if let Some(otp) = &self.otp {
            return Some(otp.to_prompt(now_ms));
        }
        if let Some(handover) = &self.handover
            && handover.phase == HandoverSheetPhase::Asking
        {
            return Some(Self::handover_prompt(handover));
        }
        if let Some(cookie) = self.cookies.first() {
            return Some(Prompt::Cookie {
                id: cookie.id,
                flow: cookie.flow.clone(),
                kind: cookie.kind,
                payload: cookie.payload,
                action: cookie.action.clone(),
                server: cookie.server.clone(),
                expires_at_ms: cookie.expires_at_ms,
            });
        }
        if let Some(regno) = &self.regno {
            return Some(Prompt::Regno {
                id: regno.id,
                flow: regno.flow.clone(),
                expires_at_ms: regno.expires_at_ms,
            });
        }
        self.handover.as_ref().map(Self::handover_prompt)
    }

    /// Soonest timestamp (`unix ms`) when a timeout or OTP expiry will fire, for timer scheduling.
    pub fn next_deadline_ms(&self) -> Option<i64> {
        let mut soonest: Option<i64> = None;
        let mut consider = |t: i64| {
            soonest = Some(soonest.map_or(t, |cur| cur.min(t)));
        };
        for c in &self.cookies {
            consider(c.expires_at_ms);
        }
        if let Some(r) = &self.regno {
            consider(r.expires_at_ms);
        }
        if let Some(h) = &self.handover
            && h.phase == HandoverSheetPhase::Asking
        {
            consider(h.expires_at_ms);
        }
        if let Some(otp) = &self.otp {
            if !otp.expired && !otp.resending {
                consider(otp.code_expires_at_ms);
            }
            for &(_, deadline) in &otp.waiters {
                consider(deadline);
            }
        }
        soonest
    }

    /// Foreground/background transition.
    ///
    /// Leaving the screen (`shown == false`) cancels active Cookie, Regno, and asking Handover
    /// prompts fail-closed, while keeping an active OTP prompt open (so the student can switch to
    /// their mail app to read the code) and keeping any sending/finished Handover sheet visible.
    pub fn app_shown(&mut self, shown: bool, now_ms: i64) -> Vec<PromptEffect> {
        let was_shown = self.app_shown;
        self.app_shown = shown;
        let mut effects = Vec::new();
        if was_shown && !shown {
            for cookie in self.cookies.drain(..) {
                for (waiter_id, _) in cookie.waiters {
                    effects.push(PromptEffect::ResolveCookie {
                        waiter_id,
                        decision: ConsentDecision::Denied(DeniedWhy::Asked),
                    });
                }
            }
            if let Some(regno) = self.regno.take() {
                for (waiter_id, _) in regno.waiters {
                    effects.push(PromptEffect::ResolveRegno {
                        waiter_id,
                        answer: RegnoAnswer::Dismissed,
                    });
                }
            }
            if self
                .handover
                .as_ref()
                .is_some_and(|h| h.phase == HandoverSheetPhase::Asking)
                && let Some(handover) = self.handover.take()
            {
                for waiter_id in handover.waiters {
                    effects.push(PromptEffect::ResolveHandover {
                        waiter_id,
                        approved: false,
                    });
                }
            }
        }
        self.push_if_changed(now_ms, &mut effects);
        effects
    }

    /// Evaluates cookie consent for `req` at `now_ms`.
    ///
    /// Identical `(kind, payload, server)` asks coalesce onto the existing queued prompt.
    pub fn ask_cookie(&mut self, req: AskCookie, now_ms: i64) -> CookieAskOutcome {
        self.prune_flow_grants(now_ms);
        if req.flow.is_empty() || !self.has_listener {
            return CookieAskOutcome::Immediate(ConsentDecision::Denied(DeniedWhy::NoGate));
        }
        let attended = !req.unattended && self.app_shown;
        if !attended {
            return CookieAskOutcome::Immediate(
                if req.kind == CookieKind::Route && self.remembered.contains(&CookieKind::Route) {
                    ConsentDecision::Sent(SentWhy::RememberedUnattended)
                } else {
                    ConsentDecision::Denied(DeniedWhy::Unattended)
                },
            );
        }
        if self.remembered.contains(&req.kind) {
            return CookieAskOutcome::Immediate(ConsentDecision::Sent(SentWhy::Remembered));
        }
        let key = (req.flow.clone(), req.kind);
        if let Some(&(_, allowed)) = self.flow_grants.get(&key) {
            return CookieAskOutcome::Immediate(if allowed {
                ConsentDecision::Sent(SentWhy::Flow)
            } else {
                ConsentDecision::Denied(DeniedWhy::Flow)
            });
        }
        if !req.ask {
            return CookieAskOutcome::Immediate(ConsentDecision::Denied(DeniedWhy::Quiet));
        }

        let waiter_id = self.alloc_waiter();
        let prompt_id = if let Some(existing) = self
            .cookies
            .iter_mut()
            .find(|c| c.kind == req.kind && c.payload == req.payload && c.server == req.server)
        {
            existing.waiters.push((waiter_id, req.flow));
            existing.id
        } else {
            let id = self.alloc_id();
            self.cookies.push(CookieEntry {
                id,
                flow: req.flow.clone(),
                kind: req.kind,
                payload: req.payload,
                action: req.action,
                server: req.server,
                expires_at_ms: now_ms.saturating_add(self.cookie_wait_ms),
                waiters: vec![(waiter_id, req.flow)],
            });
            id
        };

        let mut effects = Vec::new();
        self.push_if_changed(now_ms, &mut effects);
        CookieAskOutcome::Wait {
            prompt_id,
            waiter_id,
            effects,
        }
    }

    /// Evaluates registration-number sharing for `req` at `now_ms`.
    ///
    /// Fail-closed: `unattended = true`, off-screen, or no listener never prompts.
    pub fn ask_regno(&mut self, req: AskRegno, now_ms: i64) -> RegnoAskOutcome {
        let should_ask = match (req.current_sharing, req.ask) {
            (RegnoSharing::Shared, _) => false,
            (RegnoSharing::Unasked, _) => true,
            (RegnoSharing::Declined, RegnoAsk::ForFeature) => true,
            (RegnoSharing::Declined, RegnoAsk::FirstTime) => false,
        };
        if !should_ask {
            return RegnoAskOutcome::Immediate(req.current_sharing);
        }
        if req.unattended
            || !self.app_shown
            || !self.has_listener
            || req.flow.is_empty()
            || self.regno_declined_flows.contains(&req.flow)
        {
            return RegnoAskOutcome::Immediate(req.current_sharing);
        }

        let waiter_id = self.alloc_waiter();
        let prompt_id = if let Some(existing) = self.regno.as_mut() {
            existing.waiters.push((waiter_id, req.flow));
            existing.id
        } else {
            let id = self.alloc_id();
            self.regno = Some(RegnoEntry {
                id,
                flow: req.flow.clone(),
                expires_at_ms: now_ms.saturating_add(self.cookie_wait_ms),
                waiters: vec![(waiter_id, req.flow)],
            });
            id
        };

        let mut effects = Vec::new();
        self.push_if_changed(now_ms, &mut effects);
        RegnoAskOutcome::Wait {
            prompt_id,
            waiter_id,
            effects,
        }
    }

    /// Evaluates a connected-app session handover ask at `now_ms`.
    ///
    /// Fail-closed: `unattended = true`, off-screen, or no listener never prompts and never uses
    /// remembered handover consent.
    pub fn ask_handover(&mut self, req: AskHandover, now_ms: i64) -> HandoverAskOutcome {
        if req.flow.is_empty() || !self.has_listener {
            return HandoverAskOutcome::Immediate(ConsentDecision::Denied(DeniedWhy::NoGate));
        }
        if req.unattended || !self.app_shown {
            return HandoverAskOutcome::Immediate(ConsentDecision::Denied(DeniedWhy::Unattended));
        }
        if self.remembered.contains(&CookieKind::Handover) {
            return HandoverAskOutcome::Immediate(ConsentDecision::Sent(SentWhy::Remembered));
        }
        let wait_deadline = now_ms.saturating_add(self.cookie_wait_ms);
        let expires_at_ms = req
            .ask
            .expires_at
            .map_or(wait_deadline, |exp| wait_deadline.min(exp));
        if expires_at_ms <= now_ms {
            return HandoverAskOutcome::Immediate(ConsentDecision::Denied(DeniedWhy::Asked));
        }

        let waiter_id = self.alloc_waiter();
        let mut effects = Vec::new();
        let prompt_id = if let Some(existing) = self.handover.as_mut()
            && existing.phase == HandoverSheetPhase::Asking
            && existing.ask.request_id == req.ask.request_id
        {
            existing.waiters.push(waiter_id);
            existing.id
        } else {
            if let Some(old) = self.handover.take() {
                for old_waiter in old.waiters {
                    effects.push(PromptEffect::ResolveHandover {
                        waiter_id: old_waiter,
                        approved: false,
                    });
                }
            }
            let id = self.alloc_id();
            self.handover = Some(HandoverEntry {
                id,
                flow: req.flow,
                ask: req.ask,
                phase: HandoverSheetPhase::Asking,
                expires_at_ms,
                waiters: vec![waiter_id],
            });
            id
        };

        self.push_if_changed(now_ms, &mut effects);
        HandoverAskOutcome::Wait {
            prompt_id,
            waiter_id,
            effects,
        }
    }

    /// Updates an approved handover sheet's progress (`Sending` / `Sent` / `Failed`).
    pub fn update_handover_status(
        &mut self,
        request_id: &str,
        status: &HandoverStatus,
        now_ms: i64,
    ) -> Vec<PromptEffect> {
        let mut effects = Vec::new();
        if let Some(handover) = self.handover.as_mut()
            && handover.phase != HandoverSheetPhase::Asking
            && handover.ask.request_id == request_id
        {
            handover.phase = match status {
                HandoverStatus::Fetching { .. } => HandoverSheetPhase::Sending,
                HandoverStatus::Sent => HandoverSheetPhase::Sent,
                HandoverStatus::Failed { reason } => HandoverSheetPhase::Failed {
                    reason: reason.clone(),
                },
            };
        }
        self.push_if_changed(now_ms, &mut effects);
        effects
    }

    /// Opens (or attaches a waiter to) the unified OTP prompt at `now_ms`.
    ///
    /// Fail-closed: `unattended = true`, no listener, or empty flow never prompts. If the app is
    /// off-screen, a brand-new OTP prompt does not open, whereas an already-open prompt for the
    /// same session stays open and accepts reissued challenges.
    pub fn open_otp(&mut self, req: OpenOtp, now_ms: i64) -> OtpOpenOutcome {
        if req.unattended || req.flow.is_empty() || !self.has_listener {
            return OtpOpenOutcome::Unattended;
        }
        let already_open_for_session = self
            .otp
            .as_ref()
            .is_some_and(|otp| otp.session_id == req.session_id);
        if !self.app_shown && !already_open_for_session {
            return OtpOpenOutcome::Unattended;
        }

        let waiter_id = self.alloc_waiter();
        let deadline_ms = now_ms.saturating_add(OTP_WAIT_TIMEOUT_MS);
        let mut effects = Vec::new();
        let prompt_id = match self.otp.as_mut() {
            Some(existing) if existing.session_id == req.session_id => {
                let msg = req.message.trim();
                if !msg.is_empty() {
                    existing.message = msg.to_owned();
                }
                if req.issued_at != existing.issued_at {
                    existing.issued_at = req.issued_at;
                }
                existing.autofill = req.autofill;
                existing.waiters.push((waiter_id, deadline_ms));
                existing.id
            }
            _ => {
                if let Some(old) = self.otp.take() {
                    for (old_waiter, _) in old.waiters {
                        effects.push(PromptEffect::ResolveOtp {
                            waiter_id: old_waiter,
                            outcome: OtpWaitOutcome::SessionClosed,
                        });
                    }
                }
                let id = self.alloc_id();
                let trimmed = req.message.trim();
                let message = if trimmed.is_empty() {
                    DEFAULT_OTP_MESSAGE.to_owned()
                } else {
                    trimmed.to_owned()
                };
                self.otp = Some(OtpEntry {
                    id,
                    session_id: req.session_id,
                    flow: req.flow,
                    message,
                    issued_at: req.issued_at,
                    code_expires_at_ms: now_ms.saturating_add(i64::from(OTP_LIFETIME_SECS) * 1_000),
                    expired: false,
                    submitting_code: None,
                    resending: false,
                    round: 0,
                    autofill: req.autofill,
                    auto_resent: false,
                    rejected: BTreeSet::new(),
                    autofilled: BTreeSet::new(),
                    error: None,
                    waiters: vec![(waiter_id, deadline_ms)],
                });
                id
            }
        };

        self.push_if_changed(now_ms, &mut effects);
        OtpOpenOutcome::Wait {
            prompt_id,
            waiter_id,
            effects,
        }
    }

    /// Delivers the student's [`PromptReply`] for prompt `id` at `now_ms`.
    pub fn reply(&mut self, id: u64, reply: PromptReply, now_ms: i64) -> Vec<PromptEffect> {
        let mut effects = Vec::new();
        if let Some(pos) = self.cookies.iter().position(|c| c.id == id) {
            let entry = self.cookies.remove(pos);
            let (allow, remember) = match reply {
                PromptReply::Cookie { allow, remember } => (allow, allow && remember),
                _ => (false, false),
            };
            self.finish_cookie(entry, allow, remember, now_ms, &mut effects);
        } else if self.regno.as_ref().is_some_and(|r| r.id == id) {
            if let Some(entry) = self.regno.take() {
                let answer = match reply {
                    PromptReply::Regno { share: true } => RegnoAnswer::Share,
                    PromptReply::Regno { share: false } => RegnoAnswer::NotNow,
                    _ => RegnoAnswer::Dismissed,
                };
                self.finish_regno(entry, answer, &mut effects);
            }
        } else if self.handover.as_ref().is_some_and(|h| h.id == id) {
            let asking = self
                .handover
                .as_ref()
                .is_some_and(|h| h.phase == HandoverSheetPhase::Asking);
            if asking {
                let approve = matches!(reply, PromptReply::Handover { approve: true });
                if approve {
                    if let Some(entry) = self.handover.as_mut() {
                        entry.phase = HandoverSheetPhase::Sending;
                        for waiter_id in entry.waiters.drain(..) {
                            effects.push(PromptEffect::ResolveHandover {
                                waiter_id,
                                approved: true,
                            });
                        }
                    }
                } else if let Some(entry) = self.handover.take() {
                    for waiter_id in entry.waiters {
                        effects.push(PromptEffect::ResolveHandover {
                            waiter_id,
                            approved: false,
                        });
                    }
                }
            } else if matches!(reply, PromptReply::Handover { approve: false }) {
                self.handover = None;
            }
        } else if self.otp.as_ref().is_some_and(|o| o.id == id) {
            match reply {
                PromptReply::OtpSubmit { code } => {
                    let trimmed = code.trim().to_owned();
                    if let Some(otp) = self.otp.as_mut()
                        && otp.submitting_code.is_none()
                        && !otp.resending
                        && trimmed.len() == OTP_CODE_LEN
                    {
                        otp.submitting_code = Some(trimmed.clone());
                        otp.error = None;
                        effects.push(PromptEffect::SubmitOtp { id, code: trimmed });
                    }
                }
                PromptReply::OtpResend => {
                    if let Some(otp) = self.otp.as_mut()
                        && otp.submitting_code.is_none()
                        && !otp.resending
                        && (otp.expired || otp.remaining_secs(now_ms) == 0)
                    {
                        otp.expired = true;
                        otp.resending = true;
                        otp.error = None;
                        effects.push(PromptEffect::ResendOtp { id });
                    }
                }
                PromptReply::OtpCancel => {
                    if let Some(otp) = self.otp.take() {
                        effects.push(PromptEffect::CancelOtp { id });
                        for (waiter_id, _) in otp.waiters {
                            effects.push(PromptEffect::ResolveOtp {
                                waiter_id,
                                outcome: OtpWaitOutcome::Cancelled,
                            });
                        }
                    }
                }
                _ => {}
            }
        }

        self.push_if_changed(now_ms, &mut effects);
        effects
    }

    /// Dismisses prompt `id` (swipe-away or close button): fail-closed for asks, closes finished
    /// handover sheets, cancels OTP.
    pub fn dismiss(&mut self, id: u64, now_ms: i64) -> Vec<PromptEffect> {
        let mut effects = Vec::new();
        if let Some(pos) = self.cookies.iter().position(|c| c.id == id) {
            let entry = self.cookies.remove(pos);
            self.finish_cookie(entry, false, false, now_ms, &mut effects);
        } else if self.regno.as_ref().is_some_and(|r| r.id == id) {
            if let Some(entry) = self.regno.take() {
                self.finish_regno(entry, RegnoAnswer::Dismissed, &mut effects);
            }
        } else if self.handover.as_ref().is_some_and(|h| h.id == id) {
            if let Some(entry) = self.handover.take() {
                for waiter_id in entry.waiters {
                    effects.push(PromptEffect::ResolveHandover {
                        waiter_id,
                        approved: false,
                    });
                }
            }
        } else if self.otp.as_ref().is_some_and(|o| o.id == id) {
            return self.reply(id, PromptReply::OtpCancel, now_ms);
        }
        self.push_if_changed(now_ms, &mut effects);
        effects
    }

    /// Removes a dropped waiter; closes a cookie/regno/asking-handover prompt if it was the last waiter.
    pub fn cancel_waiter(&mut self, waiter_id: u64, now_ms: i64) -> Vec<PromptEffect> {
        let mut effects = Vec::new();
        self.cookies.retain_mut(|c| {
            c.waiters.retain(|(wid, _)| *wid != waiter_id);
            !c.waiters.is_empty()
        });
        if let Some(r) = self.regno.as_mut() {
            r.waiters.retain(|(wid, _)| *wid != waiter_id);
            if r.waiters.is_empty() {
                self.regno = None;
            }
        }
        if let Some(h) = self.handover.as_mut()
            && h.phase == HandoverSheetPhase::Asking
        {
            h.waiters.retain(|wid| *wid != waiter_id);
            if h.waiters.is_empty() {
                self.handover = None;
            }
        }
        if let Some(otp) = self.otp.as_mut() {
            otp.waiters.retain(|(wid, _)| *wid != waiter_id);
        }
        self.push_if_changed(now_ms, &mut effects);
        effects
    }

    /// Advances timeouts and OTP countdowns to `now_ms`.
    pub fn tick(&mut self, now_ms: i64) -> Vec<PromptEffect> {
        self.prune_flow_grants(now_ms);
        let mut effects = Vec::new();

        // Expire cookie prompts whose deadline passed.
        let mut i = 0;
        while i < self.cookies.len() {
            if self
                .cookies
                .get(i)
                .is_some_and(|c| now_ms >= c.expires_at_ms)
            {
                let entry = self.cookies.remove(i);
                self.finish_cookie(entry, false, false, now_ms, &mut effects);
            } else {
                i += 1;
            }
        }

        // Expire regno prompt.
        if self
            .regno
            .as_ref()
            .is_some_and(|r| now_ms >= r.expires_at_ms)
            && let Some(entry) = self.regno.take()
        {
            self.finish_regno(entry, RegnoAnswer::Dismissed, &mut effects);
        }

        // Expire asking handover prompt (transitions sheet to Expired phase).
        if let Some(handover) = self.handover.as_mut()
            && handover.phase == HandoverSheetPhase::Asking
            && now_ms >= handover.expires_at_ms
        {
            handover.phase = HandoverSheetPhase::Expired;
            for waiter_id in handover.waiters.drain(..) {
                effects.push(PromptEffect::ResolveHandover {
                    waiter_id,
                    approved: false,
                });
            }
        }

        // Advance OTP countdown & per-waiter timeouts.
        if let Some(otp) = self.otp.as_mut() {
            let mut kept = Vec::with_capacity(otp.waiters.len());
            for (waiter_id, deadline_ms) in otp.waiters.drain(..) {
                if now_ms >= deadline_ms {
                    effects.push(PromptEffect::ResolveOtp {
                        waiter_id,
                        outcome: OtpWaitOutcome::TimedOut,
                    });
                } else {
                    kept.push((waiter_id, deadline_ms));
                }
            }
            otp.waiters = kept;

            if !otp.expired && !otp.resending && now_ms >= otp.code_expires_at_ms {
                otp.expired = true;
                otp.message = EXPIRED_OTP_MESSAGE.to_owned();
                if otp.submitting_code.is_none() {
                    otp.error = Some("This code has expired.".to_owned());
                    if otp.will_auto_resend() {
                        otp.auto_resent = true;
                        otp.resending = true;
                        effects.push(PromptEffect::ResendOtp { id: otp.id });
                    }
                }
            }
        }

        self.push_if_changed(now_ms, &mut effects);
        effects
    }

    /// Called by the runtime once VTOP accepts the submitted OTP for prompt `id`.
    pub fn on_otp_accepted(
        &mut self,
        id: u64,
        gmail_picked: bool,
        now_ms: i64,
    ) -> Vec<PromptEffect> {
        let mut effects = Vec::new();
        if self.otp.as_ref().is_some_and(|o| o.id == id)
            && let Some(otp) = self.otp.take()
        {
            if let Some(code) = otp.submitting_code
                && !gmail_picked
                && !otp.autofilled.contains(&code)
            {
                effects.push(PromptEffect::NoteTypedOtp {
                    at_secs: otp.issued_at,
                });
            }
            for (waiter_id, _) in otp.waiters {
                effects.push(PromptEffect::ResolveOtp {
                    waiter_id,
                    outcome: OtpWaitOutcome::Accepted,
                });
            }
        }
        self.push_if_changed(now_ms, &mut effects);
        effects
    }

    /// Called by the runtime when VTOP rejects the submitted OTP code.
    pub fn on_otp_rejected(
        &mut self,
        id: u64,
        reason: &str,
        expired: bool,
        now_ms: i64,
    ) -> Vec<PromptEffect> {
        let mut effects = Vec::new();
        if let Some(otp) = self.otp.as_mut()
            && otp.id == id
        {
            if let Some(code) = otp.submitting_code.take() {
                otp.rejected.insert(code);
            }
            let trimmed = reason.trim();
            otp.error = Some(if trimmed.is_empty() {
                "VTOP didn't accept this code.".to_owned()
            } else {
                trimmed.to_owned()
            });
            if expired || otp.remaining_secs(now_ms) == 0 {
                otp.expired = true;
                otp.message = EXPIRED_OTP_MESSAGE.to_owned();
                if otp.will_auto_resend() {
                    otp.auto_resent = true;
                    otp.resending = true;
                    effects.push(PromptEffect::ResendOtp { id });
                }
            }
        }
        self.push_if_changed(now_ms, &mut effects);
        effects
    }

    /// Called by the runtime when submitting the OTP failed due to offline / VTOP unavailable.
    pub fn on_otp_unreachable(&mut self, id: u64, message: &str, now_ms: i64) -> Vec<PromptEffect> {
        let mut effects = Vec::new();
        if let Some(otp) = self.otp.as_mut()
            && otp.id == id
        {
            otp.submitting_code = None;
            otp.error = Some(message.to_owned());
            if otp.remaining_secs(now_ms) == 0 {
                otp.expired = true;
                if otp.will_auto_resend() {
                    otp.auto_resent = true;
                    otp.resending = true;
                    effects.push(PromptEffect::ResendOtp { id });
                }
            }
        }
        self.push_if_changed(now_ms, &mut effects);
        effects
    }

    /// Called by the runtime after a resend succeeded (`sent_at`: unix seconds, if VTOP sent a new code).
    pub fn on_otp_resent(
        &mut self,
        id: u64,
        sent_at: Option<u64>,
        now_ms: i64,
    ) -> Vec<PromptEffect> {
        let mut effects = Vec::new();
        if let Some(otp) = self.otp.as_mut()
            && otp.id == id
        {
            if let Some(at) = sent_at {
                otp.issued_at = at;
            }
            otp.message = RESENT_OTP_MESSAGE.to_owned();
            otp.error = None;
            otp.resending = false;
            otp.expired = false;
            otp.code_expires_at_ms = now_ms.saturating_add(i64::from(OTP_LIFETIME_SECS) * 1_000);
            otp.round = otp.round.saturating_add(1);
        }
        self.push_if_changed(now_ms, &mut effects);
        effects
    }

    /// Called by the runtime when resending failed.
    pub fn on_otp_resend_failed(
        &mut self,
        id: u64,
        message: &str,
        now_ms: i64,
    ) -> Vec<PromptEffect> {
        let mut effects = Vec::new();
        if let Some(otp) = self.otp.as_mut()
            && otp.id == id
        {
            otp.resending = false;
            otp.expired = true;
            otp.error = Some(message.to_owned());
        }
        self.push_if_changed(now_ms, &mut effects);
        effects
    }

    /// Records a candidate code found by OTP auto-fill; returns `true` if fresh and ready to submit.
    pub fn on_otp_autofill_found(&mut self, id: u64, code: &str) -> bool {
        let Some(otp) = self.otp.as_mut() else {
            return false;
        };
        if otp.id != id || otp.submitting_code.is_some() || otp.resending {
            return false;
        }
        if otp.rejected.contains(code) || otp.autofilled.contains(code) {
            return false;
        }
        otp.autofilled.insert(code.to_owned());
        true
    }

    /// Closes an OTP prompt when its session ended externally (signed in elsewhere, sign-out, or
    /// password rejected).
    pub fn close_otp_session(
        &mut self,
        session_id: Option<u64>,
        outcome: OtpWaitOutcome,
        now_ms: i64,
    ) -> Vec<PromptEffect> {
        let mut effects = Vec::new();
        let matches = self
            .otp
            .as_ref()
            .is_some_and(|o| session_id.is_none_or(|sid| o.session_id == sid));
        if matches && let Some(otp) = self.otp.take() {
            for (waiter_id, _) in otp.waiters {
                effects.push(PromptEffect::ResolveOtp { waiter_id, outcome });
            }
        }
        self.push_if_changed(now_ms, &mut effects);
        effects
    }

    fn alloc_id(&mut self) -> u64 {
        self.next_id = self.next_id.saturating_add(1);
        self.next_id
    }

    fn alloc_waiter(&mut self) -> u64 {
        self.next_waiter = self.next_waiter.saturating_add(1);
        self.next_waiter
    }

    fn prune_flow_grants(&mut self, now_ms: i64) {
        self.flow_grants
            .retain(|_, (at_ms, _)| now_ms.saturating_sub(*at_ms) < FLOW_GRANT_MS);
    }

    fn handover_prompt(handover: &HandoverEntry) -> Prompt {
        Prompt::Handover {
            id: handover.id,
            flow: handover.flow.clone(),
            ask: handover.ask.clone(),
            phase: handover.phase.clone(),
            expires_at_ms: handover.expires_at_ms,
        }
    }

    fn finish_cookie(
        &mut self,
        entry: CookieEntry,
        allow: bool,
        remember: bool,
        now_ms: i64,
        effects: &mut Vec<PromptEffect>,
    ) {
        if allow && remember && self.remembered.insert(entry.kind) {
            effects.push(PromptEffect::PersistRemembered(self.remembered.clone()));
        }
        for (idx, (waiter_id, waiter_flow)) in entry.waiters.into_iter().enumerate() {
            let same_flow_secondary = idx > 0 && waiter_flow == entry.flow;
            self.flow_grants
                .insert((waiter_flow, entry.kind), (now_ms, allow));
            let decision = match (allow, same_flow_secondary) {
                (true, false) => ConsentDecision::Sent(SentWhy::Asked),
                (true, true) => ConsentDecision::Sent(SentWhy::Flow),
                (false, false) => ConsentDecision::Denied(DeniedWhy::Asked),
                (false, true) => ConsentDecision::Denied(DeniedWhy::Flow),
            };
            effects.push(PromptEffect::ResolveCookie {
                waiter_id,
                decision,
            });
        }
    }

    fn finish_regno(
        &mut self,
        entry: RegnoEntry,
        answer: RegnoAnswer,
        effects: &mut Vec<PromptEffect>,
    ) {
        for (waiter_id, waiter_flow) in entry.waiters {
            if answer != RegnoAnswer::Share {
                self.regno_declined_flows.insert(waiter_flow);
            }
            effects.push(PromptEffect::ResolveRegno { waiter_id, answer });
        }
    }

    fn push_if_changed(&mut self, now_ms: i64, effects: &mut Vec<PromptEffect>) {
        let now = self.current(now_ms);
        if now != self.last_shown {
            self.last_shown = now.clone();
            effects.push(PromptEffect::PromptChanged(now));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::policy::handover_board::{HandoverAsker, KeyKind};

    const T0: i64 = 1_000_000;

    fn board_on_screen() -> PromptBoard {
        let mut board = PromptBoard::new();
        board.set_has_listener(true);
        let _ = board.app_shown(true, T0);
        board
    }

    fn cookie_req(flow: &str, kind: CookieKind, action: &str) -> AskCookie {
        AskCookie {
            flow: flow.into(),
            unattended: false,
            kind,
            payload: CookiePayload::Cookie,
            action: action.into(),
            server: "vmate.aster0.dev".into(),
            ask: true,
        }
    }

    fn handover_ask(request_id: &str, expires_at: Option<i64>) -> HandoverAsk {
        HandoverAsk {
            request_id: request_id.into(),
            asker: Some(HandoverAsker {
                key_label: "Chrome".into(),
                via: KeyKind::Browser,
                ip: None,
            }),
            asked_at: Some(T0),
            expires_at,
            server: "vmate.aster0.dev".into(),
        }
    }

    #[test]
    fn cookie_consent_coalesces_identical_kind_and_queues_distinct_kinds() {
        let mut board = board_on_screen();

        let CookieAskOutcome::Wait {
            prompt_id: p1,
            waiter_id: w1,
            effects: e1,
        } = board.ask_cookie(cookie_req("f1", CookieKind::Route, "Fetch attendance"), T0)
        else {
            panic!("expected wait");
        };
        assert!(matches!(
            e1.as_slice(),
            [PromptEffect::PromptChanged(Some(Prompt::Cookie {
                id,
                kind: CookieKind::Route,
                ..
            }))] if *id == p1
        ));

        // Second concurrent ask of the same CookieKind + payload + server coalesces onto p1.
        let CookieAskOutcome::Wait {
            prompt_id: p1_again,
            waiter_id: w2,
            effects: e2,
        } = board.ask_cookie(
            cookie_req("f2", CookieKind::Route, "Fetch timetable"),
            T0 + 10,
        )
        else {
            panic!("expected coalesced wait");
        };
        assert_eq!(p1_again, p1);
        assert_ne!(w2, w1);
        assert!(e2.is_empty());

        // Distinct CookieKind queues behind p1 without replacing the visible prompt.
        let CookieAskOutcome::Wait {
            prompt_id: p2,
            waiter_id: w3,
            effects: e3,
        } = board.ask_cookie(
            cookie_req("f3", CookieKind::Account, "Load account"),
            T0 + 20,
        )
        else {
            panic!("expected queued wait");
        };
        assert_ne!(p2, p1);
        assert!(e3.is_empty());
        assert_eq!(board.current(T0 + 20).map(|p| p.id()), Some(p1));

        // Allowing p1 with remember=true resolves both waiters, persists Route, and promotes p2.
        let reply_effects = board.reply(
            p1,
            PromptReply::Cookie {
                allow: true,
                remember: true,
            },
            T0 + 50,
        );
        assert!(
            reply_effects.contains(&PromptEffect::PersistRemembered(BTreeSet::from([
                CookieKind::Route
            ])))
        );
        assert!(reply_effects.contains(&PromptEffect::ResolveCookie {
            waiter_id: w1,
            decision: ConsentDecision::Sent(SentWhy::Asked),
        }));
        assert!(reply_effects.contains(&PromptEffect::ResolveCookie {
            waiter_id: w2,
            decision: ConsentDecision::Sent(SentWhy::Asked),
        }));
        assert!(reply_effects.iter().any(|e| matches!(
            e,
            PromptEffect::PromptChanged(Some(Prompt::Cookie {
                id,
                kind: CookieKind::Account,
                ..
            })) if *id == p2
        )));

        // Denying p2 with remember=true never remembers a denial.
        let deny_effects = board.reply(
            p2,
            PromptReply::Cookie {
                allow: false,
                remember: true,
            },
            T0 + 60,
        );
        assert!(
            !deny_effects
                .iter()
                .any(|e| matches!(e, PromptEffect::PersistRemembered(_)))
        );
        assert!(deny_effects.contains(&PromptEffect::ResolveCookie {
            waiter_id: w3,
            decision: ConsentDecision::Denied(DeniedWhy::Asked),
        }));
        assert_eq!(board.current(T0 + 60), None);
        assert_eq!(board.remembered(), vec![CookieKind::Route]);

        // Flow grant holds for f3 within FLOW_GRANT_MS and expires after.
        assert_eq!(
            board.ask_cookie(
                cookie_req("f3", CookieKind::Account, "Load account"),
                T0 + 1_000
            ),
            CookieAskOutcome::Immediate(ConsentDecision::Denied(DeniedWhy::Flow))
        );
        assert!(matches!(
            board.ask_cookie(
                cookie_req("f3", CookieKind::Account, "Load account"),
                T0 + 60 + FLOW_GRANT_MS + 1,
            ),
            CookieAskOutcome::Wait { .. }
        ));
    }

    #[test]
    fn cookie_different_payload_does_not_coalesce_silently() {
        let mut board = board_on_screen();
        let CookieAskOutcome::Wait { prompt_id: p1, .. } =
            board.ask_cookie(cookie_req("f1", CookieKind::Account, "Load"), T0)
        else {
            panic!("expected wait");
        };
        let mut with_pw = cookie_req("f2", CookieKind::Account, "Save password");
        with_pw.payload = CookiePayload::CookieAndPassword;
        let CookieAskOutcome::Wait { prompt_id: p2, .. } = board.ask_cookie(with_pw, T0 + 1) else {
            panic!("expected separate prompt for password escalation");
        };
        assert_ne!(p1, p2);
    }

    #[test]
    fn unattended_flows_are_strictly_fail_closed() {
        let mut board = board_on_screen();

        // Unremembered route, account, handover all fail closed when unattended.
        let mut route_bg = cookie_req("bg1", CookieKind::Route, "Sync");
        route_bg.unattended = true;
        assert_eq!(
            board.ask_cookie(route_bg.clone(), T0),
            CookieAskOutcome::Immediate(ConsentDecision::Denied(DeniedWhy::Unattended))
        );

        // Remember Account and Handover too: ONLY Route is permitted unattended!
        let _ = board.remember(CookieKind::Route);
        let _ = board.remember(CookieKind::Account);
        let _ = board.remember(CookieKind::Handover);

        assert_eq!(
            board.ask_cookie(route_bg, T0),
            CookieAskOutcome::Immediate(ConsentDecision::Sent(SentWhy::RememberedUnattended))
        );

        let mut account_bg = cookie_req("bg2", CookieKind::Account, "Account");
        account_bg.unattended = true;
        assert_eq!(
            board.ask_cookie(account_bg, T0),
            CookieAskOutcome::Immediate(ConsentDecision::Denied(DeniedWhy::Unattended))
        );

        // Regno never prompts when unattended.
        assert_eq!(
            board.ask_regno(
                AskRegno {
                    flow: "bg3".into(),
                    unattended: true,
                    ask: RegnoAsk::ForFeature,
                    current_sharing: RegnoSharing::Unasked,
                },
                T0,
            ),
            RegnoAskOutcome::Immediate(RegnoSharing::Unasked)
        );

        // Handover never prompts or sends when unattended.
        assert_eq!(
            board.ask_handover(
                AskHandover {
                    flow: "bg4".into(),
                    unattended: true,
                    ask: handover_ask("req-1", Some(T0 + 30_000)),
                },
                T0,
            ),
            HandoverAskOutcome::Immediate(ConsentDecision::Denied(DeniedWhy::Unattended))
        );

        // OTP never opens when unattended.
        assert_eq!(
            board.open_otp(
                OpenOtp {
                    flow: "bg5".into(),
                    unattended: true,
                    session_id: 1,
                    message: "OTP".into(),
                    issued_at: 100,
                    autofill: true,
                },
                T0,
            ),
            OtpOpenOutcome::Unattended
        );
        assert_eq!(board.current(T0), None);
    }

    #[test]
    fn regno_and_handover_prompt_lifecycles_and_status_updates() {
        let mut board = board_on_screen();

        // Regno ask -> Share.
        let RegnoAskOutcome::Wait {
            prompt_id: r_id,
            waiter_id: rw,
            ..
        } = board.ask_regno(
            AskRegno {
                flow: "f1".into(),
                unattended: false,
                ask: RegnoAsk::FirstTime,
                current_sharing: RegnoSharing::Unasked,
            },
            T0,
        )
        else {
            panic!("expected regno wait");
        };
        assert_eq!(board.current(T0).map(|p| p.kind()), Some(PromptKind::Regno));
        let eff = board.reply(r_id, PromptReply::Regno { share: false }, T0 + 100);
        assert!(eff.contains(&PromptEffect::ResolveRegno {
            waiter_id: rw,
            answer: RegnoAnswer::NotNow,
        }));
        // Same flow won't re-prompt after NotNow.
        assert_eq!(
            board.ask_regno(
                AskRegno {
                    flow: "f1".into(),
                    unattended: false,
                    ask: RegnoAsk::ForFeature,
                    current_sharing: RegnoSharing::Declined,
                },
                T0 + 200,
            ),
            RegnoAskOutcome::Immediate(RegnoSharing::Declined)
        );

        // Handover ask -> Approve -> Sending -> Sent -> Dismiss.
        let HandoverAskOutcome::Wait {
            prompt_id: h_id,
            waiter_id: hw,
            ..
        } = board.ask_handover(
            AskHandover {
                flow: "fh".into(),
                unattended: false,
                ask: handover_ask("req-9", Some(T0 + 90_000)),
            },
            T0 + 300,
        )
        else {
            panic!("expected handover wait");
        };
        let eff = board.reply(h_id, PromptReply::Handover { approve: true }, T0 + 400);
        assert!(eff.contains(&PromptEffect::ResolveHandover {
            waiter_id: hw,
            approved: true,
        }));
        assert!(matches!(
            board.current(T0 + 400),
            Some(Prompt::Handover {
                phase: HandoverSheetPhase::Sending,
                ..
            })
        ));
        let _ = board.update_handover_status("req-9", &HandoverStatus::Sent, T0 + 500);
        assert!(matches!(
            board.current(T0 + 500),
            Some(Prompt::Handover {
                phase: HandoverSheetPhase::Sent,
                ..
            })
        ));
        let _ = board.reply(h_id, PromptReply::Handover { approve: false }, T0 + 600);
        assert_eq!(board.current(T0 + 600), None);
    }

    #[test]
    fn app_shown_false_cancels_cookie_regno_and_asking_handover_but_keeps_otp_open() {
        let mut board = board_on_screen();

        let CookieAskOutcome::Wait { waiter_id: cw, .. } =
            board.ask_cookie(cookie_req("fc", CookieKind::Route, "Fetch"), T0)
        else {
            panic!("expected cookie wait");
        };
        let RegnoAskOutcome::Wait { waiter_id: rw, .. } = board.ask_regno(
            AskRegno {
                flow: "fr".into(),
                unattended: false,
                ask: RegnoAsk::FirstTime,
                current_sharing: RegnoSharing::Unasked,
            },
            T0,
        ) else {
            panic!("expected regno wait");
        };
        let HandoverAskOutcome::Wait { waiter_id: hw, .. } = board.ask_handover(
            AskHandover {
                flow: "fh".into(),
                unattended: false,
                ask: handover_ask("req-bg", Some(T0 + 50_000)),
            },
            T0,
        ) else {
            panic!("expected handover wait");
        };
        let OtpOpenOutcome::Wait {
            prompt_id: otp_id, ..
        } = board.open_otp(
            OpenOtp {
                flow: "fo".into(),
                unattended: false,
                session_id: 7,
                message: "Enter code".into(),
                issued_at: 1_000,
                autofill: false,
            },
            T0,
        )
        else {
            panic!("expected otp wait");
        };

        // OTP takes visual priority.
        assert_eq!(board.current(T0).map(|p| p.id()), Some(otp_id));

        // Backgrounding the app cancels cookie, regno, and asking handover, but keeps OTP open!
        let left_effects = board.app_shown(false, T0 + 1_000);
        assert!(left_effects.contains(&PromptEffect::ResolveCookie {
            waiter_id: cw,
            decision: ConsentDecision::Denied(DeniedWhy::Asked),
        }));
        assert!(left_effects.contains(&PromptEffect::ResolveRegno {
            waiter_id: rw,
            answer: RegnoAnswer::Dismissed,
        }));
        assert!(left_effects.contains(&PromptEffect::ResolveHandover {
            waiter_id: hw,
            approved: false,
        }));
        assert!(matches!(
            board.current(T0 + 1_000),
            Some(Prompt::Otp { id, .. }) if id == otp_id
        ));
    }

    #[test]
    fn timeouts_expire_cookie_regno_handover_and_otp_deterministically() {
        let mut board = board_on_screen();
        board.set_cookie_wait_ms(30_000);

        let CookieAskOutcome::Wait { waiter_id: cw, .. } =
            board.ask_cookie(cookie_req("fc", CookieKind::Route, "Fetch"), T0)
        else {
            panic!("expected cookie wait");
        };
        let RegnoAskOutcome::Wait { waiter_id: rw, .. } = board.ask_regno(
            AskRegno {
                flow: "fr".into(),
                unattended: false,
                ask: RegnoAsk::FirstTime,
                current_sharing: RegnoSharing::Unasked,
            },
            T0,
        ) else {
            panic!("expected regno wait");
        };
        // Handover expires sooner than cookie_wait_ms (at T0 + 10_000).
        let HandoverAskOutcome::Wait { waiter_id: hw, .. } = board.ask_handover(
            AskHandover {
                flow: "fh".into(),
                unattended: false,
                ask: handover_ask("req-exp", Some(T0 + 10_000)),
            },
            T0,
        ) else {
            panic!("expected handover wait");
        };

        assert_eq!(board.next_deadline_ms(), Some(T0 + 10_000));

        // At T0 + 10_000, handover expires to Expired phase; cookie & regno stay live.
        let t1 = board.tick(T0 + 10_000);
        assert!(t1.contains(&PromptEffect::ResolveHandover {
            waiter_id: hw,
            approved: false,
        }));
        assert_eq!(board.next_deadline_ms(), Some(T0 + 30_000));

        // At T0 + 30_000, cookie and regno expire; expired handover sheet remains until dismissed.
        let t2 = board.tick(T0 + 30_000);
        assert!(t2.contains(&PromptEffect::ResolveCookie {
            waiter_id: cw,
            decision: ConsentDecision::Denied(DeniedWhy::Asked),
        }));
        assert!(t2.contains(&PromptEffect::ResolveRegno {
            waiter_id: rw,
            answer: RegnoAnswer::Dismissed,
        }));
        assert!(matches!(
            board.current(T0 + 30_000),
            Some(Prompt::Handover {
                phase: HandoverSheetPhase::Expired,
                ..
            })
        ));
    }

    #[test]
    fn otp_submit_reject_autofill_expire_auto_resend_and_accept_flow() {
        let mut board = board_on_screen();
        let OtpOpenOutcome::Wait {
            prompt_id,
            waiter_id,
            ..
        } = board.open_otp(
            OpenOtp {
                flow: "f-otp".into(),
                unattended: false,
                session_id: 42,
                message: "Check email".into(),
                issued_at: 1_700_000_000,
                autofill: true,
            },
            T0,
        )
        else {
            panic!("expected otp wait");
        };

        // Submit 6-digit code manually -> emits SubmitOtp.
        let sub = board.reply(
            prompt_id,
            PromptReply::OtpSubmit {
                code: "123456".into(),
            },
            T0 + 5_000,
        );
        assert!(sub.contains(&PromptEffect::SubmitOtp {
            id: prompt_id,
            code: "123456".into(),
        }));
        // Debug redacts OTP code.
        assert!(!format!("{sub:?}").contains("123456"));

        // VTOP rejects wrong code -> recorded so autofill skips it.
        let _ = board.on_otp_rejected(prompt_id, "Wrong OTP", false, T0 + 6_000);
        assert!(!board.on_otp_autofill_found(prompt_id, "123456"));
        assert!(board.on_otp_autofill_found(prompt_id, "654321"));

        // Advance past 180s code lifetime -> autofill triggers automatic resend once.
        let exp = board.tick(T0 + i64::from(OTP_LIFETIME_SECS) * 1_000);
        assert!(exp.contains(&PromptEffect::ResendOtp { id: prompt_id }));
        assert!(matches!(
            board.current(T0 + i64::from(OTP_LIFETIME_SECS) * 1_000),
            Some(Prompt::Otp {
                resending: true,
                will_auto_resend: false,
                ..
            })
        ));

        // Resend succeeds -> round 1, fresh 180s countdown.
        let t_resent = T0 + i64::from(OTP_LIFETIME_SECS) * 1_000 + 2_000;
        let _ = board.on_otp_resent(prompt_id, Some(1_700_000_200), t_resent);
        assert!(matches!(
            board.current(t_resent),
            Some(Prompt::Otp {
                round: 1,
                remaining_secs: OTP_LIFETIME_SECS,
                resending: false,
                ..
            })
        ));

        // Typed code accepted while forwarding is picked -> NoteTypedOtp + ResolveOtp(Accepted).
        let _ = board.reply(
            prompt_id,
            PromptReply::OtpSubmit {
                code: "999888".into(),
            },
            t_resent + 1_000,
        );
        let acc = board.on_otp_accepted(prompt_id, false, t_resent + 2_000);
        assert!(acc.contains(&PromptEffect::NoteTypedOtp {
            at_secs: 1_700_000_200,
        }));
        assert!(acc.contains(&PromptEffect::ResolveOtp {
            waiter_id,
            outcome: OtpWaitOutcome::Accepted,
        }));
        assert_eq!(board.current(t_resent + 2_000), None);
    }

    #[test]
    fn otp_waiter_timeout_and_cancel_work_independently() {
        let mut board = board_on_screen();
        let OtpOpenOutcome::Wait {
            prompt_id,
            waiter_id: w1,
            ..
        } = board.open_otp(
            OpenOtp {
                flow: "f1".into(),
                unattended: false,
                session_id: 9,
                message: String::new(),
                issued_at: 500,
                autofill: false,
            },
            T0,
        )
        else {
            panic!("expected otp wait");
        };

        // Waiter times out at 10 minutes, while prompt remains open for manual entry / cancel.
        let timeout_effects = board.tick(T0 + OTP_WAIT_TIMEOUT_MS);
        assert!(timeout_effects.contains(&PromptEffect::ResolveOtp {
            waiter_id: w1,
            outcome: OtpWaitOutcome::TimedOut,
        }));
        assert!(matches!(
            board.current(T0 + OTP_WAIT_TIMEOUT_MS),
            Some(Prompt::Otp { id, can_resend: true, .. }) if id == prompt_id
        ));

        // Cancel closes prompt and emits CancelOtp.
        let cancel_effects = board.reply(
            prompt_id,
            PromptReply::OtpCancel,
            T0 + OTP_WAIT_TIMEOUT_MS + 100,
        );
        assert!(cancel_effects.contains(&PromptEffect::CancelOtp { id: prompt_id }));
        assert_eq!(board.current(T0 + OTP_WAIT_TIMEOUT_MS + 100), None);
    }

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
