//! Invite-only access gate, local exemption/cache (`access.json`), live Convex subscription on
//! `access:check`, and mandatory Burn-After-Proving account verification.
//!
//! Offline invariants:
//! - Never mistakenly lock out an already-admitted user when there is no internet: cached verified
//!   access (`access.json`) lets returning users open straight into the app while the live watch
//!   reconnects in the background; transient errors / disconnects never clear cached access.
//! - Never mistakenly grant access to a fresh/unverified install without internet: first login
//!   fails closed on `InviteStatus::Failed` until Convex answers (and Burn-After-Proving succeeds
//!   when `invite_only` is enabled).
//! - Pre-existing installs migrated on first boot of this version (or builds explicitly marked
//!   `invite_exempt: true`) bypass the gate completely across restarts and sign-outs until app
//!   data is cleared or the app is uninstalled.

use std::sync::{Arc, PoisonError, Weak};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tracing::{info, warn};

use crate::device::EdgeError;
use crate::obs::mint_flow_id;
use crate::remote::backend::{Backend, Kind, auth, identity::PROOF_BUDGET};
use crate::{Core, demo, traced};
use vmate_domain::foundations::session_phase::{
    AppPhase, InviteFailureKind, InviteStatus, SessionEvent,
};
use vmate_domain::policy::problem::{CoreError, Problem, ProblemKind};
use vmate_domain::policy::queue::{RunKey, RunSource};

pub(crate) const FILE: &str = "access.json";

/// Fallback Discord invite URL used only until Convex `access:check` has answered at least once.
/// Once Convex answers, `discordUrl: null` means the admin explicitly cleared the link.
pub(crate) const DEFAULT_DISCORD_INVITE_URL: &str = "https://discord.gg/ENKbGUjZuT";

/// On-disk JSON shape of `access.json`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct StoredAccess {
    /// True for installs migrated from before invite-only existed (or sideloaded builds marked
    /// exempt). Preserved across sign-out; cleared only by Clear Data or uninstall.
    #[serde(default)]
    invite_exempt: bool,
    /// Last confirmed access for the currently signed-in student on this server. Cleared on
    /// sign-out, account switch, or explicit server revocation (`allowed: false`); never cleared
    /// by offline / transient network errors.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    verified: Option<VerifiedAccess>,
    /// Last live Discord invite URL pushed by Convex `access:check`. Preserved across sign-out
    /// and restarts so both the invite gate and About screen work offline.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    discord_url: Option<String>,
    /// True once Convex `access:check` has answered at least once (distinguishes "never synced"
    /// from an admin explicitly clearing the link to `None`).
    #[serde(default)]
    discord_url_synced: bool,
}

