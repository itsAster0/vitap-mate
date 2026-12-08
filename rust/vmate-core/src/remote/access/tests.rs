use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use futures::future::BoxFuture;
use serde_json::{Value, json};

use super::*;
use crate::Shared;
use crate::remote::backend::{Backend, Kind, OnUpdate};
use crate::runtime::{ManualClock, Runtime};
use crate::store::fs::InMemoryFs;
use convex_client::{CallError, Served};
use vmate_domain::foundations::session_phase::{AppPhase, InviteFailureKind, InviteStatus};

struct ReactiveBackend {
    state: Mutex<ReactiveState>,
}

struct ReactiveState {
    offline: bool,
    invite_only: bool,
    allowed: bool,
    message: Option<String>,
    discord_url: Option<String>,
    /// When true, omits `discordUrl` from `access:check` JSON to exercise backward compatibility.
    omit_discord_url: bool,
    calls: Vec<(String, Value)>,
    next_id: u64,
    watches: HashMap<u64, Watched>,
    auth: Option<String>,
    /// What `auth:token` fails with; None: it issues a token.
    token_error: Option<CallError>,
    /// `access:check` with a regno (true) or without (false) answers a shape the app can't read.
    unreadable: Option<bool>,
}

struct Watched {
    path: String,
    args: Value,
    on_update: OnUpdate,
    /// Like the Convex client, a watch hears an answer only when it changed.
    last: Option<Value>,
}

impl ReactiveBackend {
    fn new(invite_only: bool, allowed: bool, message: Option<&str>) -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(ReactiveState {
                offline: false,
                invite_only,
                allowed,
                message: message.map(str::to_owned),
                discord_url: None,
                omit_discord_url: false,
                calls: Vec::new(),
                next_id: 1,
                watches: HashMap::new(),
                auth: None,
                token_error: None,
                unreadable: None,
            }),
        })
    }

    fn access_reply(state: &ReactiveState, args: &Value) -> Value {
        let mut reply = if !state.invite_only {
            json!({ "inviteOnly": false, "allowed": true, "message": null })
        } else {
            let has_regno = args.get("regno").and_then(Value::as_str).is_some();
            if has_regno && state.allowed {
                json!({ "inviteOnly": true, "allowed": true, "message": null })
            } else {
                json!({ "inviteOnly": true, "allowed": false, "message": state.message })
            }
        };
        if !state.omit_discord_url
            && let Some(obj) = reply.as_object_mut()
        {
            obj.insert("discordUrl".into(), json!(state.discord_url));
        }
        reply
    }

    fn set_offline(&self, offline: bool) {
        self.state.lock().unwrap().offline = offline;
    }

    fn push_access(&self, invite_only: bool, allowed: bool, message: Option<&str>) {
        self.push_access_with_discord(invite_only, allowed, message, None);
    }

    fn push_access_with_discord(
        &self,
        invite_only: bool,
        allowed: bool,
        message: Option<&str>,
        discord_url: Option<&str>,
    ) {
        let taken: Vec<(u64, Watched)> = {
            let mut state = self.state.lock().unwrap();
            state.invite_only = invite_only;
            state.allowed = allowed;
            state.message = message.map(str::to_owned);
            state.discord_url = discord_url.map(str::to_owned);
            state.watches.drain().collect()
        };
        for (id, mut watched) in taken {
            if watched.path == "access:check" {
                let reply = {
                    let state = self.state.lock().unwrap();
                    (!state.offline).then(|| Self::access_reply(&state, &watched.args))
                };
                match reply {
                    None => (watched.on_update)(Err(CallError::Closed)),
                    Some(reply) if watched.last.as_ref() != Some(&reply) => {
                        watched.last = Some(reply.clone());
                        (watched.on_update)(Ok(reply));
                    }
                    Some(_) => {}
                }
            }
            self.state.lock().unwrap().watches.insert(id, watched);
        }
    }

    fn watch_count(&self) -> usize {
        self.state.lock().unwrap().watches.len()
    }

    fn token_calls(&self) -> usize {
        self.calls()
            .iter()
            .filter(|(p, _)| p == "auth:token")
            .count()
    }

    fn fail_tokens(&self, error: Option<CallError>) {
        self.state.lock().unwrap().token_error = error;
    }

    fn calls(&self) -> Vec<(String, Value)> {
        self.state.lock().unwrap().calls.clone()
    }
}

