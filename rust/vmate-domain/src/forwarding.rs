//! Mail forwarding status, readiness rules, on-disk formats and pure state machines.

use serde::{Deserialize, Serialize};
use vtop_proto::types::StudentProfile;

use crate::policy::problem::{CoreError, ForwardingOffKind};
use crate::policy::server_code::ServerCode;

/// VTOP's OTP sender used in Gmail forwarding filters.
pub const VTOP_OTP_SENDER: &str = vtop_proto::VTOP_OTP_SENDER;

/// The sign-in's time (VTOP's `Date:` just before it mailed the code) and the mail's `Date:`,
/// both VTOP's clock in whole seconds: an earlier sign-in's code is older than this.
pub const VTOP_SLACK_SECS: i64 = 3;

/// With no challenge to go by, the caller's time is the phone's clock, which may be off.
pub const CLOCK_SKEW_SECS: i64 = 60;

/// VTOP's OTP sender address, exposed to shells so they never duplicate the literal.
#[cfg_attr(feature = "ffi", boltffi::export)]
pub fn vtop_otp_sender() -> String {
    VTOP_OTP_SENDER.to_owned()
}

/// Whose Gmail asked to forward, as far as the app can tell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum ConfirmFrom {
    CollegeInbox,
    OwnOther,
    Unknown,
    NotSaid,
}

/// What Gmail's confirmation mail offers.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum ConfirmBy {
    Code { code: String },
    Link { link: String },
    CodeAndLink { code: String, link: String },
    Neither,
}

/// Gmail's "confirm forwarding" mail.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct GmailConfirmation {
    pub confirm_by: ConfirmBy,
    pub requester: Option<String>,
    pub sent_at: i64,
    pub from: ConfirmFrom,
}

/// How far mail forwarding's setup has progressed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum ForwardingReadiness {
    Off,
    NeedsConfirmation,
    NeedsFilter,
    Ready,
}

/// What forwarding at a given [`ForwardingReadiness`] can be used for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct ForwardingUses {
    pub usable_for_autofill: bool,
    pub ready_for_sync: bool,
}

impl ForwardingReadiness {
    pub const fn uses(self) -> ForwardingUses {
        ForwardingUses {
            usable_for_autofill: !matches!(self, Self::Off),
            ready_for_sync: matches!(self, Self::NeedsFilter | Self::Ready),
        }
    }
}

/// Step of the Gmail forwarding setup flow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum SetupStep {
    AddAddress,
    Confirm,
    Filter,
    Rejoining,
}

/// Advisory hint shown on an active forwarding address.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum ForwardingHint {
    TypedOtp { at: i64 },
}

/// This phone's mail-forwarding address and setup state.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum Forwarding {
    Off {
        sender: String,
        readiness: ForwardingReadiness,
        uses: ForwardingUses,
    },
    Waiting {
        address: String,
        sender: String,
        confirmation: Option<GmailConfirmation>,
        last_mail_at: Option<i64>,
        readiness: ForwardingReadiness,
        uses: ForwardingUses,
        step: SetupStep,
        college_mail: Option<String>,
    },
    On {
        address: String,
        sender: String,
        last_otp_at: Option<i64>,
        last_mail_at: Option<i64>,
        readiness: ForwardingReadiness,
        uses: ForwardingUses,
        hint: Option<ForwardingHint>,
        confirmation: Option<GmailConfirmation>,
        college_mail: Option<String>,
    },
}

#[cfg_attr(feature = "ffi", boltffi::data(impl))]
impl Forwarding {
    /// What forwarding is good for now (OTP auto-fill, background sync).
    pub fn uses(&self) -> ForwardingUses {
        match self {
            Self::Off { uses, .. } | Self::Waiting { uses, .. } | Self::On { uses, .. } => *uses,
        }
    }

    /// Unix seconds of the latest forwarded mail of either kind.
    pub fn last_mail_at(&self) -> Option<i64> {
        match self {
            Self::Off { .. } => None,
            Self::Waiting { last_mail_at, .. } | Self::On { last_mail_at, .. } => *last_mail_at,
        }
    }

    /// The address the sheet watches for Gmail's mail: while waiting, and not while rejoining,
    /// where the server doesn't know this phone on the address yet.
    pub fn watched_address(&self) -> Option<String> {
        match self {
            Self::Waiting { address, step, .. } if *step != SetupStep::Rejoining => {
                Some(address.clone())
            }
            _ => None,
        }
    }

    /// Whether coming back to the sheet is worth a quiet check: Gmail's mail awaited, a newer
    /// confirmation, or a typed-OTP hint shown.
    pub fn worth_quiet_check(&self) -> bool {
        match self {
            Self::On {
                hint, confirmation, ..
            } => hint.is_some() || confirmation.is_some(),
            _ => self.watched_address().is_some(),
        }
    }
}

impl Default for Forwarding {
    fn default() -> Self {
        Self::Off {
            sender: VTOP_OTP_SENDER.to_owned(),
            readiness: ForwardingReadiness::Off,
            uses: ForwardingReadiness::Off.uses(),
        }
    }
}

/// An action the student starts on mail forwarding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum ForwardingOp {
    Setup,
    Check,
    MarkDone,
    Confirm,
    IgnoreConfirm,
    Dismiss,
    TurnOff,
    Delete,
}

