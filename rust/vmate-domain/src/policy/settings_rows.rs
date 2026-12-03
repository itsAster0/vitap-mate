//! Pure app settings model, defaults, validation, SharedPreferences import, on-disk JSON
//! representation, and the table-driven Settings screen rows metadata.
//!
//! Zero filesystem I/O, zero async, zero wall-clock reads.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde::{Deserialize, Serialize};

use super::problem::ForwardingOffKind;

pub const DISPLAY_SIZES: [i32; 4] = [0, 90, 100, 110];
const DISPLAY_SIZE_DEFAULT: i32 = 100;
pub const SYNC_HOURS: [i32; 4] = [3, 6, 12, 24];
const SYNC_HOURS_DEFAULT: i32 = 3;
pub const NAV_TABS_MAX: usize = 5;
pub const NAV_TABS_MORE: &str = "more";
const WALLPAPER: &str = "wallpaper";

/// Every SharedPreferences key (in `"settings"`) owned by settings import, for post-import cleanup.
const BASE_PREF_KEYS: [&str; 31] = [
    "settings_show_skip_advice",
    "settings_calculated_insights",
    "settings_storage_note_seen",
    "settings_otp_source",
    "settings_haptics",
    "settings_auto_refresh",
    "settings_show_background_errors",
    "settings_timetable_view_mode",
    "settings_theme_mode",
    "settings_colors",
    "settings_dynamic_color",
    "settings_pure_black",
    "settings_display_size",
    "settings_avatar_path",
    "settings_nav_tabs",
    "dev_always_show",
    "dev_inspect_traffic",
    "dev_http_engine",
    "settings_background_sync",
    "settings_live_updates",
    "settings_class_mode",
    "settings_assistant",
    "settings_calendar_sync",
    "settings_onboarded",
    "settings_onboarding_pending",
    "settings_student",
    "settings_wrapped_seen",
    "settings_wrapped_hide_grades",
    "settings_wrapped_hide_name",
    "settings_wrapped_hide_hostel",
    "settings_sync_hours",
];

const EXTRA_PREF_KEYS: [&str; 3] = [
    "settings_sync_paused",
    "settings_sync_otp_misses",
    "settings_sync_course",
];

/// Values older versions kept in SharedPreferences outside `settings.json`'s import, as
/// `"<prefs file>/<key>"`.
pub const LEGACY_PREF_KEYS: [&str; 5] = [
    "settings/settings_vtop_compact_mode",
    "settings/settings_vtop_desktop_mode",
    "settings/outing_contact_number",
    "downloads/tree",
    "downloads/asked",
];

/// Change notification category (mirrors `pages::changes_diff::ChangeKind`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum ChangeKind {
    Attendance,
    Marks,
    Timetable,
    Exams,
    Grades,
    Outing,
    Files,
    Calendar,
}

const ALL_CHANGE_KINDS: [ChangeKind; 8] = [
    ChangeKind::Attendance,
    ChangeKind::Marks,
    ChangeKind::Timetable,
    ChangeKind::Exams,
    ChangeKind::Grades,
    ChangeKind::Outing,
    ChangeKind::Files,
    ChangeKind::Calendar,
];

/// A meal's serving hours, minutes since midnight.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct MealWindow {
    pub start: i32,
    pub end: i32,
}

const DEFAULT_MEAL_WINDOWS: [MealWindow; 4] = [
    MealWindow {
        start: 7 * 60 + 15,
        end: 9 * 60,
    },
    MealWindow {
        start: 12 * 60 + 30,
        end: 14 * 60,
    },
    MealWindow {
        start: 16 * 60 + 30,
        end: 18 * 60 + 15,
    },
    MealWindow {
        start: 19 * 60 + 15,
        end: 21 * 60,
    },
];

/// VIT-AP default meal serving windows, Breakfast to Dinner.
pub fn default_meal_windows() -> Vec<MealWindow> {
    DEFAULT_MEAL_WINDOWS.to_vec()
}

/// Why background sync is paused: [`PauseReason::text`] is shown ("Paused: …"),
/// [`PauseReason::id`] is saved.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum PauseReason {
    NotSetUp,
    GmailReconnect,
    GmailRefused { code: Option<String> },
    NoCode,
    CodeRefused,
    ForwardingOff { kind: Option<ForwardingOffKind> },
    PasswordRejected,
    OtpFailed,
}

const GMAIL_REFUSED: &str = "gmail_refused";
const FORWARDING_OFF: &str = "forwarding_off";

impl PauseReason {
    fn clean(code: Option<&str>) -> Option<&str> {
        code.map(str::trim).filter(|code| !code.is_empty())
    }

    pub fn id(&self) -> String {
        match self {
            Self::NotSetUp => "not_set_up".into(),
            Self::GmailReconnect => "gmail_reconnect".into(),
            Self::GmailRefused { code } => match Self::clean(code.as_deref()) {
                Some(code) => format!("{GMAIL_REFUSED}:{code}"),
                None => GMAIL_REFUSED.into(),
            },
            Self::NoCode => "no_code".into(),
            Self::CodeRefused => "code_refused".into(),
            Self::ForwardingOff { kind } => match kind {
                None => FORWARDING_OFF.into(),
                Some(kind) => format!("{FORWARDING_OFF}:{}", kind_id(*kind)),
            },
            Self::PasswordRejected => "password_rejected".into(),
            Self::OtpFailed => "otp_failed".into(),
        }
    }

    pub fn text(&self) -> String {
        match self {
            Self::NotSetUp => "OTP auto-fill isn't set up".into(),
            Self::GmailReconnect => "Gmail needs reconnecting".into(),
            Self::GmailRefused { code } => match Self::clean(code.as_deref()) {
                Some(code) => format!("Gmail refused: {code}"),
                None => "Gmail refused the request".into(),
            },
            Self::NoCode => "No code came in time".into(),
            Self::CodeRefused => "VTOP didn't take the code".into(),
            Self::ForwardingOff { kind } => match kind {
                None | Some(ForwardingOffKind::NotSetUp) => "Mail forwarding is off".into(),
                Some(ForwardingOffKind::NeedsSignIn) => {
                    "Mail forwarding reconnects once you're signed in".into()
                }
                Some(ForwardingOffKind::AddressDeleted) => {
                    "Your forwarding address no longer exists. Set it up again".into()
                }
                Some(ForwardingOffKind::DeviceRemoved) => {
                    "This phone was removed from your account. Sign in again".into()
                }
            },
            Self::PasswordRejected => "VTOP turned down your password".into(),
            Self::OtpFailed => "The OTP couldn't be filled in".into(),
        }
    }

    /// Reads a saved id, or migrates the display text an older app saved.
    pub fn parse(saved: &str) -> Self {
        let simple = [
            Self::NotSetUp,
            Self::GmailReconnect,
            Self::NoCode,
            Self::CodeRefused,
            Self::PasswordRejected,
            Self::OtpFailed,
        ];
        if let Some(reason) = simple
            .into_iter()
            .find(|reason| reason.id() == saved || reason.text() == saved)
        {
            return reason;
        }
        if saved == GMAIL_REFUSED || saved == "Gmail refused the request" {
            return Self::GmailRefused { code: None };
        }
        if let Some(code) = saved.strip_prefix(&format!("{GMAIL_REFUSED}:")) {
            return Self::GmailRefused {
                code: Some(code.into()),
            };
        }
        if saved == FORWARDING_OFF || saved == "Mail forwarding is off" {
            return Self::ForwardingOff { kind: None };
        }
        if let Some(kind) = saved.strip_prefix(&format!("{FORWARDING_OFF}:")) {
            return Self::ForwardingOff {
                kind: parse_kind(kind),
            };
        }
        let lower = saved.to_lowercase();
        let kind = |kind| Self::ForwardingOff { kind: Some(kind) };
        if let Some(code) = saved.strip_prefix("Gmail refused:") {
            Self::GmailRefused {
                code: Some(code.trim().into()),
            }
        } else if saved.starts_with("Gmail refused") {
            Self::GmailRefused { code: None }
        } else if lower.contains("removed from your account") {
            kind(ForwardingOffKind::DeviceRemoved)
        } else if lower.contains("no longer exists") {
            kind(ForwardingOffKind::AddressDeleted)
        } else if lower.contains("reconnects once") {
            kind(ForwardingOffKind::NeedsSignIn)
        } else if lower.contains("forwarding") {
            kind(ForwardingOffKind::NotSetUp)
        } else {
            Self::OtpFailed
        }
    }
}

fn kind_id(kind: ForwardingOffKind) -> &'static str {
    match kind {
        ForwardingOffKind::NotSetUp => "not_set_up",
        ForwardingOffKind::NeedsSignIn => "needs_sign_in",
        ForwardingOffKind::AddressDeleted => "address_deleted",
        ForwardingOffKind::DeviceRemoved => "device_removed",
    }
}

fn parse_kind(raw: &str) -> Option<ForwardingOffKind> {
    [
        ForwardingOffKind::NotSetUp,
        ForwardingOffKind::NeedsSignIn,
        ForwardingOffKind::AddressDeleted,
        ForwardingOffKind::DeviceRemoved,
    ]
    .into_iter()
    .find(|kind| kind_id(*kind) == raw)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum ThemeMode {
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum TimetableViewMode {
    Agenda,
    Weekly,
}

/// Where the OTP prompt reads VTOP's code from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum OtpSource {
    Forwarding,
    Gmail,
}

/// Where saved files go: not asked yet, Downloads/vitapmate, or a folder the student chose
/// (a Storage Access Framework tree URI).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum DownloadFolder {
    #[default]
    Unasked,
    Default,
    Chosen {
        uri: String,
    },
}

/// A number tuned in Settings → Developer (the Flutter app's `Tunable`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum TunableKey {
    PageMaxAge,
    JustFetched,
    CalendarMaxAge,
    SweepMaxAge,
    SweepCooldown,
    SweepQuick,
    SlowPage,
    FetchLanes,
    SlowFetch,
    QueueDrop,
    VtopTimeout,
    SessionReuse,
    OtpPoll,
    SessionAnswer,
    CookieAsk,
    SyncBiometricDays,
    CampusFetchGap,
    CampusFetchAtOnce,
    WrappedRefetch,
    ProofTimeout,
    ProofOnCellular,
    QueueUserWeight,
    QueueShownWeight,
    QueueScreenWeight,
    QueueSyncWeight,
    QueueSweepWeight,
    QueueHistoryWeight,
    QueueWaiterWeight,
    QueueAgeWeight,
    FetchLanesMin,
    FetchLanesMax,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TunableSpec {
    pub key: TunableKey,
    pub pref_key: &'static str,
    pub title: &'static str,
    pub unit: &'static str,
    pub default: i32,
    pub min: i32,
    pub max: i32,
    pub note: &'static str,
}

impl TunableKey {
    /// Every tunable key in Developer screen order.
    pub const ALL: [Self; 31] = [
        Self::PageMaxAge,
        Self::JustFetched,
        Self::CalendarMaxAge,
        Self::SweepMaxAge,
        Self::SweepCooldown,
        Self::SweepQuick,
        Self::SlowPage,
        Self::FetchLanes,
        Self::SlowFetch,
        Self::QueueDrop,
        Self::VtopTimeout,
        Self::SessionReuse,
        Self::OtpPoll,
        Self::SessionAnswer,
        Self::CookieAsk,
        Self::SyncBiometricDays,
        Self::CampusFetchGap,
        Self::CampusFetchAtOnce,
        Self::WrappedRefetch,
        Self::ProofTimeout,
        Self::ProofOnCellular,
        Self::QueueUserWeight,
        Self::QueueShownWeight,
        Self::QueueScreenWeight,
        Self::QueueSyncWeight,
        Self::QueueSweepWeight,
        Self::QueueHistoryWeight,
        Self::QueueWaiterWeight,
        Self::QueueAgeWeight,
        Self::FetchLanesMin,
        Self::FetchLanesMax,
    ];

