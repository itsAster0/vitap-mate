//! The app's core: one signed-in VTOP client, its session and
//! a JSON cache in the app's data directory, and ready-to-draw records.
//!
//! # Lock Hierarchy
//!
//! Every `std::sync::Mutex` in this crate follows two hard rules and a strict nesting order:
//!
//! 1. **Never hold a `std::sync::Mutex` across a foreign/JNI callback** (`NetPort`, `CookiePort`,
//!    `SecretPort`, `SystemPort`, `AppEvents`, `ShellListener`, `PageListener`, `LiveListener`,
//!    `OtpEntryListener`, `BiometricProgress`). Extract/clone what is needed under the lock, drop
//!    the guard, and then invoke the host call (wrapped in `catch_unwind` for listener callbacks).
//! 2. **Never hold a hot state `Mutex` across blocking disk I/O (`write_atomic`/`fsync`)** when
//!    readers contend on the same state. File read-modify-writes serialize through dedicated file
//!    locks (`store::Locks` or `SettingsStore::write_lock`) so readers (`SettingsStore::get`,
//!    `PageWatch`, `ShellHub`) never stall on `fsync`.
//!
//! When locks must nest, acquire them strictly from outer to inner (never in reverse):
//!
//! 1. **Async serializers** (`Shared::identity_turn`, `Shared::regno_ask`, `Shared::gmail_lock`,
//!    `store::Locks::vitian`, `Slot` `RwLock`) — may be held across `.await`; never acquired while holding a sync `Mutex`.
//! 2. **Session slot** (`Core::slot`) — dropped before calling `account_changed()`,
//!    `identity_may_have_changed()`, or `otp::Board::close_all()`.
//! 3. **File locks** (`store::Locks`: `account` → `forwarding`; `changes`; `device`; `demo`;
//!    `regno`; `access`; `config`; `community`; `forwarding_leave`; `SettingsStore::write_lock`;
//!    `Shared::consent_write`; `Shared::docs_write`) — `account` may nest `forwarding`
//!    (`Core::forget_held`); `SettingsStore::write_lock` may nest `SettingsStore::state`;
//!    `consent_write` may nest `Shared::consent`; `docs_write` may nest `Shared::docs`; `config`
//!    may nest `Shared::client_config`.
//! 4. **Cookie stores** (`store::cookies::Shared::active` → `SessionCookies`) — `active` is
//!    dropped before locking `SessionCookies`; neither is held across `CookiePort` JNI calls.
//! 5. **Subsystem state locks** (`Shared::backend`, `Shared::route`, `Shared::consent`,
//!    `Shared::handover`, `Shared::docs`, `Shared::gmail`, `Shared::vitian`,
//!    `Shared::client_config` (may nest `ShellHub` so its pushes stay in order), `Core::phase`,
//!    `SettingsStore::state`, `otp::Board`, `sync::watch::PageWatch::state`, `sync::flight::Inner::state`,
//!    `sync::activity::Activity::state`, `host::WsHub::listeners`) — independent siblings; never
//!    acquire two subsystem locks at once.
//! 6. **Leaf locks** (`ShellHub`, `store::decoded::Decoded`, `obs::LOG`, `obs::REGNO`,
//!    `events::Shown`, `events::unattended`, `events::resumed`, `sync::Schedule::fetched`,
//!    `Shared::connectivity_probe`) —
//!    never acquire any other lock, never perform blocking I/O (except `obs::LOG`), and never call
//!    out over JNI.

// Deep async futures (fetch_pages through traced and with_flow) nest
// deeper than the default 128 when the compiler proves them Send.
#![forbid(unsafe_code)]
#![recursion_limit = "256"]
#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::indexing_slicing,
        clippy::string_slice,
        clippy::panic
    )
)]
#![cfg_attr(
    test,
    allow(
        clippy::let_underscore_must_use,
        reason = "test setup and cleanup ignore results on purpose"
    )
)]

#[macro_use]
mod macros;

mod assistant;
mod community;
mod demo;
mod dev;
mod device;
mod docs;
mod events;
mod gmail;
mod guides;
mod host;
mod inspector;
mod mess_menu;
mod now;
pub mod obs;
mod otp;
mod pages;
mod remote;
mod runtime;
mod semester_choice;
mod session;
mod settings;
mod shell;
mod store;
mod sync;
mod teardown;
#[cfg(test)]
mod test_edge;
#[cfg(test)]
mod test_vtop;
mod transport;
mod vtop_recent;
mod web;

#[cfg(test)]
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use serde::Serialize;
use serde::de::DeserializeOwned;
use tracing::field::Empty;
use tracing::{Instrument, Span, info, info_span, warn};
use vmate_domain::client_config::page_scope;
use vmate_domain::foundations::secret::SecretString;
use vmate_domain::policy::page_state::PageId;
use vmate_domain::policy::problem::CoreError;
use vmate_domain::policy::queue::RunKey;
use vmate_domain::policy::settings_rows::Settings;
use vmate_domain::policy::source_plan::SecondaryPolicy;
use vtop_analytics::records::{Semester, Semesters};
use vtop_client::inputs::{Password, Username};
use vtop_client::spec::{self, PageSpec, Query};
use vtop_client::sync::RwLock;
use vtop_client::types::{PersistedVtopSession, SemesterData};
use vtop_client::{VtopClient, VtopError};

pub use events::{AppEvents, SecretBox, SecretError, UrlOpener};
pub use gmail::gmail_parse_client;
pub use host::{
    CookiePort, NetPort, PlatformCleanup, PlatformConfig, SecretOpen, SecretPort, SystemPort,
};
pub use inspector::LogView;
pub use inspector::history::activity_save;
pub use obs::log_event;
pub use otp::{
    OtpEntry, OtpEntryListener, otp_clipboard_candidate, otp_code_is_valid, otp_code_max_len,
    otp_lifetime_secs,
};
pub use pages::biometric_job::{
    BiometricProgress, BiometricStallNext, biometric_after_stall, biometric_backoff_secs,
};
pub use pages::gmail::gmail_otp;
pub use remote::backend::{LiveListener, LiveWatch};
pub use remote::consent::{ConsentAnswer, ConsentAsk};
pub use remote::edge::default_server;
pub use remote::keys::pair_code;
pub use settings::SettingsStore;
pub use shell::{ShellListener, ShellView, ShellWatch, shell_boot};
pub use store::account::{Opening, PasswordCipher, Sealing};
pub use store::fs::{FsPersistence, InMemoryFs};
pub use sync::{PageListener, PageWatch};
pub use transport::vtop_intermediate_ca;

const ACCOUNT: &str = "account.json";
const SESSION: &str = "session.json";
const SEMESTERS: &str = spec::SEMESTERS.file;
/// The semester the student picked; pages wait for it.
const SELECTED: &str = "semester.json";
/// Pages are cached per semester: `pages/<semester id>/<page>.json`.
const PAGES: &str = "pages";
/// The signed-in student's own files, forgotten (with every cached page) on sign-out and when
/// another account signs in over the saved one.
const STUDENT_FILES: [&str; 10] = [
    SEMESTERS,
    SELECTED,
    remote::forwarding::FILE,
    remote::forwarding::PROGRESS_FILE,
    pages::changes::FILE,
    remote::consent::FILE,
    demo::FILE,
    vtop_recent::FILE,
    remote::vitian::FILE,
    community::VOTES_FILE,
];
const ATTENDANCE: &str = spec::ATTENDANCE.file;
const TIMETABLE: &str = spec::TIMETABLE.file;
const CALENDAR: &str = spec::ACADEMIC_CALENDAR.file;
/// One course's class-by-class history: `attendance_detail/<course key>.json`.
const ATTENDANCE_DETAIL: &str = spec::FULL_ATTENDANCE.file;

