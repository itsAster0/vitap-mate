//! Settings pages as rows: which settings show, in what order, with what text, and when they are
//! enabled. Kotlin draws every page with one list and fills `Custom` and `Block` rows with
//! Android UI (sheets, pickers, permissions); a switch saves through
//! [`SettingChange::Switch`](super::SettingChange::Switch), a number through `Tunable`.

#[cfg(test)]
mod tests;

use super::{Settings, TunableKey};

/// A page (or part of one) described here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum SettingsPage {
    Main,
    /// The Insights group alone, as onboarding shows it (without the guide link).
    Insights,
    /// The Live updates group alone, as onboarding shows it.
    LiveUpdates,
    Developer,
}

/// What only the platform knows: the phone's features and the build, and the account's standing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, uniffi::Record)]
pub struct SettingsHost {
    pub demo: bool,
    /// VTOP rejected the saved password.
    pub rejected: bool,
    pub live_updates: bool,
    pub class_mode: bool,
    pub assistant: bool,
    pub http_engine: bool,
    pub debuggable: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum SettingIcon {
    BellRing,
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
    Radio,
    RefreshCcw,
    RefreshCw,
    RotateCw,
    Scan,
    Sparkles,
    Trash,
    Unplug,
    Zap,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum RowTone {
    Warning,
    Danger,
}

/// A setting that is one switch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum SwitchKey {
    AutoRefresh,
    CalculatedInsights,
    ShowSkipAdvice,
    LiveUpdates,
    InspectTraffic,
    HttpEngine,
    ShowBackgroundErrors,
    /// VTOP's web view toolbar, not a settings row.
    VtopCompact,
    VtopDesktop,
    SemesterPicker,
}

/// Something a row does on the phone when tapped (after its confirmation, if it has one).
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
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
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum CustomRow {
    Semester,
    OtpAutofill,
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
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SettingConfirm {
    pub title: String,
    pub body: String,
    pub accept: String,
    pub icon: SettingIcon,
    pub danger: bool,
    pub wait_s: u32,
}

/// What every tappable row shows.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct RowItem {
    pub tag: String,
    pub icon: Option<SettingIcon>,
    pub label: String,
    pub detail: String,
    pub tone: Option<RowTone>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum SettingRow {
    /// Starts a group: the rows after it, up to the next `Section` or `Block`, sit in it.
    Section {
        title: String,
        footer: Option<String>,
        /// A short note at the title's end (a count).
        note: Option<String>,
    },
    /// A whole group the platform draws; `title` names it for the page's jump chips.
    Block {
        id: CustomRow,
        title: Option<String>,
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

/// `page`'s rows for `settings` on a phone like `host`.
#[uniffi::export]
pub fn settings_rows(
    page: SettingsPage,
    settings: Settings,
    host: SettingsHost,
) -> Vec<SettingRow> {
    let mut rows = Vec::new();
    match page {
        SettingsPage::Main => main_page(&mut rows, &settings, &host),
        SettingsPage::Insights => insights(&mut rows, &settings, false),
        SettingsPage::LiveUpdates => live_updates(&mut rows, &settings, &host),
        SettingsPage::Developer => developer(&mut rows, &settings, &host),
    }
    rows
}

fn main_page(rows: &mut Vec<SettingRow>, s: &Settings, host: &SettingsHost) {
    rows.push(section("Account", None));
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
            "Semester on pages",
            "Show another semester on Exams, Marks, Grades and Calendar",
        ),
        SwitchKey::SemesterPicker,
        s.semester_picker,
    ));
    if !host.demo {
        rows.push(custom(CustomRow::OtpAutofill));
    }
    rows.push(section("Sync", None));
    rows.push(switch(
        item(
            "settings.auto_refresh",
            SettingIcon::RefreshCcw,
            "Auto refresh",
            "Fetch pages on open, when old and when you come back",
        ),
        SwitchKey::AutoRefresh,
        s.auto_refresh,
    ));
    rows.push(custom(CustomRow::BackgroundSync));
    // The demo account reaches nothing.
    if !host.demo {
        rows.push(section(
            "Connections",
            Some("How the app reaches VTOP, and the apps that use your VTOP account. Account has your server account."),
        ));
        rows.push(custom(CustomRow::Connection));
        rows.push(link(
            item(
                "settings.connected_apps",
                SettingIcon::Unplug,
                "Connected apps",
                "Browser extension and AI apps (MCP)",
            ),
            "connected_apps",
        ));
    }
    insights(rows, s, true);
    live_updates(rows, s, host);
    if host.class_mode {
        rows.push(block(CustomRow::ClassMode, "In class"));
    }
    if host.assistant {
        rows.push(block(CustomRow::Assistant, "Assistant"));
    }
    rows.push(block(CustomRow::Calendar, "Calendar"));
    rows.push(block(CustomRow::Appearance, "Appearance"));
    rows.push(section("Files and mess", None));
    rows.push(custom(CustomRow::DownloadFolder));
    rows.push(custom(CustomRow::MessTimings));
    rows.push(section("Diagnostics", None));
    rows.push(link(
        item(
            "settings.activity",
            SettingIcon::History,
            "Activity",
            "What the app fetched from VTOP",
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
    rows.push(SettingRow::Block {
        id: CustomRow::SignOut,
        title: None,
    });
}

fn insights(rows: &mut Vec<SettingRow>, s: &Settings, guide: bool) {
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
    if on && guide {
        rows.push(custom(CustomRow::AttendanceGuide));
    }
}

fn live_updates(rows: &mut Vec<SettingRow>, s: &Settings, host: &SettingsHost) {
    if !host.live_updates {
        return;
    }
    rows.push(section(
        "Live updates",
        Some("On the lock screen and in the status bar, from what the app has saved."),
    ));
    rows.push(switch(
        item(
            "settings.live_updates",
            SettingIcon::Radio,
            "Class, exam and outing",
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
    rows.push(SettingRow::Block {
        id: CustomRow::DeveloperOptions,
        title: None,
    });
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
        Some("Auto refresh and background sync are in Settings → Sync."),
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
                "Turn on background sync in Settings first"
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
        title: "Refresh times".into(),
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
        Some("Requests carry a short-lived token from your account proof, renewed with a key only this phone holds."),
    ));
    rows.push(custom(CustomRow::Server));
    rows.push(number(s, TunableKey::OtpPoll));
    rows.push(custom(CustomRow::ServerDevice));
}

impl Settings {
    pub(super) fn switch_mut(&mut self, key: SwitchKey) -> &mut bool {
        match key {
            SwitchKey::AutoRefresh => &mut self.auto_refresh,
            SwitchKey::CalculatedInsights => &mut self.calculated_insights,
            SwitchKey::ShowSkipAdvice => &mut self.show_skip_advice,
            SwitchKey::LiveUpdates => &mut self.live_updates,
            SwitchKey::InspectTraffic => &mut self.inspect_traffic,
            SwitchKey::HttpEngine => &mut self.http_engine,
            SwitchKey::ShowBackgroundErrors => &mut self.show_background_errors,
            SwitchKey::VtopCompact => &mut self.vtop_compact,
            SwitchKey::VtopDesktop => &mut self.vtop_desktop,
            SwitchKey::SemesterPicker => &mut self.semester_picker,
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
        title: title.into(),
        footer: footer.map(Into::into),
        note: None,
    }
}

fn block(id: CustomRow, title: &str) -> SettingRow {
    SettingRow::Block {
        id,
        title: Some(title.into()),
    }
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
