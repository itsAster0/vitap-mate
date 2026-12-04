//! The app-wide state the shell draws ([`ShellView`]), kept by [`ShellHub`] and pushed to the app
//! through [`Core::watch_shell`]. Every change updates its slice and bumps `version`; each watch
//! delivers from one task on the core's runtime, coalesced, so a slow listener skips to the latest
//! view and never hears an older one after a newer one.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use tracing::warn;

use crate::Core;
use crate::otp::OtpChallenge;
use crate::remote::consent::ConsentAsk;
use vmate_domain::contract::{AccountStatus, ActivityEntry, SemesterState};
use vmate_domain::foundations::session_phase::AppPhase;
use vmate_domain::policy::settings_rows::Settings;
use vmate_domain::policy::sync_health::SyncHealth;

/// What the shell shows of the core, as one snapshot.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct ShellView {
    /// Bumped on every change; a watch only ever delivers a higher one.
    pub version: u64,
    /// Where the app is between start and the shell.
    pub phase: AppPhase,
    /// Who is signed in, and where their account stands.
    pub account: AccountStatus,
    pub settings: Settings,
    /// The semester list and pick.
    pub semesters: SemesterState,
    /// How background sync stands, read from `settings`.
    pub sync_health: SyncHealth,
    /// Why it is paused, as shown ("Paused: …"); None while active.
    pub sync_paused: Option<String>,
    /// A foreground "Fetch all" (`RunKey::FetchAll`) runs.
    pub fetch_all_running: bool,
    /// The tracked runs: running ones oldest first, then finished ones newest first.
    pub activity: Vec<ActivityEntry>,
    /// Changes that came after the inbox (or their page) was last seen.
    pub unseen_changes: u32,
    /// The consent prompt open now.
    pub consent: ConsentAsk,
    /// The OTP prompt open now ([`crate::otp`]).
    pub otp: Option<OtpChallenge>,
}

/// The shell before the core started: `settings` (read from disk), and nothing else yet.
#[uniffi::export]
pub fn shell_boot(settings: Settings) -> ShellView {
    let mut view = ShellView {
        version: 0,
        phase: AppPhase::Booting,
        account: AccountStatus::SignedOut,
        settings: Settings::default(),
        semesters: SemesterState::None,
        sync_health: SyncHealth::Active { otp_misses: 0 },
        sync_paused: None,
        fetch_all_running: false,
        activity: Vec::new(),
        unseen_changes: 0,
        consent: ConsentAsk::None,
        otp: None,
    };
    view.set_settings(settings);
    view
}

impl ShellView {
    /// `settings`, and the sync health they hold.
    pub(crate) fn set_settings(&mut self, settings: Settings) {
        self.sync_health =
            SyncHealth::parse(settings.sync_paused.as_deref(), settings.sync_otp_misses);
        self.sync_paused = match &self.sync_health {
            SyncHealth::Paused { reason } => Some(reason.text()),
            SyncHealth::Active { .. } => None,
        };
        self.settings = settings;
    }
}

/// Hears the [`ShellView`] on the core's threads, never the main one. A call that panics (a
/// Kotlin throw arrives as one) is logged and the watch goes on.
#[uniffi::export(with_foreign)]
pub trait ShellListener: Send + Sync {
    fn on_shell(&self, view: ShellView);
}

/// The latest [`ShellView`] and each watch's wake.
pub(crate) struct ShellHub(Mutex<Hub>);

struct Hub {
    view: Arc<ShellView>,
    /// One per watch, capacity 1: a full one already means "look again".
    wakes: Vec<smol::channel::Sender<()>>,
    /// Every view, for tests that check each step.
    #[cfg(test)]
    history: Vec<Arc<ShellView>>,
}

impl Default for ShellHub {
    fn default() -> Self {
        Self::new(Settings::default())
    }
}

impl ShellHub {
    pub(crate) fn new(settings: Settings) -> Self {
        Self(Mutex::new(Hub {
            view: Arc::new(shell_boot(settings)),
            wakes: Vec::new(),
            #[cfg(test)]
            history: Vec::new(),
        }))
    }

