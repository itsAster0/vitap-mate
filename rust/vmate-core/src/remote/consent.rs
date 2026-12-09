//! Consent before the VTOP session (cookies, and the password where a path sends it) goes to
//! our servers, plus the registration-number and connected-app approve prompts.
//!
//! Thin lock / oneshot / timeout / disk-store / shell-push driver over
//! [`vmate_domain::policy::consent::ConsentMachine`].

use std::collections::HashMap;
use std::mem::DropGuard;
use std::path::PathBuf;
use std::sync::{MutexGuard, PoisonError};

use futures::channel::oneshot;
use tracing::{info, warn};
pub(crate) use vmate_domain::policy::consent::host;
pub use vmate_domain::policy::consent::{ConsentAnswer, ConsentAsk};
use vmate_domain::policy::consent::{
    ConsentDecision, ConsentEffect, ConsentMachine, ConsentUiLog, CookieAnswer, CookieGateCheck,
    CookieKind, CookiePayload, DEFAULT_WAIT_SECS, DeniedWhy, HandoverGateCheck, RegnoAnswer,
    SentWhy, StoredConsent, handover_timeout_ms, wait_ms as domain_wait_ms,
};
use vmate_domain::policy::handover_board::{HandoverAsk, HandoverStatus};
use vmate_domain::policy::problem::CoreError;
use vmate_domain::policy::settings_rows::TunableKey;

use crate::{Core, Shared, traced_sync};

pub(crate) const FILE: &str = "consent.json";

/// The core's consent state ([`Shared::consent`]): pure [`ConsentMachine`] plus the live
/// oneshot channels and `consent.json` path.
#[derive(Default)]
pub(crate) struct State {
    /// `consent.json`, once the core opened.
    path: Option<PathBuf>,
    pub(crate) machine: ConsentMachine,
    cookie_waiters: HashMap<u64, oneshot::Sender<CookieAnswer>>,
    regno_waiters: HashMap<u64, oneshot::Sender<RegnoAnswer>>,
    handover_waiters: HashMap<u64, oneshot::Sender<bool>>,
    in_flight_waiters: HashMap<u64, oneshot::Sender<ConsentDecision>>,
    #[cfg(test)]
    pub(crate) wait_ms_override: Option<u64>,
}

impl Shared {
    pub(crate) fn consent(&self) -> MutexGuard<'_, State> {
        self.consent.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn consent_write(&self) -> MutexGuard<'_, ()> {
        self.consent_write
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

/// Side effects extracted while holding the consent lock, then executed lock-free.
#[derive(Default)]
struct PendingEffects {
    cookies: Vec<(oneshot::Sender<CookieAnswer>, CookieAnswer)>,
    regnos: Vec<(oneshot::Sender<RegnoAnswer>, RegnoAnswer)>,
    handovers: Vec<(oneshot::Sender<bool>, bool)>,
    logs: Vec<ConsentUiLog>,
    push: Option<ConsentAsk>,
}

impl PendingEffects {
    fn collect(state: &mut State, effects: Vec<ConsentEffect>) -> Self {
        let mut pending = Self::default();
        for effect in effects {
            match effect {
                ConsentEffect::Push(ask) => pending.push = Some(ask),
                ConsentEffect::ResolveCookie { waiter_ids, answer } => {
                    for wid in waiter_ids {
                        if let Some(tx) = state.cookie_waiters.remove(&wid) {
                            pending.cookies.push((tx, answer));
                        }
                    }
                }
                ConsentEffect::ResolveRegno { prompt_id, answer } => {
                    if let Some(tx) = state.regno_waiters.remove(&prompt_id) {
                        pending.regnos.push((tx, answer));
                    }
                }
                ConsentEffect::ResolveHandover {
                    prompt_id,
                    approved,
                } => {
                    if let Some(tx) = state.handover_waiters.remove(&prompt_id) {
                        pending.handovers.push((tx, approved));
                    }
                }
                ConsentEffect::Log(log) => pending.logs.push(log),
            }
        }
        pending
    }

