//! The OTP sheet's entry (Flutter's `VtopOtpChallenge`): a 3-minute countdown per code, after
//! which it is expired and Resend unlocks; what VTOP's answer to a submit or resend does; which
//! auto-filled codes are worth trying; and whether an accepted code was typed by hand while
//! forwarding is the pick. Transitions are pure ([`next`]); [`OtpEntry`] drives them, ticks on
//! the [`Runtime`] and tells the sheet each state ([`OtpEntryListener`]). The sheet keeps only
//! the code being typed and whether it is collapsed.

use std::collections::HashSet;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use tracing::{info, warn};

use crate::Core;
use crate::runtime::Runtime;
use vmate_domain::policy::problem::Problem;
use vmate_domain::policy::problem::{CoreError, OtpRejection};
use vmate_domain::policy::settings_rows::OtpSource;

/// How long a code stays good, in seconds. Assumed: VTOP's mail and pages don't say.
const LIFETIME_S: u32 = 180;
const DEFAULT_MESSAGE: &str = "VTOP sent a 6-digit code to your registered email.";
const EXPIRED_MESSAGE: &str = "The code expired. Ask for a new one to continue.";
const RESENT_MESSAGE: &str = "VTOP sent a new code to your registered email.";
const CODE_LEN: usize = 6;

/// [`LIFETIME_S`], for the sheet's progress bar and background sync's wait.
#[uniffi::export]
pub fn otp_lifetime_secs() -> u32 {
    LIFETIME_S
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Phase {
    Active {
        remaining: u32,
    },
    /// `code` is with VTOP.
    Submitting {
        remaining: u32,
        code: String,
    },
    Expired,
    Resending,
    Done,
}

/// One prompt's state, across its resent codes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Entry {
    phase: Phase,
    message: String,
    error: Option<String>,
    /// When the current code was mailed (unix seconds); auto-fill reads mail from then on.
    issued_at: u64,
    round: u32,
    /// Auto-fill is in use: the first round expiring asks VTOP for a new code once.
    autofill: bool,
    auto_resent: bool,
    /// Codes VTOP turned down: auto-fill skips them.
    rejected: HashSet<String>,
    /// Codes auto-fill put in: an accepted code not in here was typed by hand.
    autofilled: HashSet<String>,
}