impl StoredAccess {
    fn effective_discord_url(&self) -> Option<String> {
        if let Some(url) = &self.discord_url {
            Some(url.clone())
        } else if !self.discord_url_synced {
            Some(DEFAULT_DISCORD_INVITE_URL.to_owned())
        } else {
            None
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct VerifiedAccess {
    server: String,
    regno: String,
    /// True when the student passed Burn-After-Proving; false when admitted while `invite_only`
    /// was off.
    proved: bool,
}

/// Wire response of Convex `access:check`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AccessAnswer {
    pub(crate) invite_only: bool,
    pub(crate) allowed: bool,
    #[serde(default)]
    pub(crate) message: Option<String>,
    #[serde(default)]
    pub(crate) discord_url: Option<String>,
}

struct ActiveWatch {
    backend: Arc<dyn Backend>,
    id: u64,
    /// `None` = watching `{}` (flag-only); `Some(regno)` = watching `{ "regno": regno }`.
    regno: Option<String>,
}

/// Subsystem state on [`Shared::access`] (Level 5 — never nested with `Shared::backend` or
/// `Core::phase`, and never held across `.await` or callbacks).
#[derive(Default)]
pub(crate) struct State {
    /// Monotonic generation bumped on every student change, sign-out, retry, or server change.
    generation: u64,
    /// Signed-in username this generation is tracking (None when signed out or exempt).
    student: Option<String>,
    /// Upper-cased registration number being watched/verified.
    regno: Option<String>,
    /// Whether the desired live subscription includes `regno` (`true`) or checks flag-only (`false`).
    watch_with_regno: bool,
    /// Whether we want the live watch subscribed while `app_shown` is true.
    want_watch: bool,
    /// True for exempt/demo accounts: live watch only syncs `discord_url` and never gates.
    discord_only: bool,
    /// Active subscription on `access:check`, if currently subscribed.
    watch: Option<ActiveWatch>,
    /// True while a Burn-After-Proving task is running for `generation`.
    verifying: bool,
    /// True once the student has been admitted past `LoadingAccount` / `InviteGate` for this
    /// `generation`.
    admitted: bool,
    /// This `generation` already had its one automatic retry after an offline verification.
    offline_retried: bool,
}

impl State {
    fn take_watch(&mut self) -> Option<ActiveWatch> {
        self.watch.take()
    }
}

fn unwatch(active: Option<ActiveWatch>) {
    if let Some(active) = active {
        active.backend.unwatch(active.id);
    }
}

/// What the gate shows for a verification that ended in `error`. The gate can't open Settings, so
/// a rejected password doesn't point there.
fn verification_failure(error: &CoreError, flow: &str) -> (InviteFailureKind, String) {
    let problem = Problem::of(error, flow, true);
    let kind = match problem.kind {
        ProblemKind::Offline => InviteFailureKind::Offline,
        ProblemKind::SignInNeeded => InviteFailureKind::SignInAgain,
        _ => InviteFailureKind::Retry,
    };
    let message = match error {
        CoreError::InvalidCredentials => "VTOP didn't accept your saved password.".into(),
        _ => problem.message,
    };
    (kind, message)
}

/// One-time migration on `Core::open`: if `access.json` does not exist yet, sideloaded builds
/// (`shared.invite_exempt`) and installs that already hold `account.json` or `device.json` are
/// marked `invite_exempt: true` so existing and sideloaded users keep using the app without an
/// invite gate. Brand-new Play Store installs write `invite_exempt: false` immediately so a later
/// sign-in isn't mistaken for an old install.
pub(crate) fn init(core: &Core) {
    let initial_discord_url = {
        let _guard = core
            .shared
            .locks
            .access
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if core.shared.fs.exists(&core.at(FILE)) {
            core.read_access_cached()
                .map(|stored| stored.effective_discord_url())
                .unwrap_or_else(|| Some(DEFAULT_DISCORD_INVITE_URL.to_owned()))
        } else {
            let invite_exempt = core.shared.invite_exempt
                || core.shared.fs.exists(&core.at(crate::ACCOUNT))
                || core.shared.fs.exists(&core.at(crate::device::FILE));
            let stored = StoredAccess {
                invite_exempt,
                verified: None,
                discord_url: None,
                discord_url_synced: false,
            };
            info!(invite_exempt, "access state initialized");
            core.write_plain(FILE, &stored);
            stored.effective_discord_url()
        }
    };
    core.shared
        .events
        .shell
        .set_discord_url(initial_discord_url);
}

/// Clears cached per-student access on sign-out or student switch while preserving
/// `invite_exempt` (keeping the file so a fresh install is never mistaken for an old one).
pub(crate) fn forget(core: &Core) {
    let _guard = core
        .shared
        .locks
        .access
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    if let Some(cached) = core.read_access_cached()
        && cached.verified.is_some()
    {
        let mut stored = Arc::unwrap_or_clone(cached);
        stored.verified = None;
        core.write_plain(FILE, &stored);
    }
}

impl Core {
    /// Reads `access.json` through [`crate::store::decoded::Decoded`] (Level 6 leaf lock; safe
    /// under Level 3 `locks.access`) so repeated gate/watch checks hit the stamp-validated cache
    /// instead of re-reading and re-parsing from disk.
    fn read_access_cached(&self) -> Option<Arc<StoredAccess>> {
        self.shared
            .decoded
            .read_arc(&*self.shared.fs, &self.at(FILE), |bytes| {
                serde_json::from_slice::<StoredAccess>(bytes)
                    .inspect_err(|error| warn!(file = FILE, %error, "unreadable"))
                    .ok()
            })
    }

    fn read_access(&self) -> StoredAccess {
        let _guard = self
            .shared
            .locks
            .access
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        self.read_access_cached()
            .map(Arc::unwrap_or_clone)
            .unwrap_or_default()
    }

    fn save_verified_access(&self, server: &str, regno: &str, proved: bool) {
        let server = auth::normalize_server(server);
        let regno = regno.to_ascii_uppercase();
        let _guard = self
            .shared
            .locks
            .access
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let cached = self.read_access_cached();
        let next = Some(VerifiedAccess {
            server,
            regno,
            proved,
        });
        if cached
            .as_ref()
            .is_some_and(|stored| stored.verified == next)
        {
            return;
        }
        let mut stored = cached.map(Arc::unwrap_or_clone).unwrap_or_default();
        stored.verified = next;
        self.write_plain(FILE, &stored);
    }

    fn clear_verified_access(&self) {
        forget(self);
    }

    fn save_discord_url(&self, url: Option<String>) -> Option<String> {
        let next = url.and_then(|raw| {
            let trimmed = raw.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_owned())
        });
        {
            let _guard = self
                .shared
                .locks
                .access
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            let cached = self.read_access_cached();
            if cached
                .as_ref()
                .is_none_or(|stored| stored.discord_url != next || !stored.discord_url_synced)
            {
                let mut stored = cached.map(Arc::unwrap_or_clone).unwrap_or_default();
                stored.discord_url = next.clone();
                stored.discord_url_synced = true;
                self.write_plain(FILE, &stored);
            }
        }
        self.shared.events.shell.set_discord_url(next.clone());
        next
    }

    /// Stops any live `access:check` subscription and invalidates in-flight access work.
    pub(crate) fn stop_access_watch(&self) {
        let old = {
            let mut state = self
                .shared
                .access
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            state.generation = state.generation.saturating_add(1);
            state.student = None;
            state.regno = None;
            state.want_watch = false;
            state.watch_with_regno = false;
            state.discord_only = false;
            state.verifying = false;
            state.admitted = false;
            state.take_watch()
        };
        unwatch(old);
    }

    /// Pauses the live `access:check` watch when the app leaves the screen and resumes it on
    /// foreground.
    pub(crate) fn on_access_app_shown(&self, on_screen: bool) {
        if !on_screen {
            let old = self
                .shared
                .access
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .take_watch();
            unwatch(old);
            return;
        }
        let target = {
            let state = self
                .shared
                .access
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            (state.want_watch && state.watch.is_none()).then(|| {
                (
                    state.generation,
                    if state.watch_with_regno {
                        state.regno.clone()
                    } else {
                        None
                    },
                )
            })
        };
        if let Some((generation, regno)) = target
            && let Some(core) = self.me.get().and_then(Weak::upgrade)
        {
            core.subscribe_access_watch(generation, regno);
        }
    }

    /// Developer changed the server URL: drops the old `access:check` subscription and re-runs
    /// the gate against the new server if a non-exempt student is signed in.
    pub(crate) fn on_access_server_changed(&self) {
        let student = {
            let mut state = self
                .shared
                .access
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            let old = state.take_watch();
            let student = state.student.clone();
            state.generation = state.generation.saturating_add(1);
            state.want_watch = false;
            state.verifying = false;
            drop(state);
            unwatch(old);
            student
        };
        if let Some(student) = student
            && let Some(core) = self.me.get().and_then(Weak::upgrade)
        {
            let flow = mint_flow_id("access.server_changed");
            let task_core = core.clone();
            core.schedule
                .runtime
                .spawn(&flow.clone(), async move {
                    task_core.run_access_gate(student).await;
                })
                .detach();
        }
    }

    /// Entry point from [`Core::on_account`] once a student is signed in: checks exemption,
    /// cached access, Convex `access:check`, live subscription, and Burn-After-Proving.
    pub(crate) async fn run_access_gate(self: Arc<Self>, student: String) {
        // Isolated host tests without a Convex backend skip the gate completely.
        if !self.has_convex_backend() {
            self.stop_access_watch();
            self.admit_account(true);
            return;
        }
        let stored = self.read_access();
        // Demo and exempt (migrated / sideloaded) installs always bypass the gate, but keep a
        // lightweight flag-only `{}` live watch so live `discordUrl` updates still reach About.
        if student.eq_ignore_ascii_case(demo::USERNAME) || stored.invite_exempt {
            if stored.invite_exempt {
                info!("access gate bypassed: invite_exempt");
            }
            let generation = {
                let mut state = self
                    .shared
                    .access
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner);
                let old = state.take_watch();
                state.generation = state.generation.saturating_add(1);
                let generation = state.generation;
                state.student = Some(student);
                state.regno = None;
                state.admitted = true;
                state.verifying = false;
                state.offline_retried = false;
                state.want_watch = true;
                state.watch_with_regno = false;
                state.discord_only = true;
                drop(state);
                unwatch(old);
                generation
            };
            self.admit_account(true);
            self.subscribe_access_watch(generation, None);
            return;
        }
        let regno = self
            .signed_in_regno()
            .await
            .unwrap_or_else(|| student.clone())
            .trim()
            .to_ascii_uppercase();
        let server = auth::normalize_server(&self.forwarding_server());

        let (generation, cached_proved) = {
            let mut state = self
                .shared
                .access
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            let old = state.take_watch();
            state.generation = state.generation.saturating_add(1);
            let generation = state.generation;
            state.student = Some(student.clone());
            state.regno = Some(regno.clone());
            state.verifying = false;
            state.offline_retried = false;

            let matching = stored.verified.as_ref().filter(|v| {
                auth::normalize_server(&v.server) == server && v.regno.eq_ignore_ascii_case(&regno)
            });
            let cached_proved = matching.map(|v| v.proved);
            state.admitted = cached_proved.is_some();
            state.want_watch = true;
            state.watch_with_regno = cached_proved == Some(true);
            state.discord_only = false;
            drop(state);
            unwatch(old);
            (generation, cached_proved)
        };

        // Already verified/admitted on this phone: open immediately (works offline!) and watch
        // Convex live in the background so revocation still takes effect reactively.
        if let Some(proved) = cached_proved {
            info!(proved, "access cache hit: admitting immediately");
            self.admit_account(!proved);
            let watch_regno = proved.then_some(regno);
            self.subscribe_access_watch(generation, watch_regno);
            return;
        }

        // First login / unverified on this phone: fail closed until Convex answers.
        // Spawn the network check onto the runtime so `follow_account` stays responsive if the
        // student signs out while `access:check` is slow or offline.
        self.step_phase(SessionEvent::AccessGate {
            status: InviteStatus::Checking,
        });
        let core = self.clone();
        let flow = mint_flow_id("access.check");
        self.schedule
            .runtime
            .spawn(&flow.clone(), async move {
                core.check_access_network(flow, generation, regno, server)
                    .await;
            })
            .detach();
    }