impl Backend for ReactiveBackend {
    fn run<'a>(
        &'a self,
        _kind: Kind,
        path: &'a str,
        args: Value,
    ) -> BoxFuture<'a, (Result<Value, CallError>, Served)> {
        let mut state = self.state.lock().unwrap();
        state.calls.push((path.to_owned(), args.clone()));
        let reply = if state.offline {
            Err(CallError::Closed)
        } else if path == "access:check" {
            if state.unreadable == Some(args.get("regno").is_some()) {
                Ok(json!({ "unexpected": true }))
            } else {
                Ok(Self::access_reply(&state, &args))
            }
        } else if path == "auth:token" {
            if let Some(error) = &state.token_error {
                Err(error.clone())
            } else {
                Ok(json!({
                    "jwt": "jwt-verified",
                    "jwtExpiresAt": 9_999_999_999_000_i64,
                    "refreshToken": "vrt_verified",
                    "regno": "22BCE0001",
                    "account": "acct1",
                }))
            }
        } else {
            Ok(json!({}))
        };
        Box::pin(async move { (reply, Served::Server) })
    }

    fn set_auth(&self, jwt: Option<String>) {
        self.state.lock().unwrap().auth = jwt;
    }

    fn watch(&self, path: &str, args: Value, on_update: OnUpdate) -> u64 {
        let mut state = self.state.lock().unwrap();
        let id = state.next_id;
        state.next_id += 1;
        state.watches.insert(
            id,
            Watched {
                path: path.to_owned(),
                args,
                on_update,
                last: None,
            },
        );
        id
    }

    fn unwatch(&self, id: u64) {
        self.state.lock().unwrap().watches.remove(&id);
    }
}

fn sim_core(
    fs: Arc<InMemoryFs>,
    backend: Arc<ReactiveBackend>,
) -> (Arc<Core>, Arc<Runtime>, Arc<ManualClock>) {
    let clock = Arc::new(ManualClock::at(1_750_000_000_000));
    let runtime = Arc::new(Runtime::simulated(clock.clone()));
    let fs_dyn: Arc<dyn crate::store::fs::FileSystem> = fs;
    let shared = Shared::for_sim(fs_dyn.clone(), runtime.clone());
    shared.backend.lock().unwrap().set_backend_for_sim(backend);
    let core = Core::open_with_fs_and_runtime(
        PathBuf::from("/sim/data"),
        PathBuf::from("/sim/cache"),
        fs_dyn,
        runtime.clone(),
        shared,
    )
    .unwrap();
    core.app_shown("f".into(), true);
    (core, runtime, clock)
}

/// Installs a signed-in session for 22BCE0001 (just like `Core::sign_in` does after init).
fn install_student(core: &Core) -> Arc<crate::Slot> {
    let client = vtop_client::VtopClient::builder()
        .with_credentials(
            vtop_client::inputs::Username::parse("22BCE0001").unwrap(),
            vtop_client::inputs::Password::parse("pw").unwrap(),
        )
        .unwrap();
    let account = crate::Account {
        username: "22BCE0001".into(),
        password: vmate_domain::foundations::secret::SecretString::from("pw".to_owned()),
        registration_number: Some("22BCE0001".into()),
    };
    core.install(crate::Session::for_test(client, account))
}

/// A ticket proved earlier, so `verify_invited_account` goes to `auth:token` without a real VTOP
/// TLS relay.
fn preseed_proof(core: &Core) {
    core.shared.backend.lock().unwrap().set_proved_for_test(
        &core.forwarding_server(),
        "22BCE0001",
        "00112233445566778899aabbccddeeff",
        1_750_000_000_000,
    );
}

fn failure_kind(core: &Core) -> Option<InviteFailureKind> {
    match core.current_phase() {
        AppPhase::InviteGate {
            status: InviteStatus::Failed { kind, .. },
            ..
        } => Some(kind),
        _ => None,
    }
}

