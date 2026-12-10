//! The OTP sheet's entry: a 3-minute countdown per code, after which it is expired and Resend
//! unlocks; what VTOP's answer to a submit or resend does; which auto-filled codes are worth trying; and whether an accepted code was typed by hand while
//! forwarding is the pick. Transitions are pure ([`next`]); [`OtpEntry`] drives them, ticks on
//! the [`Runtime`] and tells the sheet each state ([`OtpEntryListener`]). Its auto-fill
//! ([`OtpEntry::autofill`]) watches the source in use and puts each code worth trying in the
//! field ([`AutofillStep`]). The sheet keeps only the code being typed and whether it is
//! collapsed.

use std::collections::{HashSet, VecDeque};
use std::mem::DropGuard;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use tracing::{info, warn};

use super::autofill::{PullError, Wake};
use crate::Core;
use crate::host::PlatformCleanup;
use crate::sync::{flow_id, log};
use vmate_domain::gmail::GmailOtp;
use vmate_domain::policy::otp_autofill::{OTP_LIFETIME_S, SINCE_SLACK_S};
use vmate_domain::policy::problem::Problem;
use vmate_domain::policy::problem::{CoreError, OtpRejection};
use vmate_domain::policy::settings_rows::{OtpSource, TunableKey};
pub use vmate_domain::shell::{AutofillStep, OtpEntryView};
use vtop_client::inputs::{OTP_MAX_LEN, OtpCode};

#[expect(clippy::cast_possible_truncation, reason = "three minutes fit a u32")]
const LIFETIME_S: u32 = OTP_LIFETIME_S as u32;
const RECONNECT_GMAIL: &str = "Reconnect Gmail in Settings → OTP auto-fill";
/// One look at the mail may take this long.
const PULL_TIMEOUT_MS: u64 = 8_000;
const DEFAULT_MESSAGE: &str = "VTOP sent a verification code to your registered email.";
const EXPIRED_MESSAGE: &str = "The code expired. Ask for a new one to continue.";
const RESENT_MESSAGE: &str = "VTOP sent a new code to your registered email.";

/// [`LIFETIME_S`], for the sheet's progress bar.
pub fn otp_lifetime_secs() -> u32 {
    LIFETIME_S
}

/// Whether `code` (after trimming surrounding whitespace) is a valid VTOP OTP.
pub fn otp_code_is_valid(code: String) -> bool {
    OtpCode::is_valid(code.trim())
}

/// Maximum accepted length of a VTOP security OTP.
#[expect(clippy::cast_possible_truncation, reason = "OTP_MAX_LEN is 64")]
pub fn otp_code_max_len() -> u32 {
    OTP_MAX_LEN as u32
}

/// Returns a trimmed clipboard string when it looks like a VTOP OTP code.
pub fn otp_clipboard_candidate(raw: String) -> Option<String> {
    vmate_domain::policy::otp_autofill::clipboard_otp_candidate(&raw)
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
    /// The source auto-fill watches this round.
    watching: Option<OtpSource>,
    /// What filled in the code, or what is watched for it, for the sheet.
    source: Option<String>,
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
    /// This round's auto-fill: the source in use, or none (`gmail_reconnect`: Gmail is the
    /// pick but needs reconnecting).
    Autofill {
        source: Option<OtpSource>,
        gmail_reconnect: bool,
    },
    /// This round's auto-fill stopped watching.
    Unwatched,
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
            watching: None,
            source: None,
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
            source: self.source.clone(),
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
        Event::Submit { code } => {
            let trimmed = code.trim();
            match entry.phase {
                Phase::Active { .. } | Phase::Expired if OtpCode::is_valid(trimmed) => {
                    let code = trimmed.to_owned();
                    entry.phase = Phase::Submitting {
                        remaining: entry.remaining(),
                        code: code.clone(),
                    };
                    entry.error = None;
                    Effect::Submit(code)
                }
                _ => Effect::None,
            }
        }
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
            entry.round = entry.round.saturating_add(1);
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
                if let Some(source) = entry.watching {
                    entry.source = Some(format!("From your {}", from(source)));
                }
                Effect::Fill
            } else {
                Effect::None
            }
        }
        Event::Autofill {
            source,
            gmail_reconnect,
        } => {
            entry.autofill = source.is_some();
            entry.watching = source;
            match source {
                Some(source) => entry.source = Some(format!("Watching your {}…", from(source))),
                None if gmail_reconnect => entry.source = Some(RECONNECT_GMAIL.into()),
                None => {}
            }
            Effect::None
        }
        Event::Unwatched => {
            entry.watching = None;
            entry.source = None;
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

/// Where auto-fill looks, for the sheet.
fn from(source: OtpSource) -> &'static str {
    match source {
        OtpSource::Forwarding => "forwarded mail",
        OtpSource::Gmail => "Gmail",
    }
}

