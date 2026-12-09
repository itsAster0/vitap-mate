//! Remote client config on a simulated runtime and disk: a Convex `config:status` and a
//! `GET /v1/config` in memory, and the choke points it pauses.

use std::collections::VecDeque;
use std::fmt;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use futures::future::BoxFuture;
use futures_lite::future::block_on;
use serde_json::{Value, json};
use vtop_client::client::{Hop, HopFuture, HopResponse, Transport, TransportError};

use super::{CONFIG_BG_COOLDOWN_SECS, FILE};
use crate::remote::backend::{Backend, Kind, OnUpdate};
use crate::runtime::{ManualClock, Runtime};
use crate::store::fs::InMemoryFs;
use crate::{Core, Shared};
use convex_client::{CallError, Served};
use vmate_domain::account::SignIn;
use vmate_domain::activity::{SyncKind, SyncOutcome};
use vmate_domain::client_config::{
    ClientConfigView, ClientRuntimeInfo, ConfigPreviewKind, InstallChannel, WireClientConfig,
};
use vmate_domain::policy::problem::CoreError;
use vtop_analytics::outing::OutingKind;

const SERVER: &str = "https://vmate.test.example";
const NOW_MS: i64 = 1_800_000_000_000;
const NOW: u64 = 1_800_000_000;
const BUILD: u64 = 3_002_607;

fn payload(switches: Value, notices: Value) -> Value {
    json!({ "schema": 1, "updatedAt": 1, "killSwitches": switches, "notices": notices })
}

fn wire(value: Value) -> WireClientConfig {
    WireClientConfig::parse_value(value).unwrap()
}

fn notice(id: &str, revision: u32) -> Value {
    json!({ "id": id, "revision": revision, "title": "VTOP is slow", "dismissible": true })
}

fn paused_scope(result: Result<impl fmt::Debug, CoreError>) -> String {
    match result {
        Err(CoreError::FeaturePaused { scope, .. }) => scope,
        other => panic!("expected FeaturePaused, got {other:?}"),
    }
}

#[derive(Default)]
struct BackendState {
    payload: Option<Value>,
    offline: bool,
    calls: Vec<String>,
    watches: Vec<(u64, OnUpdate)>,
    next_id: u64,
}

/// Convex with `config:status`, its live watch and the demo bundle.
#[derive(Default)]
struct ConfigBackend(Mutex<BackendState>);

impl ConfigBackend {
    fn new(payload: Option<Value>) -> Arc<Self> {
        let backend = Self::default();
        backend.0.lock().unwrap().payload = payload;
        Arc::new(backend)
    }

    fn offline() -> Arc<Self> {
        let backend = Self::default();
        backend.0.lock().unwrap().offline = true;
        Arc::new(backend)
    }

    fn set_payload(&self, payload: Value) {
        let mut state = self.0.lock().unwrap();
        state.payload = Some(payload.clone());
        for (_, on_update) in &state.watches {
            on_update(Ok(payload.clone()));
        }
    }

    fn watching(&self) -> usize {
        self.0.lock().unwrap().watches.len()
    }
}

impl Backend for ConfigBackend {
    fn run<'a>(
        &'a self,
        _kind: Kind,
        path: &'a str,
        _args: Value,
    ) -> BoxFuture<'a, (Result<Value, CallError>, Served)> {
        let mut state = self.0.lock().unwrap();
        state.calls.push(path.to_owned());
        let result = match path {
            _ if state.offline => Err(CallError::Closed),
            "config:status" => state
                .payload
                .clone()
                .ok_or_else(|| CallError::Message("no config".into())),
            "guides:demo" => Ok(json!({ "schema": 1, "pages": {
                "semesters": { "semesters": [{ "id": "AP1", "name": "Fall 2026" }], "update_time": 1 }
            } })),
            _ => Err(CallError::Message(format!("unexpected path: {path}"))),
        };
        Box::pin(async move { (result, Served::Server) })
    }

    fn set_auth(&self, _jwt: Option<String>) {}

    fn watch(&self, path: &str, _args: Value, on_update: OnUpdate) -> u64 {
        let mut state = self.0.lock().unwrap();
        assert_eq!(path, "config:status");
        state.next_id += 1;
        let id = state.next_id;
        if !state.offline
            && let Some(payload) = state.payload.clone()
        {
            on_update(Ok(payload));
        }
        state.watches.push((id, on_update));
        id
    }

    fn unwatch(&self, id: u64) {
        self.0.lock().unwrap().watches.retain(|(w, _)| *w != id);
    }
}