#[test]
fn stored_access_json_roundtrips() {
    let original = StoredAccess {
        invite_exempt: true,
        verified: Some(VerifiedAccess {
            server: "https://vmate.aster0.dev".into(),
            regno: "22BCE0001".into(),
            proved: true,
        }),
        discord_url: Some("https://discord.gg/ENKbGUjZuT".into()),
        discord_url_synced: true,
    };
    let text = serde_json::to_string(&original).unwrap();
    assert!(text.contains("\"invite_exempt\":true"));
    assert_eq!(
        serde_json::from_str::<StoredAccess>(&text).unwrap(),
        original
    );
}

#[test]
fn existing_install_migrates_to_invite_exempt_and_survives_sign_out() {
    let fs = Arc::new(InMemoryFs::new());
    // Simulate a pre-existing install that already had account.json on disk.
    fs.write_raw(
        PathBuf::from("/sim/data/account.json"),
        br#"{"username":"22BCE0001","password":"pw","registration_number":"22BCE0001"}"#,
    );
    let backend = ReactiveBackend::new(true, false, Some("Invite only"));
    let (core, runtime, _) = sim_core(fs.clone(), backend.clone());

    assert!(core.read_access().invite_exempt);

    futures_lite::future::block_on(core.clone().on_account(Some("22BCE0001".into())));
    runtime.step_all();
    assert!(matches!(
        core.current_phase(),
        AppPhase::PickingSemester { .. }
    ));
    // Never even called access:check.
    assert!(backend.calls().is_empty());

    // Sign-out preserves invite_exempt!
    forget(&core);
    assert!(core.read_access().invite_exempt);
}

#[test]
fn sideloaded_platform_flag_initializes_invite_exempt() {
    let fs = Arc::new(InMemoryFs::new());
    let backend = ReactiveBackend::new(true, false, Some("Invite only"));
    let clock = Arc::new(ManualClock::at(1_750_000_000_000));
    let runtime = Arc::new(Runtime::simulated(clock));
    let fs_dyn: Arc<dyn crate::store::fs::FileSystem> = fs;
    let mut shared = Shared::for_sim(fs_dyn.clone(), runtime.clone());
    shared.invite_exempt = true;
    shared
        .backend
        .lock()
        .unwrap()
        .set_backend_for_sim(backend.clone());
    let core = Core::open_with_fs_and_runtime(
        PathBuf::from("/sim/data"),
        PathBuf::from("/sim/cache"),
        fs_dyn,
        runtime.clone(),
        shared,
    )
    .unwrap();
    assert!(core.read_access().invite_exempt);

    futures_lite::future::block_on(core.clone().on_account(Some("22BCE0001".into())));
    runtime.step_all();
    assert!(matches!(
        core.current_phase(),
        AppPhase::PickingSemester { .. }
    ));
    assert!(backend.calls().is_empty());
}

#[test]
fn invite_only_off_admits_without_sending_regno_and_caches_for_offline() {
    let fs = Arc::new(InMemoryFs::new());
    let backend = ReactiveBackend::new(false, true, None);
    let (core, runtime, _) = sim_core(fs.clone(), backend.clone());
    assert!(!core.read_access().invite_exempt);

    futures_lite::future::block_on(core.clone().on_account(Some("22BCE0001".into())));
    runtime.step_all();

    assert!(matches!(
        core.current_phase(),
        AppPhase::PickingSemester { .. }
    ));
    // Only flag-only `{}` was sent (no regno leaked while invite_only is off).
    let access_calls: Vec<_> = backend
        .calls()
        .into_iter()
        .filter(|(p, _)| p == "access:check")
        .collect();
    assert_eq!(access_calls, vec![("access:check".into(), json!({}))]);
    assert_eq!(
        core.read_access().verified.as_ref().map(|v| v.proved),
        Some(false)
    );

    // Reopening offline with cached access still admits immediately (never locks out).
    let offline_backend = ReactiveBackend::new(true, false, None);
    offline_backend.set_offline(true);
    let (reopened, runtime2, _) = sim_core(fs, offline_backend);
    futures_lite::future::block_on(reopened.clone().on_account(Some("22BCE0001".into())));
    runtime2.step_all();
    assert!(matches!(
        reopened.current_phase(),
        AppPhase::PickingSemester { .. }
    ));
}

