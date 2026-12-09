//! Students coming and going: the app's phase ([`AppPhase`], shown as
//! [`crate::shell::ShellView::phase`]) follows who is signed in, and what was kept for a student who
//! signed out or was replaced leaves the phone, beyond the session, pages and forwarding that
//! [`Core::sign_out`] and a sign-in as someone else already drop.

#[cfg(test)]
mod tests;

use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock, PoisonError, Weak};

use tracing::{info, warn};

use crate::host::PlatformCleanup;
use crate::obs::mint_flow_id;
use crate::{Core, Shared, span, traced};
use vmate_domain::account::{AccountStatus, SemesterState};
use vmate_domain::foundations::session_phase::{self, AppPhase, SessionEvent, Setup};
use vmate_domain::policy::problem::CoreError;
use vmate_domain::policy::settings_rows::SettingChange;

/// The signed-in student in `status`; None signed out.
fn student(status: &AccountStatus) -> Option<String> {
    match status {
        AccountStatus::SignedIn { username, .. } => Some(username.clone()),
        AccountStatus::SignedOut => None,
    }
}

/// Coalescing bounded signal carrying the latest account status to [`Core::follow_account`].
struct AccountSignal {
    /// Latest unread student status (`None` = nothing pending; `Some(None)` = signed out).
    latest: Mutex<Option<Option<String>>>,
    wake: async_channel::Sender<()>,
}

impl AccountSignal {
    fn push(&self, student: Option<String>) {
        *self.latest.lock().unwrap_or_else(PoisonError::into_inner) = Some(student);
        #[expect(
            clippy::let_underscore_must_use,
            reason = "capacity-1 wake channel: Full means a wake is already queued, Closed means the core ended"
        )]
        let _ = self.wake.try_send(());
    }

    fn take(&self) -> Option<Option<String>> {
        self.latest
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
    }
}

/// The phase, and the task that follows the account ([`Core::follow_account`]).
pub(crate) struct Phase {
    now: Mutex<AppPhase>,
    accounts: OnceLock<Arc<AccountSignal>>,
    /// Weak handle to `Shared` so dropping `Core` cancels/pokes background coordinators without
    /// requiring `impl Drop for Core` (which would forbid `..core` test builders).
    shared: Option<Weak<Shared>>,
}

impl Default for Phase {
    fn default() -> Self {
        Self {
            now: Mutex::new(AppPhase::Booting),
            accounts: OnceLock::new(),
            shared: None,
        }
    }
}

impl Phase {
    pub(crate) fn for_shared(shared: &Arc<Shared>) -> Self {
        Self {
            now: Mutex::new(AppPhase::Booting),
            accounts: OnceLock::new(),
            shared: Some(Arc::downgrade(shared)),
        }
    }
}

impl Drop for Phase {
    fn drop(&mut self) {
        if let Some(shared) = self.shared.as_ref().and_then(Weak::upgrade) {
            shared.stop_renewal();
        }
    }
}