#[cfg_attr(feature = "ffi", boltffi::data(impl))]
impl ForwardingOp {
    /// Names its flow, `forwarding.<tag>`.
    pub fn tag(&self) -> String {
        match self {
            Self::Setup => "setup",
            Self::Check => "check",
            Self::MarkDone => "done",
            Self::Confirm => "confirm",
            Self::IgnoreConfirm => "ignore",
            Self::Dismiss => "dismiss",
            Self::TurnOff => "off",
            Self::Delete => "delete",
        }
        .to_owned()
    }

    pub fn local(&self) -> bool {
        matches!(
            self,
            Self::MarkDone | Self::Confirm | Self::IgnoreConfirm | Self::Dismiss
        )
    }
}

/// The forwarding sheet's state: `status` is None before it loaded.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum ForwardingPhase {
    Idle {
        status: Option<Forwarding>,
    },
    Busy {
        op: ForwardingOp,
        status: Option<Forwarding>,
    },
}

#[cfg_attr(feature = "ffi", boltffi::data(impl))]
impl ForwardingPhase {
    pub fn status(&self) -> Option<Forwarding> {
        match self {
            Self::Idle { status } | Self::Busy { status, .. } => status.clone(),
        }
    }

    /// The student's action running, if any.
    pub fn busy(&self) -> Option<ForwardingOp> {
        match self {
            Self::Idle { .. } => None,
            Self::Busy { op, .. } => Some(*op),
        }
    }

    /// Network `op` starting; None while another runs (one at a time), and for a local one,
    /// which never marks the sheet busy.
    pub fn start(&self, op: ForwardingOp) -> Option<ForwardingPhase> {
        match self {
            Self::Idle { status } if !op.local() => Some(Self::Busy {
                op,
                status: status.clone(),
            }),
            _ => None,
        }
    }

    /// `value` read from Rust, keeping the action running.
    pub fn shown(&self, value: Forwarding) -> ForwardingPhase {
        let status = Some(value);

        match self {
            Self::Idle { .. } => Self::Idle { status },
            Self::Busy { op, .. } => Self::Busy { op: *op, status },
        }
    }

    pub fn finish(&self) -> ForwardingPhase {
        Self::Idle {
            status: self.status(),
        }
    }
}

impl ConfirmBy {
    pub fn code(&self) -> Option<&str> {
        match self {
            Self::Code { code } | Self::CodeAndLink { code, .. } => Some(code),
            Self::Link { .. } | Self::Neither => None,
        }
    }

    pub fn link(&self) -> Option<&str> {
        match self {
            Self::Link { link } | Self::CodeAndLink { link, .. } => Some(link),
            Self::Code { .. } | Self::Neither => None,
        }
    }
}

/// Gmail's confirm link, if it is one: https, a google.com host and `/mail/vf-`, so the button
/// opens nothing else whatever the mail held.
pub fn gmail_link(link: &str) -> Option<String> {
    let rest = link.strip_prefix("https://")?;
    let (host, after_slash) = rest.split_once('/')?;
    let host_ok = host
        .bytes()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.' || b == b'-')
        && (host == "google.com" || host.ends_with(".google.com"));
    // One path segment only: a `/` (or `\`, which browsers read as one) after `vf-` could walk
    // up with `..` to any page on the host.
    let token_ok = after_slash.strip_prefix("mail/vf-").is_some_and(|token| {
        !token.is_empty()
            && token
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"%._~-".contains(&b))
    });
    (host_ok && token_ok).then(|| link.to_string())
}

/// From the mail's (or the file's) code and link; a link that isn't Gmail's is dropped.
pub fn confirm_by(code: Option<String>, link: Option<&str>) -> ConfirmBy {
    let code = code.filter(|code| !code.is_empty());
    match (code, link.and_then(gmail_link)) {
        (Some(code), Some(link)) => ConfirmBy::CodeAndLink { code, link },
        (Some(code), None) => ConfirmBy::Code { code },
        (None, Some(link)) => ConfirmBy::Link { link },
        (None, None) => ConfirmBy::Neither,
    }
}

/// Whose Gmail `requester` (a bare address or `Name <address>`) is, from the signed-in `regno`
/// and the saved `profile`.
pub fn confirm_from(
    requester: Option<&str>,
    regno: Option<&str>,
    profile: Option<&StudentProfile>,
) -> ConfirmFrom {
    let raw = requester.unwrap_or_default();
    let inner = raw
        .split_once('<')
        .and_then(|(_, rest)| rest.split_once('>'))
        .map_or(raw, |(inner, _)| inner);
    let address = inner.trim().to_ascii_lowercase();
    if address.is_empty() {
        return ConfirmFrom::NotSaid;
    }
    let college = address.split_once('@').is_some_and(|(local, domain)| {
        domain == "vitapstudent.ac.in"
            && regno.is_some_and(|regno| {
                !regno.is_empty() && local.contains(&regno.to_ascii_lowercase())
            })
    });
    if college
        || profile.is_some_and(|profile| {
            let vit_email = profile.vit_email.trim();
            !vit_email.is_empty() && vit_email.eq_ignore_ascii_case(&address)
        })
    {
        return ConfirmFrom::CollegeInbox;
    }
    let on_profile = profile.is_some_and(|profile| {
        profile
            .sections
            .iter()
            .flat_map(|section| &section.groups)
            .flat_map(|group| &group.fields)
            .flat_map(|field| {
                field
                    .value
                    .split(|c: char| c.is_whitespace() || c == ',' || c == ';')
            })
            .any(|word| word.eq_ignore_ascii_case(&address))
    });
    let known = regno.is_some_and(|regno| !regno.trim().is_empty())
        || profile.is_some_and(|profile| !profile.vit_email.trim().is_empty());
    if on_profile {
        ConfirmFrom::OwnOther
    } else if known {
        ConfirmFrom::Unknown
    } else {
        // Nothing to tell the college mail by: saying it isn't would be a guess.
        ConfirmFrom::NotSaid
    }
}

