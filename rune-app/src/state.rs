//! Application state backed directly by `vmate_core::Core` (zero FFI) with full navigation stack,
//! modal sheets, attendance filters, and Compose-parity settings.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use rune::{AppHandle, Live, TextEdit};
use vmate_core::{
    CookiePort, Core, LogView, PlatformConfig, SettingsStore, ShellListener, ShellWatch,
};
use vmate_domain::account::SignIn;
use vmate_domain::client_config::InstallChannel;
use vmate_domain::community::CommunityPage;
use vmate_domain::dev::{CacheScope, DevConfig, VtopRecentPage};
use vmate_domain::feedback::{FeedbackCategory, FeedbackDiagnostics, FeedbackInbox};
use vmate_domain::forwarding::Forwarding;
use vmate_domain::foundations::docs::{Doc, DocSort};
use vmate_domain::foundations::session_phase::Setup;
use vmate_domain::gmail::GmailAccount;
use vmate_domain::guides::UpdatesGuide;
use vmate_domain::now::NowTab;
use vmate_domain::pages::mess_menu::MessToday;
use vmate_domain::policy::consent::{ConsentAnswer, ConsentAsk, CookieKind, RegnoSharing};
use vmate_domain::policy::problem::CoreError;
use vmate_domain::policy::route_plan::{Route, RouteStatus};
use vmate_domain::policy::settings_rows::rows::{SettingAction, SettingsPage, SwitchKey};
use vmate_domain::policy::settings_rows::{
    MealWindow, SettingChange, Settings, TimetableViewMode, TunableKey,
};
use vmate_domain::server::{ConnectedApps, ServerAccount, ServerDevice, ServerSignIn};
use vmate_domain::shell::ShellView;
use vmate_domain::vitian::VitianBackup;
use vtop_analytics::biometric::BiometricDay;
use vtop_analytics::calendar::AcademicCalendar;
use vtop_analytics::changes_diff::Change;
use vtop_analytics::course_page::{CoursePage, CourseView};
use vtop_analytics::exams::Exams;
use vtop_analytics::grades_plan::{GradeDetails, GradeHistory, Grades};
use vtop_analytics::marks::Marks;
use vtop_analytics::outing::{
    GeneralOuting, GeneralOutingForm, OutingKind, OutingMoment, WeekendOuting, WeekendOutingForm,
};
use vtop_analytics::profile::Profile;
use vtop_analytics::records::{
    Attendance, AttendanceCourse, AttendanceDetail, AttendancePlan, ClassKind, Semesters,
    Timetable, TimetableDay,
};
use vtop_analytics::wrapped::WrappedReport;

use crate::design::{AppPaletteId, monday_of};
#[cfg(test)]
use crate::host::LocalNetPort;
#[cfg(not(test))]
use crate::host::RustlsNetPort;
use crate::host::{FileCookiePort, MemorySecretPort, RuneSystemPort};
use crate::icons::Icon;

/// Signed-out, picking initial semester, or signed-in (real VTOP account or bundled demo preview).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuthPhase {
    SignedOut,
    PickingSemester,
    Onboarding,
    InviteGate,
    SignedIn { demo: bool },
}

/// One resolved bottom-bar tab (`Nav.kt` + `Features.kt` + `MessOrExams.kt`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NavTabItem {
    pub id: String,
    pub label: String,
    pub icon: Icon,
}

/// Direction of the most recent screen, tab, or day transition (mirrors `Shell.kt`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum NavDir {
    #[default]
    Forward,
    Back,
}

/// Which surface opened the semester picker sheet (`SemesterChoice.kt`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SemesterTarget {
    Global,
    Exams,
    Marks,
    Grades,
    Calendar,
}

/// Active VTOP email OTP challenge during sign-in.
/// Where an open OTP challenge shows (`OtpPresentation`): the sheet, the docked pill with
/// Enter, or the small ticking pill.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum OtpView {
    #[default]
    Sheet,
    Dock,
    Compact,
}

pub struct OtpPrompt {
    pub message: String,
    pub code: TextEdit,
    pub busy: bool,
    pub resending: bool,
    pub issued_at_ms: i64,
    pub error: Option<String>,
}

const BUNDLED_DEMO: &[u8] = include_bytes!("../../backend/guides/demo.json");

/// Exact 4 default bottom-bar tabs from `shell/src/vitapmate/Nav.kt`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum RootTab {
    #[default]
    Timetable,
    Attendance,
    Exams,
    More,
}

impl RootTab {
    pub const ALL: [Self; 4] = [Self::Timetable, Self::Attendance, Self::Exams, Self::More];

    pub fn index(self) -> usize {
        match self {
            Self::Timetable => 0,
            Self::Attendance => 1,
            Self::Exams => 2,
            Self::More => 3,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Timetable => "Timetable",
            Self::Attendance => "Attendance",
            Self::Exams => "Exams",
            Self::More => "More",
        }
    }

    pub fn icon(self) -> Icon {
        match self {
            Self::Timetable => Icon::CalendarDays,
            Self::Attendance => Icon::UserCheck,
            Self::Exams => Icon::CalendarClock,
            Self::More => Icon::LayoutGrid,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Timetable => "tab-timetable",
            Self::Attendance => "tab-attendance",
            Self::Exams => "tab-exams",
            Self::More => "tab-more",
        }
    }
}

/// Short floating toast notification (`Toast.kt`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ToastAction {
    UndoPinTabs(Vec<String>),
    RetryRefresh,
    OpenOtp,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToastMsg {
    pub title: String,
    pub subtitle: Option<String>,
    pub kind: ToastKind,
    pub shown_at_ms: i64,
    pub action: Option<(String, ToastAction)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastKind {
    Neutral,
    Success,
    Warning,
    Danger,
}

/// Active M3 Expressive modal dialog (`AppDialog.kt` / `SettingsList.kt` / `Docs`).
#[derive(Clone, Debug)]
pub enum ActiveDialog {
    ConfirmSignOut,
    ConfirmSwitch {
        title: String,
        body: String,
        accept: String,
        danger: bool,
        wait_s: u32,
        opened_at_ms: i64,
        key: SwitchKey,
        next_value: bool,
    },
    ConfirmSettingAction {
        title: String,
        body: String,
        accept: String,
        danger: bool,
        wait_s: u32,
        opened_at_ms: i64,
        action: SettingAction,
    },
    EditNumber {
        key: TunableKey,
        title: String,
        note: String,
        value: i32,
        min: i32,
        max: i32,
    },
    AttendanceGuide,
    About,
    ConfirmOutingCancel {
        kind: OutingKind,
        cancel_id: String,
        summary: String,
    },
    ConfirmOutingSubmit {
        kind: OutingKind,
        summary: String,
    },
    ConfirmDocDelete {
        doc_id: String,
        name: String,
    },
    ConfirmDocsDeleteMulti {
        count: usize,
    },
    ConfirmSignOutEverywhere,
    RenameDoc {
        doc_id: String,
        title: String,
    },
    ConfirmClearChanges {
        count: usize,
    },
    ConfirmCommunityOpen {
        id: String,
        name: String,
        url: String,
    },
    ConfirmDeleteServerAccount,
    ConfirmDeleteServerDevice,
    ConfirmDisconnectVitian,
    ConfirmRevokeKey {
        id: String,
        label: String,
    },
    RenameKey {
        id: String,
        label: String,
    },
    DevSetAccount,
    DevCommunityDraft,
    MessTimingsEditor,
    ConfirmServerStorage {
        enable: bool,
        has_vault: bool,
    },
    ConfirmClearServerSession,
    ConfirmSaveServerPassword,
    ConfirmForgetServerPassword {
        has_gmail: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SubScreen {
    Timetable,
    Attendance,
    Exams,
    Marks,
    Grades,
    Calendar,
    CoursePage,
    CourseView,
    Outing,
    OutingPass,
    Biometric,
    Mess,
    Docs,
    DocDetail,
    Changes,
    Profile,
    Community,
    Settings(SettingsPage),
    Tabs,
    ThemeStudio,
    AttendanceGuide,
    Account,
    ConnectedApps,
    Connection,
    Feedback,
    VitianBackup,
    VtopWeb,
    Updates,
    Inspector,
    InspectorFlow,
    SyncHistory,
    Activity,
    Server,
    Wrapped,
}

impl SubScreen {
    pub fn title(self) -> &'static str {
        match self {
            Self::Timetable => "Timetable",
            Self::Attendance => "Attendance",
            Self::Exams => "Exams",
            Self::Marks => "Marks",
            Self::Grades => "Grades",
            Self::Calendar => "Calendar",
            Self::CoursePage => "Course page",
            Self::CourseView => "Course",
            Self::Outing => "Outing",
            Self::OutingPass => "Outing pass",
            Self::Biometric => "Biometric",
            Self::Mess => "Mess",
            Self::Docs => "Docs",
            Self::DocDetail => "Document",
            Self::Changes => "Changes",
            Self::Profile => "Profile",
            Self::Community => "Community",
            Self::Tabs => "Tabs in the bar",
            Self::ThemeStudio => "Theme studio",
            Self::AttendanceGuide => "How attendance works",
            Self::Account => "Account",
            Self::ConnectedApps => "Connected apps",
            Self::Connection => "Connection",
            Self::Feedback => "Feedback",
            Self::VitianBackup => "VITian backup",
            Self::VtopWeb => "VTOP",
            Self::Updates => "Updates",
            Self::Inspector => "Inspector",
            Self::InspectorFlow => "Flow",
            Self::SyncHistory => "Sync history",
            Self::Activity => "Activity",
            Self::Server => "Server",
            Self::Settings(page) => match page {
                SettingsPage::Main => "Settings",
                SettingsPage::Notifications => "Notifications & updates",
                SettingsPage::Appearance => "Appearance",
                SettingsPage::Insights => "Numbers & insights",
                SettingsPage::CalendarApps => "Calendar & apps",
                SettingsPage::MessDownloads => "Mess & downloads",
                SettingsPage::Advanced => "Advanced",
                SettingsPage::LiveUpdates => "Live updates",
                SettingsPage::Developer => "Developer",
            },
            Self::Wrapped => "Wrapped",
        }
    }
}

/// `Timetable.kt`'s Agenda vs Week grid.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum TimetableMode {
    #[default]
    Agenda,
    Week,
}

/// One row of the GPA planner (`PlanCourseCard`).
#[derive(Clone, Debug, PartialEq)]
pub struct PlanRow {
    pub code: String,
    pub name: String,
    pub credits: f64,
    pub grade: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum AttendanceFilter {
    #[default]
    All,
    Theory,
    Lab,
}

impl AttendanceFilter {
    pub const ALL: [Self; 3] = [Self::All, Self::Theory, Self::Lab];

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Theory => "Theory",
            Self::Lab => "Lab",
        }
    }

    pub fn icon(self) -> Icon {
        match self {
            Self::All => Icon::LayoutGrid,
            Self::Theory => Icon::BookOpen,
            Self::Lab => Icon::FlaskConical,
        }
    }
}

/// Tracks root-tab vertical scroll deltas so the floating nav bar (`NavBarScrollState`) and root
/// `TopAppBar` (`enterAlwaysScrollBehavior`) translate 1:1 on scroll, with halfway snap on the bar.
#[derive(Default)]
pub struct NavBarScrollTracker {
    pub active_tab: String,
    pub last_y: HashMap<String, f32>,
    pub offset: f32,
    pub limit: f32,
    pub top_bar_offset: f32,
    pub scroll_gen: u64,
    pub sub_scroll_y: f32,
    pub sub_scroll_by_depth: HashMap<usize, f32>,
    pub pull_armed: bool,
}

pub struct AppState {
    pub core: Option<Arc<Core>>,
    pub cookies: Option<Arc<FileCookiePort>>,
    pub handle: Arc<OnceLock<AppHandle<AppState>>>,
    pub boot_error: Option<String>,
    pub settings_store: Option<Arc<SettingsStore>>,
    pub settings: Settings,
    pub auth: AuthPhase,
    pub username: Option<String>,
    pub picking_semester_id: Option<String>,
    pub picking_semesters_loading: bool,
    pub picking_semesters_error: Option<String>,
    pub login_user: TextEdit,
    pub login_pass: TextEdit,
    pub login_pass_shown: bool,
    pub login_busy: bool,
    pub login_error: Option<String>,
    pub otp_prompt: Option<OtpPrompt>,
    pub syncing: bool,
    pub sync_status: Option<String>,

    // "Now" in India: epoch day and minute (real clock for live accounts; DEMO_DAY in demo).
    pub today: i32,
    pub now_min: i32,
    pub now_ms: i64,

    // Navigation & overlays
    pub tab: RootTab,
    pub active_tab_id: String,
    pub now_tab: NowTab,
    pub stack: Vec<SubScreen>,
    pub nav_dir: NavDir,
    pub tab_dir: NavDir,
    pub day_dir: NavDir,
    /// Continuous fractional tab index while horizontally scrubbing the floating nav bar (`NavBar.kt`).
    pub nav_scrub_pos: Option<f32>,
    /// Grab anchor offset `(start_pos - x_to_pos(down.x)).clamp(-0.45, 0.45)` so off-center drags never snap.
    pub nav_scrub_anchor: f32,
    /// Per-event slot delta (`next_pos - prev_pos`) driving velocity-based glass pill stretch.
    pub nav_scrub_velocity: f32,
    /// Last rounded tab slot crossed during the active scrub (for haptic ticks).
    pub nav_scrub_last_slot: usize,
    /// Latches vertical drag cancellation on the nav bar (`NavBar.kt:182-186`).
    pub nav_scrub_cancelled_vert: bool,
    /// GPU-live `[0.0, translationY]` driving 1:1 scroll-to-hide + snap of the floating nav bar.
    pub nav_bar_live_offset: Live<[f32; 2]>,
    /// GPU-live `[0.0, -collapse]` driving 1:1 `enterAlways` hide/reveal of the root `TopAppBar`.
    pub root_top_bar_live_offset: Live<[f32; 2]>,
    /// GPU-live channels for sub-screen collapsing `MediumFlexibleTopAppBar` (`112dp → 64dp`).
    pub sub_bar_expanded_offset: Live<[f32; 2]>,
    pub sub_bar_expanded_opacity: Live<f32>,
    pub sub_bar_collapsed_opacity: Live<f32>,
    /// Per-tab vertical scroll tracker backing root top-bar and nav-bar scroll offsets.
    pub nav_bar_scroll_tracker: Arc<Mutex<NavBarScrollTracker>>,
    /// Live pull-to-refresh GPU channels (driven from `ScrollSource::Direct` top overscroll).
    pub pull_indicator_offset: Live<[f32; 2]>,
    pub pull_indicator_opacity: Live<f32>,
    pub pull_indicator_scale: Live<f32>,
    pub pull_indicator_progress: Live<f32>,
    /// True ONLY during a user-initiated pull-to-refresh (`PageScaffold.kt`: `PullToRefreshBox`),
    /// never during boot/background sync (`s.syncing`).
    pub pull_refreshing: bool,
    pub semester_sheet_target: Option<SemesterTarget>,
    pub page_sem_exams: Option<String>,
    pub page_sem_marks: Option<String>,
    pub page_sem_grades: Option<String>,
    pub page_sem_calendar: Option<String>,
    pub course_sheet_key: Option<String>,
    /// `(epoch day, index in that day's classes)`.
    pub class_sheet: Option<(i32, usize)>,
    pub skip_sheet_open: bool,
    pub activity_sheet_open: bool,
    pub forwarding: Forwarding,
    pub gmail_account: Option<GmailAccount>,
    pub synced_color_scheme:
        std::cell::Cell<Option<vmate_domain::policy::settings_rows::ThemeMode>>,
    /// Live Android 14+ predictive-back gesture progress (`0.0..=1.0`).
    pub back_progress: f32,
    /// Live downward drag offset (`>= 0`) while dragging a bottom sheet handle.
    pub sheet_drag_y: f32,
    /// Last `cx.zoom(...)` applied in `view()` so unzoomed raw dp window size is recoverable.
    pub applied_zoom: std::cell::Cell<f32>,

    // Appearance matching `AppTheme` (`Theme.kt`)
    pub pure_black: bool,
    pub palette: AppPaletteId,

    // Real data fetched straight from `vmate_core::Core`
    pub semesters: Option<Semesters>,
    pub timetable: Option<Timetable>,
    pub days: Vec<TimetableDay>,
    pub attendance: Option<Attendance>,
    pub outlook: HashMap<String, AttendancePlan>,
    pub attendance_details: HashMap<String, AttendanceDetail>,
    pub marks: Option<Marks>,
    pub exams: Option<Exams>,
    pub grades: Option<Grades>,
    pub grade_history: Option<GradeHistory>,
    pub grade_details: HashMap<String, GradeDetails>,
    pub calendar: Option<AcademicCalendar>,
    pub course_page: Option<CoursePage>,
    pub course_view: Option<CourseView>,
    pub general_outing: Option<GeneralOuting>,
    pub vacation_outing: Option<GeneralOuting>,
    pub weekend_outing: Option<WeekendOuting>,
    pub biometric: Option<BiometricDay>,
    pub changes: Vec<Change>,
    pub docs: Vec<Doc>,
    pub mess: Option<MessToday>,
    pub profile: Option<Profile>,
    pub wrapped: Option<WrappedReport>,

    // Per-screen interactive state
    pub selected_day: i32,
    pub tt_mode: TimetableMode,
    pub attendance_filter: AttendanceFilter,
    /// Planned days in the skip sheet: `true` = skip, `false` = attend.
    pub plan_days: BTreeMap<i32, bool>,
    pub plan_skip: bool,
    pub course_tab: usize,
    pub sim_attend: i32,
    pub sim_skip: i32,
    pub sim_od: i32,
    pub goal: i32,
    pub marks_filter: AttendanceFilter,
    pub marks_open: HashSet<String>,
    pub selected_exam_group: usize,
    pub exams_open: HashSet<String>,
    pub grades_view: usize,
    pub grade_open: Option<String>,
    pub plan_rows: Vec<PlanRow>,
    pub plan_target: Option<f64>,
    pub outing_tab: usize,
    pub outing_form: bool,
    pub bio_day: i32,
    pub bio_picker: bool,
    pub changes_urgent: bool,
    pub wrapped_slide: usize,
    pub profile_tab: usize,
    pub cal_month: usize,
    pub course_cal_month: Option<(i64, usize)>,

    // Shared overlays, freshness, and platform status
    pub toast: Option<ToastMsg>,
    pub active_dialog: Option<ActiveDialog>,
    pub third_tab_mess: bool,
    pub use_24h: bool,
    pub clock_started: Arc<AtomicBool>,
    pub boot_ms: i64,
    pub log_view: Option<Arc<LogView>>,
    /// A 500 ms log tail runs while a runs list is on screen (`Inspector.tail`).
    pub log_tailing: Arc<AtomicBool>,
    pub page_updated_ms: HashMap<&'static str, i64>,
    pub page_loading: HashSet<&'static str>,
    pub page_error: HashMap<&'static str, String>,
    /// Open `Core::page_watch`es by `WatchSpec::key` (`pages.rs`).
    /// Refresh all's row subtitle once it ended (`FetchAll.status`).
    pub fetch_all_result: Option<String>,
    pub watches: HashMap<String, (crate::pages::WatchSpec, Arc<vmate_core::PageWatch>)>,
    pub changes_unseen: u32,
    pub changes_fresh: HashSet<String>,
    pub changes_filter: usize,

    // Extended Timetable & Attendance state
    pub tt_week_offset: i32,
    /// `0` = Semester end, `1` = Till next exam.
    pub att_calc_horizon: usize,
    /// Day-by-day calculator overrides (`day -> +1 attend, -1 skip, 2 OD`).
    pub att_calc_marked_days: BTreeMap<i32, i8>,
    pub att_try_it: bool,
    pub att_details_loading: bool,
    pub att_details_error: Option<String>,

    // Extended Grades & Planner state
    pub plan_base_cgpa: Option<f64>,
    pub plan_base_credits: Option<f64>,
    pub plan_edited: bool,
    pub exams_group_pinned: bool,
    pub grade_details_loading: Option<String>,
    pub grade_details_error: Option<String>,
    pub grade_chart_selected: Option<usize>,

    // Extended CoursePage state
    pub course_lecture_filter: TextEdit,
    pub course_show_all_planned: bool,
    pub course_section_sheet_open: bool,
    pub course_busy_file: Option<String>,
    pub active_course_id: Option<String>,

    // Extended Outing form & pass state
    pub outing_place: TextEdit,
    pub outing_purpose: TextEdit,
    pub outing_contact: TextEdit,
    pub outing_leave_day: i32,
    pub outing_leave_min: i32,
    pub outing_return_day: i32,
    pub outing_return_min: i32,
    pub outing_weekend_slot: usize,
    pub outing_weekend_place: usize,
    pub outing_busy: bool,
    pub outing_pass_busy: Option<String>,
    pub outing_error: Option<String>,
    pub outing_pass_id: Option<String>,

    // Extended Mess, Docs, Community & Wrapped state
    pub mess_day: usize,
    /// Meal time windows in minutes from midnight: Breakfast, Lunch, Snacks, Dinner.
    pub mess_timings: [(i32, i32); 4],
    pub mess_sheet_index: usize,
    pub docs_query: TextEdit,
    pub docs_filter: usize,
    pub docs_sort: usize,
    pub docs_open_id: Option<String>,
    pub docs_selected: HashSet<String>,
    pub doc_rename_input: TextEdit,
    pub community: Option<CommunityPage>,
    pub community_upvotes: HashSet<String>,
    pub community_upvote_busy: HashSet<String>,
    pub community_selected_id: Option<String>,
    pub community_loading: bool,
    pub wrapped_guess: Option<i32>,
    pub wrapped_guess_revealed: bool,
    pub wrapped_title_unsealed: bool,
    pub wrapped_drag_y: f32,
    pub wrapped_slides_by_sem: HashMap<String, usize>,
    pub wrapped_seen_sems: HashSet<String>,
    pub wrapped_loading: bool,
    pub wrapped_error: Option<String>,

    // Account, Connection, Connected apps, Feedback, VITian backup, Updates
    pub route_status: Option<RouteStatus>,
    pub server_account: Option<ServerAccount>,
    pub server_sign_ins: Vec<ServerSignIn>,
    pub server_device: Option<ServerDevice>,
    pub cookie_consents: Vec<CookieKind>,
    pub account_loading: bool,
    pub account_error: Option<String>,
    pub account_busy: bool,
    pub connected_apps: Option<ConnectedApps>,
    pub connected_apps_loading: bool,
    pub connected_apps_error: Option<String>,
    pub pair_code_input: TextEdit,
    pub pair_busy: bool,
    pub new_key_label: TextEdit,
    pub new_key_outings: bool,
    pub created_key_token: Option<(String, String)>,
    pub feedback_inbox: Option<FeedbackInbox>,
    pub feedback_loading: bool,
    pub feedback_error: Option<String>,
    pub feedback_open_id: Option<String>,
    pub feedback_composer: bool,
    pub feedback_category: usize,
    pub feedback_title: TextEdit,
    pub feedback_body: TextEdit,
    pub feedback_include_logs: bool,
    pub feedback_reply: TextEdit,
    pub feedback_busy: bool,
    pub vitian: Option<VitianBackup>,
    pub vitian_otp: TextEdit,
    pub vitian_busy: bool,
    pub vitian_error: Option<String>,
    pub updates_dev_taps: u8,

    // Developer: Inspector, Flow, Sync History, Activity, Server
    pub inspector_search: TextEdit,
    pub inspector_level: usize,
    pub inspector_filter: usize,
    pub inspector_flow_id: Option<String>,
    pub inspector_source: usize,
    pub sync_history_older: bool,
    pub dev_server_input: TextEdit,
    pub dev_server_current: String,

    // Wave 2 per-screen parity state
    pub tabs_undo: Option<Vec<String>>,
    pub updates_guide: Option<UpdatesGuide>,
    pub updates_loading: bool,
    pub updates_error: Option<String>,
    pub updates_tab: usize,
    pub updates_expanded_release: Option<String>,
    pub number_edit_input: TextEdit,
    pub selected_exam_group_name: Option<String>,
    pub exams_dir: NavDir,
    pub cal_selected_day: Option<i32>,
    pub cal_dir: NavDir,
    pub profile_more_open: bool,
    pub profile_parent_more_open: bool,
    pub profile_mentor_more_open: bool,
    pub profile_revealed_secrets: HashSet<String>,
    pub grade_history_filter: Option<String>,
    pub grades_open: HashSet<String>,
    pub plan_inputs_open: bool,
    pub plan_cgpa_input: TextEdit,
    pub plan_credits_input: TextEdit,
    pub course_only_material: bool,
    pub course_busy_files: HashSet<String>,
    pub mess_week_offset: i32,
    pub mess_day_dir: NavDir,
    pub mess_instructions_open: bool,
    pub bio_picker_year: i64,
    pub bio_picker_month: usize,
    pub outing_cancelling: HashSet<String>,
    pub inspector_flow_search: TextEdit,
    pub sync_history_filter: usize,
    pub sync_history_open: HashSet<String>,
    pub sync_history_show_quiet: bool,
    /// Activity → Show older (both log files and the saved history).
    pub activity_older: bool,
    pub activity_filter: usize,
    pub activity_open: HashSet<String>,

    // Wave 3: Native Android in-app VTOP WebView + Account credential edit
    pub vtop_loading: bool,
    pub vtop_url: Option<String>,
    pub vtop_error: Option<String>,
    pub vtop_dark_override: Option<bool>,
    pub vtop_menu_open: bool,
    pub vtop_overlay_visible: std::cell::Cell<bool>,
    pub vtop_last_bounds: std::cell::Cell<(i32, i32)>,
    pub account_edit_user: TextEdit,
    pub account_edit_pass: TextEdit,
    pub account_edit_pass_shown: bool,
    pub account_saving: bool,
    pub account_save_error: Option<String>,

    // Wave 4: VtopSearch, OtpAutofillSheet, RegnoSharing
    pub vtop_search_open: bool,
    pub vtop_search_query: TextEdit,
    pub vtop_sidebar_pages: Vec<VtopRecentPage>,
    pub vtop_recent_pages: Vec<VtopRecentPage>,
    pub vtop_page_title: Option<String>,
    pub otp_autofill_sheet_open: bool,
    pub forwarding_busy: bool,
    pub forwarding_error: Option<String>,
    pub regno_sharing: Option<RegnoSharing>,
    pub regno_sharing_busy: bool,

    // Wave 5: VitianExpiredPrompt + Theme Studio interactive preview
    pub vitian_expired_dismissed_at: Option<i64>,
    pub theme_studio_preview_tab: usize,
    pub theme_studio_lab_switch: bool,
    pub theme_studio_lab_chip: usize,
    pub theme_studio_lab_progress: f32,

    // Wave 6: ShellView watch, Consent overlays, docked OtpPill, swipeable Toast, per-card profile & PlanCalendar
    pub shell_view: Option<ShellView>,
    pub _shell_watch: Option<Arc<ShellWatch>>,
    pub dismissed_notice_ids: HashSet<String>,
    pub feedback_unread: u32,
    pub otp_view: OtpView,
    pub toast_drag_x: f32,
    pub profile_open_sections: HashSet<String>,
    pub feedback_category_filter: usize,
    pub calc_calendar_mode: bool,
    pub skip_calendar_mode: bool,
    pub consent_remember_cookie: bool,

    // Wave 7: Authenticated Doc downloads, PlanCalendar month offset, Key rename, Changes overflow menu, Dev dialogs
    pub data_dir: std::path::PathBuf,
    pub key_rename_input: TextEdit,
    pub plan_cal_month_offset: i32,
    pub skip_cal_month_offset: i32,
    pub changes_menu_open: bool,
    pub dev_cred_user: TextEdit,
    pub dev_cred_pass: TextEdit,
    pub dev_draft_code: TextEdit,
    pub sheet_at_top: std::cell::Cell<bool>,
    pub sheet_at_top_flag: Arc<std::sync::atomic::AtomicBool>,
    pub sheet_overscroll_armed: Arc<std::sync::atomic::AtomicBool>,
    pub sheet_live_offset: Live<[f32; 2]>,

    // Wave 10: Connected Apps SignIns sheet & Docs in-app Image / Sheet / Text viewers
    pub sign_ins_sheet: bool,
    pub sign_ins_loading: bool,
    pub doc_viewer_sheet: usize,
    pub doc_viewer_query: TextEdit,
    pub doc_viewer_zoom: bool,
    pub doc_viewer_image: Option<(String, rune::Image)>,
    pub image_cache: rune::ImageCache,

    // Wave 12: Native Android PdfRenderer in-app PDF viewer + FileProvider Open/Share
    pub doc_pdf_page: usize,
    pub doc_pdf_count: usize,
    pub doc_pdf_loading: bool,
    pub doc_pdf_error: Option<String>,

    // Wave 13: Remote community project icons cache
    pub community_icons: HashMap<String, rune::Image>,

    // Wave 14: Decoded base64 VTOP profile photo cache `(raw_photo_b64, Image)`
    pub profile_photo: Option<(String, rune::Image)>,

    // Wave 16: AvatarMenu sheet + custom avatar image cache `(file_path, Image)`
    pub avatar_sheet_open: bool,
    pub custom_avatar_photo: Option<(String, rune::Image)>,
}

/// Thu 12 Nov 2026, 11:20 in India: mid-semester in the demo bundle (FAT starts the next week).
pub const DEMO_DAY: i32 = 20_769;
pub const DEMO_MINUTE: i32 = 11 * 60 + 20;