    fn run(self, shared: &Shared) {
        for log in self.logs {
            emit_log(log);
        }
        for (tx, answer) in self.cookies {
            #[expect(
                clippy::let_underscore_must_use,
                reason = "waiter dropped its future before we replied"
            )]
            let _ = tx.send(answer);
        }
        for (tx, answer) in self.regnos {
            #[expect(
                clippy::let_underscore_must_use,
                reason = "waiter dropped its future before we replied"
            )]
            let _ = tx.send(answer);
        }
        for (tx, approved) in self.handovers {
            #[expect(
                clippy::let_underscore_must_use,
                reason = "waiter dropped its future before we replied"
            )]
            let _ = tx.send(approved);
        }
        if let Some(ask) = self.push {
            shared.events.shell.update(|view| view.consent = ask);
        }
    }
}

fn run_transition(shared: &Shared, step: impl FnOnce(&mut State) -> Vec<ConsentEffect>) {
    let pending = {
        let mut state = shared.consent();
        let effects = step(&mut state);
        PendingEffects::collect(&mut state, effects)
    };
    pending.run(shared);
}

fn wait_ms(shared: &Shared) -> u64 {
    #[cfg(test)]
    {
        let override_ms = shared.consent().wait_ms_override;
        if let Some(ms) = override_ms {
            return ms;
        }
    }
    let secs = shared.settings.as_ref().map_or(DEFAULT_WAIT_SECS, |store| {
        store.get().tunable(TunableKey::CookieAsk)
    });
    domain_wait_ms(secs)
}

fn log_ui(src: &str, message: &str, flow: &str, fields: &[(&str, String)]) {
    let map: HashMap<String, String> = fields
        .iter()
        .map(|(k, v)| ((*k).to_owned(), v.clone()))
        .collect();
    crate::obs::log_event(
        "info".into(),
        src.into(),
        Some(flow.into()),
        message.into(),
        map,
    );
}

fn emit_log(log: ConsentUiLog) {
    match log {
        ConsentUiLog::CookieShown { flow, kind } => {
            log_ui(
                "ui.consent",
                "shown",
                &flow,
                &[("kind", kind.as_str().into())],
            );
        }
        ConsentUiLog::CookieAnswered {
            flow,
            kind,
            send,
            remember,
        } => {
            log_ui(
                "ui.consent",
                "answered",
                &flow,
                &[
                    ("kind", kind.as_str().into()),
                    ("send", send.to_string()),
                    ("remember", remember.to_string()),
                ],
            );
        }
        ConsentUiLog::RegnoShown { flow } => log_ui("ui.regno", "shown", &flow, &[]),
        ConsentUiLog::RegnoAnswered { flow, answer } => {
            log_ui(
                "ui.regno",
                "answered",
                &flow,
                &[("answer", answer.as_str().into())],
            );
        }
        ConsentUiLog::HandoverShown { flow, via, ip_seen } => {
            log_ui(
                "ui.handover",
                "shown",
                &flow,
                &[("via", via.into()), ("ip_seen", ip_seen)],
            );
        }
        ConsentUiLog::HandoverAnswered { flow, approve } => {
            log_ui(
                "ui.handover",
                "answered",
                &flow,
                &[("approve", approve.to_string())],
            );
        }
        ConsentUiLog::HandoverStatus { flow, status } => {
            log_ui("ui.handover", "status", &flow, &[("status", status.into())]);
        }
        ConsentUiLog::UnexpectedAnswer { id, prompt, answer } => {
            warn!(id, prompt, ?answer, "unexpected consent answer");
        }
    }
}

/// Loads the remembered kinds; called when the core opens.
pub(crate) fn load(core: &Core) {
    let remembered = core
        .read::<StoredConsent>(FILE)
        .unwrap_or_default()
        .remembered;
    let mut state = core.shared.consent();
    state.path = Some(core.at(FILE));
    state.machine.load_remembered(remembered);
}

/// Forgets the remembered kinds and this session's answers (the file goes with `Core::forget`).
pub(crate) fn forget(shared: &Shared) {
    shared.consent().machine.forget_all();
}

/// Persists `stored` to `path` atomically (called under [`Shared::consent_write`], outside
/// [`Shared::consent`]), so callers persist before mutating memory and never diverge on `ENOSPC`.
fn persist_stored(
    fs: &crate::store::fs::Fs,
    path: Option<&PathBuf>,
    stored: &StoredConsent,
) -> Result<(), CoreError> {
    let Some(path) = path else {
        return Ok(());
    };
    let bytes = serde_json::to_vec(stored).map_err(std::io::Error::other)?;
    fs.write_atomic(path, &bytes)?;
    Ok(())
}