/// A [`GmailConfirmation`] in `forwarding.json` / `forwarding_progress.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredConfirmation {
    pub code: Option<String>,
    pub link: Option<String>,
    pub requester: Option<String>,
    pub sent_at: i64,
}

impl From<StoredConfirmation> for GmailConfirmation {
    fn from(stored: StoredConfirmation) -> Self {
        Self {
            confirm_by: confirm_by(stored.code, stored.link.as_deref()),
            requester: stored.requester,
            sent_at: stored.sent_at,
            from: ConfirmFrom::NotSaid,
        }
    }
}

impl From<&GmailConfirmation> for StoredConfirmation {
    fn from(confirmation: &GmailConfirmation) -> Self {
        Self {
            code: confirmation.confirm_by.code().map(str::to_owned),
            link: confirmation.confirm_by.link().map(str::to_owned),
            requester: confirmation.requester.clone(),
            sent_at: confirmation.sent_at,
        }
    }
}

/// An address to leave (`forwarding_leave.json`): where it lives and its id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeaveEntry {
    pub server: String,
    pub id: String,
}

/// What `forwarding_progress.json` remembers beside `forwarding.json`, for address `id`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Progress {
    pub id: String,
    /// The `sent_at` of the confirmation whose link the student opened.
    #[serde(default)]
    pub confirm_opened_at: Option<i64>,
    #[serde(default)]
    pub typed_otp_at: Option<i64>,
    /// The typed OTP whose hint the student dismissed.
    #[serde(default)]
    pub dismissed_at: Option<i64>,
    /// The `sent_at` of the confirmation the student set aside (another Gmail's, say), so it
    /// stops holding the sheet at Confirm.
    #[serde(default)]
    pub ignored_confirm_at: Option<i64>,
    /// [`Setup::Active`]'s newer confirmation: here, as `forwarding.json` refuses new fields.
    #[serde(default)]
    pub newer_confirmation: Option<StoredConfirmation>,
}

impl Progress {
    /// Progress scoped to `id`; resets to an empty record for `id` when `self.id != id`.
    pub fn for_id(&self, id: &str) -> Self {
        if self.id == id {
            self.clone()
        } else {
            Self {
                id: id.to_owned(),
                ..Self::default()
            }
        }
    }

    /// `confirmation` still asks the student to act: not opened, nor set aside.
    pub fn shows(&self, confirmation: &GmailConfirmation) -> bool {
        let at = Some(confirmation.sent_at);
        at > self.confirm_opened_at && at > self.ignored_confirm_at
    }

    /// Records that the student opened Gmail's confirmation link; monotone on `sent_at`.
    pub fn note_confirm_opened(&mut self, state: &MailboxState) -> bool {
        let Some(confirmation) = state.confirmation() else {
            return false;
        };
        let next = self.confirm_opened_at.max(Some(confirmation.sent_at));
        let changed = next != self.confirm_opened_at;
        self.confirm_opened_at = next;
        changed
    }

    /// Records that the student set the shown confirmation aside; monotone on `sent_at`.
    pub fn note_confirm_ignored(&mut self, state: &MailboxState) -> bool {
        let Some(confirmation) = state.confirmation() else {
            return false;
        };
        let next = self.ignored_confirm_at.max(Some(confirmation.sent_at));
        let changed = next != self.ignored_confirm_at;
        self.ignored_confirm_at = next;
        changed
    }

    /// Records a typed OTP round (`at` unix seconds) while forwarding is active; monotone on `at`.
    pub fn note_typed_otp(&mut self, state: &MailboxState, at: i64) -> bool {
        if at <= 0
            || !matches!(
                state,
                MailboxState::Joined {
                    setup: Setup::Active { .. },
                    ..
                }
            )
        {
            return false;
        }
        let next = self.typed_otp_at.max(Some(at));
        let changed = next != self.typed_otp_at;
        self.typed_otp_at = next;
        changed
    }

    /// Dismisses the current typed-OTP hint; monotone on `typed_otp_at`.
    pub fn dismiss_hint(&mut self) -> bool {
        let next = self.dismissed_at.max(self.typed_otp_at);
        let changed = next != self.dismissed_at;
        self.dismissed_at = next;
        changed
    }

    /// Returns an updated [`Progress`] to persist when `state`'s newer confirmation changed for
    /// `id`; `None` when `forwarding_progress.json` needs no write.
    pub fn sync_newer_confirmation(
        &self,
        id: &str,
        newer: Option<StoredConfirmation>,
    ) -> Option<Self> {
        let mut next = if self.id == id {
            self.clone()
        } else if newer.is_some() {
            Self {
                id: id.to_owned(),
                ..Self::default()
            }
        } else {
            return None;
        };
        if next.newer_confirmation == newer {
            None
        } else {
            next.newer_confirmation = newer;
            Some(next)
        }
    }
}

/// Where this phone's address lives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mailbox {
    /// The server the address lives on.
    pub server: String,
    pub id: String,
    pub address: String,
}

/// What a sealed box in `mail:inbox` holds (the edge's `Payload` in `edge/src/mail.ts`).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MailPayload {
    Otp {
        code: String,
        #[serde(rename = "sentAt")]
        sent_at: i64,
    },
    GmailConfirm {
        code: Option<String>,
        link: Option<String>,
        requester: Option<String>,
        #[serde(rename = "sentAt")]
        sent_at: i64,
    },
}

