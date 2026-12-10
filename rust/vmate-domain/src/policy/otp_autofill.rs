//! OTP auto-fill rules, with no I/O. One source is in use at a time ([`AutofillState`]): the
//! student picks mail forwarding or Gmail, and only that one fills in the code; the other keeps
//! its setup but is never read. With nobody watching (background sync), [`Solve`] gets VTOP's
//! code accepted from it: it pulls every few seconds until the code expires and submits each new
//! one; when none came (VTOP mails late at times) it asks once for a new code and waits its full
//! lifetime too. `vmate-core`'s `otp_autofill.rs` drives it.

use std::collections::HashSet;
use std::fmt;

use super::problem::ForwardingOffKind;
use super::settings_rows::OtpSource;
use super::sync_health::PauseReason;
use crate::forwarding::ForwardingUses;
use crate::gmail::GmailAccount;

/// How long a code stays good, in seconds. Assumed: VTOP's mail and pages don't say.
pub const OTP_LIFETIME_S: u64 = 180;
/// Mail from this long before the code was issued counts, for the clocks.
pub const SINCE_SLACK_S: u64 = 30;
/// Between two pulls in the background.
const PULL_EVERY_MS: u64 = 3_000;

/// Mail forwarding's readiness for OTP auto-fill and background sync.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum ForwardingAutofill {
    #[default]
    Off,
    /// Usable for interactive OTP auto-fill; waiting on confirmation/first OTP for background sync.
    AutofillOnly,
    /// Confirmed or received an OTP: usable for both interactive auto-fill and background sync.
    ReadyForSync,
}

/// Gmail BYOK's readiness for OTP auto-fill and background sync.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum GmailAutofill {
    #[default]
    Disconnected,
    /// Connected, but its OAuth grant ended and needs reconnecting.
    NeedsReconnect,
    /// Connected and ready to read OTP codes.
    Ready,
}

/// Snapshot of the student's auto-fill pick and both sources' current readiness.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct AutofillState {
    pub picked: Option<OtpSource>,
    pub forwarding: ForwardingAutofill,
    pub gmail: GmailAutofill,
}

impl AutofillState {
    /// Builds an [`AutofillState`] from the student's pick, forwarding uses, Gmail account, and
    /// whether the mail-forwarding feature flag is enabled.
    pub fn from_parts(
        picked: Option<OtpSource>,
        forwarding_uses: ForwardingUses,
        gmail: Option<&GmailAccount>,
        forwarding_enabled: bool,
    ) -> Self {
        let forwarding = if !forwarding_enabled {
            ForwardingAutofill::Off
        } else if forwarding_uses.ready_for_sync {
            ForwardingAutofill::ReadyForSync
        } else if forwarding_uses.usable_for_autofill {
            ForwardingAutofill::AutofillOnly
        } else {
            ForwardingAutofill::Off
        };
        let picked = if forwarding_enabled {
            picked
        } else {
            Some(OtpSource::Gmail)
        };
        let gmail = match gmail {
            None => GmailAutofill::Disconnected,
            Some(account) if account.needs_reconnect => GmailAutofill::NeedsReconnect,
            Some(_) => GmailAutofill::Ready,
        };
        Self {
            picked,
            forwarding,
            gmail,
        }
    }

    /// Whether Gmail is connected but needs reconnecting.
    pub const fn gmail_needs_reconnect(&self) -> bool {
        matches!(self.gmail, GmailAutofill::NeedsReconnect)
    }
}

#[cfg_attr(feature = "ffi", boltffi::data(impl))]
impl AutofillState {
    /// The active pick; before the student picks one, whichever is set up (forwarding first).
    pub fn selected(&self) -> OtpSource {
        self.picked.unwrap_or(
            if self.forwarding == ForwardingAutofill::Off
                && self.gmail != GmailAutofill::Disconnected
            {
                OtpSource::Gmail
            } else {
                OtpSource::Forwarding
            },
        )
    }