    pub const fn spec(self) -> TunableSpec {
        match self {
            Self::PageMaxAge => TunableSpec {
                key: Self::PageMaxAge,
                pref_key: "dev_page_max_age_h",
                title: "Page max age",
                unit: "h",
                default: 6,
                min: 1,
                max: 168,
                note: "Older pages fetch again on open and on return",
            },
            Self::JustFetched => TunableSpec {
                key: Self::JustFetched,
                pref_key: "dev_just_fetched_min",
                title: "Just fetched",
                unit: "min",
                default: 10,
                min: 0,
                max: 120,
                note: "A page that finished this recently while away isn't fetched again",
            },
            Self::CalendarMaxAge => TunableSpec {
                key: Self::CalendarMaxAge,
                pref_key: "dev_calendar_max_age_h",
                title: "Calendar max age",
                unit: "h",
                default: 24,
                min: 1,
                max: 720,
                note: "The academic calendar fetches again when this old",
            },
            Self::SweepMaxAge => TunableSpec {
                key: Self::SweepMaxAge,
                pref_key: "dev_sweep_max_age_h",
                title: "Background refresh age",
                unit: "h",
                default: 12,
                min: 1,
                max: 168,
                note: "Pages not on screen this old refresh in the open-app sweep",
            },
            Self::SweepCooldown => TunableSpec {
                key: Self::SweepCooldown,
                pref_key: "dev_sweep_cooldown_min",
                title: "Background refresh gap",
                unit: "min",
                default: 15,
                min: 0,
                max: 1440,
                note: "At most one sweep in this long",
            },
            Self::SweepQuick => TunableSpec {
                key: Self::SweepQuick,
                pref_key: "dev_sweep_quick_s",
                title: "Quick fetch",
                unit: "s",
                default: 2,
                min: 1,
                max: 60,
                note: "A sweep starts only after a page fetch this fast",
            },
            Self::SlowPage => TunableSpec {
                key: Self::SlowPage,
                pref_key: "dev_slow_page_s",
                title: "Background page timeout",
                unit: "s",
                default: 5,
                min: 1,
                max: 120,
                note: "A slower page stops the sweep",
            },
            Self::FetchLanes => TunableSpec {
                key: Self::FetchLanes,
                pref_key: "dev_fetch_lanes",
                title: "Pages at once",
                unit: "pages",
                default: 10,
                min: 2,
                max: 40,
                note: "Page fetches that run at the same time at first; quick fetches add one, a failed or slow one halves it",
            },
            Self::SlowFetch => TunableSpec {
                key: Self::SlowFetch,
                pref_key: "dev_slow_fetch_s",
                title: "Slow link",
                unit: "s",
                default: 4,
                min: 1,
                max: 60,
                note: "A page fetch this slow halves the pages at once; when recent ones are, the sweep waits",
            },
            Self::QueueDrop => TunableSpec {
                key: Self::QueueDrop,
                pref_key: "dev_queue_drop_s",
                title: "Waiting fetch limit",
                unit: "s",
                default: 60,
                min: 5,
                max: 600,
                note: "An automatic fetch for a page left behind is dropped after waiting this long",
            },
            Self::VtopTimeout => TunableSpec {
                key: Self::VtopTimeout,
                pref_key: "dev_vtop_timeout_s",
                title: "VTOP request timeout",
                unit: "s",
                default: 30,
                min: 5,
                max: 180,
                note: "One VTOP request, from the next launch",
            },
            Self::SessionReuse => TunableSpec {
                key: Self::SessionReuse,
                pref_key: "dev_session_reuse_min",
                title: "VTOP session reuse",
                unit: "min",
                default: 0,
                min: 0,
                max: 10_080,
                note: "A saved session older than this signs in again at launch; 0: any age",
            },
            Self::OtpPoll => TunableSpec {
                key: Self::OtpPoll,
                pref_key: "dev_otp_poll_s",
                title: "OTP check without the live socket",
                unit: "s",
                default: 2,
                min: 1,
                max: 30,
                note: "How often the OTP prompt checks Gmail, or forwarded mail when the server can't push it",
            },
            Self::SessionAnswer => TunableSpec {
                key: Self::SessionAnswer,
                pref_key: "dev_session_answer_s",
                title: "Session request timeout",
                unit: "s",
                default: 15,
                min: 3,
                max: 60,
                note: "How long the phone tries to answer a browser's or AI app's session request",
            },
            Self::CookieAsk => TunableSpec {
                key: Self::CookieAsk,
                pref_key: "dev_cookie_ask_s",
                title: "Cookie consent wait",
                unit: "s",
                default: 60,
                min: 10,
                max: 300,
                note: "How long the 'send your VTOP cookie?' dialog waits before it counts as Cancel",
            },
            Self::SyncBiometricDays => TunableSpec {
                key: Self::SyncBiometricDays,
                pref_key: "dev_sync_bio_days",
                title: "Biometric days per sync",
                unit: "days",
                default: 3,
                min: 0,
                max: 7,
                note: "Recent days not final in the cache, newest first; 0 turns it off",
            },
            Self::CampusFetchGap => TunableSpec {
                key: Self::CampusFetchGap,
                pref_key: "dev_campus_gap_s",
                title: "Campus fetch gap",
                unit: "s",
                default: 3,
                min: 0,
                max: 30,
                note: "Pause between biometric days in the Wrapped fetch",
            },
            Self::CampusFetchAtOnce => TunableSpec {
                key: Self::CampusFetchAtOnce,
                pref_key: "dev_campus_at_once",
                title: "Campus fetch at once",
                unit: "days",
                default: 2,
                min: 1,
                max: 3,
                note: "Biometric days the Wrapped fetch asks VTOP for at the same time",
            },
            Self::WrappedRefetch => TunableSpec {
                key: Self::WrappedRefetch,
                pref_key: "dev_wrapped_refetch_h",
                title: "Wrapped refetch age",
                unit: "h",
                default: 12,
                min: 1,
                max: 168,
                note: "Pages with nothing posted yet fetch again for Wrapped when this old",
            },
            Self::ProofTimeout => TunableSpec {
                key: Self::ProofTimeout,
                pref_key: "dev_proof_bg_timeout_s",
                title: "Background proof timeout",
                unit: "s",
                default: 90,
                min: 20,
                max: 300,
                note: "The account proof after sign-in gives up after this long and tries again at the next open",
            },
            Self::ProofOnCellular => TunableSpec {
                key: Self::ProofOnCellular,
                pref_key: "dev_proof_cellular",
                title: "Background proof on mobile data",
                unit: "on",
                default: 0,
                min: 0,
                max: 1,
                note: "1: the account proof after sign-in (about 1.5 MB) may run on mobile data too",
            },
            Self::QueueUserWeight => TunableSpec {
                key: Self::QueueUserWeight,
                pref_key: "dev_queue_user_pts",
                title: "User fetch bonus",
                unit: "pts",
                default: 2000,
                min: 0,
                max: 10_000,
                note: "Priority bonus for runs the student asked for",
            },
            Self::QueueShownWeight => TunableSpec {
                key: Self::QueueShownWeight,
                pref_key: "dev_queue_shown_pts",
                title: "On-screen bonus",
                unit: "pts",
                default: 300,
                min: 0,
                max: 2000,
                note: "Priority bonus while the page is on screen",
            },
            Self::QueueScreenWeight => TunableSpec {
                key: Self::QueueScreenWeight,
                pref_key: "dev_queue_screen_pts",
                title: "Screen fetch priority",
                unit: "pts",
                default: 100,
                min: 0,
                max: 1000,
                note: "Base priority for fetches started by a screen",
            },
            Self::QueueSyncWeight => TunableSpec {
                key: Self::QueueSyncWeight,
                pref_key: "dev_queue_sync_pts",
                title: "Sync priority",
                unit: "pts",
                default: 60,
                min: 0,
                max: 1000,
                note: "Base priority for Fetch all and background sync",
            },
            Self::QueueSweepWeight => TunableSpec {
                key: Self::QueueSweepWeight,
                pref_key: "dev_queue_sweep_pts",
                title: "Sweep priority",
                unit: "pts",
                default: 40,
                min: 0,
                max: 1000,
                note: "Base priority for the open-app stale-page sweep",
            },
            Self::QueueHistoryWeight => TunableSpec {
                key: Self::QueueHistoryWeight,
                pref_key: "dev_queue_history_pts",
                title: "History sync priority",
                unit: "pts",
                default: 20,
                min: 0,
                max: 1000,
                note: "Base priority for background class-history refreshes",
            },
            Self::QueueWaiterWeight => TunableSpec {
                key: Self::QueueWaiterWeight,
                pref_key: "dev_queue_waiter_pts",
                title: "Waiter bonus",
                unit: "pts",
                default: 20,
                min: 0,
                max: 500,
                note: "Priority bonus per caller currently waiting on a fetch",
            },
            Self::QueueAgeWeight => TunableSpec {
                key: Self::QueueAgeWeight,
                pref_key: "dev_queue_age_pts",
                title: "Queue age bonus",
                unit: "pts/s",
                default: 1,
                min: 0,
                max: 100,
                note: "Priority gained per second waited so background runs don't starve",
            },
            Self::FetchLanesMin => TunableSpec {
                key: Self::FetchLanesMin,
                pref_key: "dev_fetch_lanes_min",
                title: "Fewest pages at once",
                unit: "pages",
                default: 2,
                min: 1,
                max: 40,
                note: "Failed or slow fetches never halve the pages at once below this",
            },
            Self::FetchLanesMax => TunableSpec {
                key: Self::FetchLanesMax,
                pref_key: "dev_fetch_lanes_max",
                title: "Most pages at once",
                unit: "pages",
                default: 40,
                min: 1,
                max: 40,
                note: "Quick fetches never raise the pages at once above this",
            },
        }
    }

    pub fn from_pref_key(pref_key: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|key| key.spec().pref_key == pref_key)
    }

    /// This tunable's metadata.
    pub fn info(&self) -> TunableInfo {
        let spec = self.spec();
        TunableInfo {
            key: spec.key,
            pref_key: spec.pref_key.to_owned(),
            title: spec.title.to_owned(),
            unit: spec.unit.to_owned(),
            default: spec.default,
            min: spec.min,
            max: spec.max,
            note: spec.note.to_owned(),
        }
    }
}

/// Metadata of one tunable, for Settings → Developer.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct TunableInfo {
    pub key: TunableKey,
    pub pref_key: String,
    pub title: String,
    pub unit: String,
    pub default: i32,
    pub min: i32,
    pub max: i32,
    pub note: String,
}

/// Every tunable in Developer screen order.
pub fn tunables() -> Vec<TunableInfo> {
    TunableKey::ALL.iter().map(TunableKey::info).collect()
}

/// The settings before anything is saved.
pub fn default_settings() -> Settings {
    Settings::default()
}

/// Settings → Appearance → Display size's choices, in percent; 0 follows the phone.
pub fn display_sizes() -> Vec<i32> {
    DISPLAY_SIZES.to_vec()
}

/// One of "How often" checks for changes run.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct SyncHoursChoice {
    pub hours: i32,
    pub label: String,
}