/// Saved sign-in; on disk its password is sealed and whether VTOP rejected it is kept beside it
/// ([`store::account`]). In memory a rejected password is the session's
/// [`SessionPhase::PasswordRejected`].
#[derive(Clone)]
struct Account {
    username: String,
    /// Always there: a saved account without one (another phone's) is a
    /// [`store::account::Saved`], never an `Account`.
    password: SecretString,
    /// VTOP's registration number, saved at the first sign-in (the college email ends with it).
    registration_number: Option<String>,
}

/// Lifecycle of an installed VTOP session slot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SessionPhase {
    /// Normal session (signed in or restored cookies ready to validate/relogin).
    Active,
    /// VTOP accepted the password and is waiting for the emailed security OTP.
    AwaitingOtp {
        message: String,
        challenge_id: u64,
        /// When the current code was mailed (unix seconds): VTOP's time for it, else when the
        /// challenge began or the code was resent.
        sent_at: u64,
    },
    /// VTOP rejected the saved password; no automatic sign-in is tried again (repeated failures
    /// can lock the VTOP account) until the student signs in with a new one.
    PasswordRejected,
}

struct Session {
    client: VtopClient,
    /// The client's cookies: the shared store's (the web view's) once this session is installed.
    cookies: Arc<store::cookies::SessionCookies>,
    account: Account,
    /// Bumped on every sign-in, so concurrent fetches re-login once.
    logins: u64,
    phase: SessionPhase,
    /// Monotonic id for OTP challenges on this slot so stale submissions are rejected.
    next_challenge: u64,
    /// The OTP prompt every session shares ([`Shared::otp`]) and this session's id on it.
    otp: Arc<otp::Board>,
    otp_session: u64,
}

impl Session {
    /// A client for `account` whose hops go through `shared`'s routes.
    fn new(account: Account, shared: &Arc<Shared>) -> Result<Self, CoreError> {
        let username =
            Username::parse(&account.username).map_err(|_| CoreError::InvalidCredentials)?;
        let password = Password::parse(account.password.expose())
            .map_err(|_| CoreError::InvalidCredentials)?;
        let clock = shared.runtime.vtop_clock();
        let cookies = store::cookies::SessionCookies::new(clock.clone());
        let client = VtopClient::builder()
            .config(dev::vtop_config(shared))
            .transport(transport::current(shared)?)
            .cookie_store(cookies.clone())
            .clock(clock);
        Ok(Self {
            client: client.with_credentials(username, password)?,
            cookies,
            account,
            logins: 0,
            phase: SessionPhase::Active,
            next_challenge: 0,
            otp: shared.otp.clone(),
            otp_session: shared.otp.session(),
        })
    }

    #[cfg(test)]
    pub(crate) fn for_test(client: VtopClient, account: Account) -> Self {
        let otp = Arc::new(otp::Board::default());
        Self {
            client,
            cookies: store::cookies::SessionCookies::new(Arc::new(vtop_client::SystemClock)),
            account,
            logins: 0,
            phase: SessionPhase::Active,
            next_challenge: 0,
            otp_session: otp.session(),
            otp,
        }
    }

    /// The session as saved: `rejected` when VTOP had rejected its password.
    fn rejected(mut self, rejected: bool) -> Self {
        if rejected {
            self.phase = SessionPhase::PasswordRejected;
        }
        self
    }

    pub(crate) fn is_awaiting_otp(&self) -> bool {
        matches!(self.phase, SessionPhase::AwaitingOtp { .. })
    }

    pub(crate) fn otp_message(&self) -> Option<&str> {
        match &self.phase {
            SessionPhase::AwaitingOtp { message, .. } => Some(message.as_str()),
            _ => None,
        }
    }

    pub(crate) fn is_password_rejected(&self) -> bool {
        matches!(self.phase, SessionPhase::PasswordRejected)
    }

    /// VTOP wants the code it mailed at `sent_at` (unix seconds).
    pub(crate) fn begin_otp(&mut self, message: String, sent_at: u64) -> u64 {
        self.next_challenge = self.next_challenge.saturating_add(1);
        let challenge_id = self.next_challenge;
        self.otp.challenged(self.otp_session, &message, sent_at);
        self.phase = SessionPhase::AwaitingOtp {
            message,
            challenge_id,
            sent_at,
        };
        challenge_id
    }

    /// VTOP mailed a new code for the same challenge at `at` (unix seconds): an open prompt
    /// shows when, so auto-fill waits for that mail.
    pub(crate) fn otp_resent(&mut self, at: u64) {
        if let SessionPhase::AwaitingOtp {
            message, sent_at, ..
        } = &mut self.phase
        {
            *sent_at = at;
            self.otp.challenged(self.otp_session, message, at);
        }
    }

    /// When the pending challenge's code was mailed (unix seconds); None with none pending.
    pub(crate) fn otp_sent_at(&self) -> Option<u64> {
        match self.phase {
            SessionPhase::AwaitingOtp { sent_at, .. } => Some(sent_at),
            _ => None,
        }
    }

    /// The pending challenge's text and when its code was mailed.
    pub(crate) fn otp_challenge(&self) -> Option<(&str, u64)> {
        match &self.phase {
            SessionPhase::AwaitingOtp {
                message, sent_at, ..
            } => Some((message.as_str(), *sent_at)),
            _ => None,
        }
    }

    pub(crate) fn mark_signed_in(&mut self) {
        self.phase = SessionPhase::Active;
        self.logins = self.logins.saturating_add(1);
        self.otp.close(self.otp_session);
    }

    pub(crate) fn mark_password_rejected(&mut self) {
        vtop_client::session::CookieStore::clear(self.cookies.as_ref());
        self.phase = SessionPhase::PasswordRejected;
        self.otp.close(self.otp_session);
    }

    /// Starts over on a fresh client with no cookies (the shared store's go too): no
    /// half-finished login, cookies, CSRF token or OTP wait. A rejected password stays rejected.
    fn restart(&mut self, shared: &Arc<Shared>) -> Result<(), CoreError> {
        let fresh = Self::new(self.account.clone(), shared)?.rejected(self.is_password_rejected());
        fresh.cookies.activate(&shared.cookies, true);
        self.client = fresh.client;
        self.cookies = fresh.cookies;
        self.phase = fresh.phase;
        // An open prompt stays: a fresh sign-in under it follows, or the caller closes it.
        self.otp.touch();
        Ok(())
    }
}

type Slot = RwLock<Session>;

/// Who [`Core`] is signed in as. `username` is the session's account's (fixed for a slot but
/// for Developer's in-place change, [`Core::rename_student`]), so the [`AccountStatus`] names
/// the installed student without asking the session's lock.
enum Signed {
    Out,
    /// An account is saved but the Keystore didn't open its password when the core opened:
    /// [`Core::current`] opens it again, so a Keystore hiccup doesn't sign the student out.
    Locked {
        username: String,
    },
    In {
        slot: Arc<Slot>,
        username: String,
    },
}

/// Cached result of the lightweight live-internet reachability check (`generate_204`).
#[derive(Clone, Copy)]
struct ConnectivityCheck {
    reachable: bool,
    checked_at: i64,
}

const CONNECTIVITY_PROBE_URL: &str = "https://connectivitycheck.gstatic.com/generate_204";
const CONNECTIVITY_PROBE_TIMEOUT_MS: u64 = 3_000;
const CONNECTIVITY_PROBE_CACHE_SECS: i64 = 30;