#[cfg(test)]
thread_local! {
    /// Per-test demo day: tests run on parallel threads, so an env var would race.
    pub static BOOT_DAY: std::cell::Cell<Option<i32>> = const { std::cell::Cell::new(None) };
}

fn boot_day_override() -> Option<i32> {
    #[cfg(test)]
    return BOOT_DAY.with(std::cell::Cell::get);
    #[cfg(not(test))]
    None
}

fn real_india_clock() -> (i32, i32, i64) {
    let real_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    let india_min = (real_ms / 60_000) + 330;
    let day = india_min.div_euclid(1_440) as i32;
    let min = india_min.rem_euclid(1_440) as i32;
    (day, min, real_ms)
}

pub(crate) fn format_core_error(err: &CoreError) -> String {
    match err {
        CoreError::InvalidCredentials => "VTOP didn't accept this username and password".into(),
        CoreError::Offline => {
            "You appear to be offline. Check your connection and try again.".into()
        }
        CoreError::VtopUnavailable { reason } => {
            if reason.trim().is_empty() {
                "VTOP isn't responding right now. Please try again in a moment.".into()
            } else {
                format!("VTOP unavailable: {reason}")
            }
        }
        CoreError::OtpRequired { reason, .. } => {
            if reason.trim().is_empty() {
                "Verification code needed — check your VIT-AP email.".into()
            } else {
                reason.clone()
            }
        }
        CoreError::OtpRejected { reason, .. } => {
            if reason.trim().is_empty() {
                "That verification code wasn't accepted. Try again or resend.".into()
            } else {
                reason.clone()
            }
        }
        CoreError::NotSignedIn => "Please sign in with your VTOP account.".into(),
        CoreError::PasswordLocked => "Saved credentials are temporarily locked. Try again.".into(),
        CoreError::SemesterNeeded => "Choose a semester to load this page.".into(),
        CoreError::ConsentDenied => "Not sent: your VTOP sign-in stays on this phone.".into(),
        CoreError::RegnoNotShared => {
            "Not shared: your registration number stays on the phone.".into()
        }
        CoreError::ForwardingOff { reason, .. } => {
            if reason.trim().is_empty() {
                "Mail forwarding isn't set up on this phone yet.".into()
            } else {
                reason.clone()
            }
        }
        CoreError::NotInvited { reason } | CoreError::FeaturePaused { reason, .. } => {
            reason.clone()
        }
        CoreError::Other { reason } => reason.clone(),
    }
}

impl AppState {
    pub fn boot() -> Self {
        Self::boot_with_handle(Arc::new(OnceLock::new()))
    }

    pub fn boot_with_handle(handle: Arc<OnceLock<AppHandle<AppState>>>) -> Self {
        // `VMATE_RUNE_DAY=<epoch day>` moves the demo clock, e.g. past the last class for Wrapped.
        let env_day = std::env::var("VMATE_RUNE_DAY")
            .ok()
            .and_then(|v| v.parse().ok());
        let fixed_day = boot_day_override().or(env_day);
        let today = fixed_day.unwrap_or(DEMO_DAY);
        let now_ms = i64::from(today) * 86_400_000 + i64::from(DEMO_MINUTE - 330) * 60_000;
        let real_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(now_ms);
        let mut state = Self {
            core: None,
            cookies: None,
            handle: handle.clone(),
            boot_error: None,
            settings_store: None,
            settings: Settings::default(),
            auth: AuthPhase::SignedIn { demo: true },
            username: None,
            picking_semester_id: None,
            picking_semesters_loading: false,
            picking_semesters_error: None,
            login_user: TextEdit::new(""),
            login_pass: TextEdit::new("").secure(),
            login_pass_shown: false,
            login_busy: false,
            login_error: None,
            otp_prompt: None,
            syncing: false,
            sync_status: None,
            today,
            now_min: DEMO_MINUTE,
            now_ms,
            tab: RootTab::Timetable,
            active_tab_id: "timetable".into(),
            now_tab: NowTab::Menu,
            stack: Vec::new(),
            nav_dir: NavDir::Forward,
            tab_dir: NavDir::Forward,
            day_dir: NavDir::Forward,
            nav_scrub_pos: None,
            nav_scrub_anchor: 0.0,
            nav_scrub_velocity: 0.0,
            nav_scrub_last_slot: 0,
            nav_scrub_cancelled_vert: false,
            nav_bar_live_offset: Live::new([0.0, 0.0]),
            root_top_bar_live_offset: Live::new([0.0, 0.0]),
            sub_bar_expanded_offset: Live::new([0.0, 0.0]),
            sub_bar_expanded_opacity: Live::new(1.0),
            sub_bar_collapsed_opacity: Live::new(0.0),
            nav_bar_scroll_tracker: Arc::new(Mutex::new(NavBarScrollTracker {
                active_tab: "timetable".into(),
                ..NavBarScrollTracker::default()
            })),
            pull_indicator_offset: Live::new([0.0, -48.0]),
            pull_indicator_opacity: Live::new(0.0),
            pull_indicator_scale: Live::new(0.6),
            pull_indicator_progress: Live::new(0.0),
            pull_refreshing: false,
            semester_sheet_target: None,
            page_sem_exams: None,
            page_sem_marks: None,
            page_sem_grades: None,
            page_sem_calendar: None,
            course_sheet_key: None,
            class_sheet: None,
            skip_sheet_open: false,
            activity_sheet_open: false,
            forwarding: Forwarding::Off {
                sender: String::new(),
                readiness: vmate_domain::forwarding::ForwardingReadiness::Off,
                uses: vmate_domain::forwarding::ForwardingReadiness::Off.uses(),
            },
            gmail_account: None,
            synced_color_scheme: std::cell::Cell::new(None),
            back_progress: 0.0,
            sheet_drag_y: 0.0,
            applied_zoom: std::cell::Cell::new(1.0),
            pure_black: false,
            palette: AppPaletteId::Graphite,
            semesters: None,
            timetable: None,
            days: Vec::new(),
            attendance: None,
            outlook: HashMap::new(),
            attendance_details: HashMap::new(),
            marks: None,
            exams: None,
            grades: None,
            grade_history: None,
            grade_details: HashMap::new(),
            calendar: None,
            course_page: None,
            course_view: None,
            general_outing: None,
            vacation_outing: None,
            weekend_outing: None,
            biometric: None,
            changes: Vec::new(),
            docs: Vec::new(),
            mess: None,
            profile: None,
            wrapped: None,
            selected_day: today,
            tt_mode: TimetableMode::Agenda,
            attendance_filter: AttendanceFilter::All,
            plan_days: BTreeMap::new(),
            plan_skip: true,
            course_tab: 0,
            sim_attend: 0,
            sim_skip: 0,
            sim_od: 0,
            goal: 75,
            marks_filter: AttendanceFilter::All,
            marks_open: HashSet::new(),
            selected_exam_group: 0,
            exams_open: HashSet::new(),
            grades_view: 0,
            grade_open: None,
            plan_rows: Vec::new(),
            plan_target: None,
            outing_tab: 0,
            outing_form: false,
            bio_day: today,
            bio_picker: false,
            changes_urgent: false,
            wrapped_slide: 0,
            profile_tab: 0,
            cal_month: 0,
            course_cal_month: None,
            toast: None,
            active_dialog: None,
            third_tab_mess: false,
            use_24h: false,
            clock_started: Arc::new(AtomicBool::new(false)),
            boot_ms: real_ms,
            log_view: None,
            log_tailing: Arc::new(AtomicBool::new(false)),
            page_updated_ms: HashMap::new(),
            page_loading: HashSet::new(),
            page_error: HashMap::new(),
            fetch_all_result: None,
            watches: HashMap::new(),
            changes_unseen: 0,
            changes_fresh: HashSet::new(),
            changes_filter: 0,
            tt_week_offset: 0,
            att_calc_horizon: 0,
            att_calc_marked_days: BTreeMap::new(),
            att_try_it: false,
            att_details_loading: false,
            att_details_error: None,
            plan_base_cgpa: None,
            plan_base_credits: None,
            plan_edited: false,
            exams_group_pinned: false,
            grade_details_loading: None,
            grade_details_error: None,
            grade_chart_selected: None,
            course_lecture_filter: TextEdit::new(""),
            course_show_all_planned: false,
            course_section_sheet_open: false,
            course_busy_file: None,
            active_course_id: None,
            outing_place: TextEdit::new(""),
            outing_purpose: TextEdit::new(""),
            outing_contact: TextEdit::new(""),
            outing_leave_day: today + 1,
            outing_leave_min: 10 * 60,
            outing_return_day: today + 1,
            outing_return_min: 18 * 60,
            outing_weekend_slot: 0,
            outing_weekend_place: 0,
            outing_busy: false,
            outing_pass_busy: None,
            outing_error: None,
            outing_pass_id: None,
            mess_day: ((today + 3).rem_euclid(7)) as usize,
            mess_timings: {
                let w = Settings::default().mess_windows();
                [
                    (w[0].start, w[0].end),
                    (w[1].start, w[1].end),
                    (w[2].start, w[2].end),
                    (w[3].start, w[3].end),
                ]
            },
            mess_sheet_index: 0,
            docs_query: TextEdit::new(""),
            docs_filter: 0,
            docs_sort: 0,
            docs_open_id: None,
            docs_selected: HashSet::new(),
            doc_rename_input: TextEdit::new(""),
            community: None,
            community_upvotes: HashSet::new(),
            community_upvote_busy: HashSet::new(),
            community_selected_id: None,
            community_loading: false,
            wrapped_guess: None,
            wrapped_guess_revealed: false,
            wrapped_title_unsealed: false,
            wrapped_drag_y: 0.0,
            wrapped_slides_by_sem: HashMap::new(),
            wrapped_seen_sems: HashSet::new(),
            wrapped_loading: false,
            wrapped_error: None,
            route_status: None,
            server_account: None,
            server_sign_ins: Vec::new(),
            server_device: None,
            cookie_consents: Vec::new(),
            account_loading: false,
            account_error: None,
            account_busy: false,
            connected_apps: None,
            connected_apps_loading: false,
            connected_apps_error: None,
            pair_code_input: TextEdit::new(""),
            pair_busy: false,
            new_key_label: TextEdit::new(""),
            new_key_outings: false,
            created_key_token: None,
            feedback_inbox: None,
            feedback_loading: false,
            feedback_error: None,
            feedback_open_id: None,
            feedback_composer: false,
            feedback_category: 0,
            feedback_title: TextEdit::new(""),
            feedback_body: TextEdit::new(""),
            feedback_include_logs: true,
            feedback_reply: TextEdit::new(""),
            feedback_busy: false,
            vitian: None,
            vitian_otp: TextEdit::new(""),
            vitian_busy: false,
            vitian_error: None,
            updates_dev_taps: 0,
            inspector_search: TextEdit::new(""),
            inspector_level: 0,
            inspector_filter: 0,
            inspector_flow_id: None,
            inspector_source: 0,
            sync_history_older: false,
            dev_server_input: TextEdit::new(""),
            dev_server_current: vmate_core::default_server(),
            tabs_undo: None,
            updates_guide: None,
            updates_loading: false,
            updates_error: None,
            updates_tab: 0,
            updates_expanded_release: None,
            number_edit_input: TextEdit::new(""),
            selected_exam_group_name: None,
            exams_dir: NavDir::Forward,
            cal_selected_day: None,
            cal_dir: NavDir::Forward,
            profile_more_open: false,
            profile_parent_more_open: false,
            profile_mentor_more_open: false,
            profile_revealed_secrets: HashSet::new(),
            grade_history_filter: None,
            grades_open: HashSet::new(),
            plan_inputs_open: false,
            plan_cgpa_input: TextEdit::new(""),
            plan_credits_input: TextEdit::new(""),
            course_only_material: false,
            course_busy_files: HashSet::new(),
            mess_week_offset: 0,
            mess_day_dir: NavDir::Forward,
            mess_instructions_open: false,
            bio_picker_year: crate::design::civil(today).0,
            bio_picker_month: crate::design::civil(today).1,
            outing_cancelling: HashSet::new(),
            inspector_flow_search: TextEdit::new(""),
            sync_history_filter: 0,
            sync_history_open: HashSet::new(),
            sync_history_show_quiet: false,
            activity_older: false,
            activity_filter: 0,
            activity_open: HashSet::new(),
            vtop_loading: false,
            vtop_url: None,
            vtop_error: None,
            vtop_dark_override: None,
            vtop_menu_open: false,
            vtop_overlay_visible: std::cell::Cell::new(false),
            vtop_last_bounds: std::cell::Cell::new((0, 0)),
            account_edit_user: TextEdit::new(""),
            account_edit_pass: TextEdit::new(""),
            account_edit_pass_shown: false,
            account_saving: false,
            account_save_error: None,
            vtop_search_open: false,
            vtop_search_query: TextEdit::new(""),
            vtop_sidebar_pages: Vec::new(),
            vtop_recent_pages: Vec::new(),
            vtop_page_title: None,
            otp_autofill_sheet_open: false,
            forwarding_busy: false,
            forwarding_error: None,
            regno_sharing: None,
            regno_sharing_busy: false,
            vitian_expired_dismissed_at: None,
            theme_studio_preview_tab: 0,
            theme_studio_lab_switch: true,
            theme_studio_lab_chip: 0,
            theme_studio_lab_progress: 0.62,
            shell_view: None,
            _shell_watch: None,
            dismissed_notice_ids: HashSet::new(),
            feedback_unread: 0,
            otp_view: OtpView::Sheet,
            toast_drag_x: 0.0,
            profile_open_sections: HashSet::new(),
            feedback_category_filter: 0,
            calc_calendar_mode: false,
            skip_calendar_mode: false,
            consent_remember_cookie: false,
            data_dir: std::path::PathBuf::new(),
            key_rename_input: TextEdit::new(""),
            plan_cal_month_offset: 0,
            skip_cal_month_offset: 0,
            changes_menu_open: false,
            dev_cred_user: TextEdit::new(""),
            dev_cred_pass: TextEdit::new(""),
            dev_draft_code: TextEdit::new(""),
            sheet_at_top: std::cell::Cell::new(true),
            sheet_at_top_flag: Arc::new(std::sync::atomic::AtomicBool::new(true)),
            sheet_overscroll_armed: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            sheet_live_offset: Live::new([0.0, 0.0]),
            sign_ins_sheet: false,
            sign_ins_loading: false,
            doc_viewer_sheet: 0,
            doc_viewer_query: TextEdit::new(""),
            doc_viewer_zoom: false,
            doc_viewer_image: None,
            image_cache: {
                let h = handle.clone();
                rune::ImageCache::new(Arc::new(move || {
                    if let Some(app) = h.get() {
                        app.update(|_, _| {});
                    }
                }))
            },
            doc_pdf_page: 0,
            doc_pdf_count: 0,
            doc_pdf_loading: false,
            doc_pdf_error: None,
            community_icons: HashMap::new(),
            profile_photo: None,
            avatar_sheet_open: false,
            custom_avatar_photo: None,
        };

        // One isolated folder per boot in tests / headless snaps; on Android use app private
        // storage; on interactive macOS/desktop persist under Application Support so real VTOP
        // logins and cached pages survive rebuilds and relaunches.
        static BOOTS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let boot = BOOTS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let ephemeral = cfg!(test)
            || fixed_day.is_some()
            || std::env::args().any(|a| {
                matches!(
                    a.as_str(),
                    "--snap" | "--scene" | "--tree" | "--plan" | "--list-scenes"
                )
            });
        let base = if cfg!(target_os = "android") {
            let pkg = std::fs::read("/proc/self/cmdline")
                .ok()
                .and_then(|b| {
                    let end = b.iter().position(|&c| c == 0).unwrap_or(b.len());
                    String::from_utf8(b[..end].to_vec()).ok()
                })
                .filter(|p| !p.is_empty())
                .unwrap_or_else(|| "com.vitap_pal.rune".into());
            std::path::PathBuf::from(format!("/data/user/0/{pkg}/files/vmate"))
        } else if ephemeral {
            std::env::temp_dir().join(format!("vitapmate-rune-{}-{boot}", std::process::id()))
        } else if let Ok(dir) = std::env::var("VMATE_RUNE_DATA_DIR") {
            std::path::PathBuf::from(dir)
        } else if let Ok(home) = std::env::var("HOME") {
            std::path::PathBuf::from(home)
                .join("Library")
                .join("Application Support")
                .join("vitapmate-rune")
        } else {
            std::env::temp_dir().join("vitapmate-rune-desktop")
        };
        let data_dir = base.join("data");
        let cache_dir = base.join("cache");
        state.data_dir = data_dir.clone();
        // Best effort: Core::new reports a missing directory itself.
        let _ = std::fs::create_dir_all(&data_dir);
        let _ = std::fs::create_dir_all(&cache_dir);

        let shift_clock = cfg!(test) || fixed_day.is_some();
        let config = PlatformConfig {
            dev: DevConfig {
                session_reuse_minutes: 15,
                request_timeout_s: 25,
                debuggable: true,
                clock_shift_min: if shift_clock {
                    (now_ms - real_ms) / 60_000
                } else {
                    0
                },
            },
            device_label: "Rune Native Host".into(),
            app_version_code: 26121426,
            app_version_name: "26.12.26-rune".into(),
            install_channel: InstallChannel::Debug,
        };

        #[cfg(test)]
        let net: Arc<dyn vmate_core::NetPort> = Arc::new(LocalNetPort);
        #[cfg(not(test))]
        let net_port = Arc::new(RustlsNetPort::default());
        #[cfg(not(test))]
        let net: Arc<dyn vmate_core::NetPort> = net_port.clone();
        let cookies = Arc::new(FileCookiePort::in_dir(if cfg!(test) {
            None
        } else {
            Some(data_dir.clone())
        }));
        state.cookies = Some(cookies.clone());

        let data_path = data_dir.to_string_lossy().into_owned();
        let cache_path = cache_dir.to_string_lossy().into_owned();
        if !cfg!(test) {
            vmate_core::obs::obs_init(cache_path.clone());
        }
        state.log_view = Some(LogView::new(cache_path.clone(), 4000));
        let core = match Core::new(
            "rune-boot".into(),
            data_path.clone(),
            cache_path,
            config,
            net,
            cookies,
            Arc::new(MemorySecretPort),
            Arc::new(RuneSystemPort::with_handle(handle.clone())),
        ) {
            Ok(c) => c,
            Err(err) => {
                state.boot_error = Some(format!("{err:?}"));
                return state;
            }
        };
        #[cfg(not(test))]
        net_port.attach(&core);
        if !cfg!(test) {
            struct RuneShellListener {
                handle: Arc<OnceLock<AppHandle<AppState>>>,
            }
            impl ShellListener for RuneShellListener {
                fn on_shell(&self, view: ShellView) {
                    if let Some(h) = self.handle.get() {
                        h.update(move |s, _| {
                            s.apply_shell_view(view);
                        });
                    }
                }
            }
            state._shell_watch = Some(core.watch_shell(Arc::new(RuneShellListener {
                handle: handle.clone(),
            })));
            core.app_shown("rune-boot-shown".into(), true);
            if let Some(cached) = core.cached_community() {
                state.preload_cached_community_icons(&core, &cached);
                state.community = Some(cached);
            }
        }
        let store = SettingsStore::open(data_path);
        state.settings = store.get();
        state.sync_custom_avatar();
        state.tt_mode = match state.settings.timetable_view {
            TimetableViewMode::Agenda => TimetableMode::Agenda,
            TimetableViewMode::Weekly => TimetableMode::Week,
        };
        state.pure_black = state.settings.pure_black;
        if let Some(choice) = state.settings.color_choice.as_deref() {
            state.palette = match choice.to_ascii_lowercase().as_str() {
                "indigo" => AppPaletteId::Indigo,
                "ocean" => AppPaletteId::Ocean,
                "violet" => AppPaletteId::Violet,
                _ => AppPaletteId::Graphite,
            };
        }
        let windows = state.settings.mess_windows();
        if windows.len() == 4 {
            for i in 0..4 {
                state.mess_timings[i] = (windows[i].start, windows[i].end);
            }
        }
        state.wrapped_seen_sems = state.settings.wrapped_seen.iter().cloned().collect();
        state.third_tab_mess = state.settings.nav_tabs.iter().any(|t| t == "mess");
        if let Some(first_tab) = state.settings.nav_tabs.first().cloned() {
            state.active_tab_id = first_tab;
            state.reset_nav_bar_scroll();
        }
        state.docs_sort = match core.docs_sort("rune-boot-sort".into()) {
            DocSort::RecentlyOpened => 0,
            DocSort::RecentlyAdded => 1,
            DocSort::NameAscending => 2,
            DocSort::NameDescending => 3,
            DocSort::Largest => 4,
            DocSort::Type => 5,
        };
        state.route_status = Some(core.route_status("rune-boot-route".into()));
        state.vitian = Some(core.vitian_backup());
        state.forwarding = core.forwarding_status("rune-boot-fwd".into());
        state.gmail_account = core.gmail_account("rune-boot-gmail".into());
        let override_srv = core.dev_forwarding_server("rune-boot-srv".into());
        state.dev_server_current = if override_srv.trim().is_empty() {
            vmate_core::default_server()
        } else {
            override_srv
        };
        state.dev_server_input = TextEdit::new(&state.dev_server_current);
        state.settings_store = Some(store);

        let saved_acc = if shift_clock {
            None
        } else {
            core.saved_account("rune-saved".into())
                .filter(|a| !a.username.eq_ignore_ascii_case("DEMO2026"))
        };
        let has_saved_real = saved_acc.is_some();

        // Interactive launches (Android & desktop) start on the real VTOP Login screen when no
        // real account is saved yet; tests and headless `--scene`/`--snap` runs start in Demo.
        let start_demo = ephemeral || std::env::var("VMATE_RUNE_START_DEMO").is_ok();
        let start_login = !start_demo && !has_saved_real;
        state.core = Some(core.clone());
        if let Some(acc) = saved_acc {
            let (d, m, ms) = real_india_clock();
            state.today = d;
            state.now_min = m;
            state.now_ms = ms;
            state.selected_day = d;
            state.bio_day = d;
            state.username = core
                .signed_in_user("rune-user".into())
                .or(Some(acc.username));
            let cached_sems = core.cached_semesters("rune-boot-sem".into());
            let needs_semester = cached_sems.as_ref().is_none_or(|s| s.selected.is_none());
            state.semesters = cached_sems;
            if needs_semester {
                state.auth = AuthPhase::PickingSemester;
                state.start_picking_semester();
            } else {
                state.auth = AuthPhase::SignedIn { demo: false };
                state.load_cached();
                state.sync_real_pages();
                state.refresh_forwarding_status();
                state.fetch_community_now();
            }
            state.start_live_clock();
        } else if start_login {
            let (d, m, ms) = real_india_clock();
            state.today = d;
            state.now_min = m;
            state.now_ms = ms;
            state.selected_day = d;
            state.bio_day = d;
            state.auth = AuthPhase::SignedOut;
            state.start_live_clock();
        } else {
            let res = futures_lite::future::block_on(async {
                core.enter_demo_bundle("rune-demo".into(), BUNDLED_DEMO.to_vec())
                    .await
            });
            if let Err(err) = res {
                state.boot_error = Some(format!("{err:?}"));
            }
            state.username = core
                .signed_in_user("rune-demo-user".into())
                .or_else(|| Some("DEMO2026".into()));
            state.auth = AuthPhase::SignedIn { demo: true };
            state.reload();
        }
        state
    }

    pub fn is_demo(&self) -> bool {
        matches!(self.auth, AuthPhase::SignedIn { demo: true })
    }

    pub fn toggle_password_visible(&mut self) {
        self.login_pass_shown = !self.login_pass_shown;
        self.login_pass.set_revealed(self.login_pass_shown);
    }

    /// Reads all cached pages instantaneously from `vmate-core` without hitting the network.
    pub fn load_cached(&mut self) {
        let Some(core) = self.core.clone() else {
            return;
        };
        let f = |n: &str| format!("rune-cache-{n}");
        self.username = core
            .signed_in_user(f("user"))
            .or_else(|| core.saved_account(f("saved")).map(|a| a.username))
            .or_else(|| self.username.clone());
        self.semesters = core.cached_semesters(f("sem"));
        if self.is_demo()
            && let Some(sems) = self.semesters.as_mut()
            && sems.selected.is_none()
            && let Some(first) = sems.items.first().map(|i| i.id.clone())
        {
            if core.select_semester(f("sel-sem"), first.clone()).is_ok() {
                sems.selected = Some(first);
            }
        }
        let sem = self
            .semesters
            .as_ref()
            .and_then(|s| {
                s.selected
                    .clone()
                    .or_else(|| s.items.first().map(|i| i.id.clone()))
            })
            .unwrap_or_default();
        self.timetable = core.cached_timetable(f("tt"));
        self.attendance = core.cached_attendance(f("att"));
        self.attendance_details.clear();
        if let Some(att) = &self.attendance {
            for c in &att.courses {
                if let Some(d) = core.cached_attendance_detail(f("att-det"), c.key.clone()) {
                    self.attendance_details.insert(c.key.clone(), d);
                }
            }
        }
        self.marks = core.cached_marks(f("marks"), sem.clone());
        self.exams = core.cached_exams(f("exams"), sem.clone());
        self.calendar = core.cached_calendar(f("cal"), sem.clone());
        self.grades = core
            .cached_grades(f("grades"), sem.clone())
            .filter(|g| !g.courses.is_empty())
            .or_else(|| core.cached_grades(f("grades"), String::new()));
        self.grade_history = core.cached_grade_history(f("gh"));
        self.grade_details.clear();
        if let Some(g) = &self.grades {
            for c in &g.courses {
                if let Some(d) =
                    core.cached_grade_details(f("gd"), g.semester_id.clone(), c.course_id.clone())
                {
                    self.grade_details.insert(c.course_id.clone(), d);
                }
            }
        }
        self.course_page = core.cached_course_page(f("cp"));
        self.general_outing = core.cached_general_outing(f("go"));
        self.vacation_outing = core.cached_vacation_outing(f("vo"));
        self.weekend_outing = core.cached_weekend_outing(f("wo"));
        self.profile = core.cached_profile(f("prof"));
        self.sync_profile_photo();
        self.biometric = core.cached_biometric(f("bio"), self.bio_day);
        self.refresh_derived(&core);
    }

    pub(crate) fn refresh_derived(&mut self, core: &Core) {
        let f = |n: &str| format!("rune-{n}");
        self.days = core.timetable_days(f("days"), monday_of(self.today), 14);
        self.outlook = core
            .attendance_outlook(f("outlook"))
            .into_iter()
            .map(|o| (o.key, o.plan))
            .collect();
        self.changes = core.changes(f("changes"));
        self.changes_unseen = core.unseen_changes(f("unseen"));
        self.docs = core.docs(f("docs"));
        self.mess = Some(core.mess_today(f("mess"), self.now_ms));
        self.now_tab = core.now_tab(f("now-tab"), self.now_ms);
        self.forwarding = core.forwarding_status(f("fwd"));
        self.gmail_account = core.gmail_account(f("gmail"));
        self.community = core.cached_community();
        if let Some(comm) = self.community.clone() {
            self.preload_cached_community_icons(core, &comm);
        }
        self.community_upvotes = core.cached_community_upvotes().into_iter().collect();
        self.wrapped = core.cached_wrapped(f("wrap"));
        if !self.plan_edited || self.plan_rows.is_empty() {
            self.plan_rows = core
                .planner_courses(f("plan"))
                .into_iter()
                .map(|c| PlanRow {
                    code: c.code,
                    name: c.name,
                    credits: c.credits,
                    grade: "A".into(),
                })
                .collect();
        }
        if let Some(ex) = self.exams.clone() {
            self.sync_exam_group_from(&ex);
        }
        if let Some(cal) = &self.calendar {
            let (ty, tm, _) = crate::design::civil(self.today);
            let target = format!("{ty:04}-{tm:02}");
            self.cal_month = cal
                .months
                .iter()
                .position(|m| m.month == target)
                .unwrap_or_else(|| cal.months.len().saturating_sub(1));
        }
        for key in [
            "timetable",
            "attendance",
            "exams",
            "marks",
            "grades",
            "calendar",
            "course_page",
            "outing",
            "biometric",
            "profile",
        ] {
            self.page_updated_ms.entry(key).or_insert(self.now_ms);
        }
    }

    pub fn enter_demo(&mut self) {
        let Some(core) = self.core.clone() else {
            return;
        };
        self.login_error = None;
        self.otp_prompt = None;
        self.today = DEMO_DAY;
        self.now_min = DEMO_MINUTE;
        self.now_ms = i64::from(DEMO_DAY) * 86_400_000 + i64::from(DEMO_MINUTE - 330) * 60_000;
        self.selected_day = DEMO_DAY;
        self.bio_day = DEMO_DAY;
        let _ = futures_lite::future::block_on(
            core.enter_demo_bundle("rune-demo".into(), BUNDLED_DEMO.to_vec()),
        );
        self.username = core
            .signed_in_user("rune-demo-user".into())
            .or_else(|| Some("DEMO2026".into()));
        self.auth = AuthPhase::SignedIn { demo: true };
        self.tab = RootTab::Timetable;
        self.active_tab_id = "timetable".into();
        self.stack.clear();
        self.close_sheets();
        self.reload();
    }

    pub fn sign_out(&mut self) {
        self.sign_out_inner(false);
    }

    pub fn sign_out_everywhere_now(&mut self) {
        self.sign_out_inner(true);
    }