pub(crate) enum Event {
    /// A second passed.
    Tick,
    Submit {
        code: String,
    },
    /// VTOP took the code; `gmail_picked`: Gmail is the student's OTP source.
    Accepted {
        gmail_picked: bool,
    },
    Rejected {
        reason: String,
        expired: bool,
    },
    /// Offline or VTOP down: the prompt stays open with `message`.
    Unreachable {
        message: String,
    },
    /// Anything else went wrong: the caller is told; the prompt is as before.
    Failed,
    Resend,
    /// None: signing in afresh needed no code, so there is no newer mail to wait for.
    Resent {
        sent_at: Option<u64>,
    },
    ResendFailed {
        message: String,
    },
    /// Auto-fill found `code` in the mail.
    Found {
        code: String,
    },
    Autofill {
        on: bool,
    },
    /// Auto-fill stopped: the grant was revoked, or forwarding is off.
    AutofillFailed {
        message: String,
    },
    /// A fresh sign-in under the same prompt mailed a code at `issued_at`.
    Reissued {
        issued_at: u64,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Effect {
    None,
    /// Send `code` to VTOP.
    Submit(String),
    /// Ask VTOP for a new code.
    Resend,
    /// Put the found code in the field.
    Fill,
    /// A code typed by hand was accepted with forwarding as the pick: the sheet suggests a look at
    /// the filter for the round VTOP issued at `at`.
    NoteTyped {
        at: u64,
    },
}

impl Entry {
    fn new(message: &str, issued_at: u64) -> Self {
        let message = message.trim();
        Self {
            phase: Phase::Active {
                remaining: LIFETIME_S,
            },
            message: if message.is_empty() {
                DEFAULT_MESSAGE
            } else {
                message
            }
            .to_owned(),
            error: None,
            issued_at,
            round: 0,
            autofill: false,
            auto_resent: false,
            rejected: HashSet::new(),
            autofilled: HashSet::new(),
        }
    }

    fn remaining(&self) -> u32 {
        match self.phase {
            Phase::Active { remaining } | Phase::Submitting { remaining, .. } => remaining,
            Phase::Expired | Phase::Resending | Phase::Done => 0,
        }
    }

    fn will_auto_resend(&self) -> bool {
        self.autofill && !self.auto_resent
    }

    /// Lands on Expired; the first time with auto-fill in use, asks for a new code.
    fn expire(&mut self) -> Effect {
        self.phase = Phase::Expired;
        if self.will_auto_resend() {
            self.auto_resent = true;
            info!("otp auto-resend after expiry");
            self.phase = Phase::Resending;
            return Effect::Resend;
        }
        Effect::None
    }

    /// Out of Submitting without VTOP taking the code.
    fn settle(&mut self) -> Effect {
        match self.remaining() {
            0 => self.expire(),
            remaining => {
                self.phase = Phase::Active { remaining };
                Effect::None
            }
        }
    }

    fn view(&self) -> OtpEntryView {
        OtpEntryView {
            remaining: self.remaining(),
            submitting: matches!(self.phase, Phase::Submitting { .. }),
            resending: self.phase == Phase::Resending,
            can_resend: self.phase == Phase::Expired,
            takes_code: matches!(self.phase, Phase::Active { .. } | Phase::Expired),
            done: self.phase == Phase::Done,
            will_auto_resend: self.will_auto_resend(),
            message: self.message.clone(),
            error: self.error.clone(),
            issued_at: self.issued_at,
            round: self.round,
        }
    }
}

/// `entry` after `event`, and what the driver does next.
pub(crate) fn next(mut entry: Entry, event: Event) -> (Entry, Effect) {
    let effect = match event {
        Event::Tick => match entry.phase {
            Phase::Active { remaining } if remaining <= 1 => {
                info!("otp expired");
                entry.message = EXPIRED_MESSAGE.into();
                entry.error = Some("This code has expired.".into());
                entry.expire()
            }
            Phase::Active { remaining } => {
                entry.phase = Phase::Active {
                    remaining: remaining - 1,
                };
                Effect::None
            }
            Phase::Submitting {
                remaining,
                ref code,
            } => {
                let remaining = remaining.saturating_sub(1);
                if remaining == 0 {
                    info!("otp expired");
                    entry.message = EXPIRED_MESSAGE.into();
                }
                entry.phase = Phase::Submitting {
                    remaining,
                    code: code.clone(),
                };
                Effect::None
            }
            Phase::Expired | Phase::Resending | Phase::Done => Effect::None,
        },
        Event::Submit { code } => match entry.phase {
            Phase::Active { .. } | Phase::Expired if code.len() == CODE_LEN => {
                entry.phase = Phase::Submitting {
                    remaining: entry.remaining(),
                    code: code.clone(),
                };
                entry.error = None;
                Effect::Submit(code)
            }
            _ => Effect::None,
        },
        Event::Accepted { gmail_picked } => {
            match std::mem::replace(&mut entry.phase, Phase::Done) {
                Phase::Submitting { code, .. }
                    if !gmail_picked && !entry.autofilled.contains(&code) =>
                {
                    info!("otp typed while forwarding");
                    Effect::NoteTyped {
                        at: entry.issued_at,
                    }
                }
                _ => Effect::None,
            }
        }
        Event::Rejected { reason, expired } => {
            if let Phase::Submitting { code, .. } = &entry.phase {
                entry.rejected.insert(code.clone());
            }
            let reason = reason.trim();
            entry.error = Some(if reason.is_empty() {
                "VTOP didn't accept this code.".into()
            } else {
                reason.into()
            });
            if expired {
                entry.message = EXPIRED_MESSAGE.into();
                entry.expire()
            } else {
                entry.settle()
            }
        }
        Event::Unreachable { message } => {
            entry.error = Some(message);
            entry.settle()
        }
        Event::Failed => entry.settle(),
        Event::Resend if entry.phase == Phase::Expired => {
            entry.phase = Phase::Resending;
            entry.error = None;
            Effect::Resend
        }
        Event::Resend => Effect::None,
        Event::Resent { sent_at } => {
            if let Some(at) = sent_at {
                entry.issued_at = at;
            }
            entry.message = RESENT_MESSAGE.into();
            entry.phase = Phase::Active {
                remaining: LIFETIME_S,
            };
            entry.round += 1;
            Effect::None
        }
        Event::ResendFailed { message } => {
            entry.error = Some(message);
            if entry.phase == Phase::Resending {
                entry.phase = Phase::Expired;
            }
            Effect::None
        }
        Event::Found { code } => {
            let fresh = !entry.rejected.contains(&code) && !entry.autofilled.contains(&code);
            let live = !matches!(entry.phase, Phase::Submitting { .. } | Phase::Done);
            if fresh && live {
                entry.autofilled.insert(code);
                Effect::Fill
            } else {
                Effect::None
            }
        }
        Event::Autofill { on } => {
            entry.autofill = on;
            Effect::None
        }
        Event::AutofillFailed { message } => {
            entry.error = Some(message);
            Effect::None
        }
        Event::Reissued { issued_at } => {
            entry.issued_at = issued_at;
            Effect::None
        }
    };
    (entry, effect)
}

/// What the sheet draws.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct OtpEntryView {
    /// Seconds the code stays good.
    pub remaining: u32,
    pub submitting: bool,
    pub resending: bool,
    pub can_resend: bool,
    /// A 6-digit code can be submitted now.
    pub takes_code: bool,
    /// VTOP took a code.
    pub done: bool,
    /// The code expiring asks VTOP for a new one by itself.
    pub will_auto_resend: bool,
    pub message: String,
    pub error: Option<String>,
    /// When the current code was mailed (unix seconds).
    pub issued_at: u64,
    /// Bumps on each resent code.
    pub round: u32,
}

/// Told every state of the entry, on Rust's threads.
#[uniffi::export(with_foreign)]
pub trait OtpEntryListener: Send + Sync {
    fn on_entry(&self, view: OtpEntryView);
}

/// One OTP prompt's entry, for VTOP's `message` and the code mailed at `issued_at`.
#[derive(uniffi::Object)]
pub struct OtpEntry {
    entry: Mutex<Entry>,
    listener: Arc<dyn OtpEntryListener>,
    runtime: Runtime,
    countdown: Mutex<Option<smol::Task<()>>>,
}

#[uniffi::export]
impl OtpEntry {
    #[uniffi::constructor]
    pub fn new(message: String, issued_at: u64, listener: Arc<dyn OtpEntryListener>) -> Arc<Self> {
        Arc::new(Self {
            entry: Mutex::new(Entry::new(&message, issued_at)),
            listener,
            runtime: Runtime::default(),
            countdown: Mutex::new(None),
        })
    }