/// Whether `flow` has the student on screen (no shell watching, no flow, backgrounded or
/// unattended: no).
pub(crate) fn attended(shared: &Shared, flow: &str) -> bool {
    let watching = shared.events.shell.watching();
    let on_screen = shared.events.on_screen();
    if flow.is_empty() || !watching || !on_screen || shared.consent().machine.is_unattended(flow) {
        return false;
    }
    let shell_unattended = shared.events.is_flow_unattended(flow);
    shared
        .consent()
        .machine
        .is_attended(flow, watching, on_screen, shell_unattended)
}

/// Cancels every open consent question when the app leaves the screen. A sending/finished
/// handover sheet stays for its result.
pub(crate) fn on_app_left(shared: &Shared) {
    run_transition(shared, |state| state.machine.on_app_left());
}

/// Resolves a prompt by `id` from [`Core::consent_answer`].
pub(crate) fn answer_shared(shared: &Shared, id: u64, answer: ConsentAnswer) {
    run_transition(shared, |state| state.machine.answer(id, answer));
}

async fn ask_cookie(
    shared: &Shared,
    flow: &str,
    kind: CookieKind,
    payload: CookiePayload,
    action: &str,
    server: &str,
) -> CookieAnswer {
    if !shared.events.on_screen() {
        return CookieAnswer::Deny;
    }
    let (prompt_id, waiter_id, rx, pending) = {
        let mut state = shared.consent();
        let opened = state
            .machine
            .open_cookie_prompt(flow, kind, payload, action, server);
        let (tx, rx) = oneshot::channel();
        state.cookie_waiters.insert(opened.waiter_id, tx);
        let pending = PendingEffects::collect(&mut state, opened.effects);
        (opened.prompt_id, opened.waiter_id, rx, pending)
    };
    let guard = DropGuard::new((), |()| {
        run_transition(shared, |state| {
            state.cookie_waiters.remove(&waiter_id);
            state.machine.drop_cookie_waiter(prompt_id, waiter_id)
        });
    });
    pending.run(shared);
    let result = shared.runtime.timeout(wait_ms(shared), rx).await;
    DropGuard::dismiss(guard);
    match result {
        Ok(Ok(answer)) => answer,
        Ok(Err(_)) => CookieAnswer::Deny,
        Err(_) => {
            answer_shared(
                shared,
                prompt_id,
                ConsentAnswer::Cookie {
                    answer: CookieAnswer::Deny,
                },
            );
            CookieAnswer::Deny
        }
    }
}

/// Shows the "Share your registration number?" sheet and awaits the student's answer.
pub(crate) async fn ask_regno(shared: &Shared, flow: &str) -> RegnoAnswer {
    if !shared.events.on_screen() {
        return RegnoAnswer::Dismissed;
    }
    let (prompt_id, rx, pending) = {
        let mut state = shared.consent();
        let opened = state.machine.open_regno_prompt(flow);
        let (tx, rx) = oneshot::channel();
        let pending = PendingEffects::collect(&mut state, opened.effects);
        state.regno_waiters.insert(opened.prompt_id, tx);
        (opened.prompt_id, rx, pending)
    };
    let guard = DropGuard::new((), |()| {
        run_transition(shared, |state| {
            state.regno_waiters.remove(&prompt_id);
            state.machine.drop_regno_prompt(prompt_id)
        });
    });
    pending.run(shared);
    let result = shared.runtime.timeout(wait_ms(shared), rx).await;
    DropGuard::dismiss(guard);
    match result {
        Ok(Ok(answer)) => answer,
        Ok(Err(_)) => RegnoAnswer::Dismissed,
        Err(_) => {
            answer_shared(
                shared,
                prompt_id,
                ConsentAnswer::Regno {
                    answer: RegnoAnswer::Dismissed,
                },
            );
            RegnoAnswer::Dismissed
        }
    }
}

