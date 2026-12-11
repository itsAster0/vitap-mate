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
    assert_eq!(stored.global_allowed, Some(true));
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

fn seed_access(fs: &InMemoryFs, raw: Value) {
    fs.write_raw(
        std::path::PathBuf::from("data").join(super::FILE),
        serde_json::to_vec(&raw).unwrap().as_slice(),
    );
}

#[test]
fn upgrade_from_mid_326_access_json_without_global_allowed_survives_offline_and_revokes_on_server()
{
    let fs = Arc::new(InMemoryFs::new());
    let clock = Arc::new(ManualClock::at(1_700_000_000_000));
    seed_account(&fs, "john.doe", "22BCE0001");
    // Pre-3002608 shape: `allowed: true`, no `global_allowed` field.
    seed_access(
        &fs,
        json!({
            "discord_url": "https://discord.gg/mid326",
            "discord_url_synced": true,
            "flags_server": TEST_SERVER,
            "feature_flags": { "server_features": true },
            "allowed_regno": "22BCE0001",
            "allowed": true
        }),
    );

    let offline = FlagBackend::new(true, true, None);
    offline.set_offline(true);
    let (core, runtime) = sim_core(fs.clone(), clock.clone(), Some(offline), Some(TEST_SERVER));
    assert_eq!(core.feature_flags(), FeatureFlags::all_enabled());
    core.step_phase(SessionEvent::Account {
        user: Some("john.doe".into()),
    });
    core.app_shown("f".into(), true);
    futures_lite::future::block_on(core.clone().run_access_gate("john.doe".into()));
    runtime.step_all();

    assert!(!matches!(
        core.current_phase(),
        AppPhase::InviteGate { .. } | AppPhase::LoadingAccount { .. }
    ));
    assert_eq!(core.feature_flags(), FeatureFlags::all_enabled());

    // Once back online, an explicit server revocation still gates the student and persists.
    let revoked_backend = FlagBackend::new(true, true, Some("https://discord.gg/live"));
    let (core2, runtime2) = sim_core(
        fs.clone(),
        clock.clone(),
        Some(revoked_backend),
        Some(TEST_SERVER),
    );
    core2.step_phase(SessionEvent::Account {
        user: Some("john.doe".into()),
    });
    core2.app_shown("f".into(), true);
    futures_lite::future::block_on(core2.clone().run_access_gate("john.doe".into()));
    runtime2.step_all();

    assert!(matches!(
        core2.current_phase(),
        AppPhase::InviteGate {
            status: InviteStatus::NotInvited { .. },
            ..
        }
    ));
    assert_eq!(core2.read_access().global_allowed, Some(false));
    assert!(!core2.read_access().allowed);
}

