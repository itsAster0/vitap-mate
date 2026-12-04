//! Data-Oriented Programming contract types for the 4-verb Core API (`watch_shell`, `watch_page`,
//! `send`, `read`).
//!
//! All types are immutable value snapshots with optional UniFFI derives (`--features uniffi`),
//! zero I/O, zero async, and redacting `Debug` implementations wherever secrets may appear.

use std::collections::HashMap;
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::foundations::docs::{
    Doc, DocReconcile, DocSort, FolderFile, PendingDownload, StoredSavedFile,
};
use crate::foundations::session_phase::AppPhase;
use crate::pages::biometric::BiometricDay;
use crate::pages::calendar::AcademicCalendar;
use crate::pages::calendar_diff::{CalendarDiff, CalendarRow};
use crate::pages::changes_diff::{Change, NotificationBatch};
pub use crate::pages::course_page::{
    CourseGroup, CoursePage, CoursePart, CoursePlan, CourseSection, CourseView, FileLink, Lecture,
    Material,
};
use crate::pages::exams::{Exams, ScheduledPaper};
use crate::pages::grades_plan::{GradeDetails, GradeHistory, Grades, PlanCourse};
use crate::pages::marks::Marks;
use crate::pages::mess_menu::{Meal, MessItem, MessMenu, MessTable};
use crate::pages::outing::{
    GeneralOuting, GeneralOutingForm, OutingKind, OutingRequest, OutingResult, WeekendOuting,
    WeekendOutingForm,
};
pub use crate::pages::profile::{
    Address, Contact, ContactKind, DetailSection, Field, FieldGroup, Hostel, Mentor, MentorMessage,
    Parent, Profile,
};
use crate::pages::records::{
    Attendance, AttendanceDetail, ClassSlot, CourseOutlook, NextClass, Semesters, Timetable,
    TimetableDay,
};
use crate::pages::wrapped::{WrappedReport, WrappedStale};
use crate::policy::handover_board::{HandoverAsker, HandoverEffect, HandoverEvent, KeyKind};
use crate::policy::inspector_runs::{FlowDetail, FlowSummary, LogLevel, Run};
use crate::policy::page_state::{PageActivity, PageId, PageStatus};
use crate::policy::problem::{CoreError, Problem};
use crate::policy::prompt_board::{
    CookieKind, Prompt, PromptReply, RegnoAnswer, RegnoAsk, RegnoSharing,
};
use crate::policy::route_plan::{Route, RouteStatus};
use crate::policy::settings_rows::{ChangeKind, MealWindow, SettingChange, Settings};
use crate::policy::sync_health::{SyncHealth, SyncResume};

const REDACTED: &str = "[REDACTED]";

/// Per-action trace and attendance context passed as the first argument to every Core verb.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct FlowCtx {
    pub id: String,
    pub unattended: bool,
}

impl FlowCtx {
    pub fn attended(id: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            unattended: false,
        }
    }

    pub fn unattended(id: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            unattended: true,
        }
    }
}

// ---------------------------------------------------------------------------
// Account, Auth, Semester & Activity view types
// ---------------------------------------------------------------------------

/// Who is signed in and where their account stands.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum AccountStatus {
    #[default]
    SignedOut,
    SignedIn {
        username: String,
        standing: Standing,
    },
}

/// Where a signed-in account stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum Standing {
    Good,
    /// The demo account: features requiring a live VTOP session or server are hidden.
    Demo,
    /// VTOP rejected the saved password.
    PasswordRejected {
        by: RejectedBy,
    },
}

/// Whose sign-in VTOP turned down.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum RejectedBy {
    Phone,
    Server,
}

/// Saved account metadata (never holds the password).
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct SavedAccount {
    pub username: String,
    pub registration_number: Option<String>,
}

/// Outcome of an interactive VTOP sign-in.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum SignIn {
    Done,
    /// VTOP mailed the security OTP at `issued_at` (unix seconds).
    NeedsOtp {
        message: String,
        issued_at: u64,
    },
}

/// The semester list and refresh state shown by the picker and Settings.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum SemesterState {
    #[default]
    None,
    Loading,
    Failed {
        problem: Problem,
    },
    Ready {
        semesters: Semesters,
        activity: PageActivity,
    },
}

/// Atomic background-sync health view carried in [`ShellView`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct SyncHealthView {
    pub health: SyncHealth,
    /// Display text when paused ("Paused: …"); `None` when active.
    pub paused: Option<String>,
    /// Whether OTP auto-fill is currently ready enough to permit background sync.
    pub background_sync_available: bool,
}

/// Which sync run to execute.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum SyncKind {
    Background,
    FetchAll,
}

/// How a sync run ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum SyncOutcome {
    Done,
    StoppedAtOtp,
    Rejected,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct SyncResult {
    pub outcome: SyncOutcome,
    pub fetched: u32,
    pub failed: u32,
}

/// Outcome of one incremental biometric backfill slice.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum BiometricStep {
    Done { fetched: u32 },
    More { fetched: u32 },
    Failed { problem: Problem, fetched: u32 },
}

/// How a biometric WorkManager run ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum BiometricRun {
    Done,
    Rerun { delay_secs: u64 },
    Retry,
    SignIn,
    GiveUp,
}

/// Summary of a biometric worker run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct BiometricRunEnd {
    pub outcome: BiometricRun,
    pub done: u32,
    pub total: u32,
}

/// How a tracked activity run is going or ended; durations in ms.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum ActivityRun {
    Running,
    Done { ms: i64 },
    Failed { ms: i64, problem: Problem },
    Cancelled { ms: i64 },
}

/// One tracked VTOP work run, shown in the app bar and recent-activity sheet.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ActivityEntry {
    pub id: u64,
    pub flow: String,
    pub label: String,
    pub started_at: i64,
    pub run: ActivityRun,
}

/// How an externally tracked run ended.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum TrackEnd {
    Done,
    Failed { problem: Problem },
    Cancelled,
}

// ---------------------------------------------------------------------------
// Docs & Mess Menu Today view types
// ---------------------------------------------------------------------------

/// Atomic Docs library snapshot carried in [`ShellView`].
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct DocsView {
    pub sort: DocSort,
    pub docs: Vec<Doc>,
    pub pending_downloads: Vec<PendingDownload>,
}

/// Mess sheet category, for its icon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum MessKind {
    Regular,
    Special,
    Veg,
}

/// One meal's dishes on a preview sample day.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct MealSample {
    pub meal: Meal,
    pub items: Vec<MessItem>,
}

/// One sheet of a mess menu file being imported.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct MessSheetPreview {
    pub name: String,
    pub kind: MessKind,
    pub days: i32,
    pub sample_day: i32,
    pub sample: Vec<MealSample>,
}

/// Why a file can't be saved as a table menu, or a warning before saving.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum MessIssue {
    NotAMenu,
    NotXlsx,
    Document,
    OldMonth { menu_month: i32 },
}

/// The existing menu being replaced.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct MessReplaces {
    pub month: Option<i32>,
}

/// Preview of an imported mess menu before saving.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct MessPreview {
    pub month: Option<i32>,
    pub year: i32,
    pub days: i32,
    pub sheets: Vec<MessSheetPreview>,
    pub suggested: u32,
    pub sample_today: bool,
    pub replaces: Option<MessReplaces>,
    pub issue: Option<MessIssue>,
}

/// Source of the active mess menu.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum MessSource {
    Table { menu: MessMenu, sheet: u32 },
    Document,
}

/// Where the active dated mess menu stands relative to today.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum MessPhase {
    Ready,
    EndsSoon { days_left: i32, last_day: i32 },
    Ended { menu_month: i32, remind: bool },
    NotStarted { starts_day: i32 },
}

/// The active mess menu state at a moment.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum MessToday {
    NoMenu,
    Unread {
        doc: Doc,
    },
    Set {
        doc: Doc,
        source: MessSource,
        phase: MessPhase,
    },
}

// ---------------------------------------------------------------------------
// Gmail BYOK view types (secrets redacted in Debug)
// ---------------------------------------------------------------------------

/// A Desktop-app OAuth client from Google Cloud's JSON.
#[derive(Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct GmailClient {
    pub id: String,
    pub secret: Option<String>,
    pub project: String,
}

