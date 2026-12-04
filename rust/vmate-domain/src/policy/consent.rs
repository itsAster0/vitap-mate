//! The consent and sharing types and pure state machine: which cookie a server feature asks for,
//! what the student answered, prompt queuing/coalescing, flow-grant expiry, remembered kinds,
//! handover sheet phases and the decision a send was made under.

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::{Deserialize, Serialize};

use super::handover_board::{HandoverAsk, HandoverStatus, KeyKind};

/// How long an answer covers the rest of its flow (one screen's pages, `sync.all`).
pub const FLOW_GRANT_S: i64 = 120;
/// Default consent prompt timeout in seconds when no tunable is configured.
pub const DEFAULT_WAIT_SECS: i32 = 60;

/// Why the VTOP session would leave the phone; each kind is remembered independently.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum CookieKind {
    /// The server checking who the student is (Server page, Connected apps, forwarding).
    Account,
    /// A connected app asking for a live session.
    Handover,
}

impl CookieKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Account => "account",
            Self::Handover => "handover",
        }
    }
}

/// On-disk format for `consent.json`: `{"remembered":["account","handover"]}`.
/// Legacy entries (such as `"route"`) are ignored on load.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredConsent {
    #[serde(default, deserialize_with = "deserialize_remembered")]
    pub remembered: BTreeSet<CookieKind>,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum StoredCookieKind {
    Account,
    Handover,
    #[serde(other)]
    Legacy,
}

fn deserialize_remembered<'de, D>(deserializer: D) -> Result<BTreeSet<CookieKind>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let items = Vec::<StoredCookieKind>::deserialize(deserializer)?;
    Ok(items
        .into_iter()
        .filter_map(|item| match item {
            StoredCookieKind::Account => Some(CookieKind::Account),
            StoredCookieKind::Handover => Some(CookieKind::Handover),
            StoredCookieKind::Legacy => None,
        })
        .collect())
}

/// What leaves the phone when cookie consent is granted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum CookiePayload {
    /// Only the VTOP session cookie.
    Cookie,
    /// The VTOP session cookie and the saved password.
    CookieAndPassword,
}

/// The student's answer to a cookie dialog. Denials are never remembered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum CookieAnswer {
    Deny,
    Allow { remember: bool },
}

/// The phase of a connected app's approve sheet.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum HandoverSheetPhase {
    Asking,
    Sending,
    Sent,
    Failed { reason: String },
    Expired,
}

/// The consent prompt to show now, in the shell.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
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

/// The student's answer to a connected-app handover sheet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum HandoverAnswer {
    Approve,
    Deny,
    /// Closed a finished/expired sheet (or dismissed while asking, treated as deny).
    Dismiss,
}

/// The student's typed answer to a [`ConsentAsk`], sent to `Core::consent_answer`.
/// Each variant carries only the answers valid for its prompt kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum ConsentAnswer {
    Cookie { answer: CookieAnswer },
    Regno { answer: RegnoAnswer },
    Handover { answer: HandoverAnswer },
}

/// Whether this install may share the signed-in student's registration number with our server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum RegnoSharing {
    /// Never asked (fresh sign-in): the first use asks.
    Unasked,
    Shared,
    /// "Not now", or turned off in Settings: a feature that needs it asks again.
    Declined,
}

/// What the registration-number sheet produced.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum RegnoAnswer {
    Share,
    NotNow,
    /// Closed without an answer (timed out, swiped away, app left): nothing changes.
    Dismissed,
}

/// When to show the registration-number sharing sheet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum RegnoAsk {
    /// After a sign-in or at open: only while never asked.
    FirstTime,
    /// A feature that needs it (Server account, Connected apps, forwarding): also after a "Not now".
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

/// The host of `url`, for the consent dialog ("vmate.aster0.dev").
pub fn host(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    rest.split(['/', '?']).next().unwrap_or(rest).to_owned()
}

/// Converts the `CookieAsk` tunable (seconds) into a bounded wait duration in milliseconds.
pub fn wait_ms(tunable_secs: i32) -> u64 {
    u64::try_from(tunable_secs.max(1)).unwrap_or(60) * 1000
}