/// The core's state that every VTOP client shares: the route plan, cookie consent, the
/// Developer config and what the app handed over in [`Core::new`]. Each client's transport
/// ([`remote::route::Routed`]) holds the same `Arc`. The platform's pieces are optional only so
/// host tests can leave out what they don't use; the app always sets every one.
#[derive(Default)]
struct Shared {
    route: Mutex<remote::route::State>,
    /// When set (e.g. PWA), every VTOP hop goes exclusively through this proxy origin with no
    /// Direct fallback or 5-minute skip.
    proxy_only_origin: Option<String>,
    /// Cached result of [`Core::internet_reachable`] so burst failures probe at most once per 30 s.
    connectivity_probe: Mutex<Option<ConnectivityCheck>>,
    /// The server's client and its JWT.
    backend: Mutex<remote::backend::State>,
    /// Runtime feature flags and live `access:check` subscription ([`remote::access`]).
    access: Mutex<remote::access::State>,
    /// Lock-free snapshot of active [`vmate_domain::shell::FeatureFlags`].
    features: remote::access::FeatureFlagsCell,
    /// Evaluated remote client config and its live `config:status` watch ([`remote::config`]).
    client_config: Mutex<remote::config::State>,
    /// This build's version code, name and install channel, for the client config.
    client_runtime: vmate_domain::client_config::ClientRuntimeInfo,
    /// Pure-RAM temporary demo preview: zero disk writes, leaves real
    /// credentials and cached files untouched.
    demo_preview: Mutex<Option<demo::DemoPreview>>,
    /// One identity fetch at a time ([`remote::backend`]): a refresh token works once.
    identity_turn: futures::lock::Mutex<()>,
    /// Serialises `consent.json` disk writes outside [`Shared::consent`] (Level 3 → Level 5).
    consent_write: Mutex<()>,
    consent: Mutex<remote::consent::State>,
    /// Connected apps' session requests and how far each got ([`remote::handover`]).
    handover: Mutex<vmate_domain::policy::handover_board::Board>,
    /// One registration-number sheet at a time, and the flow that last said "Not now"
    /// ([`remote::regno`]).
    regno_ask: futures::lock::Mutex<Option<String>>,
    dev: Option<vmate_domain::dev::DevConfig>,
    /// Without one (host tests), vtop-client's own.
    http: Option<Arc<dyn vtop_client::client::Transport>>,
    /// The shared cookie store and which session's cookies it holds.
    cookies: store::cookies::Shared,
    convex: Option<Arc<dyn convex_client::ConvexNetwork>>,
    /// Routes handle-ID Convex WebSocket callbacks from [`Core::ws_on_open`]/`ws_on_text`/`ws_on_closed`.
    ws: Arc<host::WsHub>,
    proof: Option<Arc<dyn remote::account_proof::ProofNetwork>>,
    /// This phone's name on the server; `vitapmate` when none was given.
    label: Option<String>,
    /// Without one (host tests), the password is saved as it is.
    cipher: Option<Arc<dyn PasswordCipher>>,
    /// The OTP prompt and the calls waiting on it.
    otp: Arc<otp::Board>,
    secrets: Option<Arc<dyn SecretBox>>,
    #[cfg_attr(
        target_arch = "wasm32",
        expect(
            dead_code,
            reason = "browser Gmail OAuth loopback redirect is disabled on wasm32"
        )
    )]
    urls: Option<Arc<dyn UrlOpener>>,
    system: Option<Arc<dyn SystemPort>>,
    /// Gmail BYOK account cache and operation serializer (`gmail.rs`).
    gmail: Mutex<gmail::State>,
    gmail_lock: futures::lock::Mutex<()>,
    /// The VITian-AP backup's session, open sign-in and source plan (`remote/vitian.rs`).
    vitian: Mutex<remote::vitian::State>,
    /// Skipped biometric days per `(student, semester)` (`pages/biometric_job.rs`).
    biometric_skipped: Mutex<pages::biometric_job::Skipped>,
    /// This core's file locks and its copy of `device.json`.
    locks: store::Locks,
    /// Filesystem port for store, decoded cache and settings (`RealFs` in production,
    /// `InMemoryFs` in deterministic tests).
    fs: store::fs::Fs,
    /// The semester list, the pick and pages, kept decoded ([`store::decoded`]).
    decoded: store::decoded::Decoded,
    /// The password last sealed or opened ([`store::account`]).
    sealed: store::account::Sealed,
    /// Who hears [`AccountStatus`] changes, and what it heard last.
    account_watch: Mutex<store::account::Watch>,
    /// Bumped on every slot/account write so `account_changed` can read L2 `Core::slot` outside
    /// L5 `account_watch` without ever publishing a stale status over a newer transition.
    account_epoch: AtomicU64,
    /// Serialises `docs/` disk writes outside [`Shared::docs`] (Level 3 → Level 5).
    docs_write: Mutex<()>,
    /// The Docs index and download folder bookkeeping (`docs/`).
    docs: Mutex<docs::State>,
    /// App-wide event pushes and `app_shown` state (same `Arc` as `Core::events`).
    events: Arc<events::Events>,
    /// The core's executor and clock (same `Arc` as `Core::schedule.runtime`).
    runtime: Arc<runtime::Runtime>,
    /// Current app settings (same `Arc` as `Core::settings`), for consent timeouts and tunables.
    settings: Option<Arc<SettingsStore>>,
    /// The server account proofs are held to, and its roots, in place of VTOP's.
    #[cfg(all(test, feature = "proof"))]
    proof_target: Mutex<Option<(String, Vec<vtop_proof::CertificateDer<'static>>)>>,
    /// Answers [`Core::page`] in place of VTOP: spec name and argument values to its JSON.
    #[cfg(test)]
    test_pages: Option<TestPages>,
}

#[cfg(test)]
type TestPages = Arc<
    dyn Fn(
            &'static str,
            Vec<String>,
        ) -> futures::future::BoxFuture<'static, Result<serde_json::Value, CoreError>>
        + Send
        + Sync,
>;

impl Shared {
    /// Constructs a `Shared` with zero spawned runtime threads, wired directly to `fs` and
    /// `runtime` for deterministic single-threaded tests.
    #[cfg(test)]
    fn for_sim(fs: Arc<dyn store::fs::FileSystem>, runtime: Arc<runtime::Runtime>) -> Self {
        Self {
            route: Mutex::default(),
            proxy_only_origin: None,
            connectivity_probe: Mutex::default(),
            backend: Mutex::default(),
            access: Mutex::default(),
            features: remote::access::FeatureFlagsCell::default(),
            client_config: Mutex::default(),
            client_runtime: vmate_domain::client_config::ClientRuntimeInfo::default(),
            demo_preview: Mutex::default(),
            identity_turn: futures::lock::Mutex::default(),
            consent_write: Mutex::default(),
            consent: Mutex::default(),
            handover: Mutex::default(),
            regno_ask: futures::lock::Mutex::default(),
            dev: None,
            http: None,
            cookies: store::cookies::Shared::default(),
            convex: None,
            ws: Arc::default(),
            proof: None,
            label: None,
            cipher: None,
            otp: Arc::default(),
            secrets: None,
            urls: None,
            system: None,
            gmail: Mutex::default(),
            gmail_lock: futures::lock::Mutex::default(),
            vitian: Mutex::default(),
            biometric_skipped: Mutex::default(),
            locks: store::Locks::default(),
            fs: store::fs::Fs::new(fs),
            decoded: store::decoded::Decoded::default(),
            sealed: store::account::Sealed::default(),
            account_watch: Mutex::default(),
            account_epoch: AtomicU64::new(0),
            docs_write: Mutex::default(),
            docs: Mutex::default(),
            events: Arc::default(),
            runtime,
            settings: None,
            #[cfg(feature = "proof")]
            proof_target: Mutex::default(),
            test_pages: None,
        }
    }

    fn from_platform(
        config: PlatformConfig,
        net: Arc<dyn NetPort>,
        cookies: Arc<dyn CookiePort>,
        secrets: Arc<dyn SecretPort>,
        system: Arc<dyn SystemPort>,
        data_dir: PathBuf,
    ) -> Self {
        Self::from_platform_with_fs(
            config,
            net,
            cookies,
            secrets,
            system,
            data_dir,
            store::fs::Fs::default(),
        )
    }

