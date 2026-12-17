//! Settings pages as rows: which settings show, in what order, with what text, and when they are
//! enabled. Kotlin draws every page with one list and fills `Custom` and `Block` rows with
//! Android UI (sheets, pickers, permissions); a switch saves through
//! [`SettingChange::Switch`](super::SettingChange::Switch), a number through `Tunable`.

#[cfg(test)]
mod tests;

use super::{DownloadFolder, LiveUpdateKind, Settings, ThemeMode, TunableKey};
use crate::policy::sync_health::SyncHealth;

/// A page (or part of one) described here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum SettingsPage {
    /// The hub: unpacked account/semester rows at the top, a row for each nested page below,
    /// and Sign out at the bottom.
    Main,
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
#[cfg_attr(feature = "ffi", boltffi::data)]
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
    /// Whether the VITian backup session option is available for this account.
    pub vitian_available: bool,
    /// Whether the Connected apps feature flag is enabled.
    pub connected_apps: bool,
    /// Whether the Data saver / Proxy route feature flag is enabled.
    pub proxy: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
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
    MessageSquare,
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
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum RowTone {
    Warning,
    Danger,
}

/// A setting that is one switch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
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
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum SettingAction {
    StateDump,
    SetAccount,
    CopyCookies,
    ClearSession,
    SyncNow,
    TestNotification,
    PreviewLiveUpdates,
    PreviewUpdate,
    PreviewCommunity,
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
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum CustomRow {
    Semester,
    OtpAutofill,
    VitianBackup,
    /// "Check for changes": its card, how often and what it tells about.
    BackgroundSync,
    Connection,
    AttendanceGuide,
    AllowLiveUpdates,
    /// A small card per Live update kind under the Live updates switch; present while the
    /// switch is off too (drawing nothing) so the cards can open and close with it.
    LiveUpdateKinds,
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
    /// Opens the feedback inbox, with its unread count.
    Feedback,
    /// Opens the About / Updates screen with app version details.
    About,
}

/// A dialog that has to be accepted first; `wait_s` seconds pass before it can be.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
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
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct RowItem {
    pub tag: String,
    pub icon: Option<SettingIcon>,
    pub label: String,
    pub detail: String,
    pub tone: Option<RowTone>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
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
const REFRESH_TIMES: [TunableKey; 20] = [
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

/// The hub's nested pages, in order: the page, its row's tag, icon and title.
const GROUPS: [(SettingsPage, &str, SettingIcon, &str); 6] = [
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
#[cfg_attr(feature = "ffi", boltffi::export)]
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

/// The hub: account & semester rows unpacked at top, then a row per nested page (its detail
/// the page's first warning, else its summary), Feedback and Sign out at the bottom.
fn main_page(rows: &mut Vec<SettingRow>, s: &Settings, host: &SettingsHost) {
    account(rows, s, host);
    rows.push(group());
    for (page, tag, icon, title) in GROUPS {
        let warn = if page == SettingsPage::Advanced {
            // Advanced sits apart, and Developer's warning tone marks it rather than a problem.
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
    // In Advanced's group. The demo account reaches nothing.
    if !host.demo && host.connected_apps {
        rows.push(custom(CustomRow::Feedback));
    }
    rows.push(custom(CustomRow::About));
    rows.push(block(CustomRow::SignOut));
}

/// A row's warning, also for the rows the platform draws (from what `host` says of them).
fn warning(row: &SettingRow, s: &Settings, host: &SettingsHost) -> Option<String> {
    match row {
        SettingRow::Link { item, .. }
        | SettingRow::Switch { item, .. }
        | SettingRow::Action { item, .. } => {
            (item.tone == Some(RowTone::Warning)).then(|| item.detail.clone())
        }
        SettingRow::Custom { id } | SettingRow::Block { id } => match id {
            CustomRow::OtpAutofill => host.otp_warning.clone(),
            CustomRow::BackgroundSync => match &s.sync_health {
                SyncHealth::Paused { reason } if s.background_sync && host.otp_ready => {
                    Some(format!("Paused: {}", reason.text()))
                }
                _ => None,
            },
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

/// `page`'s row on the hub, in a few words: what is on.
fn summary(page: SettingsPage, s: &Settings, host: &SettingsHost) -> String {
    let on_off = |on: bool, yes: &str, no: &str| Some(if on { yes } else { no }.to_owned());
    let parts: Vec<Option<String>> = match page {
        SettingsPage::Notifications => vec![
            if s.background_sync && host.otp_ready {
                Some(every(s.sync_hours))
            } else {
                Some("Not checking for changes".into())
            },
            (host.live_updates && s.live_updates).then(|| live_summary(s)),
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
            (!host.demo && host.connected_apps).then(|| "Connected apps".into()),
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
            (!host.demo && host.proxy).then(|| "How the app reaches VTOP".into()),
            (!host.demo).then(|| "Server".into()),
            Some("Activity".into()),
            s.developer_enabled.then(|| "Developer".into()),
        ],
        SettingsPage::Main | SettingsPage::LiveUpdates | SettingsPage::Developer => Vec::new(),
    };
    parts.into_iter().flatten().collect::<Vec<_>>().join(" · ")
}

/// Which Live updates are on, as the hub says it.
fn live_summary(s: &Settings) -> String {
    let on: Vec<LiveUpdateKind> = (LiveUpdateKind::ALL.into_iter())
        .filter(|&k| s.live_update_enabled(k))
        .collect();
    match on.len() {
        0 => "Live updates paused".into(),
        3 => "Live updates on".into(),
        _ => {
            let names: Vec<String> = on.iter().map(LiveUpdateKind::label).collect();
            format!("Live {}", names.join(", ").to_lowercase())
        }
    }
}

/// How often checks run, as the hub says it.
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
            ("VTOP sign-in, account sync and linked devices", None)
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
        if host.vitian_available {
            rows.push(custom(CustomRow::VitianBackup));
        }
    }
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
    // The demo account reaches nothing.
    if !host.demo && host.connected_apps {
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
    if !host.demo && host.proxy {
        rows.push(custom(CustomRow::Connection));
    }
    if !host.demo {
        rows.push(custom(CustomRow::Server));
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
                "Sign-in, saved data, refresh times and tools",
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
        Some("On the lock screen and in the status bar, using data saved on your phone."),
    ));
    rows.push(switch(
        item(
            "settings.live_updates",
            SettingIcon::Radio,
            "Live updates",
            "Shows your current and next class, today's exam papers and pending outing requests.",
        ),
        SwitchKey::LiveUpdates,
        s.live_updates,
    ));
    rows.push(custom(CustomRow::LiveUpdateKinds));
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
        ("Clear the session?", "The saved VTOP session is dropped. Your account stays; the next fetch signs in again, and VTOP may ask for an OTP.", "Clear"),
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
                "Once, in the background on this phone, as a scheduled run would"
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
    rows.push(action(
        item(
            "dev.community_draft",
            SettingIcon::Sparkles,
            "Community draft",
            "See the page before students do",
        ),
        SettingAction::PreviewCommunity,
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
        ("Clear this semester's cache?", "Every saved page of the semester shown is removed from this phone, with class histories and when marks were first seen.", "Clear"),
    ));
    rows.push(danger(
        "dev.clear_all",
        SettingIcon::Trash,
        "Clear all cached pages",
        "Every semester, the profile and grade history",
        SettingAction::ClearAll,
        ("Clear all cached pages?", "Every saved page of every semester, the profile and the grade history are removed from this phone. The semester list and your pick stay.", "Clear"),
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
        Some("Requests are authenticated using a short-lived credential from your verified account, renewed with a key stored only on this phone."),
    ));
    rows.push(custom(CustomRow::Server));
    rows.push(number(s, TunableKey::OtpPoll));
    rows.push(custom(CustomRow::ServerDevice));
}

impl Settings {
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

/// A group with no title.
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

/// An action that works only while `enabled` (its detail says why not).
fn gated(item: RowItem, action: SettingAction, enabled: bool) -> SettingRow {
    SettingRow::Action {
        item,
        action,
        enabled,
        helper: false,
        confirm: None,
    }
}

/// A destructive action in the danger tone, asked first with (title, body, accept).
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
        // Session reuse 0 has no age limit.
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