#[test]
fn offline_first_login_fails_closed_and_recovers_reactively() {
    let fs = Arc::new(InMemoryFs::new());
    let backend = ReactiveBackend::new(true, false, None);
    backend.set_offline(true);
    let (core, runtime, _) = sim_core(fs, backend.clone());

    futures_lite::future::block_on(core.clone().on_account(Some("22BCE0001".into())));
    runtime.step_all();

    assert!(matches!(
        core.current_phase(),
        AppPhase::InviteGate {
            status: InviteStatus::Failed {
                kind: InviteFailureKind::Offline,
                ..
            },
            ..
        }
    ));
    assert_eq!(backend.watch_count(), 1);

    // Coming back online with invite_only=false recovers reactively without tapping retry.
    backend.set_offline(false);
    backend.push_access(false, true, None);
    runtime.step_all();
    assert!(matches!(
        core.current_phase(),
        AppPhase::PickingSemester { .. }
    ));
}

#[test]
fn not_invited_blocks_then_live_invite_and_live_revocation_react() {
    let fs = Arc::new(InMemoryFs::new());
    let backend = ReactiveBackend::new(true, false, Some("Closed beta"));
    let (core, runtime, _) = sim_core(fs.clone(), backend.clone());

    install_student(&core);
    futures_lite::future::block_on(core.clone().on_account(Some("22BCE0001".into())));
    runtime.step_all();

    assert_eq!(
        core.current_phase(),
        AppPhase::InviteGate {
            user: "22BCE0001".into(),
            status: InviteStatus::NotInvited {
                regno: "22BCE0001".into(),
                message: Some("Closed beta".into()),
                discord_url: None,
            },
        }
    );
    assert_eq!(backend.watch_count(), 1);

    preseed_proof(&core);

    // Admin adds the student to `invites` -> live push triggers verification -> admits!
    backend.push_access(true, true, None);
    runtime.step_all();

    assert!(matches!(
        core.current_phase(),
        AppPhase::PickingSemester { .. }
    ));
    assert!(core.is_regno_shared("22BCE0001"));
    assert_eq!(
        core.read_access().verified.as_ref().map(|v| v.proved),
        Some(true)
    );

    // Offline transient watch error NEVER locks them out.
    backend.set_offline(true);
    backend.push_access(true, false, None);
    runtime.step_all();
    assert!(matches!(
        core.current_phase(),
        AppPhase::PickingSemester { .. }
    ));
    assert_eq!(
        core.read_access().verified.as_ref().map(|v| v.proved),
        Some(true)
    );

    // Online live revocation immediately locks them back to InviteGate and clears cache!
    backend.set_offline(false);
    backend.push_access(true, false, Some("Access removed"));
    runtime.step_all();
    assert_eq!(
        core.current_phase(),
        AppPhase::InviteGate {
            user: "22BCE0001".into(),
            status: InviteStatus::NotInvited {
                regno: "22BCE0001".into(),
                message: Some("Access removed".into()),
                discord_url: None,
            },
        }
    );
    assert!(core.read_access().verified.is_none());
}

#[test]
fn demo_account_always_bypasses_invite_gate() {
    let fs = Arc::new(InMemoryFs::new());
    let backend = ReactiveBackend::new(true, false, Some("Invite only"));
    let (core, runtime, _) = sim_core(fs, backend.clone());

    futures_lite::future::block_on(core.clone().on_account(Some(demo::USERNAME.into())));
    runtime.step_all();
    assert!(matches!(
        core.current_phase(),
        AppPhase::PickingSemester { .. }
    ));
    assert!(backend.calls().is_empty());
}

