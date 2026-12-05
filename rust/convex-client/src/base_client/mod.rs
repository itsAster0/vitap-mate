// Adapted from convex 0.10.2 (https://github.com/get-convex/convex-rs), src/base_client/mod.rs.
// Copyright 2024 Convex, Inc. Licensed under the Apache License, Version 2.0
// (http://www.apache.org/licenses/LICENSE-2.0); see NOTICE at the repo root.
// Modified for vitapmate: futures' oneshot instead of tokio's, `ConvexValue` (JSON) instead of
// `convex::Value`, std's sets instead of imbl's, no optimistic updates, a local `convex_logs!`,
// and `cancel_requests`.

//! The synchronous state machine for Convex, driven by [`super::client::ConvexClient`].

use std::cmp;
use std::collections::{BTreeMap, VecDeque};

use futures::channel::oneshot;
use serde_json::{Value as JsonValue, json};

use super::value::{ConvexError, ConvexValue as Value};
use super::wire::{
    self, AuthenticationToken, CanonicalizedUdfPath, ClientMessage, IdentityVersion, QueryId,
    QuerySetModification, QuerySetVersion, SerializedArgs, SessionRequestSeqNumber,
    StateModification, StateVersion, Timestamp, UdfPath,
};

/// Why the protocol must restart (convex's `sync::ReconnectProtocolReason`).
pub type ReconnectProtocolReason = String;
/// A server message carrying JSON values (convex's `sync::ServerMessage`).
pub type ServerMessage = wire::ServerMessage<Value>;

/// Pipes UDF logs to their own target, at debug (below the app's log level).
macro_rules! convex_logs {
    ($($arg:tt)+) => {
        tracing::event!(target: "convex_logs", tracing::Level::DEBUG, $($arg)+);
    };
}

mod query_result;
mod request_manager;

pub use query_result::{FunctionResult, QueryResults};
use request_manager::{RequestId, RequestManager, RequestType};

#[derive(Clone, Eq, PartialEq, PartialOrd, Ord, Debug)]
struct QueryToken(String);

#[derive(Clone, Debug)]
struct LocalQuery {
    id: QueryId,
    canonicalized_udf_path: CanonicalizedUdfPath,
    args: BTreeMap<String, Value>,
    /// A unique index value for each subscription to this query.
    ///
    /// Must be incremented each time a new subscription is added, and never
    /// decremented.
    subscription_index: usize,
}

/// An identifier for a single subscriber to a query.
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq, PartialOrd, Ord, Hash)]
pub struct SubscriberId(QueryId, usize);

fn serialize_path_and_args(udf_path: UdfPath, args: BTreeMap<String, Value>) -> QueryToken {
    let json_path: String = udf_path.canonicalize().into();
    let json_args: JsonValue = Value::array(vec![Value::object(args)]).into();
    let json = json!({
        "udfPath": json_path,
        "args": json_args,
    });
    QueryToken(json.to_string())
}

fn encode_args(args: BTreeMap<String, Value>) -> SerializedArgs {
    SerializedArgs(JsonValue::Array(vec![Value::object(args).into()]))
}

#[derive(Clone, Default)]
struct LocalSyncState {
    next_query_id: QueryId,
    query_set_version: QuerySetVersion,
    query_set: BTreeMap<QueryToken, LocalQuery>,
    query_id_to_token: BTreeMap<QueryId, QueryToken>,
    latest_results: QueryResults,
    auth_token: AuthenticationToken,
    identity_version: IdentityVersion,
}

impl LocalSyncState {
    fn subscribe(
        &mut self,
        udf_path: UdfPath,
        args: BTreeMap<String, Value>,
    ) -> (Option<ClientMessage>, SubscriberId) {
        let canonicalized_udf_path = udf_path.clone().canonicalize();
        let query_token = serialize_path_and_args(udf_path.clone(), args.clone());

        if let Some(existing_entry) = self.query_set.get_mut(&query_token) {
            existing_entry.subscription_index = existing_entry.subscription_index.saturating_add(1);
            let subscription = SubscriberId(existing_entry.id, existing_entry.subscription_index);
            self.latest_results.subscribers.insert(subscription);
            return (None, subscription);
        }

        let query_id = self.next_query_id;
        self.next_query_id = QueryId::new(self.next_query_id.get_id().saturating_add(1));
        let base_version = self.query_set_version;
        self.query_set_version = self.query_set_version.saturating_add(1);
        let new_version = self.query_set_version;

        let add = QuerySetModification::Add(wire::Query {
            query_id,
            udf_path,
            args: encode_args(args.clone()),
            journal: None,
            component_path: None,
        });
        let message = ClientMessage::ModifyQuerySet {
            base_version,
            new_version,
            modifications: vec![add],
        };

        let query = LocalQuery {
            id: query_id,
            canonicalized_udf_path,
            args,
            subscription_index: 0,
        };

        self.query_set.insert(query_token.clone(), query);
        self.query_id_to_token.insert(query_id, query_token);
        let subscription = SubscriberId(query_id, 0);
        self.latest_results.subscribers.insert(subscription);
        (Some(message), subscription)
    }

