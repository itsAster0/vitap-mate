//! OTP auto-fill's I/O: the student's pick as settings, forwarding and Gmail have it
//! ([`Core::autofill_state`]), one look at the source in use ([`Core::pull_otp`]), the wait
//! between looks ([`Wake`]), and background sync's solver ([`Core::solve_otp`]) over
//! [`vmate_domain::policy::otp_autofill`]'s rules. The OTP sheet's auto-fill is
//! [`crate::otp_entry`]'s. Never logs a code.

use std::sync::Arc;

use tracing::{info, warn};

use crate::Core;
use crate::host::PlatformCleanup;
use crate::remote::backend::LiveListener;
use vmate_domain::contract::{GmailError, GmailOtp, LiveError, LiveTopic};
use vmate_domain::policy::otp_autofill::{
    AutofillState, PullFailure, Solve, SolveEffect, SolveEvent, next,
};
use vmate_domain::policy::problem::{CoreError, ForwardingOffKind};
use vmate_domain::policy::settings_rows::OtpSource;
use vmate_domain::policy::sync_health::PauseReason;

/// A wait woken by forwarded mail still ends this soon, so the loop can check its deadline.
const BACKSTOP_MS: u64 = 30_000;

/// A code one look found; `gmail`, the message it came in.
pub(crate) struct Pulled {
    pub(crate) code: String,
    pub(crate) gmail: Option<GmailOtp>,
}

/// Why a look found nothing to try.
pub(crate) enum PullError {
    /// Offline, or anything else worth another look.
    Retry,
    /// Gmail refused for good (not a network failure).
    Gmail(GmailError),
    /// The forwarding address is gone.
    ForwardingOff {
        kind: ForwardingOffKind,
        reason: String,
    },
}

impl Core {
    /// The auto-fill pick and how each source stands now.
    pub(crate) fn autofill_state(&self, flow: &str) -> AutofillState {
        let uses = self.forwarding_status(flow.into()).uses();
        let gmail = self.gmail_account(flow.into());
        AutofillState {
            picked: self.settings().otp_source,
            forwarding_usable: uses.usable_for_autofill,
            forwarding_ready_for_sync: uses.ready_for_sync,
            gmail_connected: gmail.is_some(),
            gmail_needs_reconnect: gmail.is_some_and(|account| account.needs_reconnect),
        }
    }

    /// One look in `source` for VTOP's code mailed since `since` (unix seconds), skipping the
    /// Gmail messages in `read`.
    pub(crate) async fn pull_otp(
        &self,
        flow: &str,
        source: OtpSource,
        since: u64,
        read: &[String],
    ) -> Result<Option<Pulled>, PullError> {
        let since = i64::try_from(since).unwrap_or(i64::MAX);
        match source {
            OtpSource::Forwarding => match self.fetch_forwarded_otp(flow.into(), since).await {
                Ok(code) => Ok(code.map(|code| Pulled { code, gmail: None })),
                Err(CoreError::ForwardingOff { kind, reason }) => {
                    Err(PullError::ForwardingOff { kind, reason })
                }
                Err(error) => {
                    warn!(error = error.kind(), "otp pull failed");
                    Err(PullError::Retry)
                }
            },
            OtpSource::Gmail => {
                let found = self
                    .gmail_find_otp(flow.into(), since.saturating_mul(1000), read.to_vec())
                    .await;
                match found {
                    Ok(otp) => Ok(otp.map(|otp| Pulled {
                        code: otp.code.clone(),
                        gmail: Some(otp),
                    })),
                    Err(error) => {
                        warn!(error = error.id(), "gmail pull failed");
                        match error {
                            GmailError::Unreachable { .. } | GmailError::Offline { .. } => {
                                Err(PullError::Retry)
                            }
                            error => Err(PullError::Gmail(error)),
                        }
                    }
                }
            }
        }
    }

