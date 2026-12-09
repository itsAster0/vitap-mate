//! App shell snapshot (`ShellView`, `shell_boot`) and OTP prompt view models.

use std::collections::BTreeMap;
use std::fmt;

use crate::account::{AccountStatus, SemesterState};
use crate::activity::ActivityEntry;
use crate::client_config::ClientConfigView;
use crate::forwarding::Forwarding;
use crate::foundations::docs::Doc;
use crate::foundations::session_phase::AppPhase;
use crate::gmail::GmailAccount;
use crate::policy::consent::ConsentAsk;
use crate::policy::otp_autofill::AutofillState;
use crate::policy::settings_rows::Settings;
use crate::policy::sync_health::SyncHealth;
use crate::vitian::VitianBackup;

/// Convex `featureFlags` key controlling all server-side features and VITian backup for now.
pub const SERVER_FEATURES_FLAG: &str = "server_features";

/// Runtime feature flags synced from Convex `access:check` (`invite_only` + `invites` table +
/// optional `server_features` kill-switch) and cached on disk.
/// All fields default to `false` until a server is configured and confirms access.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct FeatureFlags {
    /// Whether a server URL is configured (compile-time `VMATE_SERVER_URL` or Settings → Advanced).
    pub server_configured: bool,
    pub connected_apps: bool,
    pub account_sync: bool,
    pub mail_forwarding: bool,
    pub proxy: bool,
    pub vitian_backup: bool,
}

impl FeatureFlags {
    /// Resolves typed app capabilities from server configuration, the server's `invite_only` +
    /// `invites` check (`allowed`), and raw Convex `featureFlags` rows.
    /// Every capability reads [`SERVER_FEATURES_FLAG`] (defaulting to `true` when absent so the
    /// existing `invite_only` + `invites` table controls access without breaking current servers).
    pub fn resolve(server_configured: bool, allowed: bool, flags: &BTreeMap<String, bool>) -> Self {
        if !server_configured {
            return Self::default();
        }
        let on = allowed && flags.get(SERVER_FEATURES_FLAG).copied().unwrap_or(true);
        Self {
            server_configured: true,
            connected_apps: on,
            account_sync: on,
            mail_forwarding: on,
            proxy: on,
            vitian_backup: on,
        }
    }

    /// Server configured, but no server features enabled yet (offline/uninvited).
    pub const fn server_only() -> Self {
        Self {
            server_configured: true,
            connected_apps: false,
            account_sync: false,
            mail_forwarding: false,
            proxy: false,
            vitian_backup: false,
        }
    }

    /// Convenience constructor with every capability enabled (for tests).
    pub const fn all_enabled() -> Self {
        Self {
            server_configured: true,
            connected_apps: true,
            account_sync: true,
            mail_forwarding: true,
            proxy: true,
            vitian_backup: true,
        }
    }

    /// True when at least one server-backed capability is enabled.
    pub const fn any_server(&self) -> bool {
        self.connected_apps || self.account_sync || self.mail_forwarding || self.proxy
    }
}

/// The security-OTP challenge the app's sheet shows.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct OtpChallenge {
    /// The prompt's: the same while it stays open, through a resent code or a fresh sign-in.
    pub id: u64,
    /// VTOP's text.
    pub message: String,
    /// When the current code was mailed (unix seconds): VTOP's time for it, else when the
    /// challenge began or the code was resent. Auto-fill takes mail from then on.
    pub issued_at: u64,
}

/// What the OTP sheet draws.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct OtpEntryView {
    /// Seconds the code stays good.
    pub remaining: u32,
    pub submitting: bool,
    pub resending: bool,
    pub can_resend: bool,
    /// A 6-digit code can be submitted now.
    pub takes_code: bool,
    /// VTOP took a code.
    pub done: bool,
    /// The code expiring asks VTOP for a new one by itself.
    pub will_auto_resend: bool,
    pub message: String,
    pub error: Option<String>,
    /// When the current code was mailed (unix seconds).
    pub issued_at: u64,
    /// Bumps on each resent code.
    pub round: u32,
    /// What filled in the code, or what auto-fill watches for it.
    pub source: Option<String>,
}

/// What OTP auto-fill asks of the sheet.
#[derive(Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum AutofillStep {
    /// It watches the mail: the sheet stays its pill until a code comes or the wait ends.
    Watching,
    /// Put `code` in the field and submit it.
    Fill { code: String },
    /// It stopped watching this round. `open`: nothing more will come by itself, so the sheet
    /// opens for the student to type the code.
    Ended { open: bool },
}

impl fmt::Debug for AutofillStep {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Watching => f.write_str("Watching"),
            Self::Fill { .. } => f.debug_struct("Fill").field("code", &"[REDACTED]").finish(),
            Self::Ended { open } => f.debug_struct("Ended").field("open", open).finish(),
        }
    }
}