    fn from_platform_with_fs(
        config: PlatformConfig,
        net: Arc<dyn NetPort>,
        cookies: Arc<dyn CookiePort>,
        secrets: Arc<dyn SecretPort>,
        system: Arc<dyn SystemPort>,
        data_dir: PathBuf,
        fs: store::fs::Fs,
    ) -> Self {
        let dev = &config.dev;
        let proxy_only_origin = config
            .proxy_only_origin
            .map(|origin| origin.trim().trim_end_matches('/').to_owned())
            .filter(|origin| !origin.is_empty());
        info!(
            session_reuse_minutes = dev.session_reuse_minutes,
            request_timeout_s = dev.request_timeout_s,
            debuggable = dev.debuggable,
            clock_shift_min = dev.clock_shift_min,
            proxy_only = proxy_only_origin.is_some(),
            "platform: foreign"
        );
        let ws = Arc::new(host::WsHub::default());
        Self {
            proxy_only_origin,
            client_runtime: vmate_domain::client_config::ClientRuntimeInfo {
                app_build: config.app_version_code,
                app_version: config.app_version_name,
                install_channel: config.install_channel,
            },
            dev: Some(config.dev),
            http: Some(Arc::new(transport::NetTransport(net.clone()))),
            cookies: store::cookies::Shared::new(cookies),
            convex: Some(host::convex_network(net.clone(), ws.clone())),
            ws,
            proof: Some(host::proof_network(net, system.clone())),
            label: Some(config.device_label.trim().chars().take(64).collect()),
            cipher: Some(host::password_cipher(secrets.clone())),
            secrets: Some(host::secret_box_with_fs(secrets, data_dir, fs.clone())),
            urls: Some(host::url_opener(system.clone())),
            system: Some(system),
            fs,
            ..Self::default()
        }
    }
}

pub struct Core {
    dir: PathBuf,
    /// The change inbox, which Android may clear (see [`Core::at`]).
    cache: PathBuf,
    slot: Mutex<Signed>,
    shared: Arc<Shared>,
    schedule: sync::Schedule,
    events: Arc<events::Events>,
    settings: Arc<SettingsStore>,
    /// The semester choice, sync health and class histories.
    sync: sync::SyncState,
    /// This core, for VTOP requests that outlive their caller in the fetch queue ([`Core::page`]);
    /// unset on a host test's core that isn't [`Core::into_arc`]'s, which then asks VTOP inline.
    me: std::sync::OnceLock<std::sync::Weak<Core>>,
    phase: teardown::Phase,
}

/// Every call takes the caller's flow id first; its span logs `ms` and
/// `outcome` on close.
impl Core {
    /// Opens the cache in `data_dir`, the change inbox in `cache_dir`, and
    /// restores the saved session, reaching the world through the 4 platform ports.
    #[expect(
        clippy::too_many_arguments,
        reason = "flat constructor avoids callback-bearing structs across FFI"
    )]
    pub fn new(
        flow: String,
        data_dir: String,
        cache_dir: String,
        config: PlatformConfig,
        net: Arc<dyn NetPort>,
        cookies: Arc<dyn CookiePort>,
        secrets: Arc<dyn SecretPort>,
        system: Arc<dyn SystemPort>,
    ) -> Result<Arc<Self>, CoreError> {
        let shared = Shared::from_platform(
            config,
            net,
            cookies,
            secrets,
            system,
            PathBuf::from(&data_dir),
        );
        Self::open(flow, data_dir, cache_dir, shared)
    }

    /// Like [`Core::new`], backed by a caller-owned [`InMemoryFs`] (e.g. hydrated from IndexedDB
    /// with an [`FsPersistence`] hook on `wasm32`). All store, settings, and sealed-secret I/O
    /// routes through `fs`.
    #[expect(
        clippy::too_many_arguments,
        reason = "flat constructor avoids callback-bearing structs across FFI"
    )]
    pub fn new_with_fs(
        flow: String,
        data_dir: String,
        cache_dir: String,
        config: PlatformConfig,
        net: Arc<dyn NetPort>,
        cookies: Arc<dyn CookiePort>,
        secrets: Arc<dyn SecretPort>,
        system: Arc<dyn SystemPort>,
        fs: Arc<InMemoryFs>,
    ) -> Result<Arc<Self>, CoreError> {
        let settings = SettingsStore::open_with_fs(PathBuf::from(&data_dir), fs.clone());
        let shared = Shared::from_platform_with_fs(
            config,
            net,
            cookies,
            secrets,
            system,
            PathBuf::from(&data_dir),
            store::fs::Fs::new(fs),
        );
        Self::open_with_settings(flow, data_dir, cache_dir, shared, settings)
    }

    /// This core's [`SettingsStore`] handle (sharing the same backing filesystem and shell hub).
    pub fn settings_store(&self) -> Arc<SettingsStore> {
        self.settings.clone()
    }

    /// The cached semester list with the selected one, if a list was fetched.
    pub fn cached_semesters(&self, flow: String) -> Option<Semesters> {
        traced_sync("cached_semesters", &flow, || {
            Ok(self
                .read_kept::<SemesterData>(SEMESTERS)
                .map(|list| self.semesters(list)))
        })
        .ok()
        .flatten()
    }

    /// Fetches the semester list from VTOP (newest first) and caches it.
    pub async fn fetch_semesters(&self, flow: String) -> Result<Semesters, CoreError> {
        traced("fetch_semesters", &flow, async {
            let list: SemesterData = self.page(&spec::SEMESTERS, None, &[]).await?;
            if list.semesters.is_empty() {
                return Err(VtopError::ParseError("VTOP lists no semesters".into()).into());
            }
            self.write(SEMESTERS, &list);
            info!(semesters = list.semesters.len(), "semesters");
            Ok(self.semesters(list))
        })
        .await
    }

    /// Picks the semester every page is fetched and cached for, until the
    /// student picks another. It must be in the cached list.
    pub fn select_semester(&self, flow: String, id: String) -> Result<(), CoreError> {
        traced_sync("select_semester", &flow, || {
            if !self
                .read_kept_arc::<SemesterData>(SEMESTERS)
                .is_some_and(|list| list.semesters.iter().any(|semester| semester.id == id))
            {
                return Err(CoreError::Other {
                    reason:
                        "That semester isn't available anymore. Refresh your semesters and try again."
                            .into(),
                });
            }
            self.try_write(SELECTED, &id)?;
            info!(semester = %id, "semester selected");
            Ok(())
        })
    }
}

impl Core {
    /// [`Core::new`] on `shared` (host tests leave the platform out).
    fn open(
        flow: String,
        data_dir: String,
        cache_dir: String,
        shared: Shared,
    ) -> Result<Arc<Self>, CoreError> {
        let settings = SettingsStore::open(data_dir.clone());
        Self::open_with_settings(flow, data_dir, cache_dir, shared, settings)
    }

    fn open_with_settings(
        flow: String,
        data_dir: String,
        cache_dir: String,
        mut shared: Shared,
        settings: Arc<SettingsStore>,
    ) -> Result<Arc<Self>, CoreError> {
        obs::obs_init(cache_dir.clone());
        let shift_ms = shared
            .dev
            .as_ref()
            .map_or(0, |dev| dev.clock_shift_min * 60_000);
        let runtime = Arc::new(runtime::Runtime::new(runtime::platform_clock(shift_ms)));
        let (events, schedule) = events::wired_on(runtime.clone(), settings.clone());
        shared.events = events.clone();
        shared.otp.set_listener(events.shell.otp_listener());
        shared.runtime = runtime;
        shared.settings = Some(settings.clone());
        let shared = Arc::new(shared);
        let phase = teardown::Phase::for_shared(&shared);
        let core = Self {
            dir: PathBuf::from(data_dir),
            cache: PathBuf::from(cache_dir),
            slot: Mutex::new(Signed::Out),
            shared,
            schedule,
            events,
            settings,
            sync: sync::SyncState::default(),
            me: std::sync::OnceLock::new(),
            phase,
        };
        traced_sync("new", &flow, || {
            core.shared.fs.create_dir_all(&core.dir)?;
            core.shared.fs.create_dir_all(&core.cache)?;
            core.sweep_temporary();
            remote::route::load(&core);
            remote::consent::load(&core);
            remote::access::init(&core);
            remote::config::init(&core);
            core.upgrade_account();
            let signed = core.restore_saved()?;
            *core.slot.lock().unwrap_or_else(PoisonError::into_inner) = signed;
            core.watch_account();
            core.push_unseen();
            core.push_docs();
            core.push_gmail();
            core.push_forwarding();
            Ok(())
        })?;
        let core = core.into_arc();
        remote::config::start(&core);
        Ok(core)
    }

