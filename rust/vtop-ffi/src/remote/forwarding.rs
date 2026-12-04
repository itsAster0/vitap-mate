//! Mail forwarding (the Flutter app's `mail_forwarding_service.dart`): Gmail forwards VTOP's OTP
//! mail to `otp+<id>@<domain>`; the edge Worker reads it, seals the code to this install's
//! X25519 seal key (`device.json`, see [`crate::device`]; `vtop_shared::mail_seal`, the mailbox
//! id as associated data) and the server keeps the latest box for 5 minutes, which the app reads
//! from `mail:inbox`. Every call goes as the student this install proved to be
//! ([`Core::account_call`]); a mailbox belongs to their regno from the start and the server knows
//! its members by device id, so `forwarding.json` holds no secret. Codes and mail contents are
//! never logged.
//!
//! Only two kinds of mail are relayed: VTOP's OTP and Gmail's forwarding confirmation (sent once,
//! when the student adds the address in Gmail). That confirmation reaching the phone proves the
//! address receives mail; once it arrives, the student can mark setup done without waiting for
//! VTOP's next OTP.

use std::fs;
use std::sync::{Arc, PoisonError};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tracing::{debug, info, warn};
use vtop_shared::mail_seal;

use vtop_core::spec;
use vtop_core::types::StudentProfile;

use crate::remote::backend::Kind;
use crate::{Core, PAGES, Slot, traced, traced_sync};
use vmate_domain::policy::problem::{CoreError, ForwardingOffKind};
use vmate_domain::policy::server_code::ServerCode;

pub(crate) const FILE: &str = "forwarding.json";
/// Addresses this phone still has to leave on the edge, kept past sign-out (not a student
/// file): signed out, or with another student signed in, it must stop getting the last one's
/// OTPs. Left by [`Core::leave_old_forwarding`].
pub(crate) const LEAVE_FILE: &str = "forwarding_leave.json";
/// What the setup sheet remembers beside [`FILE`]: kept apart because older apps read that
/// file and refuse fields they don't know.
pub(crate) const PROGRESS_FILE: &str = "forwarding_progress.json";
/// VTOP's OTP sender: the Gmail filter's From.
pub const VTOP_SENDER: &str = "noreply.sdc@vitap.ac.in";
/// The sign-in's time (VTOP's `Date:` just before it mailed the code) and the mail's `Date:`,
/// both VTOP's clock in whole seconds: an earlier sign-in's code is older than this.
const VTOP_SLACK_SECS: i64 = 3;
/// With no challenge to go by, the caller's time is the phone's clock, which may be off.
const CLOCK_SKEW_SECS: i64 = 60;

/// Gmail's "confirm forwarding" mail.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct GmailConfirmation {
    pub confirm_by: ConfirmBy,
    /// The Gmail address asking to forward.
    pub requester: Option<String>,
    /// Unix seconds.
    pub sent_at: i64,
    /// Whose Gmail `requester` is. Anyone who knows the address can make Gmail send one, and
    /// VTOP mails its OTPs to the college inbox only.
    pub from: ConfirmFrom,
}

/// Whose Gmail asked to forward, as far as the app can tell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ConfirmFrom {
    /// The student's college mail (`@vitapstudent.ac.in` with their regno, or the profile's
    /// `vit_email`), where VTOP sends its OTPs.
    CollegeInbox,
    /// Another address on the student's saved profile: theirs, but VTOP's OTPs don't go there.
    OwnOther,
    /// An address the app doesn't know.
    Unknown,
    /// The mail named no address, or the app has nothing to tell the college mail by (no
    /// regno, no saved profile).
    NotSaid,
}

/// Whose Gmail `requester` (a bare address or `Name <address>`) is, from the signed-in `regno`
/// and the saved `profile`.
fn confirm_from(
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

/// What the confirmation mail offers: the code to type in Gmail, the link to open, or both.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum ConfirmBy {
    Code {
        code: String,
    },
    /// Gmail's confirm link, already checked by [`gmail_link`].
    Link {
        link: String,
    },
    CodeAndLink {
        code: String,
        link: String,
    },
    /// Neither came through: the student confirms in Gmail itself.
    Neither,
}

impl ConfirmBy {
    /// From the mail's (or the file's) code and link; a link that isn't Gmail's is dropped.
    fn parse(code: Option<String>, link: Option<&str>) -> Self {
        let code = code.filter(|code| !code.is_empty());
        match (code, link.and_then(gmail_link)) {
            (Some(code), Some(link)) => Self::CodeAndLink { code, link },
            (Some(code), None) => Self::Code { code },
            (None, Some(link)) => Self::Link { link },
            (None, None) => Self::Neither,
        }
    }

    fn code(&self) -> Option<&str> {
        match self {
            Self::Code { code } | Self::CodeAndLink { code, .. } => Some(code),
            Self::Link { .. } | Self::Neither => None,
        }
    }

    fn link(&self) -> Option<&str> {
        match self {
            Self::Link { link } | Self::CodeAndLink { link, .. } => Some(link),
            Self::Code { .. } | Self::Neither => None,
        }
    }
}

/// A [`GmailConfirmation`] in `forwarding.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct StoredConfirmation {
    code: Option<String>,
    link: Option<String>,
    requester: Option<String>,
    sent_at: i64,
}