    fn hub(&self) -> MutexGuard<'_, Hub> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Applies `change`; when the view changed, bumps its version and wakes every watch. Never
    /// calls out, so callers may hold their own lock to keep their changes in order.
    pub(crate) fn update(&self, change: impl FnOnce(&mut ShellView)) {
        let mut hub = self.hub();
        let mut next = (*hub.view).clone();
        change(&mut next);
        next.version = hub.view.version;
        if next == *hub.view {
            return;
        }
        next.version = next.version.saturating_add(1);
        hub.view = Arc::new(next);
        #[cfg(test)]
        {
            let view = hub.view.clone();
            hub.history.push(view);
        }
        // Full: that watch hasn't looked since the last wake. Closed: it stopped.
        hub.wakes.retain(|wake| {
            !matches!(
                wake.try_send(()),
                Err(smol::channel::TrySendError::Closed(()))
            )
        });
    }

    pub(crate) fn view(&self) -> Arc<ShellView> {
        self.hub().view.clone()
    }

    /// Puts the OTP prompt in the view.
    pub(crate) fn otp_listener(self: &Arc<Self>) -> crate::otp::OtpListener {
        let shell = self.clone();
        Arc::new(move |challenge| shell.update(|view| view.otp = challenge))
    }

    /// Every view since the hub began, oldest first.
    #[cfg(test)]
    pub(crate) fn history(&self) -> Vec<Arc<ShellView>> {
        self.hub().history.clone()
    }

    /// Whether a watch is open, so prompts have somewhere to show.
    pub(crate) fn watching(&self) -> bool {
        self.hub().wakes.iter().any(|wake| !wake.is_closed())
    }

    /// A new watch's wake, already woken so it hears the view now.
    fn subscribe(&self) -> smol::channel::Receiver<()> {
        let (wake, woken) = smol::channel::bounded(1);
        #[expect(
            clippy::let_underscore_must_use,
            reason = "a new channel with room for one"
        )]
        let _ = wake.try_send(());
        self.hub().wakes.push(wake);
        woken
    }
}

/// One [`Core::watch_shell`]; dropping or stopping it ends the pushes.
#[derive(uniffi::Object)]
pub struct ShellWatch(Mutex<Option<smol::Task<()>>>);

#[uniffi::export]
impl ShellWatch {
    /// No push starts after this returns. (Not `close`: UniFFI's Kotlin objects have one that frees the
    /// handle.)
    pub fn stop(&self) {
        let task = self.0.lock().unwrap_or_else(PoisonError::into_inner).take();
        drop(task);
    }
}

#[uniffi::export]
impl Core {
    /// Pushes the [`ShellView`] to `listener` now and after every change, until the returned
    /// watch stops or goes.
    pub fn watch_shell(&self, listener: Arc<dyn ShellListener>) -> Arc<ShellWatch> {
        let hub = self.events.shell.clone();
        let woken = hub.subscribe();
        let task = self.schedule.runtime.spawn("shell", async move {
            let mut sent = None;
            while woken.recv().await.is_ok() {
                let view = hub.view();
                if sent.is_some_and(|version| version >= view.version) {
                    continue;
                }
                sent = Some(view.version);
                let view = (*view).clone();
                if catch_unwind(AssertUnwindSafe(|| listener.on_shell(view))).is_err() {
                    warn!(event = "shell", "app listener failed");
                }
            }
        });
        Arc::new(ShellWatch(Mutex::new(Some(task))))
    }
}

#[cfg(test)]
impl Core {
    /// Watches the shell with `listener` in place of the last test's, which has stopped for
    /// good when this returns.
    pub(crate) fn watch_shell_for_test(&self, listener: Arc<dyn ShellListener>) {
        let watch = self.watch_shell(listener);
        let last = self
            .events
            .test_watch
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .replace(watch);
        if let Some(task) = last.and_then(|last| last.0.lock().unwrap().take()) {
            smol::block_on(task.cancel());
        }
    }
}

#[cfg(test)]
mod tests;
