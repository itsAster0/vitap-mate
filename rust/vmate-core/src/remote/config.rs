//! No-auth remote client config: notices, parser kill-switches and version policy, synced from
//! Convex `config:status` (live while the app is on screen) and `GET /v1/config` (with `ETag`,
//! from background sync), kept in `client_config.json` and evaluated locally for this build.
//!
//! Invariants:
//! - Runs signed out too, and never sends cookies, a JWT or the regno.
//! - The raw rules are kept, not the evaluated view, so an app update or a passing `expiresAt`
//!   re-evaluates offline.
//! - Every failure (offline, timeout, bad JSON, unknown schema) fails open: the last kept config
//!   stays in force.
//! - `client_config.json` survives sign-out (it is not one of `STUDENT_FILES`).
//! - Hot-path reads ([`Core::require_scope`]) take only [`crate::Shared::client_config`] briefly:
//!   no disk, no network.
//!
//! Locks: `store::Locks::config` (Level 3) serialises the file's read-modify-write and may nest
//! [`crate::Shared::client_config`] (Level 5), which may nest `ShellHub` (Level 6) so pushes stay
//! in order. Neither is held across `.await` or a backend call.

use std::collections::BTreeMap;
use std::sync::{Arc, MutexGuard, PoisonError, Weak};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tracing::{info, warn};
use vtop_client::client::{Hop, HopResponse};

use crate::obs::mint_flow_id;
use crate::remote::backend::{Backend, Kind, auth};
use crate::{Core, traced, traced_sync};
use vmate_domain::client_config::{
    ClientConfigView, ClientRuntimeInfo, ConfigPreviewKind, PausedScope, WireClientConfig,
    client_config_preview, evaluate_for_channel,
};
use vmate_domain::pack_state::{PackAdvertisement, PackAssignment, PackChannel};
use vmate_domain::policy::problem::CoreError;

pub(crate) const FILE: &str = "client_config.json";
/// Background sync asks `GET /v1/config` at most this often.
pub(crate) const CONFIG_BG_COOLDOWN_SECS: u64 = 15 * 60;
/// Background work stays short (AGENTS.md: >5s per call stops the sweep).
const HTTP_TIMEOUT: Duration = Duration::from_secs(5);
/// The payload is a few KB; anything far bigger is not ours.
const MAX_BYTES: usize = 256 * 1024;
const QUERY: &str = "config:status";
const HTTP_PATH: &str = "/v1/config";

/// On-disk JSON shape of `client_config.json`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct StoredClientConfig {
    /// Normalized server URL `wire` came from; another server's rules are never enforced.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    server: Option<String>,
    /// `ETag` of `wire` for a conditional `GET /v1/config`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    etag: Option<String>,
    /// Unix seconds of the last sync or `304`, written at most once per cooldown.
    #[serde(default)]
    fetched_at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    wire: Option<WireClientConfig>,
    /// Notice id to the revision the student dismissed.
    #[serde(default)]
    dismissed: BTreeMap<String, u32>,
}

impl StoredClientConfig {
    /// The kept rules when they came from `server`.
    fn wire_for(&self, server: Option<&str>) -> Option<&WireClientConfig> {
        let server = auth::normalize_server(server?);
        (self.server.as_deref() == Some(server.as_str()))
            .then_some(self.wire.as_ref())
            .flatten()
    }
}

/// Where a payload came from: Convex knows no `ETag`.
enum Source {
    Convex,
    Http { etag: Option<String> },
}

struct ActiveWatch {
    backend: Arc<dyn Backend>,
    id: u64,
}

fn unwatch(active: Option<ActiveWatch>) {
    if let Some(active) = active {
        active.backend.unwatch(active.id);
    }
}

