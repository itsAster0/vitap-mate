use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use futures::future::BoxFuture;
use serde_json::{Value, json};

use crate::remote::backend::{Backend, Kind, OnUpdate};
use crate::runtime::{ManualClock, Runtime};
use crate::store::fs::InMemoryFs;
use crate::{ACCOUNT, Core, Shared};
use convex_client::{CallError, Served};
use vmate_domain::foundations::session_phase::{AppPhase, InviteStatus, SessionEvent};
use vmate_domain::policy::route_plan::Route;
use vmate_domain::shell::{FeatureFlags, SERVER_FEATURES_FLAG};

const TEST_SERVER: &str = "https://vmate.test.example";

struct Watched {
    id: u64,
    path: String,
    args: Value,
    cb: OnUpdate,
}

#[derive(Default)]
struct FlagBackendState {
    invite_only: bool,
    server_invite_only: bool,
    invited: Vec<String>,
    message: Option<String>,
    flags: BTreeMap<String, bool>,
    discord_url: Option<String>,
    omit_flags: bool,
    offline: bool,
    calls: Vec<(String, Value)>,
    next_id: u64,
    watches: Vec<Watched>,
}

struct FlagBackend(Mutex<FlagBackendState>);

impl FlagBackend {
    fn new(invite_only: bool, server_invite_only: bool, discord_url: Option<&str>) -> Arc<Self> {
        Arc::new(Self(Mutex::new(FlagBackendState {
            invite_only,
            server_invite_only,
            discord_url: discord_url.map(ToOwned::to_owned),
            ..FlagBackendState::default()
        })))
    }

    fn answer_json(state: &FlagBackendState, args: &Value) -> Value {
        let regno = args.get("regno").and_then(Value::as_str);
        let is_invited =
            regno.is_some_and(|r| state.invited.iter().any(|ok| ok.eq_ignore_ascii_case(r)));
        let allowed = !state.invite_only || is_invited;
        let server_gate = state.invite_only || state.server_invite_only;
        let server_allowed = !server_gate || is_invited;
        let mut reply = json!({
            "inviteOnly": state.invite_only,
            "allowed": allowed,
            "message": if allowed { None } else { state.message.clone() },
            "discordUrl": state.discord_url,
        });
        if !state.omit_flags {
            reply["serverInviteOnly"] = json!(server_gate);
            reply["serverAllowed"] = json!(server_allowed);
            reply["serverMessage"] = json!(if server_allowed {
                None
            } else {
                state.message.clone()
            });
            reply["flags"] = json!(state.flags);
        }
        reply
    }

    fn broadcast(state: &FlagBackendState) {
        for watched in &state.watches {
            if watched.path == "access:check" {
                (watched.cb)(Ok(Self::answer_json(state, &watched.args)));
            }
        }
    }

    fn set_invite_only(&self, enabled: bool) {
        let mut state = self.0.lock().unwrap();
        state.invite_only = enabled;
        Self::broadcast(&state);
    }

    fn set_message(&self, message: Option<&str>) {
        let mut state = self.0.lock().unwrap();
        state.message = message.map(ToOwned::to_owned);
        Self::broadcast(&state);
    }

    fn allow_regno(&self, regno: &str) {
        let mut state = self.0.lock().unwrap();
        state.invited.push(regno.to_ascii_uppercase());
        Self::broadcast(&state);
    }

    fn revoke_regno(&self, regno: &str) {
        let mut state = self.0.lock().unwrap();
        state.invited.retain(|r| !r.eq_ignore_ascii_case(regno));
        Self::broadcast(&state);
    }

    fn set_flag(&self, key: &str, enabled: bool) {
        let mut state = self.0.lock().unwrap();
        state.flags.insert(key.to_owned(), enabled);
        Self::broadcast(&state);
    }

    fn set_discord_url(&self, discord_url: Option<&str>) {
        let mut state = self.0.lock().unwrap();
        state.discord_url = discord_url.map(ToOwned::to_owned);
        Self::broadcast(&state);
    }

    fn set_offline(&self, offline: bool) {
        self.0.lock().unwrap().offline = offline;
    }