/// The background sync intervals on offer.
pub fn sync_hour_choices() -> Vec<SyncHoursChoice> {
    SYNC_HOURS
        .iter()
        .map(|&hours| SyncHoursChoice {
            hours,
            label: if hours == 24 {
                "Daily".into()
            } else {
                format!("{hours} h")
            },
        })
        .collect()
}

/// Every key in Android's `"settings"` SharedPreferences consumed by [`from_prefs`].
pub fn settings_pref_keys() -> Vec<String> {
    let mut keys: Vec<String> = BASE_PREF_KEYS
        .iter()
        .chain(EXTRA_PREF_KEYS.iter())
        .map(|k| (*k).to_owned())
        .collect();
    for key in TunableKey::ALL {
        keys.push(key.spec().pref_key.to_owned());
    }
    for kind in ALL_CHANGE_KINDS {
        keys.push(notify_pref_key(kind).to_owned());
    }
    keys
}

/// [`LEGACY_PREF_KEYS`] as owned strings.
pub fn legacy_pref_keys() -> Vec<String> {
    LEGACY_PREF_KEYS.iter().map(|k| (*k).to_owned()).collect()
}

/// One typed value from Android's SharedPreferences, for one-time import.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum PrefValue {
    Bool { value: bool },
    Int { value: i32 },
    Long { value: i64 },
    Float { value: f32 },
    Str { value: String },
    StrSet { values: Vec<String> },
}

/// Snapshot of every app setting.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct Settings {
    pub show_skip_advice: bool,
    pub calculated_insights: bool,
    pub storage_note_seen: bool,
    pub otp_source: Option<OtpSource>,
    pub haptics: bool,
    pub auto_refresh: bool,
    pub show_background_errors: bool,
    pub timetable_view: TimetableViewMode,
    pub theme_mode: ThemeMode,
    pub color_choice: Option<String>,
    pub pure_black: bool,
    pub display_size: i32,
    pub avatar_path: Option<String>,
    pub nav_tabs: Vec<String>,
    pub developer_enabled: bool,
    pub inspect_traffic: bool,
    pub http_engine: bool,
    pub background_sync: bool,
    pub live_updates: bool,
    pub class_mode: bool,
    pub assistant: bool,
    pub calendar_sync: bool,
    pub onboarded: bool,
    pub onboarding_pending: bool,
    pub student: Option<String>,
    pub wrapped_seen: Vec<String>,
    pub wrapped_hide_grades: Vec<String>,
    pub wrapped_hide_name: bool,
    pub wrapped_hide_hostel: bool,
    pub sync_hours: i32,
    pub sync_paused: Option<String>,
    pub sync_otp_misses: i32,
    pub sync_course: Option<String>,
    pub notify_off: Vec<ChangeKind>,
    pub tuned: HashMap<String, i32>,
    /// VTOP's web view: compact layout, and the desktop site.
    pub vtop_compact: bool,
    pub vtop_desktop: bool,
    /// A semester line under the titles of Exams, Marks, Grades and Calendar.
    pub semester_picker: bool,
    /// The last contact number a weekend outing went with.
    pub outing_contact: Option<String>,
    pub download_folder: DownloadFolder,
    /// Settings → Mess Timings, Breakfast to Dinner; None for VIT-AP's.
    pub mess_timings: Option<Vec<MealWindow>>,
    /// The mess menu's sheet picked in Docs ("Special"); None for the first.
    pub mess_sheet: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            show_skip_advice: false,
            calculated_insights: false,
            storage_note_seen: false,
            otp_source: None,
            haptics: true,
            auto_refresh: true,
            show_background_errors: false,
            timetable_view: TimetableViewMode::Agenda,
            theme_mode: ThemeMode::System,
            color_choice: None,
            pure_black: false,
            display_size: DISPLAY_SIZE_DEFAULT,
            avatar_path: None,
            nav_tabs: default_nav_tabs(),
            developer_enabled: false,
            inspect_traffic: false,
            http_engine: true,
            background_sync: false,
            live_updates: false,
            class_mode: false,
            assistant: false,
            calendar_sync: false,
            onboarded: false,
            onboarding_pending: false,
            student: None,
            wrapped_seen: Vec::new(),
            wrapped_hide_grades: Vec::new(),
            wrapped_hide_name: false,
            wrapped_hide_hostel: false,
            sync_hours: SYNC_HOURS_DEFAULT,
            sync_paused: None,
            sync_otp_misses: 0,
            sync_course: None,
            notify_off: Vec::new(),
            tuned: HashMap::new(),
            vtop_compact: true,
            vtop_desktop: false,
            semester_picker: true,
            outing_contact: None,
            download_folder: DownloadFolder::Unasked,
            mess_timings: None,
            mess_sheet: None,
        }
    }
}

impl Settings {
    /// Current value of `key`, in its unit, clamped to its valid range.
    pub fn tunable(&self, key: TunableKey) -> i32 {
        let spec = key.spec();
        self.tuned
            .get(spec.pref_key)
            .copied()
            .unwrap_or(spec.default)
            .clamp(spec.min, spec.max)
    }

    /// Whether skip advice shows: it needs calculated insights on too.
    pub fn effective_skip_advice(&self) -> bool {
        self.calculated_insights && self.show_skip_advice
    }

    /// The mess timings, Breakfast to Dinner.
    pub fn mess_windows(&self) -> Vec<MealWindow> {
        self.mess_timings
            .clone()
            .unwrap_or_else(default_meal_windows)
    }

    pub fn switch_mut(&mut self, key: SwitchKey) -> &mut bool {
        match key {
            SwitchKey::AutoRefresh => &mut self.auto_refresh,
            SwitchKey::SemesterPicker => &mut self.semester_picker,
            SwitchKey::CalculatedInsights => &mut self.calculated_insights,
            SwitchKey::ShowSkipAdvice => &mut self.show_skip_advice,
            SwitchKey::LiveUpdates => &mut self.live_updates,
            SwitchKey::InspectTraffic => &mut self.inspect_traffic,
            SwitchKey::HttpEngine => &mut self.http_engine,
            SwitchKey::ShowBackgroundErrors => &mut self.show_background_errors,
            SwitchKey::VtopCompact => &mut self.vtop_compact,
            SwitchKey::VtopDesktop => &mut self.vtop_desktop,
        }
    }

    /// Applies one [`SettingChange`] in place, normalizing and clamping values.
    pub fn apply(&mut self, change: SettingChange) {
        match change {
            SettingChange::ShowSkipAdvice { value } => self.show_skip_advice = value,
            SettingChange::CalculatedInsights { value } => self.calculated_insights = value,
            SettingChange::StorageNoteSeen { value } => self.storage_note_seen = value,
            SettingChange::OtpSource { value } => self.otp_source = value,
            SettingChange::Haptics { value } => self.haptics = value,
            SettingChange::AutoRefresh { value } => self.auto_refresh = value,
            SettingChange::ShowBackgroundErrors { value } => self.show_background_errors = value,
            SettingChange::TimetableView { value } => self.timetable_view = value,
            SettingChange::ThemeMode { value } => self.theme_mode = value,
            SettingChange::ColorChoice { value } => self.color_choice = value,
            SettingChange::PureBlack { value } => self.pure_black = value,
            SettingChange::DisplaySize { value } => {
                self.display_size = valid_display_size(value);
            }
            SettingChange::AvatarPath { value } => self.avatar_path = value,
            SettingChange::NavTabs { ids } => self.nav_tabs = normalize_nav_tabs(ids),
            SettingChange::DeveloperEnabled { value } => self.developer_enabled = value,
            SettingChange::InspectTraffic { value } => self.inspect_traffic = value,
            SettingChange::HttpEngine { value } => self.http_engine = value,
            SettingChange::BackgroundSync { value } => self.background_sync = value,
            SettingChange::LiveUpdates { value } => self.live_updates = value,
            SettingChange::ClassMode { value } => self.class_mode = value,
            SettingChange::Assistant { value } => self.assistant = value,
            SettingChange::CalendarSync { value } => self.calendar_sync = value,
            SettingChange::Onboarded { value } => self.onboarded = value,
            SettingChange::OnboardingPending { value } => self.onboarding_pending = value,
            SettingChange::Student { value } => self.student = value,
            SettingChange::WrappedSeen { ids } => self.wrapped_seen = dedup_sorted(ids),
            SettingChange::WrappedHideGrades { ids } => {
                self.wrapped_hide_grades = dedup_sorted(ids);
            }
            SettingChange::WrappedHideName { value } => self.wrapped_hide_name = value,
            SettingChange::WrappedHideHostel { value } => self.wrapped_hide_hostel = value,
            SettingChange::SyncHours { value } => self.sync_hours = valid_sync_hours(value),
            SettingChange::SyncHealth { paused, otp_misses } => {
                let paused = paused.filter(|s| !s.is_empty());
                self.sync_otp_misses = if paused.is_some() {
                    0
                } else {
                    otp_misses.max(0)
                };
                self.sync_paused = paused;
            }
            SettingChange::SyncCourse { value } => self.sync_course = value,
            SettingChange::OutingContact { value } => {
                self.outing_contact = value.filter(|v| !v.is_empty());
            }
            SettingChange::DownloadFolder { value } => self.download_folder = value,
            SettingChange::MessTimings { windows } => self.mess_timings = windows,
            SettingChange::MessSheet { value } => self.mess_sheet = value,
            SettingChange::Notifies { kind, on } => {
                if on {
                    self.notify_off.retain(|&k| k != kind);
                } else if !self.notify_off.contains(&kind) {
                    self.notify_off.push(kind);
                    self.notify_off.sort();
                }
            }
            SettingChange::Switch { key, value } => *self.switch_mut(key) = value,
            SettingChange::Tunable { key, value } => {
                let spec = key.spec();
                match value.map(|v| v.clamp(spec.min, spec.max)) {
                    Some(v) if v != spec.default => {
                        self.tuned.insert(spec.pref_key.to_owned(), v);
                    }
                    _ => {
                        self.tuned.remove(spec.pref_key);
                    }
                }
            }
            SettingChange::ForgetStudent => {
                self.otp_source = None;
                self.background_sync = false;
                self.sync_paused = None;
                self.sync_otp_misses = 0;
                self.sync_course = None;
                self.wrapped_seen.clear();
                self.wrapped_hide_grades.clear();
                self.wrapped_hide_name = false;
                self.wrapped_hide_hostel = false;
                self.storage_note_seen = false;
                self.student = None;
                self.outing_contact = None;
                self.avatar_path = None;
            }
        }
    }
}