/// Told every state of the entry, on Rust's threads.
pub trait OtpEntryListener: Send + Sync {
    fn on_entry(&self, view: OtpEntryView);
    fn on_autofill(&self, step: AutofillStep);
}

/// Entry state plus an ordered FIFO delivery queue so concurrent `apply()` calls never deliver
/// [`OtpEntryView`] snapshots out of order after dropping the mutex.
struct EntryState {
    entry: Entry,
    pending: VecDeque<OtpEntryView>,
    delivering: bool,
}

/// One OTP prompt's entry, for VTOP's `message` and the code mailed at `issued_at`.
pub struct OtpEntry {
    me: Weak<Self>,
    entry: Mutex<EntryState>,
    listener: Arc<dyn OtpEntryListener>,
    countdown: Mutex<Option<async_executor::Task<()>>>,
    /// Flow passed to [`OtpEntry::start`], remembered so a manual resend after `Phase::Expired`
    /// resumes the 1s countdown.
    countdown_flow: Mutex<Option<String>>,
    autofill: Mutex<Option<async_executor::Task<()>>>,
    /// The Gmail message auto-fill last found, tidied once VTOP takes its code.
    gmail: Mutex<Option<GmailOtp>>,
}

impl OtpEntry {
    pub fn new(message: String, issued_at: u64, listener: Arc<dyn OtpEntryListener>) -> Arc<Self> {
        Arc::new_cyclic(|me| Self {
            me: me.clone(),
            entry: Mutex::new(EntryState {
                entry: Entry::new(&message, issued_at),
                pending: VecDeque::new(),
                delivering: false,
            }),
            listener,
            countdown: Mutex::new(None),
            countdown_flow: Mutex::new(None),
            autofill: Mutex::new(None),
            gmail: Mutex::new(None),
        })
    }

    pub fn view(&self) -> OtpEntryView {
        self.lock().entry.view()
    }

    /// Starts the countdown on `core`'s shared runtime; an auto-resend goes to `core` in flow
    /// `flow`. Later calls restart it. Stops on [`OtpEntry::stop`], `Phase::Done`, `Phase::Expired`,
    /// or once the sheet lets go of the entry.
    pub fn start(self: Arc<Self>, core: Arc<Core>, flow: String) {
        *self
            .countdown_flow
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(flow.clone());
        let entry = Arc::downgrade(&self);
        let runtime = core.shared.runtime.clone();
        let clock = runtime.clock().clone();
        let task = runtime.spawn(&flow.clone(), async move {
            loop {
                {
                    let Some(entry) = Weak::upgrade(&entry) else {
                        return;
                    };
                    if matches!(entry.phase(), Phase::Done | Phase::Expired) {
                        return;
                    }
                }
                clock.sleep(1000).await;
                let Some(entry) = Weak::upgrade(&entry) else {
                    return;
                };
                if entry.apply(Event::Tick) == Effect::Resend {
                    entry.resent(&core, &flow).await;
                }
                if matches!(entry.phase(), Phase::Done | Phase::Expired) {
                    return;
                }
            }
        });
        *self
            .countdown
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(task);
    }

    /// Stops the countdown and auto-fill.
    pub fn stop(&self) {
        self.countdown_flow
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        for task in [&self.countdown, &self.autofill] {
            task.lock().unwrap_or_else(PoisonError::into_inner).take();
        }
    }