/// Caps the handover sheet wait time against the request's `expires_at` (unix ms).
pub fn handover_timeout_ms(wait_ms: u64, expires_at: Option<i64>, now_ms: i64) -> u64 {
    expires_at.map_or(wait_ms, |exp| {
        wait_ms.min(u64::try_from(exp.saturating_sub(now_ms).max(0)).unwrap_or(0))
    })
}

/// Extracts a [`CookieAnswer`] from a shell [`ConsentAnswer`]; flags mismatched prompt kinds.
pub fn map_cookie_answer(answer: ConsentAnswer) -> (CookieAnswer, bool) {
    match answer {
        ConsentAnswer::Cookie { answer } => (answer, false),
        _ => (CookieAnswer::Deny, true),
    }
}

/// Extracts a [`RegnoAnswer`] from a shell [`ConsentAnswer`]; flags mismatched prompt kinds.
pub fn map_regno_answer(answer: ConsentAnswer) -> (RegnoAnswer, bool) {
    match answer {
        ConsentAnswer::Regno { answer } => (answer, false),
        _ => (RegnoAnswer::Dismissed, true),
    }
}

/// Extracts a handover approval boolean from a shell [`ConsentAnswer`]; flags mismatched kinds.
pub fn map_handover_answer(answer: ConsentAnswer) -> (bool, bool) {
    match answer {
        ConsentAnswer::Handover {
            answer: HandoverAnswer::Approve,
        } => (true, false),
        ConsentAnswer::Handover {
            answer: HandoverAnswer::Deny | HandoverAnswer::Dismiss,
        } => (false, false),
        _ => (false, true),
    }
}

/// Structured UI/audit log events emitted by [`ConsentMachine`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConsentUiLog {
    CookieShown {
        flow: String,
        kind: CookieKind,
    },
    CookieAnswered {
        flow: String,
        kind: CookieKind,
        send: bool,
        remember: bool,
    },
    RegnoShown {
        flow: String,
    },
    RegnoAnswered {
        flow: String,
        answer: RegnoAnswer,
    },
    HandoverShown {
        flow: String,
        via: &'static str,
        ip_seen: String,
    },
    HandoverAnswered {
        flow: String,
        approve: bool,
    },
    HandoverStatus {
        flow: String,
        status: &'static str,
    },
    UnexpectedAnswer {
        id: u64,
        prompt: &'static str,
        answer: ConsentAnswer,
    },
}

/// Effects returned by [`ConsentMachine`] transitions for the shell/runtime driver to execute.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConsentEffect {
    /// Push the updated prompt view to the shell.
    Push(ConsentAsk),
    /// Resolve all waiters attached to a cookie prompt.
    ResolveCookie {
        waiter_ids: Vec<u64>,
        answer: CookieAnswer,
    },
    /// Resolve the waiter attached to a regno prompt.
    ResolveRegno { prompt_id: u64, answer: RegnoAnswer },
    /// Resolve the waiter attached to a handover prompt.
    ResolveHandover { prompt_id: u64, approved: bool },
    /// Emit a structured UI event or warning log.
    Log(ConsentUiLog),
}

/// Result of evaluating a cookie send gate before prompting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CookieGateCheck {
    Decided(ConsentDecision),
    WaitInFlight { waiter_id: u64 },
    AskLeader,
}

/// Result of completing a leader cookie prompt in [`ConsentMachine::finish_cookie_check`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CookieCheckFinished {
    pub leader_decision: ConsentDecision,
    pub waiter_decision: ConsentDecision,
    pub waiter_ids: Vec<u64>,
    pub save_remembered: bool,
}

/// Result of evaluating a handover send gate before prompting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HandoverGateCheck {
    Decided(ConsentDecision),
    Ask,
}

/// Result of opening (or coalescing into) a cookie prompt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenedCookiePrompt {
    pub prompt_id: u64,
    pub waiter_id: u64,
    pub effects: Vec<ConsentEffect>,
}