    fn calls(&self) -> Vec<(String, Value)> {
        self.0.lock().unwrap().calls.clone()
    }

    fn active_watches(&self) -> usize {
        let state = self.0.lock().unwrap();
        state
            .watches
            .iter()
            .filter(|w| w.path == "access:check")
            .count()
    }
}

impl Backend for FlagBackend {
    fn run<'a>(
        &'a self,
        _kind: Kind,
        path: &'a str,
        args: Value,
    ) -> BoxFuture<'a, (Result<Value, CallError>, Served)> {
        let result = {
            let mut state = self.0.lock().unwrap();
            state.calls.push((path.to_owned(), args.clone()));
            if state.offline {
                Err(CallError::Closed)
            } else if path == "access:check" {
                Ok(Self::answer_json(&state, &args))
            } else {
                Err(CallError::Message(format!("unexpected path: {path}")))
            }
        };
        Box::pin(async move { (result, Served::Server) })
    }

    fn set_auth(&self, _jwt: Option<String>) {}

    fn watch(&self, path: &str, args: Value, on_update: OnUpdate) -> u64 {
        let mut state = self.0.lock().unwrap();
        state.next_id += 1;
        let id = state.next_id;
        let initial =
            (!state.offline && path == "access:check").then(|| Self::answer_json(&state, &args));
        state.watches.push(Watched {
            id,
            path: path.to_owned(),
            args,
            cb: on_update,
        });
        if let Some(reply) = initial
            && let Some(watched) = state.watches.last()
        {
            (watched.cb)(Ok(reply));
        }
        id
    }

    fn unwatch(&self, id: u64) {
        self.0.lock().unwrap().watches.retain(|w| w.id != id);
    }
}

fn sim_core(
    fs: Arc<InMemoryFs>,
    clock: Arc<ManualClock>,
    backend: Option<Arc<FlagBackend>>,
    server_url: Option<&str>,
) -> (Arc<Core>, Arc<Runtime>) {
    if let Some(url) = server_url {
        fs.write_raw(
            std::path::PathBuf::from("data").join(crate::remote::edge::SERVER_FILE),
            format!("{url}\n").as_bytes(),
        );
    }
    let runtime = Arc::new(Runtime::simulated(clock));
    let shared = Shared::for_sim(fs.clone(), runtime.clone());
    if let Some(backend) = backend {
        shared.backend.lock().unwrap().set_backend_for_sim(backend);
    }
    let core =
        Core::open_with_fs_and_runtime("data", "cache", fs, runtime.clone(), shared).unwrap();
    (core, runtime)
}

fn seed_account(fs: &InMemoryFs, username: &str, regno: &str) {
    fs.write_raw(
        std::path::PathBuf::from("data").join(ACCOUNT),
        serde_json::to_vec(&json!({
            "username": username,
            "password": "pw",
            "registration_number": regno,
            "rejected": false,
            "server_rejected": false,
        }))
        .unwrap()
        .as_slice(),
    );
}