impl MailPayload {
    pub fn sent_at(&self) -> i64 {
        match self {
            Self::Otp { sent_at, .. } | Self::GmailConfirm { sent_at, .. } => *sent_at,
        }
    }

    pub fn kind(&self) -> &'static str {
        match self {
            Self::Otp { .. } => "otp",
            Self::GmailConfirm { .. } => "gmail_confirm",
        }
    }

    /// A six-digit OTP sent no earlier than `since` (minus `slack`).
    pub fn otp_since(&self, since: i64, slack: i64) -> Option<&str> {
        match self {
            Self::Otp { code, sent_at }
                if code.len() == 6
                    && code.bytes().all(|b| b.is_ascii_digit())
                    && *sent_at >= since.saturating_sub(slack) =>
            {
                Some(code)
            }
            _ => None,
        }
    }
}

/// The `(since, slack)` window for OTP freshness: VTOP's challenge timestamp with tight slack
/// when known, else the caller's phone clock with clock-skew slack.
pub fn otp_window(otp_issued_at: Option<u64>, caller_since: i64) -> (i64, i64) {
    match otp_issued_at {
        Some(issued_at) => (issued_at as i64, VTOP_SLACK_SECS),
        None => (caller_since, CLOCK_SKEW_SECS),
    }
}

/// Decoded contents of one `mail:inbox` response to apply to [`MailboxState`].
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct InboxUpdate {
    pub kept_confirmation: Option<MailPayload>,
    pub latest: Option<MailPayload>,
    pub confirmed_at: Option<i64>,
    pub last_otp_at: Option<i64>,
}

/// How far an address's Gmail setup got.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Setup {
    /// Not known to work yet; Gmail's confirmation shows once it arrives.
    Waiting {
        confirmation: Option<GmailConfirmation>,
        last_mail_at: Option<i64>,
    },
    /// Forwarding works: an OTP came through (now or, as the server says, before), or the
    /// student marked setup done after Gmail's confirmation arrived. `confirmation` is one that
    /// came after every mail before it: Gmail asking again (the student skipped Confirm, or
    /// confirmed another Gmail), so it is shown until opened or set aside.
    Active {
        last_mail_at: Option<i64>,
        last_otp_at: Option<i64>,
        confirmation: Option<GmailConfirmation>,
    },
}

impl Setup {
    pub const NEW: Self = Self::Waiting {
        confirmation: None,
        last_mail_at: None,
    };

    /// An OTP sent at `at` reached the address. A confirmation sent after it still asks for a
    /// look: the server's `lastOtpAt` may be from long before Gmail asked again.
    pub fn otp_at(self, at: i64) -> Self {
        let (last_mail_at, last_otp_at, confirmation) = match self {
            Self::Waiting {
                last_mail_at,
                confirmation,
            } => (last_mail_at, None, confirmation),
            Self::Active {
                last_mail_at,
                last_otp_at,
                confirmation,
            } => (last_mail_at, last_otp_at, confirmation),
        };
        let last_otp_at = last_otp_at.max(Some(at));
        Self::Active {
            last_mail_at: last_mail_at.max(Some(at)),
            last_otp_at,
            confirmation: confirmation.filter(|c| Some(c.sent_at) > last_otp_at),
        }
    }

    /// The server says Gmail's confirmation reached the address at `at` (`mail:inbox`'s
    /// `confirmedAt`, kept after the confirmation itself is dropped), so a phone that joined
    /// late isn't held at the first step until VTOP's next OTP.
    pub fn confirmed_at(self, at: i64) -> Self {
        match self {
            Self::Waiting {
                confirmation,
                last_mail_at,
            } => Self::Waiting {
                confirmation,
                last_mail_at: last_mail_at.max(Some(at)),
            },
            Self::Active {
                last_mail_at,
                last_otp_at,
                confirmation,
            } => Self::Active {
                last_mail_at: last_mail_at.max(Some(at)),
                last_otp_at,
                confirmation,
            },
        }
    }

    /// `payload` reached the address.
    pub fn mail(self, payload: &MailPayload) -> Self {
        let MailPayload::GmailConfirm {
            code,
            link,
            requester,
            sent_at,
        } = payload
        else {
            return self.otp_at(payload.sent_at());
        };
        let incoming = GmailConfirmation {
            confirm_by: confirm_by(code.clone(), link.as_deref()),
            requester: requester.clone(),
            sent_at: *sent_at,
            from: ConfirmFrom::NotSaid,
        };
        match self {
            // Gmail's confirmation mail only shows the address was added; forwarding works once
            // Gmail forwards VTOP's mail or the student marks setup done. A retried older mail
            // doesn't replace a newer one.
            Self::Waiting {
                confirmation,
                last_mail_at,
            } => Self::Waiting {
                confirmation: match confirmation {
                    Some(kept) if kept.sent_at > *sent_at => Some(kept),
                    _ => Some(incoming),
                },
                last_mail_at: last_mail_at.max(Some(*sent_at)),
            },
            // Working already: the server keeps the setup's confirmation 24 h, and it isn't
            // shown again; only one sent after every mail so far is Gmail asking again.
            Self::Active {
                last_mail_at,
                last_otp_at,
                confirmation,
            } => Self::Active {
                confirmation: if Some(*sent_at)
                    > last_mail_at.max(confirmation.as_ref().map(|kept| kept.sent_at))
                {
                    Some(incoming)
                } else {
                    confirmation
                },
                last_mail_at: last_mail_at.max(Some(*sent_at)),
                last_otp_at,
            },
        }
    }