#[test]
fn upgrade_from_early_326_verified_and_exempt_access_json_survives_offline_until_server_revokes() {
    // 1. Early 3.2.6 `verified` shape.
    let fs = Arc::new(InMemoryFs::new());
    let clock = Arc::new(ManualClock::at(1_700_000_000_000));
    seed_account(&fs, "john.doe", "22BCE0001");
    seed_access(
        &fs,
        json!({
            "invite_exempt": false,
            "verified": {
                "server": TEST_SERVER,
                "regno": "22BCE0001",
                "proved": true
            },
            "discord_url": "https://discord.gg/early",
            "discord_url_synced": true
        }),
    );

    let offline = FlagBackend::new(true, true, None);
    offline.set_offline(true);
    let (core, runtime) = sim_core(fs.clone(), clock.clone(), Some(offline), Some(TEST_SERVER));
    core.step_phase(SessionEvent::Account {
        user: Some("john.doe".into()),
    });
    core.app_shown("f".into(), true);
    futures_lite::future::block_on(core.clone().run_access_gate("john.doe".into()));
    runtime.step_all();
    assert!(!matches!(
        core.current_phase(),
        AppPhase::InviteGate { .. } | AppPhase::LoadingAccount { .. }
    ));

    // Different student must NOT inherit early 3.2.6 `verified` entry.
    seed_account(&fs, "other.student", "22BCE9999");
    let offline2 = FlagBackend::new(true, true, None);
    offline2.set_offline(true);
    let (core_other, runtime_other) =
        sim_core(fs.clone(), clock.clone(), Some(offline2), Some(TEST_SERVER));
    core_other.step_phase(SessionEvent::Account {
        user: Some("other.student".into()),
    });
    core_other.app_shown("f".into(), true);
    futures_lite::future::block_on(core_other.clone().run_access_gate("other.student".into()));
    runtime_other.step_all();
    assert!(matches!(
        core_other.current_phase(),
        AppPhase::InviteGate {
            status: InviteStatus::Failed { .. },
            ..
        }
    ));

    // 2. Early 3.2.6 `invite_exempt: true` shape.
    let fs2 = Arc::new(InMemoryFs::new());
    seed_account(&fs2, "grandfathered", "22BCE0002");
    seed_access(
        &fs2,
        json!({
            "invite_exempt": true,
            "discord_url": "https://discord.gg/early",
            "discord_url_synced": true
        }),
    );
    let offline3 = FlagBackend::new(true, true, None);
    offline3.set_offline(true);
    let (core_ex, runtime_ex) = sim_core(
        fs2.clone(),
        clock.clone(),
        Some(offline3),
        Some(TEST_SERVER),
    );
    core_ex.step_phase(SessionEvent::Account {
        user: Some("grandfathered".into()),
    });
    core_ex.app_shown("f".into(), true);
    futures_lite::future::block_on(core_ex.clone().run_access_gate("grandfathered".into()));
    runtime_ex.step_all();
    assert!(!matches!(
        core_ex.current_phase(),
        AppPhase::InviteGate { .. } | AppPhase::LoadingAccount { .. }
    ));

    // Explicit server revocation clears legacy `invite_exempt` so subsequent offline restarts stay gated.
    let revoker = FlagBackend::new(true, true, Some("https://discord.gg/live"));
    let (core_rev, runtime_rev) =
        sim_core(fs2.clone(), clock.clone(), Some(revoker), Some(TEST_SERVER));
    core_rev.step_phase(SessionEvent::Account {
        user: Some("grandfathered".into()),
    });
    core_rev.app_shown("f".into(), true);
    futures_lite::future::block_on(core_rev.clone().run_access_gate("grandfathered".into()));
    runtime_rev.step_all();
    assert!(matches!(
        core_rev.current_phase(),
        AppPhase::InviteGate {
            status: InviteStatus::NotInvited { .. },
            ..
        }
    ));
    let stored = core_rev.read_access();
    assert_eq!(stored.global_allowed, Some(false));
    assert!(!stored.invite_exempt);
    assert!(stored.verified.is_none());

    let offline4 = FlagBackend::new(true, true, None);
    offline4.set_offline(true);
    let (core_after, runtime_after) = sim_core(fs2, clock, Some(offline4), Some(TEST_SERVER));
    core_after.step_phase(SessionEvent::Account {
        user: Some("grandfathered".into()),
    });
    core_after.app_shown("f".into(), true);
    futures_lite::future::block_on(core_after.clone().run_access_gate("grandfathered".into()));
    runtime_after.step_all();
    assert!(matches!(
        core_after.current_phase(),
        AppPhase::InviteGate {
            status: InviteStatus::Failed { .. },
            ..
        }
    ));
}

struct FailingAccessBackend {
    response: Mutex<Result<Value, CallError>>,
}

impl FailingAccessBackend {
    fn new(response: Result<Value, CallError>) -> Arc<Self> {
        Arc::new(Self {
            response: Mutex::new(response),
        })
    }
}

impl Backend for FailingAccessBackend {
    fn run<'a>(
        &'a self,
        _kind: Kind,
        _path: &'a str,
        _args: Value,
    ) -> BoxFuture<'a, (Result<Value, CallError>, Served)> {
        let res = self.response.lock().unwrap().clone();
        Box::pin(async move { (res, Served::Server) })
    }

    fn set_auth(&self, _jwt: Option<String>) {}

    fn watch(&self, _path: &str, _args: Value, on_update: OnUpdate) -> u64 {
        let res = self.response.lock().unwrap().clone();
        on_update(res);
        1
    }

    fn unwatch(&self, _id: u64) {}
}