impl fmt::Debug for GmailClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GmailClient")
            .field("project", &self.project)
            .field("has_secret", &self.secret.is_some())
            .finish_non_exhaustive()
    }
}

/// The connected Gmail account for OTP auto-fill.
#[derive(Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct GmailAccount {
    pub email: String,
    pub client: GmailClient,
    pub refresh_token: String,
    pub delete_after_reading: bool,
    /// When Google ends the grant (unix ms); 0 when unset.
    pub grant_ends_at_ms: i64,
    pub ended: bool,
    pub needs_reconnect: bool,
    pub days_left: Option<i64>,
}

impl fmt::Debug for GmailAccount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GmailAccount")
            .field("delete_after_reading", &self.delete_after_reading)
            .field("grant_ends_at_ms", &self.grant_ends_at_ms)
            .field("ended", &self.ended)
            .field("needs_reconnect", &self.needs_reconnect)
            .field("days_left", &self.days_left)
            .finish_non_exhaustive()
    }
}

/// An OTP code extracted from Gmail.
#[derive(Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct GmailOtp {
    pub code: String,
    pub message_id: String,
}

impl fmt::Debug for GmailOtp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GmailOtp").finish_non_exhaustive()
    }
}

/// Gmail OAuth grant handed to the server for offline sign-in.
#[derive(Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct GmailGrant {
    pub refresh_token: String,
    pub client_id: String,
    pub client_secret: Option<String>,
    pub delete_after_reading: bool,
}

impl fmt::Debug for GmailGrant {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GmailGrant")
            .field("delete_after_reading", &self.delete_after_reading)
            .field("has_secret", &self.client_secret.is_some())
            .finish_non_exhaustive()
    }
}

/// Gmail connection / OTP fetch failure.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Error))]
pub enum GmailError {
    Unreachable { reason: String },
    Offline { reason: String },
    BadFile { reason: String },
    BadJson { reason: String },
    WrongClientType { reason: String },
    BadClientId { reason: String },
    NoTokens { reason: String },
    NoScope { reason: String },
    NoEmail { reason: String },
    WrongAccount { reason: String },
    GmailOff { reason: String },
    NotConnected { reason: String },
    SignInRefused { code: String, reason: String },
    BadState { reason: String },
    Timeout { reason: String },
    Unauthorized { reason: String },
    Forbidden { status: String, reason: String },
    InvalidGrant { reason: String },
    InvalidClient { reason: String },
    Http { status: u16, reason: String },
    Ended { reason: String },
}

impl GmailError {
    pub fn id(&self) -> String {
        match self {
            Self::Unreachable { .. } => "unreachable".into(),
            Self::Offline { .. } => "offline".into(),
            Self::BadFile { .. } => "bad_file".into(),
            Self::BadJson { .. } => "bad_json".into(),
            Self::WrongClientType { .. } => "wrong_client_type".into(),
            Self::BadClientId { .. } => "bad_client_id".into(),
            Self::NoTokens { .. } => "no_tokens".into(),
            Self::NoScope { .. } => "no_scope".into(),
            Self::NoEmail { .. } => "no_email".into(),
            Self::WrongAccount { .. } => "wrong_account".into(),
            Self::GmailOff { .. } => "gmail_off".into(),
            Self::NotConnected { .. } => "not_connected".into(),
            Self::SignInRefused { code, .. } => code.clone(),
            Self::BadState { .. } => "bad_state".into(),
            Self::Timeout { .. } => "timeout".into(),
            Self::Unauthorized { .. } => "unauthorized".into(),
            Self::Forbidden { .. } => "forbidden".into(),
            Self::InvalidGrant { .. } => "invalid_grant".into(),
            Self::InvalidClient { .. } => "invalid_client".into(),
            Self::Http { status, .. } => format!("http_{status}"),
            Self::Ended { .. } => "ended".into(),
        }
    }

    pub fn unreachable() -> Self {
        Self::Unreachable {
            reason: "Couldn't reach Google. Check your connection.".into(),
        }
    }

    pub fn offline() -> Self {
        Self::Offline {
            reason: "Couldn't reach Google. Check your connection.".into(),
        }
    }

    pub fn ended() -> Self {
        Self::Ended {
            reason: "Google ended the Gmail connection (a project in Testing does this every 7 days). Reconnect it in Settings → OTP auto-fill.".into(),
        }
    }

    pub fn timeout() -> Self {
        Self::Timeout {
            reason: "Google sign-in took too long. Try again.".into(),
        }
    }

    pub fn sign_in_refused(error: &str) -> Self {
        let reason = if error == "access_denied" {
            "Google denied access. Is your college email a test user (step 4)?".into()
        } else {
            format!("Google sign-in failed: {error}.")
        };
        Self::SignInRefused {
            code: error.into(),
            reason,
        }
    }
}

impl fmt::Display for GmailError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let reason = match self {
            Self::Unreachable { reason }
            | Self::Offline { reason }
            | Self::BadFile { reason }
            | Self::BadJson { reason }
            | Self::WrongClientType { reason }
            | Self::BadClientId { reason }
            | Self::NoTokens { reason }
            | Self::NoScope { reason }
            | Self::NoEmail { reason }
            | Self::WrongAccount { reason }
            | Self::GmailOff { reason }
            | Self::NotConnected { reason }
            | Self::SignInRefused { reason, .. }
            | Self::BadState { reason }
            | Self::Timeout { reason }
            | Self::Unauthorized { reason }
            | Self::Forbidden { reason, .. }
            | Self::InvalidGrant { reason }
            | Self::InvalidClient { reason }
            | Self::Http { reason, .. }
            | Self::Ended { reason } => reason,
        };
        f.write_str(reason)
    }
}

impl std::error::Error for GmailError {}

// ---------------------------------------------------------------------------
// Mail forwarding view types
// ---------------------------------------------------------------------------

/// VTOP's OTP sender used in Gmail forwarding filters.
pub const VTOP_OTP_SENDER: &str = "noreply.sdc@vitap.ac.in";

/// Whose Gmail asked to forward, as far as the app can tell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum ConfirmFrom {
    CollegeInbox,
    OwnOther,
    Unknown,
    NotSaid,
}

/// What Gmail's confirmation mail offers.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum ConfirmBy {
    Code { code: String },
    Link { link: String },
    CodeAndLink { code: String, link: String },
    Neither,
}

/// Gmail's "confirm forwarding" mail.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct GmailConfirmation {
    pub confirm_by: ConfirmBy,
    pub requester: Option<String>,
    pub sent_at: i64,
    pub from: ConfirmFrom,
}

/// How far mail forwarding's setup has progressed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum ForwardingReadiness {
    Off,
    NeedsConfirmation,
    NeedsFilter,
    Ready,
}

/// What forwarding at a given [`ForwardingReadiness`] can be used for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ForwardingUses {
    pub usable_for_autofill: bool,
    pub ready_for_sync: bool,
}

impl ForwardingReadiness {
    pub const fn uses(self) -> ForwardingUses {
        ForwardingUses {
            usable_for_autofill: !matches!(self, Self::Off),
            ready_for_sync: matches!(self, Self::NeedsFilter | Self::Ready),
        }
    }
}

/// Step of the Gmail forwarding setup flow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum SetupStep {
    AddAddress,
    Confirm,
    Filter,
    Rejoining,
}

/// Advisory hint shown on an active forwarding address.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum ForwardingHint {
    TypedOtp { at: i64 },
}

/// This phone's mail-forwarding address and setup state.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum Forwarding {
    Off {
        sender: String,
        readiness: ForwardingReadiness,
        uses: ForwardingUses,
    },
    Waiting {
        address: String,
        sender: String,
        confirmation: Option<GmailConfirmation>,
        last_mail_at: Option<i64>,
        readiness: ForwardingReadiness,
        uses: ForwardingUses,
        step: SetupStep,
        college_mail: Option<String>,
    },
    On {
        address: String,
        sender: String,
        last_otp_at: Option<i64>,
        last_mail_at: Option<i64>,
        readiness: ForwardingReadiness,
        uses: ForwardingUses,
        hint: Option<ForwardingHint>,
        confirmation: Option<GmailConfirmation>,
        college_mail: Option<String>,
    },
}

#[cfg_attr(feature = "uniffi", uniffi::export)]
impl Forwarding {
    /// What forwarding is good for now (OTP auto-fill, background sync).
    pub fn uses(&self) -> ForwardingUses {
        match self {
            Self::Off { uses, .. } | Self::Waiting { uses, .. } | Self::On { uses, .. } => *uses,
        }
    }