    pub fn readiness(&self) -> ForwardingReadiness {
        match self {
            Self::Active { .. } => ForwardingReadiness::Ready,
            Self::Waiting {
                confirmation,
                last_mail_at,
            } if confirmation.is_some() || last_mail_at.is_some() => {
                ForwardingReadiness::NeedsFilter
            }
            Self::Waiting { .. } => ForwardingReadiness::NeedsConfirmation,
        }
    }

    /// The student says the Gmail filter is made: only once Gmail's mail has reached the address.
    pub fn mark_done(self) -> Self {
        match self {
            Self::Waiting { last_mail_at, .. }
                if self.readiness() == ForwardingReadiness::NeedsFilter =>
            {
                Self::Active {
                    last_mail_at,
                    last_otp_at: None,
                    confirmation: None,
                }
            }
            other => other,
        }
    }
}

/// Outcome of [`MailboxState::mark_done`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarkDoneOutcome {
    MarkedDone,
    ConfirmNotOpened,
    NotReady,
}

/// Outcome of [`MailboxState::rejoined`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RejoinApply {
    Unchanged,
    KeptAddress,
    MovedAddress,
}

/// This phone's address (`forwarding.json`, as [`StoredMailbox`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MailboxState {
    Off,
    /// Kept from the v2 edge, or from before the student stopped sharing their registration
    /// number (which signs this install out of the server): this install isn't on the address
    /// as the server knows it, so nothing is forwarded to it until rejoin proves the student.
    /// `kept` is the setup it goes back to.
    NeedsRejoin {
        mailbox: Mailbox,
        kept: Setup,
    },
    Joined {
        mailbox: Mailbox,
        setup: Setup,
    },
}