#[test]
fn sign_out_during_slow_access_check_does_not_block_follow_account() {
    struct HangingBackend;
    impl Backend for HangingBackend {
        fn run<'a>(
            &'a self,
            _kind: Kind,
            _path: &'a str,
            _args: Value,
        ) -> BoxFuture<'a, (Result<Value, CallError>, Served)> {
            Box::pin(futures::future::pending())
        }
        fn set_auth(&self, _jwt: Option<String>) {}
        fn watch(&self, _path: &str, _args: Value, _on_update: OnUpdate) -> u64 {
            1
        }
        fn unwatch(&self, _id: u64) {}
    }

    let fs = Arc::new(InMemoryFs::new());
    let clock = Arc::new(ManualClock::at(1_750_000_000_000));
    let runtime = Arc::new(Runtime::simulated(clock));
    let fs_dyn: Arc<dyn crate::store::fs::FileSystem> = fs;
    let shared = Shared::for_sim(fs_dyn.clone(), runtime.clone());
    shared
        .backend
        .lock()
        .unwrap()
        .set_backend_for_sim(Arc::new(HangingBackend));
    let core = Core::open_with_fs_and_runtime(
        PathBuf::from("/sim/data"),
        PathBuf::from("/sim/cache"),
        fs_dyn,
        runtime.clone(),
        shared,
    )
    .unwrap();
    core.clone().follow_account("follow".into());
    runtime.step_all();

    // Sign in: `follow_account` moves to Checking and returns immediately even while `access:check` hangs.
    let slot = install_student(&core);
    futures_lite::future::block_on(async {
        let session = slot.read().await;
        core.save(&slot, &session);
    });
    runtime.step_all();
    assert_eq!(
        core.current_phase(),
        AppPhase::InviteGate {
            user: "22BCE0001".into(),
            status: InviteStatus::Checking,
        }
    );

    // Tapping Sign out transitions to SignedOut immediately without waiting 15s for timeout.
    core.sign_out_here("f");
    runtime.step_all();
    assert_eq!(core.current_phase(), AppPhase::SignedOut);
}

#[test]
fn read_access_caches_in_decoded_and_detects_writes_and_disk_changes() {
    let fs = Arc::new(InMemoryFs::new());
    let backend = ReactiveBackend::new(false, true, None);
    let (core, _, _) = sim_core(fs.clone(), backend);
    let path = core.at(FILE);

    assert!(!core.read_access().invite_exempt);
    assert_eq!(core.shared.decoded.kept(&path), 1);

    // Writes go through write_plain -> write_bytes -> decoded.forget, so subsequent reads see updates.
    core.save_verified_access("https://vmate.aster0.dev/", "22bce0001", true);
    let after_save = core.read_access();
    assert_eq!(
        after_save.verified,
        Some(VerifiedAccess {
            server: "https://vmate.aster0.dev".into(),
            regno: "22BCE0001".into(),
            proved: true,
        })
    );
    assert_eq!(core.shared.decoded.kept(&path), 1);

    // Direct disk modifications invalidate the decoded cache via FileStamp.
    fs.write_raw(
        path.clone(),
        br#"{"invite_exempt":true,"verified":{"server":"https://vmate.aster0.dev","regno":"22BCE0002","proved":false}}"#,
    );
    let after_disk = core.read_access();
    assert!(after_disk.invite_exempt);
    assert_eq!(
        after_disk.verified.as_ref().map(|v| v.regno.as_str()),
        Some("22BCE0002")
    );

    // forget clears verified while keeping invite_exempt and invalidating the old cached entry.
    forget(&core);
    let after_forget = core.read_access();
    assert!(after_forget.invite_exempt);
    assert!(after_forget.verified.is_none());
}

#[test]
fn verification_failures_say_what_the_student_can_do() {
    use InviteFailureKind::{Offline, Retry, SignInAgain};
    let cases = [
        (CoreError::Offline, Offline),
        (CoreError::InvalidCredentials, SignInAgain),
        (CoreError::NotSignedIn, SignInAgain),
        (CoreError::PasswordLocked, Retry),
        (
            CoreError::VtopUnavailable {
                reason: "502".into(),
            },
            Retry,
        ),
        (
            CoreError::Other {
                reason: "Busy.".into(),
            },
            Retry,
        ),
    ];
    for (error, expected) in cases {
        let (kind, message) = verification_failure(&error, "f");
        assert_eq!(kind, expected, "{error:?}");
        assert!(!message.contains("Settings"), "{message}");
    }
    assert_eq!(
        verification_failure(&CoreError::InvalidCredentials, "f").1,
        "VTOP didn't accept your saved password."
    );
}