    /// Unix seconds of the latest forwarded mail of either kind.
    pub fn last_mail_at(&self) -> Option<i64> {
        match self {
            Self::Off { .. } => None,
            Self::Waiting { last_mail_at, .. } | Self::On { last_mail_at, .. } => *last_mail_at,
        }
    }

    /// The address the sheet watches for Gmail's mail: while waiting, and not while rejoining,
    /// where the server doesn't know this phone on the address yet.
    pub fn watched_address(&self) -> Option<String> {
        match self {
            Self::Waiting { address, step, .. } if *step != SetupStep::Rejoining => {
                Some(address.clone())
            }
            _ => None,
        }
    }

    /// Whether coming back to the sheet is worth a quiet check: Gmail's mail awaited, a newer
    /// confirmation, or a typed-OTP hint shown.
    pub fn worth_quiet_check(&self) -> bool {
        match self {
            Self::On {
                hint, confirmation, ..
            } => hint.is_some() || confirmation.is_some(),
            _ => self.watched_address().is_some(),
        }
    }
}

impl Default for Forwarding {
    fn default() -> Self {
        Self::Off {
            sender: VTOP_OTP_SENDER.to_owned(),
            readiness: ForwardingReadiness::Off,
            uses: ForwardingReadiness::Off.uses(),
        }
    }
}

/// An action the student starts on mail forwarding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum ForwardingOp {
    Setup,
    Check,
    MarkDone,
    Confirm,
    IgnoreConfirm,
    Dismiss,
    TurnOff,
    Delete,
}

#[cfg_attr(feature = "uniffi", uniffi::export)]
impl ForwardingOp {
    /// Names its flow, `forwarding.<tag>`.
    pub fn tag(&self) -> String {
        match self {
            Self::Setup => "setup",
            Self::Check => "check",
            Self::MarkDone => "done",
            Self::Confirm => "confirm",
            Self::IgnoreConfirm => "ignore",
            Self::Dismiss => "dismiss",
            Self::TurnOff => "off",
            Self::Delete => "delete",
        }
        .to_owned()
    }

    pub fn local(&self) -> bool {
        matches!(
            self,
            Self::MarkDone | Self::Confirm | Self::IgnoreConfirm | Self::Dismiss
        )
    }
}

/// Atomic mail-forwarding view carried in [`ShellView`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ForwardingView {
    pub status: Forwarding,
    pub busy: Option<ForwardingOp>,
}

// ---------------------------------------------------------------------------
// Server account, Connected apps, Live topics & Proof view types
// ---------------------------------------------------------------------------

/// Live server subscription topics.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum LiveTopic {
    Account,
    MailInbox,
    SessionRequests,
    SignIns,
}

/// Why a live subscription failed.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum LiveError {
    Transient,
    NoIdentity { message: String },
    Stopped { message: String },
}

/// A live subscription failure surfaced in [`ShellView::live_problems`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct LiveProblem {
    pub topic: LiveTopic,
    pub problem: Problem,
}

/// Network capabilities checked before starting a background TLSNotary account proof.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ProofConnectivity {
    pub unmetered: bool,
    pub validated: bool,
    pub cellular: bool,
}