type Reply = Result<(u16, Vec<(String, String)>, Vec<u8>), ()>;

/// `GET /v1/config` answering from a queue (none left: unreachable), and every hop it heard.
#[derive(Default)]
struct Http {
    hops: Mutex<Vec<Hop>>,
    replies: Mutex<VecDeque<Reply>>,
}

impl fmt::Debug for Http {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Http")
    }
}

impl Http {
    fn reply(&self, reply: Reply) {
        self.replies.lock().unwrap().push_back(reply);
    }

    fn hops(&self) -> usize {
        self.hops.lock().unwrap().len()
    }

    fn last_etag(&self) -> Option<String> {
        let hops = self.hops.lock().unwrap();
        let hop = hops.last()?;
        hop.headers
            .iter()
            .find(|(name, _)| name == "If-None-Match")
            .map(|(_, value)| value.clone())
    }
}

impl Transport for Http {
    fn send(&self, hop: Hop) -> HopFuture<'_> {
        let url = hop.url.clone();
        self.hops.lock().unwrap().push(hop);
        let reply = self.replies.lock().unwrap().pop_front();
        Box::pin(async move {
            match reply {
                Some(Ok((status, headers, body))) => {
                    Ok(HopResponse::whole(status, headers, url, body))
                }
                _ => Err(TransportError::Connect("unreachable".into())),
            }
        })
    }
}

struct Phone {
    core: Arc<Core>,
    runtime: Arc<Runtime>,
    clock: Arc<ManualClock>,
    fs: Arc<InMemoryFs>,
    http: Arc<Http>,
}

impl Phone {
    /// The app opened on `fs` at build `build`, with Convex `backend` (none: HTTP only).
    fn boot(fs: Arc<InMemoryFs>, backend: Option<Arc<ConfigBackend>>, build: u64) -> Self {
        fs.write_raw(
            PathBuf::from("data").join(crate::remote::edge::SERVER_FILE),
            format!("{SERVER}\n").as_bytes(),
        );
        let clock = Arc::new(ManualClock::at(NOW_MS));
        let runtime = Arc::new(Runtime::simulated(clock.clone()));
        let mut shared = Shared::for_sim(fs.clone(), runtime.clone());
        if let Some(backend) = backend {
            shared.backend.lock().unwrap().set_backend_for_sim(backend);
        }
        let http = Arc::new(Http::default());
        shared.http = Some(http.clone());
        shared.client_runtime = ClientRuntimeInfo {
            app_build: build,
            app_version: "3.2.6".into(),
            install_channel: InstallChannel::Play,
        };
        let core =
            Core::open_with_fs_and_runtime("data", "cache", fs.clone(), runtime.clone(), shared)
                .unwrap();
        Self {
            core,
            runtime,
            clock,
            fs,
            http,
        }
    }

    fn shown(&self) -> ClientConfigView {
        self.core.events.shell.view().client_config.clone()
    }

    fn stored(&self) -> Value {
        serde_json::from_slice(&self.fs.read_raw(PathBuf::from("data").join(FILE)).unwrap())
            .unwrap()
    }

    /// Runs `work` on the core's runtime to its end.
    fn run<T: Send + 'static>(&self, work: impl Future<Output = T> + Send + 'static) -> T {
        let done = Arc::new(Mutex::new(None));
        let out = done.clone();
        let _task = self.runtime.spawn("test", async move {
            let value = work.await;
            *out.lock().unwrap() = Some(value);
        });
        for _ in 0..200 {
            self.runtime.step_all();
            let value = done.lock().unwrap().take();
            if let Some(value) = value {
                return value;
            }
        }
        panic!("not done");
    }
}