/// Result of opening a regno or handover prompt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenedPrompt {
    pub prompt_id: u64,
    pub effects: Vec<ConsentEffect>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct PendingCookiePrompt {
    id: u64,
    flow: String,
    kind: CookieKind,
    payload: CookiePayload,
    action: String,
    server: String,
    waiters: Vec<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct PendingRegnoPrompt {
    id: u64,
    flow: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct PendingHandoverPrompt {
    id: u64,
    flow: String,
    ask: HandoverAsk,
    phase: HandoverSheetPhase,
    awaiting_answer: bool,
}

/// Pure consent state machine: prompt queue, coalescing, waiter bookkeeping, flow grants,
/// remembered kinds and `ConsentAsk` projection. Zero I/O, zero locks, zero clocks.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ConsentMachine {
    remembered: BTreeSet<CookieKind>,
    /// The answer in a flow, and when (unix seconds).
    answered: BTreeMap<(String, CookieKind), (i64, bool)>,
    /// Waiter ids for an in-flight `ask_cookie` of `(flow, kind)`, so concurrent calls share one prompt.
    in_flight: BTreeMap<(String, CookieKind), Vec<u64>>,
    /// Rust-marked unattended flows (background sync, sweep, tests).
    unattended: BTreeSet<String>,
    next_id: u64,
    next_waiter: u64,
    cookie_prompts: Vec<PendingCookiePrompt>,
    regno_prompt: Option<PendingRegnoPrompt>,
    handover_prompt: Option<PendingHandoverPrompt>,
    last_pushed: ConsentAsk,
}

impl ConsentMachine {
    fn alloc_id(&mut self) -> u64 {
        self.next_id = self.next_id.saturating_add(1);
        self.next_id
    }

    fn alloc_waiter(&mut self) -> u64 {
        self.next_waiter = self.next_waiter.saturating_add(1);
        self.next_waiter
    }

    /// Replaces the remembered set loaded from disk (`consent.json`).
    pub fn load_remembered(&mut self, remembered: BTreeSet<CookieKind>) {
        self.remembered = remembered;
    }

    /// Snapshot of the remembered kinds for persisting to `consent.json`.
    pub fn stored(&self) -> StoredConsent {
        StoredConsent {
            remembered: self.remembered.clone(),
        }
    }

    pub fn remembered(&self) -> Vec<CookieKind> {
        self.remembered.iter().copied().collect()
    }

    pub fn is_remembered(&self, kind: CookieKind) -> bool {
        self.remembered.contains(&kind)
    }

    pub fn remember(&mut self, kind: CookieKind) {
        self.remembered.insert(kind);
    }

    pub fn forget_kind(&mut self, kind: CookieKind) {
        self.remembered.remove(&kind);
        self.answered.retain(|(_, answered), _| *answered != kind);
    }

    pub fn forget_all(&mut self) {
        self.remembered.clear();
        self.answered.clear();
    }

    pub fn mark_unattended(&mut self, flow: String) {
        self.unattended.insert(flow);
    }

    pub fn unmark_unattended(&mut self, flow: &str) {
        self.unattended.remove(flow);
    }

    pub fn is_unattended(&self, flow: &str) -> bool {
        self.unattended.contains(flow)
    }

    pub fn has_unattended(&self) -> bool {
        !self.unattended.is_empty()
    }

    /// Whether `flow` has the student on screen.
    pub fn is_attended(
        &self,
        flow: &str,
        shell_watching: bool,
        on_screen: bool,
        shell_unattended: bool,
    ) -> bool {
        !flow.is_empty()
            && shell_watching
            && on_screen
            && !self.unattended.contains(flow)
            && !shell_unattended
    }

    pub fn cookie_prompt_count(&self) -> usize {
        self.cookie_prompts.len()
    }

    /// Highest-priority consent prompt to show now:
    /// active handover asking > first cookie prompt > regno prompt > non-asking handover sheet.
    pub fn current_ask(&self) -> ConsentAsk {
        if let Some(handover) = &self.handover_prompt
            && handover.phase == HandoverSheetPhase::Asking
        {
            return ConsentAsk::Handover {
                id: handover.id,
                flow: handover.flow.clone(),
                ask: handover.ask.clone(),
                phase: handover.phase.clone(),
            };
        }
        if let Some(cookie) = self.cookie_prompts.first() {
            return ConsentAsk::Cookie {
                id: cookie.id,
                flow: cookie.flow.clone(),
                kind: cookie.kind,
                payload: cookie.payload,
                action: cookie.action.clone(),
                server: cookie.server.clone(),
            };
        }
        if let Some(regno) = &self.regno_prompt {
            return ConsentAsk::Regno {
                id: regno.id,
                flow: regno.flow.clone(),
            };
        }
        if let Some(handover) = &self.handover_prompt {
            return ConsentAsk::Handover {
                id: handover.id,
                flow: handover.flow.clone(),
                ask: handover.ask.clone(),
                phase: handover.phase.clone(),
            };
        }
        ConsentAsk::None
    }

    fn push_if_changed(&mut self, effects: &mut Vec<ConsentEffect>) {
        let now = self.current_ask();
        if now != self.last_pushed {
            self.last_pushed = now.clone();
            effects.push(ConsentEffect::Push(now));
        }
    }

    /// Evaluates whether a cookie send for `(flow, kind)` is decided immediately, should wait on
    /// an in-flight leader for the same `(flow, kind)`, or becomes the leader that asks.
    pub fn begin_cookie_check(
        &mut self,
        flow: &str,
        kind: CookieKind,
        ask: bool,
        shell_watching: bool,
        is_attended: bool,
        now_s: i64,
    ) -> CookieGateCheck {
        use ConsentDecision::{Denied, Sent};
        self.answered
            .retain(|_, (at, _)| now_s >= *at && now_s.saturating_sub(*at) < FLOW_GRANT_S);
        if flow.is_empty() || !shell_watching {
            return CookieGateCheck::Decided(Denied(DeniedWhy::NoGate));
        }
        if !is_attended {
            // Account checks and handovers always require the student watching.
            return CookieGateCheck::Decided(Denied(DeniedWhy::Unattended));
        }
        if self.remembered.contains(&kind) {
            return CookieGateCheck::Decided(Sent(SentWhy::Remembered));
        }
        let key = (flow.to_owned(), kind);
        // Checked before `!ask`: a quiet call rides on a yes earlier in its flow. That holds
        // while one flow sends for one action only.
        match self.answered.get(&key) {
            Some((_, true)) => return CookieGateCheck::Decided(Sent(SentWhy::Flow)),
            Some((_, false)) => return CookieGateCheck::Decided(Denied(DeniedWhy::Flow)),
            None => {}
        }
        if !ask {
            return CookieGateCheck::Decided(Denied(DeniedWhy::Quiet));
        }
        match self.in_flight.entry(key) {
            Entry::Occupied(mut entry) => {
                let waiter_id = self.next_waiter.saturating_add(1);
                self.next_waiter = waiter_id;
                entry.get_mut().push(waiter_id);
                CookieGateCheck::WaitInFlight { waiter_id }
            }
            Entry::Vacant(entry) => {
                entry.insert(Vec::new());
                CookieGateCheck::AskLeader
            }
        }
    }

    /// Records the leader's cookie prompt result and wakes any coalesced followers.
    pub fn finish_cookie_check(
        &mut self,
        flow: &str,
        kind: CookieKind,
        answer: CookieAnswer,
        now_s: i64,
    ) -> CookieCheckFinished {
        use ConsentDecision::{Denied, Sent};
        let key = (flow.to_owned(), kind);
        let send = matches!(answer, CookieAnswer::Allow { .. });
        self.answered.insert(key.clone(), (now_s, send));
        let save_remembered = if let CookieAnswer::Allow { remember: true } = answer {
            self.remembered.insert(kind);
            true
        } else {
            false
        };
        let waiter_ids = self.in_flight.remove(&key).unwrap_or_default();
        let (leader_decision, waiter_decision) = if send {
            (Sent(SentWhy::Asked), Sent(SentWhy::Flow))
        } else {
            (Denied(DeniedWhy::Asked), Denied(DeniedWhy::Flow))
        };
        CookieCheckFinished {
            leader_decision,
            waiter_decision,
            waiter_ids,
            save_remembered,
        }
    }

    /// Frees the in-flight leader slot after the leader was cancelled before answering; returns
    /// any queued follower waiter ids so their channels drop and they re-evaluate.
    pub fn cancel_cookie_check(&mut self, flow: &str, kind: CookieKind) -> Vec<u64> {
        self.in_flight
            .remove(&(flow.to_owned(), kind))
            .unwrap_or_default()
    }

    /// Evaluates whether a connected-app handover is already decided or needs the approve sheet.
    pub fn check_handover(
        &self,
        flow: &str,
        shell_watching: bool,
        is_attended: bool,
    ) -> HandoverGateCheck {
        use ConsentDecision::{Denied, Sent};
        if flow.is_empty() || !shell_watching {
            HandoverGateCheck::Decided(Denied(DeniedWhy::NoGate))
        } else if !is_attended {
            HandoverGateCheck::Decided(Denied(DeniedWhy::Unattended))
        } else if self.remembered.contains(&CookieKind::Handover) {
            HandoverGateCheck::Decided(Sent(SentWhy::Remembered))
        } else {
            HandoverGateCheck::Ask
        }
    }

    /// Enqueues a cookie prompt (coalescing identical `(kind, payload, action, server)` asks).
    pub fn open_cookie_prompt(
        &mut self,
        flow: &str,
        kind: CookieKind,
        payload: CookiePayload,
        action: &str,
        server: &str,
    ) -> OpenedCookiePrompt {
        let waiter_id = self.alloc_waiter();
        let mut effects = Vec::new();
        let prompt_id = if let Some(existing) = self.cookie_prompts.iter_mut().find(|p| {
            p.kind == kind && p.payload == payload && p.action == action && p.server == server
        }) {
            existing.waiters.push(waiter_id);
            existing.id
        } else {
            let id = self.alloc_id();
            self.cookie_prompts.push(PendingCookiePrompt {
                id,
                flow: flow.to_owned(),
                kind,
                payload,
                action: action.to_owned(),
                server: server.to_owned(),
                waiters: vec![waiter_id],
            });
            effects.push(ConsentEffect::Log(ConsentUiLog::CookieShown {
                flow: flow.to_owned(),
                kind,
            }));
            id
        };
        self.push_if_changed(&mut effects);
        OpenedCookiePrompt {
            prompt_id,
            waiter_id,
            effects,
        }
    }

    /// Removes a cancelled cookie waiter; closes the prompt if it was the last waiter.
    pub fn drop_cookie_waiter(&mut self, prompt_id: u64, waiter_id: u64) -> Vec<ConsentEffect> {
        if let Some(pos) = self.cookie_prompts.iter().position(|p| p.id == prompt_id)
            && let Some(prompt) = self.cookie_prompts.get_mut(pos)
        {
            prompt.waiters.retain(|wid| *wid != waiter_id);
            if prompt.waiters.is_empty() {
                self.cookie_prompts.remove(pos);
            }
        }
        let mut effects = Vec::new();
        self.push_if_changed(&mut effects);
        effects
    }

    /// Opens the registration-number prompt, dismissing any earlier open regno prompt.
    pub fn open_regno_prompt(&mut self, flow: &str) -> OpenedPrompt {
        let id = self.alloc_id();
        let mut effects = Vec::new();
        if let Some(old) = self.regno_prompt.replace(PendingRegnoPrompt {
            id,
            flow: flow.to_owned(),
        }) {
            effects.push(ConsentEffect::Log(ConsentUiLog::RegnoAnswered {
                flow: old.flow,
                answer: RegnoAnswer::Dismissed,
            }));
            effects.push(ConsentEffect::ResolveRegno {
                prompt_id: old.id,
                answer: RegnoAnswer::Dismissed,
            });
        }
        effects.push(ConsentEffect::Log(ConsentUiLog::RegnoShown {
            flow: flow.to_owned(),
        }));
        self.push_if_changed(&mut effects);
        OpenedPrompt {
            prompt_id: id,
            effects,
        }
    }

    /// Removes the regno prompt if `prompt_id` is still active.
    pub fn drop_regno_prompt(&mut self, prompt_id: u64) -> Vec<ConsentEffect> {
        if self
            .regno_prompt
            .as_ref()
            .is_some_and(|p| p.id == prompt_id)
        {
            self.regno_prompt = None;
        }
        let mut effects = Vec::new();
        self.push_if_changed(&mut effects);
        effects
    }

    /// Opens a handover approve sheet, resolving any replaced asking prompt as denied.
    pub fn open_handover_prompt(&mut self, flow: &str, ask: HandoverAsk) -> OpenedPrompt {
        let id = self.alloc_id();
        let via = ask.asker.as_ref().map_or("-", |a| match a.via {
            KeyKind::Browser => "browser",
            KeyKind::Mcp => "mcp",
        });
        let ip_seen = ask
            .asker
            .as_ref()
            .and_then(|a| a.ip.as_ref())
            .map_or_else(|| "null".to_owned(), |ip| ip.seen.to_string());
        let mut effects = Vec::new();
        if let Some(old) = self.handover_prompt.replace(PendingHandoverPrompt {
            id,
            flow: flow.to_owned(),
            ask,
            phase: HandoverSheetPhase::Asking,
            awaiting_answer: true,
        }) && old.awaiting_answer
        {
            effects.push(ConsentEffect::ResolveHandover {
                prompt_id: old.id,
                approved: false,
            });
        }
        effects.push(ConsentEffect::Log(ConsentUiLog::HandoverShown {
            flow: flow.to_owned(),
            via,
            ip_seen,
        }));
        self.push_if_changed(&mut effects);
        OpenedPrompt {
            prompt_id: id,
            effects,
        }
    }

    /// Removes an asking handover prompt if `prompt_id` is still in `Asking`.
    pub fn drop_handover_prompt(&mut self, prompt_id: u64) -> Vec<ConsentEffect> {
        if self
            .handover_prompt
            .as_ref()
            .is_some_and(|p| p.id == prompt_id && p.phase == HandoverSheetPhase::Asking)
        {
            self.handover_prompt = None;
        }
        let mut effects = Vec::new();
        self.push_if_changed(&mut effects);
        effects
    }

    /// Moves a timed-out asking handover prompt to [`HandoverSheetPhase::Expired`].
    pub fn expire_handover_prompt(&mut self, prompt_id: u64) -> Vec<ConsentEffect> {
        if let Some(prompt) = self.handover_prompt.as_mut()
            && prompt.id == prompt_id
            && prompt.phase == HandoverSheetPhase::Asking
        {
            prompt.awaiting_answer = false;
            prompt.phase = HandoverSheetPhase::Expired;
        }
        let mut effects = Vec::new();
        self.push_if_changed(&mut effects);
        effects
    }

    /// Updates the handover sheet phase for `request_id` after approval.
    pub fn update_handover_status(
        &mut self,
        flow: &str,
        request_id: &str,
        status: &HandoverStatus,
    ) -> Vec<ConsentEffect> {
        let status_name = match status {
            HandoverStatus::Fetching { .. } => "fetching",
            HandoverStatus::Sent => "sent",
            HandoverStatus::Failed { .. } => "failed",
        };
        let mut effects = vec![ConsentEffect::Log(ConsentUiLog::HandoverStatus {
            flow: flow.to_owned(),
            status: status_name,
        })];
        if let Some(prompt) = self.handover_prompt.as_mut()
            && prompt.phase != HandoverSheetPhase::Asking
            && prompt.ask.request_id == request_id
        {
            prompt.phase = match status {
                HandoverStatus::Fetching { .. } => HandoverSheetPhase::Sending,
                HandoverStatus::Sent => HandoverSheetPhase::Sent,
                HandoverStatus::Failed { reason } => HandoverSheetPhase::Failed {
                    reason: reason.clone(),
                },
            };
        }
        self.push_if_changed(&mut effects);
        effects
    }

    /// Delivers the student's answer to prompt `id` (or closes a finished handover sheet).
    pub fn answer(&mut self, id: u64, answer: ConsentAnswer) -> Vec<ConsentEffect> {
        let mut effects = Vec::new();
        if let Some(pos) = self.cookie_prompts.iter().position(|p| p.id == id) {
            let prompt = self.cookie_prompts.remove(pos);
            let (mapped, unexpected) = map_cookie_answer(answer);
            if unexpected {
                effects.push(ConsentEffect::Log(ConsentUiLog::UnexpectedAnswer {
                    id,
                    prompt: "cookie",
                    answer,
                }));
            }
            let (send, remember) = match mapped {
                CookieAnswer::Allow { remember } => (true, remember),
                CookieAnswer::Deny => (false, false),
            };
            effects.push(ConsentEffect::Log(ConsentUiLog::CookieAnswered {
                flow: prompt.flow,
                kind: prompt.kind,
                send,
                remember,
            }));
            effects.push(ConsentEffect::ResolveCookie {
                waiter_ids: prompt.waiters,
                answer: mapped,
            });
        } else if self.regno_prompt.as_ref().is_some_and(|p| p.id == id) {
            if let Some(prompt) = self.regno_prompt.take() {
                let (mapped, unexpected) = map_regno_answer(answer);
                if unexpected {
                    effects.push(ConsentEffect::Log(ConsentUiLog::UnexpectedAnswer {
                        id,
                        prompt: "regno",
                        answer,
                    }));
                }
                effects.push(ConsentEffect::Log(ConsentUiLog::RegnoAnswered {
                    flow: prompt.flow,
                    answer: mapped,
                }));
                effects.push(ConsentEffect::ResolveRegno {
                    prompt_id: prompt.id,
                    answer: mapped,
                });
            }
        } else if self.handover_prompt.as_ref().is_some_and(|p| p.id == id) {
            let asking = self
                .handover_prompt
                .as_ref()
                .is_some_and(|p| p.phase == HandoverSheetPhase::Asking);
            if asking {
                let (approve, unexpected) = map_handover_answer(answer);
                if unexpected {
                    effects.push(ConsentEffect::Log(ConsentUiLog::UnexpectedAnswer {
                        id,
                        prompt: "handover",
                        answer,
                    }));
                }
                if approve {
                    if let Some(prompt) = self.handover_prompt.as_mut() {
                        prompt.phase = HandoverSheetPhase::Sending;
                        let flow = prompt.flow.clone();
                        let prompt_id = prompt.id;
                        let resolve = std::mem::replace(&mut prompt.awaiting_answer, false);
                        effects.push(ConsentEffect::Log(ConsentUiLog::HandoverAnswered {
                            flow,
                            approve: true,
                        }));
                        if resolve {
                            effects.push(ConsentEffect::ResolveHandover {
                                prompt_id,
                                approved: true,
                            });
                        }
                    }
                } else if let Some(prompt) = self.handover_prompt.take() {
                    effects.push(ConsentEffect::Log(ConsentUiLog::HandoverAnswered {
                        flow: prompt.flow,
                        approve: false,
                    }));
                    if prompt.awaiting_answer {
                        effects.push(ConsentEffect::ResolveHandover {
                            prompt_id: prompt.id,
                            approved: false,
                        });
                    }
                }
            } else if matches!(
                answer,
                ConsentAnswer::Handover {
                    answer: HandoverAnswer::Dismiss | HandoverAnswer::Deny
                }
            ) {
                self.handover_prompt = None;
            }
        }
        self.push_if_changed(&mut effects);
        effects
    }

    /// Cancels every open question when the app leaves the screen. A sending/finished handover
    /// sheet stays for its result.
    pub fn on_app_left(&mut self) -> Vec<ConsentEffect> {
        let mut effects = Vec::new();
        for prompt in self.cookie_prompts.drain(..) {
            effects.push(ConsentEffect::Log(ConsentUiLog::CookieAnswered {
                flow: prompt.flow,
                kind: prompt.kind,
                send: false,
                remember: false,
            }));
            effects.push(ConsentEffect::ResolveCookie {
                waiter_ids: prompt.waiters,
                answer: CookieAnswer::Deny,
            });
        }
        if let Some(prompt) = self.regno_prompt.take() {
            effects.push(ConsentEffect::Log(ConsentUiLog::RegnoAnswered {
                flow: prompt.flow,
                answer: RegnoAnswer::Dismissed,
            }));
            effects.push(ConsentEffect::ResolveRegno {
                prompt_id: prompt.id,
                answer: RegnoAnswer::Dismissed,
            });
        }
        if self
            .handover_prompt
            .as_ref()
            .is_some_and(|p| p.phase == HandoverSheetPhase::Asking)
            && let Some(prompt) = self.handover_prompt.take()
            && prompt.awaiting_answer
        {
            effects.push(ConsentEffect::ResolveHandover {
                prompt_id: prompt.id,
                approved: false,
            });
        }
        self.push_if_changed(&mut effects);
        effects
    }
}

#[cfg(test)]
mod tests;