/// One mutation applied to [`Settings`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum SettingChange {
    ShowSkipAdvice {
        value: bool,
    },
    CalculatedInsights {
        value: bool,
    },
    StorageNoteSeen {
        value: bool,
    },
    OtpSource {
        value: Option<OtpSource>,
    },
    Haptics {
        value: bool,
    },
    AutoRefresh {
        value: bool,
    },
    ShowBackgroundErrors {
        value: bool,
    },
    TimetableView {
        value: TimetableViewMode,
    },
    ThemeMode {
        value: ThemeMode,
    },
    ColorChoice {
        value: Option<String>,
    },
    PureBlack {
        value: bool,
    },
    DisplaySize {
        value: i32,
    },
    AvatarPath {
        value: Option<String>,
    },
    NavTabs {
        ids: Vec<String>,
    },
    DeveloperEnabled {
        value: bool,
    },
    InspectTraffic {
        value: bool,
    },
    HttpEngine {
        value: bool,
    },
    BackgroundSync {
        value: bool,
    },
    LiveUpdates {
        value: bool,
    },
    ClassMode {
        value: bool,
    },
    Assistant {
        value: bool,
    },
    CalendarSync {
        value: bool,
    },
    Onboarded {
        value: bool,
    },
    OnboardingPending {
        value: bool,
    },
    Student {
        value: Option<String>,
    },
    WrappedSeen {
        ids: Vec<String>,
    },
    WrappedHideGrades {
        ids: Vec<String>,
    },
    WrappedHideName {
        value: bool,
    },
    WrappedHideHostel {
        value: bool,
    },
    SyncHours {
        value: i32,
    },
    SyncHealth {
        paused: Option<String>,
        otp_misses: i32,
    },
    SyncCourse {
        value: Option<String>,
    },
    OutingContact {
        value: Option<String>,
    },
    DownloadFolder {
        value: DownloadFolder,
    },
    /// None resets to VIT-AP's.
    MessTimings {
        windows: Option<Vec<MealWindow>>,
    },
    MessSheet {
        value: Option<String>,
    },
    Notifies {
        kind: ChangeKind,
        on: bool,
    },
    /// A settings row's switch ([`SettingRow::Switch`]).
    Switch {
        key: SwitchKey,
        value: bool,
    },
    Tunable {
        key: TunableKey,
        value: Option<i32>,
    },
    ForgetStudent,
}

/// On-disk JSON shape of `settings.json`, with explicit defaults for every field.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct StoredSettings {
    pub show_skip_advice: bool,
    pub calculated_insights: bool,
    pub storage_note_seen: bool,
    pub otp_source: Option<OtpSource>,
    pub haptics: bool,
    pub auto_refresh: bool,
    pub show_background_errors: bool,
    pub timetable_view: TimetableViewMode,
    pub theme_mode: ThemeMode,
    pub color_choice: Option<String>,
    pub pure_black: bool,
    pub display_size: i32,
    pub avatar_path: Option<String>,
    pub nav_tabs: Vec<String>,
    pub developer_enabled: bool,
    pub inspect_traffic: bool,
    pub http_engine: bool,
    pub background_sync: bool,
    pub live_updates: bool,
    pub class_mode: bool,
    pub assistant: bool,
    pub calendar_sync: bool,
    pub onboarded: bool,
    pub onboarding_pending: bool,
    pub student: Option<String>,
    pub wrapped_seen: Vec<String>,
    pub wrapped_hide_grades: Vec<String>,
    pub wrapped_hide_name: bool,
    pub wrapped_hide_hostel: bool,
    pub sync_hours: i32,
    pub sync_paused: Option<String>,
    pub sync_otp_misses: i32,
    pub sync_course: Option<String>,
    pub notify_off: Vec<ChangeKind>,
    pub tuned: BTreeMap<String, i32>,
    pub vtop_compact: bool,
    pub vtop_desktop: bool,
    pub semester_picker: bool,
    pub outing_contact: Option<String>,
    pub download_folder: DownloadFolder,
    pub mess_timings: Option<Vec<MealWindow>>,
    pub mess_sheet: Option<String>,
}

impl Default for StoredSettings {
    fn default() -> Self {
        Self::from(&Settings::default())
    }
}

impl From<&Settings> for StoredSettings {
    fn from(s: &Settings) -> Self {
        let mut notify_off = s.notify_off.clone();
        notify_off.sort();
        notify_off.dedup();
        let tuned = s
            .tuned
            .iter()
            .filter_map(|(k, &v)| {
                let key = TunableKey::from_pref_key(k)?;
                let spec = key.spec();
                let clamped = v.clamp(spec.min, spec.max);
                (clamped != spec.default).then(|| (spec.pref_key.to_owned(), clamped))
            })
            .collect();
        Self {
            show_skip_advice: s.show_skip_advice,
            calculated_insights: s.calculated_insights,
            storage_note_seen: s.storage_note_seen,
            otp_source: s.otp_source,
            haptics: s.haptics,
            auto_refresh: s.auto_refresh,
            show_background_errors: s.show_background_errors,
            timetable_view: s.timetable_view,
            theme_mode: s.theme_mode,
            color_choice: s.color_choice.clone(),
            pure_black: s.pure_black,
            display_size: valid_display_size(s.display_size),
            avatar_path: s.avatar_path.clone(),
            nav_tabs: normalize_nav_tabs(s.nav_tabs.clone()),
            developer_enabled: s.developer_enabled,
            inspect_traffic: s.inspect_traffic,
            http_engine: s.http_engine,
            background_sync: s.background_sync,
            live_updates: s.live_updates,
            class_mode: s.class_mode,
            assistant: s.assistant,
            calendar_sync: s.calendar_sync,
            onboarded: s.onboarded,
            onboarding_pending: s.onboarding_pending,
            student: s.student.clone(),
            wrapped_seen: dedup_sorted(s.wrapped_seen.clone()),
            wrapped_hide_grades: dedup_sorted(s.wrapped_hide_grades.clone()),
            wrapped_hide_name: s.wrapped_hide_name,
            wrapped_hide_hostel: s.wrapped_hide_hostel,
            sync_hours: valid_sync_hours(s.sync_hours),
            sync_paused: s.sync_paused.clone().filter(|p| !p.is_empty()),
            sync_otp_misses: if s.sync_paused.as_deref().is_some_and(|p| !p.is_empty()) {
                0
            } else {
                s.sync_otp_misses.max(0)
            },
            sync_course: s.sync_course.clone(),
            vtop_compact: s.vtop_compact,
            vtop_desktop: s.vtop_desktop,
            semester_picker: s.semester_picker,
            outing_contact: s.outing_contact.clone(),
            download_folder: s.download_folder.clone(),
            notify_off,
            tuned,
            mess_timings: s.mess_timings.clone(),
            mess_sheet: s.mess_sheet.clone(),
        }
    }
}

impl From<StoredSettings> for Settings {
    fn from(stored: StoredSettings) -> Self {
        let sync_paused = stored.sync_paused.filter(|p| !p.is_empty());
        let sync_otp_misses = if sync_paused.is_some() {
            0
        } else {
            stored.sync_otp_misses.max(0)
        };
        let mut notify_off = stored.notify_off;
        notify_off.sort();
        notify_off.dedup();
        let tuned = stored
            .tuned
            .into_iter()
            .filter_map(|(k, v)| {
                let key = TunableKey::from_pref_key(&k)?;
                let spec = key.spec();
                let clamped = v.clamp(spec.min, spec.max);
                (clamped != spec.default).then(|| (spec.pref_key.to_owned(), clamped))
            })
            .collect();
        Self {
            show_skip_advice: stored.show_skip_advice,
            calculated_insights: stored.calculated_insights,
            storage_note_seen: stored.storage_note_seen,
            otp_source: stored.otp_source,
            haptics: stored.haptics,
            auto_refresh: stored.auto_refresh,
            show_background_errors: stored.show_background_errors,
            timetable_view: stored.timetable_view,
            theme_mode: stored.theme_mode,
            color_choice: stored.color_choice,
            pure_black: stored.pure_black,
            display_size: valid_display_size(stored.display_size),
            avatar_path: stored.avatar_path,
            nav_tabs: normalize_nav_tabs(stored.nav_tabs),
            developer_enabled: stored.developer_enabled,
            inspect_traffic: stored.inspect_traffic,
            http_engine: stored.http_engine,
            background_sync: stored.background_sync,
            live_updates: stored.live_updates,
            class_mode: stored.class_mode,
            assistant: stored.assistant,
            calendar_sync: stored.calendar_sync,
            onboarded: stored.onboarded,
            onboarding_pending: stored.onboarding_pending,
            student: stored.student,
            wrapped_seen: dedup_sorted(stored.wrapped_seen),
            wrapped_hide_grades: dedup_sorted(stored.wrapped_hide_grades),
            wrapped_hide_name: stored.wrapped_hide_name,
            wrapped_hide_hostel: stored.wrapped_hide_hostel,
            sync_hours: valid_sync_hours(stored.sync_hours),
            sync_paused,
            sync_otp_misses,
            sync_course: stored.sync_course,
            vtop_compact: stored.vtop_compact,
            vtop_desktop: stored.vtop_desktop,
            semester_picker: stored.semester_picker,
            outing_contact: stored.outing_contact,
            download_folder: stored.download_folder,
            notify_off,
            tuned,
            mess_timings: stored.mess_timings,
            mess_sheet: stored.mess_sheet,
        }
    }
}

/// Parses Flutter-era SharedPreferences values into a normalized [`Settings`].
pub fn from_prefs(prefs: &HashMap<String, PrefValue>) -> Settings {
    let mut s = Settings::default();

    let bool_of = |key: &str| match prefs.get(key) {
        Some(PrefValue::Bool { value }) => Some(*value),
        _ => None,
    };
    let int_of = |key: &str| match prefs.get(key) {
        Some(PrefValue::Int { value }) => Some(*value),
        _ => None,
    };
    let str_of = |key: &str| match prefs.get(key) {
        Some(PrefValue::Str { value }) => Some(value.as_str()),
        _ => None,
    };
    let str_set_of = |key: &str| match prefs.get(key) {
        Some(PrefValue::StrSet { values }) => Some(dedup_sorted(values.clone())),
        _ => None,
    };

    if let Some(v) = bool_of("settings_show_skip_advice") {
        s.show_skip_advice = v;
    }
    if let Some(v) = bool_of("settings_calculated_insights") {
        s.calculated_insights = v;
    }
    if let Some(v) = bool_of("settings_storage_note_seen") {
        s.storage_note_seen = v;
    }
    if let Some(raw) = str_of("settings_otp_source") {
        s.otp_source = match raw {
            "forwarding" => Some(OtpSource::Forwarding),
            "gmail" => Some(OtpSource::Gmail),
            _ => None,
        };
    }
    if let Some(v) = bool_of("settings_haptics") {
        s.haptics = v;
    }
    if let Some(v) = bool_of("settings_auto_refresh") {
        s.auto_refresh = v;
    }
    if let Some(v) = bool_of("settings_show_background_errors") {
        s.show_background_errors = v;
    }
    if let Some(raw) = str_of("settings_timetable_view_mode") {
        s.timetable_view = match raw {
            "agenda" => TimetableViewMode::Agenda,
            "weekly" => TimetableViewMode::Weekly,
            _ => TimetableViewMode::Agenda,
        };
    }
    if let Some(raw) = str_of("settings_theme_mode") {
        s.theme_mode = match raw {
            "system" => ThemeMode::System,
            "light" => ThemeMode::Light,
            "dark" => ThemeMode::Dark,
            _ => ThemeMode::System,
        };
    }
    s.color_choice = str_of("settings_colors").map(str::to_owned).or_else(|| {
        bool_of("settings_dynamic_color")
            .filter(|&on| on)
            .map(|_| WALLPAPER.to_owned())
    });
    if let Some(v) = bool_of("settings_pure_black") {
        s.pure_black = v;
    }
    if let Some(v) = int_of("settings_display_size") {
        s.display_size = valid_display_size(v);
    }
    s.avatar_path = str_of("settings_avatar_path").map(str::to_owned);
    if let Some(raw) = str_of("settings_nav_tabs") {
        s.nav_tabs = normalize_nav_tabs(raw.split(',').map(str::to_owned));
    }
    if let Some(v) = bool_of("dev_always_show") {
        s.developer_enabled = v;
    }
    if let Some(v) = bool_of("dev_inspect_traffic") {
        s.inspect_traffic = v;
    }
    if let Some(v) = bool_of("dev_http_engine") {
        s.http_engine = v;
    }
    if let Some(v) = bool_of("settings_background_sync") {
        s.background_sync = v;
    }
    if let Some(v) = bool_of("settings_live_updates") {
        s.live_updates = v;
    }
    if let Some(v) = bool_of("settings_class_mode") {
        s.class_mode = v;
    }
    if let Some(v) = bool_of("settings_assistant") {
        s.assistant = v;
    }
    if let Some(v) = bool_of("settings_calendar_sync") {
        s.calendar_sync = v;
    }
    if let Some(v) = bool_of("settings_onboarded") {
        s.onboarded = v;
    }
    if let Some(v) = bool_of("settings_onboarding_pending") {
        s.onboarding_pending = v;
    }
    s.student = str_of("settings_student").map(str::to_owned);
    if let Some(v) = str_set_of("settings_wrapped_seen") {
        s.wrapped_seen = v;
    }
    if let Some(v) = str_set_of("settings_wrapped_hide_grades") {
        s.wrapped_hide_grades = v;
    }
    if let Some(v) = bool_of("settings_wrapped_hide_name") {
        s.wrapped_hide_name = v;
    }
    if let Some(v) = bool_of("settings_wrapped_hide_hostel") {
        s.wrapped_hide_hostel = v;
    }
    if let Some(v) = int_of("settings_sync_hours") {
        s.sync_hours = valid_sync_hours(v);
    }
    let paused = str_of("settings_sync_paused")
        .filter(|p| !p.is_empty())
        .map(str::to_owned);
    let misses = int_of("settings_sync_otp_misses").unwrap_or(0).max(0);
    s.sync_otp_misses = if paused.is_some() { 0 } else { misses };
    s.sync_paused = paused;
    s.sync_course = str_of("settings_sync_course").map(str::to_owned);

    for kind in ALL_CHANGE_KINDS {
        if bool_of(notify_pref_key(kind)) == Some(false) {
            s.notify_off.push(kind);
        }
    }
    s.notify_off.sort();

    for key in TunableKey::ALL {
        let spec = key.spec();
        if let Some(v) = int_of(spec.pref_key) {
            let clamped = v.clamp(spec.min, spec.max);
            if clamped != spec.default {
                s.tuned.insert(spec.pref_key.to_owned(), clamped);
            }
        }
    }

    s
}