/// `client_config.json` as a run of the app on `server` left it.
fn kept(fs: &InMemoryFs, server: &str, wire: Value) {
    let stored = json!({ "server": server, "fetched_at": NOW, "wire": wire });
    fs.write_raw(
        PathBuf::from("data").join(FILE),
        &serde_json::to_vec(&stored).unwrap(),
    );
}

#[test]
fn boot_shows_the_kept_config_on_the_first_frame_signed_out() {
    let fs = Arc::new(InMemoryFs::new());
    let rules = payload(
        json!([{ "scope": "vtop_login" }]),
        json!([notice("slow", 1)]),
    );
    kept(&fs, SERVER, rules.clone());
    let phone = Phone::boot(fs, Some(ConfigBackend::offline()), BUILD);

    // Before any task ran or the network answered.
    let shown = phone.shown();
    assert!(shown.synced && shown.is_login_paused());
    assert_eq!(shown.notices.len(), 1);
    assert!(phone.core.student().is_none());
    phone.runtime.step_all();
    assert!(
        phone.shown().is_login_paused(),
        "offline keeps the kept config"
    );

    // Another server's rules are never enforced (Developer → Server).
    let other = Arc::new(InMemoryFs::new());
    kept(&other, "https://other.example", rules);
    assert!(!Phone::boot(other, None, BUILD).shown().synced);
}

#[test]
fn live_watch_updates_the_view_and_saves_only_changes() {
    let fs = Arc::new(InMemoryFs::new());
    let backend = ConfigBackend::new(Some(payload(json!([]), json!([notice("a", 1)]))));
    let phone = Phone::boot(fs, Some(backend.clone()), BUILD);
    phone.runtime.step_all();
    assert_eq!(phone.shown().notices[0].id, "a");

    // A marker the app doesn't know: gone only if the file is written again.
    let mut marked = phone.stored();
    marked["marker"] = json!(1);
    kept_raw(&phone, &marked);
    phone.core.app_shown("f".into(), true);
    phone.runtime.step_all();
    assert_eq!(backend.watching(), 1);
    assert_eq!(
        phone.stored()["marker"],
        json!(1),
        "unchanged: not saved again"
    );

    backend.set_payload(payload(json!([]), json!([notice("b", 1)])));
    phone.runtime.step_all();
    assert_eq!(phone.shown().notices[0].id, "b");
    let stored = phone.stored();
    assert!(stored.get("marker").is_none());
    assert_eq!(stored["wire"]["notices"][0]["id"], json!("b"));

    phone.core.app_shown("f".into(), false);
    assert_eq!(backend.watching(), 0);
}

fn kept_raw(phone: &Phone, value: &Value) {
    phone.fs.write_raw(
        PathBuf::from("data").join(FILE),
        &serde_json::to_vec(value).unwrap(),
    );
}

#[test]
fn login_switch_blocks_sign_in_before_any_hop_while_the_demo_signs_in() {
    let backend = ConfigBackend::new(Some(payload(json!([{ "scope": "vtop_login" }]), json!([]))));
    let phone = Phone::boot(Arc::new(InMemoryFs::new()), Some(backend.clone()), BUILD);
    phone.runtime.step_all();

    let core = phone.core.clone();
    let refused = phone.run(async move {
        core.sign_in("f".into(), "22BCE0001".into(), "pw".into())
            .await
    });
    assert_eq!(paused_scope(refused), "vtop_login");
    assert_eq!(phone.http.hops(), 0, "VTOP never heard of it");

    let core = phone.core.clone();
    let demo = phone.run(async move {
        core.sign_in("f".into(), "DEMO2026".into(), "vitapmate-demo".into())
            .await
    });
    assert_eq!(demo, Ok(SignIn::Done));

    // Even with every VTOP call paused, the demo account's pages read.
    backend.set_payload(payload(json!([{ "scope": "vtop_all" }]), json!([])));
    let core = phone.core.clone();
    phone.run(async move { core.refresh_client_config("f".into()).await });
    assert!(phone.shown().paused_for("page:semesters").is_some());
    let core = phone.core.clone();
    let semesters = phone.run(async move { core.fetch_semesters("f".into()).await });
    assert_eq!(semesters.unwrap().items.len(), 1);
}