/// Subsystem state on [`crate::Shared::client_config`] (Level 5).
#[derive(Default)]
pub(crate) struct State {
    /// Bumped on every server change so late answers for the old server are dropped.
    generation: u64,
    /// Rules for the configured server, if any were ever synced from it.
    wire: Option<WireClientConfig>,
    dismissed: BTreeMap<String, u32>,
    /// Developer preview standing in for the real config, enforced like it.
    preview: Option<ConfigPreviewKind>,
    /// Supplied by the pack manager after boot or a swap, or read from its kept state before that
    /// ([`Core::kept_pack_version`]). Survives config refreshes and expiry.
    active_pack_version: Option<u32>,
    selection: Option<PackChannel>,
    assignment: PackAssignment,
    assignment_owner: Option<Weak<crate::Slot>>,
    dev_override: bool,
    account_watch: Option<async_executor::Task<()>>,
    /// What is enforced and shown.
    view: ClientConfigView,
    /// The next `expiresAt` in `wire` still ahead (unix seconds): `view` is evaluated again then.
    next_expiry: Option<u64>,
    /// Last sync or `304` (unix seconds), possibly newer than the file's copy.
    fetched_at: u64,
    want_watch: bool,
    watch: Option<ActiveWatch>,
}

const CHANNEL_FILE: &str = "packs/channel.json";

impl State {
    fn allowed(&self) -> Vec<PackChannel> {
        use PackChannel::*;
        let max = if cfg!(feature = "dev-override") {
            Dev
        } else {
            self.assignment.pack_channel
        };
        [Stable, Preview, Dev]
            .into_iter()
            .filter(|ch| *ch <= max)
            .collect()
    }
    fn effective(&self) -> PackAssignment {
        let mut assigned = self.assignment.clone();
        if let Some(selected) = self.selection.filter(|ch| self.allowed().contains(ch)) {
            assigned.pack_channel = selected;
        }
        assigned
    }
    fn evaluate(&mut self, runtime: &ClientRuntimeInfo, now: u64) {
        self.view = match (self.preview, &self.wire) {
            (Some(kind), _) => client_config_preview(kind, runtime, now),
            (None, Some(wire)) => evaluate_for_channel(
                wire,
                runtime,
                self.active_pack_version.unwrap_or_default(),
                if self.dev_override {
                    PackChannel::Dev
                } else {
                    self.effective().channel()
                },
                &self.dismissed,
                now,
            ),
            (None, None) => ClientConfigView {
                app_build: runtime.app_build,
                app_version: runtime.app_version.clone(),
                install_channel: runtime.install_channel,
                ..ClientConfigView::default()
            },
        };
        self.next_expiry = match (self.preview, &self.wire) {
            (None, Some(wire)) => next_expiry(wire, now),
            _ => None,
        };
    }

    /// Evaluates again once an `expiresAt` passed; true when it did.
    fn expire(&mut self, runtime: &ClientRuntimeInfo, now: u64) -> bool {
        let due = self.next_expiry.is_some_and(|at| now >= at);
        if due {
            self.evaluate(runtime, now);
        }
        due
    }
}

fn next_expiry(wire: &WireClientConfig, now: u64) -> Option<u64> {
    let switches = wire.kill_switches.iter().filter_map(|ks| ks.expires_at);
    let notices = wire.notices.iter().filter_map(|notice| notice.expires_at);
    switches.chain(notices).filter(|&at| at > now).min()
}

fn paused_error(paused: PausedScope) -> CoreError {
    CoreError::FeaturePaused {
        scope: paused.scope,
        title: paused.title,
        reason: paused.message,
    }
}

/// Clone only the advertisement so the pack manager can stage it without holding config locks.
pub(crate) fn advertised_script_pack(core: &Core) -> Option<PackAdvertisement> {
    let state = core.config_state();
    let assignment = state.effective();
    let mut ad = state
        .wire
        .as_ref()?
        .script_pack_for(assignment.channel())?
        .clone();
    if !assignment.accepts(ad.channel, &ad.archive_sha256) {
        return None;
    }
    if let Some(pin) = &assignment.pack_pin {
        if pin.version != ad.version || pin.sha256 == "embedded" {
            return None;
        }
        ad.pinned_sha256 = Some(pin.sha256.clone());
        ad.rollout_pct = 100;
    }
    Some(ad)
}

impl Core {
    pub(crate) fn pack_assignment(&self) -> PackAssignment {
        self.config_state().effective()
    }

    pub(crate) fn allowed_channels(&self) -> Vec<PackChannel> {
        self.config_state().allowed()
    }

    pub(crate) fn select_channel(&self, channel: PackChannel) -> Result<(), CoreError> {
        self.check_pack_owner();
        if !self.allowed_channels().contains(&channel) {
            return Err(crate::script::error(
                "Channel unavailable for this installation",
            ));
        }
        self.make_folder_of(CHANNEL_FILE);
        self.try_write_plain(CHANNEL_FILE, &channel)?;
        self.update_config(|state| state.selection = Some(channel));
        Ok(())
    }