    pub fn view(&self) -> OtpEntryView {
        self.lock().view()
    }

    /// Starts the countdown; an auto-resend goes to `core` in flow `flow`. Later calls restart
    /// it. Stops on [`OtpEntry::stop`] or once the sheet lets go of the entry.
    pub fn start(self: Arc<Self>, core: Arc<Core>, flow: String) {
        let entry = Arc::downgrade(&self);
        let clock = self.runtime.clock().clone();
        let task = self.runtime.spawn(&flow.clone(), async move {
            loop {
                clock.sleep(1000).await;
                let Some(entry) = Weak::upgrade(&entry) else {
                    return;
                };
                if entry.apply(Event::Tick) == Effect::Resend {
                    entry.resent(&core, &flow).await;
                }
            }
        });
        *self
            .countdown
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(task);
    }

    /// Stops the countdown.
    pub fn stop(&self) {
        self.countdown
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
    }

    /// Submits `code` in flow `flow`: true once VTOP accepts it; false when it turned it down,
    /// couldn't be reached, or the code can't be sent now. Any other error is the caller's.
    pub async fn submit(
        &self,
        core: Arc<Core>,
        flow: String,
        code: String,
    ) -> Result<bool, CoreError> {
        if self.apply(Event::Submit { code: code.clone() }) != Effect::Submit(code.clone()) {
            return Ok(false);
        }
        let (event, result) = match core.submit_otp(flow.clone(), code).await {
            Ok(()) => {
                info!("otp accepted");
                let gmail_picked = core.settings().otp_source == Some(OtpSource::Gmail);
                if let Effect::NoteTyped { at } = self.apply(Event::Accepted { gmail_picked }) {
                    core.note_typed_otp(flow, i64::try_from(at).unwrap_or(0));
                }
                return Ok(true);
            }
            Err(CoreError::OtpRejected { kind, reason }) => {
                info!(?kind, "otp rejected");
                let expired = kind == OtpRejection::Expired;
                (Event::Rejected { reason, expired }, Ok(false))
            }
            Err(error @ (CoreError::Offline | CoreError::VtopUnavailable { .. })) => {
                let message = Problem::of(&error, &flow, true).message;
                (Event::Unreachable { message }, Ok(false))
            }
            Err(error) => (Event::Failed, Err(error)),
        };
        // Expired meanwhile with auto-fill in use: the first such round asks for a new code.
        if self.apply(event) == Effect::Resend {
            self.resent(&core, &flow).await;
        }
        result
    }