    /// This core in an `Arc` that its queued VTOP requests hold on to.
    fn into_arc(self) -> Arc<Self> {
        let core = Arc::new(self);
        #[expect(clippy::let_underscore_must_use, reason = "a new core's cell is empty")]
        let _ = core.me.set(Arc::downgrade(&core));
        core
    }

    /// Prepares the saved account's session from disk (`SecretPort::open` runs here, outside
    /// `self.slot`), returning the new `Signed` state and any cookie-activation work to run after
    /// installing it.
    fn prepare_restore_saved(
        &self,
    ) -> Result<(Signed, Option<session::PendingCookieRestore>), CoreError> {
        let Some(saved) = self.read_account() else {
            return Ok((Signed::Out, None));
        };
        let rejected = saved.rejected;
        let account = match saved.password {
            store::account::SavedPassword::Locked => {
                return Ok((
                    Signed::Locked {
                        username: saved.username,
                    },
                    None,
                ));
            }
            store::account::SavedPassword::Gone => return Ok((Signed::Out, None)),
            store::account::SavedPassword::Open(_) => saved.usable(),
        };
        let Some(mut account) = account else {
            return Ok((Signed::Out, None));
        };
        // An account saved before it kept the regno: this student's saved session has the one
        // VTOP gave. Only in memory here; `Core::keep_regno` saves it after the next VTOP call.
        if account.registration_number.is_none() {
            account.registration_number = self
                .read::<PersistedVtopSession>(SESSION)
                .filter(|saved| saved.username.eq_ignore_ascii_case(&account.username))
                .and_then(|saved| saved.registration_number);
        }
        let session = Session::new(account, &self.shared)?.rejected(rejected);
        let saved = self
            .read::<PersistedVtopSession>(SESSION)
            .filter(|saved| dev::reusable(&self.shared, saved));
        let pending = self.restore_client_only(&session, saved);
        Ok((
            Signed::In {
                username: session.account.username.clone(),
                slot: Arc::new(RwLock::new(session)),
            },
            Some(pending),
        ))
    }

    /// The saved account's session, restored at startup; no password (another phone's, or the key
    /// is gone): signed out.
    fn restore_saved(&self) -> Result<Signed, CoreError> {
        let (signed, pending) = self.prepare_restore_saved()?;
        if let Some(pending) = pending {
            self.finish_restore_cookies(pending);
        }
        Ok(signed)
    }

    /// A core on `dir` (its cache folder too), signed out, with no platform.
    #[cfg(test)]
    fn for_test(dir: impl Into<PathBuf>) -> Self {
        Self::for_test_on(dir, Shared::default())
    }

    /// [`Core::for_test`] with the platform pieces set in `shared`.
    #[cfg(test)]
    fn for_test_on(dir: impl Into<PathBuf>, mut shared: Shared) -> Self {
        let dir = dir.into();
        let settings = SettingsStore::open(dir.to_string_lossy().into_owned());
        let (events, schedule) = events::wired(settings.clone());
        shared.events = events.clone();
        shared.otp.set_listener(events.shell.otp_listener());
        shared.runtime = schedule.runtime.clone();
        shared.settings = Some(settings.clone());
        let all = vmate_domain::shell::FeatureFlags::all_enabled();
        shared.features.store(all);
        events.shell.set_features(all);
        let shared = Arc::new(shared);
        let phase = teardown::Phase::for_shared(&shared);
        Self {
            cache: dir.clone(),
            dir,
            slot: Mutex::new(Signed::Out),
            shared,
            schedule,
            events,
            settings,
            sync: sync::SyncState::default(),
            me: std::sync::OnceLock::new(),
            phase,
        }
    }

    /// [`Core::for_test_on`] with a test [`runtime::Clock`] on `schedule` and `shared.runtime`.
    #[cfg(test)]
    fn for_test_with_clock(
        dir: impl Into<PathBuf>,
        mut shared: Shared,
        clock: Arc<dyn runtime::Clock>,
    ) -> Self {
        let dir = dir.into();
        let settings = SettingsStore::open(dir.to_string_lossy().into_owned());
        let runtime = Arc::new(runtime::Runtime::new(clock));
        let (events, schedule) = events::wired_on(runtime.clone(), settings.clone());
        shared.events = events.clone();
        shared.otp.set_listener(events.shell.otp_listener());
        shared.runtime = runtime;
        shared.settings = Some(settings.clone());
        let all = vmate_domain::shell::FeatureFlags::all_enabled();
        shared.features.store(all);
        events.shell.set_features(all);
        let shared = Arc::new(shared);
        let phase = teardown::Phase::for_shared(&shared);
        Self {
            cache: dir.clone(),
            dir,
            slot: Mutex::new(Signed::Out),
            shared,
            schedule,
            events,
            settings,
            sync: sync::SyncState::default(),
            me: std::sync::OnceLock::new(),
            phase,
        }
    }

    /// Boots a full [`Core`] over an arbitrary [`store::fs::FileSystem`] and [`runtime::Runtime`]
    /// without touching process-global `obs` or `SettingsStore` registries.
    #[cfg(test)]
    fn open_with_fs_and_runtime(
        dir: impl Into<PathBuf>,
        cache: impl Into<PathBuf>,
        fs: Arc<dyn store::fs::FileSystem>,
        runtime: Arc<runtime::Runtime>,
        mut shared: Shared,
    ) -> Result<Arc<Self>, CoreError> {
        let dir = dir.into();
        let cache = cache.into();
        let settings = SettingsStore::open_with_fs(dir.clone(), fs.clone());
        let (events, schedule) = events::wired_on(runtime.clone(), settings.clone());
        shared.fs = store::fs::Fs::new(fs);
        shared.events = events.clone();
        shared.otp.set_listener(events.shell.otp_listener());
        shared.runtime = runtime;
        shared.settings = Some(settings.clone());
        let all = vmate_domain::shell::FeatureFlags::all_enabled();
        shared.features.store(all);
        events.shell.set_features(all);
        let shared = Arc::new(shared);
        let phase = teardown::Phase::for_shared(&shared);
        let core = Self {
            dir,
            cache,
            slot: Mutex::new(Signed::Out),
            shared,
            schedule,
            events,
            settings,
            sync: sync::SyncState::default(),
            me: std::sync::OnceLock::new(),
            phase,
        };
        core.shared.fs.create_dir_all(&core.dir)?;
        core.shared.fs.create_dir_all(&core.cache)?;
        core.sweep_temporary();
        remote::route::load(&core);
        remote::consent::load(&core);
        remote::access::init(&core);
        remote::config::init(&core);
        core.upgrade_account();
        let signed = core.restore_saved()?;
        *core.slot.lock().unwrap_or_else(PoisonError::into_inner) = signed;
        core.watch_account();
        core.push_unseen();
        core.push_docs();
        core.push_gmail();
        core.push_forwarding();
        let core = core.into_arc();
        remote::config::start(&core);
        Ok(core)
    }

