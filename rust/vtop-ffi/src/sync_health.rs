//! How background sync stands ([`SyncHealth`]): kept in the settings store as
//! `sync_paused` (a [`PauseReason`] id) and `sync_otp_misses`, and pushed to the app on every
//! change ([`crate::AppEvents::on_sync_health`]).

use std::sync::PoisonError;

use tracing::info;

use crate::{Core, span};
use vmate_domain::policy::settings_rows::SettingChange;
use vmate_domain::policy::sync_health::{PauseReason, SyncHealth, SyncResume};

impl Core {
    /// Changes the health with `next`, saves and pushes it when it changed; the new one.
    pub(crate) fn change_sync_health(
        &self,
        flow: &str,
        next: impl FnOnce(SyncHealth) -> SyncHealth,
    ) -> SyncHealth {
        // One change at a time, so two runs' misses both count.
        let _changing = self
            .sync
            .health
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let was = self.sync_health();
        let now = next(was.clone());
        if now != was {
            let (paused, otp_misses) = now.stored();
            self.settings
                .set(SettingChange::SyncHealth { paused, otp_misses });
            span("sync_health", flow).in_scope(|| info!(health = ?now, "sync health"));
            self.tell_sync_health(now.clone());
        }
        now
    }

    /// Tells the app the current health (when it starts listening).
    pub(crate) fn push_sync_health(&self) {
        self.tell_sync_health(self.sync_health());
    }

    /// After a run's OTP auto-fill ([`SyncHealth::after_otp`]).
    pub(crate) fn sync_health_after_otp(
        &self,
        flow: String,
        why: Option<PauseReason>,
    ) -> SyncHealth {
        if let Some(why) = &why {
            crate::obs::log_event(
                "info".into(),
                "sync".into(),
                Some(flow.clone()),
                format!("otp not solved: {}", why.id()),
                std::collections::HashMap::new(),
            );
        }
        self.change_sync_health(&flow, |health| health.after_otp(why))
    }

    fn tell_sync_health(&self, now: SyncHealth) {
        let paused = match &now {
            SyncHealth::Paused { reason } => Some(reason.text()),
            SyncHealth::Active { .. } => None,
        };
        self.events.tell("on_sync_health", |events| {
            events.on_sync_health(now, paused)
        });
    }
}

#[uniffi::export]
impl Core {
    /// How background sync stands now.
    pub fn sync_health(&self) -> SyncHealth {
        let settings = self.settings();
        SyncHealth::parse(settings.sync_paused.as_deref(), settings.sync_otp_misses)
    }

    /// Sets it (sync turned on, or auto-fill not set up).
    pub fn set_sync_health(&self, flow: String, health: SyncHealth) -> SyncHealth {
        self.change_sync_health(&flow, |_| health)
    }

    /// Active again when paused for what the student just fixed.
    pub fn sync_health_resume_if(&self, flow: String, cleared: SyncResume) -> SyncHealth {
        self.change_sync_health(&flow, |health| health.resumed_if(cleared))
    }
}