/// Shows the handover approve sheet and awaits Approve or Deny (or timeout -> Expired).
async fn ask_handover(shared: &Shared, flow: &str, ask: HandoverAsk) -> bool {
    if !shared.events.on_screen() {
        return false;
    }
    let limit = handover_timeout_ms(
        wait_ms(shared),
        ask.expires_at,
        shared.runtime.clock().now_ms(),
    );
    let (prompt_id, rx, pending) = {
        let mut state = shared.consent();
        let opened = state.machine.open_handover_prompt(flow, ask);
        let (tx, rx) = oneshot::channel();
        let pending = PendingEffects::collect(&mut state, opened.effects);
        state.handover_waiters.insert(opened.prompt_id, tx);
        (opened.prompt_id, rx, pending)
    };
    let guard = DropGuard::new((), |()| {
        run_transition(shared, |state| {
            state.handover_waiters.remove(&prompt_id);
            state.machine.drop_handover_prompt(prompt_id)
        });
    });
    pending.run(shared);
    let result = shared.runtime.timeout(limit, rx).await;
    DropGuard::dismiss(guard);
    match result {
        Ok(Ok(approved)) => approved,
        Ok(Err(_)) => false,
        Err(_) => {
            run_transition(shared, |state| {
                state.handover_waiters.remove(&prompt_id);
                state.machine.expire_handover_prompt(prompt_id)
            });
            false
        }
    }
}

/// Whether the session may go to `server` for `action` now. With `ask` false (a call the
/// student didn't start) only a remembered yes sends. Logs the decision, never the session.
pub(crate) async fn allowed(
    shared: &Shared,
    flow: &str,
    kind: CookieKind,
    payload: CookiePayload,
    action: &str,
    server: &str,
    ask: bool,
) -> bool {
    let decision = decide(shared, flow, kind, payload, action, server, ask).await;
    info!(
        kind = kind.as_str(),
        decision = decision.as_str(),
        "cookie consent"
    );
    decision.is_sent()
}

async fn decide(
    shared: &Shared,
    flow: &str,
    kind: CookieKind,
    payload: CookiePayload,
    action: &str,
    server: &str,
    ask: bool,
) -> ConsentDecision {
    loop {
        let shell_watching = shared.events.shell.watching();
        let is_attended = attended(shared, flow);
        let wait_rx = {
            let mut state = shared.consent();
            let now = shared.unix_now();
            match state.machine.begin_cookie_check(
                flow,
                kind,
                ask,
                shell_watching,
                is_attended,
                now,
            ) {
                CookieGateCheck::Decided(decision) => return decision,
                CookieGateCheck::WaitInFlight { waiter_id } => {
                    let (tx, rx) = oneshot::channel();
                    state.in_flight_waiters.insert(waiter_id, tx);
                    Some(rx)
                }
                CookieGateCheck::AskLeader => None,
            }
        };
        if let Some(rx) = wait_rx {
            // Leader completed -> use its decision; leader cancelled -> loop and re-evaluate.
            if let Ok(decision) = rx.await {
                return decision;
            }
            continue;
        }
        // A leader cancelled before it answers frees the slot, so a waiter asks again.
        let guard = DropGuard::new((), |()| {
            let mut state = shared.consent();
            for wid in state.machine.cancel_cookie_check(flow, kind) {
                state.in_flight_waiters.remove(&wid);
            }
        });
        let answer = ask_cookie(shared, flow, kind, payload, action, server).await;
        // Persist remembered consent before mutating in-memory state (outside `Shared::consent`),
        // downgrading to remember=false if disk persistence fails so memory never diverges from disk.
        let wants_remember = matches!(answer, CookieAnswer::Allow { remember: true });
        let _write_guard = wants_remember.then(|| shared.consent_write());
        let effective_answer = if wants_remember {
            let (path, mut stored) = {
                let state = shared.consent();
                (state.path.clone(), state.machine.stored())
            };
            stored.remembered.insert(kind);
            if let Err(error) = persist_stored(&shared.fs, path.as_ref(), &stored) {
                warn!(%error, "consent not saved");
                CookieAnswer::Allow { remember: false }
            } else {
                CookieAnswer::Allow { remember: true }
            }
        } else {
            answer
        };
        let (decision, waiter_decision, waiters) = {
            let mut state = shared.consent();
            let now = shared.unix_now();
            let finished = state
                .machine
                .finish_cookie_check(flow, kind, effective_answer, now);
            let waiters: Vec<_> = finished
                .waiter_ids
                .into_iter()
                .filter_map(|wid| state.in_flight_waiters.remove(&wid))
                .collect();
            DropGuard::dismiss(guard);
            (finished.leader_decision, finished.waiter_decision, waiters)
        };
        drop(_write_guard);
        for tx in waiters {
            #[expect(
                clippy::let_underscore_must_use,
                reason = "waiter dropped its future before we replied"
            )]
            let _ = tx.send(waiter_decision);
        }
        return decision;
    }
}

