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
    pub ts: Option<Timestamp>,
    pub value: Option<FunctionResult>,
    pub message: ClientMessage,
}

impl Request {
    pub fn new(typ: RequestType, message: ClientMessage) -> Self {
        Self {
            typ,
            status: RequestStatus::Requested,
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
        // vitapmate: a `ConvexError` completes at once too; upstream waits for the next
        // transition, which may not come for a long time.
        let errored = matches!(
            value,
            FunctionResult::ErrorMessage(_) | FunctionResult::ConvexError(_)
        );
        request.value = Some(value);
        request.ts = ts;
        request.status = RequestStatus::Completed;

        // Actions and errored mutations are ok to complete immediately
        if request_type == RequestType::Action || errored {
            self.remove_and_notify_one(request_id);
        }
        Ok(())
    }

    pub fn remove_and_notify_completed(&mut self, ts: Timestamp) {
        let completed_requests: Vec<RequestId> = self
            .ongoing_requests
            .iter()
            .filter_map(|(id, (request, _))| {
                let completed = request.status == RequestStatus::Completed
                    || request.ts.is_some_and(|request_ts| request_ts <= ts);
                completed.then_some(*id)
            })
            .collect();
        for id in &completed_requests {
            self.remove_and_notify_one(id);
        }
    }

    fn remove_and_notify_one(&mut self, request_id: &RequestId) {
        let Some((request, sender)) = self.ongoing_requests.remove(request_id) else {
            return;
        };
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
        let (tx, rx) = oneshot::channel();
        let request = Request::new(request_type, message.clone());
        self.ongoing_requests.insert(request_id, (request, tx));
        rx
    }

    pub fn restart(&mut self) -> VecDeque<ClientMessage> {
        // vitapmate: a request whose caller gave up (timed out) isn't sent again, so a write the
        // phone reported as failed doesn't run later on its own.
        self.ongoing_requests.retain(|_, (request, sender)| {
            request.status == RequestStatus::Completed || !sender.is_canceled()
        });
        let mut ordered_requests = Vec::from_iter(self.ongoing_requests.values());
        ordered_requests.sort_by_key(|(req_a, _)| std::cmp::Reverse(req_a.ts));

        ordered_requests
            .into_iter()
            .map(|(request, _)| request.message.clone())
            .collect()
    }
}