#[test]
fn unreadable_access_answer_fails_with_retry_and_recovers_live() {
    for with_regno in [false, true] {
        let backend = ReactiveBackend::new(true, false, None);
        backend.state.lock().unwrap().unreadable = Some(with_regno);
        let (core, runtime, _) = sim_core(Arc::new(InMemoryFs::new()), backend.clone());
        futures_lite::future::block_on(core.clone().on_account(Some("22BCE0001".into())));
        runtime.step_all();
        assert_eq!(failure_kind(&core), Some(InviteFailureKind::Retry));
        assert_eq!(backend.watch_count(), 1);

        backend.push_access(false, true, None);
        runtime.step_all();
        assert!(matches!(
            core.current_phase(),
            AppPhase::PickingSemester { .. }
        ));
    }
}

#[test]
fn offline_verification_retries_once_when_the_server_answers_again() {
    let backend = ReactiveBackend::new(true, true, None);
    backend.fail_tokens(Some(CallError::Closed));
    let (core, runtime, _) = sim_core(Arc::new(InMemoryFs::new()), backend.clone());
    install_student(&core);
    preseed_proof(&core);
    futures_lite::future::block_on(core.clone().on_account(Some("22BCE0001".into())));
    runtime.step_all();
    assert_eq!(failure_kind(&core), Some(InviteFailureKind::Offline));
    assert_eq!((backend.token_calls(), backend.watch_count()), (1, 1));

    // The server answers: one more try, and no loop while it keeps failing.
    for _ in 0..3 {
        backend.push_access(true, true, None);
        runtime.step_all();
        assert_eq!(failure_kind(&core), Some(InviteFailureKind::Offline));
        assert_eq!((backend.token_calls(), backend.watch_count()), (2, 1));
    }

    // Try again gives the next offline failure its own retry, which gets through.
    futures_lite::future::block_on(core.clone().run_access_gate("22BCE0001".into()));
    runtime.step_all();
    assert_eq!(failure_kind(&core), Some(InviteFailureKind::Offline));
    backend.fail_tokens(None);
    backend.push_access(true, true, None);
    runtime.step_all();
    assert!(matches!(
        core.current_phase(),
        AppPhase::PickingSemester { .. }
    ));
    assert_eq!(backend.token_calls(), 4);
}

#[test]
fn refusal_during_verification_leaves_the_message_to_the_gate() {
    let backend = ReactiveBackend::new(true, true, None);
    backend.fail_tokens(Some(CallError::Convex {
        message: "not_invited".into(),
        data: json!({ "code": "not_invited", "error": "Not on invite list." }),
    }));
    let (core, runtime, _) = sim_core(Arc::new(InMemoryFs::new()), backend);
    install_student(&core);
    preseed_proof(&core);
    futures_lite::future::block_on(core.clone().on_account(Some("22BCE0001".into())));
    runtime.step_all();
    assert_eq!(
        core.current_phase(),
        AppPhase::InviteGate {
            user: "22BCE0001".into(),
            status: InviteStatus::NotInvited {
                regno: "22BCE0001".into(),
                message: None,
                discord_url: None,
            },
        }
    );
}