    fn sign_out_inner(&mut self, everywhere: bool) {
        self.stop_watches();
        if let Some(core) = self.core.clone() {
            let _ =
                futures_lite::future::block_on(core.sign_out("rune-sign-out".into(), everywhere));
        }
        self.otp_view = OtpView::Sheet;
        self.close_sheets();
        self.stack.clear();
        self.tab = RootTab::Timetable;
        self.active_tab_id = "timetable".into();
        self.cancel_nav_scrub();
        self.reset_nav_bar_scroll();
        self.pull_refreshing = false;
        self.pull_indicator_progress.set(0.0);
        self.auth = AuthPhase::SignedOut;
        self.username = None;
        self.picking_semester_id = None;
        self.picking_semesters_loading = false;
        self.picking_semesters_error = None;
        self.login_busy = false;
        self.login_error = None;
        self.otp_prompt = None;
        self.syncing = false;
        self.sync_status = None;
        self.semesters = None;
        self.timetable = None;
        self.days.clear();
        self.attendance = None;
        self.outlook.clear();
        self.attendance_details.clear();
        self.marks = None;
        self.exams = None;
        self.grades = None;
        self.grade_history = None;
        self.grade_details.clear();
        self.calendar = None;
        self.course_page = None;
        self.course_view = None;
        self.general_outing = None;
        self.vacation_outing = None;
        self.weekend_outing = None;
        self.biometric = None;
        self.profile = None;
        self.profile_photo = None;
        self.custom_avatar_photo = None;
        self.avatar_sheet_open = false;
        self.wrapped = None;
    }

    pub fn submit_login(&mut self) {
        let user = self.login_user.text.trim().to_string();
        let pass = self.login_pass.text.clone();
        if user.is_empty() {
            self.login_error = Some("Enter your VTOP username".into());
            return;
        }
        if pass.is_empty() {
            self.login_error = Some("Enter your VTOP password".into());
            return;
        }
        if user.eq_ignore_ascii_case("DEMO2026") && pass == "vitapmate-demo" {
            self.enter_demo();
            return;
        }
        let Some(core) = self.core.clone() else {
            self.login_error = Some("Core not ready".into());
            return;
        };
        let handle = self.handle.clone();
        self.login_busy = true;
        self.login_error = None;
        std::thread::spawn(move || {
            let res = futures_lite::future::block_on(core.sign_in("rune.login".into(), user, pass));
            if let Some(h) = handle.get() {
                h.update(move |s, tx| {
                    s.login_busy = false;
                    match res {
                        Ok(SignIn::Done) => {
                            if s.settings.haptics {
                                tx.haptic(rune::Haptic::Notify(rune::HapticOutcome::Success));
                            }
                            s.login_pass.replace_text("");
                            s.otp_prompt = None;
                            s.finish_real_sign_in();
                        }
                        Ok(SignIn::NeedsOtp { message, issued_at }) => {
                            let issued_ms = if issued_at > 0 {
                                (issued_at as i64) * 1000
                            } else {
                                s.now_ms
                            };
                            s.otp_prompt = Some(OtpPrompt {
                                message,
                                code: TextEdit::new(""),
                                busy: false,
                                resending: false,
                                issued_at_ms: issued_ms,
                                error: None,
                            });
                        }
                        Err(e) => {
                            if s.settings.haptics {
                                tx.haptic(rune::Haptic::Notify(rune::HapticOutcome::Error));
                            }
                            s.login_error = Some(format_core_error(&e));
                        }
                    }
                });
            }
        });
    }

    pub fn submit_otp(&mut self) {
        let Some(otp) = self.otp_prompt.as_mut() else {
            return;
        };
        let code = otp.code.text.trim().to_string();
        if code.is_empty() {
            otp.error = Some("Enter the verification code from your email".into());
            return;
        }
        let Some(core) = self.core.clone() else {
            return;
        };
        let handle = self.handle.clone();
        otp.busy = true;
        otp.error = None;
        std::thread::spawn(move || {
            let res = futures_lite::future::block_on(core.submit_otp("rune.otp".into(), code));
            if let Some(h) = handle.get() {
                h.update(move |s, tx| match res {
                    Ok(()) => {
                        if s.settings.haptics {
                            tx.haptic(rune::Haptic::Notify(rune::HapticOutcome::Success));
                        }
                        s.login_pass.replace_text("");
                        s.otp_prompt = None;
                        s.finish_real_sign_in();
                    }
                    Err(e) => {
                        if s.settings.haptics {
                            tx.haptic(rune::Haptic::Notify(rune::HapticOutcome::Error));
                        }
                        if let Some(p) = s.otp_prompt.as_mut() {
                            p.busy = false;
                            p.error = Some(format_core_error(&e));
                        }
                    }
                });
            }
        });
    }

    pub fn resend_otp(&mut self) {
        let Some(core) = self.core.clone() else {
            return;
        };
        let handle = self.handle.clone();
        if let Some(p) = self.otp_prompt.as_mut() {
            p.resending = true;
            p.error = None;
        }
        std::thread::spawn(move || {
            let res = futures_lite::future::block_on(core.resend_otp("rune.otp.resend".into()));
            if let Some(h) = handle.get() {
                h.update(move |s, _| {
                    if let Some(p) = s.otp_prompt.as_mut() {
                        p.resending = false;
                        if let Err(e) = res {
                            p.error = Some(format_core_error(&e));
                        } else {
                            p.issued_at_ms = s.now_ms;
                            p.message =
                                "A fresh verification code was sent to your VIT-AP email.".into();
                        }
                    }
                });
            }
        });
    }

    pub fn cancel_otp(&mut self) {
        self.otp_prompt = None;
        self.otp_view = OtpView::Sheet;
        if let Some(core) = self.core.clone() {
            std::thread::spawn(move || {
                let _ = futures_lite::future::block_on(core.cancel_otp("rune.otp.cancel".into()));
            });
        }
    }

    fn finish_real_sign_in(&mut self) {
        let (d, m, ms) = real_india_clock();
        self.today = d;
        self.now_min = m;
        self.now_ms = ms;
        self.selected_day = d;
        self.bio_day = d;
        if let Some(core) = &self.core {
            self.username = core
                .signed_in_user("rune-signed-user".into())
                .or_else(|| core.saved_account("rune-saved".into()).map(|a| a.username))
                .or_else(|| {
                    let u = self.login_user.text.trim();
                    (!u.is_empty()).then(|| u.to_string())
                });
            self.semesters = core.cached_semesters("rune-post-login-sem".into());
        }
        self.tab = RootTab::Timetable;
        self.active_tab_id = self
            .nav_tab_ids()
            .into_iter()
            .next()
            .unwrap_or_else(|| "timetable".into());
        self.stack.clear();
        self.close_sheets();
        let needs_semester = self.semesters.as_ref().is_none_or(|s| s.selected.is_none());
        if needs_semester {
            self.auth = AuthPhase::PickingSemester;
            self.start_picking_semester();
        } else {
            self.auth = AuthPhase::SignedIn { demo: false };
            self.load_cached();
            self.sync_real_pages();
        }
        self.refresh_forwarding_status();
        self.start_live_clock();
    }

    pub fn start_picking_semester(&mut self) {
        let Some(core) = self.core.clone() else {
            return;
        };
        if let Some(cached) = core.cached_semesters("rune-pick-sem-cache".into()) {
            self.semesters = Some(cached);
        }
        self.picking_semesters_loading = true;
        self.picking_semesters_error = None;
        let handle = self.handle.clone();
        std::thread::spawn(move || {
            let res = futures_lite::future::block_on(
                core.fetch_semesters("rune.semesters.choose".into()),
            );
            if let Some(h) = handle.get() {
                h.update(move |s, _| {
                    s.picking_semesters_loading = false;
                    match res {
                        Ok(sems) => {
                            s.semesters = Some(sems);
                            s.picking_semesters_error = None;
                        }
                        Err(CoreError::OtpRequired { reason, issued_at }) => {
                            let issued_ms =
                                issued_at.map(|sec| (sec as i64) * 1000).unwrap_or(s.now_ms);
                            s.otp_prompt = Some(OtpPrompt {
                                message: if reason.trim().is_empty() {
                                    "Additional verification is required.".into()
                                } else {
                                    reason
                                },
                                code: TextEdit::new(""),
                                busy: false,
                                resending: false,
                                issued_at_ms: issued_ms,
                                error: None,
                            });
                        }
                        Err(err) => {
                            s.picking_semesters_error = Some(format_core_error(&err));
                        }
                    }
                });
            }
        });
    }

    pub fn confirm_picked_semester(&mut self) {
        let Some(id) = self.picking_semester_id.clone() else {
            return;
        };
        let Some(core) = self.core.clone() else {
            return;
        };
        if core
            .select_semester("rune.semesters.pick".into(), id.clone())
            .is_ok()
        {
            if let Some(sems) = self.semesters.as_mut() {
                sems.selected = Some(id);
            }
            if self.settings.setup == Setup::NotYet || self.settings.setup == Setup::Pending {
                self.set_setting(SettingChange::Setup {
                    value: Setup::Pending,
                });
                self.auth = AuthPhase::Onboarding;
            } else {
                self.auth = AuthPhase::SignedIn { demo: false };
                self.load_cached();
                self.sync_real_pages();
            }
        }
    }

    pub fn finish_onboarding(&mut self) {
        self.set_setting(SettingChange::Setup { value: Setup::Done });
        self.auth = AuthPhase::SignedIn { demo: false };
        self.load_cached();
        self.sync_real_pages();
        self.refresh_forwarding_status();
    }

    pub fn refresh_forwarding_status(&mut self) {
        let Some(core) = self.core.clone() else {
            return;
        };
        self.forwarding = core.forwarding_status("rune.fwd.cached".into());
        self.gmail_account = core.gmail_account("rune.gmail.cached".into());
        if self.is_demo() {
            return;
        }
        let handle = self.handle.clone();
        std::thread::spawn(move || {
            let res =
                futures_lite::future::block_on(core.check_forwarding("rune.fwd.check".into()));
            let gmail = core.gmail_account("rune.gmail.check".into());
            if let Some(h) = handle.get() {
                h.update(move |s, _| {
                    if let Ok(fwd) = res {
                        s.forwarding = fwd;
                    }
                    s.gmail_account = gmail;
                });
            }
        });
    }

    /// Activity → Refresh all (`FetchAll.kt`): `Core::sync(FetchAll)` in flow `sync.all`; the
    /// core reports running and progress through `ShellView`.
    pub fn refresh_all_now(&mut self) {
        if self.is_demo() {
            self.reload();
            return;
        }
        let Some(core) = self.core.clone() else {
            return;
        };
        if self
            .shell_view
            .as_ref()
            .is_some_and(|v| v.fetch_all_running)
        {
            return;
        }
        self.fetch_all_result = Some("Starting…".into());
        let handle = self.handle.clone();
        std::thread::spawn(move || {
            let res = futures_lite::future::block_on(core.sync(
                "sync.all".into(),
                vmate_domain::activity::SyncKind::FetchAll,
                None,
            ));
            use vmate_domain::activity::SyncOutcome;
            let text = match res.outcome {
                SyncOutcome::Done if res.failed == 0 => {
                    Some(format!("Updated {} pages", res.fetched))
                }
                SyncOutcome::Done => Some(format!(
                    "Updated {} pages ({} couldn't load)",
                    res.fetched, res.failed
                )),
                SyncOutcome::StoppedAtOtp => Some("Stopped because the OTP wasn't entered".into()),
                SyncOutcome::Rejected => Some("Stopped — VTOP didn't accept your password".into()),
                SyncOutcome::Failed => Some("Couldn't refresh right now. Try again.".into()),
                SyncOutcome::Cancelled => None,
            };
            if let Some(h) = handle.get() {
                h.update(move |s, _| s.fetch_all_result = text);
            }
        });
    }

    pub fn apply_shell_view(&mut self, view: ShellView) {
        self.forwarding = view.forwarding.clone();
        self.gmail_account = view.gmail.clone();
        self.vitian = Some(view.vitian.clone());
        if view.unseen_changes > 0 && self.changes_unseen == 0 {
            self.changes_unseen = view.unseen_changes;
        }
        if !matches!(view.consent, ConsentAsk::Cookie { .. }) {
            self.consent_remember_cookie = false;
        }
        if matches!(
            view.phase,
            vmate_domain::foundations::session_phase::AppPhase::InviteGate { .. }
        ) && !self.is_demo()
        {
            self.auth = AuthPhase::InviteGate;
        } else if self.auth == AuthPhase::InviteGate
            && matches!(
                view.phase,
                vmate_domain::foundations::session_phase::AppPhase::Ready { .. }
            )
        {
            self.auth = AuthPhase::SignedIn { demo: false };
        }
        if !self.is_demo() {
            self.syncing = view.fetch_all_running;
            self.sync_status = if view.fetch_all_running {
                Some(if view.otp.is_some() {
                    "Waiting for your OTP…".into()
                } else {
                    view.fetch_all_status
                        .clone()
                        .or_else(|| self.fetch_all_result.clone())
                        .unwrap_or_else(|| "Starting…".into())
                })
            } else {
                self.fetch_all_result.clone()
            };
        }
        // `OtpPrompt.kt`: the core asks for the code (a page fetch or Refresh all hit VTOP's OTP);
        // the sheet follows its challenge while signed in. Sign in opens its own.
        let had_otp = self.shell_view.as_ref().is_some_and(|v| v.otp.is_some());
        match &view.otp {
            Some(ch)
                if self.otp_prompt.is_none() && matches!(self.auth, AuthPhase::SignedIn { .. }) =>
            {
                // `FetchOtpOverlay`: an in-app challenge starts as the docked pill.
                self.otp_view = OtpView::Dock;
                self.otp_prompt = Some(OtpPrompt {
                    message: if ch.message.trim().is_empty() {
                        "Enter the verification code sent to your VIT-AP email.".into()
                    } else {
                        ch.message.clone()
                    },
                    code: TextEdit::new(""),
                    busy: false,
                    resending: false,
                    issued_at_ms: ch.issued_at as i64 * 1000,
                    error: None,
                });
            }
            None if had_otp && self.otp_prompt.as_ref().is_some_and(|p| !p.busy) => {
                self.otp_prompt = None;
            }
            _ => {}
        }
        self.shell_view = Some(view);
    }

    pub fn retry_access_check_now(&mut self) {
        let Some(core) = self.core.clone() else {
            return;
        };
        std::thread::spawn(move || {
            futures_lite::future::block_on(core.retry_access_check("rune-retry-access".into()));
        });
        self.show_toast("Checking access…", None, ToastKind::Neutral);
    }

    /// Saves a file chosen from the native Android/macOS document picker into Docs (and optionally marks it as the mess menu).
    pub fn import_picked_file(&mut self, res: rune::FileHandleResult, as_mess_menu: bool) {
        let handle = match res {
            Ok(Some(h)) => h,
            Ok(None) => return,
            Err(e) => {
                self.show_toast(
                    "Couldn't open picker",
                    Some(e.to_string()),
                    ToastKind::Danger,
                );
                return;
            }
        };
        let raw_name = handle.name().to_string();
        let bytes = match handle.read_bytes() {
            Ok(b) => b,
            Err(e) => {
                self.show_toast("Couldn't read file", Some(e.to_string()), ToastKind::Danger);
                return;
            }
        };
        let docs_dir = self.data_dir.join("docs");
        if let Err(e) = std::fs::create_dir_all(&docs_dir) {
            self.show_toast("Couldn't save file", Some(e.to_string()), ToastKind::Danger);
            return;
        }
        let clean: String = raw_name
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | ' ') {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let base_name = if clean.trim().is_empty() {
            "imported_file".to_string()
        } else {
            clean.trim().to_string()
        };
        let file = format!("{}_{base_name}", self.now_ms);
        let path = docs_dir.join(&file);
        if let Err(e) = std::fs::write(&path, &bytes) {
            self.show_toast(
                "Couldn't write file",
                Some(e.to_string()),
                ToastKind::Danger,
            );
            return;
        }
        let id = format!("doc-{}", self.now_ms);
        let kind = vmate_domain::foundations::docs::doc_kind_of(file.clone());
        let doc = Doc {
            id: id.clone(),
            name: base_name.clone(),
            file,
            uri: None,
            kind,
            size: bytes.len() as i64,
            source: if as_mess_menu {
                "Mess menu".into()
            } else {
                "Imported".into()
            },
            added_at: self.now_ms,
            last_opened_at: Some(self.now_ms),
            as_mess_menu,
            page: 0,
            zoom: 1.0,
        };
        if let Some(core) = &self.core {
            self.docs = core.doc_add("rune-doc-import".into(), doc);
            if as_mess_menu {
                let tables = crate::xlsx::read_spreadsheet_bytes(&bytes, &base_name).ok();
                self.docs = core.mess_menu_use("rune-mess-save".into(), id.clone(), tables, None);
                self.mess = Some(core.mess_today("rune-mess-import".into(), self.now_ms));
                self.now_tab = core.now_tab("rune-nowtab-import".into(), self.now_ms);
            }
        } else {
            self.docs.insert(0, doc);
        }
        if as_mess_menu {
            self.show_toast("Mess menu added", Some(base_name), ToastKind::Success);
        } else {
            self.docs_open_id = Some(id);
            self.show_toast("Document imported", Some(base_name), ToastKind::Success);
        }
    }

    pub fn answer_consent(&mut self, id: u64, flow: String, answer: ConsentAnswer) {
        if let Some(core) = &self.core {
            core.consent_answer(flow, id, answer);
        }
        self.consent_remember_cookie = false;
        if let Some(sv) = &mut self.shell_view {
            sv.consent = ConsentAsk::None;
        }
    }

    pub fn peek_feedback_unread(&mut self) {
        if self.is_demo() {
            return;
        }
        let Some(core) = self.core.clone() else {
            return;
        };
        let handle = self.handle.clone();
        std::thread::spawn(move || {
            if let Ok(n) =
                futures_lite::future::block_on(core.feedback_unread_peek("rune-fb-peek".into()))
                && let Some(h) = handle.get()
            {
                h.update(move |s, _| {
                    s.feedback_unread = n;
                });
            }
        });
    }

    pub fn sync_profile_photo(&mut self) {
        let Some(raw) = self
            .profile
            .as_ref()
            .map(|p| p.photo.trim())
            .filter(|s| !s.is_empty())
        else {
            self.profile_photo = None;
            return;
        };
        if let Some((prev, _)) = &self.profile_photo
            && prev == raw
        {
            return;
        }
        let b64_part = match raw.find("base64,") {
            Some(idx) => &raw[idx + 7..],
            None => raw,
        };
        let cleaned: String = b64_part
            .chars()
            .filter(|c| !c.is_ascii_whitespace())
            .collect();
        use base64::Engine as _;
        let decoded = base64::engine::general_purpose::STANDARD
            .decode(cleaned.as_bytes())
            .or_else(|_| {
                base64::engine::general_purpose::STANDARD_NO_PAD.decode(cleaned.as_bytes())
            });
        match decoded {
            Ok(bytes) if !bytes.is_empty() => {
                let img = self.image_cache.load(bytes);
                self.profile_photo = Some((raw.to_string(), img));
            }
            _ => {
                self.profile_photo = None;
            }
        }
    }