    fn remove_subscriber(&mut self, subscriber_id: SubscriberId) -> Option<ClientMessage> {
        if !self.latest_results.subscribers.remove(&subscriber_id) {
            return None;
        }
        let query_id = subscriber_id.0;
        let still_subscribed = self
            .latest_results
            .subscribers
            .range(SubscriberId(query_id, 0)..=SubscriberId(query_id, usize::MAX))
            .next()
            .is_some();
        if still_subscribed {
            return None;
        }

        let query_token = self.query_id_to_token.remove(&query_id)?;
        self.query_set.remove(&query_token);
        self.latest_results.results.remove(&query_id);

        let base_version = self.query_set_version;
        self.query_set_version = self.query_set_version.saturating_add(1);
        let new_version = self.query_set_version;

        let remove = QuerySetModification::Remove { query_id };
        Some(ClientMessage::ModifyQuerySet {
            base_version,
            new_version,
            modifications: vec![remove],
        })
    }

    fn set_auth(&mut self, token: AuthenticationToken) -> ClientMessage {
        self.auth_token = token.clone();
        let base_version = self.identity_version;
        self.identity_version = self.identity_version.saturating_add(1);
        ClientMessage::Authenticate {
            base_version,
            token,
        }
    }

    fn restart(&mut self) -> Vec<ClientMessage> {
        let mut modifications = Vec::new();
        for local_query in self.query_set.values() {
            let add = QuerySetModification::Add(wire::Query {
                query_id: local_query.id,
                udf_path: local_query.canonicalized_udf_path.clone().into(),
                args: encode_args(local_query.args.clone()),
                journal: None,
                component_path: None,
            });
            modifications.push(add);
        }
        self.query_set_version = 1;

        let query_set = ClientMessage::ModifyQuerySet {
            base_version: 0,
            new_version: 1,
            modifications,
        };

        self.identity_version = 0;
        if self.auth_token == AuthenticationToken::None {
            return vec![query_set];
        }
        let authenticate = ClientMessage::Authenticate {
            base_version: 0,
            token: self.auth_token.clone(),
        };
        self.identity_version = self.identity_version.saturating_add(1);
        vec![authenticate, query_set]
    }
}

#[derive(Debug)]
struct RemoteQuerySet {
    version: StateVersion,
    remote_query_set: BTreeMap<QueryId, FunctionResult>,
}

impl RemoteQuerySet {
    fn new() -> Self {
        Self {
            version: StateVersion::initial(),
            remote_query_set: BTreeMap::new(),
        }
    }

    fn transition(
        &mut self,
        start_version: StateVersion,
        end_version: StateVersion,
        modifications: Vec<StateModification<Value>>,
    ) -> Result<(), ReconnectProtocolReason> {
        if start_version != self.version {
            tracing::error!(
                "INTERNAL BUG: Protocol Error start_version {:?} is different from self.version \
                 {:?}",
                start_version,
                self.version
            );
            return Err("StartVersionMismatch".into());
        }
        for modification in modifications {
            match modification {
                StateModification::QueryUpdated {
                    query_id,
                    value,
                    log_lines,
                    journal: _,
                } => {
                    for log_line in log_lines.0 {
                        convex_logs!("{}", log_line);
                    }
                    self.remote_query_set
                        .insert(query_id, FunctionResult::Value(value));
                }
                StateModification::QueryFailed {
                    query_id,
                    error_message,
                    log_lines,
                    journal: _,
                    error_data,
                } => {
                    for log_line in log_lines.0 {
                        convex_logs!("{}", log_line);
                    }
                    let function_result = match error_data {
                        Some(v) => FunctionResult::ConvexError(ConvexError {
                            message: error_message,
                            data: v,
                        }),
                        None => FunctionResult::ErrorMessage(error_message),
                    };
                    self.remote_query_set.insert(query_id, function_result);
                }
                StateModification::QueryRemoved { query_id } => {
                    self.remote_query_set.remove(&query_id);
                }
            }
        }
        self.version = end_version;
        Ok(())
    }
}