#[test]
fn cached_invite_is_never_revoked_by_server_or_parse_failures() {
    let failures: Vec<(&str, Result<Value, CallError>)> = vec![
        ("offline", Err(CallError::Closed)),
        (
            "server_500",
            Err(CallError::Message("500 internal error".into())),
        ),
        (
            "missing_fn",
            Err(CallError::Message(
                "Could not find public function for 'access:check'".into(),
            )),
        ),
        (
            "rate_limited",
            Err(CallError::Convex {
                message: "rate limited".into(),
                data: json!({ "code": "rate_limited", "error": "Slow down" }),
            }),
        ),
        ("empty_json", Ok(json!({}))),
        ("missing_allowed", Ok(json!({ "inviteOnly": true }))),
        ("missing_invite_only", Ok(json!({ "allowed": false }))),
        ("null_payload", Ok(Value::Null)),
    ];

    for (case, response) in failures {
        let fs = Arc::new(InMemoryFs::new());
        let clock = Arc::new(ManualClock::at(1_700_000_000_000));
        seed_account(&fs, "john.doe", "22BCE0001");
        seed_access(
            &fs,
            json!({
                "discord_url": "https://discord.gg/cached",
                "discord_url_synced": true,
                "flags_server": TEST_SERVER,
                "feature_flags": { "server_features": true },
                "allowed_regno": "22BCE0001",
                "global_allowed": true,
                "allowed": true
            }),
        );
        fs.write_raw(
            std::path::PathBuf::from("data").join(crate::remote::edge::SERVER_FILE),
            format!("{TEST_SERVER}\n").as_bytes(),
        );
        let runtime = Arc::new(Runtime::simulated(clock));
        let shared = Shared::for_sim(fs.clone(), runtime.clone());
        shared
            .backend
            .lock()
            .unwrap()
            .set_backend_for_sim(FailingAccessBackend::new(response));
        let core =
            Core::open_with_fs_and_runtime("data", "cache", fs, runtime.clone(), shared).unwrap();

        core.step_phase(SessionEvent::Account {
            user: Some("john.doe".into()),
        });
        core.app_shown("f".into(), true);
        futures_lite::future::block_on(core.clone().run_access_gate("john.doe".into()));
        runtime.step_all();

        assert!(
            !matches!(
                core.current_phase(),
                AppPhase::InviteGate { .. } | AppPhase::LoadingAccount { .. }
            ),
            "case {case} unexpectedly gated cached user"
        );
        assert_eq!(
            core.feature_flags(),
            FeatureFlags::all_enabled(),
            "case {case} unexpectedly cleared feature flags"
        );
        let stored = core.read_access();
        assert_eq!(
            stored.global_allowed,
            Some(true),
            "case {case} unexpectedly mutated cached global_allowed"
        );
        assert!(
            stored.allowed,
            "case {case} unexpectedly mutated cached allowed"
        );
    }
}

struct LockedCipher;

impl crate::store::account::PasswordCipher for LockedCipher {
    fn seal(&self, _plain: String) -> crate::store::account::Sealing {
        crate::store::account::Sealing::Unavailable
    }

    fn open(&self, _sealed: String) -> crate::store::account::Opening {
        crate::store::account::Opening::Unavailable
    }
}