#[test]
fn global_invite_only_blocks_uninvited_at_login_and_unlocks_when_invited_or_turned_off() {
    let fs = Arc::new(InMemoryFs::new());
    let clock = Arc::new(ManualClock::at(1_700_000_000_000));
    seed_account(&fs, "john.doe", "22BCE0001");
    let backend = FlagBackend::new(true, true, Some("https://discord.gg/live"));
    backend.set_message(Some("Ask in Discord for beta access."));
    let (core, runtime) = sim_core(fs, clock, Some(backend.clone()), Some(TEST_SERVER));

    core.step_phase(SessionEvent::Account {
        user: Some("john.doe".into()),
    });
    core.app_shown("f".into(), true);
    futures_lite::future::block_on(core.clone().run_access_gate("john.doe".into()));
    runtime.step_all();

    // Global `invite_only: true` holds uninvited students on InviteGateScreen.
    assert_eq!(
        core.current_phase(),
        AppPhase::InviteGate {
            user: "john.doe".into(),
            status: InviteStatus::NotInvited {
                regno: "22BCE0001".into(),
                message: Some("Ask in Discord for beta access.".into()),
                discord_url: Some("https://discord.gg/live".into()),
            },
        }
    );
    assert_eq!(core.feature_flags(), FeatureFlags::server_only());
    assert!(!core.vitian_backup().available);

    // Turning global `invite_only` OFF (while keeping `server_invite_only` ON) unlocks the app
    // immediately while keeping server-side features and VITian backup invite-only!
    backend.set_invite_only(false);
    runtime.step_all();
    assert!(!matches!(
        core.current_phase(),
        AppPhase::InviteGate { .. } | AppPhase::LoadingAccount { .. }
    ));
    assert_eq!(core.feature_flags(), FeatureFlags::server_only());
    assert!(!core.vitian_backup().available);
    assert_eq!(
        core.events.shell.view().invite_message.as_deref(),
        Some("Ask in Discord for beta access.")
    );

    // Turning global `invite_only` back ON immediately returns uninvited students to InviteGate.
    backend.set_invite_only(true);
    runtime.step_all();
    assert!(matches!(
        core.current_phase(),
        AppPhase::InviteGate {
            status: InviteStatus::NotInvited { .. },
            ..
        }
    ));

    // Inviting the student unlocks BOTH the global gate and all server features live.
    backend.allow_regno("22BCE0001");
    runtime.step_all();
    assert!(!matches!(
        core.current_phase(),
        AppPhase::InviteGate { .. } | AppPhase::LoadingAccount { .. }
    ));
    assert_eq!(core.feature_flags(), FeatureFlags::all_enabled());
    assert!(core.vitian_backup().available);

    // Revoking while global `invite_only` is ON immediately re-gates the student.
    backend.revoke_regno("22BCE0001");
    runtime.step_all();
    assert!(matches!(
        core.current_phase(),
        AppPhase::InviteGate {
            status: InviteStatus::NotInvited { .. },
            ..
        }
    ));
    assert_eq!(core.feature_flags(), FeatureFlags::server_only());
}

#[test]
fn global_off_with_server_invite_only_admits_immediately_and_gates_server_features() {
    let fs = Arc::new(InMemoryFs::new());
    let clock = Arc::new(ManualClock::at(1_700_000_000_000));
    seed_account(&fs, "john.doe", "22BCE0001");
    let backend = FlagBackend::new(false, true, Some("https://discord.gg/live"));
    backend.set_message(Some("Server features are invite-only."));
    let (core, runtime) = sim_core(fs, clock, Some(backend.clone()), Some(TEST_SERVER));

    core.step_phase(SessionEvent::Account {
        user: Some("john.doe".into()),
    });
    core.app_shown("f".into(), true);
    futures_lite::future::block_on(core.clone().run_access_gate("john.doe".into()));
    runtime.step_all();

    // Global gate is OFF: student enters the app directly!
    assert!(!matches!(
        core.current_phase(),
        AppPhase::InviteGate { .. } | AppPhase::LoadingAccount { .. }
    ));
    let access_calls: Vec<_> = backend
        .calls()
        .into_iter()
        .filter(|(p, _)| p == "access:check")
        .collect();
    assert_eq!(
        access_calls,
        vec![("access:check".into(), json!({ "regno": "22BCE0001" }))]
    );
    assert_eq!(
        core.events.shell.view().invite_message.as_deref(),
        Some("Server features are invite-only.")
    );
    assert_eq!(core.feature_flags(), FeatureFlags::server_only());
    assert!(!core.vitian_backup().available);
}