    /// Gets VTOP's pending OTP, mailed at `issued_at` (unix seconds; None: unknown), accepted
    /// with nobody watching (background sync), from the auto-fill in use. None when it worked,
    /// else why not, so the run can stop quietly and show it.
    pub(crate) async fn solve_otp(
        self: &Arc<Self>,
        flow: &str,
        issued_at: Option<u64>,
    ) -> Option<PauseReason> {
        let clock = self.shared.runtime.clock().clone();
        let now = move || u64::try_from(clock.now_ms() / 1000).unwrap_or(0);
        let (mut solve, mut effect) =
            match Solve::start(&self.autofill_state(flow), issued_at, now()) {
                Ok(started) => started,
                Err(why) => return Some(why),
            };
        let source = solve.source();
        let wake = Wake::new(self, flow, source);
        // Gmail messages already read, and the last one, tidied once VTOP takes a code.
        let mut read = Vec::new();
        let mut gmail = None;
        loop {
            let deadline = solve.deadline();
            let event = match effect {
                SolveEffect::Done { why } => return why,
                SolveEffect::Resend => match self.resend_otp(flow.into()).await {
                    Ok(sent_at) => {
                        info!("otp resent");
                        SolveEvent::Resent {
                            sent_at,
                            now: now(),
                        }
                    }
                    Err(error) => {
                        warn!(error = error.kind(), "otp resend failed");
                        SolveEvent::ResendFailed
                    }
                },
                SolveEffect::Pull { since, after_ms } => {
                    let look = async {
                        if after_ms > 0 {
                            wake.next(self, after_ms).await;
                        }
                        self.pull_otp(flow, source, since, &read).await
                    };
                    match self.before(deadline, look).await {
                        None => SolveEvent::Expired,
                        Some(Ok(pulled)) => SolveEvent::Pulled {
                            code: pulled.map(|pulled| {
                                if let Some(otp) = pulled.gmail {
                                    read.push(otp.message_id.clone());
                                    gmail = Some(otp);
                                }
                                pulled.code
                            }),
                        },
                        Some(Err(error)) => SolveEvent::PullFailed(self.pull_failure(flow, error)),
                    }
                }
                SolveEffect::Submit { code } => {
                    match self
                        .before(deadline, self.submit_otp(flow.into(), code))
                        .await
                    {
                        None => SolveEvent::Expired,
                        Some(Ok(())) => {
                            // The app's prompt for the same sign-in, if open, closes by itself.
                            info!(source = ?source, "otp accepted");
                            if let Some(otp) = gmail.take() {
                                self.gmail_tidy_up(flow.into(), otp).await;
                            }
                            SolveEvent::Accepted
                        }
                        Some(Err(CoreError::OtpRejected { .. })) => {
                            info!("otp turned down");
                            SolveEvent::Rejected
                        }
                        Some(Err(error)) => {
                            warn!(error = error.kind(), "otp submit failed");
                            SolveEvent::SubmitFailed
                        }
                    }
                }
            };
            (solve, effect) = next(solve, event);
        }
    }

    /// `work`'s output, or None once `deadline` (unix seconds) passes first.
    async fn before<T>(&self, deadline: u64, work: impl Future<Output = T>) -> Option<T> {
        let deadline_ms = i64::try_from(deadline.saturating_mul(1000)).unwrap_or(i64::MAX);
        let left = u64::try_from(deadline_ms - self.shared.runtime.now_ms()).unwrap_or(0);
        if left == 0 {
            return None;
        }
        self.shared.runtime.timeout(left, work).await.ok()
    }

    fn pull_failure(&self, flow: &str, error: PullError) -> PullFailure {
        if !matches!(error, PullError::Retry) {
            // The address is gone or Google refused: settings show it.
            self.platform_cleanup(PlatformCleanup::MailSourcesChanged);
        }
        match error {
            PullError::Retry => PullFailure::Retry,
            PullError::ForwardingOff { kind, .. } => PullFailure::ForwardingOff { kind },
            PullError::Gmail(error) => PullFailure::GmailRefused {
                code: error.id(),
                reconnect: self
                    .gmail_account(flow.into())
                    .is_some_and(|account| account.needs_reconnect),
            },
        }
    }
}

/// The wait between looks: with forwarding while the app is on screen, until forwarded mail
/// lands (at most [`BACKSTOP_MS`]); else, or once mail can't be followed, the interval.
pub(crate) struct Wake {
    woken: Option<smol::channel::Receiver<()>>,
    _watch: Option<smol::Task<()>>,
}

impl Wake {
    pub(crate) fn new(core: &Arc<Core>, flow: &str, source: OtpSource) -> Self {
        if source != OtpSource::Forwarding {
            return Self {
                woken: None,
                _watch: None,
            };
        }
        let (tx, woken) = smol::channel::bounded(1);
        let (core_run, flow_run) = (core.clone(), flow.to_owned());
        let watch = core.shared.runtime.spawn(flow, async move {
            let listener = Arc::new(Woken(tx.clone()));
            match core_run
                .live_watch(flow_run, LiveTopic::MailInbox, listener)
                .await
            {
                // Followed until this task is dropped, which stops the watch.
                Ok(_watch) => std::future::pending::<()>().await,
                Err(_) => {
                    tx.close();
                }
            }
        });
        Self {
            woken: Some(woken),
            _watch: Some(watch),
        }
    }

    pub(crate) async fn next(&self, core: &Core, interval_ms: u64) {
        let runtime = &core.shared.runtime;
        match &self.woken {
            Some(woken) if core.events.on_screen() => {
                if let Ok(Err(_closed)) = runtime.timeout(BACKSTOP_MS, woken.recv()).await {
                    runtime.sleep(interval_ms).await;
                }
            }
            _ => runtime.sleep(interval_ms).await,
        }
    }
}

/// Wakes [`Wake`] on each change of the inbox; closes it when the inbox can't be followed.
struct Woken(smol::channel::Sender<()>);

impl LiveListener for Woken {
    fn on_change(&self) {
        // Full means a wake is already waiting: changes coalesce.
        #[expect(
            clippy::let_underscore_must_use,
            reason = "a full or closed channel already says what this would"
        )]
        let _ = self.0.try_send(());
    }

    fn on_error(&self, error: LiveError) {
        if matches!(error, LiveError::NoIdentity { .. }) {
            self.0.close();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_solve_without_autofill_set_up_stops_at_once() {
        let dir = std::env::temp_dir().join(format!("vtop-ffi-solve-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let core = Core::for_test(&dir).into_arc();
        assert_eq!(
            smol::block_on(core.solve_otp("f", Some(1))),
            Some(PauseReason::NotSetUp)
        );
    }
}