#[test]
fn locked_keystore_still_resolves_saved_regno_and_never_wipes_cached_invite() {
    let fs = Arc::new(InMemoryFs::new());
    let clock = Arc::new(ManualClock::at(1_700_000_000_000));
    // Username differs from registration_number; password is sealed and Keystore is temporarily unavailable.
    fs.write_raw(
        std::path::PathBuf::from("data").join(ACCOUNT),
        serde_json::to_vec(&json!({
            "username": "john.doe",
            "sealed": "ciphertext-unavailable",
            "registration_number": "22BCE0001",
            "rejected": false,
            "server_rejected": false,
        }))
        .unwrap()
        .as_slice(),
    );
    seed_access(
        &fs,
        json!({
            "discord_url": "https://discord.gg/cached",
            "discord_url_synced": true,
            "flags_server": TEST_SERVER,
            "feature_flags": { "server_features": true },
            "allowed_regno": "22BCE0001",
            "global_allowed": true,
            "allowed": true
        }),
    );
    fs.write_raw(
        std::path::PathBuf::from("data").join(crate::remote::edge::SERVER_FILE),
        format!("{TEST_SERVER}\n").as_bytes(),
    );

    // Server has global invite_only ON and ONLY 22BCE0001 (not "john.doe") is invited!
    let backend = FlagBackend::new(true, true, Some("https://discord.gg/live"));
    backend.allow_regno("22BCE0001");

    let runtime = Arc::new(Runtime::simulated(clock));
    let mut shared = Shared::for_sim(fs.clone(), runtime.clone());
    shared.cipher = Some(Arc::new(LockedCipher));
    shared
        .backend
        .lock()
        .unwrap()
        .set_backend_for_sim(backend.clone());
    let core =
        Core::open_with_fs_and_runtime("data", "cache", fs, runtime.clone(), shared).unwrap();

    core.step_phase(SessionEvent::Account {
        user: Some("john.doe".into()),
    });
    core.app_shown("f".into(), true);
    futures_lite::future::block_on(core.clone().run_access_gate("john.doe".into()));
    runtime.step_all();

    assert!(!matches!(
        core.current_phase(),
        AppPhase::InviteGate { .. } | AppPhase::LoadingAccount { .. }
    ));
    assert_eq!(core.feature_flags(), FeatureFlags::all_enabled());
    let access_calls: Vec<_> = backend
        .calls()
        .into_iter()
        .filter(|(p, _)| p == "access:check")
        .collect();
    assert_eq!(
        access_calls,
        vec![("access:check".into(), json!({ "regno": "22BCE0001" }))]
    );
    let stored = core.read_access();
    assert_eq!(stored.allowed_regno.as_deref(), Some("22BCE0001"));
    assert_eq!(stored.global_allowed, Some(true));
    assert!(stored.allowed);
}

#[test]
fn regno_update_while_admitted_keeps_student_admitted_on_failure_and_revokes_on_server_denial() {
    let fs = Arc::new(InMemoryFs::new());
    let clock = Arc::new(ManualClock::at(1_700_000_000_000));
    // Initial account saved without registration_number yet (only username).
    fs.write_raw(
        std::path::PathBuf::from("data").join(ACCOUNT),
        serde_json::to_vec(&json!({
            "username": "john.doe",
            "password": "pw",
            "rejected": false,
            "server_rejected": false,
        }))
        .unwrap()
        .as_slice(),
    );
    let backend = FlagBackend::new(false, false, None);
    let (core, runtime) = sim_core(fs.clone(), clock, Some(backend.clone()), Some(TEST_SERVER));
    core.step_phase(SessionEvent::Account {
        user: Some("john.doe".into()),
    });
    core.app_shown("f".into(), true);
    futures_lite::future::block_on(core.clone().run_access_gate("john.doe".into()));
    runtime.step_all();
    assert!(!matches!(
        core.current_phase(),
        AppPhase::InviteGate { .. } | AppPhase::LoadingAccount { .. }
    ));

    // VTOP later reveals the real regno while Convex is temporarily offline: must NOT kick student out.
    seed_account(&fs, "john.doe", "22BCE0001");
    backend.set_offline(true);
    core.on_access_regno_updated("22BCE0001");
    runtime.step_all();
    assert!(!matches!(core.current_phase(), AppPhase::InviteGate { .. }));
    assert_eq!(core.feature_flags(), FeatureFlags::all_enabled());

    // Once Convex comes back and explicitly denies 22BCE0001 under global invite_only, gate immediately.
    backend.set_offline(false);
    backend.set_invite_only(true);
    runtime.step_all();
    assert!(matches!(
        core.current_phase(),
        AppPhase::InviteGate {
            status: InviteStatus::NotInvited { .. },
            ..
        }
    ));
}