#[test]
fn live_invite_grant_unlocks_features_and_survives_offline_restart_only_for_same_regno() {
    let fs = Arc::new(InMemoryFs::new());
    let clock = Arc::new(ManualClock::at(1_700_000_000_000));
    seed_account(&fs, "john.doe", "22BCE0001");
    let backend = FlagBackend::new(false, true, Some("https://discord.gg/first"));
    backend.set_message(Some("Invite required."));
    let (core, runtime) = sim_core(
        fs.clone(),
        clock.clone(),
        Some(backend.clone()),
        Some(TEST_SERVER),
    );
    core.step_phase(SessionEvent::Account {
        user: Some("john.doe".into()),
    });
    core.app_shown("f".into(), true);
    futures_lite::future::block_on(core.clone().run_access_gate("john.doe".into()));
    runtime.step_all();

    assert_eq!(core.feature_flags(), FeatureFlags::server_only());
    assert!(!core.vitian_backup().available);
    assert!(core.set_route("f".into(), Route::Proxy).is_err());

    // Add 22BCE0001 to the `invites` table: unlocks features live, clears invite_message, caches to disk.
    backend.set_discord_url(Some("https://discord.gg/second"));
    backend.allow_regno("22BCE0001");
    runtime.step_all();
    assert_eq!(core.feature_flags(), FeatureFlags::all_enabled());
    assert_eq!(
        core.events.shell.view().features,
        FeatureFlags::all_enabled()
    );
    assert_eq!(core.events.shell.view().invite_message, None);
    assert!(core.vitian_backup().available);
    assert!(core.set_route("f".into(), Route::Proxy).is_ok());
    assert_eq!(
        core.events.shell.view().discord_url.as_deref(),
        Some("https://discord.gg/second")
    );
    let stored = core.read_access();
    assert!(stored.global_allowed);
    assert!(stored.allowed);
    assert_eq!(stored.allowed_regno.as_deref(), Some("22BCE0001"));

    // Explicit `server_features: false` kill-switch turns everything off even for invited users.
    backend.set_flag(SERVER_FEATURES_FLAG, false);
    runtime.step_all();
    assert_eq!(core.feature_flags(), FeatureFlags::server_only());
    assert!(!core.vitian_backup().available);

    // Re-enable `server_features: true` before testing offline restart.
    backend.set_flag(SERVER_FEATURES_FLAG, true);
    runtime.step_all();
    assert_eq!(core.feature_flags(), FeatureFlags::all_enabled());

    // Restart completely offline: cached admission, flags, and discord_url stay intact from access.json!
    let offline_backend = FlagBackend::new(true, true, None);
    offline_backend.set_offline(true);
    let (core2, runtime2) = sim_core(
        fs.clone(),
        clock.clone(),
        Some(offline_backend),
        Some(TEST_SERVER),
    );
    assert_eq!(core2.feature_flags(), FeatureFlags::all_enabled());
    core2.step_phase(SessionEvent::Account {
        user: Some("john.doe".into()),
    });
    core2.app_shown("f".into(), true);
    futures_lite::future::block_on(core2.clone().run_access_gate("john.doe".into()));
    runtime2.step_all();
    // Transient offline error never locks out or clears cached access.
    assert!(!matches!(
        core2.current_phase(),
        AppPhase::InviteGate { .. }
    ));
    assert_eq!(core2.feature_flags(), FeatureFlags::all_enabled());

    // Different student on the same phone must NOT inherit 22BCE0001's cached invite or admission.
    seed_account(&fs, "other.student", "22BCE9999");
    let offline_backend2 = FlagBackend::new(true, true, None);
    offline_backend2.set_offline(true);
    let (core3, runtime3) = sim_core(fs, clock, Some(offline_backend2), Some(TEST_SERVER));
    assert_eq!(core3.feature_flags(), FeatureFlags::server_only());
    core3.step_phase(SessionEvent::Account {
        user: Some("other.student".into()),
    });
    core3.app_shown("f".into(), true);
    futures_lite::future::block_on(core3.clone().run_access_gate("other.student".into()));
    runtime3.step_all();
    assert!(matches!(
        core3.current_phase(),
        AppPhase::InviteGate {
            status: InviteStatus::Failed { .. },
            ..
        }
    ));
}

#[test]
fn changing_server_clears_old_cached_flags_and_resyncs() {
    let fs = Arc::new(InMemoryFs::new());
    let clock = Arc::new(ManualClock::at(1_700_000_000_000));
    seed_account(&fs, "john.doe", "22BCE0001");
    let backend = FlagBackend::new(false, false, None);
    let (core, runtime) = sim_core(fs, clock, Some(backend), Some(TEST_SERVER));
    core.step_phase(SessionEvent::Account {
        user: Some("john.doe".into()),
    });
    core.app_shown("f".into(), true);
    futures_lite::future::block_on(core.clone().run_access_gate("john.doe".into()));
    runtime.step_all();
    assert_eq!(core.feature_flags(), FeatureFlags::all_enabled());

    // Switch to a different server URL: cached flags from the old server do NOT leak over.
    core.dev_set_forwarding_server("f".into(), Some("https://other.example.com".into()))
        .unwrap();
    runtime.step_all();
    assert_eq!(core.feature_flags(), FeatureFlags::server_only());
    assert!(!core.vitian_backup().available);
}