    async fn ask_access(
        &self,
        flow: &str,
        args: Value,
    ) -> Result<AccessAnswer, (InviteFailureKind, String)> {
        let raw = self
            .public_call(flow, Kind::Query, "access:check", args)
            .await
            .map_err(|error| {
                let kind = match error {
                    EdgeError::Offline => InviteFailureKind::Offline,
                    EdgeError::Status { .. } => InviteFailureKind::Retry,
                };
                (kind, error.message().to_owned())
            })?;
        serde_json::from_value(raw).map_err(|error| {
            warn!(%error, "unexpected access:check payload");
            (
                InviteFailureKind::Retry,
                "Couldn't check access right now. Try again in a moment.".into(),
            )
        })
    }

    async fn check_access_network(
        self: Arc<Self>,
        flow: String,
        generation: u64,
        regno: String,
        server: String,
    ) {
        // Check flag without sending regno first: if invite_only is off, no regno leaves the phone.
        // A failure still subscribes, so the gate recovers without a tap on Try again.
        let flag = match self.ask_access(&flow, json!({})).await {
            Ok(answer) => answer,
            Err((kind, message)) => {
                self.fail_gate(generation, regno, kind, message);
                self.subscribe_access_watch(generation, None);
                return;
            }
        };

        if !self.is_access_generation(generation) {
            return;
        }

        self.save_discord_url(flag.discord_url.clone());

        if !flag.invite_only {
            self.save_verified_access(&server, &regno, false);
            self.mark_admitted(generation, false);
            self.admit_account(true);
            self.subscribe_access_watch(generation, None);
            return;
        }

        // invite_only is ON: check this student's regno and keep watching live.
        let answer = match self.ask_access(&flow, json!({ "regno": regno })).await {
            Ok(answer) => answer,
            Err((kind, message)) => {
                self.fail_gate(generation, regno.clone(), kind, message);
                self.subscribe_access_watch(generation, Some(regno));
                return;
            }
        };

        if !self.is_access_generation(generation) {
            return;
        }

        self.handle_access_answer(generation, regno.clone(), answer);
        self.subscribe_access_watch(generation, Some(regno));
    }