#[test]
fn upgrade_from_mid_326_server_only_gate_and_corrupt_pair_preserve_offline_admission() {
    // 1. Mid-3.2.6 (3002605..07) with global invite_only OFF and server_invite_only ON:
    //    `allowed: false`, no `global_allowed`, `feature_flags: { "server_invite_only": true }`.
    let fs = Arc::new(InMemoryFs::new());
    let clock = Arc::new(ManualClock::at(1_700_000_000_000));
    seed_account(&fs, "john.doe", "22BCE0001");
    seed_access(
        &fs,
        json!({
            "discord_url": "https://discord.gg/mid326",
            "discord_url_synced": true,
            "flags_server": TEST_SERVER,
            "feature_flags": { "server_invite_only": true },
            "allowed_regno": "22BCE0001",
            "allowed": false
        }),
    );
    let offline = FlagBackend::new(true, true, None);
    offline.set_offline(true);
    let (core, runtime) = sim_core(fs.clone(), clock.clone(), Some(offline), Some(TEST_SERVER));
    core.step_phase(SessionEvent::Account {
        user: Some("john.doe".into()),
    });
    core.app_shown("f".into(), true);
    futures_lite::future::block_on(core.clone().run_access_gate("john.doe".into()));
    runtime.step_all();
    assert!(!matches!(
        core.current_phase(),
        AppPhase::InviteGate { .. } | AppPhase::LoadingAccount { .. }
    ));
    assert_eq!(core.feature_flags(), FeatureFlags::server_only());

    // 2. Mid-3.2.6 where global `invite_only: true` was cached and `allowed: false`: stays gated.
    seed_access(
        &fs,
        json!({
            "flags_server": TEST_SERVER,
            "feature_flags": { "invite_only": true },
            "allowed_regno": "22BCE0001",
            "allowed": false
        }),
    );
    let offline2 = FlagBackend::new(true, true, None);
    offline2.set_offline(true);
    let (core2, runtime2) = sim_core(fs.clone(), clock.clone(), Some(offline2), Some(TEST_SERVER));
    core2.step_phase(SessionEvent::Account {
        user: Some("john.doe".into()),
    });
    core2.app_shown("f".into(), true);
    futures_lite::future::block_on(core2.clone().run_access_gate("john.doe".into()));
    runtime2.step_all();
    assert!(matches!(
        core2.current_phase(),
        AppPhase::InviteGate {
            status: InviteStatus::Failed { .. },
            ..
        }
    ));

    // 3. Previously mis-migrated 3002608+ file (`global_allowed: false, allowed: true`): recovers.
    seed_access(
        &fs,
        json!({
            "flags_server": TEST_SERVER,
            "feature_flags": { "server_features": true },
            "allowed_regno": "22BCE0001",
            "global_allowed": false,
            "allowed": true
        }),
    );
    let offline3 = FlagBackend::new(true, true, None);
    offline3.set_offline(true);
    let (core3, runtime3) = sim_core(fs, clock, Some(offline3), Some(TEST_SERVER));
    core3.step_phase(SessionEvent::Account {
        user: Some("john.doe".into()),
    });
    core3.app_shown("f".into(), true);
    futures_lite::future::block_on(core3.clone().run_access_gate("john.doe".into()));
    runtime3.step_all();
    assert!(!matches!(
        core3.current_phase(),
        AppPhase::InviteGate { .. } | AppPhase::LoadingAccount { .. }
    ));
}