/// The synchronous state machine for [`super::client::ConvexClient`].
pub struct BaseConvexClient {
    state: LocalSyncState,
    remote_query_set: RemoteQuerySet,
    request_manager: RequestManager,
    next_request_id: SessionRequestSeqNumber,
    outgoing_message_queue: VecDeque<ClientMessage>,
    max_observed_timestamp: Option<Timestamp>,
}

impl BaseConvexClient {
    /// Construct a new [`BaseConvexClient`].
    pub fn new() -> Self {
        Self {
            request_manager: RequestManager::new(),
            state: LocalSyncState::default(),
            remote_query_set: RemoteQuerySet::new(),
            next_request_id: 0,
            outgoing_message_queue: VecDeque::new(),
            max_observed_timestamp: None,
        }
    }

    /// Update state to be subscribed to a query and enqueue any subscription message.
    pub fn subscribe(&mut self, udf_path: UdfPath, args: BTreeMap<String, Value>) -> SubscriberId {
        let (modification, subscription) = self.state.subscribe(udf_path, args);
        if let Some(modification) = modification {
            self.outgoing_message_queue.push_back(modification);
        }
        subscription
    }

    /// Update state to be unsubscribed from a query and enqueue any removal message.
    pub fn unsubscribe(&mut self, subscriber_id: SubscriberId) {
        if let Some(message) = self.state.remove_subscriber(subscriber_id) {
            self.outgoing_message_queue.push_back(message);
        }
    }

    /// Track a mutation and enqueue its request message.
    pub fn mutation(
        &mut self,
        udf_path: UdfPath,
        args: BTreeMap<String, Value>,
    ) -> oneshot::Receiver<FunctionResult> {
        let request_id = self.next_request_id;
        self.next_request_id = request_id.saturating_add(1);
        tracing::info!("Starting mutation {udf_path} with id {request_id}");
        let message = ClientMessage::Mutation {
            request_id,
            udf_path,
            args: encode_args(args),
            component_path: None,
        };

        let result_receiver = self.request_manager.track_request(
            &message,
            RequestId::new(request_id),
            RequestType::Mutation,
        );
        self.outgoing_message_queue.push_back(message);
        result_receiver
    }

    /// Track an action and enqueue its request message.
    pub fn action(
        &mut self,
        udf_path: UdfPath,
        args: BTreeMap<String, Value>,
    ) -> oneshot::Receiver<FunctionResult> {
        let request_id = self.next_request_id;
        self.next_request_id = request_id.saturating_add(1);
        tracing::info!("Starting action {udf_path:?} with id {request_id:?}");
        let message = ClientMessage::Action {
            request_id,
            udf_path,
            args: encode_args(args),
            component_path: None,
        };

        let result_receiver = self.request_manager.track_request(
            &message,
            RequestId::new(request_id),
            RequestType::Action,
        );
        self.outgoing_message_queue.push_back(message);
        result_receiver
    }

    /// Number of tracked ongoing mutations and actions.
    pub fn ongoing_request_count(&self) -> usize {
        self.request_manager.len()
    }

    /// Set auth on the sync protocol.
    pub fn set_auth(&mut self, token: AuthenticationToken) {
        let message = self.state.set_auth(token);
        self.outgoing_message_queue.push_back(message);
    }

    /// Pop the next message from the outgoing message queue.
    pub fn pop_next_message(&mut self) -> Option<ClientMessage> {
        let message = self.outgoing_message_queue.pop_front()?;
        if let ClientMessage::Action { request_id, .. } = &message {
            self.request_manager.mark_sent(RequestId::new(*request_id));
        }
        Some(message)
    }

    /// Discard unsent messages while disconnected (canonical state rebuilds them on open).
    pub fn clear_outgoing_messages(&mut self) {
        self.outgoing_message_queue.clear();
    }