impl From<StoredConfirmation> for GmailConfirmation {
    fn from(stored: StoredConfirmation) -> Self {
        Self {
            confirm_by: ConfirmBy::parse(stored.code, stored.link.as_deref()),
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

/// An address to leave: where it lives and its id.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Leave {
    server: String,
    id: String,
}

/// Gmail's confirm link, if it is one: https, a google.com host and `/mail/vf-`, so the button
/// opens nothing else whatever the mail held.
fn gmail_link(link: &str) -> Option<String> {
    let rest = link.strip_prefix("https://")?;
    let (host, path) = rest.split_at(rest.find('/')?);
    let host_ok = host
        .bytes()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.' || b == b'-')
        && (host == "google.com" || host.ends_with(".google.com"));
    // One path segment only: a `/` (or `\`, which browsers read as one) after `vf-` could walk
    // up with `..` to any page on the host.
    let token_ok = path.strip_prefix("/mail/vf-").is_some_and(|token| {
        !token.is_empty()
            && token
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"%._~-".contains(&b))
    });
    (host_ok && token_ok).then(|| link.to_string())
}

/// How far mail forwarding's setup has progressed; owned by Rust so the UI,
/// OTP auto-fill and background sync agree.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ForwardingReadiness {
    /// No address on this phone.
    Off,
    /// Address exists, waiting for Gmail's confirmation mail (or a v2 rejoin).
    NeedsConfirmation,
    /// Gmail's confirmation arrived; waiting for the filter (mark done or first OTP).
    NeedsFilter,
    /// Forwarding is active: an OTP came through or the student marked setup done.
    Ready,
}

/// What forwarding at a [`ForwardingReadiness`] is good for, decided here so the OTP prompt,
/// background sync and the setup sheet agree.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct ForwardingUses {
    /// The OTP prompt fills in forwarded codes: there is an address, set up or not yet (an OTP
    /// may come through while the student finishes in Gmail).
    pub usable_for_autofill: bool,
    /// Background sync may sign in with it: Gmail's mail reaches the address (its confirmation
    /// came, or an OTP did).
    pub ready_for_sync: bool,
}

impl ForwardingReadiness {
    fn uses(self) -> ForwardingUses {
        ForwardingUses {
            usable_for_autofill: self != Self::Off,
            ready_for_sync: matches!(self, Self::NeedsFilter | Self::Ready),
        }
    }
}

/// The step of the Gmail setup the student is on, while forwarding isn't on yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum SetupStep {
    /// Add the address in Gmail; Gmail's confirmation hasn't reached it.
    AddAddress,
    /// Confirm the forwarding in Gmail: its confirmation arrived and its link wasn't opened.
    Confirm,
    /// Create the filter.
    Filter,
    /// Kept from before; reconnects once signed in, with nothing to do in Gmail.
    Rejoining,
}

/// Something worth a look on a working address. It never changes the state: VTOP may not send
/// an OTP for weeks, so nothing waits for one.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum ForwardingHint {
    /// The student typed an OTP by hand at `at` (unix seconds) and none was forwarded since:
    /// the filter may not be forwarding.
    TypedOtp { at: i64 },
}

/// [`PROGRESS_FILE`]: what the student did in the sheet, for the address `id`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Progress {
    pub(crate) id: String,
    /// The `sent_at` of the confirmation whose link the student opened.
    #[serde(default)]
    pub(crate) confirm_opened_at: Option<i64>,
    #[serde(default)]
    pub(crate) typed_otp_at: Option<i64>,
    /// The typed OTP whose hint the student dismissed.
    #[serde(default)]
    pub(crate) dismissed_at: Option<i64>,
    /// The `sent_at` of the confirmation the student set aside (another Gmail's, say), so it
    /// stops holding the sheet at Confirm.
    #[serde(default)]
    pub(crate) ignored_confirm_at: Option<i64>,
    /// [`Setup::Active`]'s newer confirmation: here, as `forwarding.json` refuses new fields.
    #[serde(default)]
    newer_confirmation: Option<StoredConfirmation>,
}

impl Progress {
    /// `confirmation` still asks the student to act: not opened, nor set aside.
    fn shows(&self, confirmation: &GmailConfirmation) -> bool {
        let at = Some(confirmation.sent_at);
        at > self.confirm_opened_at && at > self.ignored_confirm_at
    }
}

/// This phone's forwarding address and how far its setup got, for the app.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum Forwarding {
    /// No address on this phone.
    Off {
        /// What the Gmail filter matches in From.
        sender: String,
        readiness: ForwardingReadiness,
        uses: ForwardingUses,
    },
    /// An address, not finished setting up in Gmail yet (or kept from v2 and not rejoined).
    Waiting {
        address: String,
        sender: String,
        /// The latest Gmail confirmation that arrived.
        confirmation: Option<GmailConfirmation>,
        /// Unix seconds of the latest forwarded mail of either kind.
        last_mail_at: Option<i64>,
        readiness: ForwardingReadiness,
        uses: ForwardingUses,
        step: SetupStep,
        /// The student's college mail from their saved profile, where VTOP sends OTPs.
        college_mail: Option<String>,
    },
    /// Forwarding is set up: an OTP came through, or the student marked setup done after
    /// Gmail's confirmation arrived.
    On {
        address: String,
        sender: String,
        /// Unix seconds of the latest forwarded OTP; None when marked done before one came.
        last_otp_at: Option<i64>,
        last_mail_at: Option<i64>,
        readiness: ForwardingReadiness,
        uses: ForwardingUses,
        hint: Option<ForwardingHint>,
        /// A Gmail confirmation newer than every mail before it (Gmail asked again, perhaps for
        /// another Gmail), not opened or set aside yet.
        confirmation: Option<GmailConfirmation>,
        college_mail: Option<String>,
    },
}

/// Where this phone's address lives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Mailbox {
    /// The server the address lives on.
    pub(crate) server: String,
    pub(crate) id: String,
    pub(crate) address: String,
}

