//! The app-wide state the shell draws ([`ShellView`]), kept by [`ShellHub`] and pushed to the app
//! through [`Core::watch_shell`]. Every change updates its slice and bumps `version`; each watch
//! delivers from one task on the core's runtime, coalesced, so a slow listener skips to the latest
//! view and never hears an older one after a newer one.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use tracing::warn;

use crate::Core;
use vmate_domain::client_config::ClientConfigView;
use vmate_domain::forwarding::Forwarding;
use vmate_domain::foundations::docs::Doc;
use vmate_domain::gmail::GmailAccount;
use vmate_domain::policy::settings_rows::Settings;
pub use vmate_domain::shell::{FeatureFlags, ShellView, shell_boot};
use vmate_domain::vitian::VitianBackup;

/// Hears the [`ShellView`] on the core's threads, never the main one. A call that panics (a
/// Kotlin throw arrives as one) is logged and the watch goes on.
pub trait ShellListener: Send + Sync {
    fn on_shell(&self, view: ShellView);
}

/// The latest [`ShellView`] and each watch's wake.
pub(crate) struct ShellHub(Mutex<Hub>);

struct Hub {
    view: Arc<ShellView>,
    /// One per watch, capacity 1: a full one already means "look again".
    wakes: Vec<async_channel::Sender<()>>,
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
                Err(async_channel::TrySendError::Closed(()))
            )
        });
    }

    pub(crate) fn view(&self) -> Arc<ShellView> {
        self.hub().view.clone()
    }

    pub(crate) fn set_docs(&self, docs: Vec<Doc>) {
        self.update(|view| view.docs = docs);
    }

    pub(crate) fn set_gmail(&self, gmail: Option<GmailAccount>) {
        self.update(|view| view.set_gmail(gmail));
    }

    pub(crate) fn set_forwarding(&self, forwarding: Forwarding) {
        self.update(|view| view.set_forwarding(forwarding));
    }

    pub(crate) fn set_vitian(&self, vitian: VitianBackup) {
        self.update(|view| view.vitian = vitian);
    }

    pub(crate) fn set_discord_url(&self, discord_url: Option<String>) {
        self.update(|view| view.discord_url = discord_url);
    }

    pub(crate) fn set_invite_message(&self, invite_message: Option<String>) {
        self.update(|view| view.invite_message = invite_message);
    }

    pub(crate) fn set_features(&self, features: FeatureFlags) {
        self.update(|view| view.set_features(features));
    }

    pub(crate) fn set_client_config(&self, config: ClientConfigView) {
        self.update(|view| view.set_client_config(config));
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
    fn subscribe(&self) -> async_channel::Receiver<()> {
        let (wake, woken) = async_channel::bounded(1);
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
pub struct ShellWatch(Mutex<Option<async_executor::Task<()>>>);

impl ShellWatch {
    /// No push starts after this returns. (Named `stop` rather than `close` to avoid clashing
    /// with host-language `AutoCloseable.close`.)
    pub fn stop(&self) {
        let task = self.0.lock().unwrap_or_else(PoisonError::into_inner).take();
        drop(task);
    }
}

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
            futures_lite::future::block_on(task.cancel());
        }
    }
}

#[cfg(test)]
mod tests;