    /// Asks VTOP for a new code in flow `flow`; true once it sent one.
    pub async fn resend(&self, core: Arc<Core>, flow: String) -> bool {
        self.apply(Event::Resend) == Effect::Resend && self.resent(&core, &flow).await
    }

    /// Auto-fill found `code`: true when it is worth putting in the field (not turned down nor
    /// tried already, and nothing with VTOP).
    pub fn found(&self, code: String) -> bool {
        self.apply(Event::Found { code }) == Effect::Fill
    }

    /// Whether auto-fill is in use, for the auto-resend.
    pub fn autofill(&self, on: bool) {
        self.apply(Event::Autofill { on });
    }

    /// Auto-fill stopped with `message` (the grant was revoked, or forwarding is off).
    pub fn autofill_failed(&self, message: String) {
        self.apply(Event::AutofillFailed { message });
    }

    /// A fresh sign-in under the same prompt mailed a code at `issued_at`.
    pub fn reissued(&self, issued_at: u64) {
        self.apply(Event::Reissued { issued_at });
    }
}

impl OtpEntry {
    fn lock(&self) -> MutexGuard<'_, Entry> {
        self.entry.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Moves the entry on and tells the sheet when it changed.
    fn apply(&self, event: Event) -> Effect {
        let (changed, effect) = {
            let mut entry = self.lock();
            let before = entry.view();
            let (after, effect) = next(entry.clone(), event);
            *entry = after;
            let view = entry.view();
            ((view != before).then_some(view), effect)
        };
        if let Some(view) = changed {
            self.listener.on_entry(view);
        }
        effect
    }

    /// Resends the code (the entry already Resending) and moves on with VTOP's answer.
    async fn resent(&self, core: &Core, flow: &str) -> bool {
        match core.resend_otp(flow.to_owned()).await {
            Ok(sent_at) => {
                info!("otp resent");
                self.apply(Event::Resent { sent_at });
                true
            }
            Err(error) => {
                warn!(error = error.kind(), "otp resend failed");
                let message = match &error {
                    CoreError::OtpRejected { reason, .. } if !reason.trim().is_empty() => {
                        reason.trim().to_owned()
                    }
                    _ => Problem::of(&error, flow, true).message,
                };
                self.apply(Event::ResendFailed { message });
                false
            }
        }
    }
}

#[cfg(test)]
mod tests;
