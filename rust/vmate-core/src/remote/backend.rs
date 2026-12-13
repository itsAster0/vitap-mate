//! Every call to our server (`backend/`, Convex) goes through here, on one WebSocket.
//! Split by responsibility:
//! - [`rpc`]: `public`, `signed`, `jwt`, `account` and `device` function calls and error mapping;
//! - [`identity`]: JWT and refresh lifecycle, kept sign-outs and background proofs, driven by the
//!   pure state machine in [`auth`];
//! - [`live`]: [`Core::live_watch`] subscriptions and their single JWT renewal coordinator.
//!
//! The public entry points (identity checks, the background proof, live watches) stay here so
//! callers have one entry module for backend operations.
//!
//! Every call carries the flow id (`flow`). Arguments, answers, tokens and JWTs are never
//! logged.

pub(crate) mod auth;
pub(crate) mod identity;
pub(crate) use auth::Jwt;
mod live;
mod rpc;

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64};
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::Duration;

use futures::channel::oneshot;
use futures::future::BoxFuture;
use serde_json::{Value, json};
use tracing::info;

use crate::{Core, Shared};
use convex_client::{CallError, ConvexClient, Served, SubscriptionId};
use vmate_domain::policy::problem::CoreError;

use auth::AuthMachine;
use live::Renewal;
pub use live::{LiveListener, LiveWatch};
use vmate_domain::server::LiveTopic;
use vmate_domain::server::ProofConnectivity;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Query,
    Mutation,
    Action,
}

/// The server's functions: the Convex client, or a test's stand-in.
pub(crate) trait Backend: Send + Sync {
    fn run<'a>(
        &'a self,
        kind: Kind,
        path: &'a str,
        args: Value,
    ) -> BoxFuture<'a, (Result<Value, CallError>, Served)>;
    /// The JWT every later call goes with (None: none).
    fn set_auth(&self, jwt: Option<String>);
    /// Follows query `path(args)`: `on_update` hears its result now and after every change.
    fn watch(&self, path: &str, args: Value, on_update: OnUpdate) -> u64;
    fn unwatch(&self, id: u64);
    /// Closes the underlying transport and stops background timers (default no-op for test doubles).
    fn close(&self) {}
}

pub(crate) type OnUpdate = Box<dyn Fn(Result<Value, CallError>) + Send + Sync>;

impl Backend for ConvexClient {
    fn run<'a>(
        &'a self,
        kind: Kind,
        path: &'a str,
        args: Value,
    ) -> BoxFuture<'a, (Result<Value, CallError>, Served)> {
        Box::pin(async move {
            match kind {
                Kind::Query => self.query(path, args).await,
                Kind::Mutation => (self.mutation(path, args).await, Served::Server),
                Kind::Action => (self.action(path, args).await, Served::Server),
            }
        })
    }

    fn set_auth(&self, jwt: Option<String>) {
        ConvexClient::set_auth(self, jwt);
    }

    fn watch(&self, path: &str, args: Value, on_update: OnUpdate) -> u64 {
        self.subscribe(path, args, on_update).0
    }

    fn unwatch(&self, id: u64) {
        self.unsubscribe(SubscriptionId(id));
    }

    fn close(&self) {
        ConvexClient::close(self);
    }
}

/// The core's server state ([`Shared::backend`]).
#[derive(Default)]
pub(crate) struct State {
    backend: Option<Arc<dyn Backend>>,
    auth: AuthMachine,
    renewal: Renewal,
    /// The calls in [`Core::wait_server_identity`], woken when the identity may have come.
    identity_waiters: Vec<oneshot::Sender<()>>,
    /// The live watches Kotlin holds, stopped at a server sign-out ([`Core::stop_live_watches`]).
    live: Vec<Weak<LiveWatch>>,
    /// How many updates each [`LiveTopic`] has received so far.
    live_changes: HashMap<LiveTopic, u32>,
}

#[cfg(test)]
impl State {
    pub(crate) fn set_backend_for_sim(&mut self, backend: Arc<dyn Backend>) {
        self.backend = Some(backend);
    }
}

impl Shared {
    fn backend_state(&self) -> std::sync::MutexGuard<'_, State> {
        self.backend.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Wakes the next time [`Shared::identity_may_have_changed`] runs.
    fn identity_change(&self) -> oneshot::Receiver<()> {
        let (wake, woken) = oneshot::channel();
        let mut state = self.backend_state();
        state.identity_waiters.retain(|tx| !tx.is_canceled());
        state.identity_waiters.push(wake);
        woken
    }

    /// The identity, the registration number's answer or the signed-in student changed: the
    /// calls waiting for an identity look again.
    pub(crate) fn identity_may_have_changed(&self) {
        let waiters = std::mem::take(&mut self.backend_state().identity_waiters);
        for wake in waiters {
            #[expect(
                clippy::let_underscore_must_use,
                reason = "a waiter that went away needs no wake-up"
            )]
            let _ = wake.send(());
        }
    }

    /// The Convex socket itself got `AuthError` and already cleared its own auth token: drop the
    /// ready JWT in the state machine so the next call refreshes.
    fn on_socket_auth_error(&self) {
        let (_, _) = self.backend_state().auth.on_jwt_rejected(None);
    }

    /// Cancels any live-watch renewal coordinator task without dropping it under the backend lock.
    pub(crate) fn stop_renewal(&self) {
        let task = self.backend_state().renewal.cancel();
        drop(task);
    }
}