    pub fn sync_custom_avatar(&mut self) {
        let Some(path) = self
            .settings
            .avatar_path
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            self.custom_avatar_photo = None;
            return;
        };
        if let Some((prev, _)) = &self.custom_avatar_photo
            && prev == path
        {
            return;
        }
        match std::fs::read(path) {
            Ok(bytes) if !bytes.is_empty() => {
                let img = self.image_cache.load(bytes);
                self.custom_avatar_photo = Some((path.to_string(), img));
            }
            _ => {
                self.custom_avatar_photo = None;
            }
        }
    }

    pub fn active_avatar_image(&self) -> Option<&rune::Image> {
        if let Some((_, img)) = &self.custom_avatar_photo
            && img.size().is_some()
        {
            return Some(img);
        }
        // `Avatar.kt`: only the saved photo (`avatarPath`); VTOP's shows once "Use VTOP photo"
        // saved it.
        None
    }

    pub fn import_avatar_file(
        &mut self,
        res: Result<Option<rune::FileHandle>, rune::FileDialogError>,
    ) {
        self.avatar_sheet_open = false;
        let handle = match res {
            Ok(Some(h)) => h,
            Ok(None) => return,
            Err(err) => {
                self.show_toast(
                    "Couldn't open photo",
                    Some(err.to_string()),
                    ToastKind::Danger,
                );
                return;
            }
        };
        let Ok(bytes) = handle.read_bytes() else {
            self.show_toast("Couldn't read photo", None, ToastKind::Danger);
            return;
        };
        if bytes.is_empty() {
            return;
        }
        let path = self.data_dir.join("avatar.img");
        if let Err(err) = std::fs::write(&path, &bytes) {
            self.show_toast(
                "Couldn't save photo",
                Some(err.to_string()),
                ToastKind::Danger,
            );
            return;
        }
        let path_str = path.to_string_lossy().into_owned();
        let img = self.image_cache.load(bytes);
        self.custom_avatar_photo = Some((path_str.clone(), img));
        self.set_setting(SettingChange::AvatarPath {
            value: Some(path_str),
        });
        self.show_toast("Profile photo updated", None, ToastKind::Success);
    }

    pub fn use_vtop_avatar_photo(&mut self) {
        self.avatar_sheet_open = false;
        let Some(raw) = self
            .profile
            .as_ref()
            .map(|p| p.photo.trim())
            .filter(|s| !s.is_empty())
        else {
            self.show_toast("No VTOP photo available", None, ToastKind::Neutral);
            return;
        };
        let b64_part = match raw.find("base64,") {
            Some(idx) => &raw[idx + 7..],
            None => raw,
        };
        let cleaned: String = b64_part
            .chars()
            .filter(|c| !c.is_ascii_whitespace())
            .collect();
        use base64::Engine as _;
        let decoded = base64::engine::general_purpose::STANDARD
            .decode(cleaned.as_bytes())
            .or_else(|_| {
                base64::engine::general_purpose::STANDARD_NO_PAD.decode(cleaned.as_bytes())
            });
        match decoded {
            Ok(bytes) if !bytes.is_empty() => {
                let path = self.data_dir.join("avatar.img");
                let _ = std::fs::write(&path, &bytes);
                let path_str = path.to_string_lossy().into_owned();
                let img = self.image_cache.load(bytes);
                self.custom_avatar_photo = Some((path_str.clone(), img));
                self.set_setting(SettingChange::AvatarPath {
                    value: Some(path_str),
                });
                self.show_toast("Using VTOP photo", None, ToastKind::Success);
            }
            _ => {
                self.show_toast("Couldn't read VTOP photo", None, ToastKind::Danger);
            }
        }
    }

    pub fn remove_custom_avatar(&mut self) {
        self.avatar_sheet_open = false;
        if let Some(path) = self.settings.avatar_path.clone() {
            let _ = std::fs::remove_file(path);
        }
        self.custom_avatar_photo = None;
        self.profile_photo = None;
        self.set_setting(SettingChange::AvatarPath { value: None });
        self.show_toast("Profile photo removed", None, ToastKind::Neutral);
    }

    pub fn share_text(&mut self, title: &str, body: &str) {
        if rune::vtop_command("share_text", title, body).as_deref() == Some("ok") {
            return;
        }
        self.copy_text(body, "Wrapped summary copied");
    }

    pub fn active_page_key(&self) -> Option<&'static str> {
        match self.top() {
            Some(SubScreen::Timetable) => Some("timetable"),
            Some(SubScreen::Attendance) => Some("attendance"),
            Some(SubScreen::Exams) => Some("exams"),
            Some(SubScreen::Marks) => Some("marks"),
            Some(SubScreen::Grades) => Some("grades"),
            Some(SubScreen::Calendar) => Some("calendar"),
            Some(SubScreen::CoursePage | SubScreen::CourseView) => Some("course_page"),
            Some(SubScreen::Outing) => Some("outing"),
            Some(SubScreen::Biometric) => Some("biometric"),
            Some(SubScreen::Profile) => Some("profile"),
            Some(SubScreen::Community) => Some("community"),
            Some(_) => None,
            None => match self.active_tab_id.as_str() {
                "timetable" => Some("timetable"),
                "attendance" => Some("attendance"),
                "exams" => Some("exams"),
                "mess_or_exams" if !self.third_tab_mess => Some("exams"),
                "marks" => Some("marks"),
                "grades" => Some("grades"),
                "calendar" => Some("calendar"),
                "coursepage" => Some("course_page"),
                "outing" => Some("outing"),
                "biometric" => Some("biometric"),
                "profile" => Some("profile"),
                "community" => Some("community"),
                _ => None,
            },
        }
    }

    /// `TabBar.kt`: the newest running entry of the core's activity (`thing(label)`) and how many
    /// run.
    fn core_running_activity(&self) -> Option<(String, usize)> {
        if self.is_demo() {
            return None;
        }
        let v = self.shell_view.as_ref()?;
        let running: Vec<_> = v
            .activity
            .iter()
            .filter(|e| matches!(e.run, vmate_domain::activity::ActivityRun::Running))
            .collect();
        let label = &running.last()?.label;
        let a = label.strip_prefix("Refreshing ").unwrap_or(label);
        let bare = a.strip_prefix("Loading ").unwrap_or(a);
        let mut cs = bare.chars();
        let thing = cs
            .next()
            .map(|c| c.to_uppercase().collect::<String>() + cs.as_str())
            .unwrap_or_default();
        Some((thing, running.len()))
    }

    /// `ActivityTitle` (`TabBar.kt`): a sub-screen's title shows the newest running entry alone.
    pub fn bar_activity_title(&self) -> Option<String> {
        if let Some((thing, _)) = self.core_running_activity() {
            return Some(thing);
        }
        if self.is_demo() {
            self.bar_activity_label()
        } else {
            None
        }
    }

    /// Human-readable short task label for `TabBarLead` / `ActivityTitle` (`TabBar.kt:46, 56`):
    /// strips `"Refreshing "` / `"Loading "` prefixes and appends `" +N"` when multiple tasks run.
    pub fn bar_activity_label(&self) -> Option<String> {
        if let Some((thing, count)) = self.core_running_activity() {
            return Some(if count > 1 {
                format!("{thing} +{}", count - 1)
            } else {
                thing
            });
        }
        if !self.is_demo() {
            return None;
        }
        let mut active: Vec<String> = Vec::new();
        for (key, name) in [
            ("timetable", "Timetable"),
            ("attendance", "Attendance"),
            ("exams", "Exams"),
            ("marks", "Marks"),
            ("grades", "Grades"),
            ("calendar", "Calendar"),
            ("course_page", "Course page"),
            ("outing", "Outing"),
            ("biometric", "Biometric"),
            ("profile", "Profile"),
            ("community", "Community"),
            ("updates", "Updates"),
        ] {
            if self.page_loading.contains(key) {
                active.push(name.to_string());
            }
        }
        if !active.is_empty() {
            let head = active[0].clone();
            let extra = active.len().saturating_sub(1);
            return Some(if extra > 0 {
                format!("{head} +{extra}")
            } else {
                head
            });
        }
        if self.syncing {
            let raw = self
                .sync_status
                .as_deref()
                .map(str::trim)
                .filter(|t| !t.is_empty())
                .unwrap_or("Syncing");
            let stripped = raw
                .strip_prefix("Refreshing ")
                .or_else(|| raw.strip_prefix("Loading "))
                .or_else(|| raw.strip_prefix("Updating "))
                .or_else(|| raw.strip_prefix("Syncing "))
                .unwrap_or(raw)
                .trim_end_matches('…')
                .trim_end_matches("...")
                .trim();
            let mut chars = stripped.chars();
            let clean = match chars.next() {
                Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
                None => "Syncing".to_string(),
            };
            return Some(clean);
        }
        None
    }

    /// True if the currently visible screen has an active refresh in flight.
    pub fn is_active_page_loading(&self) -> bool {
        if self
            .active_page_key()
            .is_some_and(|k| self.page_loading.contains(k))
        {
            return true;
        }
        match self.top() {
            Some(SubScreen::Community) => self.community_loading,
            Some(SubScreen::Account) => self.account_loading,
            Some(SubScreen::ConnectedApps) => self.connected_apps_loading,
            Some(SubScreen::Feedback) => self.feedback_loading,
            Some(SubScreen::VitianBackup) => self.vitian_busy,
            Some(SubScreen::Updates) => self.updates_loading,
            None => match self.active_tab_id.as_str() {
                "community" => self.community_loading,
                _ => false,
            },
            _ => false,
        }
    }

    /// User-initiated pull-to-refresh (`PageScaffold.kt`: `PullToRefreshBox`).
    pub fn pull_refresh_now(&mut self) {
        if self.is_demo() {
            self.reload();
            self.pull_refreshing = false;
            return;
        }
        self.pull_refreshing = true;
        self.refresh_now();
        if !self.is_active_page_loading() && !self.syncing {
            self.pull_refreshing = false;
        }
    }

    pub fn refresh_now(&mut self) {
        if self.is_demo() {
            self.reload();
            return;
        }
        match self.top() {
            Some(SubScreen::Community) => self.fetch_community_now(),
            Some(SubScreen::Account) => {
                self.load_account_info();
                self.load_regno_sharing();
            }
            Some(SubScreen::ConnectedApps) => self.load_connected_apps(),
            Some(SubScreen::Connection) => self.load_route_status(),
            Some(SubScreen::Feedback) => self.load_feedback(),
            Some(SubScreen::VitianBackup) => self.refresh_vitian(),
            Some(SubScreen::Updates) => self.fetch_updates_guide_now(),
            Some(SubScreen::Biometric) => self.load_biometric(self.bio_day),
            Some(SubScreen::Settings(_)) => {
                self.forwarding_check_now(true);
            }
            Some(SubScreen::Timetable) => self.refresh_single_page("timetable"),
            Some(SubScreen::Attendance) => self.refresh_single_page("attendance"),
            Some(SubScreen::Exams) => self.refresh_single_page("exams"),
            Some(SubScreen::Marks) => self.refresh_single_page("marks"),
            Some(SubScreen::Grades) => self.refresh_single_page("grades"),
            Some(SubScreen::Calendar) => self.refresh_single_page("calendar"),
            Some(SubScreen::CoursePage | SubScreen::CourseView) => {
                self.refresh_single_page("course_page")
            }
            Some(SubScreen::Outing) => self.refresh_single_page("outing"),
            Some(SubScreen::Profile) => self.refresh_single_page("profile"),
            None => match self.active_tab_id.as_str() {
                "timetable" => self.refresh_single_page("timetable"),
                "attendance" => self.refresh_single_page("attendance"),
                "exams" => self.refresh_single_page("exams"),
                "mess_or_exams" if !self.third_tab_mess => self.refresh_single_page("exams"),
                "marks" => self.refresh_single_page("marks"),
                "grades" => self.refresh_single_page("grades"),
                "calendar" => self.refresh_single_page("calendar"),
                "coursepage" => self.refresh_single_page("course_page"),
                "outing" => self.refresh_single_page("outing"),
                "profile" => self.refresh_single_page("profile"),
                "biometric" => self.load_biometric(self.bio_day),
                "community" => self.fetch_community_now(),
                "mess" | "mess_or_exams" => self.reload(),
                _ => self.sync_real_pages(),
            },
            _ => self.sync_real_pages(),
        }
    }

    /// Targeted single-page VTOP refresh (parity with Kotlin `rememberPage` pull-to-refresh).
    pub fn refresh_single_page(&mut self, page: &'static str) {
        if self.is_demo() || self.page_loading.contains(page) {
            return;
        }
        if self.refresh_watched(page, "pull") {
            return;
        }
        let Some(core) = self.core.clone() else {
            return;
        };
        let handle = self.handle.clone();
        let sem_override = match page {
            "exams" => self.page_sem_exams.clone(),
            "marks" => self.page_sem_marks.clone(),
            "grades" => self.page_sem_grades.clone(),
            "calendar" => self.page_sem_calendar.clone(),
            _ => None,
        }
        .or_else(|| self.global_semester_id())
        .unwrap_or_default();
        self.page_loading.insert(page);
        self.page_error.remove(page);
        std::thread::spawn(move || {
            let push = |f: Box<dyn FnOnce(&mut AppState) + Send>| {
                if let Some(h) = handle.get() {
                    h.update(move |s, _| f(s));
                }
            };
            let handle_err = |page_key: &'static str, err: CoreError| match err {
                CoreError::OtpRequired { reason, issued_at } => {
                    push(Box::new(move |st| {
                        st.page_loading.remove(page_key);
                        let issued_ms = issued_at
                            .map(|sec| (sec as i64) * 1000)
                            .unwrap_or(st.now_ms);
                        st.otp_prompt = Some(OtpPrompt {
                            message: if reason.trim().is_empty() {
                                "Enter the verification code sent to your VIT-AP email.".into()
                            } else {
                                reason
                            },
                            code: TextEdit::new(""),
                            busy: false,
                            resending: false,
                            issued_at_ms: issued_ms,
                            error: None,
                        });
                        st.otp_view = OtpView::Dock;
                    }));
                }
                e => {
                    let msg = format_core_error(&e);
                    push(Box::new(move |st| {
                        st.page_loading.remove(page_key);
                        st.page_error.insert(page_key, msg);
                    }));
                }
            };
            futures_lite::future::block_on(async {
                match page {
                    "timetable" => match core.fetch_timetable("rune.pull.tt".into()).await {
                        Ok(tt) => {
                            let c = core.clone();
                            push(Box::new(move |st| {
                                st.timetable = Some(tt);
                                st.page_loading.remove("timetable");
                                st.page_error.remove("timetable");
                                st.page_updated_ms.insert("timetable", st.now_ms);
                                st.refresh_derived(&c);
                            }));
                        }
                        Err(e) => handle_err("timetable", e),
                    },
                    "attendance" => match core.fetch_attendance("rune.pull.att".into()).await {
                        Ok(att) => {
                            let keys: Vec<String> =
                                att.courses.iter().map(|c| c.key.clone()).collect();
                            let c = core.clone();
                            push(Box::new(move |st| {
                                st.attendance = Some(att);
                                st.page_loading.remove("attendance");
                                st.page_error.remove("attendance");
                                st.page_updated_ms.insert("attendance", st.now_ms);
                                st.refresh_derived(&c);
                            }));
                            for key in keys {
                                if let Ok(det) = core
                                    .fetch_attendance_detail(
                                        "rune.pull.att_det".into(),
                                        key.clone(),
                                    )
                                    .await
                                {
                                    push(Box::new(move |st| {
                                        st.attendance_details.insert(key, det);
                                    }));
                                }
                            }
                        }
                        Err(e) => handle_err("attendance", e),
                    },
                    "exams" => match core
                        .fetch_exams("rune.pull.exams".into(), sem_override)
                        .await
                    {
                        Ok(ex) => {
                            push(Box::new(move |st| {
                                st.sync_exam_group_from(&ex);
                                st.exams = Some(ex);
                                st.page_loading.remove("exams");
                                st.page_error.remove("exams");
                                st.page_updated_ms.insert("exams", st.now_ms);
                            }));
                        }
                        Err(e) => handle_err("exams", e),
                    },
                    "marks" => match core
                        .fetch_marks("rune.pull.marks".into(), sem_override)
                        .await
                    {
                        Ok(mk) => {
                            push(Box::new(move |st| {
                                st.marks = Some(mk);
                                st.page_loading.remove("marks");
                                st.page_error.remove("marks");
                                st.page_updated_ms.insert("marks", st.now_ms);
                            }));
                        }
                        Err(e) => handle_err("marks", e),
                    },
                    "grades" => {
                        let gr_res = match core
                            .fetch_grades("rune.pull.grades".into(), sem_override)
                            .await
                        {
                            Ok(g) if !g.courses.is_empty() => Ok(g),
                            _ => {
                                core.fetch_grades("rune.pull.grades".into(), String::new())
                                    .await
                            }
                        };
                        match gr_res {
                            Ok(gr) => {
                                let courses: Vec<(String, String)> = gr
                                    .courses
                                    .iter()
                                    .map(|c| (gr.semester_id.clone(), c.course_id.clone()))
                                    .collect();
                                push(Box::new(move |st| {
                                    st.grades = Some(gr);
                                    st.page_loading.remove("grades");
                                    st.page_error.remove("grades");
                                    st.page_updated_ms.insert("grades", st.now_ms);
                                }));
                                if let Ok(gh) =
                                    core.fetch_grade_history("rune.pull.gh".into()).await
                                {
                                    push(Box::new(move |st| st.grade_history = Some(gh)));
                                }
                                for (gsem, cid) in courses {
                                    if let Ok(gd) = core
                                        .fetch_grade_details(
                                            "rune.pull.gd".into(),
                                            gsem,
                                            cid.clone(),
                                        )
                                        .await
                                    {
                                        push(Box::new(move |st| {
                                            st.grade_details.insert(cid, gd);
                                        }));
                                    }
                                }
                            }
                            Err(e) => handle_err("grades", e),
                        }
                    }
                    "calendar" => {
                        match core
                            .fetch_calendar("rune.pull.cal".into(), sem_override)
                            .await
                        {
                            Ok(cal) => {
                                let c = core.clone();
                                push(Box::new(move |st| {
                                    let (ty, tm, _) = crate::design::civil(st.today);
                                    let target = format!("{ty:04}-{tm:02}");
                                    st.cal_month = cal
                                        .months
                                        .iter()
                                        .position(|m| m.month == target)
                                        .unwrap_or_else(|| cal.months.len().saturating_sub(1));
                                    st.calendar = Some(cal);
                                    st.page_loading.remove("calendar");
                                    st.page_error.remove("calendar");
                                    st.page_updated_ms.insert("calendar", st.now_ms);
                                    st.refresh_derived(&c);
                                }));
                            }
                            Err(e) => handle_err("calendar", e),
                        }
                    }
                    "course_page" => match core.fetch_course_page("rune.pull.cp".into()).await {
                        Ok(cp) => {
                            push(Box::new(move |st| {
                                st.course_page = Some(cp);
                                st.page_loading.remove("course_page");
                                st.page_error.remove("course_page");
                                st.page_updated_ms.insert("course_page", st.now_ms);
                            }));
                        }
                        Err(e) => handle_err("course_page", e),
                    },
                    "profile" => match core.fetch_profile("rune.pull.prof".into()).await {
                        Ok(pr) => {
                            push(Box::new(move |st| {
                                st.profile = Some(pr);
                                st.sync_profile_photo();
                                st.page_loading.remove("profile");
                                st.page_error.remove("profile");
                                st.page_updated_ms.insert("profile", st.now_ms);
                            }));
                        }
                        Err(e) => handle_err("profile", e),
                    },
                    "outing" => {
                        let mut first_err: Option<CoreError> = None;
                        match core.fetch_general_outing("rune.pull.go".into()).await {
                            Ok(go) => push(Box::new(move |st| st.general_outing = Some(go))),
                            Err(e) => first_err = Some(e),
                        }
                        match core.fetch_vacation_outing("rune.pull.vo".into()).await {
                            Ok(vo) => push(Box::new(move |st| st.vacation_outing = Some(vo))),
                            Err(e) if first_err.is_none() => first_err = Some(e),
                            Err(_) => {}
                        }
                        match core.fetch_weekend_outing("rune.pull.wo".into()).await {
                            Ok(wo) => push(Box::new(move |st| st.weekend_outing = Some(wo))),
                            Err(e) if first_err.is_none() => first_err = Some(e),
                            Err(_) => {}
                        }
                        if let Some(e) = first_err {
                            handle_err("outing", e);
                        } else {
                            push(Box::new(|st| {
                                st.page_loading.remove("outing");
                                st.page_error.remove("outing");
                                st.page_updated_ms.insert("outing", st.now_ms);
                            }));
                        }
                    }
                    _ => {
                        push(Box::new(move |st| {
                            st.page_loading.remove(page);
                        }));
                    }
                }
                push(Box::new(|st| {
                    st.pull_refreshing = false;
                }));
            });
        });
    }

    /// Opens the visible screen's page watches; the core's open-app sweep and each watch's open
    /// rules decide what is fetched (`rememberPage`), never a walk over every page here.
    pub fn sync_real_pages(&mut self) {
        if self.is_demo() {
            return;
        }
        self.reconcile_watches();
    }

    /// Re-reads every page for the selected semester.
    pub fn reload(&mut self) {
        let Some(core) = self.core.clone() else {
            return;
        };
        let f = |n: &str| format!("rune-{n}");
        futures_lite::future::block_on(async {
            self.semesters = core.fetch_semesters(f("sem")).await.ok();
            let sem = self
                .semesters
                .as_ref()
                .and_then(|s| {
                    s.selected
                        .clone()
                        .or_else(|| s.items.first().map(|i| i.id.clone()))
                })
                .unwrap_or_default();
            self.timetable = core.fetch_timetable(f("tt")).await.ok();
            self.attendance = core.fetch_attendance(f("att")).await.ok();
            self.attendance_details.clear();
            if let Some(att) = &self.attendance {
                for c in &att.courses {
                    if let Ok(d) = core
                        .fetch_attendance_detail(f("att-det"), c.key.clone())
                        .await
                    {
                        self.attendance_details.insert(c.key.clone(), d);
                    }
                }
            }
            self.marks = core.fetch_marks(f("marks"), sem.clone()).await.ok();
            self.exams = core.fetch_exams(f("exams"), sem.clone()).await.ok();
            self.calendar = core.fetch_calendar(f("cal"), sem.clone()).await.ok();
            // Grades default to the newest semester with grades (VTOP's own pick).
            self.grades = core.fetch_grades(f("grades"), String::new()).await.ok();
            self.grade_history = core.fetch_grade_history(f("gh")).await.ok();
            self.grade_details.clear();
            if let Some(g) = &self.grades {
                for c in &g.courses {
                    if let Some(d) = core.cached_grade_details(
                        f("gd"),
                        g.semester_id.clone(),
                        c.course_id.clone(),
                    ) {
                        self.grade_details.insert(c.course_id.clone(), d);
                    } else if let Ok(d) = core
                        .fetch_grade_details(f("gd"), g.semester_id.clone(), c.course_id.clone())
                        .await
                    {
                        self.grade_details.insert(c.course_id.clone(), d);
                    }
                }
            }
            self.course_page = core.fetch_course_page(f("cp")).await.ok();
            self.general_outing = core.fetch_general_outing(f("go")).await.ok();
            self.vacation_outing = core.fetch_vacation_outing(f("vo")).await.ok();
            self.weekend_outing = core.fetch_weekend_outing(f("wo")).await.ok();
            self.profile = core.fetch_profile(f("prof")).await.ok();
        });
        self.days = core.timetable_days(f("days"), monday_of(self.today), 14);
        self.outlook = core
            .attendance_outlook(f("outlook"))
            .into_iter()
            .map(|o| (o.key, o.plan))
            .collect();
        // The RAM-only demo never compares pages (vmate-core diffs only pages on disk), so its
        // inbox stays empty; the `changes` scene fills it with `sample_changes`.
        self.changes = core.changes(f("changes"));
        self.docs = core.docs(f("docs"));
        self.mess = Some(core.mess_today(f("mess"), self.now_ms));
        self.wrapped = core.cached_wrapped(f("wrap"));
        if !self.plan_edited || self.plan_rows.is_empty() {
            self.plan_rows = core
                .planner_courses(f("plan"))
                .into_iter()
                .map(|c| PlanRow {
                    code: c.code,
                    name: c.name,
                    credits: c.credits,
                    grade: "A".into(),
                })
                .collect();
        }
        if let Some(ex) = self.exams.clone() {
            self.sync_exam_group_from(&ex);
        }
        if let Some(cal) = &self.calendar {
            let (ty, tm, _) = crate::design::civil(self.today);
            let target = format!("{ty:04}-{tm:02}");
            self.cal_month = cal
                .months
                .iter()
                .position(|m| m.month == target)
                .unwrap_or_else(|| cal.months.len().saturating_sub(1));
        }
        self.load_biometric(self.bio_day);
    }

    pub fn load_biometric(&mut self, day: i32) {
        self.bio_day = day;
        let Some(core) = self.core.clone() else {
            return;
        };
        let cached = core.cached_biometric("rune-bio".into(), day);
        let should_refetch = cached.is_none()
            || (!self.is_demo() && core.biometric_refetch("rune-bio-rf".into(), day));
        if let Some(c) = cached {
            self.biometric = Some(c);
            self.page_error.remove("biometric");
        }
        if !self.is_demo() {
            // The day's watch (`BiometricScreen.kt`) fetches it; a pull refreshes it.
            self.reconcile_watches();
            if self.pull_refreshing {
                self.refresh_watched("biometric", "pull");
            }
            return;
        }
        if !should_refetch {
            return;
        }
        if self.is_demo() {
            match futures_lite::future::block_on(core.fetch_biometric("rune-bio".into(), day)) {
                Ok(bio) => {
                    self.biometric = Some(bio);
                    self.page_error.remove("biometric");
                }
                Err(e) => {
                    self.page_error.insert("biometric", format_core_error(&e));
                }
            }
        } else {
            self.page_loading.insert("biometric");
            self.page_error.remove("biometric");
            let handle = self.handle.clone();
            std::thread::spawn(move || {
                let res =
                    futures_lite::future::block_on(core.fetch_biometric("rune-bio".into(), day));
                if let Some(h) = handle.get() {
                    h.update(move |s, _| {
                        s.page_loading.remove("biometric");
                        s.pull_refreshing = false;
                        if s.bio_day == day {
                            match res {
                                Ok(bio) => {
                                    s.biometric = Some(bio);
                                    s.page_error.remove("biometric");
                                    s.page_updated_ms.insert("biometric", s.now_ms);
                                }
                                Err(e) => {
                                    s.page_error.insert("biometric", format_core_error(&e));
                                }
                            }
                        }
                    });
                }
            });
        }
    }

    pub fn refetch_biometric_now(&mut self) {
        let day = self.bio_day;
        if self.is_demo() {
            self.load_biometric(day);
            self.show_toast("Demo data is up to date", None, ToastKind::Neutral);
            return;
        }
        let Some(core) = self.core.clone() else {
            return;
        };
        self.page_loading.insert("biometric");
        self.page_error.remove("biometric");
        let handle = self.handle.clone();
        std::thread::spawn(move || {
            let res =
                futures_lite::future::block_on(core.fetch_biometric("rune-bio-force".into(), day));
            if let Some(h) = handle.get() {
                h.update(move |s, _| {
                    s.page_loading.remove("biometric");
                    s.pull_refreshing = false;
                    if s.bio_day == day {
                        match res {
                            Ok(bio) => {
                                s.biometric = Some(bio);
                                s.page_error.remove("biometric");
                                s.page_updated_ms.insert("biometric", s.now_ms);
                            }
                            Err(e) => {
                                s.page_error.insert("biometric", format_core_error(&e));
                            }
                        }
                    }
                });
            }
        });
    }

    pub fn open_course_view(&mut self, course_id: String) {
        self.active_course_id = Some(course_id.clone());
        let insights = self.settings.calculated_insights;
        let Some(core) = self.core.clone() else {
            return;
        };
        if let Some(cached) =
            core.cached_course_view("rune-cv".into(), course_id.clone(), None, insights)
        {
            self.course_view = Some(cached);
        } else if self.is_demo() {
            self.course_view = futures_lite::future::block_on(core.fetch_course_view(
                "rune-cv".into(),
                course_id,
                None,
                insights,
            ))
            .ok();
        } else {
            self.course_view = None;
            self.page_loading.insert("course_view");
            self.page_error.remove("course_view");
            let handle = self.handle.clone();
            std::thread::spawn(move || {
                let res = futures_lite::future::block_on(core.fetch_course_view(
                    "rune-cv".into(),
                    course_id,
                    None,
                    insights,
                ));
                if let Some(h) = handle.get() {
                    h.update(move |s, _| {
                        s.page_loading.remove("course_view");
                        match res {
                            Ok(cv) => {
                                s.course_view = Some(cv);
                                s.page_error.remove("course_view");
                            }
                            Err(e) => {
                                s.page_error.insert("course_view", format_core_error(&e));
                            }
                        }
                    });
                }
            });
        }
        self.push(SubScreen::CourseView);
    }

    pub fn set_setting(&mut self, change: SettingChange) {
        if let Some(store) = &self.settings_store {
            self.settings = store.set(change);
            self.third_tab_mess = self.settings.nav_tabs.iter().any(|t| t == "mess");
            if let Some(core) = &self.core {
                self.now_tab = core.now_tab("rune-setting-now-tab".into(), self.now_ms);
            }
            self.sync_color_scheme();
        }
    }

    pub fn sync_color_scheme(&self) {
        let mode = self.settings.theme_mode;
        if self.synced_color_scheme.get() == Some(mode) {
            return;
        }
        if let Some(h) = self.handle.get() {
            let scheme = match mode {
                vmate_domain::policy::settings_rows::ThemeMode::System => rune::ColorScheme::System,
                vmate_domain::policy::settings_rows::ThemeMode::Light => rune::ColorScheme::Light,
                vmate_domain::policy::settings_rows::ThemeMode::Dark => rune::ColorScheme::Dark,
            };
            h.set_color_scheme(scheme);
            self.synced_color_scheme.set(Some(mode));
        }
    }

    pub fn full_semester_label(&self) -> String {
        self.semesters
            .as_ref()
            .and_then(|s| {
                let sel = s.selected.as_deref();
                s.items
                    .iter()
                    .find(|i| sel == Some(i.id.as_str()))
                    .or_else(|| s.items.first())
            })
            .map(|s| {
                if s.year.is_empty() {
                    s.name.clone()
                } else {
                    format!("{} {}", s.season, s.year)
                }
            })
            .unwrap_or_else(|| "Winter 2026-27".into())
    }

    /// Matches Kotlin's `shortSemesterName(semester)` (`SemesterSheet.kt:138`): `"Winter 2026-27"`.
    pub fn short_semester_label(&self) -> String {
        self.full_semester_label()
    }

    /// Header avatar initial (`TabBar.kt:198`): 1st uppercase char of the VTOP username (`"Y"`).
    pub fn avatar_initial(&self) -> String {
        self.username
            .as_deref()
            .and_then(|u| u.trim().chars().next())
            .map(|c| c.to_uppercase().to_string())
            .unwrap_or_else(|| {
                self.initials()
                    .chars()
                    .next()
                    .map(|c| c.to_uppercase().to_string())
                    .unwrap_or_else(|| "•".into())
            })
    }

    pub fn initials(&self) -> String {
        self.profile
            .as_ref()
            .map(|p| p.initials.clone())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "VM".into())
    }

    /// Dynamic bottom-bar tab IDs matching `Nav.kt` + `Features.kt::available`.
    pub fn nav_tab_ids(&self) -> Vec<String> {
        let demo = self.is_demo();
        let filtered: Vec<String> = self
            .settings
            .nav_tabs
            .iter()
            .filter(|id| !(demo && id.as_str() == "vtop"))
            .cloned()
            .collect();
        if filtered.is_empty() {
            vec![
                "timetable".into(),
                "attendance".into(),
                "mess_or_exams".into(),
                "more".into(),
            ]
        } else {
            filtered
        }
    }

    /// Resolved bottom-bar tab items using `Core::now_tab` for `"mess_or_exams"`.
    pub fn visible_nav_tabs(&self) -> Vec<NavTabItem> {
        self.nav_tab_ids()
            .into_iter()
            .map(|id| {
                let (label, icon) = match id.as_str() {
                    "timetable" => ("Timetable".into(), Icon::CalendarDays),
                    "attendance" => ("Attendance".into(), Icon::UserCheck),
                    "mess_or_exams" => match &self.now_tab {
                        NowTab::Exams => ("Exams".into(), Icon::CalendarClock),
                        NowTab::Meal { meal } => (meal.label(), Icon::Utensils),
                        NowTab::Menu => ("Mess".into(), Icon::Utensils),
                    },
                    "exams" => ("Exams".into(), Icon::CalendarClock),
                    "mess" => ("Mess".into(), Icon::Utensils),
                    "marks" => ("Marks".into(), Icon::ChartColumn),
                    "grades" => ("Grades".into(), Icon::GraduationCap),
                    "calendar" => ("Calendar".into(), Icon::Calendar),
                    "coursepage" => ("Course page".into(), Icon::BookOpen),
                    "outing" => ("Outing".into(), Icon::DoorOpen),
                    "biometric" => ("Biometric".into(), Icon::Fingerprint),
                    "docs" => ("Docs".into(), Icon::Files),
                    "profile" => ("Profile".into(), Icon::CircleUser),
                    "vtop" => ("VTOP".into(), Icon::Globe),
                    "community" => ("Community".into(), Icon::Shapes),
                    "inbox" => ("Changes".into(), Icon::Bell),
                    "settings" => ("Settings".into(), Icon::Settings),
                    _ => ("More".into(), Icon::LayoutGrid),
                };
                NavTabItem { id, label, icon }
            })
            .collect()
    }

    pub fn cancel_nav_scrub(&mut self) {
        self.nav_scrub_pos = None;
        self.nav_scrub_anchor = 0.0;
        self.nav_scrub_velocity = 0.0;
        self.nav_scrub_cancelled_vert = false;
    }

    pub fn reset_nav_bar_scroll(&mut self) {
        if let Ok(mut tr) = self.nav_bar_scroll_tracker.lock() {
            tr.active_tab = self.active_tab_id.clone();
            tr.offset = 0.0;
            tr.top_bar_offset = 0.0;
            tr.scroll_gen = tr.scroll_gen.wrapping_add(1);
        }
        self.nav_bar_live_offset.set([0.0, 0.0]);
        self.root_top_bar_live_offset.set([0.0, 0.0]);
        self.pull_indicator_offset.set([0.0, -48.0]);
        self.pull_indicator_opacity.set(0.0);
        self.pull_indicator_scale.set(0.6);
        self.pull_indicator_progress.set(0.0);
        self.pull_refreshing = false;
    }

    pub fn restore_sub_bar_scroll_for(&mut self, depth: usize) {
        let y = self
            .nav_bar_scroll_tracker
            .lock()
            .ok()
            .and_then(|tr| tr.sub_scroll_by_depth.get(&depth).copied())
            .unwrap_or(0.0);
        if let Ok(mut tr) = self.nav_bar_scroll_tracker.lock() {
            tr.sub_scroll_y = y;
            tr.pull_armed = false;
        }
        let collapse = y.clamp(0.0, 48.0);
        let f = collapse / 48.0;
        self.sub_bar_expanded_offset.set([0.0, -collapse]);
        self.sub_bar_expanded_opacity.set(1.0 - f);
        self.sub_bar_collapsed_opacity
            .set(crate::design::top_title_alpha_easing(f));
        self.pull_indicator_offset.set([0.0, -48.0]);
        self.pull_indicator_opacity.set(0.0);
        self.pull_indicator_scale.set(0.6);
        self.pull_indicator_progress.set(0.0);
        self.pull_refreshing = false;
    }

    pub fn select_tab_id(&mut self, id: &str, tx: Option<&mut rune::Tx>) {
        let tabs = self.nav_tab_ids();
        let cur_idx = tabs
            .iter()
            .position(|t| t == &self.active_tab_id)
            .unwrap_or(0);
        let next_idx = tabs.iter().position(|t| t == id).unwrap_or(0);
        let mapped_root = match id {
            "timetable" => RootTab::Timetable,
            "attendance" => RootTab::Attendance,
            "mess_or_exams" | "exams" | "mess" => RootTab::Exams,
            _ => RootTab::More,
        };
        if self.active_tab_id == id {
            self.reset_nav_bar_scroll();
            match id {
                "mess" => {
                    self.mess_week_offset = 0;
                    self.mess_day = crate::design::weekday(self.today);
                    self.mess_day_dir = NavDir::Forward;
                }
                "mess_or_exams" if self.third_tab_mess => {
                    self.mess_week_offset = 0;
                    self.mess_day = crate::design::weekday(self.today);
                    self.mess_day_dir = NavDir::Forward;
                }
                "grades" => self.grades_view = 0,
                "outing" => {
                    self.outing_tab = 0;
                    self.outing_form = false;
                }
                "profile" => self.profile_tab = 0,
                _ => {}
            }
            self.select_tab(mapped_root, tx);
            return;
        }
        self.tab_dir = if next_idx >= cur_idx {
            NavDir::Forward
        } else {
            NavDir::Back
        };
        self.active_tab_id = id.to_string();
        self.tab = mapped_root;
        if id == "vtop" {
            self.prepare_vtop_web_session(false);
        } else if self.vtop_overlay_visible.get() {
            self.destroy_vtop_webview();
        }
        if id == "more" && !self.community_loading {
            if self.community.is_none() || !self.page_updated_ms.contains_key("community") {
                self.fetch_community_now();
            }
            if !self.is_demo() {
                self.peek_feedback_unread();
            }
        }
        if id == "inbox" {
            self.changes_fresh = self
                .changes
                .iter()
                .take(self.changes_unseen as usize)
                .map(|c| c.id.clone())
                .collect();
            self.mark_changes_seen_now();
        }
        self.cancel_nav_scrub();
        self.reset_nav_bar_scroll();
        if let Some(t) = tx
            && self.settings.haptics
        {
            t.haptic(rune::Haptic::Selection);
        }
    }

    pub fn open_activity_sheet(&mut self) {
        self.activity_sheet_open = true;
        self.start_log_tail();
    }

    /// Whether a list of runs (Activity sheet or screen, Inspector, sync history) is shown.
    fn runs_on_screen(&self) -> bool {
        self.activity_sheet_open
            || matches!(
                self.top(),
                Some(SubScreen::Activity | SubScreen::Inspector | SubScreen::SyncHistory)
            )
    }

    /// `Inspector.tail`: re-reads the log every 500 ms while runs are on screen, so a run shows
    /// as it starts and ends.
    pub fn start_log_tail(&mut self) {
        let Some(lv) = self.log_view.clone() else {
            return;
        };
        if self.log_tailing.swap(true, Ordering::SeqCst) {
            return;
        }
        lv.poll();
        let flag = self.log_tailing.clone();
        let handle = self.handle.clone();
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(std::time::Duration::from_millis(500));
                let Some(h) = handle.get() else {
                    continue;
                };
                let (tx, rx) = std::sync::mpsc::channel();
                h.update(move |s, _| {
                    let on = s.runs_on_screen();
                    if !on {
                        s.log_tailing.store(false, Ordering::SeqCst);
                    }
                    let _ = tx.send(on);
                });
                // Stop once the list left (or the app went: the update never ran).
                if !rx
                    .recv_timeout(std::time::Duration::from_secs(5))
                    .unwrap_or(false)
                {
                    flag.store(false, Ordering::SeqCst);
                    return;
                }
                lv.poll();
                h.update(|_, _| {});
            }
        });
    }

    pub fn global_semester_id(&self) -> Option<String> {
        self.semesters.as_ref().and_then(|s| {
            s.selected
                .clone()
                .or_else(|| s.items.first().map(|i| i.id.clone()))
        })
    }

    pub fn active_semester_id(&self, target: SemesterTarget) -> Option<String> {
        let override_id = if self.settings.semester_picker {
            match target {
                SemesterTarget::Global => None,
                SemesterTarget::Exams => self.page_sem_exams.as_ref(),
                SemesterTarget::Marks => self.page_sem_marks.as_ref(),
                SemesterTarget::Grades => self.page_sem_grades.as_ref(),
                SemesterTarget::Calendar => self.page_sem_calendar.as_ref(),
            }
        } else {
            None
        };
        override_id.cloned().or_else(|| match target {
            // `defaultGradesSemester`: the second newest, as VTOP grades the last finished one.
            SemesterTarget::Grades => {
                let items = self
                    .semesters
                    .as_ref()
                    .map(|s| s.items.as_slice())
                    .unwrap_or(&[]);
                items
                    .get(1)
                    .or_else(|| items.first())
                    .map(|i| i.id.clone())
                    .or_else(|| self.global_semester_id())
            }
            _ => self.global_semester_id(),
        })
    }

    pub fn semester_for(&self, target: SemesterTarget) -> (String, bool) {
        let global = self.global_semester_id();
        let active = self.active_semester_id(target);
        let is_other = active.is_some() && active != global;
        let label = self
            .semesters
            .as_ref()
            .and_then(|s| {
                s.items
                    .iter()
                    .find(|i| active.as_deref() == Some(i.id.as_str()))
                    .or_else(|| s.items.first())
            })
            .map(|s| format!("{} {}", s.season, s.year))
            .unwrap_or_else(|| self.full_semester_label());
        (label, is_other)
    }

    pub fn select_semester(&mut self, sem_id: String) {
        let target = self
            .semester_sheet_target
            .take()
            .unwrap_or(SemesterTarget::Global);
        let Some(core) = self.core.clone() else {
            return;
        };
        if target == SemesterTarget::Global || !self.settings.semester_picker {
            self.page_sem_exams = None;
            self.page_sem_marks = None;
            self.page_sem_grades = None;
            self.page_sem_calendar = None;
            self.exams_group_pinned = false;
            self.selected_day = self.today;
            self.tt_week_offset = 0;
            if core.select_semester("rune-sel-sem".into(), sem_id).is_ok() {
                if self.is_demo() {
                    self.reload();
                } else {
                    self.load_cached();
                    self.sync_real_pages();
                }
            }
            return;
        }

        // Per-page semester override: keep Timetable & Attendance on the student's active semester.
        let global = self.global_semester_id();
        let ov = if global.as_deref() == Some(sem_id.as_str()) {
            None
        } else {
            Some(sem_id.clone())
        };
        match target {
            SemesterTarget::Exams => {
                self.page_sem_exams = ov;
                self.exams_group_pinned = false;
                self.selected_exam_group_name = None;
                self.exams = core.cached_exams("rune-p-exams".into(), sem_id.clone());
                if let Some(ex) = self.exams.clone() {
                    self.sync_exam_group_from(&ex);
                }
            }
            SemesterTarget::Marks => {
                self.page_sem_marks = ov;
                self.marks = core.cached_marks("rune-p-marks".into(), sem_id.clone());
            }
            SemesterTarget::Grades => {
                self.page_sem_grades = ov;
                self.grades_view = 0;
                self.grades = core.cached_grades("rune-p-grades".into(), sem_id.clone());
                self.grade_open = None;
                self.grade_details.clear();
                if let Some(g) = &self.grades {
                    for c in &g.courses {
                        if let Some(d) = core.cached_grade_details(
                            "rune-p-gd".into(),
                            g.semester_id.clone(),
                            c.course_id.clone(),
                        ) {
                            self.grade_details.insert(c.course_id.clone(), d);
                        }
                    }
                }
            }
            SemesterTarget::Calendar => {
                self.page_sem_calendar = ov;
                self.calendar = core.cached_calendar("rune-p-cal".into(), sem_id.clone());
                if let Some(cal) = &self.calendar {
                    let (ty, tm, _) = crate::design::civil(self.today);
                    let target_ym = format!("{ty:04}-{tm:02}");
                    self.cal_month = cal
                        .months
                        .iter()
                        .position(|m| m.month == target_ym)
                        .unwrap_or(0);
                }
            }
            SemesterTarget::Global => unreachable!(),
        }

        if self.is_demo() {
            return;
        }
        let handle = self.handle.clone();
        self.syncing = true;
        let page_key = match target {
            SemesterTarget::Exams => "exams",
            SemesterTarget::Marks => "marks",
            SemesterTarget::Grades => "grades",
            SemesterTarget::Calendar => "calendar",
            SemesterTarget::Global => "",
        };
        if !page_key.is_empty() {
            self.page_loading.insert(page_key);
            self.page_error.remove(page_key);
        }
        std::thread::spawn(move || {
            let push = |f: Box<dyn FnOnce(&mut AppState) + Send>| {
                if let Some(h) = handle.get() {
                    h.update(move |s, _| f(s));
                }
            };
            futures_lite::future::block_on(async {
                match target {
                    SemesterTarget::Exams => {
                        match core.fetch_exams("rune.p.exams".into(), sem_id).await {
                            Ok(ex) => {
                                push(Box::new(move |st| {
                                    st.sync_exam_group_from(&ex);
                                    st.exams = Some(ex);
                                    st.page_loading.remove("exams");
                                    st.page_error.remove("exams");
                                    st.page_updated_ms.insert("exams", st.now_ms);
                                }));
                            }
                            Err(e) => {
                                let msg = format_core_error(&e);
                                push(Box::new(move |st| {
                                    st.page_loading.remove("exams");
                                    st.page_error.insert("exams", msg);
                                }));
                            }
                        }
                    }
                    SemesterTarget::Marks => {
                        match core.fetch_marks("rune.p.marks".into(), sem_id).await {
                            Ok(mk) => {
                                push(Box::new(move |st| {
                                    st.marks = Some(mk);
                                    st.page_loading.remove("marks");
                                    st.page_error.remove("marks");
                                    st.page_updated_ms.insert("marks", st.now_ms);
                                }));
                            }
                            Err(e) => {
                                let msg = format_core_error(&e);
                                push(Box::new(move |st| {
                                    st.page_loading.remove("marks");
                                    st.page_error.insert("marks", msg);
                                }));
                            }
                        }
                    }
                    SemesterTarget::Grades => {
                        match core.fetch_grades("rune.p.grades".into(), sem_id).await {
                            Ok(gr) => {
                                let pairs: Vec<(String, String)> = gr
                                    .courses
                                    .iter()
                                    .map(|c| (gr.semester_id.clone(), c.course_id.clone()))
                                    .collect();
                                push(Box::new(move |st| {
                                    st.grades = Some(gr);
                                    st.grade_details.clear();
                                    st.page_loading.remove("grades");
                                    st.page_error.remove("grades");
                                    st.page_updated_ms.insert("grades", st.now_ms);
                                }));
                                for (gsem, cid) in pairs {
                                    if let Ok(gd) = core
                                        .fetch_grade_details("rune.p.gd".into(), gsem, cid.clone())
                                        .await
                                    {
                                        push(Box::new(move |st| {
                                            st.grade_details.insert(cid, gd);
                                        }));
                                    }
                                }
                            }
                            Err(e) => {
                                let msg = format_core_error(&e);
                                push(Box::new(move |st| {
                                    st.page_loading.remove("grades");
                                    st.page_error.insert("grades", msg);
                                }));
                            }
                        }
                    }
                    SemesterTarget::Calendar => {
                        match core.fetch_calendar("rune.p.cal".into(), sem_id).await {
                            Ok(cal) => {
                                push(Box::new(move |st| {
                                    let (ty, tm, _) = crate::design::civil(st.today);
                                    let want = format!("{ty:04}-{tm:02}");
                                    st.cal_month = cal
                                        .months
                                        .iter()
                                        .position(|m| m.month == want)
                                        .unwrap_or_else(|| cal.months.len().saturating_sub(1));
                                    st.calendar = Some(cal);
                                    st.page_loading.remove("calendar");
                                    st.page_error.remove("calendar");
                                    st.page_updated_ms.insert("calendar", st.now_ms);
                                }));
                            }
                            Err(e) => {
                                let msg = format_core_error(&e);
                                push(Box::new(move |st| {
                                    st.page_loading.remove("calendar");
                                    st.page_error.insert("calendar", msg);
                                }));
                            }
                        }
                    }
                    SemesterTarget::Global => {}
                }
                push(Box::new(|st| st.syncing = false));
            });
        });
    }

    /// Mirrors Compose `Shell.kt` tab selection + `LocalTabReselect` (re-tapping resets the tab
    /// and scrolls back to top).
    pub fn select_tab(&mut self, tab: RootTab, tx: Option<&mut rune::Tx>) {
        if self.tab == tab {
            match tab {
                RootTab::Timetable => {
                    self.tt_mode = TimetableMode::Agenda;
                    self.tt_week_offset = 0;
                    self.select_day(self.today, None);
                }
                RootTab::Attendance => {
                    self.attendance_filter = AttendanceFilter::All;
                }
                RootTab::Exams => {
                    self.exams_group_pinned = false;
                    self.selected_exam_group_name = None;
                    if let Some(ex) = self.exams.clone() {
                        self.sync_exam_group_from(&ex);
                    }
                }
                RootTab::More => {}
            }
            if let Some(t) = tx {
                let key = format!("screen-root-{}", self.active_tab_id);
                t.scroll_to(&key, 0.0, 0.0);
                if self.settings.haptics {
                    t.haptic(rune::Haptic::Selection);
                }
            }
            return;
        }
        self.tab_dir = if tab.index() > self.tab.index() {
            NavDir::Forward
        } else {
            NavDir::Back
        };
        if let Some(t) = tx
            && self.settings.haptics
        {
            t.haptic(rune::Haptic::Selection);
        }
        self.tab = tab;
        self.close_sheets();
    }

    pub fn select_day(&mut self, day: i32, tx: Option<&mut rune::Tx>) {
        if self.selected_day == day {
            return;
        }
        self.day_dir = if day > self.selected_day {
            NavDir::Forward
        } else {
            NavDir::Back
        };
        if let Some(t) = tx
            && self.settings.haptics
        {
            t.haptic(rune::Haptic::Selection);
        }
        self.selected_day = day;
    }

    pub fn open_course_sheet(&mut self, key: String) {
        self.course_sheet_key = Some(key.clone());
        self.course_tab = 0;
        self.sim_attend = 0;
        self.sim_skip = 0;
        self.sim_od = 0;
        self.goal = 75;
        self.course_cal_month = None;
        self.att_calc_horizon = 0;
        self.att_calc_marked_days.clear();
        self.att_try_it = false;
        self.att_details_error = None;
        if !self.attendance_details.contains_key(&key) {
            self.fetch_attendance_detail_now(key);
        }
    }

    pub fn top(&self) -> Option<SubScreen> {
        self.stack.last().copied()
    }

    pub fn push(&mut self, screen: SubScreen) {
        self.close_sheets();
        if screen == SubScreen::Activity {
            // `ActivityScreen`'s filter and "Show older" are per visit.
            self.activity_older = false;
            self.activity_filter = 0;
        }
        if self.top() == Some(screen) {
            return;
        }
        if screen == SubScreen::Wrapped {
            let sem_key = self.full_semester_label();
            self.wrapped_slide = self
                .wrapped_slides_by_sem
                .get(&sem_key)
                .copied()
                .unwrap_or(0);
            let id = self
                .wrapped
                .as_ref()
                .map(|w| w.semester_id.clone())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| sem_key.clone());
            self.mark_wrapped_seen(id);
            if !self.is_demo() {
                self.fetch_wrapped_previous_now();
            }
        }
        if screen == SubScreen::Changes {
            if let Some(core) = &self.core {
                let ids = core.unseen_change_ids("rune-unseen-ids".into());
                if !ids.is_empty() {
                    self.changes_fresh = ids.into_iter().collect();
                }
            }
            self.mark_changes_seen_now();
        }
        if screen == SubScreen::Community && self.community.is_none() && !self.community_loading {
            self.fetch_community_now();
        }
        if screen == SubScreen::Account {
            if let Some(u) = self.username.clone() {
                self.account_edit_user.replace_text(&u);
            }
            self.account_edit_pass.replace_text("");
            self.account_edit_pass_shown = false;
            self.account_save_error = None;
            self.load_account_info();
            self.load_regno_sharing();
        }
        if matches!(screen, SubScreen::Settings(_)) && !self.is_demo() {
            self.forwarding_check_now(true);
        }
        if screen == SubScreen::VtopWeb {
            self.vtop_menu_open = false;
            self.vtop_search_open = false;
            self.vtop_page_title = None;
            if let Some(core) = &self.core {
                self.vtop_recent_pages = core.vtop_recent("rune.vtop.recent".into());
            }
            self.prepare_vtop_web_session(false);
        }
        if screen == SubScreen::ConnectedApps {
            self.load_connected_apps();
        }
        if screen == SubScreen::Connection {
            self.load_route_status();
        }
        if screen == SubScreen::Feedback {
            self.load_feedback();
        }
        if screen == SubScreen::VitianBackup {
            self.refresh_vitian();
        }
        if screen == SubScreen::Updates {
            self.fetch_updates_guide_now();
        }
        if screen == SubScreen::Biometric {
            let (y, m, _) = crate::design::civil(self.bio_day);
            self.bio_picker_year = y;
            self.bio_picker_month = m;
            if self.biometric.is_none() && !self.is_demo() {
                self.load_biometric(self.bio_day);
            }
        }
        if !self.is_demo() {
            match screen {
                SubScreen::Exams if self.exams.is_none() => self.refresh_single_page("exams"),
                SubScreen::Marks if self.marks.is_none() => self.refresh_single_page("marks"),
                SubScreen::Grades if self.grades.is_none() => self.refresh_single_page("grades"),
                SubScreen::Calendar if self.calendar.is_none() => {
                    self.refresh_single_page("calendar")
                }
                SubScreen::CoursePage if self.course_page.is_none() => {
                    self.refresh_single_page("course_page")
                }
                SubScreen::Outing
                    if self.general_outing.is_none()
                        && self.vacation_outing.is_none()
                        && self.weekend_outing.is_none() =>
                {
                    self.refresh_single_page("outing")
                }
                SubScreen::Profile if self.profile.is_none() => self.refresh_single_page("profile"),
                _ => {}
            }
        }
        if matches!(
            screen,
            SubScreen::Inspector | SubScreen::SyncHistory | SubScreen::Activity
        ) {
            if let Some(lv) = &self.log_view {
                lv.poll();
            }
            self.start_log_tail();
        }
        if screen == SubScreen::Server {
            if let Some(core) = &self.core {
                let raw = core.dev_forwarding_server("rune-srv".into());
                let cur = if raw.trim().is_empty() {
                    vmate_core::default_server()
                } else {
                    raw
                };
                self.dev_server_current = cur.clone();
                self.dev_server_input.replace_text(&cur);
            }
        }
        self.nav_dir = NavDir::Forward;
        self.cancel_nav_scrub();
        self.reset_nav_bar_scroll();
        self.stack.push(screen);
        let new_depth = self.stack.len();
        if let Ok(mut tr) = self.nav_bar_scroll_tracker.lock() {
            tr.sub_scroll_by_depth.insert(new_depth, 0.0);
        }
        self.restore_sub_bar_scroll_for(new_depth);
    }

    pub fn pop(&mut self) {
        if self.top() == Some(SubScreen::VtopWeb) {
            self.vtop_search_open = false;
            self.vtop_menu_open = false;
            self.destroy_vtop_webview();
        }
        if self.top() == Some(SubScreen::Wrapped) {
            let sem_key = self.full_semester_label();
            self.wrapped_slides_by_sem
                .insert(sem_key, self.wrapped_slide);
            self.wrapped_drag_y = 0.0;
        }
        let old_depth = self.stack.len();
        self.stack.pop();
        if let Ok(mut tr) = self.nav_bar_scroll_tracker.lock() {
            tr.sub_scroll_by_depth.remove(&old_depth);
        }
        self.nav_dir = NavDir::Back;
        self.cancel_nav_scrub();
        self.reset_nav_bar_scroll();
        let next_depth = self.stack.len();
        self.restore_sub_bar_scroll_for(next_depth);
    }

    pub fn has_open_sheet(&self) -> bool {
        self.active_dialog.is_some()
            || self.otp_prompt.is_some()
            || self.course_sheet_key.is_some()
            || self.class_sheet.is_some()
            || self.skip_sheet_open
            || self.activity_sheet_open
            || self.semester_sheet_target.is_some()
            || self.course_section_sheet_open
            || self.community_selected_id.is_some()
            || self.otp_autofill_sheet_open
            || self.vtop_search_open
            || self.sign_ins_sheet
            || self.avatar_sheet_open
    }

    pub fn can_go_back(&self) -> bool {
        if matches!(
            self.auth,
            AuthPhase::SignedOut | AuthPhase::PickingSemester | AuthPhase::Onboarding
        ) {
            return self.active_dialog.is_some() || self.otp_prompt.is_some();
        }
        let first_tab = self
            .nav_tab_ids()
            .into_iter()
            .next()
            .unwrap_or_else(|| "timetable".into());
        self.has_open_sheet() || !self.stack.is_empty() || self.active_tab_id != first_tab
    }

    /// Mirrors Compose `Shell.kt` back behaviour: dialog -> sheet -> pop screen -> first tab.
    pub fn go_back(&mut self) -> bool {
        let first_tab = self
            .nav_tab_ids()
            .into_iter()
            .next()
            .unwrap_or_else(|| "timetable".into());
        if self.active_dialog.is_some() {
            self.close_dialog();
            true
        } else if self.otp_prompt.is_some() && self.otp_view == OtpView::Sheet {
            if matches!(self.auth, AuthPhase::SignedIn { .. }) {
                self.otp_view = OtpView::Compact;
            } else {
                self.cancel_otp();
            }
            true
        } else if matches!(
            self.auth,
            AuthPhase::SignedOut | AuthPhase::PickingSemester | AuthPhase::Onboarding
        ) {
            false
        } else if self.vtop_menu_open {
            self.vtop_menu_open = false;
            true
        } else if self.has_open_sheet() {
            self.close_sheets();
            true
        } else if self.top() == Some(SubScreen::VtopWeb) {
            if rune::vtop_command("back", "", "").as_deref() == Some("handled") {
                true
            } else {
                self.pop();
                true
            }
        } else if !self.stack.is_empty() {
            self.pop();
            true
        } else if self.active_tab_id != first_tab {
            self.select_tab_id(&first_tab, None);
            self.tab_dir = NavDir::Back;
            true
        } else {
            false
        }
    }

    pub fn close_sheets(&mut self) {
        self.course_sheet_key = None;
        self.class_sheet = None;
        self.skip_sheet_open = false;
        self.activity_sheet_open = false;
        self.semester_sheet_target = None;
        self.course_section_sheet_open = false;
        self.community_selected_id = None;
        self.otp_autofill_sheet_open = false;
        self.vtop_search_open = false;
        self.sign_ins_sheet = false;
        self.avatar_sheet_open = false;
        self.sheet_drag_y = 0.0;
        self.sheet_live_offset.set([0.0, 0.0]);
        self.sheet_at_top_flag
            .store(true, std::sync::atomic::Ordering::Relaxed);
        self.sheet_overscroll_armed
            .store(false, std::sync::atomic::Ordering::Relaxed);
    }

    pub fn close_dialog(&mut self) {
        self.active_dialog = None;
    }

    pub fn show_toast(
        &mut self,
        title: impl Into<String>,
        subtitle: Option<String>,
        kind: ToastKind,
    ) {
        self.show_toast_with_action(title, subtitle, kind, None);
    }

    pub fn show_toast_with_action(
        &mut self,
        title: impl Into<String>,
        subtitle: Option<String>,
        kind: ToastKind,
        action: Option<(String, ToastAction)>,
    ) {
        let shown_at_ms = self.now_ms;
        self.toast_drag_x = 0.0;
        self.toast = Some(ToastMsg {
            title: title.into(),
            subtitle,
            kind,
            shown_at_ms,
            action,
        });
        let handle = self.handle.clone();
        if !cfg!(test) {
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(3800));
                if let Some(h) = handle.get() {
                    h.update(move |s, _| {
                        if s.toast
                            .as_ref()
                            .is_some_and(|t| t.shown_at_ms == shown_at_ms)
                        {
                            s.toast = None;
                            s.toast_drag_x = 0.0;
                        }
                    });
                }
            });
        }
    }

    pub fn run_toast_action(&mut self) {
        let action = self.toast.take().and_then(|t| t.action.map(|(_, a)| a));
        self.toast_drag_x = 0.0;
        match action {
            Some(ToastAction::UndoPinTabs(prev)) => {
                self.set_setting(SettingChange::NavTabs { ids: prev });
            }
            Some(ToastAction::RetryRefresh) => self.refresh_now(),
            Some(ToastAction::OpenOtp) => {
                self.otp_view = OtpView::Sheet;
            }
            None => {}
        }
    }

    pub fn copy_text(&mut self, value: &str, message: &str) {
        if let Some(h) = self.handle.get() {
            let val = value.to_string();
            h.update(move |_, tx| tx.copy(val));
        } else {
            let _ = crate::host::copy_to_clipboard(value);
        }
        self.show_toast(message, Some(value.to_string()), ToastKind::Neutral);
    }

    pub fn open_url(&mut self, url: &str) {
        let target = url.trim().to_string();
        if target.is_empty() {
            return;
        }
        if let Some(h) = self.handle.get() {
            let u = target.clone();
            h.update(move |s, tx| {
                if tx.open_url(&u).is_err() && !crate::host::open_external_url(&u) {
                    s.show_toast("Couldn't open link", Some(u), ToastKind::Warning);
                }
            });
            return;
        }
        if !crate::host::open_external_url(&target) {
            self.show_toast("Couldn't open link", Some(target), ToastKind::Warning);
        }
    }

    /// Background 1-second guarded live clock ticker for real accounts (keeps per-second
    /// Timetable FocusCard countdowns, OTP expiry bars, live class progress, Mess Now/Next,
    /// and UpdatedFooter fresh).
    pub fn start_live_clock(&self) {
        if cfg!(test) {
            return;
        }
        if self
            .clock_started
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return;
        }
        let handle = self.handle.clone();
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(std::time::Duration::from_secs(1));
                let Some(h) = handle.get() else {
                    continue;
                };
                let (d, m, ms) = real_india_clock();
                h.update(move |s, _| {
                    if !s.is_demo() {
                        let day_changed = s.today != d;
                        let min_changed = s.now_min != m || day_changed;
                        s.today = d;
                        s.now_min = m;
                        s.now_ms = ms;
                        if day_changed && s.selected_day == d - 1 {
                            s.selected_day = d;
                        }
                        if min_changed && let Some(core) = s.core.clone() {
                            s.mess = Some(core.mess_today("rune-tick-mess".into(), ms));
                            s.now_tab = core.now_tab("rune-tick-now-tab".into(), ms);
                        }
                    }
                });
            }
        });
    }

    /// True when the globally selected semester is not the newest/first semester.
    pub fn is_older_semester(&self) -> bool {
        let Some(sems) = &self.semesters else {
            return false;
        };
        let Some(first) = sems.items.first() else {
            return false;
        };
        sems.selected.as_deref().is_some_and(|sel| sel != first.id)
    }

    pub fn mark_changes_seen_now(&mut self) {
        self.changes_unseen = 0;
        if let Some(core) = &self.core {
            core.mark_changes_seen("rune-seen".into());
        }
    }

    pub fn mark_all_changes_read_now(&mut self) {
        self.changes_fresh.clear();
        self.mark_changes_seen_now();
    }

    pub fn clear_changes_now(&mut self) {
        self.changes.clear();
        self.changes_unseen = 0;
        self.changes_fresh.clear();
        if let Some(core) = &self.core {
            core.clear_changes("rune-clear-changes".into());
        }
        self.show_toast("Changes cleared", None, ToastKind::Neutral);
    }

    /// Refreshes the currently visible screen (and in demo shows a quick toast).
    pub fn refresh_current_page(&mut self) {
        if self.is_demo() {
            self.page_updated_ms.insert("timetable", self.now_ms);
            self.page_updated_ms.insert("attendance", self.now_ms);
            self.show_toast("Demo data is up to date", None, ToastKind::Neutral);
            return;
        }
        if !self.syncing {
            self.sync_real_pages();
        }
    }

    /// On-demand attendance detail fetch when opening a course sheet or tapping its refresh button.
    pub fn fetch_attendance_detail_now(&mut self, key: String) {
        let Some(core) = self.core.clone() else {
            return;
        };
        if let Some(cached) = core.cached_attendance_detail("rune-att-det".into(), key.clone()) {
            self.attendance_details.insert(key.clone(), cached);
            if self.is_demo() {
                return;
            }
        }
        if self.is_demo() {
            return;
        }
        if self.course_sheet_key.as_deref() == Some(key.as_str()) {
            // `CourseDetail.kt`'s watch fetches it while the sheet is open.
            self.reconcile_watches();
            return;
        }
        self.att_details_loading = true;
        self.att_details_error = None;
        let handle = self.handle.clone();
        let core_ref = core.clone();
        std::thread::spawn(move || {
            let res = futures_lite::future::block_on(
                core.fetch_attendance_detail("rune-att-det".into(), key.clone()),
            );
            if let Some(h) = handle.get() {
                h.update(move |s, _| {
                    s.att_details_loading = false;
                    match res {
                        Ok(detail) => {
                            s.attendance_details.insert(key, detail);
                            s.refresh_derived(&core_ref);
                        }
                        Err(e) => {
                            s.att_details_error = Some(format_core_error(&e));
                        }
                    }
                });
            }
        });
    }

    /// On-demand grade cutoff/details fetch when expanding a grade row.
    pub fn fetch_grade_details_now(&mut self, course_id: String) {
        let Some(core) = self.core.clone() else {
            return;
        };
        let sem = self
            .grades
            .as_ref()
            .map(|g| g.semester_id.clone())
            .unwrap_or_else(|| self.semester_for(SemesterTarget::Grades).0);
        if let Some(cached) =
            core.cached_grade_details("rune-gd".into(), sem.clone(), course_id.clone())
        {
            self.grade_details.insert(course_id.clone(), cached);
            if self.is_demo() {
                return;
            }
        }
        if self.is_demo() {
            return;
        }
        self.grade_details_loading = Some(course_id.clone());
        self.grade_details_error = None;
        let handle = self.handle.clone();
        std::thread::spawn(move || {
            let res = futures_lite::future::block_on(core.fetch_grade_details(
                "rune-gd".into(),
                sem,
                course_id.clone(),
            ));
            if let Some(h) = handle.get() {
                h.update(move |s, _| {
                    s.grade_details_loading = None;
                    match res {
                        Ok(d) => {
                            s.grade_details.insert(course_id, d);
                        }
                        Err(e) => {
                            s.grade_details_error = Some(format_core_error(&e));
                        }
                    }
                });
            }
        });
    }

    pub fn add_plan_row(&mut self) {
        self.plan_edited = true;
        let n = self.plan_rows.len() + 1;
        self.plan_rows.push(PlanRow {
            code: String::new(),
            name: format!("Course {n}"),
            credits: 4.0,
            grade: "A".into(),
        });
    }

    pub fn remove_plan_row(&mut self, idx: usize) {
        if idx < self.plan_rows.len() {
            self.plan_edited = true;
            self.plan_rows.remove(idx);
        }
    }

    pub fn reset_plan_rows(&mut self) {
        self.plan_edited = false;
        self.plan_base_cgpa = None;
        self.plan_base_credits = None;
        self.plan_target = None;
        if let Some(core) = self.core.clone() {
            self.plan_rows = core
                .planner_courses("rune-plan-reset".into())
                .into_iter()
                .map(|c| PlanRow {
                    code: c.code,
                    name: c.name,
                    credits: c.credits,
                    grade: "A".into(),
                })
                .collect();
        }
        self.show_toast("Planner reset", None, ToastKind::Neutral);
    }

    /// Downloads a course page file (syllabus, general material, lecture material) via `vmate-core`
    /// with VTOP session cookies, saves it into Docs, and opens it in-app.
    pub fn download_course_file(&mut self, tag: String, path: String) {
        if self.is_demo() {
            self.show_toast(
                "Demo mode",
                Some("Downloads aren't available in demo".into()),
                ToastKind::Neutral,
            );
            return;
        }
        let Some(core) = self.core.clone() else {
            return;
        };
        let docs_dir = self.data_dir.join("docs");
        let source = self
            .course_view
            .as_ref()
            .map(|cv| cv.course.code.clone())
            .unwrap_or_else(|| "Course Page".into());
        self.course_busy_file = Some(tag);
        let handle = self.handle.clone();
        std::thread::spawn(move || {
            let link_res =
                futures_lite::future::block_on(core.course_file_link("rune-file".into(), path));
            let saved = match link_res {
                Ok(link) => crate::host::download_authenticated_file(
                    &link.url,
                    &link.cookie,
                    &link.name,
                    &docs_dir,
                )
                .map(|(file, size)| (link.name, file, size)),
                Err(e) => Err(format_core_error(&e)),
            };
            if let Some(h) = handle.get() {
                h.update(move |s, _| {
                    s.course_busy_file = None;
                    match saved {
                        Ok((name, file, size)) => {
                            s.save_downloaded_doc(name, file, size, source);
                        }
                        Err(err) => {
                            s.show_toast("Couldn't download file", Some(err), ToastKind::Danger);
                        }
                    }
                });
            }
        });
    }

    pub fn download_course_plan(&mut self, class_id: String) {
        if self.is_demo() {
            self.show_toast(
                "Demo mode",
                Some("Downloads aren't available in demo".into()),
                ToastKind::Neutral,
            );
            return;
        }
        let Some(core) = self.core.clone() else {
            return;
        };
        let docs_dir = self.data_dir.join("docs");
        let source = self
            .course_view
            .as_ref()
            .map(|cv| cv.course.code.clone())
            .unwrap_or_else(|| "Course Plan".into());
        self.course_busy_file = Some("course-plan".into());
        let handle = self.handle.clone();
        std::thread::spawn(move || {
            let link_res = futures_lite::future::block_on(
                core.course_plan_link("rune-plan-dl".into(), class_id),
            );
            let saved = match link_res {
                Ok(link) => crate::host::download_authenticated_file(
                    &link.url,
                    &link.cookie,
                    &link.name,
                    &docs_dir,
                )
                .map(|(file, size)| (link.name, file, size)),
                Err(e) => Err(format_core_error(&e)),
            };
            if let Some(h) = handle.get() {
                h.update(move |s, _| {
                    s.course_busy_file = None;
                    match saved {
                        Ok((name, file, size)) => {
                            s.save_downloaded_doc(name, file, size, source);
                        }
                        Err(err) => {
                            s.show_toast(
                                "Couldn't download course plan",
                                Some(err),
                                ToastKind::Danger,
                            );
                        }
                    }
                });
            }
        });
    }

    fn save_downloaded_doc(&mut self, name: String, file: String, size: i64, source: String) {
        let id = format!("doc-{}", self.now_ms);
        let kind = vmate_domain::foundations::docs::doc_kind_of(file.clone());
        let doc = Doc {
            id: id.clone(),
            name: name.clone(),
            file,
            uri: None,
            kind,
            size,
            source,
            added_at: self.now_ms,
            last_opened_at: Some(self.now_ms),
            as_mess_menu: false,
            page: 0,
            zoom: 1.0,
        };
        if let Some(core) = &self.core {
            self.docs = core.doc_add("rune-doc-add".into(), doc);
        } else {
            self.docs.insert(0, doc);
        }
        self.open_doc_detail(id);
        self.show_toast("Saved to Docs", Some(name), ToastKind::Success);
    }

    /// Switches section inside an open `CourseView` (`SectionSheet.kt`).
    pub fn pick_course_section(&mut self, class_id: String) {
        self.course_section_sheet_open = false;
        let Some(course_id) = self.active_course_id.clone() else {
            return;
        };
        let Some(core) = self.core.clone() else {
            return;
        };
        let insights = self.settings.calculated_insights;
        if let Some(cached) = core.cached_course_view(
            "rune-cv-sec".into(),
            course_id.clone(),
            Some(class_id.clone()),
            insights,
        ) {
            self.course_view = Some(cached);
            return;
        }
        if self.is_demo() {
            self.course_view = futures_lite::future::block_on(core.fetch_course_view(
                "rune-cv-sec".into(),
                course_id,
                Some(class_id),
                insights,
            ))
            .ok();
            return;
        }
        self.page_loading.insert("course_view");
        self.page_error.remove("course_view");
        let handle = self.handle.clone();
        std::thread::spawn(move || {
            let res = futures_lite::future::block_on(core.fetch_course_view(
                "rune-cv-sec".into(),
                course_id,
                Some(class_id),
                insights,
            ));
            if let Some(h) = handle.get() {
                h.update(move |s, _| {
                    s.page_loading.remove("course_view");
                    match res {
                        Ok(cv) => {
                            s.course_view = Some(cv);
                            s.page_error.remove("course_view");
                        }
                        Err(e) => {
                            s.page_error.insert("course_view", format_core_error(&e));
                        }
                    }
                });
            }
        });
    }

    /// Submits General, Vacation, or Weekend outing via `vmate-core` (only shows success after VTOP confirms).
    pub fn submit_outing_now(&mut self, kind: OutingKind) {
        if self.is_demo() {
            self.show_toast(
                "Demo mode",
                Some("Outing requests aren't sent in demo".into()),
                ToastKind::Neutral,
            );
            return;
        }
        let Some(core) = self.core.clone() else {
            return;
        };
        self.outing_busy = true;
        self.outing_error = None;
        let place = self.outing_place.text.trim().to_string();
        let purpose = self.outing_purpose.text.trim().to_string();
        let contact = self.outing_contact.text.trim().to_string();
        let leave_day = self.outing_leave_day;
        let leave_min = self.outing_leave_min;
        let return_day = self.outing_return_day;
        let return_min = self.outing_return_min;
        let wk_places = self
            .weekend_outing
            .as_ref()
            .map(|w| w.places.clone())
            .unwrap_or_default();
        let wk_slots = self
            .weekend_outing
            .as_ref()
            .map(|w| w.slots.clone())
            .unwrap_or_default();
        let wk_place = wk_places
            .get(self.outing_weekend_place)
            .map(|c| c.value.clone())
            .unwrap_or_else(|| place.clone());
        let wk_slot = wk_slots
            .get(self.outing_weekend_slot)
            .map(|c| c.value.clone())
            .unwrap_or_default();
        let handle = self.handle.clone();
        std::thread::spawn(move || {
            let res = futures_lite::future::block_on(async {
                match kind {
                    OutingKind::General => {
                        core.apply_general_outing(
                            "rune-out-gen".into(),
                            GeneralOutingForm {
                                place,
                                purpose,
                                leaving: OutingMoment {
                                    day: leave_day,
                                    minute: leave_min,
                                },
                                returning: OutingMoment {
                                    day: return_day,
                                    minute: return_min,
                                },
                            },
                        )
                        .await
                    }
                    OutingKind::Vacation => {
                        core.apply_vacation_outing(
                            "rune-out-vac".into(),
                            GeneralOutingForm {
                                place,
                                purpose,
                                leaving: OutingMoment {
                                    day: leave_day,
                                    minute: leave_min,
                                },
                                returning: OutingMoment {
                                    day: return_day,
                                    minute: return_min,
                                },
                            },
                        )
                        .await
                    }
                    OutingKind::Weekend => {
                        core.apply_weekend_outing(
                            "rune-out-wk".into(),
                            WeekendOutingForm {
                                place: wk_place,
                                purpose,
                                day: leave_day,
                                slot: wk_slot,
                                contact,
                            },
                        )
                        .await
                    }
                }
            });
            // Refresh outing list from VTOP after write
            let fresh_gen =
                futures_lite::future::block_on(core.fetch_general_outing("rune-out-r".into())).ok();
            let fresh_vac =
                futures_lite::future::block_on(core.fetch_vacation_outing("rune-out-r".into()))
                    .ok();
            let fresh_wk =
                futures_lite::future::block_on(core.fetch_weekend_outing("rune-out-r".into())).ok();
            if let Some(h) = handle.get() {
                h.update(move |s, _| {
                    s.outing_busy = false;
                    if let Some(g) = fresh_gen {
                        s.general_outing = Some(g);
                    }
                    if let Some(v) = fresh_vac {
                        s.vacation_outing = Some(v);
                    }
                    if let Some(w) = fresh_wk {
                        s.weekend_outing = Some(w);
                    }
                    match res {
                        Ok(r) if r.done => {
                            s.outing_form = false;
                            if kind == OutingKind::Weekend
                                && !s.outing_contact.text.trim().is_empty()
                            {
                                let c = s.outing_contact.text.trim().to_string();
                                s.set_setting(SettingChange::OutingContact { value: Some(c) });
                            }
                            s.show_toast("Request sent", Some(r.message), ToastKind::Success);
                        }
                        Ok(r) => {
                            s.outing_error = Some(r.message);
                        }
                        Err(e) => {
                            s.outing_error = Some(format_core_error(&e));
                        }
                    }
                });
            }
        });
    }

    pub fn cancel_outing_now(&mut self, kind: OutingKind, cancel_id: String) {
        if self.is_demo() {
            self.show_toast(
                "Demo mode",
                Some("Cancel isn't available in demo".into()),
                ToastKind::Neutral,
            );
            return;
        }
        let Some(core) = self.core.clone() else {
            return;
        };
        self.outing_busy = true;
        self.outing_cancelling.insert(cancel_id.clone());
        let handle = self.handle.clone();
        let cid_done = cancel_id.clone();
        std::thread::spawn(move || {
            let res = futures_lite::future::block_on(core.cancel_outing(
                "rune-out-cancel".into(),
                kind,
                cancel_id,
            ));
            let fresh_gen =
                futures_lite::future::block_on(core.fetch_general_outing("rune-out-r".into())).ok();
            let fresh_vac =
                futures_lite::future::block_on(core.fetch_vacation_outing("rune-out-r".into()))
                    .ok();
            let fresh_wk =
                futures_lite::future::block_on(core.fetch_weekend_outing("rune-out-r".into())).ok();
            if let Some(h) = handle.get() {
                h.update(move |s, _| {
                    s.outing_busy = false;
                    s.outing_cancelling.remove(&cid_done);
                    if let Some(g) = fresh_gen {
                        s.general_outing = Some(g);
                    }
                    if let Some(v) = fresh_vac {
                        s.vacation_outing = Some(v);
                    }
                    if let Some(w) = fresh_wk {
                        s.weekend_outing = Some(w);
                    }
                    match res {
                        Ok(r) if r.done => {
                            s.show_toast("Request cancelled", Some(r.message), ToastKind::Success)
                        }
                        Ok(r) => {
                            s.show_toast("Couldn't cancel", Some(r.message), ToastKind::Warning)
                        }
                        Err(e) => s.show_toast(
                            "Couldn't cancel",
                            Some(format_core_error(&e)),
                            ToastKind::Danger,
                        ),
                    }
                });
            }
        });
    }

    pub fn download_outing_pass(&mut self, kind: OutingKind, pass_id: String) {
        if self.is_demo() {
            self.outing_pass_id = Some(pass_id);
            self.push(SubScreen::OutingPass);
            return;
        }
        let Some(core) = self.core.clone() else {
            return;
        };
        self.outing_pass_busy = Some(pass_id.clone());
        let docs_dir = self.data_dir.join("docs");
        let handle = self.handle.clone();
        let pid = pass_id.clone();
        std::thread::spawn(move || {
            let link_res = futures_lite::future::block_on(core.outing_pass_link(
                "rune-out-pass".into(),
                kind,
                pass_id,
            ));
            let saved = match link_res {
                Ok(link) => crate::host::download_authenticated_file(
                    &link.url,
                    &link.cookie,
                    &link.name,
                    &docs_dir,
                )
                .map(|(file, size)| (link.name, file, size)),
                Err(e) => Err(format_core_error(&e)),
            };
            if let Some(h) = handle.get() {
                h.update(move |s, _| {
                    s.outing_pass_busy = None;
                    match saved {
                        Ok((name, file, size)) => {
                            s.outing_pass_id = Some(pid);
                            s.save_downloaded_doc(name, file, size, "Outing pass".into());
                        }
                        Err(err) => {
                            s.show_toast("Couldn't download pass", Some(err), ToastKind::Danger);
                        }
                    }
                });
            }
        });
    }

    pub fn fetch_community_now(&mut self) {
        let Some(core) = self.core.clone() else {
            return;
        };
        if let Some(cached) = core.cached_community() {
            self.preload_cached_community_icons(&core, &cached);
            self.community = Some(cached);
        }
        self.community_loading = true;
        self.page_loading.insert("community");
        self.page_error.remove("community");
        let handle = self.handle.clone();
        std::thread::spawn(move || {
            let page_res = futures_lite::future::block_on(core.fetch_community("rune-comm".into()));
            let upvotes =
                futures_lite::future::block_on(core.fetch_community_upvotes("rune-comm-up".into()))
                    .ok();
            let mut icon_bytes: Vec<(String, Vec<u8>)> = Vec::new();
            if let Ok(ref page) = page_res {
                let mut seen = HashSet::new();
                for p in page.more.iter().chain(page.top.iter()).chain(
                    page.sections
                        .iter()
                        .flat_map(|sec| sec.rows.iter())
                        .flat_map(|r| r.projects.iter()),
                ) {
                    if let Some(ref ic) = p.icon
                        && !ic.is_empty()
                        && seen.insert(ic.clone())
                    {
                        if let Some(p_str) = core.cached_community_icon(ic.clone()) {
                            if let Ok(bytes) = std::fs::read(&p_str)
                                && Self::is_valid_image_bytes(&bytes)
                            {
                                icon_bytes.push((ic.clone(), bytes));
                                continue;
                            }
                            let _ = std::fs::remove_file(&p_str);
                        }
                        if let Ok(p_str) = futures_lite::future::block_on(
                            core.fetch_community_icon("rune-comm-ic".into(), ic.clone()),
                        ) && let Ok(bytes) = std::fs::read(&p_str)
                            && Self::is_valid_image_bytes(&bytes)
                        {
                            icon_bytes.push((ic.clone(), bytes));
                        }
                    }
                }
            }
            if let Some(h) = handle.get() {
                h.update(move |s, _| {
                    s.community_loading = false;
                    s.page_loading.remove("community");
                    s.pull_refreshing = false;
                    for (ic, bytes) in icon_bytes {
                        let img = s.image_cache.load(bytes);
                        s.community_icons.insert(ic, img);
                    }
                    match page_res {
                        Ok(p) => {
                            s.community = Some(p);
                            s.page_error.remove("community");
                            s.page_updated_ms.insert("community", s.now_ms);
                        }
                        Err(e) => {
                            s.page_error.insert("community", format!("{e:?}"));
                        }
                    }
                    if let Some(u) = upvotes {
                        s.community_upvotes = u.into_iter().collect();
                    }
                });
            }
        });
    }

    fn is_valid_image_bytes(b: &[u8]) -> bool {
        // A truncated PNG passes the magic check but never decodes, unlike JPEG/WebP which show
        // what they have, so PNGs are decoded once here to let a broken cached file be refetched.
        (b.starts_with(b"\x89PNG\r\n\x1a\n") && rune::image::png_rgba8(b).is_ok())
            || b.starts_with(b"\xFF\xD8\xFF")
            || (b.len() >= 12 && &b[0..4] == b"RIFF" && &b[8..12] == b"WEBP")
            || b.starts_with(b"GIF8")
    }

    pub fn open_community_draft(&mut self, code: String) {
        let trimmed = code.trim().to_string();
        if trimmed.is_empty() {
            self.push(SubScreen::Community);
            return;
        }
        let Some(core) = self.core.clone() else {
            self.push(SubScreen::Community);
            return;
        };
        self.community_loading = true;
        self.page_loading.insert("community");
        self.page_error.remove("community");
        self.push(SubScreen::Community);
        let handle = self.handle.clone();
        std::thread::spawn(move || {
            let res = futures_lite::future::block_on(
                core.fetch_community_draft("rune-comm-draft".into(), trimmed),
            );
            if let Some(h) = handle.get() {
                h.update(move |s, _| {
                    s.community_loading = false;
                    s.page_loading.remove("community");
                    s.pull_refreshing = false;
                    match res {
                        Ok(Some(page)) => {
                            if let Some(c) = s.core.clone() {
                                s.preload_cached_community_icons(&c, &page);
                            }
                            s.community = Some(page);
                            s.page_updated_ms.insert("community", s.now_ms);
                            s.show_toast("Draft preview loaded", None, ToastKind::Success);
                        }
                        Ok(None) => {
                            s.show_toast(
                                "Draft code not found",
                                Some("Code may be invalid or expired".into()),
                                ToastKind::Warning,
                            );
                        }
                        Err(e) => {
                            s.show_toast(
                                "Couldn't load draft",
                                Some(format!("{e:?}")),
                                ToastKind::Danger,
                            );
                        }
                    }
                });
            }
        });
    }

    fn preload_cached_community_icons(&mut self, core: &Core, page: &CommunityPage) {
        let mut missing: Vec<String> = Vec::new();
        for p in page.more.iter().chain(page.top.iter()).chain(
            page.sections
                .iter()
                .flat_map(|sec| sec.rows.iter())
                .flat_map(|r| r.projects.iter()),
        ) {
            if let Some(ref ic) = p.icon
                && !ic.is_empty()
                && !self.community_icons.contains_key(ic)
            {
                if let Some(path) = core.cached_community_icon(ic.clone()) {
                    if let Ok(bytes) = std::fs::read(&path)
                        && Self::is_valid_image_bytes(&bytes)
                    {
                        let img = self.image_cache.load(bytes);
                        self.community_icons.insert(ic.clone(), img);
                    } else {
                        let _ = std::fs::remove_file(&path);
                        if !missing.contains(ic) {
                            missing.push(ic.clone());
                        }
                    }
                } else if !missing.contains(ic) {
                    missing.push(ic.clone());
                }
            }
        }
        if !missing.is_empty()
            && !self.is_demo()
            && let Some(core_arc) = self.core.clone()
        {
            let handle = self.handle.clone();
            std::thread::spawn(move || {
                let mut fetched: Vec<(String, Vec<u8>)> = Vec::new();
                for ic in missing {
                    if let Ok(path) = futures_lite::future::block_on(
                        core_arc.fetch_community_icon("rune-comm-ic".into(), ic.clone()),
                    ) && let Ok(bytes) = std::fs::read(&path)
                        && Self::is_valid_image_bytes(&bytes)
                    {
                        fetched.push((ic, bytes));
                    }
                }
                if !fetched.is_empty()
                    && let Some(h) = handle.get()
                {
                    h.update(move |s, _| {
                        for (ic, bytes) in fetched {
                            let img = s.image_cache.load(bytes);
                            s.community_icons.insert(ic, img);
                        }
                    });
                }
            });
        }
    }

    pub fn open_mail_app(&mut self) {
        if rune::vtop_command("open_mail", "", "").as_deref() == Some("ok") {
            return;
        }
        self.open_url("https://mail.google.com/");
    }

    pub fn dismiss_notice_now(&mut self, id: String, revision: u32) {
        self.dismissed_notice_ids.insert(id.clone());
        if let Some(core) = &self.core {
            core.dismiss_notice("rune-dismiss-notice".into(), id, revision);
        }
    }

    /// Opens a community link only after the student agreed to its host (`core.open_community`).
    pub fn open_community_link(&mut self, id: String, name: String, url: String) {
        let allowed = self.core.as_ref().is_some_and(|c| {
            c.open_community("rune-comm-open".into(), id.clone(), url.clone(), false)
        });
        if allowed {
            self.open_url(&url);
        } else {
            self.active_dialog = Some(ActiveDialog::ConfirmCommunityOpen { id, name, url });
        }
    }

    pub fn confirm_community_open(&mut self, id: String, url: String) {
        if let Some(core) = &self.core {
            core.open_community("rune-comm-open".into(), id, url.clone(), true);
        }
        self.open_url(&url);
    }

    pub fn toggle_community_upvote_now(&mut self, id: String) {
        if self.community_upvote_busy.contains(&id) {
            return;
        }
        let was_upvoted = self.community_upvotes.contains(&id);
        let delta: i32 = if was_upvoted { -1 } else { 1 };
        if was_upvoted {
            self.community_upvotes.remove(&id);
        } else {
            self.community_upvotes.insert(id.clone());
        }
        if let Some(comm) = &mut self.community {
            adjust_community_upvotes(comm, &id, delta);
        }
        let Some(core) = self.core.clone() else {
            return;
        };
        if self.is_demo() {
            return;
        }
        self.community_upvote_busy.insert(id.clone());
        let handle = self.handle.clone();
        std::thread::spawn(move || {
            let res = futures_lite::future::block_on(
                core.toggle_community_upvote("rune-upvote".into(), id.clone()),
            );
            let fresh =
                futures_lite::future::block_on(core.fetch_community_upvotes("rune-upvotes".into()))
                    .ok();
            if let Some(h) = handle.get() {
                h.update(move |s, _| {
                    s.community_upvote_busy.remove(&id);
                    match res {
                        Ok(_) => {
                            if let Some(u) = fresh {
                                s.community_upvotes = u.into_iter().collect();
                            }
                        }
                        Err(e) => {
                            // Roll back optimistic toggle on server refusal / network error.
                            if let Some(comm) = &mut s.community {
                                adjust_community_upvotes(comm, &id, -delta);
                            }
                            if was_upvoted {
                                s.community_upvotes.insert(id);
                            } else {
                                s.community_upvotes.remove(&id);
                            }
                            s.show_toast(
                                "Couldn't update upvote",
                                Some(format_core_error(&e)),
                                ToastKind::Danger,
                            );
                        }
                    }
                });
            }
        });
    }

    pub fn delete_doc_now(&mut self, doc_id: String) {
        if let Some(core) = &self.core {
            let _ = core.doc_remove("rune-doc-rm".into(), doc_id.clone());
            self.docs = core.docs("rune-docs".into());
            self.mess = Some(core.mess_today("rune-mess".into(), self.now_ms));
        } else {
            self.docs.retain(|d| d.id != doc_id);
        }
        self.docs_selected.remove(&doc_id);
        if self.docs_open_id.as_deref() == Some(doc_id.as_str()) {
            self.docs_open_id = None;
        }
        self.show_toast("Document removed", None, ToastKind::Neutral);
    }

    pub fn rename_doc_now(&mut self, doc_id: String, new_name: String) {
        let trimmed = new_name.trim().to_string();
        if trimmed.is_empty() {
            return;
        }
        if let Some(core) = &self.core {
            self.docs = core.doc_rename("rune-doc-ren".into(), doc_id, trimmed.clone());
            self.show_toast("Renamed", Some(trimmed), ToastKind::Success);
        }
    }

    pub fn toggle_doc_mess_menu_now(&mut self, doc_id: String, on: bool) {
        if let Some(core) = &self.core {
            if on {
                let tables = self.docs.iter().find(|d| d.id == doc_id).and_then(|d| {
                    let p = self.data_dir.join("docs").join(&d.file);
                    let bytes = std::fs::read(&p).ok()?;
                    crate::xlsx::read_spreadsheet_bytes(&bytes, &d.name).ok()
                });
                self.docs = core.mess_menu_use("rune-mess-save".into(), doc_id, tables, None);
            } else {
                self.docs = core.doc_set_mess_menu("rune-doc-mess".into(), doc_id, false);
            }
            self.mess = Some(core.mess_today("rune-mess".into(), self.now_ms));
            self.now_tab = core.now_tab("rune-nowtab".into(), self.now_ms);
            self.show_toast(
                if on {
                    "Using as mess menu"
                } else {
                    "Mess menu cleared"
                },
                None,
                ToastKind::Success,
            );
        }
    }

    pub fn set_docs_sort_now(&mut self, idx: usize) {
        self.docs_sort = idx.min(5);
        let sort = match self.docs_sort {
            0 => DocSort::RecentlyOpened,
            1 => DocSort::RecentlyAdded,
            2 => DocSort::NameAscending,
            3 => DocSort::NameDescending,
            4 => DocSort::Largest,
            _ => DocSort::Type,
        };
        if let Some(core) = &self.core {
            core.docs_sort_set("rune-doc-sort".into(), sort);
            self.docs = core.docs_query("rune-doc-q".into(), sort, String::new(), None);
        }
    }

    pub fn save_mess_timings(&mut self) {
        let windows: Vec<MealWindow> = self
            .mess_timings
            .iter()
            .map(|&(start, end)| MealWindow { start, end })
            .collect();
        self.set_setting(SettingChange::MessTimings {
            windows: Some(windows),
        });
        if let Some(core) = &self.core {
            self.mess = Some(core.mess_today("rune-mess".into(), self.now_ms));
        }
    }

    pub fn reset_mess_timings(&mut self) {
        let w = Settings::default().mess_windows();
        self.mess_timings = [
            (w[0].start, w[0].end),
            (w[1].start, w[1].end),
            (w[2].start, w[2].end),
            (w[3].start, w[3].end),
        ];
        self.set_setting(SettingChange::MessTimings { windows: None });
        if let Some(core) = &self.core {
            self.mess = Some(core.mess_today("rune-mess".into(), self.now_ms));
        }
        self.show_toast("Reset to VIT-AP timings", None, ToastKind::Neutral);
    }

    pub fn mark_wrapped_seen(&mut self, sem_id: String) {
        if self.wrapped_seen_sems.insert(sem_id) {
            let mut ids: Vec<String> = self.wrapped_seen_sems.iter().cloned().collect();
            ids.sort();
            self.set_setting(SettingChange::WrappedSeen { ids });
        }
    }

    pub fn fetch_wrapped_previous_now(&mut self) {
        let Some(core) = self.core.clone() else {
            return;
        };
        self.wrapped_loading = true;
        self.wrapped_error = None;
        let handle = self.handle.clone();
        std::thread::spawn(move || {
            let res = futures_lite::future::block_on(
                core.fetch_wrapped_previous("rune-wrap-prev".into()),
            );
            let fresh = core.cached_wrapped("rune-wrap-reload".into());
            if let Some(h) = handle.get() {
                h.update(move |s, _| {
                    s.wrapped_loading = false;
                    if let Some(w) = fresh {
                        s.wrapped = Some(w);
                    }
                    if let Err(e) = res {
                        s.wrapped_error = Some(format_core_error(&e));
                    }
                });
            }
        });
    }

    /// Executes a `SettingRow::Link` route target from `SettingsList.kt`.
    pub fn open_setting_link(&mut self, to: &str) {
        match to {
            "account" => self.push(SubScreen::Account),
            "connected_apps" | "connected-apps" => self.push(SubScreen::ConnectedApps),
            "connection" => self.push(SubScreen::Connection),
            "feedback" => self.push(SubScreen::Feedback),
            "vitian_backup" | "vitian-backup" => self.push(SubScreen::VitianBackup),
            "tabs" => self.push(SubScreen::Tabs),
            "theme_studio" | "theme-studio" => self.push(SubScreen::ThemeStudio),
            "updates" | "about" => self.push(SubScreen::Updates),
            "developer" => self.push(SubScreen::Settings(SettingsPage::Developer)),
            "inspector" => self.push(SubScreen::Inspector),
            "sync_history" | "sync-history" => self.push(SubScreen::SyncHistory),
            "activity.history" | "activity" => self.push(SubScreen::Activity),
            "server" => self.push(SubScreen::Server),
            "vtop" => self.push(SubScreen::VtopWeb),
            "community" => self.push(SubScreen::Community),
            _ => self.push(SubScreen::Settings(SettingsPage::Main)),
        }
    }

    /// Executes a `SettingRow::Action` from `SettingsList.kt` / `DeveloperScreen.kt`.
    pub fn run_setting_action(&mut self, action: SettingAction) {
        match action {
            SettingAction::SyncNow => {
                self.refresh_current_page();
            }
            SettingAction::ResetTimes => {
                for key in [
                    TunableKey::PageMaxAge,
                    TunableKey::JustFetched,
                    TunableKey::CalendarMaxAge,
                    TunableKey::SweepMaxAge,
                    TunableKey::SweepCooldown,
                    TunableKey::SweepQuick,
                    TunableKey::SlowPage,
                    TunableKey::FetchLanes,
                    TunableKey::SlowFetch,
                    TunableKey::QueueDrop,
                    TunableKey::VtopTimeout,
                    TunableKey::SessionReuse,
                    TunableKey::OtpPoll,
                    TunableKey::SessionAnswer,
                    TunableKey::CookieAsk,
                    TunableKey::SyncBiometricDays,
                    TunableKey::CampusFetchGap,
                    TunableKey::CampusFetchAtOnce,
                    TunableKey::WrappedRefetch,
                    TunableKey::ProofTimeout,
                    TunableKey::ProofOnCellular,
                    TunableKey::QueueUserWeight,
                    TunableKey::QueueShownWeight,
                    TunableKey::QueueScreenWeight,
                    TunableKey::QueueSyncWeight,
                    TunableKey::QueueSweepWeight,
                    TunableKey::QueueHistoryWeight,
                    TunableKey::QueueWaiterWeight,
                    TunableKey::QueueAgeWeight,
                    TunableKey::FetchLanesMin,
                    TunableKey::FetchLanesMax,
                ] {
                    self.set_setting(SettingChange::Tunable { key, value: None });
                }
                self.show_toast("Refresh times reset to defaults", None, ToastKind::Success);
            }
            SettingAction::SimulateChanges => {
                if self.is_demo() {
                    self.changes = sample_changes(self.now_ms);
                    self.changes_unseen = self.changes.len() as u32;
                    self.changes_fresh =
                        self.changes.iter().take(2).map(|c| c.id.clone()).collect();
                    self.show_toast("Simulated changes loaded", None, ToastKind::Success);
                } else if let Some(core) = self.core.clone() {
                    match core.dev_simulate_changes("rune-dev-sim".into()) {
                        Ok(n) => {
                            self.refresh_derived(&core);
                            self.show_toast(
                                "Simulated changes",
                                Some(format!(
                                    "Rolled back {n} cached page(s) — sync now to see diffs"
                                )),
                                ToastKind::Success,
                            );
                        }
                        Err(e) => self.show_toast(
                            "Couldn't simulate changes",
                            Some(format_core_error(&e)),
                            ToastKind::Danger,
                        ),
                    }
                }
            }
            SettingAction::ClearSession => {
                if let Some(core) = self.core.clone() {
                    let handle = self.handle.clone();
                    std::thread::spawn(move || {
                        let res = futures_lite::future::block_on(
                            core.dev_clear_session("rune-dev-clear-sess".into()),
                        );
                        if let Some(h) = handle.get() {
                            h.update(move |s, _| match res {
                                Ok(()) => s.show_toast(
                                    "Session cleared",
                                    Some("Next refresh will sign in fresh".into()),
                                    ToastKind::Neutral,
                                ),
                                Err(e) => s.show_toast(
                                    "Couldn't clear session",
                                    Some(format_core_error(&e)),
                                    ToastKind::Danger,
                                ),
                            });
                        }
                    });
                }
            }
            SettingAction::ClearSemester => {
                if let Some(core) = self.core.clone() {
                    match core.dev_clear_cache("rune-dev-clear-sem".into(), CacheScope::Semester) {
                        Ok(()) => {
                            self.load_cached();
                            self.show_toast(
                                "Semester cache cleared",
                                Some("Pull to refresh to fetch fresh data".into()),
                                ToastKind::Neutral,
                            );
                        }
                        Err(e) => self.show_toast(
                            "Couldn't clear cache",
                            Some(format_core_error(&e)),
                            ToastKind::Danger,
                        ),
                    }
                }
            }
            SettingAction::ClearAll => {
                if let Some(core) = self.core.clone() {
                    match core.dev_clear_cache("rune-dev-clear-all".into(), CacheScope::All) {
                        Ok(()) => {
                            self.load_cached();
                            self.show_toast(
                                "All cached pages cleared",
                                Some("Pull to refresh to fetch fresh data".into()),
                                ToastKind::Neutral,
                            );
                        }
                        Err(e) => self.show_toast(
                            "Couldn't clear cache",
                            Some(format_core_error(&e)),
                            ToastKind::Danger,
                        ),
                    }
                }
            }
            SettingAction::ClearAttendance => {
                if let Some(core) = self.core.clone() {
                    match core.dev_clear_attendance("rune-dev-clear-att".into()) {
                        Ok(_) => {
                            self.attendance = None;
                            self.attendance_details.clear();
                            self.outlook.clear();
                            self.load_cached();
                            self.show_toast(
                                "Attendance cache cleared",
                                Some("Pull to refresh to fetch again".into()),
                                ToastKind::Neutral,
                            );
                        }
                        Err(e) => self.show_toast(
                            "Couldn't clear attendance",
                            Some(format_core_error(&e)),
                            ToastKind::Danger,
                        ),
                    }
                }
            }
            SettingAction::ResetSemester => {
                self.page_sem_exams = None;
                self.page_sem_marks = None;
                self.page_sem_grades = None;
                self.page_sem_calendar = None;
                if let Some(core) = self.core.clone() {
                    let _ = core.dev_reset_semester("rune-dev-reset-sem".into());
                    self.load_cached();
                }
                self.show_toast("Semester reset to default", None, ToastKind::Neutral);
            }
            SettingAction::DropHistory => {
                if let Some(core) = self.core.clone() {
                    match core.dev_drop_latest_history("rune-dev-drop-hist".into()) {
                        Ok(n) => {
                            self.refresh_derived(&core);
                            self.show_toast(
                                "Latest snapshot dropped",
                                Some(format!("Removed {n} file(s)")),
                                ToastKind::Neutral,
                            );
                        }
                        Err(e) => self.show_toast(
                            "Couldn't drop history",
                            Some(format_core_error(&e)),
                            ToastKind::Danger,
                        ),
                    }
                }
            }
            SettingAction::CopyCookies => {
                if let Some(core) = self.core.clone() {
                    let handle = self.handle.clone();
                    std::thread::spawn(move || {
                        let res = futures_lite::future::block_on(
                            core.dev_cookie_editor_json("rune-dev-cookies".into()),
                        );
                        if let Some(h) = handle.get() {
                            h.update(move |s, _| match res {
                                Ok(Some(json)) => {
                                    s.copy_text(&json, "Cookies copied");
                                }
                                Ok(None) => s.show_toast(
                                    "No VTOP cookies",
                                    Some("Sign in or refresh first".into()),
                                    ToastKind::Neutral,
                                ),
                                Err(e) => s.show_toast(
                                    "Couldn't read cookies",
                                    Some(format_core_error(&e)),
                                    ToastKind::Danger,
                                ),
                            });
                        }
                    });
                }
            }
            SettingAction::StateDump => {
                let dump = serde_json::json!({
                    "version": "26.12.26-rune",
                    "auth": format!("{:?}", self.auth),
                    "active_tab": self.active_tab_id,
                    "stack": format!("{:?}", self.stack),
                    "semester": self.full_semester_label(),
                    "today": self.today,
                    "courses": self.attendance.as_ref().map(|a| a.courses.len()).unwrap_or(0),
                    "docs": self.docs.len(),
                    "changes": self.changes.len(),
                    "unseen_changes": self.changes_unseen,
                });
                let path = self.data_dir.join("state.json");
                let text = serde_json::to_string_pretty(&dump).unwrap_or_default();
                let _ = std::fs::write(&path, &text);
                self.copy_text(&text, "State dump saved & copied");
            }
            SettingAction::SetAccount => {
                self.dev_cred_user
                    .replace_text(self.username.as_deref().unwrap_or(""));
                self.dev_cred_pass.replace_text("");
                self.active_dialog = Some(ActiveDialog::DevSetAccount);
            }
            SettingAction::PreviewCommunity => {
                self.dev_draft_code.replace_text("");
                self.active_dialog = Some(ActiveDialog::DevCommunityDraft);
            }
            SettingAction::TestNotification => {
                self.show_toast(
                    "Test notification",
                    Some("Attendance updated · 2 new changes".into()),
                    ToastKind::Success,
                );
            }
            SettingAction::PreviewLiveUpdates => {
                let detail = self
                    .days
                    .iter()
                    .find(|d| d.day == self.today)
                    .and_then(|d| d.classes.first())
                    .map(|c| format!("Next: {} in {}", c.slot.name, c.slot.room))
                    .unwrap_or_else(|| "Live update preview active".into());
                self.show_toast("Live update preview", Some(detail), ToastKind::Neutral);
            }
            SettingAction::PreviewUpdate => {
                self.push(SubScreen::Updates);
            }
        }
    }

    // -----------------------------------------------------------------------------------------
    // Account, Connection, Connected Apps, Feedback, VITian Backup & Developer Server hooks

    pub fn load_route_status(&mut self) {
        if let Some(core) = &self.core {
            self.route_status = Some(core.route_status("rune-route".into()));
        }
    }

    pub fn set_route_now(&mut self, route: Route) {
        let Some(core) = &self.core else {
            return;
        };
        match core.set_route("rune-set-route".into(), route) {
            Ok(()) => {
                self.route_status = Some(core.route_status("rune-route".into()));
                self.show_toast("Connection route updated", None, ToastKind::Success);
            }
            Err(e) => {
                self.show_toast(
                    "Couldn't update route",
                    Some(format_core_error(&e)),
                    ToastKind::Danger,
                );
            }
        }
    }

    pub fn load_account_info(&mut self) {
        let Some(core) = self.core.clone() else {
            return;
        };
        self.cookie_consents = core.cookie_consent_remembered("rune-consents".into());
        if self.is_demo() {
            self.account_loading = false;
            self.account_error = None;
            return;
        }
        self.account_loading = true;
        self.account_error = None;
        let handle = self.handle.clone();
        std::thread::spawn(move || {
            let acc = futures_lite::future::block_on(core.server_account("rune-srv-acc".into()));
            let sign_ins =
                futures_lite::future::block_on(core.server_sign_ins("rune-srv-si".into()));
            let dev = futures_lite::future::block_on(core.server_device("rune-srv-dev".into()));
            if let Some(h) = handle.get() {
                h.update(move |s, _| {
                    s.account_loading = false;
                    match acc {
                        Ok(a) => s.server_account = Some(a),
                        Err(e) => s.account_error = Some(format_core_error(&e)),
                    }
                    if let Ok(list) = sign_ins {
                        s.server_sign_ins = list;
                    }
                    if let Ok(d) = dev {
                        s.server_device = Some(d);
                    }
                });
            }
        });
    }

    pub fn clear_server_sign_ins_now(&mut self) {
        let Some(core) = self.core.clone() else {
            return;
        };
        self.account_busy = true;
        let handle = self.handle.clone();
        std::thread::spawn(move || {
            let res =
                futures_lite::future::block_on(core.clear_server_sign_ins("rune-clr-si".into()));
            if let Some(h) = handle.get() {
                h.update(move |s, _| {
                    s.account_busy = false;
                    match res {
                        Ok(_) => {
                            s.server_sign_ins.clear();
                            s.show_toast("Sign-in history cleared", None, ToastKind::Success);
                        }
                        Err(e) => s.show_toast(
                            "Couldn't clear history",
                            Some(format_core_error(&e)),
                            ToastKind::Danger,
                        ),
                    }
                });
            }
        });
    }

    pub fn clear_server_session_now(&mut self) {
        let Some(core) = self.core.clone() else {
            return;
        };
        self.account_busy = true;
        let handle = self.handle.clone();
        std::thread::spawn(move || {
            let res =
                futures_lite::future::block_on(core.clear_server_session("rune-clr-ss".into()));
            if let Some(h) = handle.get() {
                h.update(move |s, _| {
                    s.account_busy = false;
                    match res {
                        Ok(()) => {
                            s.show_toast("Server session cleared", None, ToastKind::Success);
                            s.load_account_info();
                        }
                        Err(e) => s.show_toast(
                            "Couldn't clear session",
                            Some(format_core_error(&e)),
                            ToastKind::Danger,
                        ),
                    }
                });
            }
        });
    }

    pub fn delete_server_account_now(&mut self) {
        let Some(core) = self.core.clone() else {
            return;
        };
        self.account_busy = true;
        let handle = self.handle.clone();
        std::thread::spawn(move || {
            let res =
                futures_lite::future::block_on(core.delete_server_account("rune-del-acc".into()));
            if let Some(h) = handle.get() {
                h.update(move |s, _| {
                    s.account_busy = false;
                    match res {
                        Ok(()) => {
                            s.server_account = None;
                            s.server_sign_ins.clear();
                            s.show_toast("Server data deleted", None, ToastKind::Success);
                            s.load_account_info();
                        }
                        Err(e) => s.show_toast(
                            "Couldn't delete server data",
                            Some(format_core_error(&e)),
                            ToastKind::Danger,
                        ),
                    }
                });
            }
        });
    }

    pub fn delete_server_device_now(&mut self) {
        let Some(core) = self.core.clone() else {
            return;
        };
        self.account_busy = true;
        let handle = self.handle.clone();
        std::thread::spawn(move || {
            let res =
                futures_lite::future::block_on(core.delete_server_device("rune-del-dev".into()));
            if let Some(h) = handle.get() {
                h.update(move |s, _| {
                    s.account_busy = false;
                    match res {
                        Ok(_) => {
                            s.server_device = None;
                            s.show_toast("Device unregistered", None, ToastKind::Success);
                            s.load_account_info();
                        }
                        Err(e) => s.show_toast(
                            "Couldn't remove device",
                            Some(format_core_error(&e)),
                            ToastKind::Danger,
                        ),
                    }
                });
            }
        });
    }

    pub fn reset_cookie_consent_now(&mut self) {
        let Some(core) = &self.core else {
            return;
        };
        match core.reset_cookie_consent("rune-reset-consent".into()) {
            Ok(()) => {
                self.cookie_consents.clear();
                self.show_toast("Session sharing choices reset", None, ToastKind::Success);
            }
            Err(e) => self.show_toast(
                "Couldn't reset choices",
                Some(format_core_error(&e)),
                ToastKind::Danger,
            ),
        }
    }

    pub fn set_cookie_consent_now(&mut self, kind: CookieKind, remembered: bool) {
        let Some(core) = &self.core else {
            return;
        };
        let res = if remembered {
            core.remember_cookie_consent("rune-cookie-remember".into(), kind)
        } else {
            core.forget_cookie_consent("rune-cookie-forget".into(), kind)
        };
        match res {
            Ok(()) => {
                self.cookie_consents = core.cookie_consent_remembered("rune-cookie-read".into());
            }
            Err(e) => self.show_toast(
                "Couldn't update session sharing",
                Some(format_core_error(&e)),
                ToastKind::Danger,
            ),
        }
    }

    pub fn set_server_storage_now(&mut self, enabled: bool) {
        let Some(core) = self.core.clone() else {
            return;
        };
        self.pair_busy = true;
        let handle = self.handle.clone();
        std::thread::spawn(move || {
            let res = futures_lite::future::block_on(
                core.set_server_storage("rune-server-storage".into(), enabled),
            );
            if let Some(h) = handle.get() {
                h.update(move |s, _| {
                    s.pair_busy = false;
                    match res {
                        Ok(()) => {
                            s.set_setting(SettingChange::StorageNoteSeen { value: true });
                            s.show_toast(
                                if enabled {
                                    "Offline sign-in turned on"
                                } else {
                                    "Offline sign-in data deleted"
                                },
                                None,
                                ToastKind::Success,
                            );
                            s.load_connected_apps();
                            s.load_account_info();
                        }
                        Err(e) => s.show_toast(
                            "Couldn't update offline access",
                            Some(format_core_error(&e)),
                            ToastKind::Danger,
                        ),
                    }
                });
            }
        });
    }

    pub fn save_server_password_now(&mut self) {
        let Some(core) = self.core.clone() else {
            return;
        };
        self.pair_busy = true;
        let handle = self.handle.clone();
        std::thread::spawn(move || {
            let res = futures_lite::future::block_on(
                core.save_server_password("rune-save-vault".into(), None),
            );
            if let Some(h) = handle.get() {
                h.update(move |s, _| {
                    s.pair_busy = false;
                    match res {
                        Ok(()) => {
                            s.show_toast(
                                "Password saved for offline sign-in",
                                None,
                                ToastKind::Success,
                            );
                            s.load_connected_apps();
                        }
                        Err(e) => s.show_toast(
                            "Couldn't save password",
                            Some(format_core_error(&e)),
                            ToastKind::Danger,
                        ),
                    }
                });
            }
        });
    }

    pub fn forget_server_password_now(&mut self) {
        let Some(core) = self.core.clone() else {
            return;
        };
        self.pair_busy = true;
        let handle = self.handle.clone();
        std::thread::spawn(move || {
            let res = futures_lite::future::block_on(
                core.forget_server_password("rune-forget-vault".into()),
            );
            if let Some(h) = handle.get() {
                h.update(move |s, _| {
                    s.pair_busy = false;
                    match res {
                        Ok(()) => {
                            s.show_toast("Saved password removed", None, ToastKind::Success);
                            s.load_connected_apps();
                        }
                        Err(e) => s.show_toast(
                            "Couldn't remove saved password",
                            Some(format_core_error(&e)),
                            ToastKind::Danger,
                        ),
                    }
                });
            }
        });
    }

    pub fn set_vault_options_now(&mut self, options: vmate_domain::server::VaultOptions) {
        let Some(core) = self.core.clone() else {
            return;
        };
        self.pair_busy = true;
        let handle = self.handle.clone();
        std::thread::spawn(move || {
            let res = futures_lite::future::block_on(
                core.set_vault_options("rune-vault-options".into(), options),
            );
            if let Some(h) = handle.get() {
                h.update(move |s, _| {
                    s.pair_busy = false;
                    match res {
                        Ok(()) => s.load_connected_apps(),
                        Err(e) => s.show_toast(
                            "Couldn't save options",
                            Some(format_core_error(&e)),
                            ToastKind::Danger,
                        ),
                    }
                });
            }
        });
    }

    pub fn open_sign_ins_sheet(&mut self) {
        self.close_sheets();
        self.sign_ins_sheet = true;
        if self.is_demo() {
            return;
        }
        let Some(core) = self.core.clone() else {
            return;
        };
        self.sign_ins_loading = true;
        let handle = self.handle.clone();
        std::thread::spawn(move || {
            let res = futures_lite::future::block_on(core.server_sign_ins("rune-sign-ins".into()));
            if let Some(h) = handle.get() {
                h.update(move |s, _| {
                    s.sign_ins_loading = false;
                    if let Ok(list) = res {
                        s.server_sign_ins = list;
                    }
                });
            }
        });
    }

    pub fn open_doc_detail(&mut self, doc_id: String) {
        if let Some(core) = &self.core {
            let updated = core.doc_opened("rune-doc-open".into(), doc_id.clone(), self.now_ms);
            if updated.iter().any(|d| d.id == doc_id) {
                self.docs = updated;
            }
        }
        self.docs_open_id = Some(doc_id.clone());
        self.doc_viewer_sheet = 0;
        self.doc_viewer_query.replace_text("");
        self.doc_viewer_zoom = false;
        self.doc_viewer_image = None;
        self.doc_pdf_page = 0;
        self.doc_pdf_count = 0;
        self.doc_pdf_loading = false;
        self.doc_pdf_error = None;
        if let Some(doc) = self.docs.iter().find(|d| d.id == doc_id).cloned() {
            self.doc_viewer_zoom = doc.zoom > 1.25;
            match doc.kind {
                vmate_domain::foundations::docs::DocKind::Image => {
                    let path = std::path::PathBuf::from(&doc.file);
                    let resolved = if path.is_absolute() {
                        path
                    } else {
                        self.data_dir.join("docs").join(&doc.file)
                    };
                    if let Ok(bytes) = std::fs::read(&resolved) {
                        let img = self.image_cache.load(bytes);
                        self.doc_viewer_image = Some((doc.id, img));
                    }
                }
                vmate_domain::foundations::docs::DocKind::Pdf => {
                    let start_page = doc.page.max(0) as usize;
                    self.load_doc_pdf_page(doc.id, start_page);
                }
                _ => {}
            }
        }
        self.push(SubScreen::DocDetail);
    }

    pub fn save_active_doc_view(&mut self) {
        let Some(doc_id) = self.docs_open_id.clone() else {
            return;
        };
        let zoom = if self.doc_viewer_zoom { 2.0 } else { 1.0 };
        let page = self.doc_pdf_page as i32;
        if let Some(d) = self.docs.iter_mut().find(|d| d.id == doc_id) {
            d.page = page;
            d.zoom = zoom;
        }
        if let Some(core) = &self.core {
            let updated = core.doc_save_view("rune-doc-view".into(), doc_id.clone(), page, zoom);
            if updated.iter().any(|d| d.id == doc_id) {
                self.docs = updated;
            }
        }
    }

    pub fn load_doc_pdf_page(&mut self, doc_id: String, page: usize) {
        let Some(doc) = self.docs.iter().find(|d| d.id == doc_id).cloned() else {
            return;
        };
        let pdf_path = {
            let p = std::path::PathBuf::from(&doc.file);
            if p.is_absolute() {
                p
            } else {
                self.data_dir.join("docs").join(&doc.file)
            }
        };
        let out_png = self
            .data_dir
            .join("pdf_cache")
            .join(format!("{}_p{}.png", doc.id, page));
        self.doc_pdf_page = page;
        self.save_active_doc_view();
        self.doc_pdf_loading = true;
        self.doc_pdf_error = None;
        let handle = self.handle.clone();
        let pdf_str = pdf_path.to_string_lossy().into_owned();
        let spec = format!("{page}|1080|{}", out_png.display());
        std::thread::spawn(move || {
            let reply = rune::vtop_command("pdf_render", &pdf_str, &spec);
            let parsed = match reply.as_deref() {
                Some(s) if s.starts_with("ok:") => {
                    let count = s
                        .split(':')
                        .nth(1)
                        .and_then(|n| n.parse::<usize>().ok())
                        .unwrap_or(1);
                    match std::fs::read(&out_png) {
                        Ok(bytes) => Ok((count, bytes)),
                        Err(e) => Err(format!("Couldn't read rendered page: {e}")),
                    }
                }
                Some(s) if s.starts_with("err:") => {
                    Err(s.trim_start_matches("err:").trim().to_string())
                }
                _ => Err("In-app PDF preview is available on Android.".into()),
            };
            if let Some(h) = handle.get() {
                h.update(move |s, _| {
                    if s.docs_open_id.as_deref() != Some(doc_id.as_str()) {
                        return;
                    }
                    s.doc_pdf_loading = false;
                    match parsed {
                        Ok((count, bytes)) => {
                            let img = s.image_cache.load(bytes);
                            s.doc_viewer_image = Some((doc_id, img));
                            s.doc_pdf_count = count;
                            s.doc_pdf_page = page.min(count.saturating_sub(1));
                            s.doc_pdf_error = None;
                        }
                        Err(err) => {
                            s.doc_pdf_error = Some(err);
                        }
                    }
                });
            }
        });
    }

    pub fn open_doc_externally(&mut self, doc_id: &str) {
        let Some(doc) = self.docs.iter().find(|d| d.id == doc_id).cloned() else {
            return;
        };
        let path = {
            let p = std::path::PathBuf::from(&doc.file);
            if p.is_absolute() {
                p
            } else {
                self.data_dir.join("docs").join(&doc.file)
            }
        };
        let path_str = path.to_string_lossy().into_owned();
        if let Some(reply) = rune::vtop_command("file_open", &path_str, "") {
            if reply == "ok" {
                return;
            }
            self.show_toast(
                "Couldn't open document",
                Some(reply.trim_start_matches("err:").to_string()),
                ToastKind::Warning,
            );
            return;
        }
        self.open_url(&path_str);
    }

    pub fn share_doc(&mut self, doc_id: &str) {
        let Some(doc) = self.docs.iter().find(|d| d.id == doc_id).cloned() else {
            return;
        };
        let path = {
            let p = std::path::PathBuf::from(&doc.file);
            if p.is_absolute() {
                p
            } else {
                self.data_dir.join("docs").join(&doc.file)
            }
        };
        let path_str = path.to_string_lossy().into_owned();
        if let Some(reply) = rune::vtop_command("file_share", &path_str, "") {
            if reply == "ok" {
                return;
            }
            self.show_toast(
                "Couldn't share document",
                Some(reply.trim_start_matches("err:").to_string()),
                ToastKind::Warning,
            );
            return;
        }
        self.copy_text(&path_str, "Document path copied");
    }

    pub fn load_connected_apps(&mut self) {
        if self.is_demo() {
            self.connected_apps_loading = false;
            self.connected_apps_error = None;
            return;
        }
        let Some(core) = self.core.clone() else {
            return;
        };
        self.connected_apps_loading = true;
        self.connected_apps_error = None;
        let handle = self.handle.clone();
        std::thread::spawn(move || {
            let res = futures_lite::future::block_on(core.connected_apps("rune-conn-apps".into()));
            if let Some(h) = handle.get() {
                h.update(move |s, _| {
                    s.connected_apps_loading = false;
                    match res {
                        Ok(apps) => s.connected_apps = Some(apps),
                        Err(e) => s.connected_apps_error = Some(format_core_error(&e)),
                    }
                });
            }
        });
    }

    pub fn pair_app_now(&mut self) {
        let raw = self.pair_code_input.text.trim().to_string();
        if raw.is_empty() {
            self.show_toast("Enter a pairing code", None, ToastKind::Warning);
            return;
        }
        let code = vmate_core::pair_code(raw.clone()).unwrap_or(raw);
        let Some(core) = self.core.clone() else {
            return;
        };
        let outings = self.new_key_outings;
        self.pair_busy = true;
        let handle = self.handle.clone();
        std::thread::spawn(move || {
            let res: Result<String, CoreError> = futures_lite::future::block_on(async {
                let info = core.pair_app("rune-pair".into(), code.clone()).await?;
                let label = info
                    .as_ref()
                    .map(|a| a.name.clone())
                    .unwrap_or_else(|| "Browser extension".into());
                let _ = core
                    .create_key(
                        "rune-pair-key".into(),
                        outings,
                        Some(code),
                        Some(label.clone()),
                    )
                    .await?;
                Ok(label)
            });
            if let Some(h) = handle.get() {
                h.update(move |s, _| {
                    s.pair_busy = false;
                    match res {
                        Ok(label) => {
                            s.pair_code_input.replace_text("");
                            s.show_toast(
                                format!("Paired with {label}"),
                                Some("Connected and ready to use".into()),
                                ToastKind::Success,
                            );
                            s.load_connected_apps();
                        }
                        Err(e) => s.show_toast(
                            "Couldn't pair app",
                            Some(format_core_error(&e)),
                            ToastKind::Danger,
                        ),
                    }
                });
            }
        });
    }

    pub fn link_phone_now(&mut self) {
        let Some(core) = self.core.clone() else {
            return;
        };
        self.pair_busy = true;
        let handle = self.handle.clone();
        std::thread::spawn(move || {
            let res = futures_lite::future::block_on(core.link_phone("rune-link-phone".into()));
            if let Some(h) = handle.get() {
                h.update(move |s, _| {
                    s.pair_busy = false;
                    match res {
                        Ok(()) => {
                            s.show_toast("Phone linked", None, ToastKind::Success);
                            s.load_connected_apps();
                        }
                        Err(e) => s.show_toast(
                            "Couldn't link phone",
                            Some(format_core_error(&e)),
                            ToastKind::Danger,
                        ),
                    }
                });
            }
        });
    }

    pub fn move_keys_now(&mut self, from: Option<String>) {
        let Some(core) = self.core.clone() else {
            return;
        };
        self.pair_busy = true;
        let handle = self.handle.clone();
        std::thread::spawn(move || {
            let res = futures_lite::future::block_on(core.move_keys("rune-move-keys".into(), from));
            if let Some(h) = handle.get() {
                h.update(move |s, _| {
                    s.pair_busy = false;
                    match res {
                        Ok(n) => {
                            s.show_toast(
                                format!(
                                    "Moved {n} key{} to this phone",
                                    if n == 1 { "" } else { "s" }
                                ),
                                None,
                                ToastKind::Success,
                            );
                            s.load_connected_apps();
                        }
                        Err(e) => s.show_toast(
                            "Couldn't move keys",
                            Some(format_core_error(&e)),
                            ToastKind::Danger,
                        ),
                    }
                });
            }
        });
    }

    pub fn remove_linked_phone_now(&mut self, id: String) {
        let Some(core) = self.core.clone() else {
            return;
        };
        self.account_busy = true;
        let handle = self.handle.clone();
        std::thread::spawn(move || {
            let res = futures_lite::future::block_on(core.remove_phone("rune-rm-phone".into(), id));
            if let Some(h) = handle.get() {
                h.update(move |s, _| {
                    s.account_busy = false;
                    match res {
                        Ok(()) => {
                            s.show_toast("Device removed", None, ToastKind::Neutral);
                            s.load_account_info();
                        }
                        Err(e) => s.show_toast(
                            "Couldn't remove device",
                            Some(format_core_error(&e)),
                            ToastKind::Danger,
                        ),
                    }
                });
            }
        });
    }

    pub fn delete_selected_docs_now(&mut self) {
        let ids: Vec<String> = self.docs_selected.drain().collect();
        let count = ids.len();
        if count == 0 {
            return;
        }
        if let Some(core) = &self.core {
            for id in ids {
                let _ = core.doc_remove("rune-docs-del-multi".into(), id);
            }
            self.docs = core.docs("rune-docs".into());
            self.mess = Some(core.mess_today("rune-mess".into(), self.now_ms));
        } else {
            self.docs.retain(|d| !ids.contains(&d.id));
        }
        self.show_toast(
            format!(
                "Deleted {count} document{}",
                if count == 1 { "" } else { "s" }
            ),
            None,
            ToastKind::Neutral,
        );
    }

    pub fn create_key_now(&mut self) {
        let Some(core) = self.core.clone() else {
            return;
        };
        let label = self.new_key_label.text.trim().to_string();
        let name = if label.is_empty() { None } else { Some(label) };
        let outings = self.new_key_outings;
        self.pair_busy = true;
        let handle = self.handle.clone();
        std::thread::spawn(move || {
            let res = futures_lite::future::block_on(core.create_key(
                "rune-new-key".into(),
                outings,
                None,
                name,
            ));
            if let Some(h) = handle.get() {
                h.update(move |s, _| {
                    s.pair_busy = false;
                    match res {
                        Ok(nk) => {
                            s.new_key_label.replace_text("");
                            s.created_key_token = Some((nk.key, nk.mcp_url));
                            s.show_toast(
                                "Access key created",
                                Some("Copy it now — it won't be shown again".into()),
                                ToastKind::Success,
                            );
                            s.load_connected_apps();
                        }
                        Err(e) => s.show_toast(
                            "Couldn't create key",
                            Some(format_core_error(&e)),
                            ToastKind::Danger,
                        ),
                    }
                });
            }
        });
    }

    pub fn rename_key_now(&mut self, id: String, label: String) {
        let trimmed = label.trim().to_string();
        if trimmed.is_empty() {
            self.show_toast("Enter a name for this key", None, ToastKind::Warning);
            return;
        }
        let Some(core) = self.core.clone() else {
            return;
        };
        self.pair_busy = true;
        let handle = self.handle.clone();
        std::thread::spawn(move || {
            let res =
                futures_lite::future::block_on(core.rename_key("rune-ren-key".into(), id, trimmed));
            if let Some(h) = handle.get() {
                h.update(move |s, _| {
                    s.pair_busy = false;
                    match res {
                        Ok(()) => {
                            s.show_toast("Key renamed", None, ToastKind::Success);
                            s.load_connected_apps();
                        }
                        Err(e) => s.show_toast(
                            "Couldn't rename key",
                            Some(format_core_error(&e)),
                            ToastKind::Danger,
                        ),
                    }
                });
            }
        });
    }

    pub fn revoke_key_now(&mut self, id: String) {
        let Some(core) = self.core.clone() else {
            return;
        };
        self.pair_busy = true;
        let handle = self.handle.clone();
        std::thread::spawn(move || {
            let res = futures_lite::future::block_on(core.revoke_key("rune-rev-key".into(), id));
            if let Some(h) = handle.get() {
                h.update(move |s, _| {
                    s.pair_busy = false;
                    match res {
                        Ok(()) => {
                            s.show_toast("App disconnected", None, ToastKind::Success);
                            s.load_connected_apps();
                        }
                        Err(e) => s.show_toast(
                            "Couldn't disconnect app",
                            Some(format_core_error(&e)),
                            ToastKind::Danger,
                        ),
                    }
                });
            }
        });
    }

    pub fn set_key_outings_now(&mut self, id: String, outings: bool) {
        let Some(core) = self.core.clone() else {
            return;
        };
        let handle = self.handle.clone();
        std::thread::spawn(move || {
            let res = futures_lite::future::block_on(core.set_key_outings(
                "rune-key-out".into(),
                id,
                outings,
            ));
            if let Some(h) = handle.get() {
                h.update(move |s, _| match res {
                    Ok(()) => s.load_connected_apps(),
                    Err(e) => s.show_toast(
                        "Couldn't update permission",
                        Some(format_core_error(&e)),
                        ToastKind::Danger,
                    ),
                });
            }
        });
    }

    pub fn set_key_session_now(&mut self, id: String, session: bool) {
        let Some(core) = self.core.clone() else {
            return;
        };
        let handle = self.handle.clone();
        std::thread::spawn(move || {
            let res = futures_lite::future::block_on(core.set_key_session(
                "rune-key-sess".into(),
                id,
                session,
            ));
            if let Some(h) = handle.get() {
                h.update(move |s, _| match res {
                    Ok(()) => s.load_connected_apps(),
                    Err(e) => s.show_toast(
                        "Couldn't update session access",
                        Some(format_core_error(&e)),
                        ToastKind::Danger,
                    ),
                });
            }
        });
    }

    pub fn load_feedback(&mut self) {
        if self.is_demo() {
            self.feedback_loading = false;
            self.feedback_error = None;
            return;
        }
        let Some(core) = self.core.clone() else {
            return;
        };
        self.feedback_loading = true;
        self.feedback_error = None;
        let handle = self.handle.clone();
        std::thread::spawn(move || {
            let res = futures_lite::future::block_on(core.feedback_list("rune-fb-list".into()));
            if let Some(h) = handle.get() {
                h.update(move |s, _| {
                    s.feedback_loading = false;
                    match res {
                        Ok(inbox) => {
                            s.feedback_unread = inbox.unread_count;
                            s.feedback_inbox = Some(inbox);
                        }
                        Err(e) => s.feedback_error = Some(format_core_error(&e)),
                    }
                });
            }
        });
    }

    pub fn submit_feedback_now(&mut self) {
        if self.is_demo() {
            self.show_toast(
                "Demo mode",
                Some("Feedback isn't sent in demo".into()),
                ToastKind::Neutral,
            );
            return;
        }
        let title = self.feedback_title.text.trim().to_string();
        let body = self.feedback_body.text.trim().to_string();
        if title.is_empty() {
            self.show_toast("Add a title first", None, ToastKind::Warning);
            return;
        }
        if body.is_empty() {
            self.show_toast("Write a message first", None, ToastKind::Warning);
            return;
        }
        let Some(core) = self.core.clone() else {
            return;
        };
        let cat = FeedbackCategory::ALL[self.feedback_category.min(3)];
        let include_logs = self.feedback_include_logs;
        let diagnostics = if include_logs {
            Some(FeedbackDiagnostics {
                app_version: "26.12.15-rune".into(),
                build_code: 26121415,
                route: format!(
                    "{:?}",
                    self.route_status
                        .as_ref()
                        .map(|r| r.chosen)
                        .unwrap_or(Route::Direct)
                ),
                platform: if cfg!(target_os = "android") {
                    "android".into()
                } else {
                    "desktop".into()
                },
                os_version: "Rune Native".into(),
            })
        } else {
            None
        };
        self.feedback_busy = true;
        let handle = self.handle.clone();
        std::thread::spawn(move || {
            let res = futures_lite::future::block_on(core.feedback_create(
                "rune-fb-new".into(),
                cat,
                title,
                body,
                diagnostics,
                include_logs,
            ));
            if let Some(h) = handle.get() {
                h.update(move |s, _| {
                    s.feedback_busy = false;
                    match res {
                        Ok(created) => {
                            s.feedback_composer = false;
                            s.feedback_title.replace_text("");
                            s.feedback_body.replace_text("");
                            s.show_toast(
                                "Feedback sent",
                                Some(format!("Reference #{}", created.short_id)),
                                ToastKind::Success,
                            );
                            s.load_feedback();
                        }
                        Err(e) => s.show_toast(
                            "Couldn't send feedback",
                            Some(format_core_error(&e)),
                            ToastKind::Danger,
                        ),
                    }
                });
            }
        });
    }

    pub fn reply_feedback_now(&mut self, thread_id: String) {
        let body = self.feedback_reply.text.trim().to_string();
        if body.is_empty() {
            return;
        }
        let Some(core) = self.core.clone() else {
            return;
        };
        self.feedback_busy = true;
        let handle = self.handle.clone();
        std::thread::spawn(move || {
            let res = futures_lite::future::block_on(core.feedback_reply(
                "rune-fb-rep".into(),
                thread_id,
                body,
            ));
            if let Some(h) = handle.get() {
                h.update(move |s, _| {
                    s.feedback_busy = false;
                    match res {
                        Ok(()) => {
                            s.feedback_reply.replace_text("");
                            s.show_toast("Reply sent", None, ToastKind::Success);
                            s.load_feedback();
                        }
                        Err(e) => s.show_toast(
                            "Couldn't send reply",
                            Some(format_core_error(&e)),
                            ToastKind::Danger,
                        ),
                    }
                });
            }
        });
    }

    pub fn mark_feedback_read_now(&mut self, thread_id: String) {
        let Some(core) = self.core.clone() else {
            return;
        };
        std::thread::spawn(move || {
            let _ = futures_lite::future::block_on(
                core.feedback_mark_read("rune-fb-read".into(), thread_id),
            );
        });
    }

    pub fn refresh_vitian(&mut self) {
        if let Some(core) = &self.core {
            self.vitian = Some(core.vitian_backup());
        }
    }

    pub fn vitian_connect_now(&mut self) {
        let Some(core) = self.core.clone() else {
            return;
        };
        self.vitian_busy = true;
        self.vitian_error = None;
        let handle = self.handle.clone();
        std::thread::spawn(move || {
            let res = futures_lite::future::block_on(core.vitian_connect("rune-vit-conn".into()));
            let next = core.vitian_backup();
            if let Some(h) = handle.get() {
                h.update(move |s, _| {
                    s.vitian_busy = false;
                    s.vitian = Some(next);
                    if let Err(e) = res {
                        s.vitian_error = Some(format_core_error(&e));
                    }
                });
            }
        });
    }

    pub fn vitian_submit_otp_now(&mut self) {
        let code = self.vitian_otp.text.trim().to_string();
        if code.is_empty() {
            self.vitian_error = Some("Enter the code sent to your email".into());
            return;
        }
        let Some(core) = self.core.clone() else {
            return;
        };
        self.vitian_busy = true;
        self.vitian_error = None;
        let handle = self.handle.clone();
        std::thread::spawn(move || {
            let res =
                futures_lite::future::block_on(core.vitian_submit_otp("rune-vit-otp".into(), code));
            let next = core.vitian_backup();
            if let Some(h) = handle.get() {
                h.update(move |s, _| {
                    s.vitian_busy = false;
                    s.vitian = Some(next);
                    match res {
                        Ok(()) => {
                            s.vitian_otp.replace_text("");
                            s.show_toast("VITian backup connected", None, ToastKind::Success);
                        }
                        Err(e) => s.vitian_error = Some(format_core_error(&e)),
                    }
                });
            }
        });
    }

    pub fn vitian_resend_otp_now(&mut self) {
        let Some(core) = self.core.clone() else {
            return;
        };
        self.vitian_busy = true;
        self.vitian_error = None;
        let handle = self.handle.clone();
        std::thread::spawn(move || {
            let res = futures_lite::future::block_on(core.vitian_resend_otp("rune-vit-res".into()));
            let next = core.vitian_backup();
            if let Some(h) = handle.get() {
                h.update(move |s, _| {
                    s.vitian_busy = false;
                    s.vitian = Some(next);
                    match res {
                        Ok(()) => s.show_toast("Fresh code sent", None, ToastKind::Neutral),
                        Err(e) => s.vitian_error = Some(format_core_error(&e)),
                    }
                });
            }
        });
    }

    pub fn vitian_cancel_otp_now(&mut self) {
        if let Some(core) = &self.core {
            core.vitian_cancel_otp("rune-vit-cancel".into());
            self.vitian = Some(core.vitian_backup());
            self.vitian_otp.replace_text("");
        }
    }

    pub fn vitian_toggle_enabled_now(&mut self, enabled: bool) {
        let Some(core) = self.core.clone() else {
            return;
        };
        self.vitian_busy = true;
        let handle = self.handle.clone();
        std::thread::spawn(move || {
            let res = futures_lite::future::block_on(
                core.vitian_set_enabled("rune-vit-en".into(), enabled),
            );
            let next = core.vitian_backup();
            if let Some(h) = handle.get() {
                h.update(move |s, _| {
                    s.vitian_busy = false;
                    s.vitian = Some(next);
                    if let Err(e) = res {
                        s.vitian_error = Some(format_core_error(&e));
                    }
                });
            }
        });
    }

    pub fn vitian_disconnect_now(&mut self) {
        let Some(core) = self.core.clone() else {
            return;
        };
        self.vitian_busy = true;
        let handle = self.handle.clone();
        std::thread::spawn(move || {
            futures_lite::future::block_on(core.vitian_disconnect("rune-vit-disc".into()));
            let next = core.vitian_backup();
            if let Some(h) = handle.get() {
                h.update(move |s, _| {
                    s.vitian_busy = false;
                    s.vitian = Some(next);
                    s.show_toast("VITian backup disconnected", None, ToastKind::Neutral);
                });
            }
        });
    }

    pub fn save_dev_server_now(&mut self) {
        let Some(core) = &self.core else {
            return;
        };
        let url = self.dev_server_input.text.trim().to_string();
        let arg = if url.is_empty() { None } else { Some(url) };
        match core.dev_set_forwarding_server("rune-dev-srv".into(), arg) {
            Ok(()) => {
                let cur = core.dev_forwarding_server("rune-dev-srv-r".into());
                self.dev_server_current = cur.clone();
                self.dev_server_input.replace_text(&cur);
                self.show_toast("Server updated", Some(cur), ToastKind::Success);
            }
            Err(e) => self.show_toast(
                "Invalid server URL",
                Some(format_core_error(&e)),
                ToastKind::Danger,
            ),
        }
    }

    pub fn reset_dev_server_now(&mut self) {
        let Some(core) = &self.core else {
            return;
        };
        let _ = core.dev_set_forwarding_server("rune-dev-srv-rst".into(), None);
        let cur = core.dev_forwarding_server("rune-dev-srv-r".into());
        self.dev_server_current = cur.clone();
        self.dev_server_input.replace_text(&cur);
        self.show_toast("Reset to default server", Some(cur), ToastKind::Neutral);
    }

    pub fn apply_number_setting(&mut self, key: TunableKey, value: i32) {
        self.set_setting(SettingChange::Tunable {
            key,
            value: Some(value),
        });
        self.show_toast(
            "Updated setting",
            Some(format!("{value}")),
            ToastKind::Success,
        );
    }

    pub fn toggle_timetable_mode(&mut self) {
        self.tt_mode = match self.tt_mode {
            TimetableMode::Agenda => TimetableMode::Week,
            TimetableMode::Week => TimetableMode::Agenda,
        };
        let mode = match self.tt_mode {
            TimetableMode::Agenda => TimetableViewMode::Agenda,
            TimetableMode::Week => TimetableViewMode::Weekly,
        };
        self.set_setting(SettingChange::TimetableView { value: mode });
    }

    pub fn sync_exam_group_from(&mut self, ex: &Exams) {
        if self.exams_group_pinned
            && let Some(name) = &self.selected_exam_group_name
            && let Some(pos) = ex.groups.iter().position(|g| &g.name == name)
        {
            self.selected_exam_group = pos;
            return;
        }
        let idx = ex.opens.max(0) as usize;
        let clamped = if ex.groups.is_empty() {
            0
        } else {
            idx.min(ex.groups.len() - 1)
        };
        self.selected_exam_group = clamped;
        self.selected_exam_group_name = ex.groups.get(clamped).map(|g| g.name.clone());
    }

    pub fn select_exam_group(&mut self, idx: usize) {
        let len = self.exams.as_ref().map_or(0, |e| e.groups.len());
        if len == 0 {
            return;
        }
        let next = idx.min(len - 1);
        self.exams_dir = if next >= self.selected_exam_group {
            NavDir::Forward
        } else {
            NavDir::Back
        };
        self.selected_exam_group = next;
        self.selected_exam_group_name = self
            .exams
            .as_ref()
            .and_then(|e| e.groups.get(next))
            .map(|g| g.name.clone());
        self.exams_group_pinned = true;
    }

    pub fn set_mess_sheet(&mut self, index: usize, sheet_name: Option<String>) {
        self.mess_sheet_index = index;
        self.set_setting(SettingChange::MessSheet { value: sheet_name });
    }

    pub fn snooze_mess(&mut self) {
        if let Some(core) = &self.core {
            core.mess_snooze("rune-mess-snooze".into(), self.now_ms);
            self.now_tab = core.now_tab("rune-mess-snooze-tab".into(), self.now_ms);
        }
        self.show_toast(
            "Snoozed",
            Some("We'll remind you later".into()),
            ToastKind::Neutral,
        );
    }

    pub fn fetch_updates_guide_now(&mut self) {
        let Some(core) = self.core.clone() else {
            return;
        };
        let code = 26121408_i64;
        if let Some(cached) = core.cached_updates_guide(code) {
            self.updates_guide = Some(cached);
        }
        if self.is_demo() {
            return;
        }
        self.updates_loading = true;
        self.updates_error = None;
        let handle = self.handle.clone();
        std::thread::spawn(move || {
            let res = futures_lite::future::block_on(
                core.fetch_updates_guide("rune-updates".into(), code),
            );
            if let Some(h) = handle.get() {
                h.update(move |s, _| {
                    s.updates_loading = false;
                    match res {
                        Ok(guide) => {
                            s.updates_guide = Some(guide);
                            s.updates_error = None;
                        }
                        Err(err) => {
                            s.updates_error = Some(err.to_string());
                        }
                    }
                });
            }
        });
    }

    pub fn open_edit_number(
        &mut self,
        key: TunableKey,
        title: String,
        note: String,
        value: i32,
        min: i32,
        max: i32,
    ) {
        self.number_edit_input.replace_text(&value.to_string());
        self.active_dialog = Some(ActiveDialog::EditNumber {
            key,
            title,
            note,
            value,
            min,
            max,
        });
    }

    // -----------------------------------------------------------------------------------------
    // Wave 3: Native Android in-app VTOP WebView & Account Credential Edit

    pub fn prepare_vtop_web_session(&mut self, force: bool) {
        if self.is_demo() {
            self.vtop_loading = false;
            self.vtop_url = None;
            self.vtop_error = Some(
                "In-app VTOP browser isn't available in demo mode. Sign in with your VIT-AP account to browse VTOP."
                    .into(),
            );
            return;
        }
        let Some(core) = self.core.clone() else {
            return;
        };
        if !force && self.vtop_url.is_some() && !self.vtop_loading {
            return;
        }
        self.vtop_loading = true;
        self.vtop_error = None;
        let handle = self.handle.clone();
        std::thread::spawn(move || {
            let res =
                futures_lite::future::block_on(core.web_session("rune.vtop.session".into(), force));
            if let Some(h) = handle.get() {
                h.update(move |s, _| {
                    s.vtop_loading = false;
                    match res {
                        Ok(session) => {
                            s.vtop_url = Some(session.start_url);
                            s.vtop_error = None;
                        }
                        Err(CoreError::OtpRequired { reason, issued_at }) => {
                            let msg = if reason.trim().is_empty() {
                                "Enter the verification code VTOP emailed you.".into()
                            } else {
                                reason
                            };
                            let issued = issued_at.map(|v| v as i64).unwrap_or(s.now_ms);
                            s.otp_prompt = Some(OtpPrompt {
                                message: msg,
                                code: TextEdit::new(""),
                                busy: false,
                                resending: false,
                                issued_at_ms: issued,
                                error: None,
                            });
                            s.vtop_error = Some(
                                "Verification required — enter the OTP code, then tap Retry."
                                    .into(),
                            );
                        }
                        Err(err) => {
                            s.vtop_error = Some(format_core_error(&err));
                        }
                    }
                });
            }
        });
    }

    pub fn sync_vtop_webview(&self, active: bool, top_px: i32, bottom_px: i32, system_dark: bool) {
        if !active {
            if self.vtop_overlay_visible.get() {
                self.destroy_vtop_webview();
            }
            return;
        }
        let Some(url) = &self.vtop_url else {
            return;
        };
        if self.vtop_menu_open || self.vtop_search_open || self.has_open_sheet() {
            if self.vtop_overlay_visible.get() {
                rune::vtop_command("suspend", "", "");
            }
            return;
        }
        let dark = self.vtop_dark_override.unwrap_or(system_dark);
        let compact = self.settings.vtop_compact;
        let desktop = self.settings.vtop_desktop;
        if !self.vtop_overlay_visible.get() {
            let cookie_header = self
                .cookies
                .as_ref()
                .and_then(|c| c.cookie(url.clone()))
                .unwrap_or_default();
            let meta = format!(
                "{top_px}|{bottom_px}|{}|{}|{}|{cookie_header}",
                if dark { 1 } else { 0 },
                if compact { 1 } else { 0 },
                if desktop { 1 } else { 0 },
            );
            rune::vtop_command("show", url, &meta);
            self.vtop_overlay_visible.set(true);
            self.vtop_last_bounds.set((top_px, bottom_px));
        } else {
            rune::vtop_command("resume", "", "");
            if self.vtop_last_bounds.get() != (top_px, bottom_px) {
                rune::vtop_command("bounds", &format!("{top_px}|{bottom_px}"), "");
                self.vtop_last_bounds.set((top_px, bottom_px));
            }
        }
    }

    pub fn vtop_apply_prefs(&self, system_dark: bool) {
        let dark = self.vtop_dark_override.unwrap_or(system_dark);
        let arg = format!(
            "{}|{}|{}",
            if dark { 1 } else { 0 },
            if self.settings.vtop_compact { 1 } else { 0 },
            if self.settings.vtop_desktop { 1 } else { 0 },
        );
        rune::vtop_command("prefs", &arg, "");
    }

    pub fn destroy_vtop_webview(&self) {
        rune::vtop_command("destroy", "", "");
        self.vtop_overlay_visible.set(false);
        self.vtop_last_bounds.set((0, 0));
    }

    pub fn reveal_saved_password(&mut self) {
        if self.account_edit_pass_shown {
            self.account_edit_pass_shown = false;
            return;
        }
        if let Some(core) = &self.core
            && let Some(pw) = core.saved_password("rune.account.read".into())
        {
            if self.account_edit_pass.text.is_empty() {
                self.account_edit_pass.replace_text(&pw);
            }
            self.account_edit_pass_shown = true;
        } else {
            self.account_edit_pass_shown = true;
        }
    }

    pub fn save_account_credentials(&mut self) {
        if self.account_saving || self.is_demo() {
            return;
        }
        let user = self.account_edit_user.text.trim().to_string();
        let pass = self.account_edit_pass.text.clone();
        if user.is_empty() || pass.is_empty() {
            self.account_save_error = Some("Enter both username and password.".into());
            return;
        }
        let Some(core) = self.core.clone() else {
            return;
        };
        self.account_saving = true;
        self.account_save_error = None;
        let handle = self.handle.clone();
        let u_clone = user.clone();
        std::thread::spawn(move || {
            let res = futures_lite::future::block_on(core.sign_in(
                "rune.account.save".into(),
                user,
                pass,
            ));
            if let Some(h) = handle.get() {
                h.update(move |s, _| {
                    s.account_saving = false;
                    match res {
                        Ok(SignIn::Done) => {
                            s.username = Some(u_clone);
                            s.account_save_error = None;
                            s.show_toast(
                                "Account saved",
                                Some("VTOP accepted the new details.".into()),
                                ToastKind::Success,
                            );
                            s.sync_real_pages();
                        }
                        Ok(SignIn::NeedsOtp { message, issued_at }) => {
                            let issued = if issued_at > 0 {
                                issued_at as i64
                            } else {
                                s.now_ms
                            };
                            s.otp_prompt = Some(OtpPrompt {
                                message,
                                code: TextEdit::new(""),
                                busy: false,
                                resending: false,
                                issued_at_ms: issued,
                                error: None,
                            });
                        }
                        Err(err) => {
                            s.account_save_error = Some(format_core_error(&err));
                        }
                    }
                });
            }
        });
    }

    // -----------------------------------------------------------------------------------------
    // Wave 4: VtopSearch, OtpAutofillSheet (Mail Forwarding), and RegnoSharing

    pub fn open_vtop_search(&mut self) {
        self.vtop_menu_open = false;
        self.vtop_search_query.replace_text("");
        self.vtop_search_open = true;
        if let Some(core) = &self.core {
            self.vtop_recent_pages = core.vtop_recent("rune.vtop.recent".into());
        }
        if let Some(raw) = rune::vtop_command("pages", "", "") {
            let unescaped = serde_json::from_str::<String>(&raw).unwrap_or(raw);
            if let Ok(parsed) = serde_json::from_str::<Vec<VtopRecentPage>>(&unescaped)
                && !parsed.is_empty()
            {
                self.vtop_sidebar_pages = parsed;
            }
        }
    }

    pub fn select_vtop_page(&mut self, page: VtopRecentPage) {
        self.vtop_search_open = false;
        self.vtop_page_title = if page.title.is_empty() {
            None
        } else {
            Some(page.title.clone())
        };
        if let Some(core) = &self.core {
            self.vtop_recent_pages = core.vtop_visited("rune.vtop.visit".into(), page.clone());
        }
        rune::vtop_command("open_menu", &page.url, "");
    }

    pub fn open_otp_autofill_sheet(&mut self) {
        self.close_sheets();
        self.forwarding_error = None;
        self.otp_autofill_sheet_open = true;
        if let Some(core) = &self.core {
            self.forwarding = core.forwarding_status("rune.fwd.open".into());
            self.gmail_account = core.gmail_account("rune.gmail.open".into());
        }
        if !self.is_demo() {
            self.forwarding_check_now(true);
        }
    }

    pub fn forwarding_setup_now(&mut self) {
        if self.forwarding_busy || self.is_demo() {
            return;
        }
        let Some(core) = self.core.clone() else {
            return;
        };
        self.forwarding_busy = true;
        self.forwarding_error = None;
        let handle = self.handle.clone();
        std::thread::spawn(move || {
            let res =
                futures_lite::future::block_on(core.set_up_forwarding("rune.fwd.setup".into()));
            if let Some(h) = handle.get() {
                h.update(move |s, _| {
                    s.forwarding_busy = false;
                    match res {
                        Ok(fwd) => {
                            s.forwarding = fwd;
                            s.forwarding_error = None;
                        }
                        Err(e) => {
                            s.forwarding_error = Some(format_core_error(&e));
                        }
                    }
                });
            }
        });
    }

    pub fn forwarding_check_now(&mut self, quiet: bool) {
        if self.forwarding_busy || self.is_demo() {
            return;
        }
        let Some(core) = self.core.clone() else {
            return;
        };
        if !quiet {
            self.forwarding_busy = true;
            self.forwarding_error = None;
        }
        let handle = self.handle.clone();
        std::thread::spawn(move || {
            let res =
                futures_lite::future::block_on(core.check_forwarding("rune.fwd.check".into()));
            if let Some(h) = handle.get() {
                h.update(move |s, _| {
                    if !quiet {
                        s.forwarding_busy = false;
                    }
                    match res {
                        Ok(fwd) => {
                            s.forwarding = fwd;
                            if !quiet {
                                s.forwarding_error = None;
                            }
                        }
                        Err(e) => {
                            if !quiet {
                                s.forwarding_error = Some(format_core_error(&e));
                            }
                        }
                    }
                });
            }
        });
    }

    pub fn forwarding_mark_done_now(&mut self) {
        if let Some(core) = &self.core {
            self.forwarding = core.mark_forwarding_done("rune.fwd.done".into());
            self.show_toast("Forwarding ready", None, ToastKind::Success);
        }
    }

    pub fn forwarding_opened_confirm_now(&mut self, url: &str) {
        if let Some(core) = &self.core {
            self.forwarding = core.opened_forwarding_confirm("rune.fwd.confirm".into());
        }
        self.open_url(url);
    }

    pub fn forwarding_turn_off_now(&mut self) {
        if self.forwarding_busy || self.is_demo() {
            return;
        }
        let Some(core) = self.core.clone() else {
            return;
        };
        self.forwarding_busy = true;
        self.forwarding_error = None;
        let handle = self.handle.clone();
        std::thread::spawn(move || {
            let res =
                futures_lite::future::block_on(core.turn_off_forwarding("rune.fwd.off".into()));
            let status = core.forwarding_status("rune.fwd.off.st".into());
            if let Some(h) = handle.get() {
                h.update(move |s, _| {
                    s.forwarding_busy = false;
                    s.forwarding = status;
                    match res {
                        Ok(()) => s.show_toast("Forwarding turned off", None, ToastKind::Neutral),
                        Err(e) => s.forwarding_error = Some(format_core_error(&e)),
                    }
                });
            }
        });
    }

    pub fn load_regno_sharing(&mut self) {
        if self.is_demo() {
            return;
        }
        let Some(core) = self.core.clone() else {
            return;
        };
        let handle = self.handle.clone();
        std::thread::spawn(move || {
            let sharing =
                futures_lite::future::block_on(core.regno_sharing("rune.regno.get".into()));
            if let Some(h) = handle.get() {
                h.update(move |s, _| s.regno_sharing = Some(sharing));
            }
        });
    }

    pub fn set_regno_sharing_now(&mut self, share: bool) {
        if self.regno_sharing_busy || self.is_demo() {
            return;
        }
        let Some(core) = self.core.clone() else {
            return;
        };
        self.regno_sharing_busy = true;
        let handle = self.handle.clone();
        let answer = if share {
            vmate_domain::policy::consent::RegnoAnswer::Share
        } else {
            vmate_domain::policy::consent::RegnoAnswer::NotNow
        };
        std::thread::spawn(move || {
            let res = futures_lite::future::block_on(
                core.set_regno_sharing("rune.regno.set".into(), answer),
            );
            if let Some(h) = handle.get() {
                h.update(move |s, _| {
                    s.regno_sharing_busy = false;
                    match res {
                        Ok(updated) => {
                            s.regno_sharing = Some(updated);
                            s.show_toast(
                                if share {
                                    "Registration number sharing enabled"
                                } else {
                                    "Registration number sharing turned off"
                                },
                                None,
                                ToastKind::Success,
                            );
                        }
                        Err(e) => s.show_toast(
                            "Couldn't update sharing",
                            Some(format_core_error(&e)),
                            ToastKind::Danger,
                        ),
                    }
                });
            }
        });
    }

    /// The attendance course for a class (`AttendanceCourse::key`).
    pub fn course_for(&self, code: &str, kind: ClassKind) -> Option<&AttendanceCourse> {
        let key = format!(
            "{code}.{}",
            if kind == ClassKind::Lab {
                "lab"
            } else {
                "theory"
            }
        );
        self.attendance
            .as_ref()?
            .courses
            .iter()
            .find(|c| c.key == key)
    }

    pub fn day(&self, day: i32) -> Option<&TimetableDay> {
        self.days.iter().find(|d| d.day == day)
    }
}