    /// Deterministic single-threaded [`Core`] over [`store::fs::InMemoryFs`] and a zero-thread
    /// simulated [`runtime::Runtime`], suitable for crash/restart and corruption tests.
    #[cfg(test)]
    fn open_simulated(
        dir: impl Into<PathBuf>,
        fs: Arc<InMemoryFs>,
        clock: Arc<runtime::ManualClock>,
    ) -> Result<Arc<Self>, CoreError> {
        let dir = dir.into();
        let runtime = Arc::new(runtime::Runtime::simulated(clock));
        let fs_dyn: Arc<dyn store::fs::FileSystem> = fs;
        let shared = Shared::for_sim(fs_dyn.clone(), runtime.clone());
        Self::open_with_fs_and_runtime(dir.clone(), dir, fs_dyn, runtime, shared)
    }

    /// Current app settings from [`SettingsStore`].
    pub(crate) fn settings(&self) -> Settings {
        self.settings.get()
    }

    /// Active runtime feature flags (lock-free read).
    pub(crate) fn feature_flags(&self) -> vmate_domain::shell::FeatureFlags {
        self.shared.features.load()
    }

    #[cfg(test)]
    pub(crate) fn set_feature_flags_for_test(&self, flags: vmate_domain::shell::FeatureFlags) {
        self.apply_feature_flags(flags);
    }

    /// Makes `session` the signed-in one, in its own slot.
    fn install(&self, session: Session) -> Arc<Slot> {
        let username = session.account.username.clone();
        let slot = Arc::new(RwLock::new(session));
        self.put(Signed::In {
            slot: slot.clone(),
            username,
        });
        slot
    }

    /// Drops the signed-in session (a sign-out).
    fn uninstall(&self) {
        self.put(Signed::Out);
    }

    fn put(&self, signed: Signed) {
        *self.slot.lock().unwrap_or_else(PoisonError::into_inner) = signed;
        self.shared.account_epoch.fetch_add(1, Ordering::Release);
        // The last session's prompt (and the calls waiting on it) end with it.
        self.shared.otp.close_all();
        self.shared.identity_may_have_changed();
        self.account_changed();
    }

    /// Whether an account is signed in (its password perhaps not opened yet).
    fn has_account(&self) -> bool {
        !matches!(
            *self.slot.lock().unwrap_or_else(PoisonError::into_inner),
            Signed::Out
        )
    }

    /// The signed-in session. A password the Keystore didn't open at start is opened again here
    /// outside `self.slot` (never holding a mutex across Keystore or CookiePort JNI calls); when
    /// it turns out gone, the student hears they are signed out.
    fn current(&self) -> Result<Arc<Slot>, CoreError> {
        let locked_user = {
            let signed = self.slot.lock().unwrap_or_else(PoisonError::into_inner);
            match &*signed {
                Signed::In { slot, .. } => return Ok(slot.clone()),
                Signed::Out => return Err(CoreError::NotSignedIn),
                Signed::Locked { username } => username.clone(),
            }
        };
        let (restored, pending) = self.prepare_restore_saved().unwrap_or_else(|error| {
            warn!(%error, "saved account not restored");
            (Signed::Out, None)
        });
        // Hold the brand-new slot's async write lock before publishing it so concurrent callers
        // wait until shared cookie activation completes outside `self.slot`.
        let new_slot = match &restored {
            Signed::In { slot, .. } => Some(slot.clone()),
            Signed::Locked { .. } | Signed::Out => None,
        };
        let hold = new_slot.as_ref().and_then(|slot| slot.try_write());
        let (current, installed, changed) = {
            let mut signed = self.slot.lock().unwrap_or_else(PoisonError::into_inner);
            let still_locked = matches!(
                &*signed,
                Signed::Locked { username } if username == &locked_user
            );
            let mut installed = false;
            let mut changed = false;
            if still_locked {
                if matches!(restored, Signed::In { .. }) {
                    info!("saved password opened on a later try");
                    installed = true;
                    changed = true;
                } else if matches!(restored, Signed::Out) {
                    changed = true;
                }
                *signed = restored;
                if changed {
                    self.shared.account_epoch.fetch_add(1, Ordering::Release);
                }
            }
            let current = match &*signed {
                Signed::In { slot, .. } => Ok(slot.clone()),
                Signed::Locked { .. } => Err(CoreError::PasswordLocked),
                Signed::Out => Err(CoreError::NotSignedIn),
            };
            (current, installed, changed)
        };
        if installed && let Some(pending) = pending {
            self.finish_restore_cookies(pending);
        }
        drop(hold);
        // Outside the slot's lock: the status reads it.
        if changed {
            self.account_changed();
        }
        current
    }