/// Every call takes the flow id first.
impl Core {
    /// Whether this install holds a server identity it may use unasked for the signed-in
    /// student (a JWT or a refresh token) and they shared their
    /// registration number, so a live watch can follow; read on the phone alone.
    pub async fn has_server_identity(&self, flow: String) -> bool {
        crate::traced("has_server_identity", &flow, async {
            let flags = self.feature_flags();
            if !flags.connected_apps && !flags.account_sync {
                return Ok(false);
            }
            let Some(server) = self.configured_server() else {
                return Ok(false);
            };
            let regno = self.signed_in_regno().await;
            if self
                .regno_allowed(&flow, regno.as_deref(), false)
                .await
                .is_err()
            {
                return Ok(false);
            }
            let refresh = self.device().refresh;
            Ok(self.shared.backend_state().auth.has_usable_identity(
                &server,
                regno.as_deref(),
                refresh.as_ref(),
            ))
        })
        .await
        .unwrap_or(false)
    }

    /// Returns once [`Core::has_server_identity`] holds: at once, or when a proof, the student's
    /// Share or a sign-in brings an identity. The app's watch of session requests waits here.
    pub async fn wait_server_identity(&self, flow: String) {
        loop {
            // Registered before the check, so a change between the two still wakes it.
            let changed = self.shared.identity_change();
            if self.has_server_identity(flow.clone()).await {
                return;
            }
            // Dropped unsent only with the core: looking again is all there is to do.
            if changed.await.is_err() {
                info!(flow, "identity wait woken without a change");
            }
        }
    }

    /// Follows `topic` while the app is on screen (`Core::app_shown`): `listener` hears each
    /// change as soon as the server has it. Private topics follow as the student this install
    /// proved to be (returning an error without an identity — it never proves — or without a
    /// forwarding address for [`LiveTopic::MailInbox`]); public topics ([`LiveTopic::is_public`])
    /// follow without sign-in or feature flags.
    pub async fn live_watch(
        self: Arc<Self>,
        flow: String,
        topic: LiveTopic,
        listener: Arc<dyn LiveListener>,
    ) -> Result<Arc<LiveWatch>, CoreError> {
        crate::traced("live_watch", &flow, async {
            if !topic.is_public() {
                let flags = self.feature_flags();
                let allowed = match topic {
                    LiveTopic::Account | LiveTopic::SignIns | LiveTopic::Feedback => {
                        flags.account_sync || flags.connected_apps
                    }
                    LiveTopic::MailInbox => flags.mail_forwarding,
                    LiveTopic::SessionRequests => flags.connected_apps,
                    LiveTopic::Community => true,
                };
                if !allowed {
                    return Err(CoreError::Other {
                        reason: "This feature isn't enabled right now.".into(),
                    });
                }
            }
            let (path, args) = match topic {
                LiveTopic::Account => ("account:view", json!({})),
                LiveTopic::MailInbox => {
                    let (_, id, _) =
                        self.saved_mailbox()
                            .ok_or_else(|| CoreError::ForwardingOff {
                                kind: vmate_domain::policy::problem::ForwardingOffKind::NotSetUp,
                                reason: "Mail forwarding is off.".into(),
                            })?;
                    ("mail:inbox", json!({ "id": id }))
                }
                LiveTopic::SessionRequests => ("sessions:pending", json!({})),
                LiveTopic::SignIns => ("account:signIns", json!({})),
                LiveTopic::Feedback => ("feedback:list", json!({})),
                LiveTopic::Community => ("community:page", json!({})),
            };
            let stamp = if topic.is_public() {
                self.shared.backend_state().auth.stamp()
            } else {
                self.ensure_identity(&flow, path, false).await?
            };
            let _backend = self.backend()?;
            let watch = Arc::new(LiveWatch {
                core: Arc::downgrade(&self),
                flow: flow.clone(),
                topic,
                path,
                args,
                listener,
                seen_jwt_epoch: Arc::new(AtomicU64::new(stamp.jwt_epoch)),
                watch_gen: stamp.generation,
                stopped: AtomicBool::new(false),
                active: Mutex::new(None),
            });
            {
                let mut state = self.shared.backend_state();
                state.live.retain(|live| live.strong_count() > 0);
                state.live.push(Arc::downgrade(&watch));
            }
            if self.events.on_screen() {
                watch.subscribe(&self);
            }
            Ok(watch)
        })
        .await
    }

    /// How many live changes `topic` has received since the core started.
    pub fn live_changes(&self, flow: String, topic: LiveTopic) -> u32 {
        crate::traced_sync("live_changes", &flow, || {
            Ok(*self
                .shared
                .backend_state()
                .live_changes
                .get(&topic)
                .unwrap_or(&0))
        })
        .unwrap_or(0)
    }
}