impl ProofConnectivity {
    /// Unmetered networks always qualify; validated non-cellular networks qualify; validated
    /// cellular networks qualify only when `allow_cellular` (`ProofOnCellular`) is enabled.
    pub const fn allows_proof(self, allow_cellular: bool) -> bool {
        self.unmetered || (self.validated && (!self.cellular || allow_cellular))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ServerSignIn {
    pub at: i64,
    pub by_server: bool,
    pub outcome: SignInOutcome,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum SignInOutcome {
    SignedIn,
    Failed { reason: Option<String> },
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct LinkedPhone {
    pub id: String,
    pub label: Option<String>,
    pub added_at: i64,
    pub seen_at: i64,
    pub this_phone: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct VaultOptions {
    pub always_use_vault: bool,
    pub phone_wait_secs: u32,
    pub vault_ttl_secs: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct MailPhone {
    pub id: String,
    pub label: Option<String>,
    pub added_at: i64,
    pub seen_at: i64,
    pub this_phone: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum ServerDevice {
    Unregistered {
        label: String,
    },
    Registered {
        id: String,
        label: String,
        push_token: bool,
        registered_at: Option<i64>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum SessionSource {
    Phone,
    Server,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum ServerSession {
    None,
    Saved { at: i64, by: SessionSource },
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct SavedVault {
    pub at: i64,
    pub expires_at: Option<i64>,
    pub gmail: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum ServerStorage {
    Off,
    SessionOnly {
        session: ServerSession,
    },
    OfflineSignIn {
        session: ServerSession,
        vault: SavedVault,
        options: VaultOptions,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum ServerLink {
    Unlinked,
    Linked { phones: Vec<LinkedPhone> },
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ServerAccount {
    pub registration_number: String,
    pub created_at: Option<i64>,
    pub semester_id: Option<String>,
    pub link: ServerLink,
    pub storage: ServerStorage,
    pub forwarding: bool,
    pub credentials_rejected_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct SessionRequest {
    pub request_id: String,
    pub asked_at: Option<i64>,
    pub expires_at: i64,
    pub want_credentials: bool,
    pub asker: Option<HandoverAsker>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct KeyUse {
    pub at: i64,
    pub via: KeyKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct AccessKey {
    pub id: String,
    pub label: String,
    pub kind: KeyKind,
    pub outings: bool,
    pub session: bool,
    pub created_at: i64,
    pub last_used_at: Option<i64>,
    pub uses: Vec<KeyUse>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum KeyOwner {
    Phone {
        id: String,
        label: Option<String>,
        seen_at: i64,
    },
    Unlinked,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct KeyPhone {
    pub owner: KeyOwner,
    pub keys: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum ServerPush {
    Token,
    NoToken,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ConnectedApps {
    pub linked: bool,
    pub keys: Vec<AccessKey>,
    pub elsewhere: Vec<KeyPhone>,
    pub storage: ServerStorage,
    pub semester_id: Option<String>,
    pub push: ServerPush,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct PairApp {
    pub name: String,
    pub host: String,
}

/// Newly created access key (`key` is shown once and redacted in `Debug`).
#[derive(Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NewKey {
    pub id: String,
    pub key: String,
    pub mcp_url: String,
}

impl fmt::Debug for NewKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NewKey")
            .field("id", &self.id)
            .field("key", &REDACTED)
            .field("mcp_url", &self.mcp_url)
            .finish()
    }
}

/// A page of [`Core::fetch_pages`], and why it was not fetched.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct PageFetched {
    pub name: String,
    pub error: Option<CoreError>,
}

// ---------------------------------------------------------------------------
// Guides, Web, VTOP Recent & Developer config view types
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Error))]
pub enum GuideError {
    Unreachable,
    NeedsUpdate,
}

impl fmt::Display for GuideError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Unreachable => "guide unreachable",
            Self::NeedsUpdate => "guide needs a newer app",
        })
    }
}

impl std::error::Error for GuideError {}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct GuideSection {
    pub title: String,
    pub items: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct GuideRelease {
    pub version: String,
    pub summary: String,
    pub sections: Vec<GuideSection>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct UpdatesGuide {
    pub releases: Vec<GuideRelease>,
    pub features: Vec<GuideSection>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct GuideNote {
    pub icon: String,
    pub tone: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct GuidePage {
    pub title: String,
    pub body: String,
    pub note: Option<GuideNote>,
    pub shot: Option<String>,
    pub caption: Option<String>,
}

/// Signed-in URLs for the in-app VTOP WebView.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct WebSession {
    pub base_url: String,
    pub start_url: String,
}

/// A recently opened in-app VTOP sidebar page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct VtopRecentPage {
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub section: String,
}

/// Launch-time client tuning configuration.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct DevConfig {
    pub session_reuse_minutes: u32,
    pub request_timeout_s: u32,
    pub debuggable: bool,
    pub clock_shift_min: i64,
}

/// Which cached pages to clear in Developer settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum CacheScope {
    Semester,
    All,
}

// ---------------------------------------------------------------------------
// Now, Widgets & Assistant view types
// ---------------------------------------------------------------------------

#[expect(
    clippy::large_enum_variant,
    reason = "built once per answer, crosses UniFFI by value"
)]
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum ClassUp {
    NoTimetable,
    NoneAhead,
    Up {
        day: i32,
        slot: ClassSlot,
        on_now: bool,
        classes: Vec<ClassSlot>,
    },
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NowPaper {
    pub exam: String,
    pub paper: ScheduledPaper,
    pub day: i32,
    pub end: Option<i32>,
    pub start_ms: Option<i64>,
    pub end_ms: Option<i64>,
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ExamNow {
    pub paper: NowPaper,
    pub from_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ClassAdvice {
    pub text: String,
    pub danger: bool,
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct LiveClass {
    pub slot: ClassSlot,
    pub on_now: bool,
    pub then: Option<ClassSlot>,
    pub from_ms: i64,
    pub to_ms: i64,
    pub advice: Option<ClassAdvice>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct MealNow {
    pub meal: Meal,
    pub day: i32,
    pub started: bool,
    pub windows: Vec<MealWindow>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NowTab {
    Exams,
    Meal { meal: Meal },
    Menu,
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct Now {
    pub today: i32,
    pub minute: i32,
    pub class_up: ClassUp,
    pub live_class: Option<LiveClass>,
    pub exam_now: Option<ExamNow>,
    pub papers_ahead: Option<Vec<NowPaper>>,
    pub meal: MealNow,
    pub tab: NowTab,
    pub quiet: Option<String>,
    pub wake_at_ms: Option<i64>,
}

#[expect(
    clippy::large_enum_variant,
    reason = "a few per look, crosses UniFFI by value"
)]
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum OutingUpdate {
    Show { key: String, request: OutingRequest },
    Hide { key: String },
}

/// Request from Android Assistant app functions.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum AssistantAsk {
    NextClass,
    Classes {
        days_from_today: i32,
    },
    Attendance,
    AttendancePlan,
    Exams {
        include_past: bool,
    },
    Marks,
    Grades,
    Outings,
    Calendar {
        from_days_from_today: i32,
        days: i32,
    },
    MessMenu {
        tables: Vec<MessTable>,
        name: String,
        days_from_today: i32,
    },
}

/// Which home-screen Glance widget is reading cached data.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum WidgetKind {
    Timetable,
    Attendance,
    Exams,
    Mess,
}

/// Cached widget snapshot returned by [`Query::Widget`].
#[expect(
    clippy::large_enum_variant,
    reason = "single snapshot per widget update, crosses UniFFI by value"
)]
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum WidgetData {
    Timetable { now: Now },
    Attendance { attendance: Option<Attendance> },
    Exams { now: Now },
    Mess { today: MessToday, now: Now },
}

// ---------------------------------------------------------------------------
// Core 4-Verb Contract: ShellView, PageRequest / PageContent / PageSnapshot
// ---------------------------------------------------------------------------

/// Atomic app-wide snapshot pushed in strict monotonic `version` order via `Core::watch_shell`.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ShellView {
    pub version: u64,
    pub phase: AppPhase,
    pub account: AccountStatus,
    pub settings: Settings,
    pub semesters: SemesterState,
    pub sync_health: SyncHealthView,
    pub fetch_all_running: bool,
    pub activity: Vec<ActivityEntry>,
    pub unseen_changes: u32,
    pub prompt: Option<Prompt>,
    pub docs: DocsView,
    pub gmail: Option<GmailAccount>,
    pub forwarding: ForwardingView,
    pub live_problems: Vec<LiveProblem>,
    pub background_problem: Option<Problem>,
}

impl Default for ShellView {
    fn default() -> Self {
        Self {
            version: 0,
            phase: AppPhase::Booting,
            account: AccountStatus::SignedOut,
            settings: Settings::default(),
            semesters: SemesterState::None,
            sync_health: SyncHealthView::default(),
            fetch_all_running: false,
            activity: Vec::new(),
            unseen_changes: 0,
            prompt: None,
            docs: DocsView::default(),
            gmail: None,
            forwarding: ForwardingView::default(),
            live_problems: Vec::new(),
            background_problem: None,
        }
    }
}

/// Structured page descriptor for all 14 watched VTOP pages.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum PageRequest {
    Attendance,
    AttendanceDetail {
        course_key: String,
    },
    Timetable,
    Calendar {
        semester_id: String,
    },
    Marks {
        semester_id: String,
    },
    Exams {
        semester_id: String,
    },
    Grades {
        semester_id: String,
    },
    GradeHistory,
    Profile,
    GeneralOuting,
    WeekendOuting,
    Biometric {
        epoch_day: i32,
    },
    CoursePage,
    CoursePageCourse {
        course_id: String,
        class_id: Option<String>,
        match_timetable: bool,
    },
}

impl PageRequest {
    pub const fn page_id(&self) -> PageId {
        match self {
            Self::Attendance => PageId::Attendance,
            Self::AttendanceDetail { .. } => PageId::AttendanceDetail,
            Self::Timetable => PageId::Timetable,
            Self::Calendar { .. } => PageId::Calendar,
            Self::Marks { .. } => PageId::Marks,
            Self::Exams { .. } => PageId::Exams,
            Self::Grades { .. } => PageId::Grades,
            Self::GradeHistory => PageId::GradeHistory,
            Self::Profile => PageId::Profile,
            Self::GeneralOuting => PageId::GeneralOuting,
            Self::WeekendOuting => PageId::WeekendOuting,
            Self::Biometric { .. } => PageId::Biometric,
            Self::CoursePage => PageId::CoursePage,
            Self::CoursePageCourse { .. } => PageId::CoursePageCourse,
        }
    }

    /// Canonical queue item key matching `page_watch::ROWS`.
    pub fn item_key(&self) -> String {
        match self {
            Self::Attendance
            | Self::Timetable
            | Self::GradeHistory
            | Self::Profile
            | Self::CoursePage => String::new(),
            Self::AttendanceDetail { course_key } => course_key.clone(),
            Self::Calendar { semester_id }
            | Self::Marks { semester_id }
            | Self::Exams { semester_id }
            | Self::Grades { semester_id } => semester_id.clone(),
            Self::GeneralOuting => "general".to_owned(),
            Self::WeekendOuting => "weekend".to_owned(),
            Self::Biometric { epoch_day } => epoch_day.to_string(),
            Self::CoursePageCourse {
                course_id,
                class_id,
                match_timetable,
            } => format!(
                "{course_id}/{}/{}",
                class_id.as_deref().unwrap_or_default(),
                u8::from(*match_timetable),
            ),
        }
    }
}

/// Ready-to-draw payload for any of the 14 watched VTOP pages.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum PageContent {
    Attendance { data: Attendance },
    AttendanceDetail { data: AttendanceDetail },
    Timetable { data: Timetable },
    Calendar { data: AcademicCalendar },
    Marks { data: Marks },
    Exams { data: Exams },
    Grades { data: Grades },
    GradeHistory { data: GradeHistory },
    Profile { data: Profile },
    GeneralOuting { data: GeneralOuting },
    WeekendOuting { data: WeekendOuting },
    Biometric { data: BiometricDay },
    CoursePage { data: CoursePage },
    CoursePageCourse { data: CourseView },
}

impl PageContent {
    pub const fn page_id(&self) -> PageId {
        match self {
            Self::Attendance { .. } => PageId::Attendance,
            Self::AttendanceDetail { .. } => PageId::AttendanceDetail,
            Self::Timetable { .. } => PageId::Timetable,
            Self::Calendar { .. } => PageId::Calendar,
            Self::Marks { .. } => PageId::Marks,
            Self::Exams { .. } => PageId::Exams,
            Self::Grades { .. } => PageId::Grades,
            Self::GradeHistory { .. } => PageId::GradeHistory,
            Self::Profile { .. } => PageId::Profile,
            Self::GeneralOuting { .. } => PageId::GeneralOuting,
            Self::WeekendOuting { .. } => PageId::WeekendOuting,
            Self::Biometric { .. } => PageId::Biometric,
            Self::CoursePage { .. } => PageId::CoursePage,
            Self::CoursePageCourse { .. } => PageId::CoursePageCourse,
        }
    }

    pub const fn updated_at(&self) -> i64 {
        match self {
            Self::Attendance { data } => data.updated_at,
            Self::AttendanceDetail { data } => data.updated_at,
            Self::Timetable { data } => data.updated_at,
            Self::Calendar { data } => data.updated_at,
            Self::Marks { data } => data.updated_at,
            Self::Exams { data } => data.updated_at,
            Self::Grades { data } => data.updated_at,
            Self::GradeHistory { data } => data.updated_at,
            Self::Profile { data } => data.updated_at,
            Self::GeneralOuting { data } => data.updated_at,
            Self::WeekendOuting { data } => data.updated_at,
            Self::Biometric { data } => data.updated_at,
            Self::CoursePage { data } => data.updated_at,
            Self::CoursePageCourse { data } => data.updated_at,
        }
    }
}

/// Delta-aware page update pushed via `Core::watch_page`.
///
/// `content` is `Some` when `updated_at` changes (or on first ready delivery), and `None` on
/// status/activity-only transitions (`Idle` <-> `Refreshing` <-> `Stale`).
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct PageSnapshot {
    pub status: PageStatus,
    pub content: Option<PageContent>,
}

impl PageSnapshot {
    pub fn status_only(status: PageStatus) -> Self {
        Self {
            status,
            content: None,
        }
    }

    pub fn with_content(status: PageStatus, content: PageContent) -> Self {
        Self {
            status,
            content: Some(content),
        }
    }
}

// ---------------------------------------------------------------------------
// Core 4-Verb Contract: Command & CommandReply
// ---------------------------------------------------------------------------

/// Single traced chokepoint for every mutation and async flow via `Core::send`.
#[derive(Clone, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum Command {
    // --- Auth, Session & Onboarding ---
    SignIn {
        username: String,
        password: String,
    },
    SignOut {
        everywhere: bool,
    },
    EnsureFreshSession {
        max_age_secs: u64,
    },
    CompleteOnboarding,
    SetPasswordRejectedOnServer,
    ForgetStudent,

    // --- Unified Prompt ---
    ReplyPrompt {
        id: u64,
        reply: PromptReply,
    },
    DismissPrompt {
        id: u64,
    },

    // --- Settings & Semesters ---
    ApplySetting {
        change: SettingChange,
    },
    RefreshSemesters {
        trigger: String,
    },
    PickSemester {
        id: String,
    },

    // --- Pages & Batch Fetch ---
    RefreshPage {
        request: PageRequest,
        trigger: String,
        user_initiated: bool,
    },
    FetchGradeDetails {
        semester_id: String,
        course_id: String,
    },
    FetchBiometricRange {
        from_day: i32,
        to_day: i32,
    },
    FetchPagesBatch {
        pages: Vec<String>,
    },

    // --- Outing Writes ---
    ApplyGeneralOuting {
        form: GeneralOutingForm,
    },
    ApplyWeekendOuting {
        form: WeekendOutingForm,
    },
    CancelOuting {
        kind: OutingKind,
        cancel_id: String,
    },

    // --- Downloads ---
    CourseFileLink {
        path: String,
    },
    CoursePlanLink {
        class_id: String,
    },
    OutingPassLink {
        kind: OutingKind,
        pass_id: String,
    },

    // --- Sync, Sweep, Biometric Backfill, Activity & Cancel ---
    RunSync {
        kind: SyncKind,
        page_timeout_ms: Option<u64>,
    },
    RefreshHistories {
        src: String,
        semester: Option<String>,
        keys: Vec<String>,
    },
    BiometricStep {
        semester_id: String,
        budget_ms: u64,
    },
    SetSyncHealth {
        health: SyncHealth,
    },
    ResumeSyncHealthIf {
        cleared: SyncResume,
    },
    CancelFetches,
    TrackStart {
        label: String,
    },
    TrackEnd {
        id: u64,
        how: TrackEnd,
    },

    // --- Change Inbox ---
    MarkChangesSeen,
    MarkPageSeen {
        kind: ChangeKind,
    },
    MarkChangesNotified {
        at_ms: i64,
    },
    ClearChanges,

    // --- Route, Consent, Regno, Proof, Push & Handover ---
    SetRoute {
        route: Route,
    },
    RememberCookieConsent {
        kind: CookieKind,
    },
    ForgetCookieConsent {
        kind: CookieKind,
    },
    ResetCookieConsent,
    AskRegnoSharing {
        ask: RegnoAsk,
    },
    SetRegnoSharing {
        answer: RegnoAnswer,
    },
    ProveInBackground {
        network: ProofConnectivity,
    },
    SetPushToken {
        token: String,
    },
    HandoverEvent {
        event: HandoverEvent,
    },
    AnswerHandover {
        request_id: String,
        attempt: u64,
    },

    // --- Mail Forwarding ---
    SetupForwarding,
    CheckForwarding,
    MarkForwardingDone,
    OpenedForwardingConfirm,
    IgnoreForwardingConfirm,
    DismissForwardingHint,
    NoteTypedOtp {
        at_secs: i64,
    },
    TurnOffForwarding,
    DeleteForwardingEverywhere,
    KeepForwarding,
    LeaveOldForwarding,
    RemoveForwardingPhone {
        id: String,
    },

    // --- Connected Apps, Keys & Server Account ---
    LinkPhone,
    RemovePhone {
        id: String,
    },
    CreateKey {
        outings: bool,
        pair_code: Option<String>,
        name: Option<String>,
    },
    RenameKey {
        id: String,
        name: String,
    },
    RevokeKey {
        id: String,
    },
    MoveKeys {
        from_phone_id: Option<String>,
    },
    SetKeyOutings {
        id: String,
        outings: bool,
    },
    SetKeySession {
        id: String,
        session: bool,
    },
    SendServerSemester,
    SetServerStorage {
        enabled: bool,
    },
    SetVaultOptions {
        options: VaultOptions,
    },
    SaveServerPassword {
        gmail: Option<GmailGrant>,
    },
    ResendServerPassword {
        gmail: Option<GmailGrant>,
    },
    ForgetServerPassword,
    ClearServerSession,
    ClearServerSignIns,
    DeleteServerDevice,
    DeleteServerAccount,

    // --- Gmail ---
    GmailConnect {
        client: GmailClient,
        regno: String,
    },
    GmailDisconnect,
    GmailSetDeleteAfterReading {
        on: bool,
    },

    // --- Docs, Downloads, Mess Menu & VTOP Recent ---
    DocsSetSort {
        sort: DocSort,
    },
    DocAdd {
        doc: Doc,
    },
    DocRename {
        id: String,
        name: String,
    },
    DocRemove {
        id: String,
    },
    DocSetMessMenu {
        id: String,
        on: bool,
    },
    DocOpened {
        id: String,
        now_ms: i64,
    },
    DocSaveView {
        id: String,
        page: i32,
        zoom: f64,
    },
    DocsRemap {
        moves: HashMap<String, String>,
    },
    DocsReplaceAll {
        docs: Vec<Doc>,
    },
    DocsReconcile {
        files: Vec<FolderFile>,
        now_ms: i64,
    },
    DocsDownloadStarted {
        id: i64,
        source: String,
        name: String,
    },
    DocsDownloadFinished {
        id: i64,
    },
    DownloadsImport {
        files: Vec<StoredSavedFile>,
    },
    DownloadsSaved {
        name: String,
        uri: String,
        mime: String,
    },
    MessMenuUse {
        doc_id: String,
        tables: Option<Vec<MessTable>>,
        sheet: Option<String>,
    },
    MessSnooze {
        at_ms: i64,
    },
    VtopVisited {
        page: VtopRecentPage,
    },

    // --- Developer ---
    DevClearSession,
    DevSetAccount {
        username: String,
        password: String,
    },
    DevClearCache {
        scope: CacheScope,
    },
    DevResetSemester,
    DevClearAttendance,
    DevDropLatestHistory,
    DevSimulateChanges,
    DevSetForwardingServer {
        url: Option<String>,
    },
    SaveActivityHistory {
        since_ms: i64,
    },
}

impl Command {
    /// Stable span/log name for this command variant.
    pub const fn name(&self) -> &'static str {
        match self {
            Self::SignIn { .. } => "sign_in",
            Self::SignOut { .. } => "sign_out",
            Self::EnsureFreshSession { .. } => "ensure_fresh_session",
            Self::CompleteOnboarding => "complete_onboarding",
            Self::SetPasswordRejectedOnServer => "password_rejected_on_server",
            Self::ForgetStudent => "forget_student",
            Self::ReplyPrompt { .. } => "reply_prompt",
            Self::DismissPrompt { .. } => "dismiss_prompt",
            Self::ApplySetting { .. } => "apply_setting",
            Self::RefreshSemesters { .. } => "refresh_semesters",
            Self::PickSemester { .. } => "pick_semester",
            Self::RefreshPage { .. } => "refresh_page",
            Self::FetchGradeDetails { .. } => "fetch_grade_details",
            Self::FetchBiometricRange { .. } => "fetch_biometric_range",
            Self::FetchPagesBatch { .. } => "fetch_pages_batch",
            Self::ApplyGeneralOuting { .. } => "apply_general_outing",
            Self::ApplyWeekendOuting { .. } => "apply_weekend_outing",
            Self::CancelOuting { .. } => "cancel_outing",
            Self::CourseFileLink { .. } => "course_file_link",
            Self::CoursePlanLink { .. } => "course_plan_link",
            Self::OutingPassLink { .. } => "outing_pass_link",
            Self::RunSync { .. } => "run_sync",
            Self::RefreshHistories { .. } => "refresh_histories",
            Self::BiometricStep { .. } => "biometric_step",
            Self::SetSyncHealth { .. } => "set_sync_health",
            Self::ResumeSyncHealthIf { .. } => "resume_sync_health_if",
            Self::CancelFetches => "cancel_fetches",
            Self::TrackStart { .. } => "track_start",
            Self::TrackEnd { .. } => "track_end",
            Self::MarkChangesSeen => "mark_changes_seen",
            Self::MarkPageSeen { .. } => "mark_page_seen",
            Self::MarkChangesNotified { .. } => "mark_changes_notified",
            Self::ClearChanges => "clear_changes",
            Self::SetRoute { .. } => "set_route",
            Self::RememberCookieConsent { .. } => "remember_cookie_consent",
            Self::ForgetCookieConsent { .. } => "forget_cookie_consent",
            Self::ResetCookieConsent => "reset_cookie_consent",
            Self::AskRegnoSharing { .. } => "ask_regno_sharing",
            Self::SetRegnoSharing { .. } => "set_regno_sharing",
            Self::ProveInBackground { .. } => "prove_in_background",
            Self::SetPushToken { .. } => "set_push_token",
            Self::HandoverEvent { .. } => "handover_event",
            Self::AnswerHandover { .. } => "answer_handover",
            Self::SetupForwarding => "setup_forwarding",
            Self::CheckForwarding => "check_forwarding",
            Self::MarkForwardingDone => "mark_forwarding_done",
            Self::OpenedForwardingConfirm => "opened_forwarding_confirm",
            Self::IgnoreForwardingConfirm => "ignore_forwarding_confirm",
            Self::DismissForwardingHint => "dismiss_forwarding_hint",
            Self::NoteTypedOtp { .. } => "note_typed_otp",
            Self::TurnOffForwarding => "turn_off_forwarding",
            Self::DeleteForwardingEverywhere => "delete_forwarding_everywhere",
            Self::KeepForwarding => "keep_forwarding",
            Self::LeaveOldForwarding => "leave_old_forwarding",
            Self::RemoveForwardingPhone { .. } => "remove_forwarding_phone",
            Self::LinkPhone => "link_phone",
            Self::RemovePhone { .. } => "remove_phone",
            Self::CreateKey { .. } => "create_key",
            Self::RenameKey { .. } => "rename_key",
            Self::RevokeKey { .. } => "revoke_key",
            Self::MoveKeys { .. } => "move_keys",
            Self::SetKeyOutings { .. } => "set_key_outings",
            Self::SetKeySession { .. } => "set_key_session",
            Self::SendServerSemester => "send_server_semester",
            Self::SetServerStorage { .. } => "set_server_storage",
            Self::SetVaultOptions { .. } => "set_vault_options",
            Self::SaveServerPassword { .. } => "save_server_password",
            Self::ResendServerPassword { .. } => "resend_server_password",
            Self::ForgetServerPassword => "forget_server_password",
            Self::ClearServerSession => "clear_server_session",
            Self::ClearServerSignIns => "clear_server_sign_ins",
            Self::DeleteServerDevice => "delete_server_device",
            Self::DeleteServerAccount => "delete_server_account",
            Self::GmailConnect { .. } => "gmail_connect",
            Self::GmailDisconnect => "gmail_disconnect",
            Self::GmailSetDeleteAfterReading { .. } => "gmail_set_delete_after_reading",
            Self::DocsSetSort { .. } => "docs_set_sort",
            Self::DocAdd { .. } => "doc_add",
            Self::DocRename { .. } => "doc_rename",
            Self::DocRemove { .. } => "doc_remove",
            Self::DocSetMessMenu { .. } => "doc_set_mess_menu",
            Self::DocOpened { .. } => "doc_opened",
            Self::DocSaveView { .. } => "doc_save_view",
            Self::DocsRemap { .. } => "docs_remap",
            Self::DocsReplaceAll { .. } => "docs_replace_all",
            Self::DocsReconcile { .. } => "docs_reconcile",
            Self::DocsDownloadStarted { .. } => "docs_download_started",
            Self::DocsDownloadFinished { .. } => "docs_download_finished",
            Self::DownloadsImport { .. } => "downloads_import",
            Self::DownloadsSaved { .. } => "downloads_saved",
            Self::MessMenuUse { .. } => "mess_menu_use",
            Self::MessSnooze { .. } => "mess_snooze",
            Self::VtopVisited { .. } => "vtop_visited",
            Self::DevClearSession => "dev_clear_session",
            Self::DevSetAccount { .. } => "dev_set_account",
            Self::DevClearCache { .. } => "dev_clear_cache",
            Self::DevResetSemester => "dev_reset_semester",
            Self::DevClearAttendance => "dev_clear_attendance",
            Self::DevDropLatestHistory => "dev_drop_latest_history",
            Self::DevSimulateChanges => "dev_simulate_changes",
            Self::DevSetForwardingServer { .. } => "dev_set_forwarding_server",
            Self::SaveActivityHistory { .. } => "save_activity_history",
        }
    }
}

impl fmt::Debug for Command {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SignIn { username, .. } => f
                .debug_struct("SignIn")
                .field("username", username)
                .field("password", &REDACTED)
                .finish(),
            Self::DevSetAccount { username, .. } => f
                .debug_struct("DevSetAccount")
                .field("username", username)
                .field("password", &REDACTED)
                .finish(),
            Self::SetPushToken { .. } => f
                .debug_struct("SetPushToken")
                .field("token", &REDACTED)
                .finish(),
            Self::CreateKey {
                outings,
                pair_code,
                name,
            } => f
                .debug_struct("CreateKey")
                .field("outings", outings)
                .field("has_pair_code", &pair_code.is_some())
                .field("name", name)
                .finish(),
            Self::ReplyPrompt { id, reply } => f
                .debug_struct("ReplyPrompt")
                .field("id", id)
                .field("reply", reply)
                .finish(),
            other => f
                .debug_struct("Command")
                .field("name", &other.name())
                .finish(),
        }
    }
}

/// Typed reply returned by `Core::send`.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum CommandReply {
    Ack,
    Bool { value: bool },
    Count { value: u32 },
    TrackId { id: u64 },
    SignIn { outcome: SignIn },
    Settings { settings: Settings },
    GradeDetails { details: GradeDetails },
    BiometricRange { days: Vec<BiometricDay> },
    PagesBatch { pages: Vec<PageFetched> },
    Outing { result: OutingResult },
    FileLink { link: FileLink },
    Sync { result: SyncResult },
    Keys { keys: Vec<String> },
    BiometricStep { step: BiometricStep },
    SyncHealth { view: SyncHealthView },
    RouteStatus { status: RouteStatus },
    RegnoSharing { sharing: RegnoSharing },
    HandoverEffects { effects: Vec<HandoverEffect> },
    Forwarding { status: Forwarding },
    NewKey { key: NewKey },
    GmailAccount { account: GmailAccount },
    OptionalGmailAccount { account: Option<GmailAccount> },
    Docs { docs: Vec<Doc> },
    RemovedDoc { doc: Option<Doc> },
    DocReconcile { reconcile: DocReconcile },
    VtopRecent { pages: Vec<VtopRecentPage> },
}

// ---------------------------------------------------------------------------
// Core 4-Verb Contract: Query & QueryResult
// ---------------------------------------------------------------------------

/// Sub-queries for [`Query::Changes`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum ChangesQuery {
    All,
    ToNotify,
    UnseenIds,
}

/// Result payload for [`Query::Changes`].
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum ChangesResult {
    /// Named `Changes`, not `List`: the Kotlin variant would shadow `List`.
    Changes {
        changes: Vec<Change>,
    },
    Batch {
        batch: NotificationBatch,
    },
    UnseenIds {
        ids: Vec<String>,
    },
}

/// Sub-queries for [`Query::CourseDetail`]: derived and cached detail views.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum CourseDetailQuery {
    AttendanceOutlook,
    MismatchedHistories,
    TimetableDays {
        from_day: i32,
        count: i32,
    },
    NextClasses {
        now_unix: i64,
        utc_offset_minutes: i32,
    },
    GradeDetails {
        semester_id: String,
        course_id: String,
    },
    PlannerCourses,
    BiometricRange {
        from_day: i32,
        to_day: i32,
    },
    BiometricRefetch {
        day: i32,
    },
}

/// Result payload for [`Query::CourseDetail`].
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum CourseDetailResult {
    AttendanceOutlook { outlooks: Vec<CourseOutlook> },
    Keys { keys: Vec<String> },
    TimetableDays { days: Vec<TimetableDay> },
    NextClasses { classes: Vec<NextClass> },
    GradeDetails { details: Option<GradeDetails> },
    PlannerCourses { courses: Vec<PlanCourse> },
    BiometricRange { days: Vec<BiometricDay> },
    Bool { value: bool },
}

/// Sub-queries for [`Query::ServerView`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum ServerQuery {
    Account,
    ConnectedApps,
    SignIns,
    Device,
    ForwardingPhones,
    PendingSessionRequests,
    PairApp { code: String },
    RouteStatus,
    RememberedConsent,
    RegnoSharing,
    HasIdentity,
    ForwardingServer,
}