    pub(crate) fn forget_pack_assignment(&self) {
        let watch = self.config_state().account_watch.take();
        drop(watch);
        self.apply_pack_assignment(PackAssignment::default());
    }

    pub(crate) fn check_pack_owner(&self) {
        let owner = self.config_state().assignment_owner.clone();
        if let Some(owner) = owner
            && !owner.upgrade().is_some_and(|slot| self.is_current(&slot))
        {
            self.forget_pack_assignment();
        }
    }

    pub(crate) fn apply_pack_assignment(&self, assignment: PackAssignment) {
        let owner = if assignment == PackAssignment::default() {
            None
        } else {
            self.current().ok().map(|slot| Arc::downgrade(&slot))
        };
        let mut changed = false;
        self.update_config(|state| {
            changed = state.assignment != assignment;
            state.assignment_owner = owner;
            state.assignment = assignment;
        });
        if changed && let Some(core) = self.me.get().and_then(Weak::upgrade) {
            core.spawn_script_sync();
        }
        self.schedule_pack_report();
    }

    #[cfg(any(test, feature = "dev-override"))]
    pub(crate) fn running_override(&self, enabled: bool, version: u32) {
        self.update_config(|state| {
            state.dev_override = enabled;
            state.active_pack_version = Some(version);
        });
    }

    pub(crate) fn follow_pack_account(self: &Arc<Self>) {
        if !self.events.on_screen() || !self.has_convex_backend() {
            return;
        }
        let mut state = self.config_state();
        if state
            .account_watch
            .as_ref()
            .is_some_and(|task| !task.is_finished())
            || (state.wire.is_none() && self.scripts.get().is_none())
        {
            return;
        }
        let core = self.clone();
        let flow = mint_flow_id("pack.account");
        state.account_watch = Some(self.shared.runtime.spawn(&flow.clone(), async move {
            core.wait_server_identity(flow.clone()).await;
            core.watch_pack_assignment(flow).await;
        }));
    }
}

/// Apply the running version after activation or rollback, even when the config is unchanged.
pub(crate) fn reevaluate_for_pack(core: &Core, active_pack_version: u32) {
    core.update_config(|state| state.active_pack_version = Some(active_pack_version));
}