    /// Whether `source` can currently supply OTP codes.
    pub fn ready(&self, source: OtpSource) -> bool {
        match source {
            OtpSource::Forwarding => self.forwarding != ForwardingAutofill::Off,
            OtpSource::Gmail => self.gmail == GmailAutofill::Ready,
        }
    }

    /// The source the OTP prompt reads, or `None` when the selected source isn't set up or needs
    /// reconnecting.
    pub fn in_use(&self) -> Option<OtpSource> {
        let source = self.selected();
        self.ready(source).then_some(source)
    }

    /// Whether background sync can be enabled: OTP auto-fill is in use, and for mail forwarding,
    /// an OTP got through or Gmail's confirmation arrived.
    pub fn background_sync_available(&self) -> bool {
        match self.in_use() {
            None => false,
            Some(OtpSource::Forwarding) => self.forwarding == ForwardingAutofill::ReadyForSync,
            Some(OtpSource::Gmail) => true,
        }
    }

    /// Why background sync can't run, or None when it can.
    pub fn sync_blocked(&self) -> Option<PauseReason> {
        (!self.background_sync_available()).then(|| self.not_ready())
    }
}

impl AutofillState {
    /// Why no code can be filled in while nothing is in use.
    fn not_ready(&self) -> PauseReason {
        match self.selected() {
            OtpSource::Gmail => PauseReason::GmailReconnect,
            OtpSource::Forwarding => PauseReason::NotSetUp,
        }
    }
}

/// Why a pull found nothing to try.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PullFailure {
    /// Offline, or anything else worth another try.
    Retry,
    /// Gmail refused for good with `code`; `reconnect`: its grant ended.
    GmailRefused { code: String, reconnect: bool },
    /// The forwarding address is gone: nothing will come to it in this wait.
    ForwardingOff { kind: ForwardingOffKind },
}

#[derive(Clone, PartialEq, Eq)]
pub enum SolveEvent {
    /// A pull came back, with the code it found.
    Pulled {
        code: Option<String>,
    },
    PullFailed(PullFailure),
    Accepted,
    /// VTOP turned the code down.
    Rejected,
    /// The submit failed otherwise.
    SubmitFailed,
    /// The round's code expired before VTOP took one.
    Expired,
    /// VTOP mailed a new code at `sent_at` (None: signing in afresh needed none); it is `now`.
    Resent {
        sent_at: Option<u64>,
        now: u64,
    },
    ResendFailed,
}

impl fmt::Debug for SolveEvent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Pulled { code } => f
                .debug_struct("Pulled")
                .field("code", &code.as_ref().map(|_| "[REDACTED]"))
                .finish(),
            Self::PullFailed(failure) => f.debug_tuple("PullFailed").field(failure).finish(),
            Self::Accepted => f.write_str("Accepted"),
            Self::Rejected => f.write_str("Rejected"),
            Self::SubmitFailed => f.write_str("SubmitFailed"),
            Self::Expired => f.write_str("Expired"),
            Self::Resent { sent_at, now } => f
                .debug_struct("Resent")
                .field("sent_at", sent_at)
                .field("now", now)
                .finish(),
            Self::ResendFailed => f.write_str("ResendFailed"),
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub enum SolveEffect {
    /// After `after_ms`, look for a code mailed since `since` (unix seconds).
    Pull {
        since: u64,
        after_ms: u64,
    },
    Submit {
        code: String,
    },
    /// Ask VTOP for a new code.
    Resend,
    /// Finished: None when VTOP took a code, else why not.
    Done {
        why: Option<PauseReason>,
    },
}

impl fmt::Debug for SolveEffect {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Pull { since, after_ms } => f
                .debug_struct("Pull")
                .field("since", since)
                .field("after_ms", after_ms)
                .finish(),
            Self::Submit { .. } => f
                .debug_struct("Submit")
                .field("code", &"[REDACTED]")
                .finish(),
            Self::Resend => f.write_str("Resend"),
            Self::Done { why } => f.debug_struct("Done").field("why", why).finish(),
        }
    }
}