#[test]
fn upgrade_from_pre_326_without_access_json_admits_offline_when_semester_exists_and_revokes_online()
{
    let fs = Arc::new(InMemoryFs::new());
    let clock = Arc::new(ManualClock::at(1_700_000_000_000));
    seed_account(&fs, "john.doe", "22BCE0001");
    // Pre-3.2.6 install: has `semester.json` (already using the app), no `access.json`.
    fs.write_raw(
        std::path::PathBuf::from("data").join(crate::SELECTED),
        br#""AP2024255""#,
    );

    let offline = FlagBackend::new(true, true, None);
    offline.set_offline(true);
    let (core, runtime) = sim_core(fs.clone(), clock.clone(), Some(offline), Some(TEST_SERVER));
    core.step_phase(SessionEvent::Account {
        user: Some("john.doe".into()),
    });
    core.app_shown("f".into(), true);
    futures_lite::future::block_on(core.clone().run_access_gate("john.doe".into()));
    runtime.step_all();
    assert!(!matches!(
        core.current_phase(),
        AppPhase::InviteGate { .. } | AppPhase::LoadingAccount { .. }
    ));

    // Once online and explicitly denied by server, `access.json` is written and future offline
    // launches stay gated even though `semester.json` still exists.
    let revoker = FlagBackend::new(true, true, Some("https://discord.gg/live"));
    let (core2, runtime2) = sim_core(fs.clone(), clock.clone(), Some(revoker), Some(TEST_SERVER));
    core2.step_phase(SessionEvent::Account {
        user: Some("john.doe".into()),
    });
    core2.app_shown("f".into(), true);
    futures_lite::future::block_on(core2.clone().run_access_gate("john.doe".into()));
    runtime2.step_all();
    assert!(matches!(
        core2.current_phase(),
        AppPhase::InviteGate {
            status: InviteStatus::NotInvited { .. },
            ..
        }
    ));

    let offline2 = FlagBackend::new(true, true, None);
    offline2.set_offline(true);
    let (core3, runtime3) = sim_core(fs, clock, Some(offline2), Some(TEST_SERVER));
    core3.step_phase(SessionEvent::Account {
        user: Some("john.doe".into()),
    });
    core3.app_shown("f".into(), true);
    futures_lite::future::block_on(core3.clone().run_access_gate("john.doe".into()));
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
fn cached_username_verdict_survives_offline_after_regno_resolves_and_does_not_bypass_regno_denial()
{
    let fs = Arc::new(InMemoryFs::new());
    let clock = Arc::new(ManualClock::at(1_700_000_000_000));
    seed_account(&fs, "john.doe", "22BCE0001");
    // Verdict cached earlier under the VTOP username before regno was resolved.
    seed_access(
        &fs,
        json!({
            "flags_server": TEST_SERVER,
            "feature_flags": { "server_features": true },
            "allowed_regno": "JOHN.DOE",
            "global_allowed": true,
            "allowed": true
        }),
    );

    let offline = FlagBackend::new(true, true, None);
    offline.set_offline(true);
    let (core, runtime) = sim_core(fs.clone(), clock.clone(), Some(offline), Some(TEST_SERVER));
    core.step_phase(SessionEvent::Account {
        user: Some("john.doe".into()),
    });
    core.app_shown("f".into(), true);
    futures_lite::future::block_on(core.clone().run_access_gate("john.doe".into()));
    runtime.step_all();
    assert!(!matches!(
        core.current_phase(),
        AppPhase::InviteGate { .. } | AppPhase::LoadingAccount { .. }
    ));

    // Once real regno is explicitly denied, it stays denied offline.
    seed_access(
        &fs,
        json!({
            "flags_server": TEST_SERVER,
            "allowed_regno": "22BCE0001",
            "global_allowed": false,
            "allowed": false
        }),
    );
    let offline2 = FlagBackend::new(true, true, None);
    offline2.set_offline(true);
    let (core2, runtime2) = sim_core(fs, clock, Some(offline2), Some(TEST_SERVER));
    core2.step_phase(SessionEvent::Account {
        user: Some("john.doe".into()),
    });
    core2.app_shown("f".into(), true);
    futures_lite::future::block_on(core2.clone().run_access_gate("john.doe".into()));
    runtime2.step_all();
    assert!(matches!(
        core2.current_phase(),
        AppPhase::InviteGate {
            status: InviteStatus::Failed { .. },
            ..
        }
    ));
}

#[test]
fn sign_out_clears_legacy_invite_exempt_so_another_student_cannot_inherit_it() {
    let fs = Arc::new(InMemoryFs::new());
    let clock = Arc::new(ManualClock::at(1_700_000_000_000));
    seed_account(&fs, "alice", "22BCE0001");
    seed_access(
        &fs,
        json!({
            "invite_exempt": true,
            "discord_url": "https://discord.gg/early",
            "discord_url_synced": true
        }),
    );
    let offline = FlagBackend::new(true, true, None);
    offline.set_offline(true);
    let (core, _runtime) = sim_core(fs.clone(), clock.clone(), Some(offline), Some(TEST_SERVER));

    // Sign-out calls `access::forget`, clearing `invite_exempt` while preserving `discord_url`.
    super::forget(&core);
    let stored = core.read_access();
    assert!(!stored.invite_exempt);
    assert_eq!(
        stored.discord_url.as_deref(),
        Some("https://discord.gg/early")
    );

    // Different uninvited student signing in offline must now fail closed.
    seed_account(&fs, "bob", "22BCE9999");
    let offline2 = FlagBackend::new(true, true, None);
    offline2.set_offline(true);
    let (core2, runtime2) = sim_core(fs, clock, Some(offline2), Some(TEST_SERVER));
    core2.step_phase(SessionEvent::Account {
        user: Some("bob".into()),
    });
    core2.app_shown("f".into(), true);
    futures_lite::future::block_on(core2.clone().run_access_gate("bob".into()));
    runtime2.step_all();
    assert!(matches!(
        core2.current_phase(),
        AppPhase::InviteGate {
            status: InviteStatus::Failed { .. },
            ..
        }
    ));
}

#[test]
fn explicit_revocation_with_null_flags_still_gates_cached_student() {
    let fs = Arc::new(InMemoryFs::new());
    let clock = Arc::new(ManualClock::at(1_700_000_000_000));
    seed_account(&fs, "john.doe", "22BCE0001");
    seed_access(
        &fs,
        json!({
            "flags_server": TEST_SERVER,
            "feature_flags": { "server_features": true },
            "allowed_regno": "22BCE0001",
            "global_allowed": true,
            "allowed": true
        }),
    );
    fs.write_raw(
        std::path::PathBuf::from("data").join(crate::remote::edge::SERVER_FILE),
        format!("{TEST_SERVER}\n").as_bytes(),
    );
    let runtime = Arc::new(Runtime::simulated(clock));
    let shared = Shared::for_sim(fs.clone(), runtime.clone());
    shared
        .backend
        .lock()
        .unwrap()
        .set_backend_for_sim(FailingAccessBackend::new(Ok(json!({
            "inviteOnly": true,
            "allowed": false,
            "flags": null
        }))));
    let core =
        Core::open_with_fs_and_runtime("data", "cache", fs, runtime.clone(), shared).unwrap();
    core.step_phase(SessionEvent::Account {
        user: Some("john.doe".into()),
    });
    core.app_shown("f".into(), true);
    futures_lite::future::block_on(core.clone().run_access_gate("john.doe".into()));
    runtime.step_all();
    assert!(matches!(
        core.current_phase(),
        AppPhase::InviteGate {
            status: InviteStatus::NotInvited { .. },
            ..
        }
    ));
    assert_eq!(core.read_access().global_allowed, Some(false));
}

#[test]
fn rerun_access_gate_never_leaves_loading_account_stuck_when_already_admitted() {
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
    assert!(!matches!(
        core.current_phase(),
        AppPhase::LoadingAccount { .. } | AppPhase::InviteGate { .. }
    ));

    // Simulate a sign-out -> re-sign-in phase transition where `state.admitted` is still true
    // for the same student: `run_access_gate` must still advance past `LoadingAccount`.
    core.step_phase(SessionEvent::Account { user: None });
    core.step_phase(SessionEvent::Account {
        user: Some("john.doe".into()),
    });
    assert!(matches!(
        core.current_phase(),
        AppPhase::LoadingAccount { .. }
    ));
    futures_lite::future::block_on(core.clone().run_access_gate("john.doe".into()));
    runtime.step_all();
    assert!(!matches!(
        core.current_phase(),
        AppPhase::LoadingAccount { .. } | AppPhase::InviteGate { .. }
    ));
}