    /// Acquires `locks.account` iff `slot` is still the active signed-in session, preserving
    /// strict L2 (`self.slot`) → L3 (`locks.account`) lock order, then releases `self.slot`
    /// immediately so no disk I/O runs while holding `self.slot`.
    fn lock_account_if_current(&self, slot: &Arc<Slot>) -> Option<store::account::AccountFile<'_>> {
        let signed = self.slot.lock().unwrap_or_else(PoisonError::into_inner);
        let matches =
            matches!(&*signed, Signed::In { slot: current, .. } if Arc::ptr_eq(current, slot));
        if !matches {
            return None;
        }
        let file = self.lock_account();
        drop(signed);
        Some(file)
    }

    /// Acquires `locks.forwarding` iff `slot` is still the active signed-in session, preserving
    /// strict L2 (`self.slot`) → L3 (`locks.forwarding`) lock order, then releases `self.slot`
    /// immediately so no disk I/O runs while holding `self.slot`.
    fn lock_forwarding_if_current(
        &self,
        slot: &Arc<Slot>,
    ) -> Option<std::sync::MutexGuard<'_, ()>> {
        let signed = self.slot.lock().unwrap_or_else(PoisonError::into_inner);
        let matches =
            matches!(&*signed, Signed::In { slot: current, .. } if Arc::ptr_eq(current, slot));
        if !matches {
            return None;
        }
        let guard = self
            .shared
            .locks
            .forwarding
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        drop(signed);
        Some(guard)
    }

    /// The signed-in student's username (their password perhaps not opened yet); None signed out.
    fn student(&self) -> Option<String> {
        match &*self.slot.lock().unwrap_or_else(PoisonError::into_inner) {
            Signed::Out => None,
            Signed::Locked { username } | Signed::In { username, .. } => Some(username.clone()),
        }
    }

    /// `slot`'s account took `username` in place (Developer → Set credentials).
    fn rename_student(&self, slot: &Arc<Slot>, username: &str) {
        if let Signed::In {
            slot: current,
            username: named,
        } = &mut *self.slot.lock().unwrap_or_else(PoisonError::into_inner)
            && Arc::ptr_eq(current, slot)
        {
            username.clone_into(named);
            self.shared.account_epoch.fetch_add(1, Ordering::Release);
        }
    }

    /// Whether `slot` is still the signed-in one (not signed out meanwhile).
    fn is_current(&self, slot: &Arc<Slot>) -> bool {
        self.current()
            .is_ok_and(|current| Arc::ptr_eq(&current, slot))
    }

    /// Page `spec` of the selected semester, fetched and cached at `file` (by default the
    /// spec's) under that semester.
    async fn fetch<T: Serialize + DeserializeOwned + Clone + Send + Sync + 'static>(
        &self,
        spec: &'static PageSpec<T>,
        file: Option<&str>,
        args: &[(&str, &str)],
    ) -> Result<T, CoreError> {
        self.fetch_as(None, spec, file, args).await
    }

    /// [`Core::fetch`] queued under `key` (a page's own [`RunKey`]) when given, else under
    /// [`Core::request_key`].
    async fn fetch_as<T: Serialize + DeserializeOwned + Clone + Send + Sync + 'static>(
        &self,
        key: Option<RunKey>,
        spec: &'static PageSpec<T>,
        file: Option<&str>,
        args: &[(&str, &str)],
    ) -> Result<T, CoreError> {
        self.current()?; // Signed out wins over no pick.
        let semester = self.semester_of("")?;
        let path = format!("{PAGES}/{semester}/{}", file.unwrap_or(spec.file));
        self.saved_as(key, spec, Some(&semester), args, Some(path))
            .await
    }

    /// Page `spec` of `semester` (empty: the selected one), fetched and cached under it. One
    /// not selected queues under `page`'s key for it, the key its page watch waits on.
    async fn fetch_in<T: Serialize + DeserializeOwned + Clone + Send + Sync + 'static>(
        &self,
        page: PageId,
        spec: &'static PageSpec<T>,
        semester: &str,
    ) -> Result<T, CoreError> {
        if semester.is_empty() {
            return self.fetch(spec, None, &[]).await;
        }
        self.current()?;
        let semester = self.semester_of(semester)?;
        let path = format!("{PAGES}/{semester}/{}", spec.file);
        let key = self.run_key(page, semester.as_str());
        self.saved_as(Some(key), spec, Some(&semester), &[], Some(path))
            .await
    }

    /// `requested` when VTOP lists it, else (when empty) the selected semester.
    fn semester_of(&self, requested: &str) -> Result<String, CoreError> {
        let list = self
            .read_kept::<SemesterData>(SEMESTERS)
            .ok_or(CoreError::SemesterNeeded)?;
        if requested.is_empty() {
            return self.pick(&list).ok_or(CoreError::SemesterNeeded);
        }
        if list
            .semesters
            .iter()
            .any(|semester| semester.id == requested)
        {
            Ok(requested.to_owned())
        } else {
            Err(CoreError::Other {
                reason:
                    "That semester isn't available anymore. Refresh your semesters and try again."
                        .into(),
            })
        }
    }

    /// Page `spec` from VTOP (or demo data); not cached.
    async fn page<T: Serialize + DeserializeOwned + Clone + Send + Sync + 'static>(
        &self,
        spec: &'static PageSpec<T>,
        semester: Option<&str>,
        args: &[(&str, &str)],
    ) -> Result<T, CoreError> {
        self.saved(spec, semester, args, None).await
    }

    /// [`Core::page`], then saved at `save` (under the data folder). Every VTOP read goes through
    /// here and the fetch queue ([`sync::Flight::request`]) under [`Core::request_key`], so
    /// callers that ask for the same page at once share one request, and one save.
    async fn saved<T: Serialize + DeserializeOwned + Clone + Send + Sync + 'static>(
        &self,
        spec: &'static PageSpec<T>,
        semester: Option<&str>,
        args: &[(&str, &str)],
        save: Option<String>,
    ) -> Result<T, CoreError> {
        self.saved_as(None, spec, semester, args, save).await
    }

    /// [`Core::saved`] queued under `key` when given: a page fetched with arguments (a course's
    /// history, a semester's grades, a biometric day) names its page's key, so a direct fetch
    /// and that page's watch or sync share one request.
    async fn saved_as<T: Serialize + DeserializeOwned + Clone + Send + Sync + 'static>(
        &self,
        key: Option<RunKey>,
        spec: &'static PageSpec<T>,
        semester: Option<&str>,
        args: &[(&str, &str)],
        save: Option<String>,
    ) -> Result<T, CoreError> {
        self.saved_with(SecondaryPolicy::Allow, key, spec, semester, args, save)
            .await
    }

    /// [`Core::saved_as`], from VTOP alone when `policy` skips the VITian backup.
    async fn saved_with<T: Serialize + DeserializeOwned + Clone + Send + Sync + 'static>(
        &self,
        policy: SecondaryPolicy,
        key: Option<RunKey>,
        spec: &'static PageSpec<T>,
        semester: Option<&str>,
        args: &[(&str, &str)],
        save: Option<String>,
    ) -> Result<T, CoreError> {
        let Some(core) = self.me.get().and_then(std::sync::Weak::upgrade) else {
            return Box::pin(self.page_now(policy, spec, semester, args, save.as_deref())).await;
        };
        let key = key.unwrap_or_else(|| self.request_key(spec.name, semester, args));
        let flow = transport::flow();
        let span = Span::current();
        let semester = semester.map(str::to_owned);
        let args: Vec<(String, String)> = args
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect();
        let make = || {
            let (core, flow, semester, args, save) = (
                core.clone(),
                flow.clone(),
                semester.clone(),
                args.clone(),
                save.clone(),
            );
            let work = async move {
                let args: Vec<(&str, &str)> = args
                    .iter()
                    .map(|(name, value)| (name.as_str(), value.as_str()))
                    .collect();
                core.page_now(policy, spec, semester.as_deref(), &args, save.as_deref())
                    .await
            };
            transport::with_flow(flow, work.instrument(span.clone()))
        };
        // Boxed: page futures nest deep, and debug builds keep each on the stack.
        Box::pin(self.schedule.flight.request(key, &flow, make)).await
    }

    /// The queue key of a request: its page's when it has a [`PageId`] (the key a page watch
    /// or sync fetches it under), else the spec's own.
    fn request_key(
        &self,
        name: &'static str,
        semester: Option<&str>,
        args: &[(&str, &str)],
    ) -> RunKey {
        let semester = semester
            .map(str::to_owned)
            .or_else(|| self.selected_semester());
        if name == spec::SEMESTERS.name {
            return RunKey::Semesters { semester };
        }
        match sync::watch::of_spec(name) {
            Some((page, item)) if args.is_empty() => RunKey::Page {
                page,
                item: item.to_owned(),
                semester,
            },
            _ => RunKey::Spec {
                name,
                args: args
                    .iter()
                    .map(|(_, value)| *value)
                    .collect::<Vec<_>>()
                    .join(","),
                semester,
            },
        }
    }

    /// One page read now, saved at `save`; a quick one widens the fetch queue's lanes, a slow
    /// one narrows them ([`sync::Flight::fetched`]).
    async fn page_now<T: Serialize + DeserializeOwned + Send + Sync + Clone + 'static>(
        &self,
        policy: SecondaryPolicy,
        spec: &PageSpec<T>,
        semester: Option<&str>,
        args: &[(&str, &str)],
        save: Option<&str>,
    ) -> Result<T, CoreError> {
        let clock = self.schedule.runtime.clock().clone();
        let start = clock.now_ms();
        let prompts = self.shared.otp.mark();
        let data = Box::pin(self.page_here(policy, spec, semester, args, save)).await?;
        // A fetch that waited for the student's code says nothing about the link.
        if !self.shared.otp.opened_since(prompts) {
            let flow = transport::flow();
            self.schedule.flight.fetched(&flow, clock.now_ms() - start);
        }
        if let Some(path) = save {
            self.make_folder_of(path);
            self.write(path, &data);
        }
        Ok(data)
    }

    /// The page from VTOP, or from the VITian backup when it is on and VTOP is down or wants a
    /// new sign-in ([`remote::vitian`]). `save`: the cached copy VITian's answer builds on.
    async fn page_here<T: Serialize + DeserializeOwned + Send>(
        &self,
        policy: SecondaryPolicy,
        spec: &PageSpec<T>,
        semester: Option<&str>,
        args: &[(&str, &str)],
        save: Option<&str>,
    ) -> Result<T, CoreError> {
        let query = Query { semester, args };
        // Cached copies (`cached_x`) never come here, so a paused page still shows what was saved.
        if let Err(paused) = self.require_scope(&page_scope(spec.name)) {
            // A pause is about VTOP: the VITian backup, when on and not paused, may still answer.
            if policy == SecondaryPolicy::Allow
                && let Some(data) = Box::pin(self.vitian_only(spec, &query, save)).await?
            {
                return Ok(data);
            }
            return Err(paused);
        }
        #[cfg(test)]
        if let Some(pages) = &self.shared.test_pages {
            let values = args.iter().map(|(_, value)| (*value).to_owned()).collect();
            let json = pages(spec.name, values).await?;
            return serde_json::from_value(json).map_err(|error| CoreError::Other {
                reason: error.to_string(),
            });
        }
        if let Some(page) = self.demo_page(spec.name, semester, args).await {
            return page;
        }
        if policy == SecondaryPolicy::Allow {
            match Box::pin(self.page_without_relogin(spec, &query, save)).await? {
                remote::vitian::SecondaryOutcome::Served(data) => return Ok(data),
                remote::vitian::SecondaryOutcome::VtopFailed(error) => return Err(error),
                remote::vitian::SecondaryOutcome::VtopNeedsRelogin { slot, seen_logins } => {
                    self.ensure_proxy(&transport::flow()).await;
                    Box::pin(self.relogin(&slot, seen_logins)).await?;
                    let fetched = {
                        let session = slot.read().await;
                        session.client.fetch(spec, &query).await
                    };
                    let data = match fetched {
                        Ok(data) => data,
                        Err(VtopError::SessionExpired) => {
                            return Err(CoreError::Other {
                                reason: "VTOP ended the session right after signing in".to_string(),
                            });
                        }
                        Err(error) => return Err(self.vtop_error(error).await),
                    };
                    if !self.is_current(&slot) {
                        return Err(CoreError::NotSignedIn);
                    }
                    self.keep_regno(&slot).await;
                    self.vtop_answered();
                    self.record_demo(spec.name, semester, args, &data);
                    return Ok(data);
                }
                remote::vitian::SecondaryOutcome::UseVtop => {}
            }
        }
        self.ensure_proxy(&transport::flow()).await;
        let data = signed_in!(self, |client| client.fetch(spec, &query))?;
        self.vtop_answered();
        self.record_demo(spec.name, semester, args, &data);
        Ok(data)
    }

    /// Clears a cached offline connectivity probe once VTOP answers again so a later failure
    /// re-checks live connectivity instead of reusing a stale offline verdict.
    pub(crate) fn clear_offline_probe(&self) {
        let mut guard = self
            .shared
            .connectivity_probe
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if guard.is_some_and(|check| !check.reachable) {
            *guard = None;
        }
    }

    /// Confirms live internet reachability when a VTOP transport failure or timeout occurs.
    ///
    /// Android's `NET_CAPABILITY_VALIDATED` stays cached across dead Wi-Fi, captive portals, and
    /// Doze drops, so when OS connectivity claims online we verify with one cached (30 s) 204
    /// probe (`generate_204`, 3 s timeout) before blaming VTOP.
    pub(crate) async fn internet_reachable(&self) -> bool {
        let os_validated = self
            .shared
            .system
            .as_ref()
            .is_some_and(|system| system.connectivity().validated);
        if !os_validated {
            return false;
        }
        let Some(http) = self.shared.http.clone() else {
            return true;
        };
        let now = self.shared.unix_now();
        if let Some(cached) = *self
            .shared
            .connectivity_probe
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            && now.saturating_sub(cached.checked_at) < CONNECTIVITY_PROBE_CACHE_SECS
        {
            return cached.reachable;
        }
        let timeout = std::time::Duration::from_millis(CONNECTIVITY_PROBE_TIMEOUT_MS);
        let hop = vtop_client::client::Hop {
            method: "GET".to_owned(),
            url: CONNECTIVITY_PROBE_URL.to_owned(),
            headers: Vec::new(),
            body: Vec::new(),
            timeout,
            connect_timeout: timeout,
            download_to: None,
            retry: false,
        };
        let reachable = match self
            .schedule
            .runtime
            .timeout(CONNECTIVITY_PROBE_TIMEOUT_MS, http.send(hop))
            .await
        {
            Ok(Ok(response)) => response.status == 204,
            Ok(Err(_)) | Err(runtime::TimedOut) => false,
        };
        let checked_at = self.shared.unix_now();
        *self
            .shared
            .connectivity_probe
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(ConnectivityCheck {
            reachable,
            checked_at,
        });
        info!(reachable, "connectivity probe");
        reachable
    }

    /// Converts a [`VtopError`] into a [`CoreError`], verifying live internet reachability only
    /// on transport failures and timeouts so dead local Wi-Fi/captive portals report offline while
    /// real VTOP outages report [`CoreError::VtopUnavailable`].
    pub(crate) async fn vtop_error(&self, error: VtopError) -> CoreError {
        let internet_reachable = if CoreError::needs_connectivity_probe(&error) {
            self.internet_reachable().await
        } else {
            false
        };
        CoreError::from_vtop(error, internet_reachable)
    }

    /// The student's pick, if `list` still has it.
    fn pick(&self, list: &SemesterData) -> Option<String> {
        let selected = self.read_kept::<String>(SELECTED)?;
        list.semesters
            .iter()
            .any(|semester| semester.id == selected)
            .then_some(selected)
    }

    fn semesters(&self, list: SemesterData) -> Semesters {
        Semesters {
            selected: self.pick(&list),
            updated_at: list.update_time as i64,
            items: list
                .semesters
                .into_iter()
                .map(|semester| Semester::new(semester.id, semester.name))
                .collect(),
        }
    }

    /// A cached page of the selected semester.
    fn read_page<T: DeserializeOwned + Clone + Send + Sync + 'static>(
        &self,
        file: &str,
    ) -> Option<T> {
        self.read_page_in("", file)
    }

    /// A cached page of `semester` (empty: the selected one); none for one VTOP doesn't list.
    fn read_page_in<T: DeserializeOwned + Clone + Send + Sync + 'static>(
        &self,
        semester: &str,
        file: &str,
    ) -> Option<T> {
        let semester = self.semester_of(semester).ok()?;
        self.read_kept(&format!("{PAGES}/{semester}/{file}"))
    }

    /// Drops evictable in-memory caches (`Decoded` JSON copies, VITian registered-courses cache,
    /// and cached change inbox) when the host OS signals memory pressure or backgrounding. Disk
    /// caches remain untouched.
    pub fn trim_memory(&self) {
        self.shared.decoded.clear();
        self.clear_vitian_cache();
        *self
            .shared
            .locks
            .changes
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = None;
    }
}