/// One background solve: the source in use, the code's round and the codes tried.
#[derive(Clone, PartialEq, Eq)]
pub struct Solve {
    source: OtpSource,
    /// When the round's code was mailed (unix seconds).
    issued_at: u64,
    resent: bool,
    /// Codes already submitted: a code VTOP turned down isn't sent again.
    tried: HashSet<String>,
}

impl fmt::Debug for Solve {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Solve")
            .field("source", &self.source)
            .field("issued_at", &self.issued_at)
            .field("resent", &self.resent)
            .field("tried_count", &self.tried.len())
            .finish()
    }
}

impl Solve {
    /// A solve for the code mailed at `issued_at` (unix seconds; None: `now`) with its first
    /// pull, or why it can't start (the pick isn't set up).
    pub fn start(
        state: &AutofillState,
        issued_at: Option<u64>,
        now: u64,
    ) -> Result<(Self, SolveEffect), PauseReason> {
        let source = state.in_use().ok_or_else(|| state.not_ready())?;
        let solve = Self {
            source,
            issued_at: issued_at.unwrap_or(now),
            resent: false,
            tried: HashSet::new(),
        };
        let pull = solve.pull(0);
        Ok((solve, pull))
    }

    pub fn source(&self) -> OtpSource {
        self.source
    }

    /// When the round's code expires (unix seconds).
    pub fn deadline(&self) -> u64 {
        self.issued_at + OTP_LIFETIME_S
    }

    fn pull(&self, after_ms: u64) -> SolveEffect {
        SolveEffect::Pull {
            since: self.issued_at.saturating_sub(SINCE_SLACK_S),
            after_ms,
        }
    }
}

/// `solve` after `event`, and what the driver does next.
pub fn next(mut solve: Solve, event: SolveEvent) -> (Solve, SolveEffect) {
    let done = |why| SolveEffect::Done { why };
    let effect = match event {
        SolveEvent::Pulled { code: Some(code) } if solve.tried.insert(code.clone()) => {
            SolveEffect::Submit { code }
        }
        SolveEvent::Pulled { .. }
        | SolveEvent::PullFailed(PullFailure::Retry)
        | SolveEvent::Rejected => solve.pull(PULL_EVERY_MS),
        SolveEvent::PullFailed(PullFailure::GmailRefused { code, reconnect }) => {
            done(Some(if reconnect {
                PauseReason::GmailReconnect
            } else {
                PauseReason::GmailRefused { code: Some(code) }
            }))
        }
        SolveEvent::PullFailed(PullFailure::ForwardingOff { kind }) => {
            done(Some(PauseReason::ForwardingOff { kind: Some(kind) }))
        }
        SolveEvent::Accepted => done(None),
        SolveEvent::SubmitFailed => done(Some(PauseReason::CodeRefused)),
        SolveEvent::Expired if !solve.resent => {
            solve.resent = true;
            SolveEffect::Resend
        }
        SolveEvent::Expired | SolveEvent::ResendFailed => done(Some(PauseReason::NoCode)),
        SolveEvent::Resent { sent_at, now } => {
            solve.issued_at = sent_at.unwrap_or(now);
            solve.pull(0)
        }
    };
    (solve, effect)
}

/// Maximum length of a clipboard string offered as a one-tap OTP paste candidate.
/// Real VTOP OTPs are 6–12 characters; 16 gives headroom while skipping copied URLs/paragraphs.
const CLIPBOARD_OTP_MAX_LEN: usize = 16;