#[test]
fn discord_url_defaults_when_omitted_and_updates_live() {
    let fs = Arc::new(InMemoryFs::new());
    let backend = ReactiveBackend::new(true, false, Some("Closed beta"));
    backend.state.lock().unwrap().omit_discord_url = true;
    let (core, runtime, _) = sim_core(fs, backend.clone());

    install_student(&core);
    futures_lite::future::block_on(core.clone().on_account(Some("22BCE0001".into())));
    runtime.step_all();

    // Omitted `discordUrl` in older server payloads defaults cleanly to None.
    assert_eq!(
        core.current_phase(),
        AppPhase::InviteGate {
            user: "22BCE0001".into(),
            status: InviteStatus::NotInvited {
                regno: "22BCE0001".into(),
                message: Some("Closed beta".into()),
                discord_url: None,
            },
        }
    );

    // Live server push with a Discord invite URL flows straight into NotInvited.
    backend.state.lock().unwrap().omit_discord_url = false;
    backend.push_access_with_discord(
        true,
        false,
        Some("Closed beta"),
        Some("https://discord.gg/first"),
    );
    runtime.step_all();
    assert_eq!(
        core.current_phase(),
        AppPhase::InviteGate {
            user: "22BCE0001".into(),
            status: InviteStatus::NotInvited {
                regno: "22BCE0001".into(),
                message: Some("Closed beta".into()),
                discord_url: Some("https://discord.gg/first".into()),
            },
        }
    );

    // Updating the URL on the server updates the live gate state immediately.
    backend.push_access_with_discord(
        true,
        false,
        Some("Closed beta"),
        Some("https://discord.gg/second"),
    );
    runtime.step_all();
    assert_eq!(
        core.current_phase(),
        AppPhase::InviteGate {
            user: "22BCE0001".into(),
            status: InviteStatus::NotInvited {
                regno: "22BCE0001".into(),
                message: Some("Closed beta".into()),
                discord_url: Some("https://discord.gg/second".into()),
            },
        }
    );

    // Clearing discordUrl back to null clears it on the gate.
    backend.push_access_with_discord(true, false, Some("Closed beta"), None);
    runtime.step_all();
    assert_eq!(
        core.current_phase(),
        AppPhase::InviteGate {
            user: "22BCE0001".into(),
            status: InviteStatus::NotInvited {
                regno: "22BCE0001".into(),
                message: Some("Closed beta".into()),
                discord_url: None,
            },
        }
    );
    assert_eq!(core.shared.events.shell.view().discord_url, None);
}

#[test]
fn discord_url_caches_in_access_json_and_survives_restart_and_sign_out() {
    let fs = Arc::new(InMemoryFs::new());
    let backend = ReactiveBackend::new(false, true, None);
    backend.state.lock().unwrap().discord_url = Some("https://discord.gg/ENKbGUjZuT".into());
    let (core, runtime, _) = sim_core(fs.clone(), backend.clone());

    install_student(&core);
    futures_lite::future::block_on(core.clone().on_account(Some("22BCE0001".into())));
    runtime.step_all();

    // Cached to access.json and exposed on ShellView even when invite_only is off.
    assert_eq!(
        core.read_access().discord_url.as_deref(),
        Some("https://discord.gg/ENKbGUjZuT")
    );
    assert_eq!(
        core.shared.events.shell.view().discord_url.as_deref(),
        Some("https://discord.gg/ENKbGUjZuT")
    );

    // Live update while invite_only is off updates both cache and ShellView.
    backend.push_access_with_discord(false, true, None, Some("https://discord.gg/rotated"));
    runtime.step_all();
    assert_eq!(
        core.shared.events.shell.view().discord_url.as_deref(),
        Some("https://discord.gg/rotated")
    );

    // Sign-out preserves the cached Discord link.
    forget(&core);
    assert_eq!(
        core.read_access().discord_url.as_deref(),
        Some("https://discord.gg/rotated")
    );

    // Fresh cold restart loads the cached link into ShellView immediately before any network call.
    let offline_backend = ReactiveBackend::new(false, true, None);
    offline_backend.set_offline(true);
    let (restarted, _, _) = sim_core(fs.clone(), offline_backend);
    assert_eq!(
        restarted.shared.events.shell.view().discord_url.as_deref(),
        Some("https://discord.gg/rotated")
    );

    // Clearing the link on Convex sets discord_url to None and keeps it None across cold restarts
    // (does not fall back to DEFAULT_DISCORD_INVITE_URL once synced).
    backend.push_access_with_discord(false, true, None, None);
    runtime.step_all();
    assert_eq!(core.shared.events.shell.view().discord_url, None);
    let offline_after_clear = ReactiveBackend::new(false, true, None);
    offline_after_clear.set_offline(true);
    let (restarted_cleared, _, _) = sim_core(fs, offline_after_clear);
    assert_eq!(
        restarted_cleared.shared.events.shell.view().discord_url,
        None
    );
}