/// Whether the session may go to a connected app for `ask`: only with the student on screen,
/// then a remembered yes for [`CookieKind::Handover`] or Approve on the sheet. Logs the decision
/// like [`allowed`], never the session.
pub(crate) async fn allowed_handover(shared: &Shared, flow: &str, ask: HandoverAsk) -> bool {
    let shell_watching = shared.events.shell.watching();
    let is_attended = attended(shared, flow);
    let gate = shared
        .consent()
        .machine
        .check_handover(flow, shell_watching, is_attended);
    let decision = match gate {
        HandoverGateCheck::Decided(decision) => decision,
        HandoverGateCheck::Ask => {
            if ask_handover(shared, flow, ask).await {
                ConsentDecision::Sent(SentWhy::Asked)
            } else {
                ConsentDecision::Denied(DeniedWhy::Asked)
            }
        }
    };
    info!(
        kind = CookieKind::Handover.as_str(),
        decision = decision.as_str(),
        "cookie consent"
    );
    decision.is_sent()
}

/// Tells the app how request `request_id`'s answer is going (notification and sheet phase).
pub(crate) fn handover_status(
    shared: &Shared,
    flow: &str,
    request_id: &str,
    status: HandoverStatus,
) {
    run_transition(shared, |state| {
        state
            .machine
            .update_handover_status(flow, request_id, &status)
    });
    shared.events.tell("handover_status", |e| {
        e.on_handover_status(flow.to_string(), request_id.to_string(), status);
    });
}

impl Core {
    /// Delivers the student's answer to consent prompt `id` (or closes a finished handover sheet).
    pub fn consent_answer(&self, flow: String, id: u64, answer: ConsentAnswer) {
        #[expect(
            clippy::let_underscore_must_use,
            reason = "traced_sync already logs the error"
        )]
        let _ = traced_sync("consent_answer", &flow, || {
            answer_shared(&self.shared, id, answer);
            Ok(())
        });
    }

    /// The kinds the student ticked "don't ask again" for.
    pub fn cookie_consent_remembered(&self, flow: String) -> Vec<CookieKind> {
        #[expect(
            clippy::let_underscore_must_use,
            reason = "traced_sync already logs the error"
        )]
        let _ = traced_sync("cookie_consent_remembered", &flow, || Ok(()));
        self.shared.consent().machine.remembered()
    }

    /// Remembers a yes for `kind` given in the app's own words, as "Don't ask again" in the
    /// dialog would (choosing Server fetch already says the cookie goes to the server).
    pub fn remember_cookie_consent(&self, flow: String, kind: CookieKind) -> Result<(), CoreError> {
        traced_sync("remember_cookie_consent", &flow, || {
            let _write = self.shared.consent_write();
            let (path, mut stored) = {
                let state = self.shared.consent();
                (state.path.clone(), state.machine.stored())
            };
            stored.remembered.insert(kind);
            persist_stored(&self.shared.fs, path.as_ref(), &stored)?;
            self.shared.consent().machine.remember(kind);
            info!(?kind, "cookie consent remembered");
            Ok(())
        })
    }

    /// Asks every time again for `kind` only (the other kinds' ticks stay).
    pub fn forget_cookie_consent(&self, flow: String, kind: CookieKind) -> Result<(), CoreError> {
        traced_sync("forget_cookie_consent", &flow, || {
            let _write = self.shared.consent_write();
            let (path, mut stored) = {
                let state = self.shared.consent();
                (state.path.clone(), state.machine.stored())
            };
            stored.remembered.remove(&kind);
            persist_stored(&self.shared.fs, path.as_ref(), &stored)?;
            self.shared.consent().machine.forget_kind(kind);
            info!(?kind, "cookie consent forgotten");
            Ok(())
        })
    }

    /// Asks every time again.
    pub fn reset_cookie_consent(&self, flow: String) -> Result<(), CoreError> {
        traced_sync("reset_cookie_consent", &flow, || {
            let _write = self.shared.consent_write();
            match self.shared.fs.remove_file(&self.at(FILE)) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                    return Err(error.into());
                }
                _ => {}
            }
            forget(&self.shared);
            info!("cookie consent reset");
            Ok(())
        })
    }
}

#[cfg(test)]
pub(crate) mod tests;