impl MailboxState {
    /// Decodes a stored `forwarding.json` and hydrates [`Setup::Active`]'s newer confirmation from
    /// `progress` when it matches this address.
    pub fn from_stored(stored: StoredMailbox, progress: &Progress) -> Result<Self, &'static str> {
        let state = Self::try_from(stored)?;
        let newer = (state.id() == Some(progress.id.as_str()))
            .then(|| progress.newer_confirmation.clone())
            .flatten();
        Ok(state.with_newer_confirmation(newer))
    }

    pub fn mailbox(&self) -> Option<&Mailbox> {
        match self {
            Self::Off => None,
            Self::NeedsRejoin { mailbox, .. } | Self::Joined { mailbox, .. } => Some(mailbox),
        }
    }

    pub fn id(&self) -> Option<&str> {
        self.mailbox().map(|mailbox| mailbox.id.as_str())
    }

    pub fn is_joined(&self) -> bool {
        matches!(self, Self::Joined { .. })
    }

    pub fn is_needs_rejoin(&self) -> bool {
        matches!(self, Self::NeedsRejoin { .. })
    }

    /// The confirmation the sheet may show: the setup's while waiting, a newer one once on.
    pub fn confirmation(&self) -> Option<&GmailConfirmation> {
        match self {
            Self::Joined {
                setup:
                    Setup::Waiting {
                        confirmation: Some(confirmation),
                        ..
                    }
                    | Setup::Active {
                        confirmation: Some(confirmation),
                        ..
                    },
                ..
            } => Some(confirmation),
            _ => None,
        }
    }

    /// [`Setup::Active`]'s newer confirmation, which [`Progress`] keeps.
    pub fn newer_confirmation(&self) -> Option<StoredConfirmation> {
        match self {
            Self::NeedsRejoin {
                kept: Setup::Active { confirmation, .. },
                ..
            }
            | Self::Joined {
                setup: Setup::Active { confirmation, .. },
                ..
            } => confirmation.as_ref().map(StoredConfirmation::from),
            _ => None,
        }
    }

    /// With `newer` (from [`Progress`]) as [`Setup::Active`]'s newer confirmation.
    pub fn with_newer_confirmation(self, newer: Option<StoredConfirmation>) -> Self {
        let newer = newer.map(GmailConfirmation::from);
        match self {
            Self::NeedsRejoin {
                mailbox,
                kept:
                    Setup::Active {
                        last_mail_at,
                        last_otp_at,
                        ..
                    },
            } => Self::NeedsRejoin {
                mailbox,
                kept: Setup::Active {
                    last_mail_at,
                    last_otp_at,
                    confirmation: newer,
                },
            },
            Self::Joined {
                mailbox,
                setup:
                    Setup::Active {
                        last_mail_at,
                        last_otp_at,
                        ..
                    },
            } => Self::Joined {
                mailbox,
                setup: Setup::Active {
                    last_mail_at,
                    last_otp_at,
                    confirmation: newer,
                },
            },
            other => other,
        }
    }

    pub fn readiness(&self) -> ForwardingReadiness {
        match self {
            Self::Off => ForwardingReadiness::Off,
            // Nothing reaches this install until it rejoins.
            Self::NeedsRejoin { .. } => ForwardingReadiness::NeedsConfirmation,
            Self::Joined { setup, .. } => setup.readiness(),
        }
    }

    /// `next` applied to the setup of the address `id`, if it is still this phone's.
    pub fn with_setup(self, id: &str, next: impl FnOnce(Setup) -> Setup) -> Self {
        match self {
            Self::NeedsRejoin { mailbox, kept } if mailbox.id == id => Self::NeedsRejoin {
                mailbox,
                kept: next(kept),
            },
            Self::Joined { mailbox, setup } if mailbox.id == id => Self::Joined {
                mailbox,
                setup: next(setup),
            },
            other => other,
        }
    }

    /// Applies one `mail:inbox` update in order: sealed boxes before server timestamps, so a time
    /// raised first never swallows a newer confirmation in the same response.
    pub fn apply_inbox(self, id: &str, update: &InboxUpdate) -> Self {
        self.with_setup(id, |mut setup| {
            if let Some(kept) = &update.kept_confirmation {
                setup = setup.mail(kept);
            }
            if let Some(latest) = &update.latest {
                setup = setup.mail(latest);
            }
            if let Some(at) = update.confirmed_at {
                setup = setup.confirmed_at(at);
            }
            if let Some(at) = update.last_otp_at {
                setup = setup.otp_at(at);
            }
            setup
        })
    }

    /// Marks setup done if joined, past Gmail confirmation (not held at [`SetupStep::Confirm`]),
    /// and Gmail's mail has reached the address.
    pub fn mark_done(self, progress: &Progress) -> (Self, MarkDoneOutcome) {
        match self {
            Self::Joined { .. }
                if matches!(
                    view_with(&self, progress),
                    Forwarding::Waiting {
                        step: SetupStep::Confirm,
                        ..
                    }
                ) =>
            {
                (self, MarkDoneOutcome::ConfirmNotOpened)
            }
            Self::Joined { mailbox, setup } => {
                let setup = setup.mark_done();
                let outcome = if matches!(setup, Setup::Active { .. }) {
                    MarkDoneOutcome::MarkedDone
                } else {
                    MarkDoneOutcome::NotReady
                };
                (Self::Joined { mailbox, setup }, outcome)
            }
            // Not rejoined yet (or Off): nothing reaches this install to mark done over.
            other => (other, MarkDoneOutcome::NotReady),
        }
    }

    /// Off the address on the server (signed out of it there), keeping the address and its
    /// setup to rejoin.
    pub fn unjoined(self) -> Self {
        match self {
            Self::Joined { mailbox, setup } => Self::NeedsRejoin {
                mailbox,
                kept: setup,
            },
            other => other,
        }
    }

    /// Promotes a `NeedsRejoin` address `id` to `Joined` (keeping its setup) once the server
    /// answers a call for it, proving this install is already on it.
    pub fn promote_joined(self, id: &str) -> (Self, bool) {
        match self {
            Self::NeedsRejoin { mailbox, kept } if mailbox.id == id => (
                Self::Joined {
                    mailbox,
                    setup: kept,
                },
                true,
            ),
            other => (other, false),
        }
    }

    /// Forgets this phone's address if it is still `id`.
    pub fn forget_if_id(self, id: &str) -> (Self, bool) {
        if self.id() == Some(id) {
            (Self::Off, true)
        } else {
            (self, false)
        }
    }

    /// Moves to `to` after the server rejoined this phone, which was on `from`; returns
    /// [`RejoinApply::Unchanged`] when it isn't on `from` any more (turned off or signed out
    /// meanwhile).
    pub fn rejoined(self, from: &str, to: Mailbox) -> (Self, RejoinApply) {
        let (mailbox, setup) = match self {
            Self::NeedsRejoin { mailbox, kept } if mailbox.id == from => (mailbox, kept),
            Self::Joined { mailbox, setup } if mailbox.id == from => (mailbox, setup),
            other => return (other, RejoinApply::Unchanged),
        };
        // The student's account holds another address: mail goes there now, so its Gmail setup
        // has to be checked again (and the old one's times don't apply).
        if to.id != mailbox.id {
            (
                Self::Joined {
                    mailbox: to,
                    setup: Setup::NEW,
                },
                RejoinApply::MovedAddress,
            )
        } else {
            (
                Self::Joined { mailbox: to, setup },
                RejoinApply::KeptAddress,
            )
        }
    }

    /// The `NeedsRejoin` address id if it belongs to `current_server` and should be rejoined.
    pub fn kept_rejoin_id(&self, current_server: &str) -> Option<&str> {
        match self {
            Self::NeedsRejoin { mailbox, .. } if mailbox.server == current_server => {
                Some(mailbox.id.as_str())
            }
            _ => None,
        }
    }

    /// The file for this state; None for [`MailboxState::Off`], which has none.
    pub fn stored(&self) -> Option<StoredMailbox> {
        let (mailbox, setup, joined) = match self {
            Self::Off => return None,
            Self::NeedsRejoin { mailbox, kept } => (mailbox, kept, false),
            Self::Joined { mailbox, setup } => (mailbox, setup, true),
        };
        let (ready, last_mail_at, last_otp_at, confirmation) = match setup {
            Setup::Waiting {
                confirmation,
                last_mail_at,
            } => (false, *last_mail_at, None, confirmation.clone()),
            // The newer confirmation goes in the progress file.
            Setup::Active {
                last_mail_at,
                last_otp_at,
                ..
            } => (true, *last_mail_at, *last_otp_at, None),
        };
        Some(StoredMailbox {
            server: mailbox.server.clone(),
            id: mailbox.id.clone(),
            address: mailbox.address.clone(),
            owner_claimed: false,
            joined,
            ready,
            last_mail_at,
            last_otp_at,
            confirmation: confirmation.as_ref().map(StoredConfirmation::from),
        })
    }
}