#[test]
fn fresh_install_uses_default_discord_url_until_server_answers() {
    let fs = Arc::new(InMemoryFs::new());
    let backend = ReactiveBackend::new(false, true, None);
    backend.set_offline(true);
    let (core, _, _) = sim_core(fs, backend);
    assert_eq!(
        core.shared.events.shell.view().discord_url.as_deref(),
        Some(DEFAULT_DISCORD_INVITE_URL)
    );
}

#[test]
fn exempt_and_demo_installs_receive_live_discord_url_without_gating() {
    let fs = Arc::new(InMemoryFs::new());
    fs.write_raw(
        PathBuf::from("/sim/data/account.json"),
        br#"{"username":"22BCE0001","password":"pw","registration_number":"22BCE0001"}"#,
    );
    let backend = ReactiveBackend::new(true, false, Some("Invite only"));
    let (core, runtime, _) = sim_core(fs, backend.clone());
    assert!(core.read_access().invite_exempt);

    futures_lite::future::block_on(core.clone().on_account(Some("22BCE0001".into())));
    runtime.step_all();

    let access_watches = || -> Vec<Value> {
        backend
            .state
            .lock()
            .unwrap()
            .watches
            .values()
            .filter(|w| w.path == "access:check")
            .map(|w| w.args.clone())
            .collect()
    };

    // Still admitted immediately with zero blocking public_calls, and subscribed flag-only `{}`.
    assert!(matches!(
        core.current_phase(),
        AppPhase::PickingSemester { .. }
    ));
    assert!(backend.calls().is_empty());
    assert_eq!(access_watches(), vec![json!({})]);
    assert_eq!(
        core.shared.events.shell.view().discord_url.as_deref(),
        Some(DEFAULT_DISCORD_INVITE_URL)
    );

    // Server pushes, rotates, and clears the link: exempt install receives all updates without gating.
    backend.push_access_with_discord(
        true,
        false,
        Some("Invite only"),
        Some("https://discord.gg/live-exempt"),
    );
    runtime.step_all();
    assert_eq!(
        core.shared.events.shell.view().discord_url.as_deref(),
        Some("https://discord.gg/live-exempt")
    );
    backend.push_access_with_discord(
        true,
        false,
        Some("Invite only"),
        Some("https://discord.gg/v2"),
    );
    runtime.step_all();
    assert_eq!(
        core.shared.events.shell.view().discord_url.as_deref(),
        Some("https://discord.gg/v2")
    );
    backend.push_access_with_discord(true, false, Some("Invite only"), None);
    runtime.step_all();
    assert_eq!(core.shared.events.shell.view().discord_url, None);
    assert!(matches!(
        core.current_phase(),
        AppPhase::PickingSemester { .. }
    ));
    // Never upgraded the flag-only watch to include regno.
    assert_eq!(access_watches(), vec![json!({})]);
}

#[test]
fn stale_generation_access_answer_does_not_overwrite_discord_url() {
    let fs = Arc::new(InMemoryFs::new());
    let backend = ReactiveBackend::new(false, true, None);
    backend.state.lock().unwrap().discord_url = Some("https://discord.gg/current".into());
    let (core, runtime, _) = sim_core(fs, backend);

    install_student(&core);
    futures_lite::future::block_on(core.clone().on_account(Some("22BCE0001".into())));
    runtime.step_all();
    assert_eq!(
        core.shared.events.shell.view().discord_url.as_deref(),
        Some("https://discord.gg/current")
    );

    // Feed an answer carrying an older generation: must be completely ignored.
    core.handle_access_answer(
        0,
        "22BCE0001".into(),
        AccessAnswer {
            invite_only: false,
            allowed: true,
            message: None,
            discord_url: Some("https://discord.gg/stale".into()),
        },
    );
    assert_eq!(
        core.shared.events.shell.view().discord_url.as_deref(),
        Some("https://discord.gg/current")
    );
}