#[test]
fn unset_server_url_runs_local_only_with_all_flags_off() {
    let fs = Arc::new(InMemoryFs::new());
    let clock = Arc::new(ManualClock::at(1_700_000_000_000));
    seed_account(&fs, "john.doe", "22BCE0001");
    let (core, runtime) = sim_core(fs, clock, None, None);
    if crate::remote::edge::compiled_server().is_some() {
        return;
    }
    assert!(!core.has_convex_backend());
    core.step_phase(SessionEvent::Account {
        user: Some("john.doe".into()),
    });
    core.app_shown("f".into(), true);
    futures_lite::future::block_on(core.clone().run_access_gate("john.doe".into()));
    runtime.step_all();

    assert!(!matches!(core.current_phase(), AppPhase::InviteGate { .. }));
    assert_eq!(core.feature_flags(), FeatureFlags::default());
    assert!(!core.vitian_backup().available);
    assert!(core.set_route("f".into(), Route::Proxy).is_err());
    assert!(futures_lite::future::block_on(core.connected_apps("f".into())).is_err());
    assert!(futures_lite::future::block_on(core.server_account("f".into())).is_err());
    assert!(futures_lite::future::block_on(core.set_up_forwarding("f".into())).is_err());
}

#[test]
fn older_server_omitting_flags_field_works_with_existing_invites_table() {
    let fs = Arc::new(InMemoryFs::new());
    let clock = Arc::new(ManualClock::at(1_700_000_000_000));
    seed_account(&fs, "john.doe", "22BCE0001");
    let backend = FlagBackend::new(true, false, Some("https://discord.gg/old"));
    backend.0.lock().unwrap().omit_flags = true;
    let (core, runtime) = sim_core(fs, clock, Some(backend.clone()), Some(TEST_SERVER));
    core.step_phase(SessionEvent::Account {
        user: Some("john.doe".into()),
    });
    core.app_shown("f".into(), true);
    futures_lite::future::block_on(core.clone().run_access_gate("john.doe".into()));
    runtime.step_all();

    // Uninvited on older prod server: blocked at global InviteGate, live Discord URL received.
    assert!(matches!(
        core.current_phase(),
        AppPhase::InviteGate {
            status: InviteStatus::NotInvited { .. },
            ..
        }
    ));
    assert_eq!(core.feature_flags(), FeatureFlags::server_only());
    assert_eq!(
        core.events.shell.view().discord_url.as_deref(),
        Some("https://discord.gg/old")
    );

    // Invited on older prod server (still no `flags` field): unlocks app and all features via `invites`.
    backend.allow_regno("22BCE0001");
    runtime.step_all();
    assert!(!matches!(core.current_phase(), AppPhase::InviteGate { .. }));
    assert_eq!(core.feature_flags(), FeatureFlags::all_enabled());
}

#[test]
fn app_shown_pauses_and_resumes_live_access_watch() {
    let fs = Arc::new(InMemoryFs::new());
    let clock = Arc::new(ManualClock::at(1_700_000_000_000));
    seed_account(&fs, "john.doe", "22BCE0001");
    let backend = FlagBackend::new(false, false, None);
    let (core, runtime) = sim_core(fs, clock, Some(backend.clone()), Some(TEST_SERVER));
    core.app_shown("f".into(), true);
    futures_lite::future::block_on(core.clone().run_access_gate("john.doe".into()));
    runtime.step_all();
    assert_eq!(backend.active_watches(), 1);

    core.app_shown("f".into(), false);
    assert_eq!(backend.active_watches(), 0);

    core.app_shown("f".into(), true);
    assert_eq!(backend.active_watches(), 1);
}