/// Applies the [`LEGACY_PREF_KEYS`] values over `s`.
pub fn apply_legacy(s: &mut Settings, prefs: &HashMap<String, PrefValue>) {
    let bool_of = |key: &str| match prefs.get(key) {
        Some(PrefValue::Bool { value }) => Some(*value),
        _ => None,
    };
    let str_of = |key: &str| match prefs.get(key) {
        Some(PrefValue::Str { value }) if !value.is_empty() => Some(value.clone()),
        _ => None,
    };
    if let Some(v) = bool_of("settings/settings_vtop_compact_mode") {
        s.vtop_compact = v;
    }
    if let Some(v) = bool_of("settings/settings_vtop_desktop_mode") {
        s.vtop_desktop = v;
    }
    if let Some(v) = str_of("settings/outing_contact_number") {
        s.outing_contact = Some(v);
    }
    if let Some(uri) = str_of("downloads/tree") {
        s.download_folder = DownloadFolder::Chosen { uri };
    } else if bool_of("downloads/asked") == Some(true) {
        s.download_folder = DownloadFolder::Default;
    }
}

fn notify_pref_key(kind: ChangeKind) -> &'static str {
    match kind {
        ChangeKind::Attendance => "settings_notify_attendance",
        ChangeKind::Marks => "settings_notify_marks",
        ChangeKind::Timetable => "settings_notify_timetable",
        ChangeKind::Exams => "settings_notify_exams",
        ChangeKind::Grades => "settings_notify_grades",
        ChangeKind::Outing => "settings_notify_outing",
        ChangeKind::Files => "settings_notify_files",
        ChangeKind::Calendar => "settings_notify_calendar",
    }
}

fn default_nav_tabs() -> Vec<String> {
    vec![
        "timetable".to_owned(),
        "attendance".to_owned(),
        NAV_TABS_MORE.to_owned(),
    ]
}

pub fn normalize_nav_tabs(ids: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut clean = Vec::new();
    for raw in ids {
        let trimmed = raw.trim();
        if trimmed.is_empty() || clean.iter().any(|existing: &String| existing == trimmed) {
            continue;
        }
        clean.push(trimmed.to_owned());
    }
    if clean
        .iter()
        .take(NAV_TABS_MAX)
        .any(|id| id == NAV_TABS_MORE)
    {
        clean.truncate(NAV_TABS_MAX);
        return clean;
    }
    let mut out: Vec<String> = clean
        .into_iter()
        .filter(|id| id != NAV_TABS_MORE)
        .take(NAV_TABS_MAX - 1)
        .collect();
    out.push(NAV_TABS_MORE.to_owned());
    out
}

pub fn valid_display_size(value: i32) -> i32 {
    if DISPLAY_SIZES.contains(&value) {
        value
    } else {
        DISPLAY_SIZE_DEFAULT
    }
}

pub fn valid_sync_hours(value: i32) -> i32 {
    if SYNC_HOURS.contains(&value) {
        value
    } else {
        SYNC_HOURS_DEFAULT
    }
}

fn dedup_sorted(items: Vec<String>) -> Vec<String> {
    items
        .into_iter()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

// ---------------------------------------------------------------------------
// Settings screen rows metadata table (from settings/rows.rs)
// ---------------------------------------------------------------------------

/// A page (or part of one) described here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum SettingsPage {
    /// The hub: a row for each page below, with a summary of it.
    Main,
    Account,
    Notifications,
    Appearance,
    /// Numbers & insights; onboarding shows it too (where its guide row draws nothing).
    Insights,
    CalendarApps,
    MessDownloads,
    Advanced,
    /// The Live updates group alone, as onboarding shows it.
    LiveUpdates,
    Developer,
}

/// What only the platform knows: the phone's features and the build, and the account's standing.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct SettingsHost {
    pub demo: bool,
    /// VTOP rejected the saved password.
    pub rejected: bool,
    pub live_updates: bool,
    pub class_mode: bool,
    pub assistant: bool,
    pub http_engine: bool,
    pub debuggable: bool,
    /// OTP auto-fill is set up and working, so checks in the background can sign in.
    pub otp_ready: bool,
    /// The OTP auto-fill row's warning, when it has one.
    pub otp_warning: Option<String>,
    /// Android lets the app turn Do Not Disturb on.
    pub dnd_access: bool,
    /// Android shows the app's Live updates as such, not as plain notifications.
    pub live_promoted: bool,
    /// The semester pages show, short ("Fall 2026-27").
    pub semester: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum SettingIcon {
    BellRing,
    CalendarCheck,
    CalendarMinus,
    CalendarRange,
    CalendarX,
    CircleMinus,
    CircleUser,
    ClipboardList,
    Cookie,
    Database,
    Download,
    FlaskConical,
    History,
    KeySquare,
    Bug,
    Palette,
    Radio,
    RefreshCcw,
    RefreshCw,
    RotateCw,
    Scan,
    Sparkles,
    Trash,
    Unplug,
    Utensils,
    Wrench,
    Zap,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum RowTone {
    Warning,
    Danger,
}

/// A setting that is one switch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum SwitchKey {
    AutoRefresh,
    SemesterPicker,
    CalculatedInsights,
    ShowSkipAdvice,
    LiveUpdates,
    InspectTraffic,
    HttpEngine,
    ShowBackgroundErrors,
    /// VTOP's web view toolbar, not a settings row.
    VtopCompact,
    VtopDesktop,
}

/// Something a row does on the phone when tapped (after its confirmation, if it has one).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum SettingAction {
    StateDump,
    SetAccount,
    CopyCookies,
    ClearSession,
    SyncNow,
    TestNotification,
    PreviewLiveUpdates,
    PreviewUpdate,
    ResetTimes,
    ClearSemester,
    ClearAll,
    ResetSemester,
    DropHistory,
    ClearAttendance,
    SimulateChanges,
}

/// A row or group the platform draws itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum CustomRow {
    Semester,
    OtpAutofill,
    /// "Check for changes": its card, how often and what it tells about.
    BackgroundSync,
    Connection,
    AttendanceGuide,
    AllowLiveUpdates,
    ClassMode,
    Assistant,
    Calendar,
    Appearance,
    DownloadFolder,
    MessTimings,
    SignOut,
    DeveloperOptions,
    DeveloperTiles,
    Server,
    ServerDevice,
}

/// A dialog that has to be accepted first; `wait_s` seconds pass before it can be.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct SettingConfirm {
    pub title: String,
    pub body: String,
    pub accept: String,
    pub icon: SettingIcon,
    pub danger: bool,
    pub wait_s: u32,
}

/// What every tappable row shows.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct RowItem {
    pub tag: String,
    pub icon: Option<SettingIcon>,
    pub label: String,
    pub detail: String,
    pub tone: Option<RowTone>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum SettingRow {
    /// Starts a group: the rows after it, up to the next `Section` or `Block`, sit in it.
    Section {
        title: Option<String>,
        footer: Option<String>,
        /// A short note at the title's end (a count).
        note: Option<String>,
    },
    /// A whole group the platform draws.
    Block {
        id: CustomRow,
    },
    Custom {
        id: CustomRow,
    },
    Switch {
        item: RowItem,
        key: SwitchKey,
        on: bool,
        enabled: bool,
        /// Asked before turning on; turning off asks nothing.
        confirm: Option<SettingConfirm>,
    },
    /// A tunable: `shown` is its value with the unit, `default_shown` the default when it differs.
    Number {
        item: RowItem,
        key: TunableKey,
        value: i32,
        shown: String,
        default_shown: Option<String>,
        /// The edit dialog's note.
        note: String,
        min: i32,
        max: i32,
    },
    /// Opens the screen with route id `to`.
    Link {
        item: RowItem,
        to: String,
    },
    /// Opens settings page `page`, titled with the item's label; its detail sums the page up.
    Page {
        item: RowItem,
        page: SettingsPage,
    },
    Action {
        item: RowItem,
        action: SettingAction,
        enabled: bool,
        /// A helper for testing, not a setting: drawn with a cookie-shaped icon.
        helper: bool,
        confirm: Option<SettingConfirm>,
    },
}

const INSIGHTS_DISCLAIMER: &str = "Totals, GPAs, attendance projections, cross-page views and \
calculators are computed by the app from VTOP data. They can be inaccurate or out of date. Always \
cross-verify important numbers directly on VTOP. The app isn't responsible for any issues caused \
by relying on these numbers.";

const SKIP_DISCLAIMER: &str = "These are estimates from VTOP's attendance, your timetable and the \
academic calendar. They can be wrong, for example when a day follows another day's timetable or a \
holiday is announced late. Check VTOP before you skip a class. The app isn't responsible for \
attendance you lose by relying on these numbers.";