/// Result payload for [`Query::ServerView`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum ServerQueryResult {
    Account { account: ServerAccount },
    ConnectedApps { apps: ConnectedApps },
    SignIns { sign_ins: Vec<ServerSignIn> },
    Device { device: ServerDevice },
    ForwardingPhones { phones: Vec<MailPhone> },
    SessionRequests { requests: Vec<SessionRequest> },
    PairApp { app: Option<PairApp> },
    RouteStatus { status: RouteStatus },
    RememberedConsent { kinds: Vec<CookieKind> },
    RegnoSharing { sharing: RegnoSharing },
    HasIdentity { has: bool },
    ForwardingServer { url: String },
}

/// Sub-queries for [`Query::Guides`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum GuideQuery {
    CachedUpdates { version_code: i64 },
    FetchUpdates { version_code: i64 },
    CachedForwarding { sender: String, step: i32 },
    FetchForwarding { sender: String, step: i32 },
    CachedImage { path: String },
    FetchImage { path: String },
}

/// Result payload for [`Query::Guides`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum GuideResult {
    Updates { guide: Option<UpdatesGuide> },
    Forwarding { pages: Option<Vec<GuidePage>> },
    ImagePath { path: Option<String> },
}

/// Sub-queries for [`Query::Logs`] (Inspector & Activity history).
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum LogsQuery {
    HasFlows,
    Flows {
        min: LogLevel,
        text: String,
    },
    FlowDetail {
        id: String,
        min: LogLevel,
    },
    Runs {
        since_ms: i64,
        otp_pending: bool,
        older: bool,
    },
}