/// `forwarding.json` as earlier versions wrote it, and still written so (an older app keeps
/// reading it). A file from before signed requests (it held a mailbox secret and its own key)
/// does not parse, so it reads as no address.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoredMailbox {
    pub server: String,
    pub id: String,
    pub address: String,
    /// From v2, where the student's first address claimed its owner hash. Unused, and read only
    /// so a file a v2 install wrote still parses (unknown fields are refused).
    #[serde(default, skip_serializing)]
    pub owner_claimed: bool,
    #[serde(default)]
    pub joined: bool,
    #[serde(default)]
    pub ready: bool,
    #[serde(default)]
    pub last_mail_at: Option<i64>,
    #[serde(default)]
    pub last_otp_at: Option<i64>,
    #[serde(default)]
    pub confirmation: Option<StoredConfirmation>,
}

impl TryFrom<StoredMailbox> for MailboxState {
    type Error = &'static str;

    fn try_from(stored: StoredMailbox) -> Result<Self, Self::Error> {
        if stored.id.is_empty() || stored.address.is_empty() {
            return Err("forwarding.json has no address");
        }
        let mailbox = Mailbox {
            server: stored.server,
            id: stored.id,
            address: stored.address,
        };
        // An OTP that came through shows forwarding works, whatever `ready` says.
        let setup = if stored.ready || stored.last_otp_at.is_some() {
            // A confirmation left over from setup isn't shown; a newer one is in the progress
            // file ([`MailboxState::from_stored`]).
            Setup::Active {
                last_mail_at: stored.last_mail_at,
                last_otp_at: stored.last_otp_at,
                confirmation: None,
            }
        } else {
            Setup::Waiting {
                confirmation: stored.confirmation.map(GmailConfirmation::from),
                last_mail_at: stored.last_mail_at,
            }
        };
        Ok(if stored.joined {
            Self::Joined { mailbox, setup }
        } else {
            Self::NeedsRejoin {
                mailbox,
                kept: setup,
            }
        })
    }
}

/// Inputs to [`resolve_mail_regno`], gathered without opening the Keystore.
#[derive(Debug, Clone, Copy, Default)]
pub struct MailRegnoInput<'a> {
    pub student: Option<&'a str>,
    pub account_username: Option<&'a str>,
    pub account_regno: Option<&'a str>,
    pub session_username: Option<&'a str>,
    pub session_regno: Option<&'a str>,
    pub profile_regno: Option<&'a str>,
    pub refresh_server: Option<&'a str>,
    pub refresh_regno: Option<&'a str>,
    pub current_server: &'a str,
    pub demo_username: &'a str,
}

/// Resolves the regno the college mail is named after from saved non-secret sources, in order:
/// `account.json`, `session.json`, cached profile, then this install's refresh token. Never takes
/// the username itself, and never leaks a previously saved student's regno while another student
/// is signing in.
pub fn resolve_mail_regno(input: MailRegnoInput<'_>) -> Option<String> {
    let username = input.student?;
    if input
        .account_username
        .is_some_and(|saved| !saved.eq_ignore_ascii_case(username))
    {
        return None;
    }
    let session = input
        .session_username
        .filter(|named| named.eq_ignore_ascii_case(username))
        .and(input.session_regno);
    fn normalize(url: &str) -> &str {
        url.trim().trim_end_matches('/')
    }
    let is_demo = username.eq_ignore_ascii_case(input.demo_username);
    let refresh = input
        .refresh_server
        .zip(input.refresh_regno)
        .filter(|(server, regno)| {
            normalize(server) == normalize(input.current_server)
                && (is_demo || !regno.eq_ignore_ascii_case(input.demo_username))
        })
        .map(|(_, regno)| regno);
    [input.account_regno, session, input.profile_regno, refresh]
        .into_iter()
        .flatten()
        .map(str::trim)
        .find(|regno| !regno.is_empty())
        .map(str::to_owned)
}

/// `state` for the app without progress or profile context.
pub fn view(state: &MailboxState) -> Forwarding {
    view_with(state, &Progress::default())
}

/// `state` for the app, with what the student did in the sheet (`progress`, counted only for
/// this address).
pub fn view_with(state: &MailboxState, progress: &Progress) -> Forwarding {
    let none = Progress::default();
    let progress = if state.id() == Some(progress.id.as_str()) {
        progress
    } else {
        &none
    };
    let sender = VTOP_OTP_SENDER.to_owned();
    let readiness = state.readiness();
    let uses = readiness.uses();
    match state {
        MailboxState::Off => Forwarding::Off {
            sender,
            readiness,
            uses,
        },
        // Nothing is forwarded to this install until it rejoins, so it isn't on yet.
        MailboxState::NeedsRejoin { mailbox, .. } => Forwarding::Waiting {
            address: mailbox.address.clone(),
            sender,
            confirmation: None,
            last_mail_at: None,
            readiness,
            uses,
            step: SetupStep::Rejoining,
            college_mail: None,
        },
        MailboxState::Joined {
            mailbox,
            setup:
                Setup::Waiting {
                    confirmation,
                    last_mail_at,
                },
        } => Forwarding::Waiting {
            address: mailbox.address.clone(),
            sender,
            confirmation: confirmation.clone(),
            last_mail_at: *last_mail_at,
            readiness,
            uses,
            step: match (readiness, confirmation) {
                (ForwardingReadiness::NeedsFilter, Some(confirmation))
                    if progress.shows(confirmation) =>
                {
                    SetupStep::Confirm
                }
                (ForwardingReadiness::NeedsFilter, _) => SetupStep::Filter,
                _ => SetupStep::AddAddress,
            },
            college_mail: None,
        },
        MailboxState::Joined {
            mailbox,
            setup:
                Setup::Active {
                    last_mail_at,
                    last_otp_at,
                    confirmation,
                },
        } => Forwarding::On {
            address: mailbox.address.clone(),
            sender,
            last_otp_at: *last_otp_at,
            last_mail_at: *last_mail_at,
            readiness,
            uses,
            hint: progress
                .typed_otp_at
                // A forwarded copy of the typed round may be dated up to VTOP's slack before it.
                .filter(|at| {
                    Some(*at)
                        > last_otp_at
                            .map(|otp| otp.saturating_add(VTOP_SLACK_SECS))
                            .max(progress.dismissed_at)
                })
                .map(|at| ForwardingHint::TypedOtp { at }),
            confirmation: confirmation
                .clone()
                .filter(|c| progress.shows(c) && Some(c.sent_at) > *last_otp_at),
            college_mail: None,
        },
    }
}

