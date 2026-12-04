//! Students coming and going: the app's phase ([`AppPhase`], pushed as
//! [`crate::AppEvents::on_phase`]) follows who is signed in, and what was kept for a student who
//! signed out or was replaced leaves the phone, beyond the session, pages and forwarding that
//! [`Core::sign_out`] and a sign-in as someone else already drop.

#[cfg(test)]
mod tests;

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::{fs, io};

use tracing::{info, warn};

use crate::host::PlatformCleanup;
use crate::obs::mint_flow_id;
use crate::{Core, span, traced};
use vmate_domain::contract::{AccountStatus, SemesterState};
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

/// The phase, and the task that follows the account ([`Core::follow_account`]).
pub(crate) struct Phase {
    now: Mutex<AppPhase>,
    accounts: OnceLock<smol::channel::Sender<Option<String>>>,
}

impl Default for Phase {
    fn default() -> Self {
        Self {
            now: Mutex::new(AppPhase::Booting),
            accounts: OnceLock::new(),
        }
    }
}

impl Core {
    /// The phase after `event`, told to the app under the lock so pushes keep their order.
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
                let now = phase.clone();
                self.events.tell("on_phase", |events| events.on_phase(now));
            }
            (before, phase.clone())
        };
        // The setup page stays pending until done, so a restart on it opens it again.
        if matches!(now, AppPhase::Onboarding { .. })
            && !matches!(before, AppPhase::Onboarding { .. })
        {
            self.settings
                .set(SettingChange::OnboardingPending { value: true });
        }
        now
    }

    /// Tells the app the phase now (a new listener).
    pub(crate) fn push_phase(&self) {
        let phase = self
            .phase
            .now
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let now = phase.clone();
        self.events.tell("on_phase", |events| events.on_phase(now));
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
        let settings = self.settings();
        if settings.onboarded {
            Setup::Done
        } else if settings.onboarding_pending {
            Setup::Pending
        } else {
            Setup::NotYet
        }
    }

    /// Hands `status` to the task following the account, once the app follows it
    /// ([`Core::follow_account`]). Called under the account watch's lock, so statuses keep their
    /// order.
    pub(crate) fn account_heard(&self, status: &AccountStatus) {
        if let Some(accounts) = self.phase.accounts.get() {
            #[expect(
                clippy::let_underscore_must_use,
                reason = "unbounded: fails only once the task ended with its core"
            )]
            let _ = accounts.try_send(student(status));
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
        let Some(student) = student else { return };
        if self.is_another_student(&student) {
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
                    core.events.set_unattended(&leave, true);
                    if let Err(error) = core.leave_old_forwarding(leave.clone()).await {
                        warn!(error = error.kind(), "old addresses not left");
                    }
                    core.events.set_unattended(&leave, false);
                })
                .detach();
        }
        self.settings.set(SettingChange::Student {
            value: Some(student),
        });
        if !matches!(phase, AppPhase::LoadingAccount { .. }) {
            return;
        }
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
        if let Some(system) = self.shared.system.clone() {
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
        span("forget_student", flow).in_scope(|| {
            if let Some(photo) = self.settings().avatar_path {
                match fs::remove_file(photo) {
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

#[uniffi::export]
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
            let (accounts, heard) = smol::channel::unbounded();
            if let Some(status) = &watch.heard {
                #[expect(
                    clippy::let_underscore_must_use,
                    reason = "unbounded, and its receiver is right here"
                )]
                let _ = accounts.try_send(student(status));
            }
            let me = Arc::downgrade(&self);
            self.schedule
                .runtime
                .spawn(&flow, async move {
                    while let Ok(student) = heard.recv().await {
                        let Some(core) = me.upgrade() else { break };
                        core.on_account(student).await;
                    }
                })
                .detach();
            #[expect(
                clippy::let_underscore_must_use,
                reason = "set under the watch's lock, after checking it was empty"
            )]
            let _ = self.phase.accounts.set(accounts);
        });
    }

    /// The student finished the setup page: it won't open again, and the shell follows.
    pub fn onboarding_done(&self, flow: String) {
        span("onboarding_done", &flow).in_scope(|| {
            info!("onboarding done");
            self.settings.set(SettingChange::Onboarded { value: true });
            self.settings
                .set(SettingChange::OnboardingPending { value: false });
            self.step_phase(SessionEvent::OnboardingDone);
        });
    }
}