/// Snapshot-only inbox rows for the `changes` scene, worded like the ones `changes_diff` writes.
pub fn sample_changes(now_ms: i64) -> Vec<Change> {
    use vtop_analytics::changes_diff::ChangeKind;
    let row =
        |id: &str, kind, ago_min: i64, title: &str, body: &str, course: Option<&str>, urgent| {
            Change {
                id: id.into(),
                kind,
                at_ms: now_ms - ago_min * 60_000,
                title: title.into(),
                body: body.into(),
                course_key: course.map(Into::into),
                semester: None,
                urgent,
                delta: None,
            }
        };
    vec![
        row(
            "s1",
            ChangeKind::Attendance,
            25,
            "Water and Society (Theory)",
            "Marked absent · now 78%, 1 class from 75%",
            Some("LIB2019.theory"),
            true,
        ),
        row(
            "s2",
            ChangeKind::Marks,
            90,
            "Digital Image Processing (Lab)",
            "Final LAB Report posted · 10 / 10",
            None,
            false,
        ),
        row(
            "s3",
            ChangeKind::Attendance,
            180,
            "Front End Design and Testing (Theory)",
            "Attendance posted · 1 class present, now 83%",
            None,
            false,
        ),
        row(
            "s4",
            ChangeKind::Exams,
            1500,
            "Analysis of Algorithms",
            "FAT seat posted · CB-504, seat 30",
            None,
            false,
        ),
        row(
            "s5",
            ChangeKind::Timetable,
            1600,
            "Cloud Computing and its Applications",
            "Moved from Tue 2:00 PM to Wed 3:00 PM",
            None,
            false,
        ),
        row(
            "s6",
            ChangeKind::Outing,
            3000,
            "General outing",
            "Approved · Guntur, Fri 6 Nov",
            None,
            false,
        ),
    ]
}

fn adjust_community_upvotes(comm: &mut CommunityPage, id: &str, delta: i32) {
    let apply = |p: &mut vmate_domain::community::CommunityProject| {
        if p.id == id {
            p.upvotes = (p.upvotes as i64 + i64::from(delta)).max(0) as u32;
        }
    };
    if let Some(top) = &mut comm.top {
        apply(top);
    }
    for p in &mut comm.more {
        apply(p);
    }
    for sec in &mut comm.sections {
        for r in &mut sec.rows {
            for p in &mut r.projects {
                apply(p);
            }
        }
    }
}