/// The body, refused past `max` bytes.
pub(crate) async fn read_capped(response: &mut HopResponse, max: usize) -> Result<Vec<u8>, String> {
    let too_large = || format!("answer over {max} bytes");
    if response
        .content_length()
        .is_some_and(|len| len > max as u64)
    {
        return Err(too_large());
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|error| error.to_string())? {
        if bytes.len().saturating_add(chunk.len()) > max {
            return Err(too_large());
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

/// Loads `client_config.json` on `Core::open`, evaluates it for this build and pushes it to the
/// shell before the first frame, signed in or not.
pub(crate) fn init(core: &Core) {
    let want_watch = core.has_convex_backend();
    let selection = core.read(CHANNEL_FILE);
    core.config_state().selection = selection;
    core.reload_config(want_watch);
}

/// After `Core::open` made the core's `Arc`: watches `config:status` while on screen; only fires
/// an extra one-shot query when no live watch subscribed (e.g. background boot).
pub(crate) fn start(core: &Arc<Core>) {
    if !core.has_convex_backend() {
        return;
    }
    core.follow_pack_account();
    core.subscribe_config_watch();
    if core.config_state().watch.is_some() {
        return;
    }
    let generation = core.config_state().generation;
    let flow = mint_flow_id("config.boot");
    let task = core.clone();
    core.schedule
        .runtime
        .spawn(&flow.clone(), async move {
            if let Some(server) = task.configured_server() {
                task.config_from_convex(&flow, generation, &server).await;
            }
        })
        .detach();
}

impl Core {
    fn config_state(&self) -> MutexGuard<'_, State> {
        self.shared
            .client_config
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn config_now(&self) -> u64 {
        u64::try_from(self.shared.unix_now()).unwrap_or(0)
    }

    fn read_config(&self) -> StoredClientConfig {
        self.read::<StoredClientConfig>(FILE).unwrap_or_default()
    }

    /// Changes the state, evaluates it and pushes the view, in order (Level 5 → Level 6).
    fn update_config(&self, change: impl FnOnce(&mut State)) {
        let now = self.config_now();
        let mut state = self.config_state();
        let rules = state.view.scope_rules.clone();
        let paused = state.view.paused_scopes.clone();
        change(&mut state);
        state.evaluate(&self.shared.client_runtime, now);
        let scopes_changed = rules != state.view.scope_rules || paused != state.view.paused_scopes;
        self.shared
            .events
            .shell
            .set_client_config(state.view.clone());
        drop(state);
        if scopes_changed {
            self.script_scopes_changed();
        }
    }

    /// Evaluates again when an `expiresAt` passed, so a temporary switch lifts on time offline.
    fn expire_config(&self) {
        let now = self.config_now();
        let mut state = self.config_state();
        if state.expire(&self.shared.client_runtime, now) {
            self.shared
                .events
                .shell
                .set_client_config(state.view.clone());
        }
    }

    /// The running pack's version for `wire`'s `belowPack` switches while the engine has not opened
    /// to say it; None when nothing needs it.
    fn pack_version_for(&self, wire: &WireClientConfig) -> Option<u32> {
        let needed = wire.kill_switches.iter().any(|ks| ks.below_pack.is_some())
            && self.config_state().active_pack_version.is_none();
        needed.then(|| self.kept_pack_version()).flatten()
    }

    /// Takes the kept rules for the configured server into memory (a new generation).
    fn reload_config(&self, want_watch: bool) -> Option<ActiveWatch> {
        let server = self.configured_server();
        let stored = {
            let _file = self
                .shared
                .locks
                .config
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            self.read_config()
        };
        let wire = stored.wire_for(server.as_deref()).cloned();
        let pack = wire.as_ref().and_then(|wire| self.pack_version_for(wire));
        let mut old = None;
        self.update_config(|state| {
            state.active_pack_version = state.active_pack_version.or(pack);
            state.generation = state.generation.wrapping_add(1);
            state.fetched_at = if wire.is_some() { stored.fetched_at } else { 0 };
            state.wire = wire;
            state.dismissed = stored.dismissed;
            state.want_watch = want_watch;
            old = state.watch.take();
        });
        old
    }

    pub fn scope_mode(&self, scope: &str) -> Option<vmate_domain::client_config::ScopeMode> {
        self.expire_config();
        self.config_state().view.scope_mode(scope)
    }

    pub fn is_scope_paused(&self, scope: &str) -> bool {
        self.scope_mode(scope) == Some(vmate_domain::client_config::ScopeMode::Paused)
    }

    pub(crate) async fn page_mode(
        &self,
        scope: &str,
    ) -> Option<vmate_domain::client_config::ScopeMode> {
        if self.is_demo() || self.is_demo_preview() {
            return None;
        }
        self.expire_config();
        let rule = self.config_state().view.scope_rule(scope).cloned()?;
        if let Some(min) = rule.below_pack
            && !crate::sync::flight::background()
            && advertised_script_pack(self).is_some_and(|ad| ad.version >= min)
        {
            // If staging failed, continue enforcing the original rule.
            drop(self.sync_script_pack(crate::transport::flow()).await);
            return self.scope_mode(scope);
        }
        Some(rule.mode)
    }

    /// The active pause on `scope` (with `vtop_all` standing in where it applies), after letting
    /// any passed `expiresAt` lift.
    pub(crate) fn paused_for(&self, scope: &str) -> Option<PausedScope> {
        let now = self.config_now();
        let mut state = self.config_state();
        if state.expire(&self.shared.client_runtime, now) {
            self.shared
                .events
                .shell
                .set_client_config(state.view.clone());
        }
        state.view.paused_for(scope).cloned()
    }

    /// `FeaturePaused` when a kill-switch pauses `scope`, for anyone (sign-in checks this before
    /// knowing whether the new account is the demo).
    pub(crate) fn check_scope(&self, scope: &str) -> Result<(), CoreError> {
        self.paused_for(scope)
            .map_or(Ok(()), |paused| Err(paused_error(paused)))
    }

    /// [`Core::check_scope`], except for the demo account, which never reaches VTOP.
    pub(crate) fn require_scope(&self, scope: &str) -> Result<(), CoreError> {
        if self.is_demo() || self.is_demo_preview() {
            return Ok(());
        }
        self.check_scope(scope)
    }

    /// Saves `wire` from `server` and enforces it, unless the server changed meanwhile.
    fn apply_config(&self, generation: u64, server: &str, wire: WireClientConfig, source: Source) {
        if self.config_state().generation != generation {
            return;
        }
        let now = self.config_now();
        let server = auth::normalize_server(server);
        let pack = self.pack_version_for(&wire);
        // Background sync's `GET /v1/config` stays short: it leaves the pack for the next live one.
        let sync_pack = matches!(source, Source::Convex)
            && (wire.script_pack.is_some() || !wire.script_packs.is_empty());
        let file = self
            .shared
            .locks
            .config
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let stored = self.read_config();
        let same_wire = stored.wire_for(Some(&server)) == Some(&wire);
        let mut next = stored.clone();
        next.etag = match source {
            Source::Http { etag } => etag,
            Source::Convex if same_wire => stored.etag.clone(),
            Source::Convex => None,
        };
        next.server = Some(server);
        // Dismissals of notices the server dropped go, so the file stays small.
        next.dismissed
            .retain(|id, _| wire.notices.iter().any(|notice| notice.id.trim() == id));
        next.wire = Some(wire.clone());
        let stamp_stale = now.saturating_sub(stored.fetched_at) >= CONFIG_BG_COOLDOWN_SECS;
        if stamp_stale || next != stored {
            next.fetched_at = now;
            self.write_plain(FILE, &next);
        }
        let dismissed = next.dismissed;
        let mut stale = false;
        self.update_config(|state| {
            if state.generation != generation {
                stale = true;
                return;
            }
            state.active_pack_version = state.active_pack_version.or(pack);
            state.fetched_at = now;
            state.wire = Some(wire);
            state.dismissed = dismissed;
        });
        drop(file);
        if stale {
            return;
        }
        if !same_wire {
            info!("client config updated");
        }
        // Also for an unchanged config: an earlier download may have failed.
        if let Some(core) = self.me.get().and_then(Weak::upgrade) {
            core.follow_pack_account();
            if sync_pack {
                core.spawn_script_sync();
            }
        }
    }

    /// A `304`: the kept rules are current; only the timestamp moves (on disk once a cooldown).
    fn touch_config(&self, generation: u64, server: &str) {
        let now = self.config_now();
        {
            let _file = self
                .shared
                .locks
                .config
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            let mut stored = self.read_config();
            if stored.wire_for(Some(server)).is_none() {
                return;
            }
            if now.saturating_sub(stored.fetched_at) >= CONFIG_BG_COOLDOWN_SECS {
                stored.fetched_at = now;
                self.write_plain(FILE, &stored);
            }
        }
        let mut state = self.config_state();
        if state.generation == generation {
            state.fetched_at = now;
        }
    }

    /// One `config:status` answer applied; false when it failed (the kept config stays).
    async fn config_from_convex(&self, flow: &str, generation: u64, server: &str) -> bool {
        let raw = match self.public_call(flow, Kind::Query, QUERY, json!({})).await {
            Ok(raw) => raw,
            Err(error) => {
                info!(
                    code = error.code(),
                    "client config not fetched: keeping the kept one"
                );
                return false;
            }
        };
        let Some(wire) = WireClientConfig::parse_value(raw) else {
            warn!("unreadable client config: keeping the kept one");
            return false;
        };
        self.apply_config(generation, server, wire, Source::Convex);
        true
    }

    /// One conditional `GET /v1/config`, with no auth, cookies or regno; any failure keeps the
    /// kept config.
    async fn config_over_http(&self, flow: &str, generation: u64, server: &str) {
        let Some(transport) = self.shared.http.clone() else {
            return;
        };
        let etag = {
            let _file = self
                .shared
                .locks
                .config
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            let stored = self.read_config();
            stored
                .wire_for(Some(server))
                .is_some()
                .then_some(stored.etag)
                .flatten()
        };
        let mut headers = vec![
            ("x-request-id".to_owned(), flow.to_owned()),
            ("Accept".to_owned(), "application/json".to_owned()),
        ];
        if let Some(etag) = etag {
            headers.push(("If-None-Match".to_owned(), etag));
        }
        let hop = Hop {
            method: "GET".to_owned(),
            url: format!("{}{HTTP_PATH}", auth::normalize_server(server)),
            headers,
            body: Vec::new(),
            timeout: HTTP_TIMEOUT,
            connect_timeout: HTTP_TIMEOUT,
            download_to: None,
            retry: true,
        };
        let mut response = match transport.send(hop).await {
            Ok(response) => response,
            Err(error) => {
                info!(%error, "client config not fetched: keeping the kept one");
                return;
            }
        };
        match response.status {
            304 => self.touch_config(generation, server),
            200 => {
                let etag = response.header("ETag").map(str::to_owned);
                let bytes = match read_capped(&mut response, MAX_BYTES).await {
                    Ok(bytes) => bytes,
                    Err(error) => {
                        warn!(%error, "client config not read: keeping the kept one");
                        return;
                    }
                };
                let wire = serde_json::from_slice::<Value>(&bytes)
                    .ok()
                    .and_then(WireClientConfig::parse_value);
                match wire {
                    Some(wire) => {
                        self.apply_config(generation, server, wire, Source::Http { etag });
                    }
                    None => warn!("unreadable client config: keeping the kept one"),
                }
            }
            status => info!(status, "client config not fetched: keeping the kept one"),
        }
    }

    /// Background sync's check: at most one short `GET /v1/config` per
    /// [`CONFIG_BG_COOLDOWN_SECS`], none without a server. Never fails.
    pub async fn sync_client_config_if_stale(&self, flow: String) {
        #[expect(
            clippy::let_underscore_must_use,
            reason = "traced logs the call and the sync is best-effort"
        )]
        let _ = traced("sync_client_config", &flow, async {
            if let Some(server) = self.configured_server() {
                let now = self.config_now();
                let (generation, fresh) = {
                    let state = self.config_state();
                    let fresh = state.wire.is_some()
                        && now.saturating_sub(state.fetched_at) < CONFIG_BG_COOLDOWN_SECS;
                    (state.generation, fresh)
                };
                if !fresh {
                    self.config_over_http(&flow, generation, &server).await;
                }
            }
            self.expire_config();
            Ok::<_, CoreError>(())
        })
        .await;
    }

    /// "Check again" on a paused banner: `config:status`, else `GET /v1/config`.
    pub async fn refresh_client_config(self: Arc<Self>, flow: String) {
        #[expect(
            clippy::let_underscore_must_use,
            reason = "traced logs the call and the refresh is best-effort"
        )]
        let _ = traced("refresh_client_config", &flow, async {
            if let Some(server) = self.configured_server() {
                let generation = self.config_state().generation;
                let fetched = self.has_convex_backend()
                    && self.config_from_convex(&flow, generation, &server).await;
                if !fetched {
                    self.config_over_http(&flow, generation, &server).await;
                }
            }
            self.expire_config();
            Ok::<_, CoreError>(())
        })
        .await;
    }

    /// Hides notice `notice_id` until the server bumps it past `revision`; kept across restarts.
    pub fn dismiss_notice(&self, flow: String, notice_id: String, revision: u32) {
        #[expect(
            clippy::let_underscore_must_use,
            reason = "traced logs the call; a failed save is logged by write_plain"
        )]
        let _ = traced_sync("dismiss_notice", &flow, || {
            let id = notice_id.trim();
            if id.is_empty() {
                return Ok(());
            }
            let dismissed = {
                let _file = self
                    .shared
                    .locks
                    .config
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner);
                let mut stored = self.read_config();
                if stored.dismissed.get(id).is_none_or(|&seen| seen < revision) {
                    stored.dismissed.insert(id.to_owned(), revision);
                    self.write_plain(FILE, &stored);
                }
                stored.dismissed
            };
            self.update_config(|state| state.dismissed = dismissed);
            Ok(())
        });
    }

    /// Developer preview of a config state (`Off`: the real one), enforced by the same checks.
    pub fn set_config_preview(&self, flow: String, preview: ConfigPreviewKind) {
        crate::span("set_config_preview", &flow).in_scope(|| info!(?preview, "config preview"));
        let preview = (preview != ConfigPreviewKind::Off).then_some(preview);
        self.update_config(|state| state.preview = preview);
    }

    /// Stops the live watch when the app leaves the screen; on return, lets passed `expiresAt`s
    /// lift and watches again.
    pub(crate) fn on_config_app_shown(&self, on_screen: bool) {
        if !on_screen {
            let task = self.config_state().account_watch.take();
            drop(task);
            let old = self.config_state().watch.take();
            unwatch(old);
            return;
        }
        self.expire_config();
        if let Some(core) = self.me.get().and_then(Weak::upgrade) {
            core.follow_pack_account();
            core.subscribe_config_watch();
        }
    }

    /// The Developer server changed: that server's kept rules (none when never synced), then a
    /// fresh fetch and watch.
    pub(crate) fn on_config_server_changed(&self) {
        self.forget_pack_assignment();
        let want_watch = self.has_convex_backend();
        unwatch(self.reload_config(want_watch));
        if let Some(core) = self.me.get().and_then(Weak::upgrade) {
            start(&core);
        }
    }

    /// Watches `config:status` (`{}`, one subscription every phone shares) while on screen.
    fn subscribe_config_watch(self: &Arc<Self>) {
        let generation = {
            let state = self.config_state();
            if !state.want_watch || state.watch.is_some() || !self.events.on_screen() {
                return;
            }
            state.generation
        };
        let Ok(backend) = self.backend() else {
            return;
        };
        let server = self.forwarding_server();
        let weak = Arc::downgrade(self);
        let on_update = move |update: Result<Value, convex_client::CallError>| {
            let Some(core) = weak.upgrade() else { return };
            match update {
                Ok(raw) => {
                    let Some(wire) = WireClientConfig::parse_value(raw) else {
                        warn!("unreadable live client config: keeping the kept one");
                        return;
                    };
                    let task = core.clone();
                    let server = server.clone();
                    core.schedule
                        .runtime
                        .spawn("config.watch", async move {
                            task.apply_config(generation, &server, wire, Source::Convex);
                        })
                        .detach();
                }
                Err(error) => info!(?error, "client config live watch transient error"),
            }
        };
        let id = backend.watch(QUERY, json!({}), Box::new(on_update));
        let old = {
            let mut state = self.config_state();
            if state.generation != generation || !state.want_watch || !self.events.on_screen() {
                drop(state);
                backend.unwatch(id);
                return;
            }
            state.watch.replace(ActiveWatch {
                backend: backend.clone(),
                id,
            })
        };
        unwatch(old);
    }

    /// Enforces `wire` as if synced from the configured server, for tests of the choke points.
    #[cfg(test)]
    pub(crate) fn set_client_config_for_test(&self, wire: WireClientConfig) {
        self.update_config(|state| state.wire = Some(wire));
    }
}