    fn observe_timestamp(&mut self, ts: Timestamp) {
        self.max_observed_timestamp = Some(match self.max_observed_timestamp {
            Some(max_observed_timestamp) => cmp::max(ts, max_observed_timestamp),
            None => ts,
        });
    }

    /// Returns the maximum timestamp observed by the client.
    pub fn max_observed_timestamp(&self) -> Option<Timestamp> {
        self.max_observed_timestamp
    }

    /// Apply a server message. Returns `Ok(true)` when a transition updated [`Self::latest_results`].
    pub fn receive_message(
        &mut self,
        message: ServerMessage,
    ) -> Result<bool, ReconnectProtocolReason> {
        match message {
            ServerMessage::Transition {
                start_version,
                end_version,
                modifications,
                client_clock_skew: _,
                server_ts: _,
            } => {
                self.observe_timestamp(end_version.ts);
                self.remote_query_set
                    .transition(start_version, end_version, modifications)?;
                self.request_manager
                    .remove_and_notify_completed(end_version.ts);
                self.sync_latest_results();
                return Ok(true);
            }
            ServerMessage::MutationResponse {
                request_id,
                result,
                ts,
                log_lines,
            } => {
                for log_line in log_lines.0 {
                    convex_logs!("{}", log_line);
                }

                if let Some(ts) = ts {
                    self.observe_timestamp(ts);
                }
                let request_id = RequestId::new(request_id);
                self.request_manager.update_request(
                    &request_id,
                    RequestType::Mutation,
                    result.into(),
                    ts,
                )?;
                if self.remote_query_set.version.ts > Timestamp::MIN {
                    self.request_manager
                        .remove_and_notify_completed(self.remote_query_set.version.ts);
                }
            }
            ServerMessage::AuthError {
                error_message,
                base_version,
                ..
            } => {
                tracing::error!(
                    "AuthError: {error_message} for identity version {base_version:?}. Restarting \
                     protocol."
                );
                return Err(format!(
                    "AuthError: {error_message} for identity version {base_version:?}"
                ));
            }
            ServerMessage::FatalError { error_message } => {
                tracing::error!("FatalError: {error_message}. Restarting protocol.");
                return Err(format!("FatalError: {error_message}"));
            }
            ServerMessage::ActionResponse {
                request_id,
                result,
                log_lines,
            } => {
                for log_line in log_lines.0 {
                    convex_logs!("{}", log_line);
                }
                let request_id = RequestId::new(request_id);
                self.request_manager.update_request(
                    &request_id,
                    RequestType::Action,
                    result.into(),
                    None,
                )?;
            }
            ServerMessage::Ping => {}
            ServerMessage::TransitionChunk { .. } => {
                // The Rust client should never receive TransitionChunk messages
                // as this feature is only enabled for npm clients
                return Err("Unexpected TransitionChunk message received".to_string());
            }
        }
        Ok(false)
    }

    /// Drops every ongoing mutation and action, so their receivers see `Canceled`
    /// (vitapmate: used when auth fails for good or the client closes).
    pub fn cancel_requests(&mut self) {
        self.request_manager = RequestManager::new();
    }

    /// Grab a snapshot of the latest query results to all subscribed queries.
    pub fn latest_results(&self) -> &QueryResults {
        &self.state.latest_results
    }

    /// Resend all subscribed queries and ongoing mutations after a reconnect.
    pub fn resend_ongoing_queries_mutations(&mut self) {
        let state_restart_messages = self.state.restart();
        let mut ongoing_mutation_messages = self.request_manager.restart();

        self.remote_query_set = RemoteQuerySet::new();
        for state_restart_message in state_restart_messages {
            self.outgoing_message_queue.push_back(state_restart_message);
        }
        self.outgoing_message_queue
            .append(&mut ongoing_mutation_messages);
    }

    fn sync_latest_results(&mut self) {
        let remote = &self.remote_query_set.remote_query_set;
        self.state.latest_results.results.retain(|id, _| {
            remote.contains_key(id) && self.state.query_id_to_token.contains_key(id)
        });
        for (query_id, result) in remote {
            if !self.state.query_id_to_token.contains_key(query_id) {
                // It's possible that we've already unsubscribed to this query but
                // the server hasn't learned about that yet. If so, ignore this one.
                continue;
            }
            if self.state.latest_results.results.get(query_id) != Some(result) {
                self.state
                    .latest_results
                    .results
                    .insert(*query_id, result.clone());
            }
        }
    }
}