#[test]
fn page_switch_blocks_only_that_fetch_and_keeps_its_cached_copy() {
    let clock = ManualClock::at(NOW_MS);
    let (core, vtop) = crate::test_vtop::signed_in("config-page", &clock);
    block_on(core.fetch_attendance("f".into())).unwrap();
    let asked = vtop.asked().len();

    core.set_client_config_for_test(wire(payload(
        json!([{ "scope": "page:attendance", "belowBuild": null }]),
        json!([]),
    )));
    let refused = block_on(core.fetch_attendance("f".into()));
    assert_eq!(paused_scope(refused), "page:attendance");
    assert_eq!(vtop.asked().len(), asked, "VTOP was not asked");
    assert!(core.cached_attendance("f".into()).is_some());
    block_on(core.fetch_timetable("f".into())).unwrap();
}

#[test]
fn vtop_all_blocks_sign_in_relogin_pages_writes_and_background_sync() {
    let clock = ManualClock::at(NOW_MS);
    let (core, vtop) = crate::test_vtop::signed_in("config-all", &clock);
    core.set_client_config_for_test(wire(payload(json!([{ "scope": "vtop_all" }]), json!([]))));

    assert_eq!(
        paused_scope(block_on(core.fetch_timetable("f".into()))),
        "vtop_all"
    );
    assert_eq!(
        paused_scope(block_on(core.cancel_outing(
            "f".into(),
            OutingKind::Weekend,
            "123".into()
        ))),
        "vtop_all"
    );
    let slot = core.current().unwrap();
    let seen = block_on(slot.read()).logins;
    assert_eq!(
        paused_scope(block_on(core.relogin(&slot, seen))),
        "vtop_all"
    );
    assert_eq!(
        paused_scope(block_on(core.sign_in(
            "f".into(),
            "22BCE0002".into(),
            "pw".into()
        ))),
        "vtop_all"
    );
    let synced = block_on(
        core.clone()
            .sync("f".into(), SyncKind::Background, Some(5_000)),
    );
    assert_eq!((synced.outcome, synced.fetched), (SyncOutcome::Done, 0));
    assert!(vtop.asked().is_empty(), "{:?}", vtop.asked());

    // A writes-only switch leaves reads alone.
    core.set_client_config_for_test(wire(payload(
        json!([{ "scope": "vtop_writes" }]),
        json!([]),
    )));
    let refused = block_on(core.cancel_outing("f".into(), OutingKind::General, "1".into()));
    assert_eq!(paused_scope(refused), "vtop_writes");
    block_on(core.fetch_timetable("f".into())).unwrap();
}

#[test]
fn an_expired_switch_lifts_offline_on_time() {
    let fs = Arc::new(InMemoryFs::new());
    let expires = NOW + 60;
    kept(
        &fs,
        SERVER,
        payload(
            json!([{ "scope": "page:attendance", "expiresAt": expires }]),
            json!([]),
        ),
    );
    let phone = Phone::boot(fs, None, BUILD);
    assert!(phone.core.paused_for("page:attendance").is_some());
    phone.clock.advance(59_000);
    assert!(phone.core.paused_for("page:attendance").is_some());
    phone.clock.advance(1_000);
    assert!(phone.core.paused_for("page:attendance").is_none());
    assert!(phone.shown().paused_scopes.is_empty(), "the shell hears it");
    assert_eq!(phone.http.hops(), 0);
}

#[test]
fn an_app_update_lifts_below_build_rules_on_reopen_offline() {
    let fs = Arc::new(InMemoryFs::new());
    kept(
        &fs,
        SERVER,
        payload(
            json!([{ "scope": "page:attendance", "belowBuild": 3_002_700 }]),
            json!([]),
        ),
    );
    let old = Phone::boot(fs.clone(), Some(ConfigBackend::offline()), BUILD);
    let paused = old.core.paused_for("page:attendance").unwrap();
    assert_eq!(paused.fix_build, Some(3_002_700));
    drop(old);

    let updated = Phone::boot(fs, Some(ConfigBackend::offline()), 3_002_700);
    updated.runtime.step_all();
    assert!(updated.core.paused_for("page:attendance").is_none());
    assert!(updated.shown().synced);
}

