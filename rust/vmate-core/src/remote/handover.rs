//! A connected app's request for this phone's VTOP session (`vtop_cookie_request`), from FCM,
//! `sessions:pending` or its notification's tap. Rust keeps each request's lifecycle
//! (`vmate_domain::policy::handover_board`) and answers it once, within a deadline; Android only does what
//! [`HandoverEffect`]s say: post or cancel the notification and start the answer. The answer
//! asks the student through `consent::allowed` ([`Core::session_cookies`]). No request ids,
//! cookies or notification contents are logged.

use std::sync::{MutexGuard, PoisonError};

use futures::future::{Either, select};
use tracing::info;

use crate::remote::consent;
use crate::{Core, Shared, traced, traced_sync};
use vmate_domain::policy::handover_board::{
    Board, HandoverEffect, HandoverEvent, HandoverStatus, Start,
};
use vmate_domain::policy::problem::CoreError;

/// Sent in place of the session when the answer took too long.
const TIMEOUT: &str = "The phone took too long to sign in to VTOP.";

impl Core {
    /// What to do about `event`: notify while the app is away, answer once on screen or on a
    /// tap, drop expired requests and duplicates. No I/O.
    pub fn handover(&self, flow: String, event: HandoverEvent) -> Vec<HandoverEffect> {
        traced_sync("handover", &flow, || {
            if !self.feature_flags().connected_apps {
                return Ok(Vec::new());
            }
            let now = self.shared.runtime.clock().now_ms();
            let (kind, effects) = self.shared.handover().handle_event(event, now);
            let count =
                |want: fn(&HandoverEffect) -> bool| effects.iter().filter(|e| want(e)).count();
            info!(
                event = kind,
                notify = count(|e| matches!(e, HandoverEffect::Notify { .. })),
                answer = count(|e| matches!(e, HandoverEffect::Answer { .. })),
                cancel = count(|e| matches!(e, HandoverEffect::Cancel { .. })),
                "session request"
            );
            Ok(effects)
        })
        .unwrap_or_default()
    }

    /// Answers request `request_id` for `attempt` (a [`HandoverEffect::Answer`]): this phone's
    /// VTOP session with the student saying yes, or why not. Past `limit_secs` the answer is
    /// dropped and the timeout sent instead, so the server gets one answer. A request expired
    /// or answered meanwhile sends nothing. A failure is sent too, then returned.
    pub async fn answer_handover(
        &self,
        flow: String,
        request_id: String,
        attempt: u64,
        limit_secs: u32,
    ) -> Result<(), CoreError> {
        traced("answer_handover", &flow, async {
            if !self.feature_flags().connected_apps {
                return Ok(());
            }
            let now = self.shared.runtime.clock().now_ms();
            let start = self.shared.handover().start(&request_id, attempt, now);
            match start {
                Start::Run => {}
                skipped => {
                    info!(?skipped, "session request not answered");
                    return Ok(());
                }
            }
            let mut held = Held {
                shared: &self.shared,
                request_id: &request_id,
                attempt,
                finished: false,
            };
            // In a block, so a late answer is dropped before the timeout goes.
            let answered = {
                let answer = std::pin::pin!(self.answer_session_request(&flow, &request_id));
                let late = std::pin::pin!(
                    self.shared
                        .runtime
                        .clock()
                        .sleep(u64::from(limit_secs).saturating_mul(1_000))
                );
                match select(answer, late).await {
                    Either::Left((answered, _)) => Some(answered),
                    Either::Right(_) => None,
                }
            };
            let result = match answered {
                Some(answered) => answered,
                None => {
                    info!(limit_secs, "session request timed out");
                    let timeout = Err(CoreError::Other {
                        reason: TIMEOUT.into(),
                    });
                    // An approved answer's notification stops spinning.
                    consent::handover_status(
                        &self.shared,
                        &flow,
                        &request_id,
                        HandoverStatus::Failed {
                            reason: TIMEOUT.into(),
                        },
                    );
                    self.answer_with(&flow, &request_id, timeout)
                        .await
                        .map(|_| ())
                }
            };
            held.finished = true;
            let now = self.shared.runtime.clock().now_ms();
            self.shared.handover().finish(&request_id, attempt, now);
            result
        })
        .await
    }
}

impl Shared {
    fn handover(&self) -> MutexGuard<'_, Board> {
        self.handover.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// An answer in progress: dropped before it finished (the app cancelled it), it lets go of the
/// request.
struct Held<'a> {
    shared: &'a Shared,
    request_id: &'a str,
    attempt: u64,
    finished: bool,
}

impl Drop for Held<'_> {
    fn drop(&mut self) {
        if !self.finished {
            info!("session request answer cancelled");
            let now = self.shared.runtime.clock().now_ms();
            (self.shared.handover()).abandon(self.request_id, self.attempt, now);
        }
    }
}

#[cfg(test)]
mod tests;