/// Developer's "Refresh times", in order.
pub const REFRESH_TIMES: [TunableKey; 20] = [
    TunableKey::PageMaxAge,
    TunableKey::JustFetched,
    TunableKey::CalendarMaxAge,
    TunableKey::SweepMaxAge,
    TunableKey::SweepCooldown,
    TunableKey::SweepQuick,
    TunableKey::SlowPage,
    TunableKey::FetchLanes,
    TunableKey::FetchLanesMin,
    TunableKey::FetchLanesMax,
    TunableKey::SlowFetch,
    TunableKey::QueueDrop,
    TunableKey::QueueUserWeight,
    TunableKey::QueueShownWeight,
    TunableKey::QueueScreenWeight,
    TunableKey::QueueSyncWeight,
    TunableKey::QueueSweepWeight,
    TunableKey::QueueHistoryWeight,
    TunableKey::QueueWaiterWeight,
    TunableKey::QueueAgeWeight,
];

/// The hub's rows, in order: the page, its row's tag, icon and title.
pub const GROUPS: [(SettingsPage, &str, SettingIcon, &str); 7] = [
    (
        SettingsPage::Account,
        "settings.group.account",
        SettingIcon::CircleUser,
        "Account & semester",
    ),
    (
        SettingsPage::Notifications,
        "settings.group.notifications",
        SettingIcon::BellRing,
        "Notifications & updates",
    ),
    (
        SettingsPage::Appearance,
        "settings.group.appearance",
        SettingIcon::Palette,
        "Appearance",
    ),
    (
        SettingsPage::Insights,
        "settings.group.insights",
        SettingIcon::Sparkles,
        "Numbers & insights",
    ),
    (
        SettingsPage::CalendarApps,
        "settings.group.calendar_apps",
        SettingIcon::CalendarCheck,
        "Calendar & apps",
    ),
    (
        SettingsPage::MessDownloads,
        "settings.group.mess_downloads",
        SettingIcon::Utensils,
        "Mess & downloads",
    ),
    (
        SettingsPage::Advanced,
        "settings.group.advanced",
        SettingIcon::Wrench,
        "Advanced",
    ),
];

/// `page`'s rows for `settings` on a phone like `host`.
pub fn settings_rows(
    page: SettingsPage,
    settings: Settings,
    host: SettingsHost,
) -> Vec<SettingRow> {
    let mut rows = Vec::new();
    page_rows(page, &mut rows, &settings, &host);
    rows
}

fn page_rows(page: SettingsPage, rows: &mut Vec<SettingRow>, s: &Settings, host: &SettingsHost) {
    match page {
        SettingsPage::Main => main_page(rows, s, host),
        SettingsPage::Account => account(rows, s, host),
        SettingsPage::Notifications => notifications(rows, s, host),
        SettingsPage::Appearance => rows.push(block(CustomRow::Appearance)),
        SettingsPage::Insights => insights(rows, s),
        SettingsPage::CalendarApps => calendar_apps(rows, host),
        SettingsPage::MessDownloads => {
            rows.push(group());
            rows.push(custom(CustomRow::MessTimings));
            rows.push(custom(CustomRow::DownloadFolder));
        }
        SettingsPage::Advanced => advanced(rows, s, host),
        SettingsPage::LiveUpdates => live_updates(rows, s, host),
        SettingsPage::Developer => developer(rows, s, host),
    }
}

fn main_page(rows: &mut Vec<SettingRow>, s: &Settings, host: &SettingsHost) {
    rows.push(group());
    for (page, tag, icon, title) in GROUPS {
        let warn = if page == SettingsPage::Advanced {
            rows.push(group());
            None
        } else {
            let mut inner = Vec::new();
            page_rows(page, &mut inner, s, host);
            inner.iter().find_map(|row| warning(row, s, host))
        };
        let item = RowItem {
            tone: warn.is_some().then_some(RowTone::Warning),
            ..item(
                tag,
                icon,
                title,
                &warn.unwrap_or_else(|| summary(page, s, host)),
            )
        };
        rows.push(SettingRow::Page { item, page });
    }
}

fn warning(row: &SettingRow, s: &Settings, host: &SettingsHost) -> Option<String> {
    match row {
        SettingRow::Link { item, .. }
        | SettingRow::Switch { item, .. }
        | SettingRow::Action { item, .. } => {
            (item.tone == Some(RowTone::Warning)).then(|| item.detail.clone())
        }
        SettingRow::Custom { id } | SettingRow::Block { id } => match id {
            CustomRow::OtpAutofill => host.otp_warning.clone(),
            CustomRow::BackgroundSync => s
                .sync_paused
                .as_deref()
                .filter(|_| s.background_sync && host.otp_ready)
                .map(|saved| format!("Paused: {}", PauseReason::parse(saved).text())),
            CustomRow::ClassMode => (host.class_mode && s.class_mode && !host.dnd_access)
                .then(|| "Allow Do Not Disturb access".into()),
            CustomRow::AllowLiveUpdates => {
                (!host.live_promoted).then(|| "Allow Live updates".into())
            }
            _ => None,
        },
        _ => None,
    }
}

fn summary(page: SettingsPage, s: &Settings, host: &SettingsHost) -> String {
    let on_off = |on: bool, yes: &str, no: &str| Some(if on { yes } else { no }.to_owned());
    let parts: Vec<Option<String>> = match page {
        SettingsPage::Account => vec![
            Some(
                host.semester
                    .clone()
                    .unwrap_or_else(|| "Semester not chosen".into()),
            ),
            on_off(host.otp_ready, "OTP auto-fill on", "OTP auto-fill off").filter(|_| !host.demo),
        ],
        SettingsPage::Notifications => vec![
            if s.background_sync && host.otp_ready {
                Some(every(s.sync_hours))
            } else {
                Some("Not checking for changes".into())
            },
            (host.live_updates && s.live_updates).then(|| "Live updates on".into()),
            (host.class_mode && s.class_mode).then(|| "Silent in class".into()),
        ],
        SettingsPage::Appearance => vec![
            Some(
                match s.theme_mode {
                    ThemeMode::System => "System theme",
                    ThemeMode::Light => "Light",
                    ThemeMode::Dark => "Dark",
                }
                .into(),
            ),
            (s.pure_black && s.theme_mode != ThemeMode::Light).then(|| "Pure black".into()),
        ],
        SettingsPage::Insights => vec![
            on_off(s.calculated_insights, "On", "Off"),
            s.effective_skip_advice()
                .then(|| "Classes you can skip".into()),
        ],
        SettingsPage::CalendarApps => vec![
            on_off(s.calendar_sync, "Calendar on", "Calendar off"),
            (host.assistant && s.assistant).then(|| "Assistant on".into()),
            (!host.demo).then(|| "Connected apps".into()),
        ],
        SettingsPage::MessDownloads => vec![
            on_off(
                s.mess_timings.is_some(),
                "Your mess timings",
                "VIT-AP timings",
            ),
            on_off(
                matches!(s.download_folder, DownloadFolder::Chosen { .. }),
                "Your folder",
                "Downloads",
            ),
        ],
        SettingsPage::Advanced => vec![
            (!host.demo).then(|| "How the app reaches VTOP".into()),
            Some("Activity".into()),
            s.developer_enabled.then(|| "Developer".into()),
        ],
        SettingsPage::Main | SettingsPage::LiveUpdates | SettingsPage::Developer => Vec::new(),
    };
    parts.into_iter().flatten().collect::<Vec<_>>().join(" · ")
}

fn every(hours: i32) -> String {
    if hours == 24 {
        "Daily checks".into()
    } else {
        format!("Every {hours} h")
    }
}

fn account(rows: &mut Vec<SettingRow>, s: &Settings, host: &SettingsHost) {
    rows.push(group());
    if !host.demo {
        let (detail, tone) = if host.rejected {
            ("VTOP rejected the saved password", Some(RowTone::Warning))
        } else {
            ("VTOP sign-in, server and linked phones", None)
        };
        let item = RowItem {
            tone,
            ..item(
                "settings.account",
                SettingIcon::CircleUser,
                "Your account",
                detail,
            )
        };
        rows.push(link(item, "account"));
    }
    rows.push(custom(CustomRow::Semester));
    rows.push(switch(
        item(
            "settings.semester_picker",
            SettingIcon::CalendarRange,
            "Show another semester on pages",
            "On Exams, Marks, Grades and Calendar",
        ),
        SwitchKey::SemesterPicker,
        s.semester_picker,
    ));
    if !host.demo {
        rows.push(custom(CustomRow::OtpAutofill));
    }
    rows.push(block(CustomRow::SignOut));
}

fn notifications(rows: &mut Vec<SettingRow>, s: &Settings, host: &SettingsHost) {
    rows.push(block(CustomRow::BackgroundSync));
    rows.push(group());
    rows.push(switch(
        item(
            "settings.auto_refresh",
            SettingIcon::RefreshCcw,
            "Keep pages up to date",
            "When you open a page, and when you come back to the app",
        ),
        SwitchKey::AutoRefresh,
        s.auto_refresh,
    ));
    rows.push(link(
        item(
            "settings.sync_history",
            SettingIcon::History,
            "Sync history",
            "Every check, and what it told you",
        ),
        "sync_history",
    ));
    live_updates(rows, s, host);
    if host.class_mode {
        rows.push(block(CustomRow::ClassMode));
    }
}

fn calendar_apps(rows: &mut Vec<SettingRow>, host: &SettingsHost) {
    rows.push(block(CustomRow::Calendar));
    if host.assistant {
        rows.push(block(CustomRow::Assistant));
    }
    if !host.demo {
        rows.push(group());
        rows.push(link(
            item(
                "settings.connected_apps",
                SettingIcon::Unplug,
                "Connected apps",
                "Browser extension and AI apps",
            ),
            "connected_apps",
        ));
    }
}

fn advanced(rows: &mut Vec<SettingRow>, s: &Settings, host: &SettingsHost) {
    rows.push(group());
    if !host.demo {
        rows.push(custom(CustomRow::Connection));
    }
    rows.push(link(
        item(
            "settings.activity",
            SettingIcon::History,
            "Activity",
            "What the app checked on VTOP",
        ),
        "activity.history",
    ));
    if s.developer_enabled {
        let item = RowItem {
            tone: Some(RowTone::Warning),
            ..item(
                "settings.developer",
                SettingIcon::Bug,
                "Developer",
                "Session, cache, refresh times and tools",
            )
        };
        rows.push(link(item, "developer"));
    }
}

fn insights(rows: &mut Vec<SettingRow>, s: &Settings) {
    let on = s.calculated_insights;
    rows.push(section("Insights", None));
    rows.push(SettingRow::Switch {
        item: item(
            "settings.calculated_insights",
            SettingIcon::Sparkles,
            "Calculated insights",
            "Totals, GPAs, projections, and calculators derived from VTOP",
        ),
        key: SwitchKey::CalculatedInsights,
        on,
        enabled: true,
        confirm: Some(SettingConfirm {
            title: "Calculated insights".into(),
            body: INSIGHTS_DISCLAIMER.into(),
            accept: "Accept".into(),
            icon: SettingIcon::Sparkles,
            danger: false,
            wait_s: 5,
        }),
    });
    rows.push(SettingRow::Switch {
        item: item(
            "settings.skip_advice",
            SettingIcon::CalendarMinus,
            "Classes you can skip",
            if on {
                "On attendance and the timetable"
            } else {
                "Turn on Calculated insights first"
            },
        ),
        key: SwitchKey::ShowSkipAdvice,
        on: s.effective_skip_advice(),
        enabled: on,
        confirm: Some(SettingConfirm {
            title: "Classes you can skip".into(),
            body: SKIP_DISCLAIMER.into(),
            accept: "Turn on".into(),
            icon: SettingIcon::CalendarMinus,
            danger: false,
            wait_s: 0,
        }),
    });
    if on {
        rows.push(custom(CustomRow::AttendanceGuide));
    }
}