/// Returns a trimmed clipboard string when it looks like a VTOP OTP code (4–16 printable
/// non-whitespace ASCII characters with at least one digit, and not a URL or email address).
pub fn clipboard_otp_candidate(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.len() < 4 || trimmed.len() > CLIPBOARD_OTP_MAX_LEN {
        return None;
    }
    if !trimmed.bytes().all(|byte| (0x21..=0x7E).contains(&byte)) {
        return None;
    }
    if !trimmed.bytes().any(|byte| byte.is_ascii_digit()) {
        return None;
    }
    if trimmed.contains("://") || trimmed.contains('@') {
        return None;
    }
    Some(trimmed.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unpicked_defaults_to_forwarding_unless_only_gmail_is_connected() {
        let none = AutofillState::default();
        assert_eq!(none.selected(), OtpSource::Forwarding);
        assert!(!none.ready(OtpSource::Forwarding));
        assert!(!none.ready(OtpSource::Gmail));
        assert_eq!(none.in_use(), None);
        assert!(!none.background_sync_available());

        // Gmail connected while forwarding is off -> selects Gmail.
        let gmail_only = AutofillState {
            gmail: GmailAutofill::Ready,
            ..AutofillState::default()
        };
        assert_eq!(gmail_only.selected(), OtpSource::Gmail);
        assert!(gmail_only.ready(OtpSource::Gmail));
        assert_eq!(gmail_only.in_use(), Some(OtpSource::Gmail));
        assert!(gmail_only.background_sync_available());

        // Both set up without an explicit pick -> forwarding wins.
        let both = AutofillState {
            forwarding: ForwardingAutofill::ReadyForSync,
            gmail: GmailAutofill::Ready,
            ..AutofillState::default()
        };
        assert_eq!(both.selected(), OtpSource::Forwarding);
        assert_eq!(both.in_use(), Some(OtpSource::Forwarding));
        assert!(both.background_sync_available());
    }

    #[test]
    fn explicit_pick_is_respected_and_does_not_fall_back_to_other_source() {
        let picked_gmail_unready = AutofillState {
            picked: Some(OtpSource::Gmail),
            forwarding: ForwardingAutofill::ReadyForSync,
            gmail: GmailAutofill::Disconnected,
        };
        assert_eq!(picked_gmail_unready.selected(), OtpSource::Gmail);
        assert!(picked_gmail_unready.ready(OtpSource::Forwarding));
        assert!(!picked_gmail_unready.ready(OtpSource::Gmail));
        assert_eq!(picked_gmail_unready.in_use(), None);
        assert!(!picked_gmail_unready.background_sync_available());

        let picked_forwarding_off = AutofillState {
            picked: Some(OtpSource::Forwarding),
            forwarding: ForwardingAutofill::Off,
            gmail: GmailAutofill::Ready,
        };
        assert_eq!(picked_forwarding_off.selected(), OtpSource::Forwarding);
        assert!(!picked_forwarding_off.ready(OtpSource::Forwarding));
        assert!(picked_forwarding_off.ready(OtpSource::Gmail));
        assert_eq!(picked_forwarding_off.in_use(), None);
        assert!(!picked_forwarding_off.background_sync_available());

        let picked_gmail_ready = AutofillState {
            picked: Some(OtpSource::Gmail),
            forwarding: ForwardingAutofill::AutofillOnly,
            gmail: GmailAutofill::Ready,
        };
        assert_eq!(picked_gmail_ready.selected(), OtpSource::Gmail);
        assert_eq!(picked_gmail_ready.in_use(), Some(OtpSource::Gmail));
        assert!(picked_gmail_ready.background_sync_available());
    }

    #[test]
    fn gmail_needs_reconnect_stays_selected_but_is_not_ready_or_in_use() {
        let stale_gmail = AutofillState {
            picked: None,
            forwarding: ForwardingAutofill::Off,
            gmail: GmailAutofill::NeedsReconnect,
        };
        assert_eq!(stale_gmail.selected(), OtpSource::Gmail);
        assert!(!stale_gmail.ready(OtpSource::Gmail));
        assert_eq!(stale_gmail.in_use(), None);
        assert!(!stale_gmail.background_sync_available());
        assert!(stale_gmail.gmail_needs_reconnect());
    }

    #[test]
    fn forwarding_needs_ready_for_sync_to_allow_background_sync() {
        let waiting_confirmation = AutofillState {
            picked: Some(OtpSource::Forwarding),
            forwarding: ForwardingAutofill::AutofillOnly,
            gmail: GmailAutofill::Ready,
        };
        assert_eq!(waiting_confirmation.in_use(), Some(OtpSource::Forwarding));
        assert!(!waiting_confirmation.background_sync_available());

        let confirmed = AutofillState {
            forwarding: ForwardingAutofill::ReadyForSync,
            ..waiting_confirmation
        };
        assert_eq!(confirmed.in_use(), Some(OtpSource::Forwarding));
        assert!(confirmed.background_sync_available());
    }

    #[test]
    fn forwarding_disabled_flag_forces_gmail_selection_and_hides_forwarding_readiness() {
        let gmail = GmailAccount {
            email: "student@vitapstudent.ac.in".into(),
            client: crate::gmail::GmailClient {
                id: "client".into(),
                secret: None,
                project: "proj".into(),
            },
            refresh_token: "token".into(),
            delete_after_reading: false,
            grant_ends_at_ms: 0,
            ended: false,
            needs_reconnect: false,
            days_left: None,
        };
        let uses = ForwardingUses {
            usable_for_autofill: true,
            ready_for_sync: true,
        };
        let disabled =
            AutofillState::from_parts(Some(OtpSource::Forwarding), uses, Some(&gmail), false);
        assert_eq!(disabled.selected(), OtpSource::Gmail);
        assert_eq!(disabled.forwarding, ForwardingAutofill::Off);
        assert_eq!(disabled.in_use(), Some(OtpSource::Gmail));
        assert!(disabled.background_sync_available());

        let no_gmail = AutofillState::from_parts(None, uses, None, false);
        assert_eq!(no_gmail.selected(), OtpSource::Gmail);
        assert_eq!(no_gmail.in_use(), None);
        assert!(!no_gmail.background_sync_available());
    }

    fn forwarding() -> AutofillState {
        AutofillState {
            forwarding: ForwardingAutofill::ReadyForSync,
            ..AutofillState::default()
        }
    }

    /// Runs `events` from a solve started at `issued_at` 1000; the effects in order.
    fn solve(events: impl IntoIterator<Item = SolveEvent>) -> (Solve, Vec<SolveEffect>) {
        let (solve, first) = Solve::start(&forwarding(), Some(1000), 5000).unwrap();
        let mut effects = vec![first];
        let solve = events.into_iter().fold(solve, |solve, event| {
            let (solve, effect) = next(solve, event);
            effects.push(effect);
            solve
        });
        (solve, effects)
    }

    fn pulled(code: Option<&str>) -> SolveEvent {
        SolveEvent::Pulled {
            code: code.map(Into::into),
        }
    }

    #[test]
    fn a_solve_needs_the_pick_set_up() {
        assert_eq!(
            Solve::start(&AutofillState::default(), None, 0).unwrap_err(),
            PauseReason::NotSetUp
        );
        let gmail = AutofillState {
            picked: Some(OtpSource::Gmail),
            ..forwarding()
        };
        assert_eq!(
            Solve::start(&gmail, None, 0).unwrap_err(),
            PauseReason::GmailReconnect
        );
        assert_eq!(gmail.sync_blocked(), Some(PauseReason::GmailReconnect));
        assert_eq!(forwarding().sync_blocked(), None);
        let (solve, first) = Solve::start(&forwarding(), None, 5000).unwrap();
        assert_eq!(solve.deadline(), 5000 + OTP_LIFETIME_S);
        assert_eq!(
            first,
            SolveEffect::Pull {
                since: 4970,
                after_ms: 0
            }
        );
    }

    #[test]
    fn a_turned_down_code_is_skipped_and_the_next_one_submitted() {
        let (_, effects) = solve([
            pulled(None),
            pulled(Some("111111")),
            SolveEvent::Rejected,
            pulled(Some("111111")),
            pulled(Some("222222")),
            SolveEvent::Accepted,
        ]);
        let wait = SolveEffect::Pull {
            since: 970,
            after_ms: PULL_EVERY_MS,
        };
        assert_eq!(
            effects,
            vec![
                SolveEffect::Pull {
                    since: 970,
                    after_ms: 0
                },
                wait.clone(),
                SolveEffect::Submit {
                    code: "111111".into()
                },
                wait.clone(),
                wait,
                SolveEffect::Submit {
                    code: "222222".into()
                },
                SolveEffect::Done { why: None },
            ]
        );
    }

    #[test]
    fn no_code_asks_once_for_another_then_gives_up() {
        let (resent, effects) = solve([
            SolveEvent::Expired,
            SolveEvent::Resent {
                sent_at: None,
                now: 2000,
            },
            SolveEvent::Expired,
        ]);
        assert_eq!(resent.deadline(), 2000 + OTP_LIFETIME_S);
        assert_eq!(
            effects[1..],
            [
                SolveEffect::Resend,
                SolveEffect::Pull {
                    since: 1970,
                    after_ms: 0
                },
                SolveEffect::Done {
                    why: Some(PauseReason::NoCode)
                },
            ]
        );
        let (_, failed) = solve([SolveEvent::Expired, SolveEvent::ResendFailed]);
        assert_eq!(
            failed.last(),
            Some(&SolveEffect::Done {
                why: Some(PauseReason::NoCode)
            })
        );
    }

    #[test]
    fn failures_that_wont_heal_end_the_solve_with_their_reason() {
        let cases = [
            (
                SolveEvent::PullFailed(PullFailure::GmailRefused {
                    code: "forbidden".into(),
                    reconnect: false,
                }),
                PauseReason::GmailRefused {
                    code: Some("forbidden".into()),
                },
            ),
            (
                SolveEvent::PullFailed(PullFailure::GmailRefused {
                    code: "invalid_grant".into(),
                    reconnect: true,
                }),
                PauseReason::GmailReconnect,
            ),
            (
                SolveEvent::PullFailed(PullFailure::ForwardingOff {
                    kind: ForwardingOffKind::NotSetUp,
                }),
                PauseReason::ForwardingOff {
                    kind: Some(ForwardingOffKind::NotSetUp),
                },
            ),
            (SolveEvent::SubmitFailed, PauseReason::CodeRefused),
        ];
        for (event, why) in cases {
            let (_, effects) = solve([event]);
            assert_eq!(effects.last(), Some(&SolveEffect::Done { why: Some(why) }));
        }
        let (_, retried) = solve([SolveEvent::PullFailed(PullFailure::Retry)]);
        assert!(matches!(
            retried.last(),
            Some(SolveEffect::Pull { after_ms, .. }) if *after_ms == PULL_EVERY_MS
        ));
    }

    #[test]
    fn debug_redacts_otp_codes_in_solve_event_effect_and_state() {
        let secret = "482913";
        let event = pulled(Some(secret));
        let (state, effects) = solve([event.clone()]);
        let submit = effects.last().expect("submit effect");

        for rendered in [
            format!("{event:?}"),
            format!("{event:#?}"),
            format!("{submit:?}"),
            format!("{submit:#?}"),
            format!("{state:?}"),
            format!("{state:#?}"),
        ] {
            assert!(
                !rendered.contains(secret),
                "leaked OTP in Debug: {rendered}"
            );
        }
        assert!(format!("{event:?}").contains("[REDACTED]"));
        assert!(format!("{submit:?}").contains("[REDACTED]"));
        assert!(format!("{state:?}").contains("tried_count: 1"));
    }

    #[test]
    fn clipboard_otp_candidate_accepts_codes_and_rejects_noise() {
        assert_eq!(clipboard_otp_candidate(" 482913 "), Some("482913".into()));
        assert_eq!(clipboard_otp_candidate("7Kq#9Pm"), Some("7Kq#9Pm".into()));
        assert_eq!(
            clipboard_otp_candidate("jut94h+J*N"),
            Some("jut94h+J*N".into())
        );
        assert_eq!(clipboard_otp_candidate("123"), None);
        assert_eq!(clipboard_otp_candidate("timetable"), None);
        assert_eq!(clipboard_otp_candidate("482 913"), None);
        assert_eq!(clipboard_otp_candidate("https://a.b/1"), None);
        assert_eq!(clipboard_otp_candidate("a1@b.com"), None);
        assert_eq!(clipboard_otp_candidate("12345678901234567"), None);
    }
}