#[test]
fn pack_swap_and_rollback_update_shell_and_enforcement_without_refetching() {
    let core = Core::open_simulated(
        "data",
        Arc::new(crate::store::fs::InMemoryFs::new()),
        Arc::new(crate::runtime::ManualClock::at(0)),
    )
    .unwrap();
    assert!(advertised_script_pack(&core).is_none());
    let mut wire = WireClientConfig::parse_value(json!({
        "schema": 1,
        "killSwitches": [{ "scope": "vtop_login", "belowPack": 5 }],
        "scriptPack": {
            "version": 5, "api": 0, "minEngine": 1, "archiveSha256": "a".repeat(64),
            "archiveBytes": 10, "url": "https://packs.example.com/5.tar.gz",
            "manifestJson": "{}", "signatureB64": "signed", "rolloutPct": 100
        }
    }))
    .unwrap();
    core.set_client_config_for_test(wire.clone());
    assert_eq!(advertised_script_pack(&core).unwrap().version, 5);
    let assert_paused = |paused| {
        assert_eq!(
            core.events.shell.view().client_config.is_login_paused(),
            paused
        );
        assert_eq!(core.check_scope("vtop_login").is_err(), paused);
    };
    assert_paused(true);
    reevaluate_for_pack(&core, 5);
    assert_paused(false);
    wire.script_pack = None;
    core.set_client_config_for_test(wire);
    assert!(advertised_script_pack(&core).is_none());
    assert_paused(false);
    reevaluate_for_pack(&core, 4);
    assert_paused(true);
}

#[cfg(test)]
mod tests;
