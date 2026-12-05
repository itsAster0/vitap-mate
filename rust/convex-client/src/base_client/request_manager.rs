// Adapted from convex 0.10.2 (https://github.com/get-convex/convex-rs), src/base_client/request_manager.rs.
// Copyright 2024 Convex, Inc. Licensed under the Apache License, Version 2.0
// (http://www.apache.org/licenses/LICENSE-2.0); see NOTICE at the repo root.
// Modified for vitapmate: futures' oneshot instead of tokio's; a dropped receiver's log leaves the
// result out (it can hold a message body); a ConvexError completes its request at once; a request
// whose receiver was dropped isn't sent again on reconnect.

use std::collections::{BTreeMap, VecDeque};

use futures::channel::oneshot;

use super::{FunctionResult, ReconnectProtocolReason};
use crate::wire::{ClientMessage, Timestamp};

#[derive(Copy, Clone, PartialOrd, Ord, PartialEq, Eq, Debug)]
pub struct RequestId(u32);

impl RequestId {
    pub fn new(id: u32) -> Self {
        Self(id)
    }
}

#[derive(Copy, Clone, PartialEq, PartialOrd, Ord, Eq)]
pub enum RequestType {
    Mutation,
    Action,
}

#[derive(Clone, PartialEq, PartialOrd, Ord, Eq)]
pub enum RequestStatus {
    Requested,
    Completed,
}

#[derive(Clone, PartialEq, Eq)]
pub struct Request {
    pub typ: RequestType,
    pub status: RequestStatus,
    pub sent: bool,
    pub ts: Option<Timestamp>,
    pub value: Option<FunctionResult>,
    pub message: ClientMessage,
}

impl Request {
    pub fn new(typ: RequestType, message: ClientMessage) -> Self {
        Self {
            typ,
            status: RequestStatus::Requested,
            sent: false,
            ts: None,
            value: None,
            message,
        }
    }
}

pub struct RequestManager {
    ongoing_requests: BTreeMap<RequestId, (Request, oneshot::Sender<FunctionResult>)>,
}

impl RequestManager {
    pub fn new() -> Self {
        Self {
            ongoing_requests: BTreeMap::new(),
        }
    }

    pub fn len(&self) -> usize {
        self.ongoing_requests.len()
    }

    fn debug_assert_invariants(&self) {
        for (request, _) in self.ongoing_requests.values() {
            match request.status {
                RequestStatus::Requested => {
                    debug_assert!(
                        request.ts.is_none() && request.value.is_none(),
                        "requested entry must not carry a result or timestamp"
                    );
                }
                RequestStatus::Completed => {
                    debug_assert!(
                        request.typ == RequestType::Mutation
                            && request.ts.is_some()
                            && request.value.is_some(),
                        "only mutations waiting on a timestamp fence stay completed"
                    );
                }
            }
        }
    }

    pub fn update_request(
        &mut self,
        request_id: &RequestId,
        request_type: RequestType,
        value: FunctionResult,
        ts: Option<Timestamp>,
    ) -> Result<(), ReconnectProtocolReason> {
        let Some((request, _)) = self.ongoing_requests.get_mut(request_id) else {
            return Err("Invalid request id from server".to_string());
        };
        if request.typ != request_type {
            return Err("Mismatched request type from server".to_string());
        }
        if request.status == RequestStatus::Completed {
            return Err("Duplicate response for completed request".to_string());
        }
        // vitapmate: a `ConvexError` completes at once too; upstream waits for the next
        // transition, which may not come for a long time.
        let errored = matches!(
            value,
            FunctionResult::ErrorMessage(_) | FunctionResult::ConvexError(_)
        );
        request.value = Some(value);
        request.ts = ts;
        request.status = RequestStatus::Completed;

        // Actions, errored mutations, and mutations without a timestamp fence complete immediately.
        if request_type == RequestType::Action || errored || ts.is_none() {
            self.remove_and_notify_one(request_id);
        }
        self.debug_assert_invariants();
        Ok(())
    }

    pub fn remove_and_notify_completed(&mut self, ts: Timestamp) {
        let completed_requests: Vec<RequestId> = self
            .ongoing_requests
            .iter()
            .filter_map(|(id, (request, _))| {
                let completed = request.status == RequestStatus::Completed
                    && request.ts.is_some_and(|request_ts| request_ts <= ts);
                completed.then_some(*id)
            })
            .collect();
        for id in &completed_requests {
            self.remove_and_notify_one(id);
        }
        self.debug_assert_invariants();
    }

    fn remove_and_notify_one(&mut self, request_id: &RequestId) {
        let Some((request, sender)) = self.ongoing_requests.remove(request_id) else {
            return;
        };
        debug_assert!(request.status == RequestStatus::Completed);
        debug_assert!(request.value.is_some());
        let Some(value) = request.value else {
            return;
        };
        if sender.send(value).is_err() {
            tracing::info!("Request {request_id:?} completed, but result receiver was dropped");
        }
    }

    pub fn track_request(
        &mut self,
        message: &ClientMessage,
        request_id: RequestId,
        request_type: RequestType,
    ) -> oneshot::Receiver<FunctionResult> {
        debug_assert!(
            !self.ongoing_requests.contains_key(&request_id),
            "duplicate request id {request_id:?}"
        );
        let (tx, rx) = oneshot::channel();
        let request = Request::new(request_type, message.clone());
        self.ongoing_requests.insert(request_id, (request, tx));
        self.debug_assert_invariants();
        rx
    }

    pub fn mark_sent(&mut self, request_id: RequestId) {
        if let Some((request, _)) = self.ongoing_requests.get_mut(&request_id) {
            request.sent = true;
        }
    }

    pub fn restart(&mut self) -> VecDeque<ClientMessage> {
        // vitapmate: a request whose caller gave up (timed out) isn't kept or sent again, so a
        // write the phone reported as failed doesn't run later on its own.
        self.ongoing_requests
            .retain(|_, (_, sender)| !sender.is_canceled());
        // Actions are non-idempotent: fail and remove any in-flight action that was already sent
        // on a previous socket rather than executing it twice (matching upstream convex-rs).
        // Actions queued while disconnected (`!request.sent`) have never been sent yet and proceed.
        let sent_actions: Vec<RequestId> = self
            .ongoing_requests
            .iter()
            .filter_map(|(id, (request, _))| {
                (request.typ == RequestType::Action && request.sent).then_some(*id)
            })
            .collect();
        for id in sent_actions {
            if let Some((_, sender)) = self.ongoing_requests.remove(&id)
                && sender
                    .send(FunctionResult::ErrorMessage(
                        "Connection lost while action was in flight".into(),
                    ))
                    .is_err()
            {
                tracing::info!(
                    "Action {id:?} failed on reconnect, but result receiver was dropped"
                );
            }
        }
        // Already-completed mutations stay tracked until the post-reconnect transition reaches
        // their commit timestamp (guaranteed via `max_observed_timestamp` in `Connect`), and must
        // not be re-sent on the wire. Only unanswered `Requested` calls are re-sent, in ascending
        // `RequestId` submission order.
        let messages = self
            .ongoing_requests
            .values()
            .filter(|(request, _)| request.status == RequestStatus::Requested)
            .map(|(request, _)| request.message.clone())
            .collect();
        self.debug_assert_invariants();
        messages
    }
}