/// What the shell shows of the core, as one snapshot.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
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
    /// Live progress subtitle for "Fetch all" ("Starting…", "Updating attendance…"); None when idle.
    pub fetch_all_status: Option<String>,
    /// The tracked runs: running ones oldest first, then finished ones newest first.
    pub activity: Vec<ActivityEntry>,
    /// Changes that came after the inbox (or their page) was last seen.
    pub unseen_changes: u32,
    /// The consent prompt open now.
    pub consent: ConsentAsk,
    /// The OTP prompt open now.
    pub otp: Option<OtpChallenge>,
    /// Every document in the Docs library, in saved order.
    pub docs: Vec<Doc>,
    /// The connected Gmail BYOK account, if any.
    pub gmail: Option<GmailAccount>,
    /// This phone's mail-forwarding address and setup state.
    pub forwarding: Forwarding,
    /// Computed OTP auto-fill state (derived from `settings`, `forwarding` and `gmail`).
    pub autofill: AutofillState,
    /// Optional VITian-AP secondary backup source status.
    pub vitian: VitianBackup,
    /// Live Discord invite URL pushed by Convex `access:check` and cached in `access.json`.
    pub discord_url: Option<String>,
    /// Live invite-only message pushed by Convex `access:check` when not invited.
    pub invite_message: Option<String>,
    /// Runtime feature flags pushed by Convex `access:check` and cached in `access.json`.
    pub features: FeatureFlags,
    /// Evaluated remote notices, parser kill-switches and version policy for this build.
    pub client_config: ClientConfigView,
}

/// The shell before the core started: `settings` (read from disk), and nothing else yet.
#[cfg_attr(feature = "ffi", boltffi::export)]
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
        fetch_all_status: None,
        activity: Vec::new(),
        unseen_changes: 0,
        consent: ConsentAsk::None,
        otp: None,
        docs: Vec::new(),
        gmail: None,
        forwarding: Forwarding::default(),
        autofill: AutofillState::default(),
        vitian: VitianBackup::default(),
        discord_url: None,
        invite_message: None,
        features: FeatureFlags::default(),
        client_config: ClientConfigView::default(),
    };
    view.set_settings(settings);
    view
}

impl ShellView {
    /// `settings`, and the sync health + auto-fill state they hold.
    pub fn set_settings(&mut self, settings: Settings) {
        self.sync_health = settings.sync_health.clone();
        self.sync_paused = match &self.sync_health {
            SyncHealth::Paused { reason } => Some(reason.text()),
            SyncHealth::Active { .. } => None,
        };
        self.settings = settings;
        self.refresh_autofill();
    }

    pub fn set_gmail(&mut self, gmail: Option<GmailAccount>) {
        self.gmail = gmail;
        self.refresh_autofill();
    }

    pub fn set_forwarding(&mut self, forwarding: Forwarding) {
        self.forwarding = forwarding;
        self.refresh_autofill();
    }

    pub fn set_features(&mut self, features: FeatureFlags) {
        self.features = features;
        self.refresh_autofill();
    }

    pub fn set_client_config(&mut self, config: ClientConfigView) {
        self.client_config = config;
    }

    fn refresh_autofill(&mut self) {
        self.autofill = AutofillState::from_parts(
            self.settings.otp_source,
            self.forwarding.uses(),
            self.gmail.as_ref(),
            self.features.mail_forwarding,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn autofill_step_debug_redacts_otp_code() {
        let secret = "739204";
        let step = AutofillStep::Fill {
            code: secret.to_owned(),
        };
        let rendered = format!("{step:?}");
        assert!(!rendered.contains(secret), "leaked OTP: {rendered}");
        assert!(rendered.contains("[REDACTED]"));
        assert_eq!(format!("{:?}", AutofillStep::Watching), "Watching");
        assert_eq!(
            format!("{:?}", AutofillStep::Ended { open: true }),
            "Ended { open: true }"
        );
    }

    #[test]
    fn feature_flags_resolve_server_invite_and_kill_switch() {
        let empty = BTreeMap::new();
        assert_eq!(
            FeatureFlags::default(),
            FeatureFlags::resolve(false, true, &empty)
        );
        assert!(!FeatureFlags::default().any_server());
        assert_eq!(
            FeatureFlags::server_only(),
            FeatureFlags::resolve(true, false, &empty)
        );
        assert!(!FeatureFlags::server_only().any_server());

        let enabled = FeatureFlags::resolve(true, true, &empty);
        assert_eq!(enabled, FeatureFlags::all_enabled());
        assert!(enabled.any_server());

        let mut map = BTreeMap::new();
        map.insert(SERVER_FEATURES_FLAG.to_owned(), true);
        assert_eq!(
            FeatureFlags::resolve(true, true, &map),
            FeatureFlags::all_enabled()
        );
        assert_eq!(
            FeatureFlags::resolve(true, false, &map),
            FeatureFlags::server_only()
        );

        map.insert(SERVER_FEATURES_FLAG.to_owned(), false);
        assert_eq!(
            FeatureFlags::resolve(true, true, &map),
            FeatureFlags::server_only()
        );
    }
}