impl Core {
    /// Whether this core has a configured Convex server URL and network (false when compiled
    /// without `VMATE_SERVER_URL` and no override is saved, or in isolated host tests without a
    /// fake edge).
    pub(crate) fn has_convex_backend(&self) -> bool {
        if self.shared.backend_state().backend.is_some() {
            return true;
        }
        let Some(server) = self.configured_server() else {
            return false;
        };
        #[cfg(test)]
        if crate::test_edge::backend_for(&server).is_some() {
            return true;
        }
        let _ = server;
        self.shared.convex.is_some()
    }

    /// Pauses all live watches when the app leaves the screen and resumes them when it comes back.
    pub(crate) fn on_live_app_shown(&self, on_screen: bool) {
        let watches: Vec<Arc<LiveWatch>> = {
            let mut state = self.shared.backend_state();
            state.live.retain(|live| live.strong_count() > 0);
            state.live.iter().filter_map(Weak::upgrade).collect()
        };
        for watch in watches {
            if on_screen {
                watch.resume();
            } else {
                watch.pause();
            }
        }
        self.on_access_app_shown(on_screen);
        self.on_config_app_shown(on_screen);
    }

    /// Stops every private live watch before the server signs this install out, so the server
    /// doesn't run them again for a phone it just dropped (each would fail `device_removed`, then
    /// `unauthenticated`). Public watches stay alive.
    pub(crate) fn stop_live_watches(&self) {
        let mut to_stop = Vec::new();
        {
            let mut state = self.shared.backend_state();
            state.live.retain(|weak| match weak.upgrade() {
                Some(watch) if watch.topic.is_public() => true,
                Some(watch) => {
                    to_stop.push(watch);
                    false
                }
                None => false,
            });
        }
        for watch in to_stop {
            watch.stop();
        }
    }
}

impl Core {
    /// [`Core::prove_in_background`] with an explicit proof budget (for tests).
    pub(crate) async fn prove_in_background_within(
        self: Arc<Self>,
        flow: String,
        network: ProofConnectivity,
        budget: Duration,
    ) -> Result<bool, CoreError> {
        let core = self.clone();
        let flow_run = flow.clone();
        let opts = crate::sync::RunOpts {
            source: vmate_domain::policy::queue::RunSource::Background,
            user: false,
            has_cache: false,
            priority: None,
        };
        let run = self.schedule.flight.start(
            vmate_domain::policy::queue::RunKey::Proof,
            &flow,
            opts,
            async move {
                crate::traced("prove_in_background", &flow_run, async {
                    if !core.feature_flags().any_server() || !core.has_convex_backend() {
                        return Ok(false);
                    }
                    if let Some(regno) = core.signed_in_regno().await {
                        core.ask_regno(
                            &flow_run,
                            &regno,
                            vmate_domain::policy::consent::RegnoAsk::FirstTime,
                        )
                        .await;
                    }
                    let allow_cellular = core
                        .settings()
                        .tunable(vmate_domain::policy::settings_rows::TunableKey::ProofOnCellular)
                        == 1;
                    if !network.allows_proof(allow_cellular) {
                        return Ok(false);
                    }
                    match core
                        .identity_within(&flow_run, "Background proof", Some(budget), true)
                        .await
                    {
                        // Not until the student said Share; regno_allowed logged it.
                        Err(CoreError::RegnoNotShared) => Ok(false),
                        proved => proved.map(|(_, taken)| taken),
                    }
                })
                .await
            },
        );
        match run.result.await {
            Ok(proved) => Ok(proved),
            Err(crate::sync::FlightError::Failed(error)) => Err(error),
            Err(crate::sync::FlightError::Cancelled | crate::sync::FlightError::Dropped) => {
                Ok(false)
            }
        }
    }
}

impl Core {
    /// Proves who the student is in the background, so the refresh token is there before
    /// Connected apps, forwarding or a server route needs it: right after a sign-in, and again
    /// at each app open until it worked. One at a time through [`crate::sync::Flight`]
    /// (`RunKey::Proof`): a concurrent caller joins the running proof. Asks the first-time
    /// registration-number sharing sheet while unasked, checks `network` against
    /// [`vmate_domain::policy::settings_rows::TunableKey::ProofOnCellular`], and proves within
    /// [`vmate_domain::policy::settings_rows::TunableKey::ProofTimeout`] only when this install has no identity yet.
    /// True when it proved.
    pub async fn prove_in_background(
        self: Arc<Self>,
        flow: String,
        network: ProofConnectivity,
    ) -> Result<bool, CoreError> {
        let secs = u64::try_from(
            self.settings()
                .tunable(vmate_domain::policy::settings_rows::TunableKey::ProofTimeout),
        )
        .unwrap_or(90);
        self.prove_in_background_within(flow, network, Duration::from_secs(secs))
            .await
    }
}

#[cfg(test)]
mod tests;