/// Result payload for [`Query::Logs`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum LogsResult {
    HasFlows { has: bool },
    Flows { flows: Vec<FlowSummary> },
    FlowDetail { detail: Option<FlowDetail> },
    Runs { runs: Vec<Run> },
}

/// Sub-queries for [`Query::Now`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NowQuery {
    Snapshot {
        at_ms: i64,
    },
    Tab {
        at_ms: i64,
    },
    CalendarPlan {
        at_ms: i64,
        rows: Vec<CalendarRow>,
    },
    OutingUpdates,
    MessToday {
        at_ms: i64,
    },
    PreviewMessMenu {
        tables: Option<Vec<MessTable>>,
        file_name: String,
        now_ms: i64,
    },
}

/// Result payload for [`Query::Now`].
#[expect(
    clippy::large_enum_variant,
    reason = "single query result per Core::read call, crosses UniFFI by value"
)]
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NowResult {
    Snapshot { now: Now },
    Tab { tab: NowTab },
    CalendarPlan { diff: CalendarDiff },
    OutingUpdates { updates: Vec<OutingUpdate> },
    MessToday { today: MessToday },
    MessPreview { preview: MessPreview },
}

/// Single traced chokepoint for every one-shot read via `Core::read`.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum Query {
    Assistant { ask: AssistantAsk },
    Widget { kind: WidgetKind, at_ms: i64 },
    Wrapped { semester_id: Option<String> },
    Changes { kind: ChangesQuery },
    CourseDetail { kind: CourseDetailQuery },
    ServerView { kind: ServerQuery },
    Guides { kind: GuideQuery },
    Logs { kind: LogsQuery },
    StateDump,
    WebSession { force: bool },
    AccountPassword,
    Now { kind: NowQuery },
    SavedAccount,
    VtopRecent { legacy: Option<String> },
    CookieEditorJson,
    DocsPendingDownloads { legacy: HashMap<String, String> },
    DownloadsNeedsImport,
    CachedPage { request: PageRequest },
}