#[test]
fn a_dismissed_notice_stays_hidden_across_reopen_until_its_revision_bumps() {
    let fs = Arc::new(InMemoryFs::new());
    let first = ConfigBackend::new(Some(payload(json!([]), json!([notice("slow", 1)]))));
    let phone = Phone::boot(fs.clone(), Some(first), BUILD);
    phone.runtime.step_all();
    assert_eq!(phone.shown().notices.len(), 1);
    phone.core.dismiss_notice("f".into(), "slow".into(), 1);
    assert!(phone.shown().notices.is_empty());
    assert_eq!(phone.shown().all_matching_notices.len(), 1);
    drop(phone);

    let reopened = Phone::boot(fs.clone(), Some(ConfigBackend::offline()), BUILD);
    assert!(reopened.shown().notices.is_empty());
    drop(reopened);

    let bumped = ConfigBackend::new(Some(payload(json!([]), json!([notice("slow", 2)]))));
    let phone = Phone::boot(fs, Some(bumped), BUILD);
    phone.runtime.step_all();
    assert_eq!(phone.shown().notices[0].revision, 2);
}

#[test]
fn background_sync_keeps_its_cooldown_revalidates_and_fails_open() {
    let phone = Phone::boot(Arc::new(InMemoryFs::new()), None, BUILD);
    let sync = |phone: &Phone| {
        let core = phone.core.clone();
        phone.run(async move { core.sync_client_config_if_stale("f".into()).await });
    };
    let rules = payload(json!([{ "scope": "background_sync" }]), json!([]));
    let etag = ("ETag".to_owned(), "\"e1\"".to_owned());
    phone
        .http
        .reply(Ok((200, vec![etag], rules.to_string().into_bytes())));
    sync(&phone);
    assert_eq!((phone.http.hops(), phone.http.last_etag()), (1, None));
    assert!(phone.core.paused_for("background_sync").is_some());
    assert_eq!(phone.stored()["etag"], json!("\"e1\""));

    // Within the cooldown: no network at all.
    sync(&phone);
    assert_eq!(phone.http.hops(), 1);

    phone.clock.advance(CONFIG_BG_COOLDOWN_SECS * 1000);
    phone.http.reply(Ok((304, Vec::new(), Vec::new())));
    sync(&phone);
    assert_eq!(phone.http.hops(), 2);
    assert_eq!(phone.http.last_etag().as_deref(), Some("\"e1\""));
    assert_eq!(
        phone.stored()["fetched_at"],
        json!(NOW + CONFIG_BG_COOLDOWN_SECS)
    );
    sync(&phone);
    assert_eq!(phone.http.hops(), 2, "a 304 restarts the cooldown");

    // Unreachable, then garbage: the kept config stays in force.
    phone.clock.advance(CONFIG_BG_COOLDOWN_SECS * 1000);
    sync(&phone);
    phone.http.reply(Ok((200, Vec::new(), b"<html>".to_vec())));
    sync(&phone);
    assert_eq!(phone.http.hops(), 4);
    assert!(phone.core.paused_for("background_sync").is_some());
}

#[test]
fn a_developer_preview_is_enforced_until_turned_off() {
    let phone = Phone::boot(Arc::new(InMemoryFs::new()), None, BUILD);
    assert!(phone.core.check_scope("vtop_login").is_ok());
    phone
        .core
        .set_config_preview("f".into(), ConfigPreviewKind::LoginPaused);
    assert!(phone.shown().is_login_paused());
    assert_eq!(
        paused_scope(phone.core.check_scope("vtop_login")),
        "vtop_login"
    );
    phone
        .core
        .set_config_preview("f".into(), ConfigPreviewKind::Off);
    assert!(phone.core.check_scope("vtop_login").is_ok());
    assert!(!phone.shown().synced);
}