fn live_updates(rows: &mut Vec<SettingRow>, s: &Settings, host: &SettingsHost) {
    if !host.live_updates {
        return;
    }
    rows.push(section(
        "On your lock screen",
        Some("On the lock screen and in the status bar, from what the app has saved."),
    ));
    rows.push(switch(
        item(
            "settings.live_updates",
            SettingIcon::Radio,
            "Live updates",
            "The class on now and the next one; an exam paper on its day; an outing request until VTOP decides",
        ),
        SwitchKey::LiveUpdates,
        s.live_updates,
    ));
    if s.live_updates {
        rows.push(custom(CustomRow::AllowLiveUpdates));
    }
}

fn developer(rows: &mut Vec<SettingRow>, s: &Settings, host: &SettingsHost) {
    rows.push(block(CustomRow::DeveloperOptions));
    rows.push(section("What happened", None));
    rows.push(custom(CustomRow::DeveloperTiles));
    if host.debuggable {
        rows.push(action(
            item(
                "dev.state_dump",
                SettingIcon::ClipboardList,
                "Write state dump",
                "files/state.json, as the vitapmate.DUMP broadcast",
            ),
            SettingAction::StateDump,
        ));
    }
    rows.push(switch(
        item(
            "dev.inspect_traffic",
            SettingIcon::Scan,
            "Inspect traffic",
            "Wi-Fi proxy and user CAs, from the next launch",
        ),
        SwitchKey::InspectTraffic,
        s.inspect_traffic,
    ));
    if host.http_engine {
        rows.push(switch(
            item(
                "dev.http_engine",
                SettingIcon::Zap,
                "HttpEngine",
                "Android 14+, HTTP/3; from the next launch",
            ),
            SwitchKey::HttpEngine,
            s.http_engine,
        ));
    }

    rows.push(section("Session", None));
    rows.push(action(
        item(
            "dev.set_account",
            SettingIcon::KeySquare,
            "Set credentials without checking",
            "Replace the saved ones; VTOP isn't asked",
        ),
        SettingAction::SetAccount,
    ));
    for key in [
        TunableKey::SessionReuse,
        TunableKey::VtopTimeout,
        TunableKey::SessionAnswer,
    ] {
        rows.push(number(s, key));
    }
    rows.push(action(
        item(
            "dev.copy_cookies",
            SettingIcon::Cookie,
            "Copy saved cookies",
            "Cookie-Editor JSON, for a browser",
        ),
        SettingAction::CopyCookies,
    ));
    rows.push(danger(
        "dev.clear_session",
        SettingIcon::Unplug,
        "Clear session",
        "Drop VTOP's cookies; the next fetch signs in again",
        SettingAction::ClearSession,
        (
            "Clear the session?",
            "The saved VTOP session is dropped. Your account stays; the next fetch signs in again, and VTOP may ask for an OTP.",
            "Clear",
        ),
    ));

    rows.push(section(
        "Refresh",
        Some("Keep pages up to date and Check for changes are in Settings → Notifications & updates."),
    ));
    rows.push(switch(
        item(
            "dev.background_errors",
            SettingIcon::BellRing,
            "Show background errors",
            "Toasts when automatic refreshes fail",
        ),
        SwitchKey::ShowBackgroundErrors,
        s.show_background_errors,
    ));
    rows.push(gated(
        item(
            "dev.sync_now",
            SettingIcon::RefreshCw,
            "Run background sync now",
            if s.background_sync {
                "Once, in the background, as a scheduled run would"
            } else {
                "Turn on Check for changes in Settings first"
            },
        ),
        SettingAction::SyncNow,
        s.background_sync,
    ));
    rows.push(action(
        item(
            "dev.test_notification",
            SettingIcon::BellRing,
            "Show a test notification",
            "A sample change, the way background sync posts them",
        ),
        SettingAction::TestNotification,
    ));
    if host.live_updates {
        rows.push(gated(
            item(
                "dev.live_preview",
                SettingIcon::Radio,
                "Preview live updates",
                if s.live_updates {
                    "A sample class on now and an approved outing"
                } else {
                    "Turn on Live updates in Settings first"
                },
            ),
            SettingAction::PreviewLiveUpdates,
            s.live_updates,
        ));
    }
    rows.push(action(
        item(
            "dev.update_preview",
            SettingIcon::Download,
            "Preview an update",
            "The update pill (on the tabs) or the level 5 screen, without Play",
        ),
        SettingAction::PreviewUpdate,
    ));

    let changed = REFRESH_TIMES
        .iter()
        .filter(|&&key| s.tunable(key) != key.spec().default)
        .count();
    rows.push(SettingRow::Section {
        title: Some("Refresh times".into()),
        footer: None,
        note: (changed > 0).then(|| format!("{changed} changed")),
    });
    rows.extend(REFRESH_TIMES.iter().map(|&key| number(s, key)));
    rows.push(action(
        item(
            "dev.reset_times",
            SettingIcon::RotateCw,
            "Reset times",
            "Every number on this page back to its default",
        ),
        SettingAction::ResetTimes,
    ));

    rows.push(section(
        "Saved data",
        Some("Pages fetch again when they open. You stay signed in."),
    ));
    rows.push(danger(
        "dev.clear_semester",
        SettingIcon::Database,
        "Clear this semester's cache",
        "Its pages, class histories and marks seen",
        SettingAction::ClearSemester,
        (
            "Clear this semester's cache?",
            "Every saved page of the semester shown is removed from this phone, with class histories and when marks were first seen.",
            "Clear",
        ),
    ));
    rows.push(danger(
        "dev.clear_all",
        SettingIcon::Trash,
        "Clear all cached pages",
        "Every semester, the profile and grade history",
        SettingAction::ClearAll,
        (
            "Clear all cached pages?",
            "Every saved page of every semester, the profile and the grade history are removed from this phone. The semester list and your pick stay.",
            "Clear",
        ),
    ));
    rows.push(danger(
        "dev.reset_semester",
        SettingIcon::CalendarRange,
        "Reset semester",
        "Ask which semester to show again",
        SettingAction::ResetSemester,
        (
            "Reset the semester?",
            "The app forgets which semester it shows and asks again. Saved pages stay.",
            "Reset",
        ),
    ));
    for (tag, icon, label, detail, what) in [
        (
            "dev.drop_history",
            SettingIcon::CalendarX,
            "Drop latest history entry",
            "Every course, saved until the next refresh",
            SettingAction::DropHistory,
        ),
        (
            "dev.clear_attendance",
            SettingIcon::CircleMinus,
            "Clear attendance",
            "Show it as not posted, until the next refresh",
            SettingAction::ClearAttendance,
        ),
        (
            "dev.simulate_changes",
            SettingIcon::FlaskConical,
            "Simulate VTOP changes",
            "Roll back one class, one score, one slot and one exam; the next fetch finds them",
            SettingAction::SimulateChanges,
        ),
    ] {
        rows.push(SettingRow::Action {
            item: item(tag, icon, label, detail),
            action: what,
            enabled: true,
            helper: true,
            confirm: None,
        });
    }

    rows.push(section(
        "Server",
        Some("Requests carry a short-lived token from your account proof, renewed with a key only this phone holds."),
    ));
    rows.push(custom(CustomRow::Server));
    rows.push(number(s, TunableKey::OtpPoll));
    rows.push(custom(CustomRow::ServerDevice));
}

fn item(tag: &str, icon: SettingIcon, label: &str, detail: &str) -> RowItem {
    RowItem {
        tag: tag.into(),
        icon: Some(icon),
        label: label.into(),
        detail: detail.into(),
        tone: None,
    }
}

fn section(title: &str, footer: Option<&str>) -> SettingRow {
    SettingRow::Section {
        title: Some(title.into()),
        footer: footer.map(Into::into),
        note: None,
    }
}

fn group() -> SettingRow {
    SettingRow::Section {
        title: None,
        footer: None,
        note: None,
    }
}

fn block(id: CustomRow) -> SettingRow {
    SettingRow::Block { id }
}

fn custom(id: CustomRow) -> SettingRow {
    SettingRow::Custom { id }
}

fn link(item: RowItem, to: &str) -> SettingRow {
    SettingRow::Link {
        item,
        to: to.into(),
    }
}

fn switch(item: RowItem, key: SwitchKey, on: bool) -> SettingRow {
    SettingRow::Switch {
        item,
        key,
        on,
        enabled: true,
        confirm: None,
    }
}

fn action(item: RowItem, action: SettingAction) -> SettingRow {
    SettingRow::Action {
        item,
        action,
        enabled: true,
        helper: false,
        confirm: None,
    }
}

fn gated(item: RowItem, action: SettingAction, enabled: bool) -> SettingRow {
    SettingRow::Action {
        item,
        action,
        enabled,
        helper: false,
        confirm: None,
    }
}

fn danger(
    tag: &str,
    icon: SettingIcon,
    label: &str,
    detail: &str,
    what: SettingAction,
    (title, body, accept): (&str, &str, &str),
) -> SettingRow {
    SettingRow::Action {
        item: RowItem {
            tone: Some(RowTone::Danger),
            ..item(tag, icon, label, detail)
        },
        action: what,
        enabled: true,
        helper: false,
        confirm: Some(SettingConfirm {
            title: title.into(),
            body: body.into(),
            accept: accept.into(),
            icon: SettingIcon::Trash,
            danger: true,
            wait_s: 0,
        }),
    }
}