impl Query {
    /// Stable span/log name for this query variant.
    pub const fn name(&self) -> &'static str {
        match self {
            Self::Assistant { .. } => "assistant",
            Self::Widget { .. } => "widget",
            Self::Wrapped { .. } => "wrapped",
            Self::Changes { .. } => "changes",
            Self::CourseDetail { .. } => "course_detail",
            Self::ServerView { .. } => "server_view",
            Self::Guides { .. } => "guides",
            Self::Logs { .. } => "logs",
            Self::StateDump => "state_dump",
            Self::WebSession { .. } => "web_session",
            Self::AccountPassword => "account_password",
            Self::Now { .. } => "now",
            Self::SavedAccount => "saved_account",
            Self::VtopRecent { .. } => "vtop_recent",
            Self::CookieEditorJson => "cookie_editor_json",
            Self::DocsPendingDownloads { .. } => "docs_pending_downloads",
            Self::DownloadsNeedsImport => "downloads_needs_import",
            Self::CachedPage { .. } => "cached_page",
        }
    }
}

/// Typed result returned by `Core::read` (secrets redacted in `Debug`).
#[expect(
    clippy::large_enum_variant,
    reason = "single result per Core::read call, crosses UniFFI by value"
)]
#[derive(Clone, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum QueryResult {
    Assistant {
        json: String,
    },
    Widget {
        data: WidgetData,
    },
    Wrapped {
        report: Option<WrappedReport>,
        stale: WrappedStale,
    },
    Changes {
        result: ChangesResult,
    },
    CourseDetail {
        result: CourseDetailResult,
    },
    ServerView {
        result: ServerQueryResult,
    },
    Guides {
        result: GuideResult,
    },
    Logs {
        result: LogsResult,
    },
    StateDump {
        text: String,
    },
    WebSession {
        session: WebSession,
    },
    AccountPassword {
        password: Option<String>,
    },
    Now {
        result: NowResult,
    },
    SavedAccount {
        account: Option<SavedAccount>,
    },
    VtopRecent {
        pages: Vec<VtopRecentPage>,
    },
    CookieEditorJson {
        json: Option<String>,
    },
    PendingDownloads {
        downloads: Vec<PendingDownload>,
    },
    Bool {
        value: bool,
    },
    CachedPage {
        content: Option<PageContent>,
    },
}