    /// Re-runs the access gate check / verification from the UI ("Try again" on `InviteGate`).
    pub async fn retry_access_check(self: Arc<Self>, flow: String) {
        #[expect(
            clippy::let_underscore_must_use,
            reason = "traced logs the call and retry_access_check reports failures via InviteStatus"
        )]
        let _ = traced("retry_access_check", &flow, async {
            let Some(student) = self.signed_in_user(flow.clone()) else {
                return Ok::<_, CoreError>(());
            };
            self.clone().run_access_gate(student).await;
            Ok(())
        })
        .await;
    }

    fn is_access_generation(&self, generation: u64) -> bool {
        self.shared
            .access
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .generation
            == generation
    }

    fn mark_admitted(&self, generation: u64, with_regno: bool) -> bool {
        let mut state = self
            .shared
            .access
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if state.generation != generation {
            return false;
        }
        state.admitted = true;
        state.verifying = false;
        state.watch_with_regno = with_regno;
        true
    }

    fn fail_gate(&self, generation: u64, regno: String, kind: InviteFailureKind, message: String) {
        let should_gate = {
            let mut state = self
                .shared
                .access
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            if state.generation != generation {
                return;
            }
            state.verifying = false;
            // Never lock out an already-admitted user on an offline/transient error.
            !state.admitted
        };
        if should_gate {
            self.step_phase(SessionEvent::AccessGate {
                status: InviteStatus::Failed {
                    regno: Some(regno),
                    message,
                    kind,
                },
            });
        }
    }

    /// Subscribes to Convex `access:check` while `app_shown` is true, replacing any previous
    /// access subscription. Callback never touches disk or blocks under the backend socket thread:
    /// work is dispatched onto `Core`'s runtime.
    fn subscribe_access_watch(self: &Arc<Self>, generation: u64, regno: Option<String>) {
        let should_subscribe = {
            let mut state = self
                .shared
                .access
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            if state.generation != generation || !state.want_watch {
                return;
            }
            state.watch_with_regno = regno.is_some();
            if let Some(existing) = &state.watch
                && existing.regno == regno
            {
                return;
            }
            self.events.on_screen()
        };
        if !should_subscribe {
            return;
        }
        let Ok(backend) = self.backend() else {
            return;
        };
        let args = match &regno {
            Some(regno) => json!({ "regno": regno }),
            None => json!({}),
        };
        let weak = Arc::downgrade(self);
        let watched_regno = regno.clone();
        let on_update = move |update: Result<Value, convex_client::CallError>| {
            let Some(core) = weak.upgrade() else { return };
            match update {
                Ok(raw) => {
                    let Ok(answer) = serde_json::from_value::<AccessAnswer>(raw) else {
                        warn!("unexpected live access:check payload");
                        return;
                    };
                    let regno_for_task = watched_regno.clone();
                    let task_core = core.clone();
                    core.schedule
                        .runtime
                        .spawn("access.watch", async move {
                            task_core
                                .on_live_access_update(generation, regno_for_task, answer)
                                .await;
                        })
                        .detach();
                }
                Err(error) => {
                    // Offline / transient socket drop: NEVER clear cached access or lock out an
                    // admitted user. Convex's client reconnects automatically.
                    info!(?error, "access live watch transient error");
                }
            }
        };
        let id = backend.watch("access:check", args, Box::new(on_update));
        info!(with_regno = regno.is_some(), "access live watch");
        let old = {
            let mut state = self
                .shared
                .access
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            if state.generation != generation
                || !state.want_watch
                || !self.events.on_screen()
                || state.watch_with_regno != regno.is_some()
            {
                drop(state);
                backend.unwatch(id);
                return;
            }
            state.watch.replace(ActiveWatch {
                backend: backend.clone(),
                id,
                regno,
            })
        };
        unwatch(old);
    }

    async fn on_live_access_update(
        self: Arc<Self>,
        generation: u64,
        watched_regno: Option<String>,
        answer: AccessAnswer,
    ) {
        let (student_regno, discord_only) = {
            let state = self
                .shared
                .access
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            if state.generation != generation {
                return;
            }
            (state.regno.clone(), state.discord_only)
        };
        if discord_only {
            self.save_discord_url(answer.discord_url);
            return;
        }
        let Some(regno) = student_regno else { return };

        // We were watching `{}` (flag-only while invite_only was off) and invite_only just flipped
        // ON: upgrade the subscription to `{ regno }` so we learn whether this student is invited.
        if watched_regno.is_none() && answer.invite_only {
            self.save_discord_url(answer.discord_url.clone());
            info!("invite_only flipped on: upgrading access watch to include regno");
            self.subscribe_access_watch(generation, Some(regno));
            return;
        }

        self.handle_access_answer(generation, regno, answer);
    }

    /// Processes an authoritative `access:check` answer for `(generation, regno)`.
    fn handle_access_answer(
        self: &Arc<Self>,
        generation: u64,
        regno: String,
        answer: AccessAnswer,
    ) {
        if !self.is_access_generation(generation) {
            return;
        }
        let server = auth::normalize_server(&self.forwarding_server());
        let discord_url = self.save_discord_url(answer.discord_url);

        // Case 1: invite_only is OFF — everyone is allowed.
        if !answer.invite_only {
            let was_admitted = {
                let mut state = self
                    .shared
                    .access
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner);
                if state.generation != generation {
                    return;
                }
                let prev = state.admitted;
                state.admitted = true;
                state.verifying = false;
                prev
            };
            // Preserve `proved: true` if already proved, otherwise record open access.
            let already_proved = self.read_access().verified.is_some_and(|v| {
                auth::normalize_server(&v.server) == server
                    && v.regno.eq_ignore_ascii_case(&regno)
                    && v.proved
            });
            self.save_verified_access(&server, &regno, already_proved);
            if !was_admitted {
                info!("invite_only disabled: admitting student");
                self.admit_account(!already_proved);
            }
            return;
        }

        // Case 2: invite_only is ON and student is NOT allowed — block (or revoke live!).
        if !answer.allowed {
            let was_admitted = {
                let mut state = self
                    .shared
                    .access
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner);
                if state.generation != generation {
                    return;
                }
                let prev = state.admitted;
                state.admitted = false;
                state.verifying = false;
                prev
            };
            self.clear_verified_access();
            if was_admitted {
                info!("access revoked live: stopping watches and locking to invite gate");
                self.stop_live_watches();
                self.forget_identity();
            }
            self.step_phase(SessionEvent::AccessGate {
                status: InviteStatus::NotInvited {
                    regno,
                    message: answer.message,
                    discord_url,
                },
            });
            return;
        }

        // Case 3: invite_only is ON and student IS allowed.
        // Check if this install already has a usable server identity for (server, regno).
        let has_identity = self.has_local_server_identity(&server, &regno);
        let should_verify = {
            let mut state = self
                .shared
                .access
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            if state.generation != generation {
                return;
            }
            if has_identity {
                let was_admitted = state.admitted;
                state.admitted = true;
                state.verifying = false;
                drop(state);
                self.save_verified_access(&server, &regno, true);
                if !was_admitted {
                    self.admit_account(false);
                }
                return;
            }
            if state.verifying {
                false
            } else {
                state.verifying = true;
                true
            }
        };

        if !should_verify {
            return;
        }

        // Start Burn-After-Proving account verification on the runtime.
        let core = self.clone();
        let flow = mint_flow_id("access.verify");
        self.schedule
            .runtime
            .spawn(&flow.clone(), async move {
                core.verify_invited_account(flow, generation, regno).await;
            })
            .detach();
    }

    fn has_local_server_identity(&self, server: &str, regno: &str) -> bool {
        let refresh = self.device().refresh;
        let has_refresh = auth::matching_refresh(server, Some(regno), refresh.as_ref()).is_some();
        has_refresh && self.is_regno_shared(regno)
    }

    /// Runs mandatory Burn-After-Proving account verification for an invited student, then admits
    /// them and wakes Convex watches.
    async fn verify_invited_account(self: Arc<Self>, flow: String, generation: u64, regno: String) {
        if !self.is_access_generation(generation) {
            return;
        }
        self.step_phase(SessionEvent::AccessGate {
            status: InviteStatus::Verifying {
                regno: regno.clone(),
            },
        });
        // Invite-only verification explicitly verifies this student's registration number with
        // Vitap Mate so Burn-After-Proving and Convex watches can run without an extra sheet.
        self.mark_regno_shared(&flow, &regno);

        let core = self.clone();
        let flow_run = flow.clone();
        let opts = crate::sync::RunOpts {
            source: RunSource::Screen,
            user: true,
            has_cache: false,
            priority: None,
        };
        let run = self
            .schedule
            .flight
            .start(RunKey::Proof, &flow, opts, async move {
                traced("access_verify", &flow_run, async {
                    core.identity_within(
                        &flow_run,
                        "Invite account verification",
                        Some(PROOF_BUDGET),
                        false,
                    )
                    .await
                    .map(|_| ())
                })
                .await
            });
        let outcome = match run.result.await {
            Ok(()) => Ok(()),
            Err(crate::sync::FlightError::Failed(error)) => Err(error),
            Err(crate::sync::FlightError::Cancelled | crate::sync::FlightError::Dropped) => {
                Err(CoreError::Other {
                    reason: "Verification was interrupted. Try again.".into(),
                })
            }
        };

        if !self.is_access_generation(generation) {
            return;
        }

        let server = auth::normalize_server(&self.forwarding_server());
        match outcome {
            Ok(()) => {
                info!("invite account verification succeeded");
                self.save_verified_access(&server, &regno, true);
                if self.mark_admitted(generation, true) {
                    self.admit_account(false);
                    self.subscribe_access_watch(generation, Some(regno));
                }
            }
            Err(CoreError::NotInvited { .. }) => {
                info!("server refused proved ticket: not invited");
                self.clear_verified_access();
                {
                    let mut state = self
                        .shared
                        .access
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner);
                    if state.generation != generation {
                        return;
                    }
                    state.admitted = false;
                    state.verifying = false;
                }
                self.step_phase(SessionEvent::AccessGate {
                    status: InviteStatus::NotInvited {
                        regno: regno.clone(),
                        // The server's reason only repeats the gate's own headline.
                        message: None,
                        discord_url: self.read_access().effective_discord_url(),
                    },
                });
                self.subscribe_access_watch(generation, Some(regno));
            }
            Err(error) => {
                warn!(error = error.kind(), "invite account verification failed");
                let (kind, message) = verification_failure(&error, &flow);
                let (retry_online, old) = {
                    let mut state = self
                        .shared
                        .access
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner);
                    if state.generation != generation {
                        return;
                    }
                    state.verifying = false;
                    let retry = kind == InviteFailureKind::Offline
                        && !std::mem::replace(&mut state.offline_retried, true);
                    (retry, if retry { state.take_watch() } else { None })
                };
                // Only block if not already admitted (or if currently on InviteGate).
                let on_gate = matches!(
                    self.current_phase(),
                    AppPhase::LoadingAccount { .. } | AppPhase::InviteGate { .. }
                );
                if on_gate {
                    self.step_phase(SessionEvent::AccessGate {
                        status: InviteStatus::Failed {
                            regno: Some(regno.clone()),
                            message,
                            kind,
                        },
                    });
                }
                if retry_online {
                    // A live watch says nothing when it reconnects to an unchanged answer, but a
                    // new one always hears its first: that answer, once the server is reached,
                    // verifies again. Once only, as VTOP alone may be out of reach.
                    unwatch(old);
                    self.subscribe_access_watch(generation, Some(regno));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