impl Core {
    #[cfg(test)]
    pub(crate) fn current_phase(&self) -> AppPhase {
        self.phase
            .now
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// The phase after `event`, put in the shell under the lock so changes keep their order.
    pub(crate) fn step_phase(&self, event: SessionEvent) -> AppPhase {
        let (before, now) = {
            let mut phase = self
                .phase
                .now
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            let before = phase.clone();
            *phase = session_phase::next(before.clone(), event);
            if *phase != before {
                info!(phase = ?*phase, "app phase");
                self.events.shell.update(|view| view.phase = phase.clone());
            }
            (before, phase.clone())
        };
        // The setup page stays pending until done, so a restart on it opens it again.
        if matches!(now, AppPhase::Onboarding { .. })
            && !matches!(before, AppPhase::Onboarding { .. })
        {
            self.settings.set(SettingChange::Setup {
                value: Setup::Pending,
            });
        }
        now
    }

    /// The semester list or pick changed: the picker or the shell follows.
    pub(crate) fn pick_changed(&self, state: &SemesterState) {
        let picked =
            matches!(state, SemesterState::Ready { semesters, .. } if semesters.selected.is_some());
        self.step_phase(SessionEvent::PickChanged {
            picked,
            setup: self.setup(),
        });
    }

    /// How far this install got with the setup page.
    fn setup(&self) -> Setup {
        self.settings().setup
    }

    /// Hands `status` to the task following the account, once the app follows it
    /// ([`Core::follow_account`]). Called under the account watch's lock, so statuses keep their
    /// order.
    pub(crate) fn account_heard(&self, status: &AccountStatus) {
        if let Some(accounts) = self.phase.accounts.get() {
            accounts.push(student(status));
        }
    }

    /// One account status: the phase moves at once. Another student's sign-in lets go of the
    /// last one's things first; then a student newly signed in keeps their forwarding, is
    /// proved, and has their saved pick read before the phase leaves `LoadingAccount`. Signing
    /// in as the same student again keeps it all.
    pub(crate) async fn on_account(self: Arc<Self>, student: Option<String>) {
        let phase = self.step_phase(SessionEvent::Account {
            user: student.clone(),
        });
        let Some(student) = student else {
            self.stop_access_watch();
            return;
        };
        // Temporary demo preview (from InviteGate): do not wipe or overwrite the saved student's
        // settings/avatar/forwarding, and skip Onboarding so `settings.json` stays untouched.
        if self.is_demo_preview() {
            self.stop_access_watch();
            if matches!(phase, AppPhase::LoadingAccount { .. }) {
                let semesters = self.semester_read_cache(mint_flow_id("semesters.check"));
                let picked = matches!(&semesters, SemesterState::Ready { semesters, .. } if semesters.selected.is_some());
                self.step_phase(SessionEvent::AccountRead {
                    picked,
                    setup: Setup::Done,
                });
            }
            return;
        }
        if self.is_another_student(&student) {
            self.stop_access_watch();
            let flow = mint_flow_id("account.switch");
            #[expect(
                clippy::let_underscore_must_use,
                reason = "traced logs the outcome, and the switch can't fail"
            )]
            let _ = traced("account_switch", &flow, async {
                info!("another student signed in");
                self.forget_student(&flow).await;
                Ok::<_, CoreError>(())
            })
            .await;
            // The last student's Mailbox would keep sending this phone their OTPs.
            let core = self.clone();
            let leave = mint_flow_id("forwarding.leave");
            self.schedule
                .runtime
                .spawn(&leave.clone(), async move {
                    let _unattended = core.events.mark_unattended(leave.clone());
                    if let Err(error) = core.leave_old_forwarding(leave).await {
                        warn!(error = error.kind(), "old addresses not left");
                    }
                })
                .detach();
        }
        self.settings.set(SettingChange::Student {
            value: Some(student.clone()),
        });
        if !matches!(phase, AppPhase::LoadingAccount { .. }) {
            return;
        }
        self.run_access_gate(student).await;
    }

    /// Finishes admitting a signed-in student past `LoadingAccount` / `InviteGate`: starts
    /// forwarding keep, optional background proof, and reads the saved semester pick to move
    /// `AppPhase` to `PickingSemester` / `Onboarding` / `Ready`.
    pub(crate) fn admit_account(self: &Arc<Self>, run_background_proof: bool) {
        // While the session is likely live; the address may have moved, so the app reads it again.
        let core = self.clone();
        let keep = mint_flow_id("forwarding.keep");
        self.schedule
            .runtime
            .spawn(&keep.clone(), async move {
                if let Err(error) = core.keep_forwarding(keep).await {
                    warn!(error = error.kind(), "forwarding not kept");
                }
                core.platform_cleanup(PlatformCleanup::MailSourcesChanged);
            })
            .detach();
        if run_background_proof && let Some(system) = self.shared.system.clone() {
            let core = self.clone();
            let prove = mint_flow_id("account.prove_background");
            self.schedule
                .runtime
                .spawn(&prove.clone(), async move {
                    if let Err(error) = core.prove_in_background(prove, system.connectivity()).await
                    {
                        info!(error = error.kind(), "background proof not done");
                    }
                })
                .detach();
        }
        let semesters = self.semester_read_cache(mint_flow_id("semesters.check"));
        let picked = matches!(&semesters, SemesterState::Ready { semesters, .. } if semesters.selected.is_some());
        self.step_phase(SessionEvent::AccountRead {
            picked,
            setup: self.setup(),
        });
        // Warm sealed VITian state after `AppPhase` leaves `LoadingAccount` so Keystore decrypt
        // never blocks cold startup or the single async runtime worker ahead of the first frame.
        self.schedule_vitian_warm();
    }

    /// Whether `username` signing in replaces the student whose things are kept.
    pub(crate) fn is_another_student(&self, username: &str) -> bool {
        self.settings()
            .student
            .is_some_and(|last| !last.eq_ignore_ascii_case(username))
    }

    /// The student who signed out or was replaced: their running page fetches and OTP prompt
    /// end (not over the login screen, not into the next account), their Gmail grant goes, then
    /// their photo and setup (OTP source, sync, Wrapped, outing contact); the app drops what it
    /// shows of them and reschedules sync. The new student's VTOP cookies are already in place on
    /// a switch, so cookies are [`Core::sign_out`]'s alone.
    pub(crate) async fn forget_student(&self, flow: &str) {
        self.cancel_fetches(flow.to_owned());
        #[expect(
            clippy::let_underscore_must_use,
            reason = "nothing pending, or signed out already, is fine: the call logged it"
        )]
        let _ = self.cancel_otp(flow.to_owned()).await;
        self.gmail_disconnect(flow.to_owned()).await;
        self.push_forwarding();
        span("forget_student", flow).in_scope(|| {
            if let Some(photo) = self.settings().avatar_path {
                match self.shared.fs.remove_file(Path::new(&photo)) {
                    Err(error) if error.kind() != io::ErrorKind::NotFound => {
                        warn!(%error, "photo not removed");
                    }
                    _ => {}
                }
            }
            self.settings.set(SettingChange::ForgetStudent);
        });
        self.platform_cleanup(PlatformCleanup::StudentForgotten);
        self.platform_cleanup(PlatformCleanup::RescheduleBackgroundSync);
    }

    /// Asks the platform for `kind`; a throw there is logged and stops here.
    pub(crate) fn platform_cleanup(&self, kind: PlatformCleanup) {
        let Some(system) = &self.shared.system else {
            return;
        };
        if catch_unwind(AssertUnwindSafe(|| system.on_platform_cleanup(kind))).is_err() {
            warn!(?kind, "platform cleanup failed");
        }
    }
}