/// How far an address's Gmail setup got.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Setup {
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
    const NEW: Self = Self::Waiting {
        confirmation: None,
        last_mail_at: None,
    };

    /// An OTP sent at `at` reached the address. A confirmation sent after it still asks for a
    /// look: the server's `lastOtpAt` may be from long before Gmail asked again.
    fn otp_at(self, at: i64) -> Self {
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
    fn confirmed_at(self, at: i64) -> Self {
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
    fn mail(self, payload: &Payload) -> Self {
        let Payload::GmailConfirm {
            code,
            link,
            requester,
            sent_at,
        } = payload
        else {
            return self.otp_at(payload.sent_at());
        };
        let incoming = GmailConfirmation {
            confirm_by: ConfirmBy::parse(code.clone(), link.as_deref()),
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

    fn readiness(&self) -> ForwardingReadiness {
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
    fn mark_done(self) -> Self {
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

/// This phone's address (`forwarding.json`, as [`Stored`]).
#[derive(Debug, Clone, PartialEq, Eq)]
enum MailboxState {
    Off,
    /// Kept from the v2 edge, or from before the student stopped sharing their registration
    /// number (which signs this install out of the server): this install isn't on the address
    /// as the server knows it, so nothing is forwarded to it until [`Core::keep_forwarding`]
    /// proves the student and rejoins. `kept` is the setup it goes back to.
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
    fn mailbox(&self) -> Option<&Mailbox> {
        match self {
            Self::Off => None,
            Self::NeedsRejoin { mailbox, .. } | Self::Joined { mailbox, .. } => Some(mailbox),
        }
    }

    fn id(&self) -> Option<&str> {
        self.mailbox().map(|mailbox| mailbox.id.as_str())
    }

    /// The confirmation the sheet may show: the setup's while waiting, a newer one once on.
    fn confirmation(&self) -> Option<&GmailConfirmation> {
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
    fn newer_confirmation(&self) -> Option<StoredConfirmation> {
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
    fn with_newer_confirmation(self, newer: Option<StoredConfirmation>) -> Self {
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

    fn readiness(&self) -> ForwardingReadiness {
        match self {
            Self::Off => ForwardingReadiness::Off,
            // Nothing reaches this install until it rejoins.
            Self::NeedsRejoin { .. } => ForwardingReadiness::NeedsConfirmation,
            Self::Joined { setup, .. } => setup.readiness(),
        }
    }

    /// `next` applied to the setup of the address `id`, if it is still this phone's.
    fn with_setup(self, id: &str, next: impl FnOnce(Setup) -> Setup) -> Self {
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

    /// Off the address on the server (signed out of it there), keeping the address and its
    /// setup to rejoin.
    fn unjoined(self) -> Self {
        match self {
            Self::Joined { mailbox, setup } => Self::NeedsRejoin {
                mailbox,
                kept: setup,
            },
            other => other,
        }
    }

    /// On `to` after the server rejoined this phone, which was on `from`; None when it isn't on
    /// `from` any more (turned off or signed out meanwhile).
    fn rejoined(&self, from: &str, to: Mailbox) -> Option<Self> {
        let (Self::NeedsRejoin {
            mailbox,
            kept: setup,
        }
        | Self::Joined { mailbox, setup }) = self
        else {
            return None;
        };
        if mailbox.id != from {
            return None;
        }
        // The student's account holds another address: mail goes there now, so its Gmail setup
        // has to be checked again (and the old one's times don't apply).
        let setup = if to.id == mailbox.id {
            setup.clone()
        } else {
            warn!("rejoined a different address");
            Setup::NEW
        };
        Some(Self::Joined { mailbox: to, setup })
    }

    /// The file for this state; None for [`MailboxState::Off`], which has none.
    fn stored(&self) -> Option<Stored> {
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
            // The newer confirmation goes in the progress file ([`Core::store_mailbox`]).
            Setup::Active {
                last_mail_at,
                last_otp_at,
                ..
            } => (true, *last_mail_at, *last_otp_at, None),
        };
        Some(Stored {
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
struct Stored {
    server: String,
    id: String,
    address: String,
    /// From v2, where the student's first address claimed its owner hash. Unused, and read only
    /// so a file a v2 install wrote still parses (unknown fields are refused).
    #[serde(default, skip_serializing)]
    owner_claimed: bool,
    #[serde(default)]
    joined: bool,
    #[serde(default)]
    ready: bool,
    #[serde(default)]
    last_mail_at: Option<i64>,
    #[serde(default)]
    last_otp_at: Option<i64>,
    #[serde(default)]
    confirmation: Option<StoredConfirmation>,
}

impl TryFrom<Stored> for MailboxState {
    type Error = &'static str;

    fn try_from(stored: Stored) -> Result<Self, Self::Error> {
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
            // file ([`Core::mailbox_state`]).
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

/// What a box holds (the edge's `Payload` in `edge/src/mail.ts`).
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Payload {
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

impl Payload {
    fn sent_at(&self) -> i64 {
        match self {
            Self::Otp { sent_at, .. } | Self::GmailConfirm { sent_at, .. } => *sent_at,
        }
    }

    fn kind(&self) -> &'static str {
        match self {
            Self::Otp { .. } => "otp",
            Self::GmailConfirm { .. } => "gmail_confirm",
        }
    }

    /// A six-digit OTP sent no earlier than `since` (minus `slack`).
    fn otp_since(&self, since: i64, slack: i64) -> Option<&str> {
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

/// Opens a box sealed to this install's seal key for mailbox `id`; the reason it couldn't is
/// logged, never the content.
fn open(seal_secret: &str, id: &str, sealed: &str) -> Option<Payload> {
    let plaintext = mail_seal::open(seal_secret, id, sealed)
        .inspect_err(|error| warn!(?error, "forwarded box not opened"))
        .ok()?;
    serde_json::from_slice(&plaintext)
        .inspect_err(|_| warn!("forwarded box holds an unknown payload"))
        .ok()
}

fn string(body: &Value, key: &str) -> Result<String, CoreError> {
    body[key]
        .as_str()
        .map(str::to_string)
        .ok_or_else(|| CoreError::Other {
            reason: "The server sent an unexpected answer.".into(),
        })
}

/// Mail forwarding calls; each takes the caller's flow id first.
#[uniffi::export]
impl Core {
    /// This phone's forwarding address and how far its setup got. No network.
    pub fn forwarding_status(&self, flow: String) -> Forwarding {
        traced_sync("forwarding_status", &flow, || Ok(self.forwarding_view()))
            .unwrap_or_else(|_| view(&MailboxState::Off))
    }

    /// Gives this phone a forwarding address. A student who already has one (made on another
    /// phone) joins it, so their Gmail filter keeps working; otherwise a new address is made for
    /// them. Does nothing when this phone already has one.
    pub async fn set_up_forwarding(&self, flow: String) -> Result<Forwarding, CoreError> {
        traced("set_up_forwarding", &flow, async {
            let slot = self.current()?;
            // The demo account has no address to forward to.
            crate::demo::refuse(&slot.read().await.account)?;
            // A signed-out student's address first, as it may be the one this sign-in joins.
            self.leave_queued(&flow).await;
            if self.mailbox_state() != MailboxState::Off {
                info!("already set up");
                return Ok(self.forwarding_view());
            }
            let server = self.forwarding_server();
            let action = "Set up mail forwarding";
            let body = self
                .account_call(
                    &flow,
                    Kind::Mutation,
                    "mail:register",
                    action,
                    true,
                    json!({}),
                )
                .await??;
            let mailbox = Mailbox {
                server,
                id: string(&body, "id")?,
                address: string(&body, "address")?,
            };
            self.save_new_mailbox(&slot, mailbox)?;
            Ok(self.forwarding_view())
        })
        .await
    }

    /// Pulls the latest forwarded mail (the server keeps it 5 minutes): Gmail's confirmation while
    /// setting up, or an OTP.
    pub async fn check_forwarding(&self, flow: String) -> Result<Forwarding, CoreError> {
        traced("check_forwarding", &flow, async {
            // Kept to rejoin (the student shared their regno again since): the student asked,
            // so it may prove who they are.
            if matches!(self.mailbox_state(), MailboxState::NeedsRejoin { .. })
                && self.identity_shared().await
                && self.rejoin_kept(&flow, true).await? == Rejoined::NoAddress
            {
                return Err(CoreError::ForwardingOff {
                    kind: ForwardingOffKind::AddressDeleted,
                    reason: "Your forwarding address no longer exists. Set it up again.".into(),
                });
            }
            self.pull(&flow).await?;
            Ok(self.forwarding_view())
        })
        .await
    }

    /// Marks forwarding set up once Gmail's confirmation has reached the address: VTOP doesn't
    /// send an OTP on every sign-in, so the app can't verify the Gmail filter right away. Does
    /// nothing before confirmation (or without an address). No network.
    pub fn mark_forwarding_done(&self, flow: String) -> Forwarding {
        traced_sync("mark_forwarding_done", &flow, || {
            self.update_mailbox(|state| match state {
                // Gmail's confirmation isn't opened yet: forwarding can't work before it is.
                MailboxState::Joined { .. }
                    if matches!(
                        view_with(&state, &self.progress()),
                        Forwarding::Waiting {
                            step: SetupStep::Confirm,
                            ..
                        }
                    ) =>
                {
                    info!("not marked done: confirmation not opened");
                    state
                }
                MailboxState::Joined { mailbox, setup } => {
                    let setup = setup.mark_done();
                    if matches!(setup, Setup::Active { .. }) {
                        info!("forwarding marked done");
                    }
                    MailboxState::Joined { mailbox, setup }
                }
                // Not rejoined yet: nothing reaches this install to mark done over.
                other => other,
            });
            Ok(self.forwarding_view())
        })
        .unwrap_or_else(|_| view(&MailboxState::Off))
    }

    /// The student opened Gmail's confirm link (from the sheet or the notification): Gmail
    /// sends nothing after the click, so this moves the sheet on to the filter. No network.
    pub fn opened_forwarding_confirm(&self, flow: String) -> Forwarding {
        traced_sync("opened_forwarding_confirm", &flow, || {
            self.update_progress(|state, progress| {
                if let Some(confirmation) = state.confirmation() {
                    progress.confirm_opened_at =
                        progress.confirm_opened_at.max(Some(confirmation.sent_at));
                    info!("confirm link opened");
                }
            });
            Ok(self.forwarding_view())
        })
        .unwrap_or_else(|_| view(&MailboxState::Off))
    }

    /// Sets the shown Gmail confirmation aside (another Gmail asked, say), so it stops holding
    /// the sheet at Confirm; a later one shows again. No network.
    pub fn ignore_forwarding_confirm(&self, flow: String) -> Forwarding {
        traced_sync("ignore_forwarding_confirm", &flow, || {
            self.update_progress(|state, progress| {
                if let Some(confirmation) = state.confirmation() {
                    progress.ignored_confirm_at =
                        progress.ignored_confirm_at.max(Some(confirmation.sent_at));
                    info!("confirmation set aside");
                }
            });
            Ok(self.forwarding_view())
        })
        .unwrap_or_else(|_| view(&MailboxState::Off))
    }

    /// VTOP took an OTP the student typed for the round VTOP issued at `at` (unix seconds,
    /// VTOP's clock) while forwarding was on: the sheet suggests a look at the filter until an
    /// OTP of that round or a later one is forwarded. Changes nothing else. No network.
    pub fn note_typed_otp(&self, flow: String, at: i64) -> Forwarding {
        traced_sync("note_typed_otp", &flow, || {
            self.update_progress(|state, progress| {
                // No time from VTOP; and a round older than one noted says nothing new.
                if at > 0
                    && let MailboxState::Joined {
                        setup: Setup::Active { .. },
                        ..
                    } = state
                {
                    progress.typed_otp_at = progress.typed_otp_at.max(Some(at));
                    info!("typed otp noted");
                }
            });
            Ok(self.forwarding_view())
        })
        .unwrap_or_else(|_| view(&MailboxState::Off))
    }

    /// Hides the typed-OTP hint until the student types another OTP. No network.
    pub fn dismiss_forwarding_hint(&self, flow: String) -> Forwarding {
        traced_sync("dismiss_forwarding_hint", &flow, || {
            self.update_progress(|_, progress| {
                progress.dismissed_at = progress.dismissed_at.max(progress.typed_otp_at);
                info!("hint dismissed");
            });
            Ok(self.forwarding_view())
        })
        .unwrap_or_else(|_| view(&MailboxState::Off))
    }

    /// The forwarded OTP for the pending challenge (sent after VTOP's time for it), else one
    /// sent since `since` (unix seconds, the phone's clock), if one is in the inbox; for the OTP
    /// prompt, which calls it every few seconds. Never logs the code.
    pub async fn fetch_forwarded_otp(
        &self,
        flow: String,
        since: i64,
    ) -> Result<Option<String>, CoreError> {
        traced("fetch_forwarded_otp", &flow, async {
            let pending = match self.current() {
                Ok(slot) => slot.read().await.client.otp_issued_at(),
                Err(_) => None,
            };
            let (since, slack) = match pending {
                Some(issued_at) => (issued_at as i64, VTOP_SLACK_SECS),
                None => (since, CLOCK_SKEW_SECS),
            };
            let payload = self.pull(&flow).await?;
            let code = payload.as_ref().and_then(|p| p.otp_since(since, slack));
            info!(found = code.is_some(), "forwarded otp");
            Ok(code.map(str::to_string))
        })
        .await
    }

    /// Takes this phone off its address and forgets it. The edge deletes the address when no
    /// other phone uses it; mail forwarded to it is rejected from then on.
    pub async fn turn_off_forwarding(&self, flow: String) -> Result<(), CoreError> {
        traced(
            "turn_off_forwarding",
            &flow,
            self.leave_forwarding(&flow, false),
        )
        .await
    }

    /// Rejoins an address kept from the v2 edge, proving who the student is once (the proof sends
    /// no cookie): the backfill kept the address, but mail is sealed only to the installs on it,
    /// so without this the OTPs stop after the update. Does nothing once joined, without an
    /// address, or for one on another server. Call it with a live session: after a sign-in, or
    /// when the app opens signed in.
    pub async fn keep_forwarding(&self, flow: String) -> Result<(), CoreError> {
        traced("keep_forwarding", &flow, async {
            // At an open nobody asked for forwarding: no sheet, only an answer given already.
            let prove = self.identity_shared().await;
            self.rejoin_kept(&flow, prove).await.map(drop)
        })
        .await
    }

    /// Takes this phone off the addresses a sign-out (or another student signing in) left
    /// behind. The edge keeps a student's address with no phone on it, for their next sign-in to
    /// join. Best effort: an address not left yet stays queued for the next call.
    pub async fn leave_old_forwarding(&self, flow: String) -> Result<(), CoreError> {
        traced("leave_old_forwarding", &flow, async {
            self.send_kept_sign_out(&flow).await;
            self.leave_with_identity(&flow).await;
            Ok(())
        })
        .await
    }
}

/// How [`Core::rejoin`] went.
#[derive(Debug, PartialEq, Eq)]
enum Rejoined {
    Joined,
    /// No identity to ask with, or forwarding changed meanwhile.
    Later,
    /// The student has no address.
    NoAddress,
}

impl Core {
    /// The saved address; Off without one (or with a file that doesn't read).
    fn mailbox_state(&self) -> MailboxState {
        let Some(stored) = self.read::<Stored>(FILE) else {
            return MailboxState::Off;
        };
        let state = MailboxState::try_from(stored).unwrap_or_else(|error| {
            warn!(error, "forwarding.json not used");
            MailboxState::Off
        });
        let progress = self.progress();
        let newer = (state.id() == Some(progress.id.as_str()))
            .then_some(progress.newer_confirmation)
            .flatten();
        state.with_newer_confirmation(newer)
    }

    /// Saves `state`; Off removes the file. The caller holds the forwarding lock (`Locks::forwarding`).
    fn store_mailbox(&self, state: &MailboxState) {
        let Some(stored) = state.stored() else {
            self.remove_file(FILE);
            self.remove_file(PROGRESS_FILE);
            return;
        };
        self.write(FILE, &stored);
        let newer = state.newer_confirmation();
        let mut progress = self.progress();
        if progress.id != stored.id {
            if newer.is_none() {
                return;
            }
            progress = Progress {
                id: stored.id,
                ..Progress::default()
            };
        }
        if progress.newer_confirmation != newer {
            progress.newer_confirmation = newer;
            self.write(PROGRESS_FILE, &progress);
        }
    }

    /// Rejoins the address kept to rejoin ([`MailboxState::NeedsRejoin`]), proving who the
    /// student is with `prove`. Nothing once joined, without an address, or for one on another
    /// server. Forgotten when the student has no address any more: nothing forwards to it.
    async fn rejoin_kept(&self, flow: &str, prove: bool) -> Result<Rejoined, CoreError> {
        let MailboxState::NeedsRejoin { mailbox, .. } = self.mailbox_state() else {
            return Ok(Rejoined::Later);
        };
        if mailbox.server != self.forwarding_server() {
            return Ok(Rejoined::Later);
        }
        let outcome = self.rejoin(flow, &mailbox.id, false, prove).await?;
        if outcome == Rejoined::NoAddress {
            self.forget_forwarding(&mailbox.id);
        }
        Ok(outcome)
    }

    /// The saved state through `next`, under the forwarding lock; written only when it changed.
    fn update_mailbox(&self, next: impl FnOnce(MailboxState) -> MailboxState) -> MailboxState {
        let _lock = self
            .shared
            .locks
            .forwarding
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let before = self.mailbox_state();
        let after = next(before.clone());
        if after != before {
            self.store_mailbox(&after);
        }
        after
    }

    /// Saves the address `mail:register` gave while `slot` was signed in, unless this phone got
    /// one meanwhile.
    fn save_new_mailbox(&self, slot: &Arc<Slot>, mailbox: Mailbox) -> Result<(), CoreError> {
        let _lock = self
            .shared
            .locks
            .forwarding
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if !self.is_current(slot) {
            // Signed out (or another student signed in) during the call: this install is on the
            // address now, and the next student mustn't get its OTPs.
            info!("signed out while setting up: address queued to leave");
            self.queue_leave_of(&mailbox);
            return Err(CoreError::NotSignedIn);
        }
        if self.mailbox_state() != MailboxState::Off {
            info!("set up meanwhile");
            return Ok(());
        }
        // A progress file left for this id (a crash, or an older app) isn't this setup's.
        self.remove_file(PROGRESS_FILE);
        // Even a joined address may never have been confirmed in Gmail: the next pull brings
        // Gmail's confirmation or the latest OTP, which tells.
        self.store_mailbox(&MailboxState::Joined {
            mailbox,
            setup: Setup::NEW,
        });
        info!("forwarding address set up");
        Ok(())
    }

    /// Joins the student's address from this install, which was on `from`, with the identity it
    /// has. With `prove`, an install with none proves who the
    /// student is first (the proof sends no cookie, so nothing is asked); without, it waits for
    /// an identity. `mail:join` never makes an address: one deleted elsewhere stays deleted.
    /// `joined`: this install was on `from` as the server knew it, so the server can tell a
    /// phone removed from it on purpose (no rejoin) from one whose address moved.
    async fn rejoin(
        &self,
        flow: &str,
        from: &str,
        joined: bool,
        prove: bool,
    ) -> Result<Rejoined, CoreError> {
        let args = if joined {
            json!({ "fromId": from })
        } else {
            json!({})
        };
        let body = match self
            .account_call(
                flow,
                Kind::Mutation,
                "mail:join",
                "Keep mail forwarding",
                prove,
                args,
            )
            .await
        {
            Ok(answer) => answer?,
            Err(CoreError::ConsentDenied | CoreError::NotSignedIn | CoreError::RegnoNotShared) => {
                info!("no identity yet: rejoined later");
                return Ok(Rejoined::Later);
            }
            Err(error) => return Err(error),
        };
        if body.is_null() {
            info!("the student has no address any more");
            return Ok(Rejoined::NoAddress);
        }
        let to = Mailbox {
            server: self.forwarding_server(),
            id: string(&body, "id")?,
            address: string(&body, "address")?,
        };
        let mut joined = false;
        self.update_mailbox(|state| match state.rejoined(from, to) {
            Some(next) => {
                joined = true;
                next
            }
            None => state,
        });
        if joined {
            info!("forwarding address rejoined");
            Ok(Rejoined::Joined)
        } else {
            info!("forwarding changed meanwhile, not rejoined");
            Ok(Rejoined::Later)
        }
    }

    /// Queues this phone's address to be left; called before the student's files are forgotten.
    pub(crate) fn queue_leave(&self) {
        // Not while a setup saves the address: it would be saved after this and then forgotten.
        let _lock = self
            .shared
            .locks
            .forwarding
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(mailbox) = self.mailbox_state().mailbox() {
            self.queue_leave_of(mailbox);
        }
    }

    /// Queues `mailbox` to be left.
    fn queue_leave_of(&self, mailbox: &Mailbox) {
        let _lock = self
            .shared
            .locks
            .forwarding_leave
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let mut queue = self.read::<Vec<Leave>>(LEAVE_FILE).unwrap_or_default();
        if !queue.iter().any(|leave| leave.id == mailbox.id) {
            queue.push(Leave {
                server: mailbox.server.clone(),
                id: mailbox.id.clone(),
            });
            self.write(LEAVE_FILE, &queue);
            info!("address queued to leave");
        }
    }

    /// [`Core::leave_queued`] as the student this install proved to be, never proving.
    pub(crate) async fn leave_with_identity(&self, flow: &str) {
        match self
            .identity(flow, "Leave an old forwarding address", false)
            .await
        {
            // A new identity already left them.
            Ok(()) => self.leave_queued(flow).await,
            Err(error) => info!(%error, "old addresses wait for an identity"),
        }
    }

    /// Leaves the queued addresses with the JWT already set; one that fails stays queued.
    pub(crate) async fn leave_queued(&self, flow: &str) {
        let queue = self.read::<Vec<Leave>>(LEAVE_FILE).unwrap_or_default();
        let mut done = Vec::new();
        for leave in queue {
            // Joined again since: this phone uses it. Read for each, as a sign-in may rejoin one
            // while earlier ones are left.
            if self.mailbox_state().id() == Some(leave.id.as_str()) {
                done.push(leave);
                continue;
            }
            let body = json!({ "id": leave.id });
            // One on another server (the v2 edge) can't be reached from here any more.
            if leave.server != self.forwarding_server() {
                info!("old address on another server dropped");
                done.push(leave);
                continue;
            }
            match self
                .jwt_call(flow, Kind::Mutation, "mail:leave", body)
                .await
            {
                Ok(_) => info!("left an old address"),
                Err(error) if error.is(&ServerCode::MailboxNotFound) => {
                    info!("old address already gone");
                }
                // Offline, or no identity yet: tried again later.
                Err(error) => {
                    warn!(code = error.code(), "old address not left yet");
                    continue;
                }
            }
            done.push(leave);
        }
        if done.is_empty() {
            return;
        }
        let _lock = self
            .shared
            .locks
            .forwarding_leave
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let mut queue = self.read::<Vec<Leave>>(LEAVE_FILE).unwrap_or_default();
        queue.retain(|leave| !done.contains(leave));
        if queue.is_empty() {
            #[expect(
                clippy::let_underscore_must_use,
                reason = "a file already gone is the goal"
            )]
            let _ = fs::remove_file(self.at(LEAVE_FILE));
        } else {
            self.write(LEAVE_FILE, &queue);
        }
    }

    /// The address is kept to rejoin: the server doesn't know this install on it yet.
    pub(crate) fn forwarding_rejoining(&self) -> bool {
        matches!(self.mailbox_state(), MailboxState::NeedsRejoin { .. })
    }

    /// Promotes a `NeedsRejoin` address `id` to `Joined` (keeping its setup) once the server
    /// answers a call for it, proving this install is already on it.
    pub(crate) fn promote_joined(&self, id: &str) {
        self.update_mailbox(|state| match state {
            MailboxState::NeedsRejoin { mailbox, kept } if mailbox.id == id => {
                info!("on the address: rejoined");
                MailboxState::Joined {
                    mailbox,
                    setup: kept,
                }
            }
            other => other,
        });
    }

    /// This phone's address as `(server, mailbox id, address)`, if it has one.
    pub(crate) fn saved_mailbox(&self) -> Option<(String, String, String)> {
        self.mailbox_state().mailbox().map(|mailbox| {
            (
                mailbox.server.clone(),
                mailbox.id.clone(),
                mailbox.address.clone(),
            )
        })
    }

    /// Takes this phone off its address (deleting it for every phone with `everywhere`) and
    /// forgets it here.
    pub(crate) async fn leave_forwarding(
        &self,
        flow: &str,
        everywhere: bool,
    ) -> Result<(), CoreError> {
        let state = self.mailbox_state();
        let Some(id) = state.id().map(str::to_string) else {
            return Ok(());
        };
        let rejoining = matches!(state, MailboxState::NeedsRejoin { .. });
        let body = json!({ "id": id, "everywhere": everywhere });
        match self
            .device_call(flow, Kind::Mutation, "mail:remove", body)
            .await
        {
            Ok(_) => info!(everywhere, "left the address"),
            // Removed on another phone: the server took it off every address already.
            // (`MailboxNotFound`: the edge no longer knows the address; `DeviceRemoved`: this
            // install was removed on the server, which took it off every address.)
            Err(error)
                if error.is(&ServerCode::MailboxNotFound)
                    || error.is(&ServerCode::DeviceRemoved) =>
            {
                info!(code = error.code(), "address already gone");
            }
            // Kept to rejoin with no identity (the regno no longer shared): this install isn't
            // on the address as the server knows it, so leaving is only forgetting it here.
            // Deleting it everywhere needs the server.
            Err(error) if rejoining && !everywhere && error.is(&ServerCode::Unauthenticated) => {
                info!("not on the address: forgotten here");
            }
            Err(error) => return Err(error.into()),
        }
        self.forget_forwarding(&id);
        Ok(())
    }

    fn forwarding_view(&self) -> Forwarding {
        let mut forwarding = view_with(&self.mailbox_state(), &self.progress());
        let profile = self.read_kept::<StudentProfile>(&format!("{PAGES}/{}", spec::PROFILE.file));
        let mail = profile
            .as_ref()
            .map(|profile| profile.vit_email.trim().to_string())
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
                    let regno = self.mail_regno(profile.as_ref());
                    confirmation.from = confirm_from(
                        confirmation.requester.as_deref(),
                        regno.as_deref(),
                        profile.as_ref(),
                    );
                }
                *college_mail = mail;
            }
        }
        forwarding
    }

    /// The regno the college mail is named after, as VTOP gave it: saved with the account, in
    /// the saved session, on the saved profile, or in this install's server identity. Never
    /// the username, which can be something else. Read without opening the Keystore, as the
    /// status is read often.
    fn mail_regno(&self, profile: Option<&StudentProfile>) -> Option<String> {
        /// The regno fields of `account.json` and `session.json`, with whose they are.
        #[derive(Deserialize)]
        struct Named {
            username: String,
            #[serde(default)]
            registration_number: Option<String>,
        }
        let username = self.student()?;
        let account = self.read::<Named>(crate::ACCOUNT);
        // Another student is signing in (awaiting OTP) over the saved one: disk files and the
        // refresh token still belong to the saved student, not this one.
        if account
            .as_ref()
            .is_some_and(|saved| !saved.username.eq_ignore_ascii_case(&username))
        {
            return None;
        }
        let session = self
            .read::<Named>(crate::SESSION)
            .filter(|named| named.username.eq_ignore_ascii_case(&username))
            .and_then(|named| named.registration_number);
        fn normalize(url: &str) -> &str {
            url.trim().trim_end_matches('/')
        }
        let server = self.forwarding_server();
        let is_demo = username.eq_ignore_ascii_case(crate::demo::USERNAME);
        let refresh = self
            .device()
            .refresh
            .filter(|refresh| {
                normalize(&refresh.server) == normalize(&server)
                    && (is_demo || !refresh.regno.eq_ignore_ascii_case(crate::demo::USERNAME))
            })
            .map(|refresh| refresh.regno);
        [
            account.and_then(|saved| saved.registration_number),
            session,
            profile.map(|profile| profile.registration_number.clone()),
            refresh,
        ]
        .into_iter()
        .flatten()
        .map(|regno| regno.trim().to_string())
        .find(|regno| !regno.is_empty())
    }

    /// [`PROGRESS_FILE`]; empty without one.
    fn progress(&self) -> Progress {
        self.read::<Progress>(PROGRESS_FILE).unwrap_or_default()
    }

    /// The sheet's progress for this phone's address through `next`, under the forwarding
    /// lock; nothing without an address.
    fn update_progress(&self, next: impl FnOnce(&MailboxState, &mut Progress)) {
        let _lock = self
            .shared
            .locks
            .forwarding
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let state = self.mailbox_state();
        let Some(id) = state.id() else {
            return;
        };
        let mut progress = self.progress();
        if progress.id != id {
            progress = Progress {
                id: id.to_string(),
                ..Progress::default()
            };
        }
        let before = progress.clone();
        next(&state, &mut progress);
        if progress != before {
            self.write(PROGRESS_FILE, &progress);
        }
    }

    /// The latest box in this phone's inbox, opened and recorded; None without an address, a
    /// box, or one that opens. An address the edge no longer knows is forgotten here.
    async fn pull(&self, flow: &str) -> Result<Option<Payload>, CoreError> {
        let mut rejoined = false;
        loop {
            let state = self.mailbox_state();
            let joined = matches!(state, MailboxState::Joined { .. });
            let Some(id) = state.id().map(str::to_string) else {
                return Err(CoreError::ForwardingOff {
                    kind: ForwardingOffKind::NotSetUp,
                    reason: "Mail forwarding is off.".into(),
                });
            };
            let body = json!({ "id": id });
            // While the inbox is watched (an OTP wait) the client answers this from that
            // subscription, with no trip to the server.
            let error = match self
                .device_call(flow, Kind::Query, "mail:inbox", body)
                .await
            {
                Ok(inbox) => {
                    // The server knows this install on the address: it's joined, whatever
                    // the file said.
                    if !joined {
                        self.promote_joined(&id);
                    }
                    return Ok(self.open_inbox(&id, &inbox));
                }
                Err(error) => error,
            };
            return Err(match error.server_code() {
                // Not on this address (any more): kept from v2 and not rejoined yet, or the
                // server moved the student's phones to their old address. Joined where the
                // student's address is, then read there; forgotten only when they have none
                // (deleted, or this phone was removed from it on purpose), never while it can't
                // be asked.
                Some(ServerCode::MailboxNotFound) if !rejoined => {
                    match Box::pin(self.rejoin(flow, &id, joined, false)).await {
                        Ok(Rejoined::Joined) => {
                            rejoined = true;
                            continue;
                        }
                        Ok(Rejoined::Later) => CoreError::ForwardingOff {
                            kind: ForwardingOffKind::NeedsSignIn,
                            reason: "Mail forwarding reconnects once you're signed in.".into(),
                        },
                        Ok(Rejoined::NoAddress) => {
                            self.forget_forwarding(&id);
                            CoreError::ForwardingOff {
                                kind: ForwardingOffKind::AddressDeleted,
                                reason:
                                    "Your forwarding address no longer exists. Set it up again."
                                        .into(),
                            }
                        }
                        Err(error) => error,
                    }
                }
                // Rejoined, and the server still doesn't know this install on the address.
                Some(ServerCode::MailboxNotFound) => CoreError::Other {
                    reason: "Mail forwarding reconnected. Try again.".into(),
                },
                // No identity on this install yet (updated from v2 without a live account
                // token): the app proves and rejoins once signed in (`keep_forwarding`).
                Some(ServerCode::Unauthenticated) => CoreError::ForwardingOff {
                    kind: ForwardingOffKind::NeedsSignIn,
                    reason: "Mail forwarding reconnects once you're signed in.".into(),
                },
                // This install was removed on the server, which took it off every address.
                Some(ServerCode::DeviceRemoved) => {
                    self.forget_forwarding(&id);
                    CoreError::ForwardingOff {
                        kind: ForwardingOffKind::DeviceRemoved,
                        reason: "This phone was removed from your account. Sign in again.".into(),
                    }
                }
                _ => error.into(),
            });
        }
    }

    /// Opens and records `mail:inbox`'s answer for the address `id`: the latest box, if one
    /// opens.
    fn open_inbox(&self, id: &str, inbox: &Value) -> Option<Payload> {
        let seal_secret = &self.device().seal_secret;
        // Kept by the server since setup, for a phone that joined after Gmail sent it.
        if let Some(sealed) = inbox
            .get("confirmation")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            && let Some(confirmation) = open(seal_secret, id, sealed)
        {
            debug!("gmail confirmation kept on the edge");
            self.record(id, &confirmation);
        }
        let payload = inbox
            .get("sealed")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .and_then(|sealed| open(seal_secret, id, sealed));
        if let Some(payload) = &payload {
            info!(
                kind = payload.kind(),
                sent_at = payload.sent_at(),
                "forwarded mail"
            );
            self.record(id, payload);
        } else {
            debug!("inbox empty");
        }
        // After both sealed boxes: a time raised first would make a newer confirmation look old.
        if let Some(at) = inbox.get("confirmedAt").and_then(Value::as_i64) {
            self.update_mailbox(|state| state.with_setup(id, |setup| setup.confirmed_at(at)));
        }
        if let Some(at) = inbox.get("lastOtpAt").and_then(Value::as_i64) {
            self.update_mailbox(|state| state.with_setup(id, |setup| setup.otp_at(at)));
        }
        payload
    }

    /// Notes that `payload` reached the address `id` (if it is still this phone's).
    fn record(&self, id: &str, payload: &Payload) {
        self.update_mailbox(|state| state.with_setup(id, |setup| setup.mail(payload)));
    }

    /// Forgets this phone's address, whichever it is: the server deleted it with the account.
    /// This install is signed out of the server, the student's account and address staying:
    /// the address is kept to rejoin once they share their registration number again.
    pub(crate) fn unjoin_forwarding(&self) {
        let state = self.update_mailbox(MailboxState::unjoined);
        if matches!(state, MailboxState::NeedsRejoin { .. }) {
            info!("forwarding kept to rejoin");
        }
    }

    pub(crate) fn forget_any_forwarding(&self) {
        if let Some(id) = self.mailbox_state().id() {
            self.forget_forwarding(id);
        }
    }

    pub(crate) fn forget_forwarding(&self, id: &str) {
        self.update_mailbox(|state| {
            if state.id() == Some(id) {
                info!("forwarding forgotten");
                MailboxState::Off
            } else {
                state
            }
        });
    }
}

fn view(state: &MailboxState) -> Forwarding {
    view_with(state, &Progress::default())
}

/// `state` for the app, with what the student did in the sheet (`progress`, counted only for
/// this address). The college mail is filled in by [`Core::forwarding_view`].
fn view_with(state: &MailboxState, progress: &Progress) -> Forwarding {
    let none = Progress::default();
    let progress = if state.id() == Some(progress.id.as_str()) {
        progress
    } else {
        &none
    };
    let sender = VTOP_SENDER.to_string();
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

mod sheet;

#[cfg(test)]
mod tests;