/// [`view_with`] enriched with the student's college email and confirmation sender classification.
pub fn view_enriched(
    state: &MailboxState,
    progress: &Progress,
    regno: Option<&str>,
    profile: Option<&StudentProfile>,
) -> Forwarding {
    let mut forwarding = view_with(state, progress);
    let mail = profile
        .map(|profile| profile.vit_email.trim().to_owned())
        .filter(|mail| !mail.is_empty());
    match &mut forwarding {
        Forwarding::Off { .. } => {}
        Forwarding::Waiting {
            confirmation,
            college_mail,
            ..
        }
        | Forwarding::On {
            confirmation,
            college_mail,
            ..
        } => {
            if let Some(confirmation) = confirmation {
                confirmation.from = confirm_from(confirmation.requester.as_deref(), regno, profile);
            }
            *college_mail = mail;
        }
    }
    forwarding
}

/// How a `mail:join` attempt finished.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RejoinOutcome {
    Joined,
    /// No identity to ask with, or forwarding changed meanwhile.
    Later,
    /// The student has no address.
    NoAddress,
}

/// What the `pull` driver does next after `mail:inbox` returns a server error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PullErrorAction {
    TryRejoin,
    ForgetAndFail(CoreError),
    Fail(CoreError),
    Passthrough,
}

/// Pure decision for a `mail:inbox` failure given its server code and whether a rejoin was already
/// attempted in this pull.
pub fn pull_error_action(code: Option<&ServerCode>, already_rejoined: bool) -> PullErrorAction {
    match code {
        Some(ServerCode::MailboxNotFound) if !already_rejoined => PullErrorAction::TryRejoin,
        Some(ServerCode::MailboxNotFound) => PullErrorAction::Fail(CoreError::Other {
            reason: "Mail forwarding reconnected. Try again.".into(),
        }),
        Some(ServerCode::Unauthenticated) => PullErrorAction::Fail(CoreError::ForwardingOff {
            kind: ForwardingOffKind::NeedsSignIn,
            reason: "Mail forwarding reconnects once you're signed in.".into(),
        }),
        Some(ServerCode::DeviceRemoved) => {
            PullErrorAction::ForgetAndFail(CoreError::ForwardingOff {
                kind: ForwardingOffKind::DeviceRemoved,
                reason: "This phone was removed from your account. Sign in again.".into(),
            })
        }
        _ => PullErrorAction::Passthrough,
    }
}

/// What the `pull` driver does next after `TryRejoin` completes with `outcome`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AfterRejoinAction {
    RetryInbox,
    ForgetAndFail(CoreError),
    Fail(CoreError),
}

pub fn after_rejoin_action(outcome: RejoinOutcome) -> AfterRejoinAction {
    match outcome {
        RejoinOutcome::Joined => AfterRejoinAction::RetryInbox,
        RejoinOutcome::Later => AfterRejoinAction::Fail(CoreError::ForwardingOff {
            kind: ForwardingOffKind::NeedsSignIn,
            reason: "Mail forwarding reconnects once you're signed in.".into(),
        }),
        RejoinOutcome::NoAddress => AfterRejoinAction::ForgetAndFail(CoreError::ForwardingOff {
            kind: ForwardingOffKind::AddressDeleted,
            reason: "Your forwarding address no longer exists. Set it up again.".into(),
        }),
    }
}

/// What `leave_forwarding` does on a `mail:remove` error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LeaveErrorAction {
    ForgetAlreadyGone,
    ForgetNotOnAddress,
    Fail,
}

pub fn leave_error_action(
    code: Option<&ServerCode>,
    rejoining: bool,
    everywhere: bool,
) -> LeaveErrorAction {
    match code {
        Some(ServerCode::MailboxNotFound | ServerCode::DeviceRemoved) => {
            LeaveErrorAction::ForgetAlreadyGone
        }
        Some(ServerCode::Unauthenticated) if rejoining && !everywhere => {
            LeaveErrorAction::ForgetNotOnAddress
        }
        _ => LeaveErrorAction::Fail,
    }
}

/// What `leave_queued` does with one queued [`LeaveEntry`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueuedLeaveAction {
    DropActive,
    DropOtherServer,
    Send,
}

pub fn decide_queued_leave(
    leave: &LeaveEntry,
    active_id: Option<&str>,
    current_server: &str,
) -> QueuedLeaveAction {
    if active_id == Some(leave.id.as_str()) {
        QueuedLeaveAction::DropActive
    } else if leave.server != current_server {
        QueuedLeaveAction::DropOtherServer
    } else {
        QueuedLeaveAction::Send
    }
}

#[cfg(test)]
mod tests;