impl Core {
    /// Follows who is signed in for the life of the core, from the app's screens (another
    /// student signs in only there), starting with the status now: the phase moves, and
    /// [`Core::on_account`] runs for each status in order. Later calls do nothing.
    pub fn follow_account(self: Arc<Self>, flow: String) {
        span("follow_account", &flow).in_scope(|| {
            let watch = self
                .shared
                .account_watch
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            if self.phase.accounts.get().is_some() {
                return;
            }
            let (wake_tx, wake_rx) = async_channel::bounded(1);
            let signal = Arc::new(AccountSignal {
                latest: Mutex::new(None),
                wake: wake_tx,
            });
            if let Some(status) = &watch.heard {
                signal.push(student(status));
            }
            let me = Arc::downgrade(&self);
            let task_signal = signal.clone();
            self.schedule
                .runtime
                .spawn(&flow, async move {
                    while wake_rx.recv().await.is_ok() {
                        while let Some(student) = task_signal.take() {
                            let Some(core) = me.upgrade() else { return };
                            core.on_account(student).await;
                        }
                    }
                })
                .detach();
            #[expect(
                clippy::let_underscore_must_use,
                reason = "set under the watch's lock, after checking it was empty"
            )]
            let _ = self.phase.accounts.set(signal);
        });
    }

    /// The student finished the setup page: it won't open again, and the shell follows.
    pub fn onboarding_done(&self, flow: String) {
        span("onboarding_done", &flow).in_scope(|| {
            info!("onboarding done");
            self.settings
                .set(SettingChange::Setup { value: Setup::Done });
            self.step_phase(SessionEvent::OnboardingDone);
        });
    }
}