impl Shared {
    /// Unix seconds on the runtime's clock, so tests drive it by hand.
    fn unix_now(&self) -> i64 {
        self.runtime.clock().now_ms().div_euclid(1000)
    }
}

fn span(call: &str, flow: &str) -> Span {
    info_span!("core", src = %format_args!("core.{call}"), flow, outcome = Empty, error = Empty)
}

/// Puts how a call ended on its span, for the close line.
fn close<T>(span: &Span, result: &Result<T, CoreError>) {
    match result {
        Ok(_) => span.record("outcome", "ok"),
        Err(error) => span
            .record("outcome", error.kind())
            .record("error", tracing::field::display(error)),
    };
}

async fn traced<T>(
    call: &str,
    flow: &str,
    work: impl Future<Output = Result<T, CoreError>>,
) -> Result<T, CoreError> {
    let span = span(call, flow);
    // Log in-flight fetches, downloads and sign-ins for Activity. The OTP prompt's
    // forwarded-mail poll stays quiet.
    if (call.starts_with("fetch_") || call.starts_with("download_") || call == "sign_in")
        && !call.contains("forward")
    {
        span.in_scope(|| info!("start"));
    }
    let result = transport::with_flow(flow.to_string(), work.instrument(span.clone())).await;
    close(&span, &result);
    result
}

fn traced_sync<T>(
    call: &str,
    flow: &str,
    work: impl FnOnce() -> Result<T, CoreError>,
) -> Result<T, CoreError> {
    let span = span(call, flow);
    let result = span.in_scope(work);
    close(&span, &result);
    result
}

/// `value[key] = item`, without the panic `IndexMut` has when `value` is not an object.
pub(crate) fn json_set(value: &mut serde_json::Value, key: &str, item: serde_json::Value) {
    if value.is_null() {
        *value = serde_json::Value::Object(serde_json::Map::new());
    }
    if let Some(map) = value.as_object_mut() {
        map.insert(key.to_owned(), item);
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod vopr_tests;