impl fmt::Debug for QueryResult {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::AccountPassword { password } => f
                .debug_struct("AccountPassword")
                .field("present", &password.is_some())
                .field("password", &REDACTED)
                .finish(),
            Self::CookieEditorJson { json } => f
                .debug_struct("CookieEditorJson")
                .field("present", &json.is_some())
                .field("json", &REDACTED)
                .finish(),
            Self::Assistant { json } => f
                .debug_struct("Assistant")
                .field("bytes", &json.len())
                .finish(),
            Self::StateDump { text } => f
                .debug_struct("StateDump")
                .field("bytes", &text.len())
                .finish(),
            Self::Widget { data } => f.debug_struct("Widget").field("data", data).finish(),
            Self::Wrapped { report, stale } => f
                .debug_struct("Wrapped")
                .field("has_report", &report.is_some())
                .field("stale", stale)
                .finish(),
            Self::Changes { result } => f.debug_struct("Changes").field("result", result).finish(),
            Self::CourseDetail { result } => f
                .debug_struct("CourseDetail")
                .field("result", result)
                .finish(),
            Self::ServerView { result } => f
                .debug_struct("ServerView")
                .field("result", result)
                .finish(),
            Self::Guides { result } => f.debug_struct("Guides").field("result", result).finish(),
            Self::Logs { result } => f.debug_struct("Logs").field("result", result).finish(),
            Self::WebSession { session } => f
                .debug_struct("WebSession")
                .field("session", session)
                .finish(),
            Self::Now { result } => f.debug_struct("Now").field("result", result).finish(),
            Self::SavedAccount { account } => f
                .debug_struct("SavedAccount")
                .field("account", account)
                .finish(),
            Self::VtopRecent { pages } => {
                f.debug_struct("VtopRecent").field("pages", pages).finish()
            }
            Self::PendingDownloads { downloads } => f
                .debug_struct("PendingDownloads")
                .field("downloads", downloads)
                .finish(),
            Self::Bool { value } => f.debug_struct("Bool").field("value", value).finish(),
            Self::CachedPage { content } => f
                .debug_struct("CachedPage")
                .field("page", &content.as_ref().map(PageContent::page_id))
                .finish(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_request_covers_all_14_page_ids_and_item_keys() {
        let requests = [
            (PageRequest::Attendance, PageId::Attendance, ""),
            (
                PageRequest::AttendanceDetail {
                    course_key: "CSE1001.theory".into(),
                },
                PageId::AttendanceDetail,
                "CSE1001.theory",
            ),
            (PageRequest::Timetable, PageId::Timetable, ""),
            (
                PageRequest::Calendar {
                    semester_id: "AP2025".into(),
                },
                PageId::Calendar,
                "AP2025",
            ),
            (
                PageRequest::Marks {
                    semester_id: String::new(),
                },
                PageId::Marks,
                "",
            ),
            (
                PageRequest::Exams {
                    semester_id: "AP2025".into(),
                },
                PageId::Exams,
                "AP2025",
            ),
            (
                PageRequest::Grades {
                    semester_id: "AP2024".into(),
                },
                PageId::Grades,
                "AP2024",
            ),
            (PageRequest::GradeHistory, PageId::GradeHistory, ""),
            (PageRequest::Profile, PageId::Profile, ""),
            (PageRequest::GeneralOuting, PageId::GeneralOuting, "general"),
            (PageRequest::WeekendOuting, PageId::WeekendOuting, "weekend"),
            (
                PageRequest::Biometric { epoch_day: 20_400 },
                PageId::Biometric,
                "20400",
            ),
            (PageRequest::CoursePage, PageId::CoursePage, ""),
            (
                PageRequest::CoursePageCourse {
                    course_id: "C123".into(),
                    class_id: Some("CL9".into()),
                    match_timetable: true,
                },
                PageId::CoursePageCourse,
                "C123/CL9/1",
            ),
        ];
        assert_eq!(requests.len(), PageId::ALL.len());
        for ((req, id, expected_item), all_id) in requests.iter().zip(PageId::ALL) {
            assert_eq!(req.page_id(), *id);
            assert_eq!(*id, all_id);
            assert_eq!(req.item_key(), *expected_item);
        }
    }

    #[test]
    fn page_snapshot_supports_delta_aware_updates() {
        let status = PageStatus::Ready {
            updated_at: 1_700_000_000,
            count: Some(5),
            flow: "f1".into(),
            activity: PageActivity::Idle,
        };
        let profile = Profile {
            name: "Ada Lovelace".into(),
            initials: "AL".into(),
            registration_number: "22BCE0001".into(),
            program: "B.Tech".into(),
            school: "SCOPE".into(),
            photo: String::new(),
            hostel: None,
            contacts: Vec::new(),
            addresses: Vec::new(),
            parents: Vec::new(),
            details: Vec::new(),
            mentor: None,
            updated_at: 1_700_000_000,
        };
        let content = PageContent::Profile { data: profile };
        assert_eq!(content.page_id(), PageId::Profile);
        assert_eq!(content.updated_at(), 1_700_000_000);

        let full = PageSnapshot::with_content(status.clone(), content);
        assert!(full.content.is_some());

        let activity_flip = PageSnapshot::status_only(PageStatus::Ready {
            updated_at: 1_700_000_000,
            count: Some(5),
            flow: "f1".into(),
            activity: PageActivity::Refreshing { waiting: None },
        });
        assert!(activity_flip.content.is_none());
    }

    #[test]
    fn secrets_are_redacted_in_debug_across_contract_types() {
        let sign_in = Command::SignIn {
            username: "22BCE0001".into(),
            password: "super-secret-password".into(),
        };
        assert!(!format!("{sign_in:?}").contains("super-secret-password"));

        let push = Command::SetPushToken {
            token: "fcm-secret-token-xyz".into(),
        };
        assert!(!format!("{push:?}").contains("fcm-secret-token-xyz"));

        let pw_res = QueryResult::AccountPassword {
            password: Some("super-secret-password".into()),
        };
        assert!(!format!("{pw_res:?}").contains("super-secret-password"));

        let cookies_res = QueryResult::CookieEditorJson {
            json: Some("JSESSIONID=top-secret-cookie".into()),
        };
        assert!(!format!("{cookies_res:?}").contains("top-secret-cookie"));

        let file_link = FileLink {
            url: "https://vtop.vitap.ac.in/download?csrf=csrf-secret-999".into(),
            cookie: "JSESSIONID=cookie-secret-999".into(),
            name: "syllabus.pdf".into(),
            mime: Some("application/pdf".into()),
        };
        let link_dbg = format!("{file_link:?}");
        assert!(!link_dbg.contains("csrf-secret-999"));
        assert!(!link_dbg.contains("cookie-secret-999"));

        let new_key = NewKey {
            id: "k1".into(),
            key: "vmate_secret_key_abc".into(),
            mcp_url: "https://vmate.aster0.dev/mcp".into(),
        };
        assert!(!format!("{new_key:?}").contains("vmate_secret_key_abc"));

        let gmail = GmailAccount {
            email: "student@vitapstudent.ac.in".into(),
            client: GmailClient {
                id: "123.apps.googleusercontent.com".into(),
                secret: Some("gmail-client-secret".into()),
                project: "demo".into(),
            },
            refresh_token: "gmail-refresh-secret".into(),
            delete_after_reading: true,
            grant_ends_at_ms: 0,
            ended: false,
            needs_reconnect: false,
            days_left: None,
        };
        let gmail_dbg = format!("{gmail:?}");
        assert!(!gmail_dbg.contains("gmail-client-secret"));
        assert!(!gmail_dbg.contains("gmail-refresh-secret"));
    }

    #[test]
    fn shell_view_defaults_and_connectivity_rules() {
        let shell = ShellView::default();
        assert_eq!(shell.version, 0);
        assert_eq!(shell.phase, AppPhase::Booting);
        assert_eq!(shell.account, AccountStatus::SignedOut);
        assert!(shell.prompt.is_none());
        assert!(!shell.sync_health.background_sync_available);
        assert_eq!(
            ForwardingReadiness::NeedsFilter.uses(),
            ForwardingUses {
                usable_for_autofill: true,
                ready_for_sync: true,
            }
        );
        assert_eq!(
            ForwardingReadiness::NeedsConfirmation.uses(),
            ForwardingUses {
                usable_for_autofill: true,
                ready_for_sync: false,
            }
        );

        let cellular = ProofConnectivity {
            unmetered: false,
            validated: true,
            cellular: true,
        };
        assert!(!cellular.allows_proof(false));
        assert!(cellular.allows_proof(true));

        let ctx = FlowCtx::unattended("sync.bg");
        assert_eq!(ctx.id, "sync.bg");
        assert!(ctx.unattended);
    }
}