fn number(s: &Settings, key: TunableKey) -> SettingRow {
    let spec = key.spec();
    let value = s.tunable(key);
    let shown = |v: i32| {
        if key == TunableKey::SessionReuse && v == 0 {
            "Any age".to_owned()
        } else {
            format!("{v} {}", spec.unit)
        }
    };
    SettingRow::Number {
        item: RowItem {
            tag: format!("dev.{}", spec.pref_key.trim_start_matches("dev_")),
            icon: None,
            label: spec.title.into(),
            detail: spec.note.into(),
            tone: None,
        },
        key,
        value,
        shown: shown(value),
        default_shown: (value != spec.default).then(|| format!("Default {}", shown(spec.default))),
        note: format!(
            "{}. Default {} {}; {} to {}.",
            spec.note, spec.default, spec.unit, spec.min, spec.max
        ),
        min: spec.min,
        max: spec.max,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn switch_of(rows: &[SettingRow], want: SwitchKey) -> (bool, bool) {
        rows.iter()
            .find_map(|row| match row {
                SettingRow::Switch {
                    key, on, enabled, ..
                } if *key == want => Some((*on, *enabled)),
                _ => None,
            })
            .unwrap()
    }

    fn hub(s: &Settings, host: &SettingsHost) -> Vec<(SettingsPage, String, bool)> {
        settings_rows(SettingsPage::Main, s.clone(), host.clone())
            .into_iter()
            .filter_map(|row| match row {
                SettingRow::Page { item, page } => {
                    Some((page, item.detail, item.tone == Some(RowTone::Warning)))
                }
                _ => None,
            })
            .collect()
    }

    fn phone() -> SettingsHost {
        SettingsHost {
            live_updates: true,
            class_mode: true,
            assistant: true,
            otp_ready: true,
            dnd_access: true,
            live_promoted: true,
            semester: Some("Fall 2026-27".into()),
            ..SettingsHost::default()
        }
    }

    #[derive(Debug, PartialEq)]
    enum Reach {
        Switch(SwitchKey),
        Custom(CustomRow),
        Link(String),
    }

    #[test]
    fn defaults_and_tunables_table_match_contract() {
        let s = Settings::default();
        assert!(!s.show_skip_advice);
        assert!(!s.calculated_insights);
        assert!(s.haptics);
        assert!(s.auto_refresh);
        assert!(s.semester_picker);
        assert_eq!(s.timetable_view, TimetableViewMode::Agenda);
        assert_eq!(s.theme_mode, ThemeMode::System);
        assert_eq!(s.display_size, 100);
        assert_eq!(s.nav_tabs, vec!["timetable", "attendance", "more"]);
        assert!(s.http_engine);
        assert_eq!(s.sync_hours, 3);
        assert_eq!(s.download_folder, DownloadFolder::Unasked);
        assert_eq!(s.mess_windows().len(), 4);

        let all = tunables();
        assert_eq!(all.len(), 31);
        for info in &all {
            assert_eq!(TunableKey::from_pref_key(&info.pref_key), Some(info.key));
            assert_eq!(s.tunable(info.key), info.default);
            assert!(info.min <= info.default && info.default <= info.max);
        }
    }

    #[test]
    fn settings_apply_validation_and_stored_roundtrip() {
        let mut s = Settings::default();
        s.apply(SettingChange::DisplaySize { value: 999 });
        assert_eq!(s.display_size, 100);
        s.apply(SettingChange::DisplaySize { value: 90 });
        assert_eq!(s.display_size, 90);
        s.apply(SettingChange::SyncHours { value: 5 });
        assert_eq!(s.sync_hours, 3);
        s.apply(SettingChange::SyncHours { value: 12 });
        assert_eq!(s.sync_hours, 12);
        s.apply(SettingChange::NavTabs {
            ids: vec!["a".into(), "b".into(), "c".into(), "d".into(), "e".into()],
        });
        assert_eq!(s.nav_tabs, vec!["a", "b", "c", "d", "more"]);
        s.apply(SettingChange::Tunable {
            key: TunableKey::FetchLanes,
            value: Some(999),
        });
        assert_eq!(s.tunable(TunableKey::FetchLanes), 40);
        s.apply(SettingChange::SyncHealth {
            paused: Some("no_code".into()),
            otp_misses: 5,
        });
        assert_eq!(s.sync_paused.as_deref(), Some("no_code"));
        assert_eq!(s.sync_otp_misses, 0);

        let stored = StoredSettings::from(&s);
        let json = serde_json::to_string(&stored).unwrap();
        let parsed: StoredSettings = serde_json::from_str(&json).unwrap();
        assert_eq!(Settings::from(parsed), s);
    }

    #[test]
    fn prefs_import_and_legacy_migration() {
        let mut prefs = HashMap::from([
            (
                "settings_otp_source".into(),
                PrefValue::Str {
                    value: "gmail".into(),
                },
            ),
            (
                "settings_dynamic_color".into(),
                PrefValue::Bool { value: true },
            ),
            (
                "settings_display_size".into(),
                PrefValue::Int { value: 110 },
            ),
            (
                "settings_notify_exams".into(),
                PrefValue::Bool { value: false },
            ),
            ("dev_fetch_lanes".into(), PrefValue::Int { value: 4 }),
        ]);
        let mut s = from_prefs(&prefs);
        assert_eq!(s.otp_source, Some(OtpSource::Gmail));
        assert_eq!(s.color_choice.as_deref(), Some("wallpaper"));
        assert_eq!(s.display_size, 110);
        assert_eq!(s.notify_off, vec![ChangeKind::Exams]);
        assert_eq!(s.tunable(TunableKey::FetchLanes), 4);

        prefs.insert(
            "downloads/tree".into(),
            PrefValue::Str {
                value: "content://tree".into(),
            },
        );
        prefs.insert(
            "settings/settings_vtop_desktop_mode".into(),
            PrefValue::Bool { value: true },
        );
        apply_legacy(&mut s, &prefs);
        assert!(s.vtop_desktop);
        assert_eq!(
            s.download_folder,
            DownloadFolder::Chosen {
                uri: "content://tree".into(),
            }
        );
    }

    #[test]
    fn every_option_is_on_one_hub_page() {
        let host = phone();
        let s = Settings {
            calculated_insights: true,
            live_updates: true,
            class_mode: true,
            developer_enabled: true,
            ..Settings::default()
        };
        let pages: Vec<_> = hub(&s, &host).into_iter().map(|(page, ..)| page).collect();
        assert_eq!(pages, GROUPS.map(|(page, ..)| page));
        let reach: Vec<(SettingsPage, Reach)> = pages
            .iter()
            .flat_map(|&page| {
                settings_rows(page, s.clone(), host.clone())
                    .into_iter()
                    .filter_map(move |row| match row {
                        SettingRow::Switch { key, .. } => Some((page, Reach::Switch(key))),
                        SettingRow::Custom { id } | SettingRow::Block { id } => {
                            Some((page, Reach::Custom(id)))
                        }
                        SettingRow::Link { to, .. } => Some((page, Reach::Link(to))),
                        _ => None,
                    })
            })
            .collect();
        use SettingsPage as P;
        let want = [
            (P::Account, Reach::Link("account".into())),
            (P::Account, Reach::Custom(CustomRow::Semester)),
            (P::Account, Reach::Switch(SwitchKey::SemesterPicker)),
            (P::Account, Reach::Custom(CustomRow::OtpAutofill)),
            (P::Account, Reach::Custom(CustomRow::SignOut)),
            (P::Notifications, Reach::Custom(CustomRow::BackgroundSync)),
            (P::Notifications, Reach::Switch(SwitchKey::AutoRefresh)),
            (P::Notifications, Reach::Link("sync_history".into())),
            (P::Notifications, Reach::Switch(SwitchKey::LiveUpdates)),
            (P::Notifications, Reach::Custom(CustomRow::AllowLiveUpdates)),
            (P::Notifications, Reach::Custom(CustomRow::ClassMode)),
            (P::Appearance, Reach::Custom(CustomRow::Appearance)),
            (P::Insights, Reach::Switch(SwitchKey::CalculatedInsights)),
            (P::Insights, Reach::Switch(SwitchKey::ShowSkipAdvice)),
            (P::Insights, Reach::Custom(CustomRow::AttendanceGuide)),
            (P::CalendarApps, Reach::Custom(CustomRow::Calendar)),
            (P::CalendarApps, Reach::Custom(CustomRow::Assistant)),
            (P::CalendarApps, Reach::Link("connected_apps".into())),
            (P::MessDownloads, Reach::Custom(CustomRow::MessTimings)),
            (P::MessDownloads, Reach::Custom(CustomRow::DownloadFolder)),
            (P::Advanced, Reach::Custom(CustomRow::Connection)),
            (P::Advanced, Reach::Link("activity.history".into())),
            (P::Advanced, Reach::Link("developer".into())),
        ];
        for (page, what) in want {
            assert!(
                reach.iter().any(|(p, r)| *p == page && *r == what),
                "{what:?} not on {page:?}"
            );
        }
        assert_eq!(
            reach
                .iter()
                .filter(|(_, r)| *r == Reach::Custom(CustomRow::SignOut))
                .count(),
            1
        );

        let demo = SettingsHost {
            demo: true,
            ..SettingsHost::default()
        };
        for (page, ..) in GROUPS {
            let rows = settings_rows(page, Settings::default(), demo.clone());
            for gone in [CustomRow::OtpAutofill, CustomRow::Connection] {
                assert!(!rows.contains(&SettingRow::Custom { id: gone }));
            }
        }
    }

    #[test]
    fn hub_rows_sum_up_their_page_and_show_its_warning() {
        let paused = Settings {
            background_sync: true,
            sync_paused: Some("no_code".into()),
            ..Settings::default()
        };
        let dark = Settings {
            theme_mode: ThemeMode::Dark,
            pure_black: true,
            ..Settings::default()
        };
        let custom = Settings {
            calendar_sync: true,
            calculated_insights: true,
            show_skip_advice: true,
            mess_timings: Some(Vec::new()),
            background_sync: true,
            sync_hours: 6,
            live_updates: true,
            ..Settings::default()
        };
        let rejected = SettingsHost {
            rejected: true,
            ..phone()
        };
        let no_dnd = SettingsHost {
            dnd_access: false,
            ..phone()
        };
        let class = Settings {
            class_mode: true,
            ..Settings::default()
        };
        use SettingsPage as P;
        let cases = [
            (
                P::Account,
                Settings::default(),
                phone(),
                "Fall 2026-27 · OTP auto-fill on",
                false,
            ),
            (
                P::Account,
                Settings::default(),
                rejected,
                "VTOP rejected the saved password",
                true,
            ),
            (
                P::Notifications,
                Settings::default(),
                phone(),
                "Not checking for changes",
                false,
            ),
            (
                P::Notifications,
                custom.clone(),
                phone(),
                "Every 6 h · Live updates on",
                false,
            ),
            (
                P::Notifications,
                paused,
                phone(),
                "Paused: No code came in time",
                true,
            ),
            (
                P::Notifications,
                class,
                no_dnd,
                "Allow Do Not Disturb access",
                true,
            ),
            (P::Appearance, dark, phone(), "Dark · Pure black", false),
            (P::Insights, Settings::default(), phone(), "Off", false),
            (
                P::Insights,
                custom.clone(),
                phone(),
                "On · Classes you can skip",
                false,
            ),
            (
                P::CalendarApps,
                custom.clone(),
                phone(),
                "Calendar on · Connected apps",
                false,
            ),
            (
                P::MessDownloads,
                Settings::default(),
                phone(),
                "VIT-AP timings · Downloads",
                false,
            ),
            (
                P::MessDownloads,
                custom,
                phone(),
                "Your mess timings · Downloads",
                false,
            ),
            (
                P::Advanced,
                Settings::default(),
                phone(),
                "How the app reaches VTOP · Activity",
                false,
            ),
        ];
        for (page, s, host, detail, warn) in cases {
            let got = hub(&s, &host)
                .into_iter()
                .find(|(p, ..)| *p == page)
                .unwrap();
            assert_eq!((got.1.as_str(), got.2), (detail, warn), "{page:?}");
        }
    }

    #[test]
    fn skip_advice_needs_insights_and_a_switch_saves() {
        let mut s = Settings {
            show_skip_advice: true,
            ..Settings::default()
        };
        let rows = settings_rows(SettingsPage::Insights, s.clone(), SettingsHost::default());
        assert_eq!(switch_of(&rows, SwitchKey::ShowSkipAdvice), (false, false));
        s.apply(SettingChange::Switch {
            key: SwitchKey::CalculatedInsights,
            value: true,
        });
        let rows = settings_rows(SettingsPage::Insights, s, SettingsHost::default());
        assert_eq!(switch_of(&rows, SwitchKey::ShowSkipAdvice), (true, true));
    }

    #[test]
    fn a_changed_tunable_shows_its_default_and_counts() {
        let mut s = Settings::default();
        s.apply(SettingChange::Tunable {
            key: TunableKey::SlowPage,
            value: Some(TunableKey::SlowPage.spec().default + 1),
        });
        let rows = settings_rows(SettingsPage::Developer, s, SettingsHost::default());
        assert!(rows.iter().any(|row| matches!(
            row,
            SettingRow::Section {
                title: Some(title),
                note: Some(note),
                ..
            } if title == "Refresh times" && note == "1 changed"
        )));
        let defaults: Vec<_> = rows
            .iter()
            .filter_map(|row| match row {
                SettingRow::Number {
                    default_shown: Some(shown),
                    ..
                } => Some(shown.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(defaults.len(), 1);
    }
}