    /// Submits `code` in flow `flow`: true once VTOP accepts it; false when it turned it down,
    /// couldn't be reached, or the code can't be sent now. Any other error is the caller's.
    pub async fn submit(
        &self,
        core: Arc<Core>,
        flow: String,
        code: String,
    ) -> Result<bool, CoreError> {
        let code = code.trim().to_owned();
        if self.apply(Event::Submit { code: code.clone() }) != Effect::Submit(code.clone()) {
            return Ok(false);
        }
        let (event, result) = match core.submit_otp(flow.clone(), code.clone()).await {
            Ok(()) => {
                info!("otp accepted");
                let filled = self
                    .gmail
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .take();
                if let Some(otp) = filled.filter(|otp| otp.code == code) {
                    // Gmail clean-up runs after the prompt has closed.
                    let (tidy, flow) = (core.clone(), flow.clone());
                    core.shared
                        .runtime
                        .spawn(
                            &flow.clone(),
                            async move { tidy.gmail_tidy_up(flow, otp).await },
                        )
                        .detach();
                }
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
        if self.apply(Event::Resend) != Effect::Resend {
            return false;
        }
        let ok = self.resent(&core, &flow).await;
        if ok {
            let start_flow = self
                .countdown_flow
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone();
            if let (Some(start_flow), Some(this)) = (start_flow, self.me.upgrade()) {
                this.start(core, start_flow);
            }
        }
        ok
    }

    /// Fills in the code by itself from the auto-fill in use: the forwarded OTP (flow
    /// `forwarding.poll`) or VTOP's mail in Gmail (flow `gmail.poll`), with lines to `src`. It
    /// looks every [`TunableKey::OtpPoll`] while the code is live (each look at most
    /// [`PULL_TIMEOUT_MS`]) and tells the sheet each code worth trying ([`AutofillStep`]). Call
    /// it for each round; it replaces the last round's, and [`OtpEntry::stop`] stops it.
    pub fn autofill(self: Arc<Self>, core: Arc<Core>, src: String) {
        let runtime = core.shared.runtime.clone();
        let task = runtime.spawn(&src.clone(), watch(Arc::downgrade(&self), core, src));
        *self.autofill.lock().unwrap_or_else(PoisonError::into_inner) = Some(task);
    }

    /// A fresh sign-in under the same prompt mailed a code at `issued_at`.
    pub fn reissued(&self, issued_at: u64) {
        self.apply(Event::Reissued { issued_at });
    }
}

/// One round of [`OtpEntry::autofill`]. Polling goes on after a fill: an older code (sent up to
/// a minute before this round) can come first and be turned down, and the right one comes a
/// moment later.
async fn watch(entry: Weak<OtpEntry>, core: Arc<Core>, src: String) {
    let flow = flow_id();
    let state = core.autofill_state(&flow);
    let in_use = state.in_use();
    let gmail_reconnect = state.selected() == OtpSource::Gmail && state.gmail_needs_reconnect();
    let Some(this) = entry.upgrade() else { return };
    this.apply(Event::Autofill {
        source: in_use,
        gmail_reconnect,
    });
    let Some(source) = in_use else { return };
    this.tell_autofill(AutofillStep::Watching);
    let issued_at = this.view().issued_at;
    drop(this);
    let (name, from) = match source {
        OtpSource::Forwarding => ("forwarding.poll", "forwarded mail"),
        OtpSource::Gmail => ("gmail.poll", "Gmail"),
    };
    let step = |ev: &str| vec![("step", name.to_owned()), ("ev", ev.to_owned())];
    log(
        "info",
        "flow",
        &flow,
        &format!("{name} start"),
        step("start"),
    );
    log(
        "info",
        &src,
        &flow,
        &format!("waiting for an otp from {from}"),
        vec![("since", issued_at.to_string())],
    );
    let wake = Wake::new(&core, &flow, source);
    let (mut pulls, mut filled, mut off, mut refused) = (0u32, 0u32, false, false);
    // Gmail messages already looked at.
    let mut read = Vec::new();
    loop {
        let Some(this) = entry.upgrade() else { return };
        let view = this.view();
        // Drop the upgraded Arc before awaiting network/timeout I/O so dropping the sheet releases
        // `OtpEntry` promptly instead of pinning it for up to `PULL_TIMEOUT_MS`.
        drop(this);
        if view.remaining == 0 || view.done {
            break;
        }
        let since = if source == OtpSource::Gmail {
            view.issued_at.saturating_sub(SINCE_SLACK_S)
        } else {
            view.issued_at
        };
        let look = core.pull_otp(&flow, source, since, &read);
        let pull_result = core.shared.runtime.timeout(PULL_TIMEOUT_MS, look).await;
        let Some(this) = entry.upgrade() else { return };
        let found = match pull_result {
            Ok(Ok(found)) => found,
            Ok(Err(PullError::Retry)) | Err(_) => None,
            // A revoked grant or a refusal isn't worth another look.
            Ok(Err(PullError::Gmail(error))) => {
                this.apply(Event::AutofillFailed {
                    message: error.to_string(),
                });
                refused = true;
                break;
            }
            Ok(Err(PullError::ForwardingOff { reason, .. })) => {
                log("info", &src, &flow, "forwarding is off", vec![]);
                this.apply(Event::AutofillFailed { message: reason });
                off = true;
                break;
            }
        };
        pulls = pulls.saturating_add(1);
        if let Some(found) = found {
            if let Some(otp) = &found.gmail {
                read.push(otp.message_id.clone());
            }
            *this.gmail.lock().unwrap_or_else(PoisonError::into_inner) = found.gmail;
            if this.apply(Event::Found {
                code: found.code.clone(),
            }) == Effect::Fill
            {
                filled = filled.saturating_add(1);
                log(
                    "info",
                    &src,
                    &flow,
                    &format!("otp filled from {from}"),
                    vec![("pulls", pulls.to_string())],
                );
                this.tell_autofill(AutofillStep::Fill { code: found.code });
            }
        }
        drop(this);
        let every = u64::try_from(core.settings().tunable(TunableKey::OtpPoll)).unwrap_or(1);
        wake.next(&core, every * 1000).await;
    }
    let what = if filled == 0 {
        format!("no otp from {from}")
    } else {
        format!("no otp from {from} accepted")
    };
    log(
        "info",
        &src,
        &flow,
        &what,
        vec![("pulls", pulls.to_string()), ("filled", filled.to_string())],
    );
    if let Some(this) = entry.upgrade() {
        this.apply(Event::Unwatched);
        let now = this.view();
        // Nothing will come this round or the next: open, so the student types the code.
        let open = off || (!now.resending && !now.will_auto_resend);
        this.tell_autofill(AutofillStep::Ended { open });
    }
    if off || refused {
        // The address is gone or Google refused: settings show it.
        core.platform_cleanup(PlatformCleanup::MailSourcesChanged);
    }
    log("info", "flow", &flow, &format!("{name} done"), step("done"));
}

impl OtpEntry {
    fn lock(&self) -> MutexGuard<'_, EntryState> {
        self.entry.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn phase(&self) -> Phase {
        self.lock().entry.phase.clone()
    }

    fn tell_entry(&self, view: OtpEntryView) {
        if catch_unwind(AssertUnwindSafe(|| self.listener.on_entry(view))).is_err() {
            warn!(event = "otp_entry", "otp listener failed");
        }
    }

    fn tell_autofill(&self, step: AutofillStep) {
        if catch_unwind(AssertUnwindSafe(|| self.listener.on_autofill(step))).is_err() {
            warn!(event = "otp_autofill", "otp listener failed");
        }
    }

    /// Moves the entry on and tells the sheet when it changed, preserving exact transition order
    /// across concurrent callers without holding `self.entry` across the listener callback.
    fn apply(&self, event: Event) -> Effect {
        let (start_draining, effect) = {
            let mut state = self.lock();
            let before = state.entry.view();
            let (after, effect) = next(state.entry.clone(), event);
            state.entry = after;
            let view = state.entry.view();
            if view != before {
                state.pending.push_back(view);
            }
            let start_draining = if !state.delivering && !state.pending.is_empty() {
                state.delivering = true;
                true
            } else {
                false
            };
            (start_draining, effect)
        };
        if start_draining {
            self.drain_views();
        }
        effect
    }

    fn drain_views(&self) {
        let guard = DropGuard::new((), |()| {
            self.lock().delivering = false;
        });
        loop {
            let next_view = {
                let mut state = self.lock();
                if let Some(view) = state.pending.pop_front() {
                    view
                } else {
                    state.delivering = false;
                    DropGuard::dismiss(guard);
                    return;
                }
            };
            self.tell_entry(next_view);
        }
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
